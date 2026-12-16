//! Offline, content-only site snapshot staging. This does not activate a site,
//! transfer databases, or implement a network transport. Roots come exclusively
//! from protected operator inventory. The caller must serialize recovery with
//! any running operation for the same transfer.
#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use uuid::Uuid;

const MAX_ENTRIES: usize = 10_000;
const MAX_BYTES: u64 = 1 << 30;
const MAX_DEPTH: usize = 32;

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TransferIdentity {
    pub transfer_id: Uuid,
    pub tenant_id: Uuid,
    pub site_id: Uuid,
    pub source_node_id: Uuid,
    pub target_node_id: Uuid,
}

pub struct TransferInventory {
    sites: Vec<InventorySite>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InventoryFile {
    sites: Vec<InventorySite>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InventorySite {
    tenant_id: Uuid,
    site_id: Uuid,
    node_id: Uuid,
    snapshot_root: Option<PathBuf>,
    staging_root: Option<PathBuf>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Journal {
    identity: TransferIdentity,
    source_sha256: String,
    verified: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct StagedSnapshot {
    pub transfer_id: Uuid,
    pub sha256: String,
}

type Result<T> = std::result::Result<T, String>;

pub mod cutover;
pub mod relay;

fn protected(path: &Path, owner: u32) -> Result<()> {
    if !path.is_absolute() || fs::canonicalize(path).map_err(|e| e.to_string())? != path {
        return Err("path must be absolute and canonical".into());
    }
    let m = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if m.uid() != owner || m.mode() & 0o022 != 0 || m.file_type().is_symlink() {
        return Err("path must be protected and owned by the inventory owner".into());
    }
    Ok(())
}

impl TransferInventory {
    /// Load only a root-owned inventory and protected, root-owned ancestors.
    pub fn from_environment() -> Result<Self> {
        let path = std::env::var_os("FUSIONPANEL_TRANSFER_INVENTORY")
            .ok_or("transfer inventory is not configured")?;
        let path = Path::new(&path);
        for part in path.ancestors() {
            protected(part, 0)?;
        }
        let m = fs::metadata(path).map_err(|e| e.to_string())?;
        if !m.is_file() || m.len() > 1_048_576 {
            return Err("invalid transfer inventory file".into());
        }
        let inventory: InventoryFile =
            serde_json::from_slice(&fs::read(path).map_err(|e| e.to_string())?)
                .map_err(|_| "invalid transfer inventory")?;
        for entry in &inventory.sites {
            if entry.tenant_id.is_nil() || entry.site_id.is_nil() || entry.node_id.is_nil() {
                return Err("invalid inventory identity".into());
            }
            for root in [&entry.snapshot_root, &entry.staging_root]
                .into_iter()
                .flatten()
            {
                for part in root.ancestors() {
                    protected(part, 0)?;
                }
                if !root.is_dir() {
                    return Err("inventory root is not a directory".into());
                }
            }
        }
        Ok(Self {
            sites: inventory.sites,
        })
    }

    fn roots(&self, id: &TransferIdentity) -> Result<(&Path, &Path)> {
        if id.transfer_id.is_nil()
            || id.tenant_id.is_nil()
            || id.site_id.is_nil()
            || id.source_node_id.is_nil()
            || id.target_node_id.is_nil()
            || id.source_node_id == id.target_node_id
        {
            return Err("invalid transfer identity".into());
        }
        let root = |node, source| -> Result<&Path> {
            let mut matching = self.sites.iter().filter(|s| {
                s.tenant_id == id.tenant_id && s.site_id == id.site_id && s.node_id == node
            });
            let site = matching.next().ok_or("site not authorized on node")?;
            if matching.next().is_some() {
                return Err("ambiguous inventory entry".into());
            }
            let value = if source {
                &site.snapshot_root
            } else {
                &site.staging_root
            };
            value
                .as_deref()
                .ok_or_else(|| "required inventory root missing".into())
        };
        Ok((
            root(id.source_node_id, true)?,
            root(id.target_node_id, false)?,
        ))
    }

    /// Create a new staging area, leaving the source untouched. Existing
    /// transfer IDs require explicit reconciliation.
    pub fn stage(&self, id: &TransferIdentity) -> Result<StagedSnapshot> {
        self.run(id, false, 0)
    }

    /// Reconcile an interrupted stage after ensuring no worker is still running.
    /// A changed source snapshot is rejected. Verified data is checked again.
    pub fn recover(&self, id: &TransferIdentity) -> Result<StagedSnapshot> {
        self.run(id, true, 0)
    }

    fn run(&self, id: &TransferIdentity, recovery: bool, owner: u32) -> Result<StagedSnapshot> {
        let (source, target) = self.roots(id)?;
        protected(source, owner)?;
        protected(target, owner)?;
        if !source.is_dir()
            || !target.is_dir()
            || source.starts_with(target)
            || target.starts_with(source)
        {
            return Err("source and staging roots must be independent directories".into());
        }
        // A persistent lock inode serializes stage/recovery across agent processes.
        // Never unlink it while another process could be waiting on it.
        let lock_path = target.join(format!(".transfer-{}.lock", id.transfer_id));
        if lock_path.exists() {
            protected(&lock_path, owner)?;
            let metadata = fs::symlink_metadata(&lock_path).map_err(|e| e.to_string())?;
            if !metadata.is_file() || metadata.nlink() != 1 {
                return Err("invalid transfer lock".into());
            }
        }
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(&lock_path)
            .map_err(|e| e.to_string())?;
        lock.try_lock().map_err(|_| "transfer is already running")?;
        let dir = target.join(format!("transfer-{}", id.transfer_id));
        let content = dir.join("content");
        let journal_path = dir.join("journal.json");
        let digest = tree_digest(source, owner)?;
        if recovery {
            protected(&dir, owner)?;
            protected(&journal_path, owner)?;
            let m = fs::metadata(&journal_path).map_err(|e| e.to_string())?;
            if !m.is_file() || m.len() > 4096 {
                return Err("invalid transfer journal".into());
            }
            let journal: Journal =
                serde_json::from_slice(&fs::read(&journal_path).map_err(|e| e.to_string())?)
                    .map_err(|_| "invalid transfer journal")?;
            if journal.identity != *id || journal.source_sha256 != digest {
                return Err("journal identity or source snapshot changed".into());
            }
            if journal.verified {
                if tree_digest(&content, owner)? != digest {
                    return Err("verified staging content changed".into());
                }
                return Ok(StagedSnapshot {
                    transfer_id: id.transfer_id,
                    sha256: digest,
                });
            }
            if content.exists() {
                protected(&content, owner)?;
                fs::remove_dir_all(&content).map_err(|e| e.to_string())?;
            }
        } else {
            fs::DirBuilder::new()
                .mode(0o700)
                .create(&dir)
                .map_err(|_| {
                    "transfer already exists or cannot be created; reconcile explicitly"
                })?;
            sync_dir(target)?;
        }
        let mut journal = Journal {
            identity: id.clone(),
            source_sha256: digest.clone(),
            verified: false,
        };
        write_journal(&dir, &journal)?;
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&content)
            .map_err(|e| e.to_string())?;
        copy_tree(source, &content, owner, 0)?;
        if tree_digest(source, owner)? != digest || tree_digest(&content, owner)? != digest {
            return Err(
                "snapshot changed or staging checksum mismatch; reconciliation required".into(),
            );
        }
        journal.verified = true;
        write_journal(&dir, &journal)?;
        Ok(StagedSnapshot {
            transfer_id: id.transfer_id,
            sha256: digest,
        })
    }
}

/// Execute only on the registered target node. The inventory is loaded locally,
/// and no path or credential is accepted from the control plane.
pub fn execute(
    payload: &fusionpanel_agent_protocol::TransferStagePayload,
    registered_node: Uuid,
    recovery: bool,
) -> Result<StagedSnapshot> {
    payload
        .validate()
        .map_err(|_| "invalid transfer identity")?;
    if payload.target_node_id != registered_node {
        return Err("transfer target does not match registered node".into());
    }
    let inventory = TransferInventory::from_environment()?;
    let identity = TransferIdentity {
        transfer_id: payload.transfer_id,
        tenant_id: payload.tenant_id,
        site_id: payload.site_id,
        source_node_id: payload.source_node_id,
        target_node_id: payload.target_node_id,
    };
    if recovery {
        inventory.recover(&identity)
    } else {
        inventory.stage(&identity)
    }
}

fn sync_dir(path: &Path) -> Result<()> {
    File::open(path)
        .and_then(|f| f.sync_all())
        .map_err(|e| e.to_string())
}

fn write_journal(dir: &Path, journal: &Journal) -> Result<()> {
    let tmp = dir.join("journal.tmp");
    // Only the protected, exclusively owned transfer directory is used here.
    let mut f = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&tmp)
        .map_err(|e| e.to_string())?;
    let bytes = serde_json::to_vec(journal).map_err(|_| "journal encoding failed")?;
    f.write_all(&bytes)
        .and_then(|_| f.sync_all())
        .map_err(|e| e.to_string())?;
    fs::rename(tmp, dir.join("journal.json")).map_err(|e| e.to_string())?;
    sync_dir(dir)
}

fn entries(path: &Path) -> Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    for entry in fs::read_dir(path).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        if entry.file_name().to_str().is_none() {
            return Err("non-UTF8 snapshot entry".into());
        }
        paths.push(entry.path());
        if paths.len() > MAX_ENTRIES {
            return Err("snapshot entry limit exceeded".into());
        }
    }
    paths.sort();
    Ok(paths)
}

fn tree_digest(root: &Path, owner: u32) -> Result<String> {
    fn visit(
        root: &Path,
        dir: &Path,
        owner: u32,
        depth: usize,
        count: &mut usize,
        size: &mut u64,
        hash: &mut Sha256,
    ) -> Result<()> {
        if depth > MAX_DEPTH {
            return Err("snapshot depth limit exceeded".into());
        }
        protected(dir, owner)?;
        for path in entries(dir)? {
            *count += 1;
            if *count > MAX_ENTRIES {
                return Err("snapshot entry limit exceeded".into());
            }
            protected(&path, owner)?;
            let m = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
            let relative = path
                .strip_prefix(root)
                .map_err(|_| "invalid snapshot path")?
                .to_str()
                .ok_or("non-UTF8 snapshot path")?
                .as_bytes();
            hash.update((relative.len() as u64).to_be_bytes());
            hash.update(relative);
            if m.is_dir() {
                hash.update([0]);
                visit(root, &path, owner, depth + 1, count, size, hash)?;
            } else if m.is_file() && m.nlink() == 1 {
                hash.update([1]);
                *size = size.checked_add(m.len()).ok_or("snapshot size overflow")?;
                if *size > MAX_BYTES {
                    return Err("snapshot size limit exceeded".into());
                }
                hash.update(m.len().to_be_bytes());
                let mut file = File::open(path).map_err(|e| e.to_string())?;
                let mut buf = [0u8; 64 * 1024];
                let mut read = 0u64;
                loop {
                    let n = file.read(&mut buf).map_err(|e| e.to_string())?;
                    if n == 0 {
                        break;
                    }
                    read += n as u64;
                    if read > m.len() {
                        return Err("snapshot changed during read".into());
                    }
                    hash.update(&buf[..n]);
                }
                if read != m.len() {
                    return Err("snapshot changed during read".into());
                }
            } else {
                return Err("only directories and single-link regular files are supported".into());
            }
        }
        Ok(())
    }
    let mut hash = Sha256::new();
    visit(root, root, owner, 0, &mut 0, &mut 0, &mut hash)?;
    Ok(hex::encode(hash.finalize()))
}

fn copy_tree(source: &Path, dest: &Path, owner: u32, depth: usize) -> Result<()> {
    if depth > MAX_DEPTH {
        return Err("snapshot depth limit exceeded".into());
    }
    protected(source, owner)?;
    for path in entries(source)? {
        protected(&path, owner)?;
        let m = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
        let output = dest.join(path.file_name().ok_or("invalid snapshot entry")?);
        if m.is_dir() {
            fs::DirBuilder::new()
                .mode(0o700)
                .create(&output)
                .map_err(|e| e.to_string())?;
            copy_tree(&path, &output, owner, depth + 1)?;
        } else if m.is_file() && m.nlink() == 1 {
            let mut input = File::open(&path).map_err(|e| e.to_string())?;
            let mut output = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(output)
                .map_err(|e| e.to_string())?;
            let copied = std::io::copy(
                &mut (&mut input).take(m.len().saturating_add(1)),
                &mut output,
            )
            .map_err(|e| e.to_string())?;
            if copied != m.len() {
                return Err("snapshot changed during copy".into());
            }
            output.sync_all().map_err(|e| e.to_string())?;
        } else {
            return Err("unsupported snapshot entry".into());
        }
    }
    sync_dir(dest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn fixture() -> (tempfile::TempDir, TransferInventory, TransferIdentity, u32) {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("source");
        let target = temp.path().join("target");
        fs::create_dir(&source).unwrap();
        fs::create_dir(&target).unwrap();
        fs::create_dir(source.join("empty")).unwrap();
        fs::write(source.join("index.html"), b"original content").unwrap();
        let owner = fs::metadata(&source).unwrap().uid();
        let id = TransferIdentity {
            transfer_id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            site_id: Uuid::new_v4(),
            source_node_id: Uuid::new_v4(),
            target_node_id: Uuid::new_v4(),
        };
        let inventory = TransferInventory {
            sites: vec![
                InventorySite {
                    tenant_id: id.tenant_id,
                    site_id: id.site_id,
                    node_id: id.source_node_id,
                    snapshot_root: Some(source),
                    staging_root: None,
                },
                InventorySite {
                    tenant_id: id.tenant_id,
                    site_id: id.site_id,
                    node_id: id.target_node_id,
                    snapshot_root: None,
                    staging_root: Some(target),
                },
            ],
        };
        (temp, inventory, id, owner)
    }

    #[test]
    fn copies_and_rechecks_without_touching_source() {
        let (_temp, inventory, id, owner) = fixture();
        let (source, target) = inventory.roots(&id).unwrap();
        let result = inventory.run(&id, false, owner).unwrap();
        let content = target.join(format!("transfer-{}/content", id.transfer_id));
        assert_eq!(
            fs::read(content.join("index.html")).unwrap(),
            b"original content"
        );
        assert!(content.join("empty").is_dir());
        assert_eq!(
            fs::read(source.join("index.html")).unwrap(),
            b"original content"
        );
        assert!(inventory.run(&id, false, owner).is_err());
        assert_eq!(inventory.run(&id, true, owner).unwrap(), result);
        fs::write(content.join("index.html"), b"tampered").unwrap();
        assert!(inventory.run(&id, true, owner).is_err());
    }

    #[test]
    fn recovers_partial_copy_only_for_same_unchanged_snapshot() {
        let (_temp, inventory, id, owner) = fixture();
        let (source, target) = inventory.roots(&id).unwrap();
        let expected = inventory.run(&id, false, owner).unwrap();
        let dir = target.join(format!("transfer-{}", id.transfer_id));
        let journal_path = dir.join("journal.json");
        let mut journal: Journal =
            serde_json::from_slice(&fs::read(&journal_path).unwrap()).unwrap();
        journal.verified = false;
        write_journal(&dir, &journal).unwrap();
        fs::write(dir.join("content/index.html"), b"partial").unwrap();
        let mut wrong = id.clone();
        wrong.tenant_id = Uuid::new_v4();
        assert!(inventory.run(&wrong, true, owner).is_err());
        fs::write(source.join("index.html"), b"changed").unwrap();
        assert!(inventory.run(&id, true, owner).is_err());
        fs::write(source.join("index.html"), b"original content").unwrap();
        assert_eq!(inventory.run(&id, true, owner).unwrap(), expected);
    }

    #[test]
    fn refuses_concurrent_recovery_while_transfer_is_locked() {
        let (_temp, inventory, id, owner) = fixture();
        let (_, target) = inventory.roots(&id).unwrap();
        let lock_path = target.join(format!(".transfer-{}.lock", id.transfer_id));
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(lock_path)
            .unwrap();
        lock.lock().unwrap();
        assert!(inventory.run(&id, false, owner).is_err());
        drop(lock);
        assert!(inventory.run(&id, false, owner).is_ok());
    }

    #[test]
    fn refuses_wrong_target_before_loading_inventory() {
        let payload = fusionpanel_agent_protocol::TransferStagePayload {
            transfer_id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            site_id: Uuid::new_v4(),
            source_node_id: Uuid::new_v4(),
            target_node_id: Uuid::new_v4(),
        };
        assert!(execute(&payload, Uuid::new_v4(), false).is_err());
    }

    #[test]
    fn rejects_symlinks_hardlinks_and_unauthorized_nodes() {
        let (_temp, inventory, id, owner) = fixture();
        let (source, _) = inventory.roots(&id).unwrap();
        symlink("/etc/passwd", source.join("link")).unwrap();
        assert!(inventory.run(&id, false, owner).is_err());
        fs::remove_file(source.join("link")).unwrap();
        fs::hard_link(source.join("index.html"), source.join("link")).unwrap();
        assert!(inventory.run(&id, false, owner).is_err());
        let mut wrong = id.clone();
        wrong.target_node_id = Uuid::new_v4();
        assert!(inventory.run(&wrong, false, owner).is_err());
    }
}

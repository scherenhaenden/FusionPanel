//! Bounded, authenticated site snapshots over an operator-configured S3 relay.
//! No live paths or routing are changed by this transport.
#![forbid(unsafe_code)]

use super::{
    entries, protected, sync_dir, tree_digest, InventorySite, Result, StagedSnapshot,
    TransferIdentity, TransferInventory, MAX_DEPTH, MAX_ENTRIES,
};
use hmac::{Hmac, Mac};
use reqwest::{Method, Url};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::fs::{self, File, OpenOptions};
use std::io::{Cursor, Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf};
use uuid::Uuid;

type HmacSha256 = Hmac<Sha256>;
const MAX_CONTENT: usize = 32 * 1024 * 1024;
const MAX_PACKET: usize = 48 * 1024 * 1024;
const MAX_PATH: usize = 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelayConfig {
    tenant_id: Uuid,
    site_id: Uuid,
    endpoint: String,
    bucket: String,
    region: String,
    access_key: String,
    secret_key: String,
    signing_key_hex: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    identity: TransferIdentity,
    sha256: String,
}

impl RelayConfig {
    fn load() -> Result<Self> {
        let path = std::env::var_os("FUSIONPANEL_TRANSFER_RELAY_CONFIG")
            .ok_or("transfer relay is not configured")?;
        let path = Path::new(&path);
        for part in path.ancestors() {
            protected(part, 0)?;
        }
        let meta = fs::metadata(path).map_err(|_| "invalid relay config")?;
        if !meta.is_file() || meta.len() > 16384 || meta.mode() & 0o077 != 0 {
            return Err("invalid relay config permissions".into());
        }
        let config: Self =
            serde_json::from_slice(&fs::read(path).map_err(|_| "invalid relay config")?)
                .map_err(|_| "invalid relay config")?;
        config.validate()?;
        Ok(config)
    }

    fn validate(&self) -> Result<()> {
        let url = Url::parse(&self.endpoint).map_err(|_| "invalid relay endpoint")?;
        let loopback = url.host_str().is_some_and(|host| {
            host.trim_matches(['[', ']'])
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| ip.is_loopback())
        });
        if self.tenant_id.is_nil()
            || self.site_id.is_nil()
            || (url.scheme() != "https" && !(url.scheme() == "http" && loopback))
            || url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.path() != "/"
            || url.query().is_some()
            || url.fragment().is_some()
            || self.bucket.len() < 3
            || self.bucket.len() > 63
            || !self
                .bucket
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            || self.region.is_empty()
            || self.region.len() > 64
            || !self
                .region
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || self.access_key.is_empty()
            || self.secret_key.is_empty()
            || hex::decode(&self.signing_key_hex).map_or(true, |key| key.len() != 32)
        {
            return Err("invalid relay configuration".into());
        }
        Ok(())
    }

    fn mac(&self, bytes: &[u8]) -> Result<HmacSha256> {
        let key = hex::decode(&self.signing_key_hex).map_err(|_| "invalid relay signing key")?;
        let mut mac = HmacSha256::new_from_slice(&key).map_err(|_| "invalid relay signing key")?;
        mac.update(bytes);
        Ok(mac)
    }

    async fn request(
        &self,
        method: Method,
        id: &TransferIdentity,
        body: Vec<u8>,
    ) -> Result<Vec<u8>> {
        let key = format!(
            "transfers/{}/{}/{}/{}/{}.fp",
            id.tenant_id, id.site_id, id.source_node_id, id.target_node_id, id.transfer_id
        );
        crate::backup_driver::s3_request_bounded(
            method,
            self.endpoint.trim_end_matches('/'),
            &self.bucket,
            &self.region,
            &self.access_key,
            &self.secret_key,
            None,
            &key,
            body,
            Some(MAX_PACKET),
        )
        .await
        .map_err(|_| "relay request failed".into())
    }
}

fn inventory_entry<'a>(
    inventory: &'a TransferInventory,
    id: &TransferIdentity,
    node: Uuid,
) -> Result<&'a InventorySite> {
    let mut entries = inventory
        .sites
        .iter()
        .filter(|s| s.tenant_id == id.tenant_id && s.site_id == id.site_id && s.node_id == node);
    let entry = entries.next().ok_or("site not authorized on node")?;
    if entries.next().is_some() {
        return Err("ambiguous inventory entry".into());
    }
    Ok(entry)
}

fn encode(
    config: &RelayConfig,
    inventory: &TransferInventory,
    id: &TransferIdentity,
    owner: u32,
) -> Result<Vec<u8>> {
    let entry = inventory_entry(inventory, id, id.source_node_id)?;
    let source = entry
        .snapshot_root
        .as_deref()
        .ok_or("source root missing")?;
    let journal_root = entry
        .staging_root
        .as_deref()
        .ok_or("source journal root missing")?;
    protected(source, owner)?;
    protected(journal_root, owner)?;
    if !source.is_dir()
        || !journal_root.is_dir()
        || source.starts_with(journal_root)
        || journal_root.starts_with(source)
    {
        return Err("source and journal must be independent directories".into());
    }
    let digest = tree_digest(source, owner)?;
    let journal = serde_json::to_vec(&Header {
        identity: id.clone(),
        sha256: digest.clone(),
    })
    .map_err(|_| "journal encoding failed")?;
    let journal_path = journal_root.join(format!(".relay-{}.json", id.transfer_id));
    let lock_path = journal_root.join(format!(".relay-{}.lock", id.transfer_id));
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(&lock_path)
        .map_err(|_| "relay lock failed")?;
    protected(&lock_path, owner)?;
    if lock.metadata().map_err(|_| "invalid lock")?.nlink() != 1 {
        return Err("invalid relay lock".into());
    }
    lock.try_lock().map_err(|_| "relay already running")?;
    match OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&journal_path)
    {
        Ok(mut file) => {
            file.write_all(&journal)
                .and_then(|_| file.sync_all())
                .map_err(|_| "journal write failed")?;
            sync_dir(journal_root)?;
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            protected(&journal_path, owner)?;
            let meta = fs::metadata(&journal_path).map_err(|_| "invalid journal")?;
            if !meta.is_file()
                || meta.nlink() != 1
                || meta.len() > 4096
                || fs::read(&journal_path).map_err(|_| "invalid journal")? != journal
            {
                return Err("source snapshot changed; use a new transfer ID".into());
            }
        }
        Err(_) => return Err("journal creation failed".into()),
    }
    fn visit(
        root: &Path,
        dir: &Path,
        owner: u32,
        depth: usize,
        count: &mut usize,
        size: &mut usize,
        output: &mut Vec<u8>,
    ) -> Result<()> {
        if depth > MAX_DEPTH {
            return Err("snapshot depth exceeded".into());
        }
        for path in entries(dir)? {
            *count += 1;
            if *count > MAX_ENTRIES {
                return Err("snapshot entries exceeded".into());
            }
            protected(&path, owner)?;
            let meta = fs::symlink_metadata(&path).map_err(|_| "invalid entry")?;
            let relative = path
                .strip_prefix(root)
                .map_err(|_| "invalid path")?
                .to_str()
                .ok_or("invalid path")?
                .as_bytes();
            if relative.is_empty() || relative.len() > MAX_PATH {
                return Err("path exceeds limit".into());
            }
            output.extend_from_slice(&(relative.len() as u32).to_be_bytes());
            output.extend_from_slice(relative);
            if meta.is_dir() {
                output.push(0);
                visit(root, &path, owner, depth + 1, count, size, output)?;
            } else if meta.is_file() && meta.nlink() == 1 {
                let len = usize::try_from(meta.len()).map_err(|_| "file exceeds limit")?;
                *size = size.checked_add(len).ok_or("snapshot size overflow")?;
                if *size > MAX_CONTENT {
                    return Err("snapshot exceeds relay limit".into());
                }
                output.push(1);
                output.extend_from_slice(&(len as u64).to_be_bytes());
                let mut file = File::open(&path)
                    .map_err(|_| "file read failed")?
                    .take(len as u64 + 1);
                let before = output.len();
                file.read_to_end(output).map_err(|_| "file read failed")?;
                if output.len() - before != len {
                    return Err("snapshot changed".into());
                }
            } else {
                return Err("unsupported snapshot entry".into());
            }
            if output.len() > MAX_PACKET - 36 {
                return Err("relay packet exceeds limit".into());
            }
        }
        Ok(())
    }
    let mut output = Vec::new();
    output.extend_from_slice(&(journal.len() as u32).to_be_bytes());
    output.extend_from_slice(&journal);
    visit(source, source, owner, 0, &mut 0, &mut 0, &mut output)?;
    output.extend_from_slice(&0u32.to_be_bytes());
    if tree_digest(source, owner)? != digest {
        return Err("source snapshot changed".into());
    }
    let tag = config.mac(&output)?.finalize().into_bytes();
    output.extend_from_slice(&tag);
    Ok(output)
}

fn decode(
    config: &RelayConfig,
    id: &TransferIdentity,
    packet: &[u8],
    root: &Path,
    owner: u32,
) -> Result<()> {
    if packet.len() < 36 || packet.len() > MAX_PACKET {
        return Err("invalid relay packet size".into());
    }
    let (data, tag) = packet.split_at(packet.len() - 32);
    config
        .mac(data)?
        .verify_slice(tag)
        .map_err(|_| "invalid relay authentication")?;
    let mut input = Cursor::new(data);
    fn number(input: &mut Cursor<&[u8]>) -> Result<usize> {
        let mut b = [0; 4];
        input.read_exact(&mut b).map_err(|_| "truncated packet")?;
        Ok(u32::from_be_bytes(b) as usize)
    }
    let header_len = number(&mut input)?;
    if header_len > 4096 {
        return Err("invalid header".into());
    }
    let mut bytes = vec![0; header_len];
    input
        .read_exact(&mut bytes)
        .map_err(|_| "truncated header")?;
    let header: Header = serde_json::from_slice(&bytes).map_err(|_| "invalid header")?;
    if header.identity != *id || header.sha256.len() != 64 {
        return Err("relay identity mismatch".into());
    }
    let mut count = 0usize;
    let mut size = 0usize;
    loop {
        let len = number(&mut input)?;
        if len == 0 {
            break;
        }
        count += 1;
        if count > MAX_ENTRIES || len > MAX_PATH {
            return Err("invalid entry limit".into());
        }
        let mut path = vec![0; len];
        input.read_exact(&mut path).map_err(|_| "truncated path")?;
        let path = std::str::from_utf8(&path).map_err(|_| "invalid path")?;
        let relative = Path::new(path);
        if relative.components().count() > MAX_DEPTH + 1
            || relative
                .components()
                .any(|c| !matches!(c, Component::Normal(_)))
        {
            return Err("invalid relative path".into());
        }
        let dest = root.join(relative);
        let mut kind = [0];
        input.read_exact(&mut kind).map_err(|_| "truncated entry")?;
        if kind[0] == 0 {
            fs::create_dir(&dest).map_err(|_| "invalid directory entry")?;
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&dest, fs::Permissions::from_mode(0o700))
                .map_err(|_| "invalid directory")?;
        } else if kind[0] == 1 {
            let mut n = [0; 8];
            input.read_exact(&mut n).map_err(|_| "truncated length")?;
            let len = usize::try_from(u64::from_be_bytes(n)).map_err(|_| "file exceeds limit")?;
            size = size.checked_add(len).ok_or("size overflow")?;
            if size > MAX_CONTENT {
                return Err("snapshot exceeds relay limit".into());
            }
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&dest)
                .map_err(|_| "invalid file entry")?;
            let copied = std::io::copy(&mut (&mut input).take(len as u64), &mut file)
                .map_err(|_| "file write failed")?;
            if copied != len as u64 {
                return Err("truncated file".into());
            }
            file.sync_all().map_err(|_| "file sync failed")?;
        } else {
            return Err("unsupported entry".into());
        }
    }
    if input.position() != data.len() as u64 || tree_digest(root, owner)? != header.sha256 {
        return Err("snapshot checksum mismatch".into());
    }
    Ok(())
}

pub async fn execute(
    payload: &fusionpanel_agent_protocol::TransferStagePayload,
    registered: Uuid,
    export: bool,
    recovery: bool,
) -> Result<StagedSnapshot> {
    payload
        .validate()
        .map_err(|_| "invalid transfer identity")?;
    if registered
        != if export {
            payload.source_node_id
        } else {
            payload.target_node_id
        }
    {
        return Err("wrong registered node".into());
    }
    let id = TransferIdentity {
        transfer_id: payload.transfer_id,
        tenant_id: payload.tenant_id,
        site_id: payload.site_id,
        source_node_id: payload.source_node_id,
        target_node_id: payload.target_node_id,
    };
    let config = RelayConfig::load()?;
    if config.tenant_id != id.tenant_id || config.site_id != id.site_id {
        return Err("relay is not configured for this site".into());
    }
    let inventory = TransferInventory::from_environment()?;
    if export {
        let copy = id.clone();
        let (config, packet) = tokio::task::spawn_blocking(move || {
            let packet = encode(&config, &inventory, &copy, 0)?;
            Ok::<_, String>((config, packet))
        })
        .await
        .map_err(|_| "relay worker failed")??;
        let digest = hex::encode(<Sha256 as sha2::Digest>::digest(&packet));
        config.request(Method::PUT, &id, packet).await?;
        Ok(StagedSnapshot {
            transfer_id: id.transfer_id,
            sha256: digest,
        })
    } else {
        let packet = config.request(Method::GET, &id, Vec::new()).await?;
        tokio::task::spawn_blocking(move || {
            let target = inventory_entry(&inventory, &id, id.target_node_id)?
                .staging_root
                .clone()
                .ok_or("target staging root missing")?;
            protected(&target, 0)?;
            let temp = tempfile::tempdir().map_err(|_| "cannot create temporary snapshot")?;
            decode(&config, &id, &packet, temp.path(), 0)?;
            let source: PathBuf = temp.path().to_path_buf();
            let local = TransferInventory {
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
            if recovery {
                local.recover(&id)
            } else {
                local.stage(&id)
            }
        })
        .await
        .map_err(|_| "relay worker failed")?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::MetadataExt;

    fn fixture() -> (
        tempfile::TempDir,
        TransferInventory,
        TransferIdentity,
        RelayConfig,
        u32,
    ) {
        let root = tempfile::tempdir().unwrap();
        let owner = fs::metadata(root.path()).unwrap().uid();
        let source = root.path().join("source");
        let source_journal = root.path().join("source-journal");
        let target = root.path().join("target");
        for dir in [&source, &source_journal, &target] {
            fs::create_dir(dir).unwrap();
        }
        fs::create_dir(source.join("public")).unwrap();
        fs::write(source.join("public/index.html"), b"original").unwrap();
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
                    staging_root: Some(source_journal),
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
        let config = RelayConfig {
            tenant_id: id.tenant_id,
            site_id: id.site_id,
            endpoint: "http://127.0.0.1:9000".into(),
            bucket: "fp-s49-relay".into(),
            region: "us-east-1".into(),
            access_key: "fixture".into(),
            secret_key: "fixture-secret".into(),
            signing_key_hex: "12".repeat(32),
        };
        (root, inventory, id, config, owner)
    }

    fn import_packet(
        inventory: &TransferInventory,
        id: &TransferIdentity,
        config: &RelayConfig,
        packet: &[u8],
        owner: u32,
        recover: bool,
    ) -> Result<StagedSnapshot> {
        let target = inventory_entry(inventory, id, id.target_node_id)?
            .staging_root
            .clone()
            .unwrap();
        let temp = tempfile::tempdir().unwrap();
        decode(config, id, packet, temp.path(), owner)?;
        let local = TransferInventory {
            sites: vec![
                InventorySite {
                    tenant_id: id.tenant_id,
                    site_id: id.site_id,
                    node_id: id.source_node_id,
                    snapshot_root: Some(temp.path().to_path_buf()),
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
        local.run(id, recover, owner)
    }

    #[test]
    fn rejects_tampering_foreign_identity_and_changed_source() {
        let (_root, inventory, id, config, owner) = fixture();
        config.validate().unwrap();
        let mut packet = encode(&config, &inventory, &id, owner).unwrap();
        let temp = tempfile::tempdir().unwrap();
        let foreign = TransferIdentity {
            tenant_id: Uuid::new_v4(),
            ..id.clone()
        };
        assert!(decode(&config, &foreign, &packet, temp.path(), owner).is_err());
        packet[8] ^= 1;
        assert!(decode(&config, &id, &packet, temp.path(), owner).is_err());
        let source = inventory_entry(&inventory, &id, id.source_node_id)
            .unwrap()
            .snapshot_root
            .as_ref()
            .unwrap();
        fs::write(source.join("public/index.html"), b"changed").unwrap();
        assert!(encode(&config, &inventory, &id, owner).is_err());
    }

    #[tokio::test]
    #[ignore = "requires hosted disposable MinIO"]
    async fn hosted_minio_relay_stages_and_recovers_without_touching_source() {
        assert_eq!(std::env::var("GITHUB_ACTIONS").as_deref(), Ok("true"));
        assert_eq!(
            std::env::var("RUNNER_ENVIRONMENT").as_deref(),
            Ok("github-hosted")
        );
        let (_root, inventory, id, mut config, owner) = fixture();
        config.endpoint = std::env::var("FP_S49_RELAY_ENDPOINT").unwrap();
        config.access_key = std::env::var("FP_S49_RELAY_ACCESS").unwrap();
        config.secret_key = std::env::var("FP_S49_RELAY_SECRET").unwrap();
        config.validate().unwrap();
        assert!(Url::parse(&config.endpoint).unwrap().host_str() == Some("127.0.0.1"));
        let packet = encode(&config, &inventory, &id, owner).unwrap();
        config.request(Method::PUT, &id, packet).await.unwrap();
        let received = config.request(Method::GET, &id, Vec::new()).await.unwrap();
        let staged = import_packet(&inventory, &id, &config, &received, owner, false).unwrap();
        let target = inventory_entry(&inventory, &id, id.target_node_id)
            .unwrap()
            .staging_root
            .as_ref()
            .unwrap();
        let dir = target.join(format!("transfer-{}", id.transfer_id));
        assert_eq!(
            fs::read(dir.join("content/public/index.html")).unwrap(),
            b"original"
        );
        // Simulate interruption after the journal is durable but before verification.
        let journal_path = dir.join("journal.json");
        let mut journal: super::super::Journal =
            serde_json::from_slice(&fs::read(&journal_path).unwrap()).unwrap();
        journal.verified = false;
        super::super::write_journal(&dir, &journal).unwrap();
        fs::remove_file(dir.join("content/public/index.html")).unwrap();
        let recovered = import_packet(&inventory, &id, &config, &received, owner, true).unwrap();
        assert_eq!(staged, recovered);
        let source = inventory_entry(&inventory, &id, id.source_node_id)
            .unwrap()
            .snapshot_root
            .as_ref()
            .unwrap();
        assert_eq!(
            fs::read(source.join("public/index.html")).unwrap(),
            b"original"
        );
        assert!(import_packet(&inventory, &id, &config, &received, owner, false).is_err());
    }
}

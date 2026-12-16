//! Reversible, local static-site activation of a verified relay snapshot.
//! Public routing and control-plane placement are intentionally unchanged.
#![forbid(unsafe_code)]

use super::{
    copy_tree, protected, sync_dir, tree_digest, Journal, Result, TransferIdentity,
    TransferInventory,
};
use fusionpanel_agent_protocol::TransferStagePayload;
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{symlink, DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;
use uuid::Uuid;

const MAX_PROBE: u64 = 65_536;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    tenant_id: Uuid,
    site_id: Uuid,
    node_id: Uuid,
    static_only: bool,
    live_link: PathBuf,
    release_root: PathBuf,
    probe_url: String,
    probe_file: PathBuf,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CutoverJournal {
    identity: TransferIdentity,
    sha256: String,
    previous: PathBuf,
    phase: Phase,
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Phase {
    Prepared,
    Active,
    RolledBack,
}

fn load_config() -> Result<Config> {
    let path = std::env::var_os("FUSIONPANEL_TRANSFER_CUTOVER_CONFIG")
        .ok_or("cutover configuration missing")?;
    let path = Path::new(&path);
    for part in path.ancestors() {
        protected(part, 0)?;
    }
    let metadata = fs::metadata(path).map_err(|_| "invalid cutover configuration")?;
    if !metadata.is_file() || metadata.len() > 16384 || metadata.mode() & 0o077 != 0 {
        return Err("invalid cutover configuration permissions".into());
    }
    serde_json::from_slice(&fs::read(path).map_err(|_| "invalid cutover configuration")?)
        .map_err(|_| "invalid cutover configuration".into())
}

fn validate_config(config: &Config, id: &TransferIdentity, owner: u32) -> Result<()> {
    if !config.static_only
        || config.tenant_id != id.tenant_id
        || config.site_id != id.site_id
        || config.node_id != id.target_node_id
        || !config.live_link.is_absolute()
        || !config.release_root.is_absolute()
        || config.probe_file.as_os_str().is_empty()
        || !config
            .probe_file
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
    {
        return Err("cutover is not authorized for this static site".into());
    }
    let url = reqwest::Url::parse(&config.probe_url).map_err(|_| "invalid probe URL")?;
    let loopback = url.host_str().is_some_and(|host| {
        host.trim_matches(['[', ']'])
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
    });
    if url.scheme() != "http"
        || !loopback
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("cutover requires a loopback HTTP probe".into());
    }
    for path in [
        config.live_link.parent().ok_or("invalid live link")?,
        &config.release_root,
    ] {
        for part in path.ancestors() {
            protected(part, owner)?;
        }
        if !path.is_dir() {
            return Err("cutover directory missing".into());
        }
    }
    Ok(())
}

fn live_target(link: &Path, owner: u32) -> Result<PathBuf> {
    let meta = fs::symlink_metadata(link).map_err(|_| "live link missing")?;
    if !meta.file_type().is_symlink() || meta.uid() != owner {
        return Err("invalid live link".into());
    }
    let target = fs::read_link(link).map_err(|_| "invalid live link")?;
    for part in target.ancestors() {
        protected(part, owner)?;
    }
    if !target.is_dir() {
        return Err("live target is not a protected directory".into());
    }
    Ok(target)
}

fn write_journal(path: &Path, journal: &CutoverJournal) -> Result<()> {
    let temp = path.with_extension(format!("tmp-{}", Uuid::new_v4()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temp)
        .map_err(|_| "cannot create cutover journal")?;
    let bytes = serde_json::to_vec(journal).map_err(|_| "cannot encode cutover journal")?;
    file.write_all(&bytes)
        .and_then(|_| file.sync_all())
        .map_err(|_| "cannot sync cutover journal")?;
    fs::rename(&temp, path).map_err(|_| "cannot install cutover journal")?;
    sync_dir(path.parent().ok_or("invalid journal path")?)
}

fn switch_link(link: &Path, target: &Path) -> Result<()> {
    let parent = link.parent().ok_or("invalid live link")?;
    let temp = parent.join(format!(".fp-cutover-{}", Uuid::new_v4()));
    symlink(target, &temp).map_err(|_| "cannot stage live link")?;
    if fs::rename(&temp, link).is_err() {
        let _ = fs::remove_file(&temp);
        return Err("cannot switch live link".into());
    }
    sync_dir(parent)
}

fn public_static_tree(path: &Path, owner: u32) -> Result<()> {
    protected(path, owner)?;
    for item in super::entries(path)? {
        protected(&item, owner)?;
        let meta = fs::symlink_metadata(&item).map_err(|_| "invalid release entry")?;
        if meta.is_dir() {
            public_static_tree(&item, owner)?;
        } else if meta.is_file() && meta.nlink() == 1 {
            fs::set_permissions(&item, fs::Permissions::from_mode(0o644))
                .map_err(|_| "cannot set static file permissions")?;
        } else {
            return Err("unsupported static release entry".into());
        }
    }
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
        .map_err(|_| "cannot set static directory permissions")?;
    sync_dir(path)
}

fn expected_probe(root: &Path, file: &Path, owner: u32) -> Result<Vec<u8>> {
    let path = root.join(file);
    protected(&path, owner)?;
    let meta = fs::metadata(&path).map_err(|_| "probe file missing")?;
    if !meta.is_file() || meta.nlink() != 1 || meta.len() > MAX_PROBE {
        return Err("invalid probe file".into());
    }
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|f| f.take(MAX_PROBE + 1).read_to_end(&mut bytes))
        .map_err(|_| "cannot read probe file")?;
    if bytes.is_empty() || bytes.len() as u64 > MAX_PROBE {
        return Err("invalid probe content".into());
    }
    Ok(bytes)
}

async fn probe(config: &Config, expected: &[u8]) -> Result<()> {
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(5))
        .build()
        .map_err(|_| "cannot initialize probe")?;
    let mut response = client
        .get(&config.probe_url)
        .send()
        .await
        .map_err(|_| "probe failed")?;
    if response.status() != reqwest::StatusCode::OK
        || response.content_length().is_some_and(|len| len > MAX_PROBE)
    {
        return Err("probe response rejected".into());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "probe read failed")? {
        if bytes.len() + chunk.len() > MAX_PROBE as usize {
            return Err("probe response exceeds limit".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    if bytes != expected {
        return Err("probe content differs from selected release".into());
    }
    Ok(())
}

async fn apply(
    config: &Config,
    inventory: &TransferInventory,
    id: &TransferIdentity,
    rollback: bool,
    owner: u32,
) -> Result<()> {
    validate_config(config, id, owner)?;
    let mut matches = inventory.sites.iter().filter(|s| {
        s.tenant_id == id.tenant_id && s.site_id == id.site_id && s.node_id == id.target_node_id
    });
    let entry = matches.next().ok_or("site not authorized on node")?;
    if matches.next().is_some() {
        return Err("ambiguous inventory entry".into());
    }
    let staging = entry
        .staging_root
        .as_ref()
        .ok_or("target staging root missing")?;
    protected(staging, owner)?;
    let dir = staging.join(format!("transfer-{}", id.transfer_id));
    let journal_path = dir.join("journal.json");
    protected(&dir, owner)?;
    protected(&journal_path, owner)?;
    if fs::metadata(&journal_path)
        .map_err(|_| "missing staging journal")?
        .len()
        > 4096
    {
        return Err("invalid staging journal".into());
    }
    let staged: Journal =
        serde_json::from_slice(&fs::read(&journal_path).map_err(|_| "invalid staging journal")?)
            .map_err(|_| "invalid staging journal")?;
    if !staged.verified || staged.identity != *id {
        return Err("staging identity is not verified".into());
    }
    let content = dir.join("content");
    if tree_digest(&content, owner)? != staged.source_sha256 {
        return Err("staged content changed".into());
    }
    let lock_path = config.release_root.join(".cutover.lock");
    if lock_path.exists() {
        protected(&lock_path, owner)?;
        let meta = fs::metadata(&lock_path).map_err(|_| "invalid cutover lock")?;
        if !meta.is_file() || meta.nlink() != 1 {
            return Err("invalid cutover lock".into());
        }
    }
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(&lock_path)
        .map_err(|_| "cannot open cutover lock")?;
    lock.try_lock().map_err(|_| "cutover already running")?;
    let release = config
        .release_root
        .join(format!("release-{}", id.transfer_id));
    let record_path = config
        .release_root
        .join(format!("cutover-{}.json", id.transfer_id));
    let mut record = if record_path.exists() {
        protected(&record_path, owner)?;
        if fs::metadata(&record_path)
            .map_err(|_| "invalid cutover journal")?
            .len()
            > 8192
        {
            return Err("invalid cutover journal".into());
        }
        let record: CutoverJournal =
            serde_json::from_slice(&fs::read(&record_path).map_err(|_| "invalid cutover journal")?)
                .map_err(|_| "invalid cutover journal")?;
        if record.identity != *id || record.sha256 != staged.source_sha256 {
            return Err("cutover journal identity changed".into());
        }
        Some(record)
    } else {
        None
    };

    if rollback {
        let rec = record.as_mut().ok_or("no cutover journal to roll back")?;
        let current = live_target(&config.live_link, owner)?;
        if current != release && current != rec.previous {
            return Err("live link changed outside this cutover".into());
        }
        let expected = expected_probe(&rec.previous, &config.probe_file, owner)?;
        if current != rec.previous {
            switch_link(&config.live_link, &rec.previous)?;
        }
        probe(config, &expected).await?;
        rec.phase = Phase::RolledBack;
        return write_journal(&record_path, rec);
    }

    if let Some(rec) = record.as_ref() {
        if rec.phase == Phase::RolledBack {
            return Err("cutover was rolled back; use a new transfer".into());
        }
    }
    if !release.exists() {
        let temp = config
            .release_root
            .join(format!(".release-{}", Uuid::new_v4()));
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&temp)
            .map_err(|_| "cannot create release")?;
        let copied = (|| {
            copy_tree(&content, &temp, owner, 0)?;
            if tree_digest(&temp, owner)? != staged.source_sha256 {
                return Err("release checksum mismatch".into());
            }
            public_static_tree(&temp, owner)?;
            fs::rename(&temp, &release).map_err(|_| "cannot install release")?;
            sync_dir(&config.release_root)
        })();
        if copied.is_err() {
            let _ = fs::remove_dir_all(&temp);
        }
        copied?;
    }
    if tree_digest(&release, owner)? != staged.source_sha256 {
        return Err("release checksum mismatch".into());
    }
    let current = live_target(&config.live_link, owner)?;
    if record.is_none() {
        if current == release
            || current.starts_with(&config.release_root)
            || config.release_root.starts_with(&current)
        {
            return Err("previous live root must be independent of release storage".into());
        }
        let previous_probe = expected_probe(&current, &config.probe_file, owner)?;
        probe(config, &previous_probe).await?;
        let rec = CutoverJournal {
            identity: TransferIdentity {
                transfer_id: id.transfer_id,
                tenant_id: id.tenant_id,
                site_id: id.site_id,
                source_node_id: id.source_node_id,
                target_node_id: id.target_node_id,
            },
            sha256: staged.source_sha256.clone(),
            previous: current.clone(),
            phase: Phase::Prepared,
        };
        write_journal(&record_path, &rec)?;
        record = Some(rec);
    }
    let mut rec = record.ok_or("missing cutover journal")?;
    if current != rec.previous && current != release {
        return Err("live link changed outside this cutover".into());
    }
    let previous_probe = expected_probe(&rec.previous, &config.probe_file, owner)?;
    let new_probe = expected_probe(&release, &config.probe_file, owner)?;
    if current != release {
        probe(config, &previous_probe).await?;
        switch_link(&config.live_link, &release)?;
    }
    if probe(config, &new_probe).await.is_err() {
        switch_link(&config.live_link, &rec.previous)?;
        probe(config, &previous_probe)
            .await
            .map_err(|_| "rollback probe failed; recovery required")?;
        rec.phase = Phase::RolledBack;
        write_journal(&record_path, &rec)?;
        return Err("activation failed; previous release restored and verified".into());
    }
    rec.phase = Phase::Active;
    if write_journal(&record_path, &rec).is_err() {
        switch_link(&config.live_link, &rec.previous)
            .map_err(|_| "journal failed; link recovery required")?;
        probe(config, &previous_probe)
            .await
            .map_err(|_| "journal failed; rollback probe failed")?;
        rec.phase = Phase::RolledBack;
        write_journal(&record_path, &rec)?;
        return Err("journal failed; previous release restored".into());
    }
    Ok(())
}

pub async fn execute(
    payload: &TransferStagePayload,
    registered: Uuid,
    rollback: bool,
) -> Result<()> {
    payload
        .validate()
        .map_err(|_| "invalid transfer identity")?;
    if registered != payload.target_node_id {
        return Err("wrong cutover node".into());
    }
    let id = TransferIdentity {
        transfer_id: payload.transfer_id,
        tenant_id: payload.tenant_id,
        site_id: payload.site_id,
        source_node_id: payload.source_node_id,
        target_node_id: payload.target_node_id,
    };
    let config = load_config()?;
    let inventory = TransferInventory::from_environment()?;
    apply(&config, &inventory, &id, rollback, 0).await
}

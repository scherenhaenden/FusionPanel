//! Journaled migration of an operator-provisioned target. No database or archive
//! contents are applied implicitly. The operator must provision the target and
//! its application health probe before cutover.
#![forbid(unsafe_code)]

use crate::migration_telemetry_host::{extract_cloudpanel_sites, CloudPanelConnection};
use fusionpanel_agent_protocol::{
    MigrationCutoverPayload, MigrationOperationResult, MigrationRollbackPayload,
    MigrationStagePayload,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::{chown, DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;
use uuid::Uuid;

const MAX_ARCHIVE: u64 = 1024 * 1024 * 1024;
const INCLUDE_MARKER: &str = "# Managed FusionPanel migration root\n";
static LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Debug, Clone)]
pub struct MigrationDriverError {
    pub code: &'static str,
    pub message: String,
}
impl MigrationDriverError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}
fn fail(message: impl Into<String>) -> MigrationDriverError {
    MigrationDriverError::new("migration_host_failed", message)
}

/// Root-managed inventory. Paths and database identity cannot be selected by a job.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct HostConfig {
    domain: String,
    ssh_host: String,
    ssh_port: u16,
    ssh_user: String,
    ssh_identity_file: PathBuf,
    ssh_known_hosts: PathBuf,
    source_archive: PathBuf,
    target_root: PathBuf,
    previous_root: PathBuf,
    target_database: String,
    state_directory: PathBuf,
    nginx_include: PathBuf,
    /// Loopback HTTP origin. The application must serve the expected plan proof
    /// at /fusionpanel-migration-probe-<UUID>, including database readiness.
    probe_origin: String,
}

#[derive(Serialize, Deserialize, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum Phase {
    Staged,
    Switching,
    Active,
    RollingBack,
    RolledBack,
}
#[derive(Serialize, Deserialize)]
struct Journal {
    plan_id: Uuid,
    domain: String,
    target_root: PathBuf,
    previous_root: PathBuf,
    archive_sha256: String,
    phase: Phase,
}

fn protected(path: &Path, directory: bool) -> Result<(), MigrationDriverError> {
    if !path.is_absolute() || fs::canonicalize(path).map_err(|e| fail(e.to_string()))? != path {
        return Err(fail("host paths must exist and be canonical"));
    }
    let meta = fs::metadata(path).map_err(|e| fail(e.to_string()))?;
    if (directory && !meta.is_dir()) || (!directory && !meta.is_file()) {
        return Err(fail("unexpected host path type"));
    }
    for p in path.ancestors() {
        let meta = fs::symlink_metadata(p).map_err(|e| fail(e.to_string()))?;
        if meta.uid() != 0 || meta.mode() & 0o022 != 0 {
            return Err(fail("host paths must be root-owned and protected"));
        }
    }
    Ok(())
}
fn root_text(path: &Path) -> Result<&str, MigrationDriverError> {
    let s = path.to_str().ok_or_else(|| fail("non-UTF8 root"))?;
    if !s.starts_with('/')
        || !s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b))
    {
        return Err(fail("root cannot be represented in Nginx configuration"));
    }
    Ok(s)
}
fn load(plan: Uuid) -> Result<HostConfig, MigrationDriverError> {
    let path = std::env::var_os("FUSIONPANEL_MIGRATION_INVENTORY")
        .ok_or_else(|| fail("migration inventory is not configured"))?;
    let path = Path::new(&path);
    protected(path, false)?;
    if fs::metadata(path).map_err(|e| fail(e.to_string()))?.len() > 1_048_576 {
        return Err(fail("migration inventory too large"));
    }
    let configs: BTreeMap<Uuid, HostConfig> =
        serde_json::from_slice(&fs::read(path).map_err(|e| fail(e.to_string()))?)
            .map_err(|_| fail("invalid migration inventory"))?;
    let config = configs
        .into_iter()
        .find(|(id, _)| *id == plan)
        .map(|(_, c)| c)
        .ok_or_else(|| fail("plan missing from trusted inventory"))?;
    protected(&config.previous_root, true)?;
    protected(&config.state_directory, true)?;
    protected(&config.nginx_include, false)?;
    root_text(&config.target_root)?;
    root_text(&config.previous_root)?;
    if config.target_root == config.previous_root {
        return Err(fail("target and previous roots must differ"));
    }
    let url =
        reqwest::Url::parse(&config.probe_origin).map_err(|_| fail("invalid probe origin"))?;
    if url.scheme() != "http"
        || !url.host_str().is_some_and(|h| {
            h.parse::<std::net::IpAddr>()
                .is_ok_and(|ip| ip.is_loopback())
        })
        || url.path() != "/"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(fail("probe must be a loopback HTTP origin"));
    }
    Ok(config)
}
fn atomic_write(path: &Path, bytes: &[u8], mode: u32) -> Result<(), MigrationDriverError> {
    let mut tmp =
        tempfile::NamedTempFile::new_in(path.parent().ok_or_else(|| fail("missing parent"))?)
            .map_err(|e| fail(e.to_string()))?;
    if let Ok(old) = fs::symlink_metadata(path) {
        if !old.is_file() || old.uid() != 0 || old.mode() & 0o022 != 0 {
            return Err(fail("unsafe managed file"));
        }
        let current = tmp.as_file().metadata().map_err(|e| fail(e.to_string()))?;
        if current.uid() != old.uid() || current.gid() != old.gid() {
            chown(tmp.path(), Some(old.uid()), Some(old.gid())).map_err(|e| fail(e.to_string()))?;
        }
    }
    tmp.as_file()
        .set_permissions(fs::Permissions::from_mode(mode))
        .map_err(|e| fail(e.to_string()))?;
    tmp.write_all(bytes)
        .and_then(|_| tmp.as_file().sync_all())
        .map_err(|e| fail(e.to_string()))?;
    tmp.persist(path).map_err(|e| fail(e.to_string()))?;
    Ok(())
}
fn journal_dir(config: &HostConfig, id: Uuid) -> PathBuf {
    config.state_directory.join(id.to_string())
}
fn save(config: &HostConfig, j: &Journal) -> Result<(), MigrationDriverError> {
    let bytes = serde_json::to_vec(j).map_err(|e| fail(e.to_string()))?;
    atomic_write(
        &journal_dir(config, j.plan_id).join("journal.json"),
        &bytes,
        0o600,
    )
}
fn journal(config: &HostConfig, id: Uuid) -> Result<Journal, MigrationDriverError> {
    let dir = journal_dir(config, id);
    protected(&dir, true)?;
    let path = dir.join("journal.json");
    protected(&path, false)?;
    if fs::metadata(&path).map_err(|e| fail(e.to_string()))?.len() > 65536 {
        return Err(fail("journal too large"));
    }
    let j: Journal = serde_json::from_slice(&fs::read(path).map_err(|e| fail(e.to_string()))?)
        .map_err(|_| fail("invalid journal"))?;
    if j.plan_id != id
        || j.domain != config.domain
        || j.target_root != config.target_root
        || j.previous_root != config.previous_root
    {
        return Err(fail("journal does not match trusted inventory"));
    }
    Ok(j)
}
fn include(root: &Path) -> Result<String, MigrationDriverError> {
    Ok(format!("{INCLUDE_MARKER}root {};\n", root_text(root)?))
}
fn current_include(config: &HostConfig) -> Result<String, MigrationDriverError> {
    let meta = fs::metadata(&config.nginx_include).map_err(|e| fail(e.to_string()))?;
    if meta.len() > 65536 {
        return Err(fail("Nginx include too large"));
    }
    fs::read_to_string(&config.nginx_include).map_err(|e| fail(e.to_string()))
}
fn digest_copy(source: &Path, destination: &Path) -> Result<String, MigrationDriverError> {
    let file = fs::File::open(source).map_err(|e| fail(e.to_string()))?;
    if file.metadata().map_err(|e| fail(e.to_string()))?.len() > MAX_ARCHIVE {
        return Err(fail("archive exceeds 1 GiB limit"));
    }
    let mut out = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(destination)
        .map_err(|e| fail(e.to_string()))?;
    out.set_permissions(fs::Permissions::from_mode(0o600))
        .map_err(|e| fail(e.to_string()))?;
    let mut input = file.take(MAX_ARCHIVE + 1);
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    let mut total = 0u64;
    loop {
        let n = input.read(&mut buf).map_err(|e| fail(e.to_string()))?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > MAX_ARCHIVE {
            return Err(fail("archive exceeds 1 GiB limit"));
        }
        hasher.update(&buf[..n]);
        out.write_all(&buf[..n]).map_err(|e| fail(e.to_string()))?;
    }
    out.sync_all().map_err(|e| fail(e.to_string()))?;
    Ok(hex::encode(hasher.finalize()))
}
fn digest(path: &Path) -> Result<String, MigrationDriverError> {
    protected(path, false)?;
    let mut file = fs::File::open(path)
        .map_err(|e| fail(e.to_string()))?
        .take(MAX_ARCHIVE + 1);
    let mut hash = Sha256::new();
    let mut buf = [0u8; 65536];
    let mut total = 0u64;
    loop {
        let n = file.read(&mut buf).map_err(|e| fail(e.to_string()))?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > MAX_ARCHIVE {
            return Err(fail("archive exceeds limit"));
        }
        hash.update(&buf[..n]);
    }
    Ok(hex::encode(hash.finalize()))
}
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, MigrationDriverError> + Send + 'static,
) -> Result<T, MigrationDriverError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|e| fail(format!("migration I/O task failed: {e}")))?
}
async fn staged_digest(path: PathBuf) -> Result<String, MigrationDriverError> {
    blocking(move || digest(&path)).await
}

fn result(
    id: Uuid,
    checkpoint: &str,
    hash: Option<String>,
    active: bool,
    rolled_back: bool,
) -> MigrationOperationResult {
    MigrationOperationResult {
        plan_id: id,
        checkpoint: checkpoint.into(),
        verified_sha256: hash,
        cutover_active: active,
        rolled_back,
    }
}

pub async fn execute_migration_stage(
    payload: &MigrationStagePayload,
) -> Result<MigrationOperationResult, MigrationDriverError> {
    let _guard = LOCK.lock().await;
    payload
        .validate()
        .map_err(|_| fail("invalid stage request"))?;
    let config = load(payload.plan_id)?;
    protected(&config.source_archive, false)?;
    protected(&config.target_root, true)?;
    if payload.domain != config.domain
        || Path::new(&payload.source_archive_path) != config.source_archive
        || Path::new(&payload.target_document_root) != config.target_root
        || payload.target_database_name != config.target_database
    {
        return Err(fail("stage request differs from trusted inventory"));
    }
    let connection = CloudPanelConnection {
        host: config.ssh_host.clone(),
        port: config.ssh_port,
        user: config.ssh_user.clone(),
        identity_file: config.ssh_identity_file.clone(),
        known_hosts: config.ssh_known_hosts.clone(),
    };
    let sites = extract_cloudpanel_sites(&connection).await.map_err(fail)?;
    if sites
        .iter()
        .filter(|s| s.domain.eq_ignore_ascii_case(&config.domain))
        .count()
        != 1
    {
        return Err(fail("CloudPanel must contain exactly one matching site"));
    }
    let dir = journal_dir(&config, payload.plan_id);
    if dir.exists() {
        let j = journal(&config, payload.plan_id)?;
        if j.archive_sha256 != payload.expected_sha256.to_ascii_lowercase()
            || staged_digest(dir.join("source.tar.gz")).await? != j.archive_sha256
        {
            return Err(fail("existing staged archive does not match"));
        }
        if j.phase != Phase::Staged {
            return Err(fail("existing migration requires reconciliation"));
        }
        return Ok(result(
            payload.plan_id,
            "source_archive_staged",
            Some(j.archive_sha256),
            false,
            false,
        ));
    }
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&dir)
        .map_err(|e| fail(e.to_string()))?;
    let stage_config = config.clone();
    let stage_dir = dir.clone();
    let stage_payload = payload.clone();
    let staged = blocking(move || -> Result<String, MigrationDriverError> {
        let config = stage_config;
        let dir = stage_dir;
        let payload = stage_payload;
        let hash = digest_copy(&config.source_archive, &dir.join("source.tar.gz"))?;
        if hash != payload.expected_sha256.to_ascii_lowercase()
            || digest(&dir.join("source.tar.gz"))? != hash
        {
            return Err(fail("staged archive digest mismatch"));
        }
        let site = sites
            .iter()
            .find(|s| s.domain.eq_ignore_ascii_case(&config.domain))
            .ok_or_else(|| fail("site missing"))?;
        atomic_write(
            &dir.join("cloudpanel-site.json"),
            &serde_json::to_vec(site).map_err(|e| fail(e.to_string()))?,
            0o600,
        )?;
        save(
            &config,
            &Journal {
                plan_id: payload.plan_id,
                domain: config.domain.clone(),
                target_root: config.target_root.clone(),
                previous_root: config.previous_root.clone(),
                archive_sha256: hash.clone(),
                phase: Phase::Staged,
            },
        )?;
        Ok(hash)
    })
    .await;
    match staged {
        Ok(hash) => Ok(result(
            payload.plan_id,
            "source_archive_staged",
            Some(hash),
            false,
            false,
        )),
        Err(error) => {
            let _ = fs::remove_dir_all(&dir);
            Err(error)
        }
    }
}

async fn command(program: &str, args: &[&str]) -> Result<(), MigrationDriverError> {
    let status = tokio::time::timeout(
        Duration::from_secs(30),
        tokio::process::Command::new(program)
            .args(args)
            .env_clear()
            .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true)
            .status(),
    )
    .await
    .map_err(|_| fail("host command timed out"))?
    .map_err(|e| fail(e.to_string()))?;
    if !status.success() {
        return Err(fail(format!("host command exited with {status}")));
    }
    Ok(())
}
async fn reload() -> Result<(), MigrationDriverError> {
    command("/usr/sbin/nginx", &["-t"]).await?;
    command("/usr/bin/systemctl", &["reload", "nginx.service"]).await
}
async fn probe(config: &HostConfig, id: Uuid, target: bool) -> Result<(), MigrationDriverError> {
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| fail("probe client failed"))?;
    let url = format!(
        "{}/fusionpanel-migration-probe-{id}",
        config.probe_origin.trim_end_matches('/')
    );
    let mut response = client
        .get(url)
        .header("host", &config.domain)
        .send()
        .await
        .map_err(|_| fail("probe request failed"))?;
    if !response.status().is_success() {
        return Err(fail("probe returned non-success status"));
    }
    let expected = format!("{}:{id}", if target { "target" } else { "previous" });
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| fail("probe read failed"))?
    {
        if body.len() + chunk.len() > 256 {
            return Err(fail("probe response too large"));
        }
        body.extend_from_slice(&chunk);
    }
    if body != expected.as_bytes() {
        return Err(fail(
            "probe did not prove expected root and application readiness",
        ));
    }
    Ok(())
}
fn set_include(config: &HostConfig, root: &Path) -> Result<(), MigrationDriverError> {
    let mode = fs::metadata(&config.nginx_include)
        .map_err(|e| fail(e.to_string()))?
        .mode()
        & 0o777;
    atomic_write(&config.nginx_include, include(root)?.as_bytes(), mode)
}
async fn restore_previous(
    config: &HostConfig,
    j: &mut Journal,
) -> Result<(), MigrationDriverError> {
    let current = current_include(config)?;
    if current != include(&config.target_root)? && current != include(&config.previous_root)? {
        return Err(fail(
            "Nginx include changed outside migration; manual reconciliation required",
        ));
    }
    j.phase = Phase::RollingBack;
    save(config, j)?;
    set_include(config, &config.previous_root)?;
    reload().await?;
    probe(config, j.plan_id, false).await?;
    j.phase = Phase::RolledBack;
    save(config, j)
}

pub async fn execute_migration_cutover(
    payload: &MigrationCutoverPayload,
) -> Result<MigrationOperationResult, MigrationDriverError> {
    let _guard = LOCK.lock().await;
    payload
        .validate()
        .map_err(|_| fail("invalid cutover request"))?;
    let config = load(payload.plan_id)?;
    protected(&config.target_root, true)?;
    if payload.domain != config.domain
        || Path::new(&payload.target_document_root) != config.target_root
        || Path::new(&payload.previous_document_root) != config.previous_root
    {
        return Err(fail("cutover differs from inventory"));
    }
    let mut j = journal(&config, payload.plan_id)?;
    if j.phase != Phase::Staged || current_include(&config)? != include(&config.previous_root)? {
        return Err(fail(
            "cutover requires staged journal and unchanged previous include",
        ));
    }
    if staged_digest(journal_dir(&config, payload.plan_id).join("source.tar.gz")).await?
        != j.archive_sha256
    {
        return Err(fail("staged archive changed"));
    }
    probe(&config, payload.plan_id, false).await?;
    j.phase = Phase::Switching;
    save(&config, &j)?;
    let switch = async {
        set_include(&config, &config.target_root)?;
        reload().await?;
        probe(&config, payload.plan_id, true).await
    }
    .await;
    if let Err(error) = switch {
        let rollback = restore_previous(&config, &mut j).await;
        return Err(fail(format!(
            "cutover failed: {}; rollback: {}",
            error.message,
            rollback
                .err()
                .map(|e| e.message)
                .unwrap_or_else(|| "verified".into())
        )));
    }
    j.phase = Phase::Active;
    save(&config, &j)?;
    Ok(result(
        payload.plan_id,
        "cutover_completed",
        Some(j.archive_sha256),
        true,
        false,
    ))
}
pub async fn execute_migration_rollback(
    payload: &MigrationRollbackPayload,
) -> Result<MigrationOperationResult, MigrationDriverError> {
    let _guard = LOCK.lock().await;
    payload
        .validate()
        .map_err(|_| fail("invalid rollback request"))?;
    let config = load(payload.plan_id)?;
    if payload.domain != config.domain
        || Path::new(&payload.previous_document_root) != config.previous_root
    {
        return Err(fail("rollback differs from inventory"));
    }
    let mut j = journal(&config, payload.plan_id)?;
    if !matches!(
        j.phase,
        Phase::Active | Phase::Switching | Phase::RollingBack | Phase::RolledBack
    ) {
        return Err(fail("migration has not switched"));
    }
    restore_previous(&config, &mut j).await?;
    Ok(result(
        payload.plan_id,
        "rollback_completed",
        Some(j.archive_sha256),
        false,
        true,
    ))
}

//! Resolve build and Compose jobs through root-owned node inventory.
#![forbid(unsafe_code)]
use crate::build_compose_host::{self as host, BuildConfig, BuildFlavor, ComposeConfig};
use fusionpanel_agent_protocol::{BuildHostAction, BuildHostPayload};
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Inventory {
    node_id: Uuid,
    projects: Vec<Project>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Project {
    tenant_id: Uuid,
    project_id: Uuid,
    git_url: Option<String>,
    flavor: Option<String>,
    builder: Option<String>,
    scratch: Option<PathBuf>,
    build_user: Option<String>,
    compose_file: Option<PathBuf>,
}
fn protected_file(path: &Path) -> bool {
    path.is_absolute()
        && std::fs::canonicalize(path).is_ok_and(|p| p == path)
        && path.ancestors().all(|p| {
            std::fs::symlink_metadata(p).is_ok_and(|m| {
                m.uid() == 0
                    && m.mode() & 0o022 == 0
                    && if p == path { m.is_file() } else { m.is_dir() }
            })
        })
}
fn inventory() -> Result<Inventory, String> {
    let path = PathBuf::from(
        std::env::var_os("FUSIONPANEL_BUILD_INVENTORY").ok_or("build inventory not configured")?,
    );
    if !protected_file(&path)
        || std::fs::metadata(&path)
            .map_err(|_| "invalid inventory")?
            .mode()
            & 0o777
            != 0o600
    {
        return Err("untrusted build inventory".into());
    }
    let file = std::fs::File::open(path).map_err(|_| "cannot read inventory")?;
    let mut bytes = Vec::new();
    file.take(1_048_577)
        .read_to_end(&mut bytes)
        .map_err(|_| "cannot read inventory")?;
    if bytes.len() > 1_048_576 {
        return Err("inventory too large".into());
    }
    let inv: Inventory = serde_json::from_slice(&bytes).map_err(|_| "invalid inventory")?;
    let mut ids = std::collections::HashSet::new();
    if inv.node_id.is_nil()
        || inv
            .projects
            .iter()
            .any(|p| p.tenant_id.is_nil() || p.project_id.is_nil() || !ids.insert(p.project_id))
    {
        return Err("invalid inventory identities".into());
    }
    Ok(inv)
}

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct HelperInput {
    project_id: Uuid,
    git_url: String,
    revision: String,
    scratch: PathBuf,
    flavor: String,
    builder: Option<String>,
}
/// Entry point for the separately installed unprivileged build helper.
pub async fn build_helper(input: HelperInput) -> Result<Value, String> {
    let flavor = match input.flavor.as_str() {
        "nixpacks" if input.builder.is_none() => BuildFlavor::Nixpacks,
        "buildpacks" => BuildFlavor::Buildpacks {
            builder: input.builder.ok_or("missing builder")?,
        },
        _ => return Err("invalid build flavor".into()),
    };
    let image = host::build_git_image(&BuildConfig {
        project_id: input.project_id,
        git_url: input.git_url,
        revision: input.revision,
        scratch: input.scratch,
        flavor,
    })
    .await?;
    Ok(json!({"image_tag":image.tag,"image_id":image.id}))
}
async fn build_as_user(project: Project, revision: String) -> Result<Value, String> {
    let user = project.build_user.ok_or("build user not configured")?;
    if user.is_empty()
        || user == "root"
        || user.len() > 32
        || !user.as_bytes()[0].is_ascii_lowercase()
        || !user
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_-".contains(&b))
    {
        return Err("invalid build account".into());
    }
    let helper = Path::new("/usr/local/bin/fusionpanel-build");
    if !protected_file(helper) {
        return Err("trusted build helper not installed".into());
    }
    let input = HelperInput {
        project_id: project.project_id,
        git_url: project.git_url.ok_or("Git URL not configured")?,
        revision,
        scratch: project.scratch.ok_or("scratch not configured")?,
        flavor: project.flavor.ok_or("build flavor not configured")?,
        builder: project.builder,
    };
    let encoded = serde_json::to_vec(&input).map_err(|_| "invalid helper input")?;
    let mut child = Command::new("/usr/sbin/runuser")
        .env_clear()
        .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
        .args(["-u", &user, "--", "/usr/local/bin/fusionpanel-build"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| "cannot start build helper")?;
    let mut stdin = child.stdin.take().ok_or("missing helper stdin")?;
    let stdout = child.stdout.take().ok_or("missing helper stdout")?;
    let work = async {
        stdin
            .write_all(&encoded)
            .await
            .map_err(|_| "cannot send build input")?;
        drop(stdin);
        let mut bytes = Vec::new();
        stdout
            .take(16385)
            .read_to_end(&mut bytes)
            .await
            .map_err(|_| "cannot read build output")?;
        if bytes.len() > 16384 {
            return Err("build output too large".to_owned());
        }
        if !child
            .wait()
            .await
            .map_err(|_| "cannot wait for build helper")?
            .success()
        {
            return Err("build helper failed".into());
        }
        let value: Value = serde_json::from_slice(&bytes).map_err(|_| "invalid build result")?;
        if !value["image_id"].as_str().is_some_and(|s| {
            s.starts_with("sha256:")
                && s.len() == 71
                && s[7..].bytes().all(|b| b.is_ascii_hexdigit())
        }) {
            return Err("invalid build image ID".into());
        }
        Ok(value)
    };
    match tokio::time::timeout(Duration::from_secs(14460), work).await {
        Ok(result) => result,
        Err(_) => {
            let _ = child.kill().await;
            Err("build helper timed out".into())
        }
    }
}
/// Execute only on the designated node and against its protected inventory.
pub async fn dispatch(node: Uuid, payload: BuildHostPayload) -> Result<Value, String> {
    payload.validate().map_err(|_| "invalid build operation")?;
    if node.is_nil() || payload.node_id != node {
        return Err("node mismatch".into());
    }
    static SLOT: std::sync::OnceLock<std::sync::Arc<tokio::sync::Semaphore>> =
        std::sync::OnceLock::new();
    let _permit = SLOT
        .get_or_init(|| std::sync::Arc::new(tokio::sync::Semaphore::new(1)))
        .clone()
        .try_acquire_owned()
        .map_err(|_| "another build operation is running")?;
    let inv = tokio::task::spawn_blocking(inventory)
        .await
        .map_err(|_| "inventory task failed")??;
    if inv.node_id != node {
        return Err("inventory node mismatch".into());
    }
    let project = inv
        .projects
        .into_iter()
        .find(|p| p.tenant_id == payload.tenant_id && p.project_id == payload.project_id)
        .ok_or("project not found in inventory")?;
    match payload.action {
        BuildHostAction::Build { revision } => build_as_user(project, revision).await,
        BuildHostAction::GpuProbe => {
            let gpus = host::probe_nvidia().await?;
            Ok(
                json!({"gpus":gpus.iter().map(|g|json!({"uuid":g.uuid,"name":g.name,
                "total_mib":g.total_mib,"free_mib":g.free_mib})).collect::<Vec<_>>()}),
            )
        }
        action => {
            let compose = ComposeConfig {
                project_id: project.project_id,
                file: project.compose_file.ok_or("Compose not configured")?,
            };
            match action {
                BuildHostAction::ComposeUp => compose.up().await?,
                BuildHostAction::ComposeSleep => compose.sleep().await?,
                BuildHostAction::ComposeWake => compose.wake().await?,
                BuildHostAction::GpuProbe => return Err("unexpected GPU action".into()),
                BuildHostAction::Build { .. } => return Err("unexpected build action".into()),
            }
            Ok(json!({"status":"completed"}))
        }
    }
}

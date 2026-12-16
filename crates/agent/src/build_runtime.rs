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
    preview_service: Option<String>,
    #[serde(default)]
    podman_preview: Option<crate::podman_host::PreviewSettings>,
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
    // A Podman store and account must belong to one project only.
    for p in inv
        .projects
        .iter()
        .filter(|p| p.flavor.as_deref() == Some("podman-dockerfile"))
    {
        if p.builder.is_some()
            || p.build_user.is_none()
            || p.scratch.is_none()
            || inv.projects.iter().any(|other| {
                other.project_id != p.project_id
                    && (other.build_user == p.build_user
                        || other.scratch == p.scratch
                        || other
                            .podman_preview
                            .as_ref()
                            .zip(p.podman_preview.as_ref())
                            .is_some_and(|(a, b)| a.host_port == b.host_port))
            })
        {
            return Err(
                "Podman requires a dedicated build account, scratch and preview port".into(),
            );
        }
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
    preview: Option<PreviewInput>,
    #[serde(default)]
    podman_preview: Option<crate::podman_host::PreviewSettings>,
    #[serde(default)]
    podman_preview_id: Option<Uuid>,
    #[serde(default)]
    cleanup: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    emit_logs: bool,
}
fn is_false(value: &bool) -> bool {
    !*value
}
impl HelperInput {
    pub fn wants_logs(&self) -> bool {
        self.emit_logs
    }
}
#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct PreviewInput {
    compose_file: PathBuf,
    service: String,
    preview_id: Uuid,
}
fn validate_preview(preview: &PreviewInput) -> Result<(), String> {
    let service = &preview.service;
    if preview.preview_id.is_nil()
        || service.is_empty()
        || service.len() > 63
        || !service.as_bytes()[0].is_ascii_lowercase()
        || !service
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        || !host::protected_file(&preview.compose_file)
    {
        return Err("invalid trusted preview configuration".into());
    }
    Ok(())
}

/// Start a new project in the build user's rootless Docker daemon. The
/// operator-owned Compose file supplies routing and service policy. The
/// generated override pins only the selected service to this build's image.
async fn deploy_preview(
    _project: Uuid,
    scratch: &Path,
    preview: &PreviewInput,
    image: &host::BuiltImage,
) -> Result<(), String> {
    use std::io::Write;
    validate_preview(preview)?;
    let base = preview
        .compose_file
        .to_str()
        .ok_or("invalid Compose path")?;
    let name = format!("fp-{}", preview.preview_id);
    let common = [
        "compose",
        "--env-file",
        "/dev/null",
        "--project-name",
        &name,
        "--file",
        base,
    ];
    let mut existing = common.to_vec();
    existing.extend(["ps", "--all", "--quiet"]);
    if !host::run("docker", &existing, Duration::from_secs(30))
        .await?
        .trim()
        .is_empty()
    {
        return Err("preview project already exists".into());
    }
    let mut config = common.to_vec();
    config.extend(["config", "--format", "json"]);
    let parsed: Value =
        serde_json::from_str(&host::run("docker", &config, Duration::from_secs(30)).await?)
            .map_err(|_| "invalid Compose configuration")?;
    if !parsed["services"]
        .get(&preview.service)
        .is_some_and(Value::is_object)
    {
        return Err("preview service missing from Compose configuration".into());
    }
    let mut override_file =
        tempfile::NamedTempFile::new_in(scratch).map_err(|_| "cannot create preview override")?;
    let mut services = serde_json::Map::new();
    services.insert(
        preview.service.clone(),
        json!({"image":image.tag,"pull_policy":"never"}),
    );
    serde_json::to_writer(&mut override_file, &json!({"services":services}))
        .map_err(|_| "cannot write preview override")?;
    override_file
        .flush()
        .map_err(|_| "cannot flush preview override")?;
    let override_path = override_file
        .path()
        .to_str()
        .ok_or("invalid override path")?;
    let mut args = common.to_vec();
    args.extend(["--file", override_path]);
    let mut up = args.clone();
    up.extend([
        "up",
        "--detach",
        "--wait",
        "--wait-timeout",
        "120",
        "--no-build",
        "--pull",
        "never",
    ]);
    let started: Result<(), String> = async {
        host::run("docker", &up, Duration::from_secs(180)).await?;
        let mut ps = args.clone();
        ps.extend(["ps", "--all", "--quiet", &preview.service]);
        let ids = host::run("docker", &ps, Duration::from_secs(30)).await?;
        let ids: Vec<_> = ids.lines().filter(|s| !s.is_empty()).collect();
        if ids.is_empty() {
            return Err("preview service not running".into());
        }
        for id in ids {
            if id.len() < 12 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err("invalid preview container ID".into());
            }
            let actual = host::run(
                "docker",
                &["inspect", "--format", "{{.Image}} {{.State.Running}}", id],
                Duration::from_secs(30),
            )
            .await?;
            if actual.trim() != format!("{} true", image.id) {
                return Err("preview image or running state mismatch".into());
            }
        }
        Ok(())
    }
    .await;
    if let Err(error) = started {
        args.extend(["down", "--remove-orphans"]);
        let cleaned = host::run("docker", &args, Duration::from_secs(180))
            .await
            .is_ok();
        return Err(format!(
            "{error}; preview cleanup {}",
            if cleaned { "completed" } else { "unconfirmed" }
        ));
    }
    Ok(())
}

async fn remove_preview(preview: &PreviewInput) -> Result<Value, String> {
    validate_preview(preview)?;
    let uid = host::run("id", &["-u"], Duration::from_secs(5))
        .await?
        .trim()
        .parse::<u32>()
        .map_err(|_| "cannot determine build account")?;
    host::require_rootless_build_daemon(uid).await?;
    let base = preview
        .compose_file
        .to_str()
        .ok_or("invalid Compose path")?;
    let name = format!("fp-{}", preview.preview_id);
    let common = [
        "compose",
        "--env-file",
        "/dev/null",
        "--project-name",
        &name,
        "--file",
        base,
    ];
    let mut ps = common.to_vec();
    ps.extend(["ps", "--all", "--quiet"]);
    if host::run("docker", &ps, Duration::from_secs(30))
        .await?
        .trim()
        .is_empty()
    {
        // Idempotent after a previously successful removal.
        return Ok(json!({"preview_removed":true}));
    }
    let mut down = common.to_vec();
    down.extend(["down", "--remove-orphans"]);
    host::run("docker", &down, Duration::from_secs(180)).await?;
    if !host::run("docker", &ps, Duration::from_secs(30))
        .await?
        .trim()
        .is_empty()
    {
        return Err("preview cleanup unconfirmed".into());
    }
    Ok(json!({"preview_removed":true}))
}

/// Entry point for the separately installed unprivileged build helper.
pub async fn build_helper(input: HelperInput) -> Result<Value, String> {
    build_helper_with_logs(input, None).await
}

pub async fn build_helper_with_logs(
    input: HelperInput,
    logs: Option<crate::build_logs::BuildLogSender>,
) -> Result<Value, String> {
    if input.flavor == "podman-dockerfile" {
        if input.builder.is_some() || input.preview.is_some() {
            return Err("invalid Podman helper configuration".into());
        }
        if input.cleanup {
            return crate::podman_host::remove(
                &input.scratch,
                input.project_id,
                input
                    .podman_preview_id
                    .ok_or("missing Podman preview identity")?,
            )
            .await;
        }
        let preview = match (input.podman_preview.as_ref(), input.podman_preview_id) {
            (Some(settings), Some(id)) => Some((settings, id)),
            (_, None) => None,
            _ => return Err("Podman preview not configured".into()),
        };
        return crate::podman_host::build_with_logs(
            &crate::podman_host::Config {
                project_id: input.project_id,
                git_url: &input.git_url,
                revision: &input.revision,
                scratch: &input.scratch,
                preview,
            },
            logs,
        )
        .await;
    }
    if input.podman_preview.is_some() || input.podman_preview_id.is_some() {
        return Err("unexpected Podman helper configuration".into());
    }
    if input.cleanup {
        let preview = input
            .preview
            .as_ref()
            .ok_or("missing preview cleanup configuration")?;
        return remove_preview(preview).await;
    }
    let preview = input.preview;
    let scratch = input.scratch.clone();
    let project_id = input.project_id;
    if let Some(ref p) = preview {
        validate_preview(p)?;
    }
    let flavor = match input.flavor.as_str() {
        "nixpacks" if input.builder.is_none() => BuildFlavor::Nixpacks,
        "buildpacks" => BuildFlavor::Buildpacks {
            builder: input.builder.ok_or("missing builder")?,
        },
        _ => return Err("invalid build flavor".into()),
    };
    let image = host::build_git_image_with_logs(
        &BuildConfig {
            project_id: input.project_id,
            git_url: input.git_url,
            revision: input.revision,
            scratch: input.scratch,
            flavor,
        },
        logs,
    )
    .await?;
    if let Some(preview) = preview {
        if let Err(error) = deploy_preview(project_id, &scratch, &preview, &image).await {
            let removed = host::run(
                "docker",
                &["image", "rm", &image.tag],
                Duration::from_secs(30),
            )
            .await
            .is_ok();
            return Err(format!(
                "{error}; image cleanup {}",
                if removed { "completed" } else { "unconfirmed" }
            ));
        }
        Ok(json!({"image_tag":image.tag,"image_id":image.id,"preview_running":true}))
    } else {
        Ok(json!({"image_tag":image.tag,"image_id":image.id}))
    }
}
async fn build_as_user(
    project: Project,
    revision: String,
    preview: Option<Uuid>,
    cleanup: bool,
    logs: Option<crate::build_logs::BuildLogSender>,
) -> Result<Value, String> {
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
    let flavor = project.flavor.ok_or("build flavor not configured")?;
    let podman_preview_id = if flavor == "podman-dockerfile" {
        preview
    } else {
        None
    };
    let preview = if flavor == "podman-dockerfile" {
        None
    } else if let Some(preview_id) = preview {
        Some(PreviewInput {
            compose_file: project
                .compose_file
                .ok_or("preview Compose not configured")?,
            service: project
                .preview_service
                .ok_or("preview service not configured")?,
            preview_id,
        })
    } else {
        None
    };
    let input = HelperInput {
        project_id: project.project_id,
        git_url: project.git_url.ok_or("Git URL not configured")?,
        revision,
        scratch: project.scratch.ok_or("scratch not configured")?,
        flavor,
        builder: project.builder,
        preview,
        podman_preview: if podman_preview_id.is_some() {
            Some(
                project
                    .podman_preview
                    .ok_or("Podman preview not configured")?,
            )
        } else {
            None
        },
        podman_preview_id,
        cleanup,
        emit_logs: logs.is_some(),
    };
    let encoded = serde_json::to_vec(&input).map_err(|_| "invalid helper input")?;
    let mut child = Command::new("/usr/sbin/runuser")
        .env_clear()
        .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
        .args(["-u", &user, "--", "/usr/local/bin/fusionpanel-build"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(if logs.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| "cannot start build helper")?;
    let mut stdin = child.stdin.take().ok_or("missing helper stdin")?;
    let stdout = child.stdout.take().ok_or("missing helper stdout")?;
    let stderr = child.stderr.take();
    let work = async {
        stdin
            .write_all(&encoded)
            .await
            .map_err(|_| "cannot send build input")?;
        drop(stdin);
        let read_output = async {
            let mut bytes = Vec::new();
            stdout
                .take(16385)
                .read_to_end(&mut bytes)
                .await
                .map_err(|_| "cannot read build output")?;
            Ok::<_, String>(bytes)
        };
        let read_logs = async {
            if let (Some(stderr), Some(sender)) = (stderr, logs) {
                crate::build_logs::forward_frames(stderr, sender).await?;
            }
            Ok::<_, String>(())
        };
        let (bytes, ()) = tokio::try_join!(read_output, read_logs)?;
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
        if cleanup && value["preview_removed"] == true {
            return Ok(value);
        }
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
    dispatch_with_logs(node, payload, None).await
}

/// Deliver bounded best-effort build output while the operation is running.
pub async fn dispatch_with_logs(
    node: Uuid,
    payload: BuildHostPayload,
    logs: Option<crate::build_logs::BuildLogSender>,
) -> Result<Value, String> {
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
    if matches!(
        &payload.action,
        BuildHostAction::Build { .. } | BuildHostAction::BuildPreview { .. }
    ) {
        let flavor = project
            .flavor
            .as_deref()
            .ok_or("build flavor not configured")?;
        match payload.build_system.as_deref() {
            Some(requested) if requested == flavor => {}
            None if matches!(flavor, "nixpacks" | "buildpacks") => {}
            _ => return Err("build system does not match protected inventory".into()),
        }
    }
    match payload.action {
        BuildHostAction::Build { revision } => {
            build_as_user(project, revision, None, false, logs).await
        }
        BuildHostAction::BuildPreview {
            revision,
            preview_id,
        } => build_as_user(project, revision, Some(preview_id), false, logs).await,
        BuildHostAction::PreviewDown { preview_id } => {
            build_as_user(project, String::new(), Some(preview_id), true, logs).await
        }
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
                BuildHostAction::Build { .. }
                | BuildHostAction::BuildPreview { .. }
                | BuildHostAction::PreviewDown { .. } => {
                    return Err("unexpected build action".into())
                }
            }
            Ok(json!({"status":"completed"}))
        }
    }
}

#[cfg(test)]
mod hosted_webhook_tests {
    use super::*;
    use fusionpanel_agent_protocol::{Operation, Request};
    use std::path::PathBuf;

    /// A hosted-only adapter for an API-claimed job. This deliberately does not
    /// qualify the protected inventory, runuser or the production worker.
    #[tokio::test]
    #[ignore = "requires hosted API, HTTPS Git fixture and rootless Podman"]
    async fn execute_claimed_preview() {
        assert_eq!(std::env::var("GITHUB_ACTIONS").unwrap(), "true");
        assert_eq!(
            std::env::var("RUNNER_ENVIRONMENT").unwrap(),
            "github-hosted"
        );
        let env = |name| std::env::var(name).unwrap();
        let claim: Value =
            serde_json::from_slice(&std::fs::read(env("FP_S43_CLAIM_FILE")).unwrap()).unwrap();
        let request: Request = serde_json::from_value(claim["payload"].clone()).unwrap();
        request.validate().unwrap();
        let Operation::BuildHost(payload) = request.operation else {
            panic!("expected a host build");
        };
        assert_eq!(
            payload.tenant_id,
            Uuid::parse_str(&env("FP_S43_TENANT")).unwrap()
        );
        assert_eq!(
            payload.node_id,
            Uuid::parse_str(&env("FP_S43_NODE")).unwrap()
        );
        assert_eq!(
            payload.project_id,
            Uuid::parse_str(&env("FP_S43_PROJECT")).unwrap()
        );
        let scratch = PathBuf::from(env("FP_S43_SCRATCH"));
        let result = match payload.action {
            BuildHostAction::BuildPreview {
                revision,
                preview_id,
            } => {
                assert_eq!(payload.build_system.as_deref(), Some("podman-dockerfile"));
                assert_eq!(revision, env("FP_S43_REVISION"));
                assert_eq!(preview_id, request.request_id);
                let settings = crate::podman_host::PreviewSettings {
                    host_port: env("FP_S43_PORT").parse().unwrap(),
                    container_port: 8080,
                };
                crate::podman_host::build_with_fixture_ca(
                    &crate::podman_host::Config {
                        project_id: payload.project_id,
                        git_url: &env("FP_S43_GIT_URL"),
                        revision: &revision,
                        scratch: &scratch,
                        preview: Some((&settings, preview_id)),
                    },
                    &PathBuf::from(env("FP_S43_CA")),
                )
                .await
                .unwrap()
            }
            BuildHostAction::PreviewDown { preview_id } => {
                assert_eq!(preview_id, request.request_id);
                crate::podman_host::remove(&scratch, payload.project_id, preview_id)
                    .await
                    .unwrap()
            }
            _ => panic!("unexpected host action"),
        };
        std::fs::write(
            env("FP_S43_RESULT_FILE"),
            serde_json::to_vec(&result).unwrap(),
        )
        .unwrap();
    }
}

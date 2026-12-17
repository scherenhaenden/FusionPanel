#![forbid(unsafe_code)]

use crate::container_driver::{ContainerDriverError, DockerRunner, SystemDockerRunner};
use async_trait::async_trait;
use fusionpanel_agent_protocol::{
    DeploymentOperationResult, DeploymentPromotePayload, DeploymentRollbackPayload,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::process::Command;
use uuid::Uuid;

const DEFAULT_DEPLOY_STATE_DIR: &str = "/var/lib/fusionpanel/deployments/state";
const DEFAULT_DEPLOY_ROUTES_DIR: &str = "/var/lib/fusionpanel/deployments/routes";

#[derive(Debug, Clone)]
pub struct DeployDriverConfig {
    pub state_dir: PathBuf,
    pub routes_dir: PathBuf,
    pub reload_cmd: Option<String>,
    pub health_attempts: usize,
    pub health_interval_ms: u64,
}

impl DeployDriverConfig {
    pub fn from_env() -> Self {
        Self {
            state_dir: env_path("FUSIONPANEL_DEPLOY_STATE_DIR", DEFAULT_DEPLOY_STATE_DIR),
            routes_dir: env_path("FUSIONPANEL_DEPLOY_ROUTES_DIR", DEFAULT_DEPLOY_ROUTES_DIR),
            reload_cmd: std::env::var("FUSIONPANEL_DEPLOY_RELOAD_CMD")
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty()),
            health_attempts: 15,
            health_interval_ms: 400,
        }
    }
}

fn env_path(name: &str, default: &str) -> PathBuf {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(default))
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct LocalProjectState {
    active_revision_id: Option<Uuid>,
    active_revision_number: Option<u64>,
    active_container_name: Option<String>,
    active_host_port: Option<u16>,
    active_digest: Option<String>,
    retained_container_name: Option<String>,
    in_flight_container_name: Option<String>,
    #[serde(default)]
    route_uncertain: bool,
}

#[derive(Debug, Clone)]
pub struct DeployError {
    pub message: String,
    pub uncertain: bool,
}

impl DeployError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            uncertain: false,
        }
    }

    fn uncertain(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            uncertain: true,
        }
    }
}

#[async_trait]
pub trait HealthProbe: Send + Sync {
    async fn check(&self, host_port: u16, health_path: &str) -> Result<(), String>;
}

pub struct HttpHealthProbe {
    client: reqwest::Client,
}

impl Default for HttpHealthProbe {
    fn default() -> Self {
        Self::new()
    }
}

impl HttpHealthProbe {
    pub fn new() -> Self {
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(2))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self { client }
    }
}

#[async_trait]
impl HealthProbe for HttpHealthProbe {
    async fn check(&self, host_port: u16, health_path: &str) -> Result<(), String> {
        let url = format!("http://127.0.0.1:{host_port}{health_path}");
        let resp = self
            .client
            .get(&url)
            .send()
            .await
            .map_err(|e| format!("health request failed: {e}"))?;
        if resp.status().is_success() || resp.status().is_redirection() {
            Ok(())
        } else {
            Err(format!("health endpoint returned status {}", resp.status()))
        }
    }
}

#[async_trait]
pub trait RouteSwitcher: Send + Sync {
    async fn switch_route(
        &self,
        domain: &str,
        host_port: u16,
        previous_port: Option<u16>,
    ) -> Result<(), DeployError>;
}

pub struct FileRouteSwitcher {
    routes_dir: PathBuf,
    reload_cmd: Option<String>,
}

#[async_trait]
impl RouteSwitcher for FileRouteSwitcher {
    async fn switch_route(
        &self,
        domain: &str,
        host_port: u16,
        previous_port: Option<u16>,
    ) -> Result<(), DeployError> {
        fs::create_dir_all(&self.routes_dir)
            .map_err(|e| DeployError::new(format!("failed to create routes dir: {e}")))?;
        let safe_domain = domain.replace(['/', '\\'], "_");
        let route_file = self.routes_dir.join(format!("{safe_domain}.upstream"));
        let tmp_file = self.routes_dir.join(format!("{safe_domain}.upstream.tmp"));
        let prev_content = fs::read_to_string(&route_file).ok();

        let new_content = format!("server 127.0.0.1:{host_port};\n");
        fs::write(&tmp_file, &new_content)
            .map_err(|e| DeployError::new(format!("failed to stage upstream route: {e}")))?;
        fs::rename(&tmp_file, &route_file)
            .map_err(|e| DeployError::new(format!("failed to switch upstream route: {e}")))?;

        if let Some(cmd_str) = &self.reload_cmd {
            let parts: Vec<&str> = cmd_str.split_whitespace().collect();
            if !parts.is_empty() {
                let res = Command::new(parts[0]).args(&parts[1..]).output().await;
                let failed = match &res {
                    Ok(out) => !out.status.success(),
                    Err(_) => true,
                };
                if failed {
                    let restore_res = match (prev_content, previous_port) {
                        (Some(old), _) => fs::write(&route_file, old),
                        (None, Some(old_port)) => {
                            fs::write(&route_file, format!("server 127.0.0.1:{old_port};\n"))
                        }
                        (None, None) => fs::remove_file(&route_file),
                    };
                    if restore_res.is_err() {
                        return Err(DeployError::uncertain(
                            "route reload failed and previous route could not be restored",
                        ));
                    }
                    // A failed command may still have changed the live proxy.
                    // Confirm the restored configuration was actually reloaded.
                    let restored_reload = Command::new(parts[0]).args(&parts[1..]).output().await;
                    if !matches!(restored_reload, Ok(ref output) if output.status.success()) {
                        return Err(DeployError::uncertain(
                            "route reload and recovery reload failed; live route requires reconciliation",
                        ));
                    }
                    return Err(DeployError::new(
                        "route reload failed; previous route restored",
                    ));
                }
            }
        }
        Ok(())
    }
}

pub async fn execute_deployment_promote(
    node_id: &str,
    payload: &DeploymentPromotePayload,
) -> Result<DeploymentOperationResult, DeployError> {
    let cfg = DeployDriverConfig::from_env();
    let runner: Arc<dyn DockerRunner> = Arc::new(SystemDockerRunner);
    let probe = HttpHealthProbe::new();
    let switcher = FileRouteSwitcher {
        routes_dir: cfg.routes_dir.clone(),
        reload_cmd: cfg.reload_cmd.clone(),
    };
    execute_promote_with_deps(node_id, payload, &cfg, runner.as_ref(), &probe, &switcher).await
}

pub async fn execute_deployment_rollback(
    node_id: &str,
    payload: &DeploymentRollbackPayload,
) -> Result<DeploymentOperationResult, DeployError> {
    let cfg = DeployDriverConfig::from_env();
    let runner: Arc<dyn DockerRunner> = Arc::new(SystemDockerRunner);
    let probe = HttpHealthProbe::new();
    let switcher = FileRouteSwitcher {
        routes_dir: cfg.routes_dir.clone(),
        reload_cmd: cfg.reload_cmd.clone(),
    };
    execute_rollback_with_deps(node_id, payload, &cfg, runner.as_ref(), &probe, &switcher).await
}

/// Reject image-declared volumes before starting or removing any container.
/// Blue-green candidates must not silently acquire writable anonymous volumes.
async fn require_volume_free_image(
    runner: &dyn DockerRunner,
    image: &str,
) -> Result<(), DeployError> {
    if !fusionpanel_agent_protocol::valid_pinned_image_ref(image) {
        return Err(DeployError::new("deployment requires a pinned image"));
    }
    let inspect = || {
        vec![
            "image".to_string(),
            "inspect".to_string(),
            image.to_string(),
        ]
    };
    let run = |args: Vec<String>| async move { runner.run(&args).await };
    let mut output = run(inspect())
        .await
        .map_err(|_| DeployError::new("cannot inspect deployment image"))?;
    if !output.success {
        // Preserve the existing ability to deploy a pinned image not yet cached.
        let pulled = run(vec!["pull".into(), image.to_string()])
            .await
            .map_err(|_| DeployError::new("cannot pull deployment image"))?;
        if !pulled.success {
            return Err(DeployError::new("cannot pull deployment image"));
        }
        output = run(inspect())
            .await
            .map_err(|_| DeployError::new("cannot inspect deployment image"))?;
    }
    if !output.success {
        return Err(DeployError::new("cannot inspect deployment image"));
    }
    let images: serde_json::Value = serde_json::from_str(&output.stdout)
        .map_err(|_| DeployError::new("invalid deployment image inspection"))?;
    let images = images
        .as_array()
        .filter(|v| v.len() == 1)
        .ok_or_else(|| DeployError::new("invalid deployment image inspection"))?;
    let config = images[0]
        .get("Config")
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| DeployError::new("invalid deployment image configuration"))?;
    match config.get("Volumes") {
        None | Some(serde_json::Value::Null) => Ok(()),
        Some(serde_json::Value::Object(volumes)) if volumes.is_empty() => Ok(()),
        Some(serde_json::Value::Object(_)) => Err(DeployError::new(
            "image-declared volumes are unsafe for blue-green deployment; active revision preserved",
        )),
        _ => Err(DeployError::new("invalid deployment image volumes")),
    }
}

pub async fn execute_promote_with_deps(
    node_id: &str,
    payload: &DeploymentPromotePayload,
    cfg: &DeployDriverConfig,
    runner: &dyn DockerRunner,
    probe: &dyn HealthProbe,
    switcher: &dyn RouteSwitcher,
) -> Result<DeploymentOperationResult, DeployError> {
    let mut state = load_state(&cfg.state_dir, payload.project_id)?;
    if state.route_uncertain {
        return Err(DeployError::uncertain(
            "live route requires reconciliation before another deployment",
        ));
    }

    // Duplicate job idempotency check
    if state.active_revision_id == Some(payload.revision_id) {
        if let Some(port) = state.active_host_port {
            if probe.check(port, &payload.health_path).await.is_ok() {
                return Ok(DeploymentOperationResult {
                    project_id: payload.project_id,
                    revision_id: payload.revision_id,
                    revision_number: payload.revision_number,
                    active_container_name: payload.container_name.clone(),
                    active_host_port: port,
                    image_digest: payload.image_digest.clone(),
                    route_switched: payload.site_domain.is_some(),
                    previous_retained: state.retained_container_name.is_some(),
                    uncertain: false,
                });
            }
        }
    }

    require_volume_free_image(runner, &payload.image_digest).await?;

    // Clean up any interrupted in-flight candidate from a prior crash
    if let Some(stale) = state.in_flight_container_name.take() {
        if state.active_container_name.as_deref() != Some(stale.as_str()) {
            let _ = remove_container_force(runner, &stale).await;
            save_state(&cfg.state_dir, payload.project_id, &state)?;
        }
    }

    let candidate_port = allocate_loopback_port()?;
    state.in_flight_container_name = Some(payload.container_name.clone());
    save_state(&cfg.state_dir, payload.project_id, &state)?;

    let _ = remove_container_force(runner, &payload.container_name).await;
    if let Err(err) = start_revision_container(
        node_id,
        runner,
        payload.project_id,
        payload.tenant_id,
        &payload.container_name,
        &payload.image_digest,
        candidate_port,
        payload.container_port,
        &payload.resources,
        &payload.env,
    )
    .await
    {
        let _ = remove_container_force(runner, &payload.container_name).await;
        state.in_flight_container_name = None;
        let _ = save_state(&cfg.state_dir, payload.project_id, &state);
        return Err(DeployError::new(format!(
            "failed to stage candidate: {err}"
        )));
    }

    if let Err(err) = wait_for_health(probe, candidate_port, &payload.health_path, cfg).await {
        let _ = remove_container_force(runner, &payload.container_name).await;
        state.in_flight_container_name = None;
        let _ = save_state(&cfg.state_dir, payload.project_id, &state);
        return Err(DeployError::new(format!(
            "candidate failed health check ({err}); active revision preserved"
        )));
    }

    let mut route_switched = false;
    if let Some(domain) = payload.site_domain.as_deref() {
        if let Err(err) = switcher
            .switch_route(domain, candidate_port, state.active_host_port)
            .await
        {
            if err.uncertain {
                // Both revisions may still receive traffic. Preserve both until
                // an operator reconciles the live route and durable state.
                state.route_uncertain = true;
                if save_state(&cfg.state_dir, payload.project_id, &state).is_err() {
                    return Err(DeployError::uncertain(
                        "live route and deployment state require reconciliation",
                    ));
                }
                return Err(err);
            }
            let _ = remove_container_force(runner, &payload.container_name).await;
            state.in_flight_container_name = None;
            let _ = save_state(&cfg.state_dir, payload.project_id, &state);
            return Err(err);
        }
        route_switched = true;
    }

    // Retain prior active container (stopped to free its port) and prune older retained container
    let old_retained = state.retained_container_name.take();
    let prev_active = state
        .active_container_name
        .clone()
        .or_else(|| payload.previous_container_name.clone())
        .filter(|name| name != &payload.container_name);
    if let Some(ref prev_name) = prev_active {
        let _ = runner.run(&["stop".to_string(), prev_name.clone()]).await;
        state.retained_container_name = Some(prev_name.clone());
    }
    if let Some(older) = old_retained {
        if Some(older.as_str()) != prev_active.as_deref() && older != payload.container_name {
            let _ = remove_container_force(runner, &older).await;
        }
    }

    state.active_revision_id = Some(payload.revision_id);
    state.active_revision_number = Some(payload.revision_number);
    state.active_container_name = Some(payload.container_name.clone());
    state.active_host_port = Some(candidate_port);
    state.active_digest = Some(payload.image_digest.clone());
    state.in_flight_container_name = None;
    save_state(&cfg.state_dir, payload.project_id, &state)?;

    Ok(DeploymentOperationResult {
        project_id: payload.project_id,
        revision_id: payload.revision_id,
        revision_number: payload.revision_number,
        active_container_name: payload.container_name.clone(),
        active_host_port: candidate_port,
        image_digest: payload.image_digest.clone(),
        route_switched,
        previous_retained: state.retained_container_name.is_some(),
        uncertain: false,
    })
}

pub async fn execute_rollback_with_deps(
    node_id: &str,
    payload: &DeploymentRollbackPayload,
    cfg: &DeployDriverConfig,
    runner: &dyn DockerRunner,
    probe: &dyn HealthProbe,
    switcher: &dyn RouteSwitcher,
) -> Result<DeploymentOperationResult, DeployError> {
    let promote_equiv = DeploymentPromotePayload {
        project_id: payload.project_id,
        tenant_id: payload.tenant_id,
        node_id: payload.node_id,
        revision_id: payload.target_revision_id,
        revision_number: payload.target_revision_number,
        project_name: payload.project_name.clone(),
        container_name: payload.container_name.clone(),
        image_digest: payload.image_digest.clone(),
        container_port: payload.container_port,
        health_path: payload.health_path.clone(),
        resources: payload.resources,
        env: payload.env.clone(),
        site_id: payload.site_id,
        site_domain: payload.site_domain.clone(),
        previous_revision_number: payload.current_revision_number,
        previous_container_name: None,
    };
    execute_promote_with_deps(node_id, &promote_equiv, cfg, runner, probe, switcher).await
}

async fn wait_for_health(
    probe: &dyn HealthProbe,
    host_port: u16,
    health_path: &str,
    cfg: &DeployDriverConfig,
) -> Result<(), String> {
    let mut last_err = "health check did not succeed".to_string();
    for attempt in 0..cfg.health_attempts.max(1) {
        match probe.check(host_port, health_path).await {
            Ok(()) => return Ok(()),
            Err(err) => last_err = err,
        }
        if attempt + 1 < cfg.health_attempts {
            tokio::time::sleep(Duration::from_millis(cfg.health_interval_ms)).await;
        }
    }
    Err(last_err)
}

#[allow(clippy::too_many_arguments)]
async fn start_revision_container(
    node_id: &str,
    runner: &dyn DockerRunner,
    project_id: Uuid,
    tenant_id: Uuid,
    container_name: &str,
    image_digest: &str,
    host_port: u16,
    container_port: u16,
    resources: &fusionpanel_agent_protocol::ContainerResourceLimits,
    env: &BTreeMap<String, String>,
) -> Result<(), ContainerDriverError> {
    let mut args: Vec<String> = vec![
        "run".to_string(),
        "-d".to_string(),
        "--name".to_string(),
        container_name.to_string(),
        "--restart".to_string(),
        "unless-stopped".to_string(),
        "-p".to_string(),
        format!("127.0.0.1:{host_port}:{container_port}"),
        "--cpus".to_string(),
        format!("{:.3}", f64::from(resources.cpu_millicores) / 1000.0),
        "--memory".to_string(),
        format!("{}b", resources.memory_bytes),
        "--label".to_string(),
        "fusionpanel.managed=true".to_string(),
        "--label".to_string(),
        format!("fusionpanel.node_id={node_id}"),
        "--label".to_string(),
        format!("fusionpanel.tenant_id={tenant_id}"),
        "--label".to_string(),
        format!("fusionpanel.deployment_project_id={project_id}"),
    ];
    for (k, v) in env {
        args.push("-e".to_string());
        args.push(format!("{k}={v}"));
    }
    args.push(image_digest.to_string());
    let out = runner.run(&args).await?;
    if !out.success {
        return Err(ContainerDriverError::Engine(out.stderr));
    }
    Ok(())
}

async fn remove_container_force(
    runner: &dyn DockerRunner,
    name: &str,
) -> Result<(), ContainerDriverError> {
    let _ = runner
        .run(&["rm".to_string(), "-f".to_string(), name.to_string()])
        .await?;
    Ok(())
}

fn allocate_loopback_port() -> Result<u16, DeployError> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| DeployError::new(format!("failed to allocate loopback port: {e}")))?;
    let port = listener
        .local_addr()
        .map_err(|e| DeployError::new(format!("failed to inspect allocated port: {e}")))?
        .port();
    Ok(port)
}

fn load_state(dir: &Path, project_id: Uuid) -> Result<LocalProjectState, DeployError> {
    let path = dir.join(format!("{project_id}.json"));
    if !path.exists() {
        return Ok(LocalProjectState::default());
    }
    let raw = fs::read_to_string(&path)
        .map_err(|e| DeployError::new(format!("failed to read deploy state: {e}")))?;
    serde_json::from_str(&raw)
        .map_err(|e| DeployError::new(format!("failed to parse deploy state: {e}")))
}

fn save_state(dir: &Path, project_id: Uuid, state: &LocalProjectState) -> Result<(), DeployError> {
    fs::create_dir_all(dir)
        .map_err(|e| DeployError::new(format!("failed to create deploy state dir: {e}")))?;
    let path = dir.join(format!("{project_id}.json"));
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let tmp = dir.join(format!(".{project_id}-{}.tmp", Uuid::new_v4()));
    let encoded = serde_json::to_vec_pretty(state)
        .map_err(|e| DeployError::new(format!("failed to encode deploy state: {e}")))?;
    let result = (|| -> Result<(), std::io::Error> {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)?;
        file.write_all(&encoded)?;
        file.sync_all()?;
        fs::rename(&tmp, &path)?;
        fs::File::open(dir)?.sync_all()
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result.map_err(|e| DeployError::new(format!("failed to commit deploy state: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::container_driver::DockerOutput;
    use fusionpanel_agent_protocol::ContainerResourceLimits;
    use std::sync::Mutex;
    use tempfile::TempDir;

    struct MockDocker {
        commands: Mutex<Vec<Vec<String>>>,
    }

    impl MockDocker {
        fn new() -> Self {
            Self {
                commands: Mutex::new(Vec::new()),
            }
        }
    }

    #[async_trait]
    impl DockerRunner for MockDocker {
        async fn run(&self, args: &[String]) -> Result<DockerOutput, ContainerDriverError> {
            self.commands.lock().unwrap().push(args.to_vec());
            Ok(DockerOutput {
                success: true,
                stdout: if args.first().is_some_and(|s| s == "image") {
                    r#"[{"Config":{"Volumes":null}}]"#.to_string()
                } else {
                    "ok\n".to_string()
                },
                stderr: String::new(),
            })
        }
    }

    struct MockHealth {
        fail: bool,
    }

    #[async_trait]
    impl HealthProbe for MockHealth {
        async fn check(&self, _host_port: u16, _health_path: &str) -> Result<(), String> {
            if self.fail {
                Err("unhealthy 503".to_string())
            } else {
                Ok(())
            }
        }
    }

    struct MockSwitch {
        fail: bool,
        calls: Mutex<Vec<(String, u16, Option<u16>)>>,
    }

    impl MockSwitch {
        fn new(fail: bool) -> Self {
            Self {
                fail,
                calls: Mutex::new(Vec::new()),
            }
        }
    }

    #[async_trait]
    impl RouteSwitcher for MockSwitch {
        async fn switch_route(
            &self,
            domain: &str,
            host_port: u16,
            previous_port: Option<u16>,
        ) -> Result<(), DeployError> {
            self.calls
                .lock()
                .unwrap()
                .push((domain.to_string(), host_port, previous_port));
            if self.fail {
                Err(DeployError::new(
                    "nginx reload failed; previous route restored",
                ))
            } else {
                Ok(())
            }
        }
    }

    struct UncertainSwitch;

    #[async_trait]
    impl RouteSwitcher for UncertainSwitch {
        async fn switch_route(
            &self,
            _domain: &str,
            _host_port: u16,
            _previous_port: Option<u16>,
        ) -> Result<(), DeployError> {
            Err(DeployError::uncertain("proxy state unknown"))
        }
    }

    fn sample_promote(project_id: Uuid, rev: u64) -> DeploymentPromotePayload {
        DeploymentPromotePayload {
            project_id,
            tenant_id: Uuid::new_v4(),
            node_id: Uuid::new_v4(),
            revision_id: Uuid::new_v4(),
            revision_number: rev,
            project_name: "demo".to_string(),
            container_name: format!("fp-dep-demo-r{rev}"),
            image_digest: format!("ghcr.io/fusionpanel/app@sha256:{}", "a".repeat(64)),
            container_port: 8080,
            health_path: "/health".to_string(),
            resources: ContainerResourceLimits {
                cpu_millicores: 500,
                memory_bytes: 256 * 1024 * 1024,
                pids_limit: Some(256),
            },
            env: BTreeMap::new(),
            site_id: Some(Uuid::new_v4()),
            site_domain: Some("app.example.test".to_string()),
            previous_revision_number: None,
            previous_container_name: None,
        }
    }

    fn test_cfg(dir: &TempDir) -> DeployDriverConfig {
        DeployDriverConfig {
            state_dir: dir.path().join("state"),
            routes_dir: dir.path().join("routes"),
            reload_cmd: None,
            health_attempts: 2,
            health_interval_ms: 10,
        }
    }

    #[tokio::test]
    async fn uncertain_route_preserves_candidate_and_blocks_replay() {
        let dir = TempDir::new().unwrap();
        let cfg = test_cfg(&dir);
        let project_id = Uuid::new_v4();
        let docker = MockDocker::new();
        let rev1 = sample_promote(project_id, 1);
        let rev2 = sample_promote(project_id, 2);
        let health = MockHealth { fail: false };
        execute_promote_with_deps(
            "node-1",
            &rev1,
            &cfg,
            &docker,
            &health,
            &MockSwitch::new(false),
        )
        .await
        .unwrap();
        let error =
            execute_promote_with_deps("node-1", &rev2, &cfg, &docker, &health, &UncertainSwitch)
                .await
                .unwrap_err();
        assert!(error.uncertain);
        let state = load_state(&cfg.state_dir, project_id).unwrap();
        assert!(state.route_uncertain);
        assert_eq!(state.active_revision_id, Some(rev1.revision_id));
        assert_eq!(
            state.in_flight_container_name.as_deref(),
            Some(rev2.container_name.as_str())
        );
        let count = docker.commands.lock().unwrap().len();
        let replay = execute_promote_with_deps(
            "node-1",
            &rev2,
            &cfg,
            &docker,
            &health,
            &MockSwitch::new(false),
        )
        .await
        .unwrap_err();
        assert!(replay.uncertain);
        assert_eq!(docker.commands.lock().unwrap().len(), count);
        let commands = docker.commands.lock().unwrap();
        for name in [&rev1.container_name, &rev2.container_name] {
            // Each revision is cleared once before staging. Neither is
            // removed after the uncertain switch or during replay.
            assert_eq!(
                commands
                    .iter()
                    .filter(|args| args.first().is_some_and(|arg| arg == "rm")
                        && args.last() == Some(name))
                    .count(),
                1
            );
        }
    }

    struct InspectDocker {
        output: &'static str,
        commands: Mutex<Vec<Vec<String>>>,
    }

    #[async_trait]
    impl DockerRunner for InspectDocker {
        async fn run(&self, args: &[String]) -> Result<DockerOutput, ContainerDriverError> {
            self.commands.lock().unwrap().push(args.to_vec());
            Ok(DockerOutput {
                success: true,
                stdout: self.output.into(),
                stderr: String::new(),
            })
        }
    }

    #[tokio::test]
    async fn volume_and_invalid_inspection_leave_active_revision_untouched() {
        let dir = TempDir::new().unwrap();
        let cfg = test_cfg(&dir);
        let project = Uuid::new_v4();
        let active = sample_promote(project, 1);
        let candidate = sample_promote(project, 2);
        let switcher = MockSwitch::new(false);
        let health = MockHealth { fail: false };
        execute_promote_with_deps(
            "node-1",
            &active,
            &cfg,
            &MockDocker::new(),
            &health,
            &switcher,
        )
        .await
        .unwrap();
        for output in [
            r#"[{"Config":{"Volumes":{"/data":{}}}}]"#,
            r#"[{"Config":{"Volumes":"invalid"}}]"#,
            r#"[{}]"#,
            "invalid JSON",
        ] {
            let docker = InspectDocker {
                output,
                commands: Mutex::new(Vec::new()),
            };
            let error =
                execute_promote_with_deps("node-1", &candidate, &cfg, &docker, &health, &switcher)
                    .await
                    .unwrap_err();
            assert!(!error.uncertain);
            let state = load_state(&cfg.state_dir, project).unwrap();
            assert_eq!(state.active_revision_id, Some(active.revision_id));
            assert!(state.in_flight_container_name.is_none());
            let commands = docker.commands.lock().unwrap();
            assert_eq!(commands.len(), 1);
            assert_eq!(&commands[0][..2], &["image", "inspect"]);
            assert_eq!(switcher.calls.lock().unwrap().len(), 1);
        }
    }

    #[tokio::test]
    async fn failed_recovery_reload_is_uncertain() {
        let dir = TempDir::new().unwrap();
        let routes = dir.path().join("routes");
        fs::create_dir_all(&routes).unwrap();
        let route = routes.join("app.example.test.upstream");
        fs::write(&route, "server 127.0.0.1:1234;\n").unwrap();
        let switcher = FileRouteSwitcher {
            routes_dir: routes,
            reload_cmd: Some("/bin/false".into()),
        };
        let error = switcher
            .switch_route("app.example.test", 5678, Some(1234))
            .await
            .unwrap_err();
        assert!(error.uncertain);
        assert_eq!(
            fs::read_to_string(route).unwrap(),
            "server 127.0.0.1:1234;\n"
        );
    }

    #[tokio::test]
    async fn failed_health_and_failed_switch_preserve_active_revision() {
        let dir = TempDir::new().unwrap();
        let cfg = test_cfg(&dir);
        let project_id = Uuid::new_v4();
        let docker = MockDocker::new();
        let switcher = MockSwitch::new(false);

        let rev1 = sample_promote(project_id, 1);
        let res1 = execute_promote_with_deps(
            "node-1",
            &rev1,
            &cfg,
            &docker,
            &MockHealth { fail: false },
            &switcher,
        )
        .await
        .expect("rev 1 succeeds");
        assert_eq!(res1.revision_number, 1);
        assert!(res1.route_switched);

        // Rev 2 fails health check -> active rev 1 preserved
        let rev2 = sample_promote(project_id, 2);
        let err2 = execute_promote_with_deps(
            "node-1",
            &rev2,
            &cfg,
            &docker,
            &MockHealth { fail: true },
            &switcher,
        )
        .await
        .expect_err("rev 2 must fail health check");
        assert!(err2.message.contains("active revision preserved"));
        let st = load_state(&cfg.state_dir, project_id).unwrap();
        assert_eq!(st.active_revision_number, Some(1));

        // Rev 3 fails route switch -> active rev 1 preserved
        let rev3 = sample_promote(project_id, 3);
        let failing_switch = MockSwitch::new(true);
        let err3 = execute_promote_with_deps(
            "node-1",
            &rev3,
            &cfg,
            &docker,
            &MockHealth { fail: false },
            &failing_switch,
        )
        .await
        .expect_err("rev 3 must fail route switch");
        assert!(err3.message.contains("previous route restored"));
        let st2 = load_state(&cfg.state_dir, project_id).unwrap();
        assert_eq!(st2.active_revision_number, Some(1));

        // Duplicate job for rev 1 is idempotent
        let dup = execute_promote_with_deps(
            "node-1",
            &rev1,
            &cfg,
            &docker,
            &MockHealth { fail: false },
            &switcher,
        )
        .await
        .expect("duplicate job succeeds");
        assert_eq!(dup.active_host_port, res1.active_host_port);
    }
}

//! Bounded build and Compose operations for trusted, operator-provisioned projects.
//! The caller resolves all paths and project IDs from protected local inventory.
#![forbid(unsafe_code)]
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use uuid::Uuid;

const OUTPUT_LIMIT: u64 = 1024 * 1024;

fn configured_command(program: &str) -> Command {
    let mut command = Command::new(program);
    command
        .env_clear()
        .env("PATH", "/usr/local/bin:/usr/bin:/bin")
        .env("HOME", "/nonexistent")
        .env("LC_ALL", "C")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_TERMINAL_PROMPT", "0");
    // Build helpers must use the dedicated user's rootless Docker socket.
    // The privileged agent retains the system Docker configuration for Compose.
    if let Ok(metadata) = std::fs::metadata("/proc/self") {
        let uid = metadata.uid();
        if uid != 0 {
            let runtime = format!("/run/user/{uid}");
            command
                .env("XDG_RUNTIME_DIR", &runtime)
                .env("DOCKER_HOST", format!("unix://{runtime}/docker.sock"));
        }
    }
    command
}

pub(crate) async fn run(program: &str, args: &[&str], timeout: Duration) -> Result<String, String> {
    let mut command = configured_command(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let mut child = command
        .spawn()
        .map_err(|_| format!("cannot start {program}"))?;
    let stdout = child.stdout.take().ok_or("missing command output")?;
    let work = async {
        let mut bytes = Vec::new();
        stdout
            .take(OUTPUT_LIMIT + 1)
            .read_to_end(&mut bytes)
            .await
            .map_err(|_| format!("cannot read {program} output"))?;
        if bytes.len() as u64 > OUTPUT_LIMIT {
            return Err(format!("{program} output exceeds limit"));
        }
        let status = child
            .wait()
            .await
            .map_err(|_| format!("cannot wait for {program}"))?;
        if !status.success() {
            return Err(format!("{program} exited with {status}"));
        }
        String::from_utf8(bytes).map_err(|_| format!("invalid {program} output"))
    };
    match tokio::time::timeout(timeout, work).await {
        Ok(result) => result,
        Err(_) => {
            let _ = child.kill().await;
            Err(format!("{program} timed out"))
        }
    }
}

pub(crate) fn protected_file(path: &Path) -> bool {
    path.is_absolute()
        && std::fs::canonicalize(path).is_ok_and(|p| p == path)
        && path.is_file()
        && path.ancestors().all(|p| {
            std::fs::symlink_metadata(p).is_ok_and(|m| m.uid() == 0 && m.mode() & 0o022 == 0)
        })
}
/// Verify the daemon behind the dedicated account's socket is rootless.
/// A socket pathname alone does not establish the daemon's security mode.
pub(crate) async fn require_rootless_build_daemon(uid: u32) -> Result<(), String> {
    use std::os::unix::fs::FileTypeExt;
    if uid == 0 {
        return Err("build account must be unprivileged".into());
    }
    let runtime = PathBuf::from(format!("/run/user/{uid}"));
    let socket = runtime.join("docker.sock");
    let dir = std::fs::symlink_metadata(&runtime).map_err(|_| "missing build runtime directory")?;
    let meta = std::fs::symlink_metadata(&socket).map_err(|_| "missing rootless Docker socket")?;
    if !dir.is_dir()
        || dir.uid() != uid
        || dir.mode() & 0o077 != 0
        || !meta.file_type().is_socket()
        || meta.uid() != uid
        || meta.mode() & 0o007 != 0
    {
        return Err("untrusted build runtime socket".into());
    }
    let options = run(
        "docker",
        &["info", "--format", "{{json .SecurityOptions}}"],
        Duration::from_secs(30),
    )
    .await?;
    if !rootless_security_options(&options) {
        return Err("build Docker daemon is not rootless".into());
    }
    Ok(())
}

fn rootless_security_options(raw: &str) -> bool {
    serde_json::from_str::<Vec<String>>(raw).is_ok_and(|options| {
        options
            .iter()
            .any(|option| option.split(',').any(|part| part == "name=rootless"))
    })
}

fn revision_valid(revision: &str) -> bool {
    matches!(revision.len(), 40 | 64) && revision.bytes().all(|c| c.is_ascii_hexdigit())
}
fn git_url_valid(url: &str) -> bool {
    reqwest::Url::parse(url).is_ok_and(|u| {
        u.scheme() == "https"
            && u.host_str().is_some()
            && u.username().is_empty()
            && u.password().is_none()
            && u.query().is_none()
            && u.fragment().is_none()
            && u.path() != "/"
    })
}
fn image_id(value: &str) -> bool {
    value
        .strip_prefix("sha256:")
        .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
}

pub enum BuildFlavor {
    Nixpacks,
    Buildpacks { builder: String },
}
pub struct BuildConfig {
    pub project_id: Uuid,
    pub git_url: String,
    pub revision: String,
    /// Dedicated scratch directory owned by the unprivileged build account.
    pub scratch: PathBuf,
    pub flavor: BuildFlavor,
}
pub struct BuiltImage {
    pub tag: String,
    pub id: String,
}

/// Builds untrusted project code only under a non-root account. The caller must
/// additionally isolate this account and its container runtime from production.
pub async fn build_git_image(config: &BuildConfig) -> Result<BuiltImage, String> {
    build_git_image_with_logs(config, None).await
}

pub async fn build_git_image_with_logs(
    config: &BuildConfig,
    logs: Option<crate::build_logs::BuildLogSender>,
) -> Result<BuiltImage, String> {
    if config.project_id.is_nil()
        || !revision_valid(&config.revision)
        || !git_url_valid(&config.git_url)
        || !config.scratch.is_absolute()
        || std::fs::canonicalize(&config.scratch).map_err(|_| "invalid scratch directory")?
            != config.scratch
    {
        return Err("invalid build configuration".into());
    }
    let uid = run("id", &["-u"], Duration::from_secs(5))
        .await?
        .trim()
        .parse::<u32>()
        .map_err(|_| "cannot determine build account")?;
    let meta = std::fs::metadata(&config.scratch).map_err(|_| "invalid scratch directory")?;
    if uid == 0 || !meta.is_dir() || meta.uid() != uid || meta.mode() & 0o022 != 0 {
        return Err("build requires an unprivileged account and private scratch directory".into());
    }
    require_rootless_build_daemon(uid).await?;
    if let BuildFlavor::Buildpacks { builder } = &config.flavor {
        let Some((name, digest)) = builder.rsplit_once('@') else {
            return Err("builder must be pinned by digest".into());
        };
        if name.is_empty()
            || name.starts_with('-')
            || !image_id(digest)
            || !name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"./:_-".contains(&c))
        {
            return Err("invalid builder image".into());
        }
    }
    crate::build_logs::emit(
        logs.as_ref(),
        crate::build_logs::BuildLogStream::System,
        "Checking out pinned Git revision",
    );
    let stage =
        tempfile::TempDir::new_in(&config.scratch).map_err(|_| "cannot create build stage")?;
    let path = stage.path().to_str().ok_or("invalid build stage path")?;
    let timeout = Duration::from_secs(3600);
    run(
        "git",
        &["-c", "core.hooksPath=/dev/null", "init", "--", path],
        timeout,
    )
    .await?;
    run(
        "git",
        &[
            "-C",
            path,
            "-c",
            "http.followRedirects=false",
            "-c",
            "protocol.file.allow=never",
            "fetch",
            "--depth=1",
            "--",
            &config.git_url,
            &config.revision,
        ],
        timeout,
    )
    .await?;
    run(
        "git",
        &[
            "-C",
            path,
            "-c",
            "core.hooksPath=/dev/null",
            "checkout",
            "--detach",
            "FETCH_HEAD",
        ],
        timeout,
    )
    .await?;
    let actual = run("git", &["-C", path, "rev-parse", "HEAD"], timeout).await?;
    if !actual.trim().eq_ignore_ascii_case(&config.revision) {
        return Err("Git revision mismatch".into());
    }
    let tag = format!("fusionpanel-{}:{}", config.project_id, Uuid::new_v4());
    crate::build_logs::emit(
        logs.as_ref(),
        crate::build_logs::BuildLogStream::System,
        "Git revision verified; starting image build",
    );
    let (program, args): (&str, Vec<&str>) = match &config.flavor {
        BuildFlavor::Nixpacks => ("nixpacks", vec!["build", path, "--name", &tag]),
        BuildFlavor::Buildpacks { builder } => (
            "pack",
            vec!["build", &tag, "--path", path, "--builder", builder],
        ),
    };
    let mut command = configured_command(program);
    command.args(args);
    let build = crate::build_logs::run_streamed(command, program, timeout, logs.clone()).await;
    let result = match build {
        Ok(()) => {
            run(
                "docker",
                &["image", "inspect", "--format", "{{.Id}}", &tag],
                Duration::from_secs(30),
            )
            .await
        }
        Err(error) => Err(error),
    };
    match result {
        Ok(id) if image_id(id.trim()) => {
            crate::build_logs::emit(
                logs.as_ref(),
                crate::build_logs::BuildLogStream::System,
                "Image built and verified",
            );
            Ok(BuiltImage {
                tag,
                id: id.trim().to_owned(),
            })
        }
        _ => {
            // The generated tag belongs exclusively to this attempt.
            let cleanup = run("docker", &["image", "rm", &tag], Duration::from_secs(30)).await;
            Err(if cleanup.is_err() {
                "build failed; candidate image cleanup unconfirmed"
            } else {
                "build failed; candidate image removed"
            }
            .into())
        }
    }
}

/// Compose versions emit either a JSON array or one JSON object per line.
fn compose_ready(output: &str, expected: &[String]) -> Result<bool, String> {
    let mut rows = Vec::new();
    for value in serde_json::Deserializer::from_str(output).into_iter::<serde_json::Value>() {
        let value = value.map_err(|_| "invalid Compose status")?;
        match value {
            serde_json::Value::Array(items) => rows.extend(items),
            item => rows.push(item),
        }
    }
    if rows.len() != expected.len() {
        return Ok(false);
    }
    let mut seen = std::collections::HashSet::new();
    let mut ready = true;
    for row in rows {
        let id = row["ID"].as_str().ok_or("missing Compose container ID")?;
        if id.len() < 12
            || !id.bytes().all(|b| b.is_ascii_hexdigit())
            || !seen.insert(id.to_owned())
        {
            return Err("invalid Compose container ID".into());
        }
        if !expected
            .iter()
            .any(|e| e.len() >= 12 && (e.starts_with(id) || id.starts_with(e)))
        {
            return Err("unexpected Compose container".into());
        }
        let state = row["State"].as_str().ok_or("missing Compose state")?;
        let health = row["Health"].as_str().ok_or("missing Compose health")?;
        if health == "unhealthy" {
            return Err("unhealthy Compose container".into());
        }
        ready &= state == "running" && (health.is_empty() || health == "healthy");
    }
    Ok(ready)
}

pub struct ComposeConfig {
    /// Protected, operator-reviewed Compose file. Never supplied by a job.
    pub file: PathBuf,
    pub project_id: Uuid,
}
impl ComposeConfig {
    async fn command(&self, tail: &[&str]) -> Result<String, String> {
        if self.project_id.is_nil() || !protected_file(&self.file) {
            return Err("invalid trusted Compose configuration".into());
        }
        let file = self.file.to_str().ok_or("invalid Compose path")?;
        let project = format!("fp-{}", self.project_id);
        let mut args = vec![
            "compose",
            "--env-file",
            "/dev/null",
            "--project-name",
            &project,
            "--file",
            file,
        ];
        args.extend_from_slice(tail);
        run("docker", &args, Duration::from_secs(180)).await
    }
    async fn containers(&self, running: bool) -> Result<Vec<String>, String> {
        let text = if running {
            self.command(&["ps", "--status", "running", "--quiet"])
                .await?
        } else {
            self.command(&["ps", "--all", "--quiet"]).await?
        };
        Ok(text
            .lines()
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect())
    }
    /// Only start a new project. On failure remove only this project's
    /// containers and networks, preserving volumes.
    pub async fn up(&self) -> Result<(), String> {
        self.command(&["config", "--quiet"]).await?;
        if !self.containers(false).await?.is_empty() {
            return Err("Compose project already exists".into());
        }
        let result = self
            .command(&["up", "--detach", "--wait", "--wait-timeout", "120"])
            .await;
        let running = if result.is_ok() {
            self.containers(true).await
        } else {
            Err("startup failed".into())
        };
        if result.is_err() || !running.is_ok_and(|c| !c.is_empty()) {
            return match self.command(&["down", "--remove-orphans"]).await {
                Ok(_) => Err("Compose startup failed; candidate removed".into()),
                Err(_) => Err("Compose startup failed; cleanup unconfirmed".into()),
            };
        }
        Ok(())
    }
    pub async fn sleep(&self) -> Result<(), String> {
        if self.containers(true).await?.is_empty() {
            return Err("no running project containers".into());
        }
        self.command(&["stop", "--timeout", "30"]).await?;
        if !self.containers(true).await?.is_empty() {
            return Err("project still running after stop".into());
        }
        Ok(())
    }
    /// Wake hook for a separately managed HTTP reverse proxy.
    pub async fn wake(&self) -> Result<(), String> {
        let all = self.containers(false).await?;
        if all.is_empty() {
            return Err("Compose project does not exist".into());
        }
        // `compose start` has no portable --wait flag. Poll the existing
        // containers instead of recreating them with `compose up`.
        self.command(&["start"]).await?;
        tokio::time::timeout(Duration::from_secs(120), async {
            loop {
                let status = self.command(&["ps", "--all", "--format", "json"]).await?;
                if compose_ready(&status, &all)? {
                    return Ok(());
                }
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        })
        .await
        .map_err(|_| "Compose wake timed out".to_owned())?
    }
}

#[derive(Debug)]
pub struct Gpu {
    pub uuid: String,
    pub name: String,
    pub total_mib: u64,
    pub free_mib: u64,
}
pub async fn probe_nvidia() -> Result<Vec<Gpu>, String> {
    let output = run(
        "nvidia-smi",
        &[
            "--query-gpu=uuid,name,memory.total,memory.free",
            "--format=csv,noheader,nounits",
        ],
        Duration::from_secs(15),
    )
    .await?;
    output
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|line| {
            let parts: Vec<_> = line.split(',').map(str::trim).collect();
            if parts.len() != 4 || !parts[0].starts_with("GPU-") {
                return Err("invalid GPU response".into());
            }
            let total_mib = parts[2].parse::<u64>().map_err(|_| "invalid GPU memory")?;
            let free_mib = parts[3].parse::<u64>().map_err(|_| "invalid GPU memory")?;
            if free_mib > total_mib {
                return Err("invalid GPU memory".into());
            }
            Ok(Gpu {
                uuid: parts[0].into(),
                name: parts[1].into(),
                total_mib,
                free_mib,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_unpinned_or_credentialed_inputs() {
        assert!(!revision_valid("main"));
        assert!(revision_valid(&"a".repeat(40)));
        assert!(!git_url_valid("https://user:secret@example.org/repo"));
        assert!(!git_url_valid("file:///etc"));
        assert!(git_url_valid("https://example.org/repo.git"));
        assert!(!image_id("sha256:latest"));
    }
}

// A deliberately limited HTTP/1.x reverse proxy for a single local service.
// It accepts no upgrades, chunked requests, absolute URLs or arbitrary targets.
use std::net::Ipv4Addr;
use std::sync::{
    atomic::{AtomicU64, AtomicUsize, Ordering},
    Arc,
};
use std::time::Instant;
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{watch, Mutex, Semaphore};
use tokio::task::JoinSet;

pub struct WakeProxyConfig {
    pub upstream_port: u16,
    /// Dedicated proxy credential, at least 32 bytes. Never forwarded upstream.
    pub bearer_token: String,
    pub idle_timeout: Duration,
    pub max_connections: usize,
}

struct WakeState {
    awake: Mutex<bool>,
    active: AtomicUsize,
    last_activity: AtomicU64,
    started: Instant,
}
impl WakeState {
    fn touch(&self) {
        self.last_activity
            .store(self.started.elapsed().as_secs(), Ordering::SeqCst);
    }
}
struct Active(Arc<WakeState>);
impl Drop for Active {
    fn drop(&mut self) {
        self.0.touch();
        self.0.active.fetch_sub(1, Ordering::SeqCst);
    }
}

// Parse a bounded request and reconstruct headers instead of forwarding
// connection-specific or authentication headers.
fn parse_request(header: &[u8], token: &str, port: u16) -> Result<(String, usize), String> {
    let text = std::str::from_utf8(header).map_err(|_| "invalid request")?;
    let mut lines = text.split("\r\n");
    let first = lines.next().ok_or("invalid request")?;
    let mut parts = first.split(' ');
    let method = parts.next().ok_or("invalid request")?;
    let target = parts.next().ok_or("invalid request")?;
    let version = parts.next().ok_or("invalid request")?;
    if parts.next().is_some()
        || !matches!(
            method,
            "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE" | "OPTIONS"
        )
        || !matches!(version, "HTTP/1.0" | "HTTP/1.1")
        || !target.starts_with('/')
        || target.starts_with("//")
        || target.contains('\\')
        || target.contains('#')
        || target.bytes().any(|b| b <= 32 || b >= 127)
    {
        return Err("invalid request line".into());
    }
    let mut authorized = false;
    let mut traceparent = false;
    let mut length: Option<usize> = None;
    let mut forwarded =
        format!("{method} {target} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n");
    for line in lines {
        if line.is_empty() {
            break;
        }
        let (name, value) = line.split_once(':').ok_or("invalid header")?;
        if name.is_empty()
            || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || value.bytes().any(|b| !(32..127).contains(&b))
        {
            return Err("invalid header".into());
        }
        let value = value.trim();
        match name.to_ascii_lowercase().as_str() {
            "authorization" => {
                if authorized || !value.starts_with("Bearer ") {
                    return Err("unauthorized".into());
                }
                let supplied = &value.as_bytes()[7..];
                // Compare fixed-size MACs through the supported verification API.
                let key = ring::hmac::Key::new(
                    ring::hmac::HMAC_SHA256,
                    b"fusionpanel-wake-proxy-token-check",
                );
                let expected = ring::hmac::sign(&key, token.as_bytes());
                if ring::hmac::verify(&key, supplied, expected.as_ref()).is_err() {
                    return Err("unauthorized".into());
                }
                authorized = true;
            }
            "traceparent" => {
                if traceparent
                    || crate::migration_telemetry_host::TraceParent::parse(value).is_err()
                {
                    return Err("invalid traceparent".into());
                }
                traceparent = true;
                forwarded.push_str("traceparent: ");
                forwarded.push_str(value);
                forwarded.push_str("\r\n");
            }
            "content-length" => {
                if length.is_some()
                    || value.is_empty()
                    || !value.bytes().all(|b| b.is_ascii_digit())
                {
                    return Err("invalid content length".into());
                }
                let n = value
                    .parse::<usize>()
                    .map_err(|_| "invalid content length")?;
                if n > 1024 * 1024 {
                    return Err("request body too large".into());
                }
                length = Some(n);
            }
            "connection"
                if value.eq_ignore_ascii_case("close")
                    || value.eq_ignore_ascii_case("keep-alive") => {}
            "transfer-encoding" | "upgrade" | "expect" | "connection" | "proxy-connection" => {
                return Err("unsupported hop-by-hop header".into())
            }
            "accept" | "accept-encoding" | "content-type" | "cookie" | "user-agent"
            | "if-none-match" | "if-match" | "range" => {
                forwarded.push_str(name);
                forwarded.push_str(": ");
                forwarded.push_str(value);
                forwarded.push_str("\r\n");
            }
            _ => {}
        }
    }
    if !authorized {
        return Err("unauthorized".into());
    }
    let length = length.unwrap_or(0);
    forwarded.push_str(&format!("Content-Length: {length}\r\n\r\n"));
    Ok((forwarded, length))
}

async fn proxy_connection(
    mut client: TcpStream,
    config: Arc<WakeProxyConfig>,
    compose: Arc<ComposeConfig>,
    state: Arc<WakeState>,
) -> Result<(), String> {
    let mut header = Vec::new();
    tokio::time::timeout(Duration::from_secs(10), async {
        while header.len() < 16 * 1024 {
            header.push(client.read_u8().await.map_err(|_| "incomplete header")?);
            if header.ends_with(b"\r\n\r\n") {
                return Ok(());
            }
        }
        Err("header too large")
    })
    .await
    .map_err(|_| "header timeout")?
    .map_err(str::to_owned)?;
    let (forwarded, length) =
        match parse_request(&header, &config.bearer_token, config.upstream_port) {
            Ok(v) => v,
            Err(e) => {
                let _ = client
                    .write_all(
                        b"HTTP/1.1 403 Forbidden\r\nConnection: close\r\nContent-Length: 0\r\n\r\n",
                    )
                    .await;
                return Err(e);
            }
        };
    let mut body = vec![0; length];
    tokio::time::timeout(Duration::from_secs(30), client.read_exact(&mut body))
        .await
        .map_err(|_| "body timeout")?
        .map_err(|_| "incomplete body")?;
    let active = {
        let mut awake = state.awake.lock().await;
        if !*awake {
            compose.wake().await?;
            *awake = true;
        }
        state.active.fetch_add(1, Ordering::SeqCst);
        state.touch();
        Active(state.clone())
    };
    let result = tokio::time::timeout(Duration::from_secs(300), async {
        let mut upstream = TcpStream::connect((Ipv4Addr::LOCALHOST, config.upstream_port))
            .await
            .map_err(|_| "upstream unavailable")?;
        upstream
            .write_all(forwarded.as_bytes())
            .await
            .map_err(|_| "upstream write failed")?;
        upstream
            .write_all(&body)
            .await
            .map_err(|_| "upstream write failed")?;
        // Stream the response without buffering it. HTTP upgrades are unsupported.
        let mut limited = upstream.take(1024 * 1024 * 1024);
        let copied = tokio::io::copy(&mut limited, &mut client)
            .await
            .map_err(|_| "response stream failed")?;
        if copied == 1024 * 1024 * 1024 {
            return Err("response exceeds limit");
        }
        Ok(())
    })
    .await
    .map_err(|_| "response timeout")?;
    drop(active);
    result.map_err(str::to_owned)
}

/// Serve one dedicated loopback Compose upstream. Shutdown stops acceptance,
/// drains connections for up to 30 seconds, then aborts remaining connections.
/// The listener must be protected by the caller when deployed beyond localhost.
pub async fn serve_wake_proxy(
    listener: TcpListener,
    config: WakeProxyConfig,
    compose: Arc<ComposeConfig>,
    mut shutdown: watch::Receiver<bool>,
) -> Result<(), String> {
    let addr = listener.local_addr().map_err(|_| "invalid listener")?;
    if !addr.ip().is_loopback()
        || config.upstream_port == 0
        || config.bearer_token.len() < 32
        || config.bearer_token.bytes().any(|b| b <= 32 || b >= 127)
        || config.idle_timeout < Duration::from_secs(5)
        || !(1..=16).contains(&config.max_connections)
        || addr.port() == config.upstream_port
    {
        return Err("invalid wake proxy configuration".into());
    }
    let config = Arc::new(config);
    let state = Arc::new(WakeState {
        awake: Mutex::new(false),
        active: AtomicUsize::new(0),
        last_activity: AtomicU64::new(0),
        started: Instant::now(),
    });
    let slots = Arc::new(Semaphore::new(config.max_connections));
    let mut tasks = JoinSet::new();
    let mut interval = tokio::time::interval(Duration::from_secs(5));
    loop {
        if *shutdown.borrow() {
            break;
        }
        tokio::select! {
            changed = shutdown.changed() => {
                if changed.is_err() || *shutdown.borrow() { break; }
            }
            _ = interval.tick() => {
                let mut awake = state.awake.lock().await;
                let idle = state.started.elapsed().as_secs()
                    .saturating_sub(state.last_activity.load(Ordering::SeqCst));
                if *awake && state.active.load(Ordering::SeqCst) == 0 && idle >= config.idle_timeout.as_secs() {
                    // A failed stop leaves the state uncertain. A subsequent
                    // wake rechecks Compose before accepting traffic.
                    let _result = compose.sleep().await;
                    *awake = false;
                    state.touch();
                }
            }
            _ = tasks.join_next(), if !tasks.is_empty() => {}
            accepted = listener.accept() => {
                let (client, peer) = accepted.map_err(|_| "proxy accept failed")?;
                if !peer.ip().is_loopback() { continue; }
                let Ok(slot) = slots.clone().try_acquire_owned() else { continue; };
                let (c, p, s) = (config.clone(), compose.clone(), state.clone());
                tasks.spawn(async move {
                    let _slot = slot;
                    let _ = proxy_connection(client, c, p, s).await;
                });
            }
        }
    }
    drop(listener);
    if tokio::time::timeout(Duration::from_secs(30), async {
        while tasks.join_next().await.is_some() {}
    })
    .await
    .is_err()
    {
        tasks.abort_all();
        while tasks.join_next().await.is_some() {}
    }
    Ok(())
}

#[cfg(test)]
mod compose_status_tests {
    use super::{compose_ready, parse_request, rootless_security_options};

    #[test]
    fn rootless_daemon_requires_explicit_security_option() {
        assert!(rootless_security_options(
            r#"["name=seccomp,profile=builtin","name=rootless"]"#
        ));
        assert!(!rootless_security_options(
            r#"["name=seccomp","name=cgroupns"]"#
        ));
        assert!(!rootless_security_options(r#"["name=not-rootless"]"#));
        assert!(!rootless_security_options("invalid"));
    }

    #[test]
    fn wake_proxy_validates_traceparent_and_strips_credentials() {
        let token = "a".repeat(32);
        let trace = "00-12345678901234567890123456789012-1234567890123456-01";
        let request = |headers: &str| {
            format!("GET / HTTP/1.1\r\nAuthorization: Bearer {token}\r\n{headers}\r\n")
        };
        let valid = format!("traceparent: {trace}\r\n");
        let (forwarded, _) = parse_request(request(&valid).as_bytes(), &token, 18080).unwrap();
        assert!(forwarded.contains(trace));
        assert!(!forwarded.contains(&token));
        assert!(parse_request(
            request("traceparent: invalid\r\n").as_bytes(),
            &token,
            18080
        )
        .is_err());
        assert!(
            parse_request(request(&(valid.clone() + &valid)).as_bytes(), &token, 18080).is_err()
        );
    }

    #[test]
    fn accepts_compose_json_formats_and_checks_health() {
        let ids = vec!["0123456789abcdef".to_owned()];
        let healthy = r#"{"ID":"0123456789abcdef","State":"running","Health":"healthy"}"#;
        assert_eq!(compose_ready(healthy, &ids), Ok(true));
        assert_eq!(compose_ready(&format!("[{healthy}]"), &ids), Ok(true));
        assert_eq!(
            compose_ready(&healthy.replace("healthy", "starting"), &ids),
            Ok(false)
        );
        assert!(compose_ready(&healthy.replace("healthy", "unhealthy"), &ids).is_err());
        assert!(compose_ready(
            &healthy.replace("0123456789abcdef", "fedcba9876543210"),
            &ids
        )
        .is_err());
    }
}

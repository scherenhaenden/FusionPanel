//! Bounded real-time views and explicitly provisioned SSH terminal sessions.
#![forbid(unsafe_code)]
use crate::{node_jobs, websites, AppState, ErrorResponse};
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Path, State,
    },
    http::{header::ORIGIN, HeaderMap},
    response::sse::{Event, KeepAlive, Sse},
    routing::get,
    Router,
};
use futures_util::stream;
use identity::Permission;
use serde::Deserialize;
use serde_json::json;
use std::convert::Infallible;
use std::os::unix::fs::MetadataExt;
use std::path::{Path as FsPath, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use uuid::Uuid;

#[cfg(all(feature = "s44-user-acceptance", not(debug_assertions)))]
compile_error!("s44-user-acceptance is restricted to debug fixture builds");

fn slots() -> Arc<Semaphore> {
    static SLOTS: OnceLock<Arc<Semaphore>> = OnceLock::new();
    SLOTS.get_or_init(|| Arc::new(Semaphore::new(64))).clone()
}

fn reserve() -> Result<OwnedSemaphorePermit, ErrorResponse> {
    slots()
        .try_acquire_owned()
        .map_err(|_| crate::ErrorResponse {
            error: crate::ErrorDetail {
                code: "busy",
                message: "Too many active streams",
            },
        })
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/realtime/builds/{id}", get(build_events))
        .route("/v1/realtime/jobs/{id}", get(job_events))
        .route("/v1/realtime/network/{node_id}", get(network_events))
        .route("/v1/realtime/sites/{site_id}/ssh", get(ssh_terminal))
}

#[derive(Clone, Copy)]
enum Feed {
    Build { tenant: Uuid, id: Uuid },
    Network { node: Uuid },
    Job { id: Uuid },
}

struct FeedState {
    app: AppState,
    headers: HeaderMap,
    feed: Feed,
    seq: i64,
    logs: String,
    status: String,
    ticks: u32,
    _permit: OwnedSemaphorePermit,
}

async fn feed_authorized(app: &AppState, headers: &HeaderMap, feed: Feed) -> bool {
    match feed {
        Feed::Build { tenant, .. } => {
            let Ok(context) = websites::website_authorization_context(app, headers).await else {
                return false;
            };
            context.tenant_id.to_uuid() == tenant
                && websites::require_website_permission(&context, Permission::SiteRead, None)
                    .is_ok()
        }
        Feed::Network { .. } | Feed::Job { .. } => {
            node_jobs::require_global_observability_admin(app, headers)
                .await
                .is_ok()
        }
    }
}

fn feed_stream(
    state: FeedState,
) -> Sse<impl futures_util::Stream<Item = Result<Event, Infallible>>> {
    let events = stream::unfold(state, |mut state| async move {
        loop {
            if state.ticks >= 300 {
                return None;
            }
            if state.ticks > 0 {
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
            if !feed_authorized(&state.app, &state.headers, state.feed).await {
                return None;
            }
            state.ticks += 1;
            let event = match state.feed {
                Feed::Build { tenant, id } => {
                    let result = state
                        .app
                        .control_store
                        .lock()
                        .await
                        .get_cicd_build(tenant, id);
                    let Ok(Some(build)) = result else {
                        return None;
                    };
                    // Keep the most recent bounded window. A rotated window is
                    // explicitly marked as a reset for the client.
                    let mut start = build.build_logs.len().saturating_sub(65536);
                    while !build.build_logs.is_char_boundary(start) {
                        start += 1;
                    }
                    let snapshot = build.build_logs[start..].to_owned();
                    if snapshot == state.logs && build.status == state.status && state.ticks > 1 {
                        continue;
                    }
                    let append = snapshot.starts_with(&state.logs) && start == 0;
                    let text = if append {
                        &snapshot[state.logs.len()..]
                    } else {
                        &snapshot
                    };
                    let data = json!({"build_id": id, "status": build.status,
                        "reset": !append, "text": text, "offset": build.build_logs.len()});
                    state.logs = snapshot;
                    state.status = build.status;
                    Event::default().event("build").data(data.to_string())
                }
                Feed::Job { id } => {
                    let logs = state.app.jobs_store.lock().await.list_logs(&id.to_string());
                    let Ok(logs) = logs else {
                        return None;
                    };
                    let updates: Vec<_> = logs
                        .into_iter()
                        .filter(|l| l.sequence > state.seq as u64)
                        .take(100)
                        .collect();
                    if updates.is_empty() {
                        continue;
                    }
                    state.seq = updates
                        .last()
                        .map(|l| l.sequence as i64)
                        .unwrap_or(state.seq);
                    Event::default()
                        .event("job-log")
                        .id(state.seq.to_string())
                        .data(json!({"job_id": id, "logs": updates}).to_string())
                }
                Feed::Network { node } => {
                    let result = state
                        .app
                        .control_store
                        .lock()
                        .await
                        .stream_network_traffic(state.seq, None, None, 500);
                    let Ok(result) = result else {
                        return None;
                    };
                    state.seq = result.next_seq;
                    let samples: Vec<_> = result
                        .samples
                        .into_iter()
                        .filter(|s| s.node_id == Some(node))
                        .collect();
                    if samples.is_empty() {
                        continue;
                    }
                    Event::default()
                        .event("network")
                        .id(state.seq.to_string())
                        .data(json!({"node_id": node, "samples": samples}).to_string())
                }
            };
            return Some((Ok(event), state));
        }
    });
    Sse::new(events).keep_alive(KeepAlive::default())
}

async fn build_events(
    State(app): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Sse<impl futures_util::Stream<Item = Result<Event, Infallible>>>, ErrorResponse> {
    let context = websites::website_authorization_context(&app, &headers).await?;
    websites::require_website_permission(&context, Permission::SiteRead, None)?;
    let tenant = context.tenant_id.to_uuid();
    let exists = app
        .control_store
        .lock()
        .await
        .get_cicd_build(tenant, id)
        .map_err(|_| node_jobs::internal_error())?
        .is_some();
    if !exists {
        return Err(node_jobs::bad_request());
    }
    let permit = reserve()?;
    Ok(feed_stream(FeedState {
        app,
        headers,
        feed: Feed::Build { tenant, id },
        seq: 0,
        logs: String::new(),
        status: String::new(),
        ticks: 0,
        _permit: permit,
    }))
}

async fn job_events(
    State(app): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Sse<impl futures_util::Stream<Item = Result<Event, Infallible>>>, ErrorResponse> {
    node_jobs::require_global_observability_admin(&app, &headers).await?;
    if id.is_nil() || app.jobs_store.lock().await.get(&id.to_string()).is_err() {
        return Err(node_jobs::bad_request());
    }
    let permit = reserve()?;
    Ok(feed_stream(FeedState {
        app,
        headers,
        feed: Feed::Job { id },
        seq: 0,
        logs: String::new(),
        status: String::new(),
        ticks: 0,
        _permit: permit,
    }))
}

async fn network_events(
    State(app): State<AppState>,
    Path(node): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Sse<impl futures_util::Stream<Item = Result<Event, Infallible>>>, ErrorResponse> {
    node_jobs::require_global_observability_admin(&app, &headers).await?;
    if node.is_nil() {
        return Err(node_jobs::bad_request());
    }
    let permit = reserve()?;
    Ok(feed_stream(FeedState {
        app,
        headers,
        feed: Feed::Network { node },
        seq: 0,
        logs: String::new(),
        status: String::new(),
        ticks: 0,
        _permit: permit,
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SshTarget {
    tenant_id: Uuid,
    site_id: Uuid,
    host: String,
    user: String,
    port: u16,
    identity_file: PathBuf,
    known_hosts: PathBuf,
}

// The hosted fixture can use its own private files without changing the
// production root-owned inventory policy. The feature is absent from releases.
#[cfg(feature = "s44-user-acceptance")]
fn fixture_uid(path: &FsPath) -> Option<u32> {
    if std::env::var("GITHUB_ACTIONS").as_deref() != Ok("true")
        || std::env::var("RUNNER_ENVIRONMENT").as_deref() != Ok("github-hosted")
    {
        return None;
    }
    let dir = PathBuf::from(std::env::var_os("FUSIONPANEL_S44_FIXTURE_DIR")?);
    let home = PathBuf::from(std::env::var_os("HOME")?);
    if dir.parent()? != home
        || !dir.file_name()?.to_str()?.starts_with(".fp-s44-")
        || !path.starts_with(&dir)
    {
        return None;
    }
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let uid = status
        .lines()
        .find(|line| line.starts_with("Uid:"))?
        .split_whitespace()
        .nth(2)?
        .parse::<u32>()
        .ok()?;
    (uid != 0).then_some(uid)
}

fn trusted_file(path: &FsPath, secret: bool) -> Result<(), String> {
    #[cfg(feature = "s44-user-acceptance")]
    let fixture_owner = fixture_uid(path);
    #[cfg(not(feature = "s44-user-acceptance"))]
    let fixture_owner: Option<u32> = None;
    if !path.is_absolute() || std::fs::canonicalize(path).map_err(|e| e.to_string())? != path {
        return Err("untrusted path".into());
    }
    for p in path.ancestors() {
        let m = std::fs::symlink_metadata(p).map_err(|e| e.to_string())?;
        if (m.uid() != 0 && Some(m.uid()) != fixture_owner) || m.mode() & 0o022 != 0 {
            return Err("untrusted ownership".into());
        }
    }
    let m = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if !m.is_file() || secret && m.mode() & 0o077 != 0 {
        return Err("invalid file permissions".into());
    }
    Ok(())
}

fn target_for(tenant: Uuid, site: Uuid) -> Result<SshTarget, String> {
    let path = PathBuf::from(
        std::env::var_os("FUSIONPANEL_SSH_INVENTORY").ok_or("SSH inventory not configured")?,
    );
    trusted_file(&path, true)?;
    if std::fs::metadata(&path).map_err(|e| e.to_string())?.len() > 1048576 {
        return Err("SSH inventory too large".into());
    }
    let data = std::fs::read(&path).map_err(|e| e.to_string())?;
    let targets: Vec<SshTarget> = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
    let mut matched = targets
        .into_iter()
        .filter(|t| t.tenant_id == tenant && t.site_id == site);
    let target = matched.next().ok_or("SSH target not provisioned")?;
    if matched.next().is_some()
        || target.port == 0
        || target.host.is_empty()
        || target.host.starts_with('-')
        || target.user.is_empty()
        || target.user.starts_with('-')
        || !target
            .host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-:".contains(&b))
        || !target
            .user
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    {
        return Err("invalid SSH target".into());
    }
    #[cfg(feature = "s44-user-acceptance")]
    if fixture_uid(&path).is_some()
        && (target.host != "127.0.0.1"
            || Some(target.user.as_str()) != std::env::var("USER").ok().as_deref()
            || fixture_uid(&target.identity_file).is_none()
            || fixture_uid(&target.known_hosts).is_none())
    {
        return Err("invalid hosted fixture target".into());
    }
    trusted_file(&target.identity_file, true)?;
    trusted_file(&target.known_hosts, false)?;
    // OpenSSH parses option values, so reject paths containing option syntax.
    for p in [&target.identity_file, &target.known_hosts] {
        let s = p.to_str().ok_or("non-UTF8 SSH path")?;
        if !s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b))
        {
            return Err("unsupported SSH path".into());
        }
    }
    Ok(target)
}

async fn ssh_terminal(
    State(app): State<AppState>,
    Path(site): Path<Uuid>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Result<axum::response::Response, ErrorResponse> {
    // A terminal grants shell access, so ordinary site write permission is insufficient.
    node_jobs::require_global_observability_admin(&app, &headers).await?;
    let context = websites::website_authorization_context(&app, &headers).await?;
    websites::require_website_permission(&context, Permission::SiteUpdate, Some(site))?;
    let tenant = context.tenant_id.to_uuid();
    app.control_store
        .lock()
        .await
        .get_website_for_tenant(site, tenant)
        .map_err(|_| node_jobs::bad_request())?;
    let origin = headers.get(ORIGIN).and_then(|v| v.to_str().ok());
    let allowed = std::env::var("FUSIONPANEL_STREAM_ORIGIN").ok();
    if origin.is_none() || origin != allowed.as_deref() {
        return Err(node_jobs::unauthorized());
    }
    let target = target_for(tenant, site).map_err(|_| node_jobs::bad_request())?;
    let permit = reserve()?;
    Ok(upgrade
        .max_message_size(16384)
        .max_frame_size(16384)
        .on_upgrade(move |socket| terminal(socket, target, app, headers, permit)))
}

async fn terminal(
    mut socket: WebSocket,
    target: SshTarget,
    app: AppState,
    headers: HeaderMap,
    _permit: OwnedSemaphorePermit,
) {
    let mut command = Command::new("/usr/bin/ssh");
    command
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("TERM", "xterm-256color")
        .args([
            "-F",
            "/dev/null",
            "-e",
            "none",
            "-tt",
            "-o",
            "BatchMode=yes",
            "-o",
            "IdentitiesOnly=yes",
            "-o",
            "StrictHostKeyChecking=yes",
            "-o",
            "GlobalKnownHostsFile=/dev/null",
            "-o",
            "ConnectTimeout=10",
            "-o",
            "ServerAliveInterval=15",
            "-o",
            "ServerAliveCountMax=2",
        ])
        .arg("-o")
        .arg(format!(
            "UserKnownHostsFile={}",
            target.known_hosts.display()
        ))
        .arg("-i")
        .arg(&target.identity_file)
        .arg("-p")
        .arg(target.port.to_string())
        .arg("-l")
        .arg(&target.user)
        .arg("--")
        .arg(&target.host)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let Ok(mut child) = command.spawn() else {
        return;
    };
    let (Some(mut input), Some(mut output)) = (child.stdin.take(), child.stdout.take()) else {
        return;
    };
    let mut buffer = [0u8; 8192];
    let deadline = tokio::time::sleep(Duration::from_secs(900));
    tokio::pin!(deadline);
    let mut auth_tick = tokio::time::interval(Duration::from_secs(15));
    loop {
        tokio::select! {
            _ = &mut deadline => break,
            _ = auth_tick.tick() => {
                if node_jobs::require_global_observability_admin(&app, &headers).await.is_err() { break; }
            }
            read = output.read(&mut buffer) => {
                let Ok(n) = read else { break; };
                if n == 0 { break; }
                if !matches!(tokio::time::timeout(Duration::from_secs(5),
                    socket.send(Message::Binary(buffer[..n].to_vec().into()))).await, Ok(Ok(()))) { break; }
            }
            message = socket.recv() => {
                let data = match message {
                    Some(Ok(Message::Binary(data))) => data.to_vec(),
                    Some(Ok(Message::Text(data))) => data.as_bytes().to_vec(),
                    Some(Ok(Message::Ping(_))) | Some(Ok(Message::Pong(_))) => continue,
                    _ => break,
                };
                if !matches!(tokio::time::timeout(Duration::from_secs(5), input.write_all(&data)).await, Ok(Ok(()))) { break; }
            }
        }
    }
    let _ = child.kill().await;
    let _ = child.wait().await;
}

//! Bounded, best-effort build output. The helper protocol uses framed stderr.
#![forbid(unsafe_code)]
use serde::{Deserialize, Serialize};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::sync::mpsc;

pub const FRAME_PREFIX: &str = "FP_BUILD_LOG_V1 ";
const MAX_TEXT: usize = 2048;
const MAX_EVENTS_PER_STREAM: usize = 128;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuildLog {
    pub stream: BuildLogStream,
    pub text: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BuildLogStream {
    Stdout,
    Stderr,
    System,
}

impl BuildLogStream {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stdout => "stdout",
            Self::Stderr => "stderr",
            Self::System => "system",
        }
    }
}

pub type BuildLogSender = mpsc::Sender<BuildLog>;

pub fn emit(sender: Option<&BuildLogSender>, stream: BuildLogStream, text: &str) {
    let Some(sender) = sender else { return };
    let text: String = text.chars().filter(|c| !c.is_control()).take(512).collect();
    if !text.trim().is_empty() && text.len() <= MAX_TEXT {
        let _ = sender.try_send(BuildLog { stream, text });
    }
}

async fn drain<R: tokio::io::AsyncRead + Unpin>(
    mut reader: R,
    sender: Option<BuildLogSender>,
    stream: BuildLogStream,
) -> Result<(), String> {
    let mut buffer = [0u8; 4096];
    let mut line = Vec::new();
    let mut events = 0;
    loop {
        let count = reader
            .read(&mut buffer)
            .await
            .map_err(|_| "cannot read build output")?;
        if count == 0 {
            break;
        }
        for &byte in &buffer[..count] {
            if byte == b'\n' || byte == b'\r' || line.len() == 512 {
                if !line.is_empty() && events < MAX_EVENTS_PER_STREAM {
                    emit(sender.as_ref(), stream, &String::from_utf8_lossy(&line));
                    events += 1;
                }
                line.clear();
                if byte == b'\n' || byte == b'\r' {
                    continue;
                }
            }
            if events < MAX_EVENTS_PER_STREAM {
                line.push(byte);
            }
        }
    }
    if !line.is_empty() && events < MAX_EVENTS_PER_STREAM {
        emit(sender.as_ref(), stream, &String::from_utf8_lossy(&line));
    }
    Ok(())
}

/// Execute a configured build tool. Both pipes are drained even when the
/// receiver is slow or gone. Output beyond the event limit is discarded.
pub(crate) async fn run_streamed(
    mut command: Command,
    program: &str,
    timeout: Duration,
    sender: Option<BuildLogSender>,
) -> Result<(), String> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = command
        .spawn()
        .map_err(|_| format!("cannot start {program}"))?;
    let out = child.stdout.take().ok_or("missing build stdout")?;
    let err = child.stderr.take().ok_or("missing build stderr")?;
    let work = async {
        let (a, b) = tokio::join!(
            drain(out, sender.clone(), BuildLogStream::Stdout),
            drain(err, sender, BuildLogStream::Stderr)
        );
        a?;
        b?;
        let status = child
            .wait()
            .await
            .map_err(|_| format!("cannot wait for {program}"))?;
        if !status.success() {
            return Err(format!("{program} exited with {status}"));
        }
        Ok(())
    };
    match tokio::time::timeout(timeout, work).await {
        Ok(result) => result,
        Err(_) => {
            let _ = child.kill().await;
            Err(format!("{program} timed out"))
        }
    }
}

/// Read only valid helper frames. Arbitrary runuser diagnostics are discarded.
pub(crate) async fn forward_frames<R: tokio::io::AsyncRead + Unpin>(
    mut reader: R,
    sender: BuildLogSender,
) -> Result<(), String> {
    let mut buffer = [0u8; 4096];
    let mut line = Vec::new();
    let mut oversized = false;
    loop {
        let count = reader
            .read(&mut buffer)
            .await
            .map_err(|_| "cannot read helper logs")?;
        if count == 0 {
            break;
        }
        for &byte in &buffer[..count] {
            if byte == b'\n' {
                if !oversized {
                    if let Ok(raw) = std::str::from_utf8(&line) {
                        if let Some(frame) = raw.strip_prefix(FRAME_PREFIX) {
                            if let Ok(log) = serde_json::from_str::<BuildLog>(frame) {
                                if log.text.len() <= MAX_TEXT
                                    && !log.text.chars().any(char::is_control)
                                {
                                    let _ = sender.try_send(log);
                                }
                            }
                        }
                    }
                }
                line.clear();
                oversized = false;
            } else if line.len() < 8192 && !oversized {
                line.push(byte);
            } else {
                line.clear();
                oversized = true;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn forwards_only_bounded_valid_frames() {
        let (tx, mut rx) = mpsc::channel(8);
        let frame = format!("noise\n{FRAME_PREFIX}{{\"stream\":\"stdout\",\"text\":\"building\"}}\n{FRAME_PREFIX}{{\"stream\":\"stdout\",\"text\":\"bad\\nline\"}}\n");
        forward_frames(frame.as_bytes(), tx).await.unwrap();
        assert_eq!(rx.recv().await.unwrap().text, "building");
        assert!(rx.recv().await.is_none());
    }
    #[tokio::test]
    async fn streams_real_process_output_and_preserves_failure() {
        let (tx, mut rx) = mpsc::channel(16);
        let mut command = Command::new("/bin/sh");
        command.args([
            "-c",
            "printf 'build output\n'; printf 'build error\n' >&2; exit 7",
        ]);
        assert!(
            run_streamed(command, "fixture", Duration::from_secs(5), Some(tx))
                .await
                .is_err()
        );
        let mut logs = Vec::new();
        while let Some(log) = rx.recv().await {
            logs.push(log);
        }
        assert!(logs
            .iter()
            .any(|log| matches!(log.stream, BuildLogStream::Stdout) && log.text == "build output"));
        assert!(logs
            .iter()
            .any(|log| matches!(log.stream, BuildLogStream::Stderr) && log.text == "build error"));
    }

    #[test]
    fn emit_sanitizes_and_bounds_text() {
        let (tx, mut rx) = mpsc::channel(1);
        emit(
            Some(&tx),
            BuildLogStream::Stdout,
            &format!("a\u{1b}b{}", "x".repeat(900)),
        );
        let log = rx.try_recv().unwrap();
        assert!(!log.text.contains('\u{1b}'));
        assert!(log.text.len() <= MAX_TEXT);
    }
}

// This adapter exists only in the hosted browser acceptance binary. It does not
// exercise the production worker's protected inventory or Podman dispatch.
#[cfg(test)]
mod hosted_browser {
    use super::*;
    use fusionpanel_agent_protocol::{BuildHostAction, Operation, Request};
    use serde_json::{json, Value};
    use std::{env, path::PathBuf};
    use uuid::Uuid;

    fn required(name: &str) -> String {
        env::var(name).expect("missing hosted fixture configuration")
    }

    #[tokio::test]
    #[ignore = "requires disposable GitHub-hosted browser fixture"]
    async fn stream_claimed_compiler() {
        assert_eq!(required("GITHUB_ACTIONS"), "true");
        assert_eq!(required("RUNNER_ENVIRONMENT"), "github-hosted");
        let api = required("FP_S44_API");
        let url = reqwest::Url::parse(&api).unwrap();
        assert_eq!(url.scheme(), "http");
        assert_eq!(url.host_str(), Some("127.0.0.1"));
        assert!(url.port().is_some() && url.path() == "/" && url.query().is_none());
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap();
        let claim: Value =
            serde_json::from_slice(&std::fs::read(required("FP_S44_CLAIM_FILE")).unwrap()).unwrap();
        let id = Uuid::parse_str(claim["id"].as_str().unwrap()).unwrap();
        assert_eq!(claim["state"], "running");
        let node = Uuid::parse_str(&required("FP_S44_NODE")).unwrap();
        assert_eq!(claim["worker_id"], node.to_string());
        let request: Request = serde_json::from_value(claim["payload"].clone()).unwrap();
        request.validate().unwrap();
        let Operation::BuildHost(payload) = request.operation else {
            panic!("unexpected operation")
        };
        assert_eq!(payload.node_id, node);
        assert_eq!(
            payload.tenant_id,
            Uuid::parse_str(&required("FP_S44_TENANT")).unwrap()
        );
        assert_eq!(
            payload.project_id,
            Uuid::parse_str(&required("FP_S44_PROJECT")).unwrap()
        );
        assert!(matches!(payload.action, BuildHostAction::Build { .. }));

        let script = PathBuf::from(required("FP_S44_COMPILER_SCRIPT"));
        assert!(script.is_absolute() && script.is_file());
        let mut command = Command::new("/usr/bin/python3");
        command.arg(script);
        let (sender, mut receiver) = mpsc::channel::<BuildLog>(32);
        let forward = async {
            let mut stdout = false;
            let mut stderr = false;
            while let Some(log) = receiver.recv().await {
                stdout |=
                    matches!(log.stream, BuildLogStream::Stdout) && log.text == "FP_STREAM_UPDATE";
                stderr |=
                    matches!(log.stream, BuildLogStream::Stderr) && log.text.contains("error:");
                let response = client.post(format!("{}/v1/jobs/{id}/logs", api.trim_end_matches('/')))
                    .bearer_auth(required("FP_S44_NODE_TOKEN"))
                    .json(&json!({"node_id":node, "stream":log.stream.as_str(), "text":format!("{}\n", log.text)}))
                    .send().await.expect("cannot send fixture log");
                assert_eq!(response.status(), reqwest::StatusCode::CREATED);
            }
            (stdout, stderr)
        };
        let (result, (stdout, stderr)) = tokio::join!(
            run_streamed(
                command,
                "fixture compiler",
                Duration::from_secs(60),
                Some(sender)
            ),
            forward
        );
        assert!(result.is_err(), "compiler must actually fail");
        assert!(
            stdout && stderr,
            "expected live output and compiler diagnostics"
        );
    }
}

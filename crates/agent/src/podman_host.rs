//! Opt-in rootless Podman backend for operator-provisioned static previews.
//! The caller must run this module as the dedicated build account.
#![forbid(unsafe_code)]
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use uuid::Uuid;

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PreviewSettings {
    pub host_port: u16,
    pub container_port: u16,
}

pub struct Config<'a> {
    pub project_id: Uuid,
    pub git_url: &'a str,
    pub revision: &'a str,
    pub scratch: &'a Path,
    pub preview: Option<(&'a PreviewSettings, Uuid)>,
}

fn valid_revision(s: &str) -> bool {
    matches!(s.len(), 40 | 64) && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn valid_url(s: &str) -> bool {
    reqwest::Url::parse(s).is_ok_and(|u| {
        u.scheme() == "https"
            && u.host_str().is_some()
            && u.username().is_empty()
            && u.password().is_none()
            && u.query().is_none()
            && u.fragment().is_none()
            && u.path() != "/"
    })
}

fn private_dir(path: &Path, uid: u32) -> Result<(), String> {
    if !path.exists() {
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(path)
            .map_err(|_| "cannot create private Podman directory")?;
    }
    let m = std::fs::symlink_metadata(path).map_err(|_| "invalid Podman directory")?;
    if !m.is_dir()
        || m.uid() != uid
        || m.mode() & 0o077 != 0
        || std::fs::canonicalize(path).ok().as_deref() != Some(path)
    {
        return Err("untrusted Podman directory".into());
    }
    Ok(())
}

struct Engine {
    base: PathBuf,
    logs: Option<crate::build_logs::BuildLogSender>,
}

impl Engine {
    async fn open(
        scratch: &Path,
        logs: Option<crate::build_logs::BuildLogSender>,
    ) -> Result<Self, String> {
        let uid = crate::build_compose_host::run("id", &["-u"], Duration::from_secs(5))
            .await?
            .trim()
            .parse::<u32>()
            .map_err(|_| "invalid build account")?;
        if uid == 0 || !scratch.is_absolute() {
            return Err("Podman requires an unprivileged build account".into());
        }
        let m = std::fs::symlink_metadata(scratch).map_err(|_| "invalid scratch")?;
        if !m.is_dir()
            || m.uid() != uid
            || m.mode() & 0o077 != 0
            || std::fs::canonicalize(scratch).ok().as_deref() != Some(scratch)
        {
            return Err("Podman requires private canonical scratch".into());
        }
        let base = scratch.join("podman");
        if base.join("runroot").as_os_str().len() > 48 {
            return Err("Podman runroot path exceeds supported socket length".into());
        }
        private_dir(&base, uid)?;
        for name in [
            "home", "config", "data", "cache", "runtime", "storage", "runroot", "tmp",
        ] {
            private_dir(&base.join(name), uid)?;
        }
        let conf = base.join("containers.conf");
        if !conf.exists() {
            use std::io::Write;
            let mut f = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&conf)
                .map_err(|_| "cannot create Podman configuration")?;
            f.write_all(b"[engine]\nevents_logger = \"file\"\n")
                .map_err(|_| "cannot write Podman configuration")?;
        }
        let m = std::fs::symlink_metadata(&conf).map_err(|_| "invalid Podman configuration")?;
        if !m.is_file() || m.uid() != uid || m.mode() & 0o022 != 0 {
            return Err("untrusted Podman configuration".into());
        }
        let engine = Self { base, logs };
        let info: Value =
            serde_json::from_str(&engine.podman(&["info", "--format", "json"], 30).await?)
                .map_err(|_| "invalid Podman information")?;
        if info["host"]["security"]["rootless"] != true
            || info["store"]["graphRoot"].as_str().map(Path::new)
                != Some(engine.base.join("storage").as_path())
        {
            return Err("Podman is not rootless with isolated storage".into());
        }
        Ok(engine)
    }

    async fn command(
        &self,
        program: &str,
        args: &[&str],
        timeout: u64,
        ca: Option<&Path>,
    ) -> Result<String, String> {
        let mut c = Command::new(program);
        c.env_clear()
            .env("PATH", "/usr/local/bin:/usr/bin:/bin")
            .env("HOME", self.base.join("home"))
            .env("XDG_CONFIG_HOME", self.base.join("config"))
            .env("XDG_DATA_HOME", self.base.join("data"))
            .env("XDG_CACHE_HOME", self.base.join("cache"))
            .env("XDG_RUNTIME_DIR", self.base.join("runtime"))
            .env("TMPDIR", self.base.join("tmp"))
            .env("CONTAINERS_CONF", self.base.join("containers.conf"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("LC_ALL", "C");
        if let Some(ca) = ca {
            c.env("GIT_SSL_CAINFO", ca);
        }
        // The hosted fixture may expose Git diagnostics for its loopback
        // server. Production commands always discard stderr.
        if program == "podman" && args.contains(&"build") {
            c.args(args);
            crate::build_logs::run_streamed(
                c,
                program,
                Duration::from_secs(timeout),
                self.logs.clone(),
            )
            .await?;
            return Ok(String::new());
        }
        let diagnostics = cfg!(test) && ca.is_some();
        c.args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(if diagnostics {
                Stdio::inherit()
            } else {
                Stdio::null()
            })
            .kill_on_drop(true);
        let mut child = c.spawn().map_err(|_| format!("cannot start {program}"))?;
        let out = child.stdout.take().ok_or("missing output")?;
        let work = async {
            let mut bytes = Vec::new();
            out.take(1_048_577)
                .read_to_end(&mut bytes)
                .await
                .map_err(|_| "cannot read output")?;
            if bytes.len() > 1_048_576 {
                return Err("command output too large".to_owned());
            }
            let status = child.wait().await.map_err(|_| "cannot wait for command")?;
            if !status.success() {
                return Err(format!("{program} exited with {status}"));
            }
            String::from_utf8(bytes).map_err(|_| "invalid command output".to_owned())
        };
        match tokio::time::timeout(Duration::from_secs(timeout), work).await {
            Ok(r) => r,
            Err(_) => {
                let _ = child.kill().await;
                Err(format!("{program} timed out"))
            }
        }
    }

    async fn podman(&self, args: &[&str], timeout: u64) -> Result<String, String> {
        let storage = self.base.join("storage");
        let runroot = self.base.join("runroot");
        let tmp = self.base.join("tmp");
        let mut all = vec![
            "--remote=false",
            "--root",
            storage.to_str().ok_or("invalid path")?,
            "--runroot",
            runroot.to_str().ok_or("invalid path")?,
            "--storage-driver=vfs",
            "--tmpdir",
            tmp.to_str().ok_or("invalid path")?,
        ];
        all.extend_from_slice(args);
        self.command("podman", &all, timeout, None).await
    }

    async fn checkout(
        &self,
        config: &Config<'_>,
        stage: &Path,
        ca: Option<&Path>,
    ) -> Result<(), String> {
        let dir = stage.to_str().ok_or("invalid checkout path")?;
        self.command("git", &["init", "--quiet", dir], 30, ca)
            .await?;
        self.command(
            "git",
            &[
                "-C",
                dir,
                "-c",
                "http.followRedirects=false",
                "-c",
                "protocol.file.allow=never",
                "fetch",
                "--quiet",
                "--depth=1",
                "--",
                config.git_url,
                config.revision,
            ],
            300,
            ca,
        )
        .await?;
        self.command(
            "git",
            &["-C", dir, "checkout", "--quiet", "--detach", "FETCH_HEAD"],
            60,
            ca,
        )
        .await?;
        let actual = self
            .command("git", &["-C", dir, "rev-parse", "HEAD"], 15, ca)
            .await?;
        if !actual.trim().eq_ignore_ascii_case(config.revision) {
            return Err("checked-out revision mismatch".into());
        }
        Ok(())
    }
}

fn validate_containerfile(path: &Path) -> Result<(), String> {
    let m = std::fs::symlink_metadata(path).map_err(|_| "missing Containerfile")?;
    if !m.is_file() || m.len() > 65536 {
        return Err("invalid Containerfile".into());
    }
    let text = std::fs::read_to_string(path).map_err(|_| "invalid Containerfile")?;
    let mut instructions = text
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with('#'));
    if instructions.next() != Some("FROM scratch") {
        return Err("only FROM scratch is supported".into());
    }
    for line in instructions {
        if line.contains('\\') || line.contains('\r') || line.contains('\0') {
            return Err("Containerfile continuations are unsupported".into());
        }
        let (op, rest) = line
            .split_once(' ')
            .ok_or("invalid Containerfile instruction")?;
        if !matches!(
            op,
            "COPY" | "ENTRYPOINT" | "CMD" | "EXPOSE" | "USER" | "WORKDIR" | "ENV" | "LABEL"
        ) || rest.trim().is_empty()
            || rest.trim_start().starts_with("--")
            || rest.contains("://")
        {
            return Err("unsupported Containerfile instruction".into());
        }
    }
    Ok(())
}

fn container_name(project: Uuid, preview: Uuid) -> String {
    format!("fp-podman-{project}-{preview}")
}

async fn owned_container(engine: &Engine, project: Uuid, preview: Uuid) -> Result<Value, String> {
    let name = container_name(project, preview);
    let raw = engine.podman(&["container", "inspect", &name], 30).await?;
    let items: Vec<Value> =
        serde_json::from_str(&raw).map_err(|_| "invalid container inspection")?;
    let item = items.into_iter().next().ok_or("missing preview")?;
    if item["Config"]["Labels"]["io.fusionpanel.project"] != project.to_string()
        || item["Config"]["Labels"]["io.fusionpanel.preview"] != preview.to_string()
    {
        return Err("preview ownership mismatch".into());
    }
    Ok(item)
}

/// Build a pinned Git revision using an isolated, rootless Podman store.
/// Preview settings are supplied exclusively by protected operator inventory.
pub async fn build(config: &Config<'_>) -> Result<Value, String> {
    build_with_logs(config, None).await
}

pub async fn build_with_logs(
    config: &Config<'_>,
    logs: Option<crate::build_logs::BuildLogSender>,
) -> Result<Value, String> {
    build_inner(config, None, logs).await
}

// The hosted fixture owns a loopback CA. Production never accepts a caller CA.
#[cfg(test)]
pub(crate) async fn build_with_fixture_ca(config: &Config<'_>, ca: &Path) -> Result<Value, String> {
    build_inner(config, Some(ca), None).await
}

async fn build_inner(
    config: &Config<'_>,
    ca: Option<&Path>,
    logs: Option<crate::build_logs::BuildLogSender>,
) -> Result<Value, String> {
    if config.project_id.is_nil()
        || !valid_url(config.git_url)
        || !valid_revision(config.revision)
        || config
            .preview
            .is_some_and(|(s, id)| id.is_nil() || s.host_port == 0 || s.container_port == 0)
    {
        return Err("invalid Podman build configuration".into());
    }
    crate::build_logs::emit(
        logs.as_ref(),
        crate::build_logs::BuildLogStream::System,
        "Checking out pinned Git revision",
    );
    let engine = Engine::open(config.scratch, logs.clone()).await?;
    let stage = tempfile::Builder::new()
        .prefix("checkout-")
        .tempdir_in(&engine.base)
        .map_err(|_| "cannot create checkout")?;
    engine.checkout(config, stage.path(), ca).await?;
    std::fs::remove_dir_all(stage.path().join(".git")).map_err(|_| "cannot remove Git metadata")?;
    if let Some((_, preview)) = config.preview {
        let name = container_name(config.project_id, preview);
        let names = engine
            .podman(&["ps", "--all", "--format", "{{.Names}}"], 30)
            .await?;
        if names.lines().any(|n| n == name) {
            return Err("preview already exists".into());
        }
    }
    crate::build_logs::emit(
        logs.as_ref(),
        crate::build_logs::BuildLogStream::System,
        "Git revision verified; starting rootless image build",
    );
    let file = stage.path().join("Containerfile");
    validate_containerfile(&file)?;
    let tag = format!("localhost/fp-{}:{}", config.project_id, Uuid::new_v4());
    let dir = stage.path().to_str().ok_or("invalid checkout path")?;
    let file = file.to_str().ok_or("invalid Containerfile path")?;
    engine
        .podman(
            &[
                "build",
                "--network",
                "none",
                "--pull=never",
                "--memory",
                "256m",
                "--cpu-quota",
                "100000",
                "--file",
                file,
                "--tag",
                &tag,
                dir,
            ],
            900,
        )
        .await?;
    let result: Result<Value, String> = async {
        let id = engine.podman(&["image", "inspect", "--format", "{{.Id}}", &tag], 30).await?;
        let id = id.trim().trim_start_matches("sha256:");
        if id.len() != 64 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("invalid Podman image ID".into());
        }
        crate::build_logs::emit(logs.as_ref(), crate::build_logs::BuildLogStream::System, "Image built and verified");
        if let Some((settings, preview)) = config.preview {
            crate::build_logs::emit(logs.as_ref(), crate::build_logs::BuildLogStream::System, "Starting rootless preview");
            let name = container_name(config.project_id, preview);
            let project_label = format!("io.fusionpanel.project={}", config.project_id);
            let preview_label = format!("io.fusionpanel.preview={preview}");
            let port = format!("127.0.0.1:{}:{}", settings.host_port, settings.container_port);
            engine.podman(&["run", "--detach", "--name", &name, "--label", &project_label,
                "--label", &preview_label, "--network", "slirp4netns:allow_host_loopback=false",
                "--read-only", "--cap-drop", "all",
                "--security-opt", "no-new-privileges", "--user", "65534:65534",
                "--pids-limit", "32", "--memory", "64m", "--cpus", "1", "--publish", &port,
                &tag], 120).await?;
            let actual = owned_container(&engine, config.project_id, preview).await?;
            if actual["State"]["Running"] != true
                || actual["Image"].as_str().map(|s| s.trim_start_matches("sha256:")) != Some(id)
            {
                return Err("Podman preview state or image mismatch".into());
            }
            let ready = tokio::time::timeout(Duration::from_secs(30), async {
                loop {
                    if tokio::net::TcpStream::connect(("127.0.0.1", settings.host_port)).await.is_ok() {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(250)).await;
                }
            }).await;
            if ready.is_err() || owned_container(&engine, config.project_id, preview).await?["State"]["Running"] != true {
                return Err("Podman preview did not become ready".into());
            }
        }
        Ok(json!({"image_tag":tag,"image_id":format!("sha256:{id}"),"preview_running":config.preview.is_some()}))
    }.await;
    if result.is_err() {
        if let Some((_, preview)) = config.preview {
            if owned_container(&engine, config.project_id, preview)
                .await
                .is_ok()
            {
                let name = container_name(config.project_id, preview);
                let _ = engine.podman(&["rm", "--force", &name], 30).await;
            }
        }
        if engine.podman(&["image", "rm", &tag], 30).await.is_err() {
            return Err("Podman build failed; image cleanup unconfirmed".into());
        }
    }
    result
}

pub async fn remove(scratch: &Path, project: Uuid, preview: Uuid) -> Result<Value, String> {
    if project.is_nil() || preview.is_nil() {
        return Err("invalid preview identity".into());
    }
    let engine = Engine::open(scratch, None).await?;
    let name = container_name(project, preview);
    let names = engine
        .podman(&["ps", "--all", "--format", "{{.Names}}"], 30)
        .await?;
    if !names.lines().any(|n| n == name) {
        return Ok(json!({"preview_removed":true}));
    }
    let item = owned_container(&engine, project, preview).await?;
    let image = item["Image"]
        .as_str()
        .ok_or("invalid preview image")?
        .trim_start_matches("sha256:");
    if image.len() != 64 || !image.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("invalid preview image".into());
    }
    // Remove only the uniquely tagged image created for this preview.
    let tag = item["ImageName"]
        .as_str()
        .ok_or("missing preview image tag")?;
    if !tag.starts_with(&format!("localhost/fp-{project}:"))
        || !tag
            .rsplit_once(':')
            .is_some_and(|(_, s)| Uuid::parse_str(s).is_ok())
    {
        return Err("invalid preview image tag".into());
    }
    engine.podman(&["rm", "--force", &name], 60).await?;
    engine.podman(&["image", "rm", tag], 60).await?;
    Ok(json!({"preview_removed":true}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_unpinned_inputs_and_unsafe_containerfiles() {
        assert!(!valid_revision("--help"));
        assert!(!valid_url("https://user:pass@example.org/repo"));
        assert!(!valid_url("file:///tmp/repo"));
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("Containerfile");
        for bad in [
            "FROM alpine\n",
            "FROM scratch\nRUN id\n",
            "FROM scratch\nADD https://example.org/a /a\n",
            "FROM scratch\nCOPY --from=other /a /b\n",
        ] {
            std::fs::write(&f, bad).unwrap();
            assert!(validate_containerfile(&f).is_err());
        }
        std::fs::write(
            &f,
            "FROM scratch\nCOPY service /service\nENTRYPOINT [\"/service\"]\n",
        )
        .unwrap();
        assert!(validate_containerfile(&f).is_ok());
    }

    #[tokio::test]
    #[ignore = "requires hosted rootless Podman and the isolated HTTPS Git fixture"]
    async fn hosted_git_preview_lifecycle() {
        use tokio::io::AsyncWriteExt;
        let scratch = PathBuf::from(std::env::var("FP_S43_SCRATCH").unwrap());
        let url = std::env::var("FP_S43_GIT_URL").unwrap();
        let revision = std::env::var("FP_S43_REVISION").unwrap();
        let ca = PathBuf::from(std::env::var("FP_S43_CA").unwrap());
        let settings = PreviewSettings {
            host_port: std::env::var("FP_S43_PORT").unwrap().parse().unwrap(),
            container_port: 8080,
        };
        let project = Uuid::new_v4();
        let preview = Uuid::new_v4();
        let config = Config {
            project_id: project,
            git_url: &url,
            revision: &revision,
            scratch: &scratch,
            preview: Some((&settings, preview)),
        };
        let (sender, mut receiver) = tokio::sync::mpsc::channel(64);
        let log_task = tokio::spawn(async move {
            let mut logs = Vec::new();
            while let Some(log) = receiver.recv().await {
                logs.push(log);
            }
            logs
        });
        let result = build_inner(&config, Some(&ca), Some(sender))
            .await
            .expect("real Git to Podman preview");
        let logs = log_task.await.unwrap();
        assert!(logs
            .iter()
            .any(|log| log.text.contains("starting rootless image build")));
        assert!(logs.iter().any(|log| matches!(
            log.stream,
            crate::build_logs::BuildLogStream::Stdout | crate::build_logs::BuildLogStream::Stderr
        )));

        assert_eq!(result["preview_running"], true);
        let engine = Engine::open(&scratch, None).await.unwrap();
        let name = container_name(project, preview);
        async fn check_http(port: u16) {
            for _ in 0..50 {
                if let Ok(Ok(mut stream)) = tokio::time::timeout(
                    Duration::from_secs(2),
                    tokio::net::TcpStream::connect(("127.0.0.1", port)),
                )
                .await
                {
                    let response = tokio::time::timeout(Duration::from_secs(3), async {
                        stream
                            .write_all(b"GET / HTTP/1.0\r\nHost: localhost\r\n\r\n")
                            .await
                            .unwrap();
                        let mut bytes = Vec::new();
                        stream.take(4096).read_to_end(&mut bytes).await.unwrap();
                        bytes
                    })
                    .await
                    .unwrap();
                    assert!(response.starts_with(b"HTTP/1.0 200"));
                    assert!(response.ends_with(b"podman-preview"));
                    return;
                }
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            panic!("preview HTTP endpoint did not become ready");
        }
        check_http(settings.host_port).await;
        owned_container(&engine, project, preview).await.unwrap();
        engine
            .podman(&["stop", "--time", "2", &name], 30)
            .await
            .unwrap();
        assert_eq!(
            owned_container(&engine, project, preview).await.unwrap()["State"]["Running"],
            false
        );
        engine.podman(&["start", &name], 30).await.unwrap();
        check_http(settings.host_port).await;
        assert_eq!(
            remove(&scratch, project, preview).await.unwrap()["preview_removed"],
            true
        );
        let names = engine
            .podman(&["ps", "--all", "--format", "{{.Names}}"], 30)
            .await
            .unwrap();
        assert!(!names.lines().any(|n| n == name));
    }
}

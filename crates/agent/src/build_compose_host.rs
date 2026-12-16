//! Bounded build and Compose operations for trusted, operator-provisioned projects.
//! The caller resolves all paths and project IDs from protected local inventory.
#![forbid(unsafe_code)]
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use uuid::Uuid;

const OUTPUT_LIMIT: u64 = 1024 * 1024;

async fn run(program: &str, args: &[&str], timeout: Duration) -> Result<String, String> {
    let mut command = Command::new(program);
    command
        .env_clear()
        .env("PATH", "/usr/local/bin:/usr/bin:/bin")
        .env("HOME", "/nonexistent")
        .env("LC_ALL", "C")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_TERMINAL_PROMPT", "0")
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

fn protected_file(path: &Path) -> bool {
    path.is_absolute()
        && std::fs::canonicalize(path).is_ok_and(|p| p == path)
        && path.is_file()
        && path.ancestors().all(|p| {
            std::fs::symlink_metadata(p).is_ok_and(|m| m.uid() == 0 && m.mode() & 0o022 == 0)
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
    let build = match &config.flavor {
        BuildFlavor::Nixpacks => run("nixpacks", &["build", path, "--name", &tag], timeout).await,
        BuildFlavor::Buildpacks { builder } => {
            run(
                "pack",
                &["build", &tag, "--path", path, "--builder", builder],
                timeout,
            )
            .await
        }
    };
    let result = match build {
        Ok(_) => {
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
        Ok(id) if image_id(id.trim()) => Ok(BuiltImage {
            tag,
            id: id.trim().to_owned(),
        }),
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
        self.command(&["start", "--wait", "--wait-timeout", "120"])
            .await?;
        if self.containers(true).await?.len() != all.len() {
            return Err("not all project containers are running".into());
        }
        Ok(())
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

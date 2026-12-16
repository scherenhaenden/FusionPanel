#![forbid(unsafe_code)]

//! Restic repository operations. Repositories must already be initialized.
//! Credentials are supplied by the caller and never included in command errors.
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::process::Command;

pub enum Repository {
    Local(PathBuf),
    Sftp {
        user: String,
        host: String,
        path: String,
    },
    B2 {
        bucket: String,
        path: String,
    },
    Gcs {
        bucket: String,
        path: String,
    },
    S3 {
        endpoint: String,
        bucket: String,
        path: String,
    },
}

/// Avoid Debug or serialization for secrets.
pub struct Credentials {
    pub password: String,
    pub aws_access_key: Option<String>,
    pub aws_secret_key: Option<String>,
    pub b2_account_id: Option<String>,
    pub b2_account_key: Option<String>,
    pub google_credentials_file: Option<PathBuf>,
    pub ssh_auth_sock: Option<PathBuf>,
}

fn component(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 255
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        && value != "."
        && value != ".."
        && !value.starts_with('-')
}
fn remote_path(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 1024
        && !value.contains('\0')
        && value
            .split('/')
            .all(|part| part.is_empty() || component(part))
}
impl Repository {
    fn location(&self) -> Result<String, String> {
        match self {
            Self::Local(path) if path.is_absolute() && path.to_str().is_some() => {
                Ok(path.to_string_lossy().into_owned())
            }
            Self::Sftp { user, host, path }
                if component(user)
                    && component(host)
                    && path.starts_with('/')
                    && remote_path(path) =>
            {
                Ok(format!("sftp:{user}@{host}:{path}"))
            }
            Self::B2 { bucket, path } if component(bucket) && remote_path(path) => {
                Ok(format!("b2:{bucket}:{path}"))
            }
            Self::Gcs { bucket, path } if component(bucket) && remote_path(path) => {
                Ok(format!("gs:{bucket}:/{path}"))
            }
            Self::S3 {
                endpoint,
                bucket,
                path,
            } if component(bucket)
                && remote_path(path)
                && endpoint.starts_with("https://")
                && endpoint[8..].split('/').all(component) =>
            {
                Ok(format!("s3:{endpoint}/{bucket}/{path}"))
            }
            _ => Err("invalid Restic repository location".into()),
        }
    }
}

pub struct Restic {
    pub repository: Repository,
    pub credentials: Credentials,
    /// Maximum duration of each command, including restore verification.
    pub timeout: Duration,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub id: String,
}

fn snapshot_id(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|c| c.is_ascii_hexdigit())
}

impl Restic {
    async fn run(&self, args: &[&str]) -> Result<Vec<u8>, String> {
        if self.credentials.password.is_empty()
            || self.timeout.is_zero()
            || self.timeout > Duration::from_secs(86400)
        {
            return Err("invalid Restic password or timeout".into());
        }
        let location = self.repository.location()?;
        let mut command = Command::new("restic");
        command
            .env_clear()
            .env("PATH", "/usr/local/bin:/usr/bin:/bin")
            .env("RESTIC_PASSWORD", &self.credentials.password)
            .arg("--repo")
            .arg(location)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        for (key, value) in [
            (
                "AWS_ACCESS_KEY_ID",
                self.credentials.aws_access_key.as_deref(),
            ),
            (
                "AWS_SECRET_ACCESS_KEY",
                self.credentials.aws_secret_key.as_deref(),
            ),
            ("B2_ACCOUNT_ID", self.credentials.b2_account_id.as_deref()),
            ("B2_ACCOUNT_KEY", self.credentials.b2_account_key.as_deref()),
        ] {
            if let Some(value) = value {
                command.env(key, value);
            }
        }
        if let Some(path) = &self.credentials.google_credentials_file {
            command.env("GOOGLE_APPLICATION_CREDENTIALS", path);
        }
        if let Some(path) = &self.credentials.ssh_auth_sock {
            command.env("SSH_AUTH_SOCK", path);
        }
        let mut child = command.spawn().map_err(|e| format!("start Restic: {e}"))?;
        let stdout = child.stdout.take().ok_or("missing Restic stdout")?;
        let work = async {
            let mut bytes = Vec::new();
            stdout
                .take(8 * 1024 * 1024 + 1)
                .read_to_end(&mut bytes)
                .await
                .map_err(|e| format!("read Restic output: {e}"))?;
            if bytes.len() > 8 * 1024 * 1024 {
                return Err("Restic output exceeds limit".into());
            }
            let status = child
                .wait()
                .await
                .map_err(|e| format!("wait for Restic: {e}"))?;
            if !status.success() {
                return Err(format!("Restic exited with {status}"));
            }
            Ok(bytes)
        };
        match tokio::time::timeout(self.timeout, work).await {
            Ok(result) => result,
            Err(_) => {
                let _ = child.kill().await;
                Err("Restic timed out".into())
            }
        }
    }

    /// Back up a directory and verify the resulting snapshot exists.
    pub async fn backup(&self, source: &Path, tag: &str) -> Result<Snapshot, String> {
        if !source.is_absolute() || !source.is_dir() || !component(tag) {
            return Err("invalid backup source or tag".into());
        }
        let source = source.to_str().ok_or("non-UTF8 backup source")?;
        let output = self
            .run(&["backup", "--json", "--quiet", "--tag", tag, "--", source])
            .await?;
        let id = output
            .split(|b| *b == b'\n')
            .filter_map(|line| serde_json::from_slice::<Value>(line).ok())
            .find(|v| v["message_type"] == "summary")
            .and_then(|v| v["snapshot_id"].as_str().map(str::to_owned))
            .filter(|id| snapshot_id(id))
            .ok_or("Restic did not return a full snapshot ID")?;
        let snapshots = self.run(&["snapshots", "--json", &id]).await?;
        let snapshots: Value =
            serde_json::from_slice(&snapshots).map_err(|_| "invalid Restic snapshots response")?;
        if !snapshots.as_array().is_some_and(|items| {
            items
                .iter()
                .any(|item| item["id"].as_str() == Some(id.as_str()))
        }) {
            return Err("created snapshot not found in repository".into());
        }
        Ok(Snapshot { id })
    }

    /// Restore into a new independent directory. Existing destinations are
    /// rejected. The caller must own the destination parent exclusively.
    pub async fn restore_staged(&self, id: &str, destination: &Path) -> Result<(), String> {
        if !snapshot_id(id) || !destination.is_absolute() || destination.exists() {
            return Err("invalid snapshot or restore destination already exists".into());
        }
        let parent = destination.parent().ok_or("missing destination parent")?;
        let stage =
            tempfile::TempDir::new_in(parent).map_err(|e| format!("create restore stage: {e}"))?;
        let tree = stage.path().join("tree");
        let target = tree.to_str().ok_or("non-UTF8 restore path")?;
        self.run(&["restore", "--verify", "--target", target, id])
            .await?;
        if !tree.is_dir() || destination.exists() {
            return Err("restore stage missing or destination already exists".into());
        }
        std::fs::rename(&tree, destination).map_err(|e| format!("publish restore stage: {e}"))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_repository_and_snapshot_identifiers() {
        assert!(Repository::Sftp {
            user: "backup".into(),
            host: "host.example".into(),
            path: "/backups/site".into()
        }
        .location()
        .is_ok());
        assert!(Repository::B2 {
            bucket: "bucket".into(),
            path: "../escape".into()
        }
        .location()
        .is_err());
        assert!(Repository::S3 {
            endpoint: "http://example.org".into(),
            bucket: "bucket".into(),
            path: "site".into()
        }
        .location()
        .is_err());
        assert!(snapshot_id(&"a".repeat(64)));
        assert!(!snapshot_id("latest"));
    }
}

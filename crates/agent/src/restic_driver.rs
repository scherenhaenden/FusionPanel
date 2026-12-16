#![forbid(unsafe_code)]

//! Restic repository operations. Repositories must already be initialized.
//! Credentials are supplied by the caller and never included in command errors.
use serde_json::Value;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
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
    pub s3_ca_file: Option<PathBuf>,
    /// Optional pinned SSH transport. Paths must be protected inventory files.
    pub sftp_transport: Option<SftpTransport>,
}

/// Explicit SFTP connection settings for a protected private key and host key database.
pub struct SftpTransport {
    pub port: u16,
    pub identity_file: PathBuf,
    pub known_hosts: PathBuf,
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
fn https_endpoint(value: &str) -> bool {
    let Some(rest) = value.strip_prefix("https://") else {
        return false;
    };
    let mut parts = rest.split('/');
    let authority = parts.next().unwrap_or("");
    let (host, port) = match authority.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (authority, None),
    };
    component(host)
        && !host.contains("..")
        && port.is_none_or(|p| p.parse::<u16>().is_ok_and(|n| n != 0))
        && parts.all(component)
}

fn site_path(path: &Path) -> bool {
    site_path_under(path, Path::new("/srv/fusionpanel/sites"))
}

fn site_path_under(path: &Path, base: &Path) -> bool {
    path.strip_prefix(base).is_ok_and(|relative| {
        let mut components = relative.components();
        matches!(components.next(), Some(Component::Normal(_)))
            && components.all(|c| matches!(c, Component::Normal(_)))
    }) && !path.as_os_str().is_empty()
}

fn protected_directory(path: &Path) -> bool {
    path.is_absolute()
        && std::fs::canonicalize(path).is_ok_and(|p| p == path)
        && path.is_dir()
        && path.ancestors().all(|p| {
            std::fs::symlink_metadata(p)
                .is_ok_and(|m| m.is_dir() && m.uid() == 0 && m.mode() & 0o022 == 0)
        })
}

/// Production paths remain root-owned. The test-only policy permits a private
/// temporary directory and an explicitly extracted real Restic executable.
enum PathPolicy {
    Production,
    #[cfg(test)]
    Fixture {
        root: PathBuf,
        executable: PathBuf,
    },
}
impl PathPolicy {
    fn site(&self, path: &Path) -> bool {
        match self {
            Self::Production => site_path(path),
            #[cfg(test)]
            Self::Fixture { root, .. } => site_path_under(path, &root.join("sites")),
        }
    }
    fn directory(&self, path: &Path) -> bool {
        match self {
            Self::Production => protected_directory(path),
            #[cfg(test)]
            Self::Fixture { root, .. } => {
                let Ok(meta) = std::fs::metadata(root) else {
                    return false;
                };
                path.is_absolute()
                    && path.starts_with(root)
                    && std::fs::canonicalize(path).is_ok_and(|p| p == path)
                    && path
                        .ancestors()
                        .take_while(|p| p.starts_with(root))
                        .all(|p| {
                            std::fs::symlink_metadata(p).is_ok_and(|m| {
                                m.is_dir() && m.uid() == meta.uid() && m.mode() & 0o022 == 0
                            })
                        })
            }
        }
    }
    fn trusted_file(&self, path: &Path) -> bool {
        let Some(parent) = path.parent() else {
            return false;
        };
        if !self.directory(parent)
            || !path.is_absolute()
            || !std::fs::canonicalize(path).is_ok_and(|p| p == path)
        {
            return false;
        }
        let Ok(file) = std::fs::symlink_metadata(path) else {
            return false;
        };
        let Ok(dir) = std::fs::metadata(parent) else {
            return false;
        };
        file.is_file() && file.uid() == dir.uid() && file.mode() & 0o022 == 0
    }
    fn site_tree(&self, path: &Path) -> bool {
        match self {
            Self::Production => path.starts_with("/srv/fusionpanel/sites"),
            #[cfg(test)]
            Self::Fixture { root, .. } => path.starts_with(root.join("sites")),
        }
    }
    fn executable(&self) -> &Path {
        match self {
            Self::Production => Path::new("restic"),
            #[cfg(test)]
            Self::Fixture { executable, .. } => executable,
        }
    }
}

fn destination_absent(path: &Path) -> bool {
    matches!(std::fs::symlink_metadata(path), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
}

impl Repository {
    fn location(&self, policy: &PathPolicy) -> Result<String, String> {
        match self {
            Self::Local(path) if policy.directory(path) && path.to_str().is_some() => {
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
            } if component(bucket) && remote_path(path) && https_endpoint(endpoint) => {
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
    async fn run(&self, args: &[&str], policy: &PathPolicy) -> Result<Vec<u8>, String> {
        if self.credentials.password.is_empty()
            || self.timeout.is_zero()
            || self.timeout > Duration::from_secs(86400)
        {
            return Err("invalid Restic password or timeout".into());
        }
        let location = self.repository.location(policy)?;
        let mut command = Command::new(policy.executable());
        command
            .env_clear()
            .env("PATH", "/usr/local/bin:/usr/bin:/bin")
            .env("RESTIC_PASSWORD", &self.credentials.password)
            .arg("--no-cache")
            .arg("--repo")
            .arg(location)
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
        // SSH uses the account's configured home. Supply HOME only when
        // the root-managed directory is protected.
        if protected_directory(Path::new("/root")) {
            command.env("HOME", "/root");
        }
        if let Some(path) = &self.credentials.google_credentials_file {
            command.env("GOOGLE_APPLICATION_CREDENTIALS", path);
        }
        if let Some(path) = &self.credentials.s3_ca_file {
            if !matches!(self.repository, Repository::S3 { .. }) || !policy.trusted_file(path) {
                return Err("untrusted S3 CA file".into());
            }
            command.env("SSL_CERT_FILE", path);
        }
        if let Some(transport) = &self.credentials.sftp_transport {
            let safe_path = |path: &Path| {
                policy.trusted_file(path)
                    && path.to_str().is_some_and(|s| {
                        s.bytes()
                            .all(|c| c.is_ascii_alphanumeric() || b"/._-".contains(&c))
                    })
            };
            let private_key = std::fs::symlink_metadata(&transport.identity_file)
                .is_ok_and(|m| m.is_file() && m.mode() & 0o077 == 0);
            if !matches!(self.repository, Repository::Sftp { .. })
                || self.credentials.ssh_auth_sock.is_some()
                || transport.port == 0
                || !safe_path(&transport.identity_file)
                || !safe_path(&transport.known_hosts)
                || !private_key
            {
                return Err("invalid or untrusted SFTP transport".into());
            }
            // Restic splits sftp.args into argv and appends it to the SSH invocation.
            // Restrict paths above so no option or shell syntax can be injected.
            let ssh_args = format!(
                "-F /dev/null -p {} -oBatchMode=yes -oIdentitiesOnly=yes -oIdentityAgent=none -oStrictHostKeyChecking=yes -oGlobalKnownHostsFile=/dev/null -oUserKnownHostsFile={} -oConnectTimeout=10 -i {}",
                transport.port,
                transport.known_hosts.display(),
                transport.identity_file.display(),
            );
            command.arg("-o").arg(format!("sftp.args={ssh_args}"));
        }
        if let Some(path) = &self.credentials.ssh_auth_sock {
            command.env("SSH_AUTH_SOCK", path);
        }
        command.args(args);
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
        self.backup_with(source, tag, &PathPolicy::Production).await
    }

    async fn backup_with(
        &self,
        source: &Path,
        tag: &str,
        policy: &PathPolicy,
    ) -> Result<Snapshot, String> {
        if !policy.site(source)
            || !source.is_dir()
            || !std::fs::canonicalize(source).is_ok_and(|p| p == source)
            || !component(tag)
        {
            return Err("invalid backup source or tag".into());
        }
        if let Repository::Local(repository) = &self.repository {
            if source.starts_with(repository) || repository.starts_with(source) {
                return Err("local repository must be separate from backup source".into());
            }
        }
        let source = source.to_str().ok_or("non-UTF8 backup source")?;
        let output = self
            .run(
                &["backup", "--json", "--quiet", "--tag", tag, "--", source],
                policy,
            )
            .await?;
        let id = output
            .split(|b| *b == b'\n')
            .filter_map(|line| serde_json::from_slice::<Value>(line).ok())
            .find(|v| v["message_type"] == "summary")
            .and_then(|v| v["snapshot_id"].as_str().map(str::to_owned))
            .filter(|id| snapshot_id(id))
            .ok_or("Restic did not return a full snapshot ID")?;
        let snapshots = self.run(&["snapshots", "--json", &id], policy).await?;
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

    /// Restore a tagged snapshot into a new independent directory. The caller
    /// supplies the authorized tenant/site tag from trusted inventory.
    pub async fn restore_staged(
        &self,
        id: &str,
        expected_tag: &str,
        expected_source: &Path,
        destination: &Path,
    ) -> Result<(), String> {
        self.restore_with(
            id,
            expected_tag,
            expected_source,
            destination,
            &PathPolicy::Production,
        )
        .await
    }

    async fn restore_with(
        &self,
        id: &str,
        expected_tag: &str,
        expected_source: &Path,
        destination: &Path,
        policy: &PathPolicy,
    ) -> Result<(), String> {
        let parent = destination.parent().ok_or("missing destination parent")?;
        if !snapshot_id(id)
            || !component(expected_tag)
            || !policy.directory(parent)
            || !policy.site(expected_source)
            || !destination_absent(destination)
            || destination.file_name().is_none()
            || policy.site_tree(destination)
        {
            return Err("invalid snapshot, tag, or protected restore destination".into());
        }
        if let Repository::Local(repository) = &self.repository {
            if destination.starts_with(repository) || repository.starts_with(destination) {
                return Err("restore destination must be separate from repository".into());
            }
        }
        let output = self.run(&["snapshots", "--json", id], policy).await?;
        let snapshots: Value =
            serde_json::from_slice(&output).map_err(|_| "invalid snapshots response")?;
        let snapshot = snapshots
            .as_array()
            .and_then(|a| {
                a.iter().find(|s| {
                    s["id"].as_str() == Some(id)
                        && s["tags"].as_array().is_some_and(|tags| {
                            tags.iter().any(|tag| tag.as_str() == Some(expected_tag))
                        })
                })
            })
            .ok_or("snapshot missing or not authorized for this tag")?;
        let paths = snapshot["paths"]
            .as_array()
            .ok_or("snapshot paths missing")?;
        if paths.len() != 1 {
            return Err("expected exactly one snapshot source".into());
        }
        let source = paths[0].as_str().ok_or("invalid snapshot source")?;
        if !policy.site(Path::new(source))
            || Path::new(source) != expected_source
            || !source.split('/').skip(1).all(component)
        {
            return Err("snapshot source is outside the site inventory".into());
        }
        let selection = format!("{id}:{source}");
        let stage =
            tempfile::TempDir::new_in(parent).map_err(|e| format!("create restore stage: {e}"))?;
        let tree = stage.path().join("tree");
        let target = tree.to_str().ok_or("non-UTF8 restore path")?;
        self.run(
            &["restore", "--verify", "--target", target, &selection],
            policy,
        )
        .await?;
        if !tree.is_dir() || !destination_absent(destination) {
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
        .location(&PathPolicy::Production)
        .is_ok());
        assert!(Repository::B2 {
            bucket: "bucket".into(),
            path: "../escape".into()
        }
        .location(&PathPolicy::Production)
        .is_err());
        assert!(Repository::S3 {
            endpoint: "http://example.org".into(),
            bucket: "bucket".into(),
            path: "site".into()
        }
        .location(&PathPolicy::Production)
        .is_err());
        assert!(https_endpoint("https://storage.example:9000"));
        assert!(!https_endpoint("https://user@storage.example"));
        assert!(!site_path(Path::new("/")));
        assert!(!site_path(Path::new("/srv/fusionpanel/sites/../other")));
        assert!(site_path(Path::new("/srv/fusionpanel/sites/example.test")));
        assert!(snapshot_id(&"a".repeat(64)));
        assert!(!snapshot_id("latest"));
    }
}

#[cfg(test)]
mod live_tests;

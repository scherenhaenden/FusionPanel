//! Opt-in, hosted-runner-only WordPress database recovery qualification.
//! The destination must be a distinct, empty schema with a schema-only user.
#![forbid(unsafe_code)]

use fusionpanel_agent_protocol::WordPressUpdatePayload;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::net::IpAddr;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const MAX_DUMP: u64 = 256 * 1024 * 1024;
const MAX_QUERY: u64 = 64 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RestoreConfig {
    host: String,
    port: u16,
    source_database: String,
    source_user: String,
    target_database: String,
    target_user: String,
    target_password: String,
    client_dir: PathBuf,
}

fn identifier(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn hosted() -> bool {
    std::env::var("GITHUB_ACTIONS").as_deref() == Ok("true")
        && std::env::var("RUNNER_ENVIRONMENT").as_deref() == Ok("github-hosted")
}

pub fn configured(payload: &WordPressUpdatePayload) -> Result<Option<RestoreConfig>, String> {
    let Some(path) = std::env::var_os("FUSIONPANEL_WORDPRESS_DB_RESTORE_CONFIG") else {
        return Ok(None);
    };
    if !hosted() {
        return Err("database recovery qualification requires a hosted disposable runner".into());
    }
    let path = PathBuf::from(path);
    let canonical = fs::canonicalize(&path).map_err(|_| "invalid recovery configuration")?;
    let meta = fs::symlink_metadata(&path).map_err(|_| "invalid recovery configuration")?;
    let parent = path.parent().ok_or("invalid recovery configuration")?;
    let parent_meta = fs::symlink_metadata(parent).map_err(|_| "invalid recovery configuration")?;
    if canonical != path
        || !meta.is_file()
        || meta.nlink() != 1
        || meta.len() > 16384
        || meta.mode() & 0o077 != 0
        || !parent_meta.is_dir()
        || parent_meta.mode() & 0o077 != 0
        || parent_meta.uid() != meta.uid()
    {
        return Err("invalid recovery configuration permissions".into());
    }
    let config: RestoreConfig =
        serde_json::from_slice(&fs::read(path).map_err(|_| "invalid recovery configuration")?)
            .map_err(|_| "invalid recovery configuration")?;
    let address: IpAddr = config
        .host
        .parse()
        .map_err(|_| "invalid recovery address")?;
    let local = match address {
        IpAddr::V4(ip) => ip.is_loopback() || ip.is_private(),
        IpAddr::V6(ip) => ip.is_loopback() || ip.is_unique_local(),
    };
    if !local
        || config.port == 0
        || config.host != payload.db_host
        || config.port != payload.db_port
        || config.source_database != payload.db_name
        || config.source_user != payload.db_user
        || !identifier(&config.source_database)
        || !identifier(&config.target_database)
        || !identifier(&config.source_user)
        || !identifier(&config.target_user)
        || config
            .source_database
            .eq_ignore_ascii_case(&config.target_database)
        || config.source_user.eq_ignore_ascii_case(&config.target_user)
        || config.target_user.eq_ignore_ascii_case("root")
        || config.target_password.len() < 12
        || !config.client_dir.is_absolute()
        || fs::canonicalize(&config.client_dir).map_err(|_| "invalid recovery client directory")?
            != config.client_dir
    {
        return Err("invalid independent database recovery binding".into());
    }
    let client_dir = fs::symlink_metadata(&config.client_dir)
        .map_err(|_| "invalid recovery client directory")?;
    if !client_dir.is_dir()
        || client_dir.mode() & 0o022 != 0
        || (client_dir.uid() != 0 && client_dir.uid() != meta.uid())
    {
        return Err("untrusted recovery client directory".into());
    }
    for name in ["mariadb", "mariadb-dump"] {
        let client = fs::symlink_metadata(config.client_dir.join(name))
            .map_err(|_| "invalid recovery client")?;
        if !client.is_file()
            || client.nlink() != 1
            || client.mode() & 0o022 != 0
            || client.mode() & 0o111 == 0
            || (client.uid() != 0 && client.uid() != meta.uid())
        {
            return Err("untrusted recovery client".into());
        }
    }
    Ok(Some(config))
}

impl RestoreConfig {
    fn command(&self, program: &str, user: &str, password: &str) -> Command {
        let mut command = Command::new(self.client_dir.join(program));
        command
            .arg("--no-defaults")
            .arg("--protocol=tcp")
            .arg(format!("--host={}", self.host))
            .arg(format!("--port={}", self.port))
            .arg(format!("--user={user}"))
            .env("MYSQL_PWD", password)
            .stderr(Stdio::null());
        command
    }

    fn query(&self, user: &str, password: &str, db: &str, sql: &str) -> Result<String, String> {
        let output = tempfile::NamedTempFile::new().map_err(|_| "cannot create query output")?;
        let mut command = self.command("mariadb", user, password);
        command
            .arg(format!("--database={db}"))
            .args(["--batch", "--skip-column-names", "--raw", "--execute", sql])
            .stdout(Stdio::from(
                output.reopen().map_err(|_| "cannot open query output")?,
            ))
            .stdin(Stdio::null());
        run(&mut command, output.path(), MAX_QUERY)?;
        let mut text = String::new();
        File::open(output.path())
            .and_then(|f| f.take(MAX_QUERY + 1).read_to_string(&mut text))
            .map_err(|_| "invalid query output")?;
        if text.len() as u64 > MAX_QUERY {
            return Err("query output exceeds limit".into());
        }
        Ok(text)
    }

    fn verify_target(&self) -> Result<(), String> {
        let grants = self.query(
            &self.target_user,
            &self.target_password,
            &self.target_database,
            "SHOW GRANTS FOR CURRENT_USER",
        )?;
        let schema_grant = format!("GRANT ALL PRIVILEGES ON `{}`.* TO ", self.target_database);
        let mut has_schema = false;
        for line in grants.lines() {
            if line.contains("WITH GRANT OPTION") {
                return Err("unsafe target grants".into());
            }
            if line.starts_with(&schema_grant) {
                has_schema = true;
            } else if !line.starts_with("GRANT USAGE ON *.* TO ") {
                return Err("target account has additional privileges".into());
            }
        }
        if !has_schema {
            return Err("target account lacks exclusive schema grant".into());
        }
        let count = self.query(&self.target_user, &self.target_password, &self.target_database,
            "SELECT (SELECT COUNT(*) FROM information_schema.TABLES WHERE TABLE_SCHEMA=DATABASE()) + (SELECT COUNT(*) FROM information_schema.ROUTINES WHERE ROUTINE_SCHEMA=DATABASE()) + (SELECT COUNT(*) FROM information_schema.EVENTS WHERE EVENT_SCHEMA=DATABASE()) + (SELECT COUNT(*) FROM information_schema.TRIGGERS WHERE TRIGGER_SCHEMA=DATABASE())")?;
        if count.trim() != "0" {
            return Err("recovery target is not empty".into());
        }
        Ok(())
    }

    pub fn snapshot(&self, payload: &WordPressUpdatePayload, dir: &Path) -> Result<(), String> {
        self.verify_target()?;
        let unsupported = self.query(&payload.db_user, &payload.db_password, &payload.db_name,
            "SELECT (SELECT COUNT(*) FROM information_schema.TABLES WHERE TABLE_SCHEMA=DATABASE() AND (TABLE_TYPE <> 'BASE TABLE' OR ENGINE IS NULL OR ENGINE <> 'InnoDB')) + (SELECT COUNT(*) FROM information_schema.ROUTINES WHERE ROUTINE_SCHEMA=DATABASE()) + (SELECT COUNT(*) FROM information_schema.EVENTS WHERE EVENT_SCHEMA=DATABASE()) + (SELECT COUNT(*) FROM information_schema.TRIGGERS WHERE TRIGGER_SCHEMA=DATABASE())")?;
        if unsupported.trim() != "0" {
            return Err("only transactional WordPress tables are supported".into());
        }
        let path = dir.join("database.sql");
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
            .map_err(|_| "cannot create database snapshot")?;
        let mut command = self.command("mariadb-dump", &payload.db_user, &payload.db_password);
        command
            .args([
                "--single-transaction",
                "--quick",
                "--skip-lock-tables",
                "--no-tablespaces",
                "--skip-add-locks",
                "--skip-add-drop-table",
                "--hex-blob",
                &payload.db_name,
            ])
            .stdout(Stdio::from(file))
            .stdin(Stdio::null());
        // The database is passed as a positional argument to mariadb-dump.
        run(&mut command, &path, MAX_DUMP)?;
        let hash = digest(&path)?;
        if fs::metadata(&path).map_err(|_| "invalid snapshot")?.len() == 0 {
            return Err("empty database snapshot".into());
        }
        let mut checksum = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(dir.join("database.sha256"))
            .map_err(|_| "cannot save snapshot checksum")?;
        checksum
            .write_all(hash.as_bytes())
            .and_then(|_| checksum.sync_all())
            .map_err(|_| "cannot sync snapshot checksum")?;
        File::open(&path)
            .and_then(|f| f.sync_all())
            .map_err(|_| "cannot sync snapshot")?;
        File::open(dir)
            .and_then(|f| f.sync_all())
            .map_err(|_| "cannot sync snapshot directory".to_string())
    }

    pub fn restore(&self, dir: &Path) -> Result<(), String> {
        if !hosted() {
            return Err("database recovery requires hosted runner".into());
        }
        let path = dir.join("database.sql");
        let expected = fs::read_to_string(dir.join("database.sha256"))
            .map_err(|_| "missing snapshot checksum")?;
        if expected != digest(&path)? {
            return Err("database snapshot checksum mismatch".into());
        }
        self.verify_target()?;
        let mut command = self.command("mariadb", &self.target_user, &self.target_password);
        command
            .arg("--binary-mode")
            .arg(format!("--database={}", self.target_database))
            .stdin(Stdio::from(
                File::open(&path).map_err(|_| "missing snapshot")?,
            ))
            .stdout(Stdio::null());
        run(&mut command, &path, MAX_DUMP)
    }

    pub fn target(&self) -> (&str, &str, &str) {
        (
            &self.target_database,
            &self.target_user,
            &self.target_password,
        )
    }
}

fn digest(path: &Path) -> Result<String, String> {
    let file = File::open(path).map_err(|_| "cannot read snapshot")?;
    let mut hash = Sha256::new();
    let mut input = file.take(MAX_DUMP + 1);
    let mut buf = [0; 65536];
    let mut size = 0u64;
    loop {
        let n = input.read(&mut buf).map_err(|_| "cannot read snapshot")?;
        if n == 0 {
            break;
        }
        size += n as u64;
        if size > MAX_DUMP {
            return Err("snapshot exceeds limit".into());
        }
        hash.update(&buf[..n]);
    }
    Ok(hex::encode(hash.finalize()))
}

fn run(command: &mut Command, output: &Path, limit: u64) -> Result<(), String> {
    let mut child = command
        .spawn()
        .map_err(|_| "cannot start database client")?;
    let start = Instant::now();
    loop {
        let oversized = fs::metadata(output).map_or(true, |m| m.len() > limit);
        if oversized || start.elapsed() > Duration::from_secs(180) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("database client exceeded resource limit".into());
        }
        match child.try_wait().map_err(|_| "database client failed")? {
            Some(status) if status.success() => {
                if fs::metadata(output).map_or(true, |m| m.len() > limit) {
                    return Err("database client exceeded resource limit".into());
                }
                return Ok(());
            }
            Some(_) => return Err("database client failed".into()),
            None => std::thread::sleep(Duration::from_millis(100)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires hosted disposable MariaDB after WordPress restore"]
    fn hosted_rejects_nonempty_target() {
        assert!(hosted());
        let path = std::env::var("FUSIONPANEL_WORDPRESS_DB_RESTORE_CONFIG").unwrap();
        let config: RestoreConfig = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        assert_eq!(
            config.verify_target().unwrap_err(),
            "recovery target is not empty"
        );
    }

    #[test]
    fn restrict_database_identifiers() {
        assert!(identifier("wordpress123"));
        for invalid in ["", "a_b", "a%", "a`", "a;DROP", "root@host"] {
            assert!(!identifier(invalid));
        }
    }
}

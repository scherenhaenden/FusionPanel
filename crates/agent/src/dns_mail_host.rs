//! Bounded host operations for operator-provisioned BIND and mail services.
//! Paths must come from trusted local inventory, never directly from jobs.
#![forbid(unsafe_code)]

use std::fs;
use std::io::Write;
use std::os::unix::fs::{chown, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub trait HostCommandRunner {
    fn run(&self, program: &str, args: &[&str]) -> Result<(), String>;
    fn output(&self, _program: &str, _args: &[&str]) -> Result<String, String> {
        Err("command output unavailable".into())
    }
}

pub struct SystemHostCommandRunner;

impl HostCommandRunner for SystemHostCommandRunner {
    fn output(&self, program: &str, args: &[&str]) -> Result<String, String> {
        let file = tempfile::NamedTempFile::new().map_err(|e| e.to_string())?;
        let stdout = file.reopen().map_err(|e| e.to_string())?;
        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::from(stdout))
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        let deadline = Instant::now() + Duration::from_secs(90);
        loop {
            match child.try_wait().map_err(|e| e.to_string())? {
                Some(status) if status.success() => break,
                Some(status) => return Err(format!("{program} exited with {status}")),
                None if Instant::now() >= deadline => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("{program} timed out"));
                }
                None => std::thread::sleep(Duration::from_millis(100)),
            }
        }
        let metadata = file.as_file().metadata().map_err(|e| e.to_string())?;
        if metadata.len() > 65536 {
            return Err("command output exceeds limit".into());
        }
        std::fs::read_to_string(file.path()).map_err(|e| e.to_string())
    }
    fn run(&self, program: &str, args: &[&str]) -> Result<(), String> {
        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("{program}: {e}"))?;
        let deadline = Instant::now() + Duration::from_secs(90);
        loop {
            match child.try_wait().map_err(|e| format!("{program}: {e}"))? {
                Some(status) if status.success() => return Ok(()),
                Some(status) => return Err(format!("{program} exited with {status}")),
                None if Instant::now() >= deadline => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("{program} timed out"));
                }
                None => std::thread::sleep(Duration::from_millis(100)),
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct BindSigningConfig {
    pub domain: String,
    /// Existing unsigned zone, key directory and signed zone referenced by BIND.
    pub unsigned_zone: PathBuf,
    pub key_dir: PathBuf,
    pub signed_zone: PathBuf,
}

#[derive(Debug, Clone)]
pub struct MailRelayConfig {
    /// Existing Postfix configuration directory, containing main.cf and master.cf.
    pub postfix_dir: PathBuf,
    /// Operator-designated Rspamd local.d/worker-proxy.inc.
    pub rspamd_proxy_include: PathBuf,
    pub relay_host: String,
    pub relay_port: u16,
    /// Loopback-only Rspamd milter listener.
    pub milter_port: u16,
}

fn valid_domain(domain: &str) -> bool {
    domain.len() <= 253
        && domain.contains('.')
        && domain.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

fn trusted_existing(path: &Path, directory: bool) -> Result<(), String> {
    if !path.is_absolute() || fs::canonicalize(path).map_err(|e| e.to_string())? != path {
        return Err("path must exist and be canonical".into());
    }
    for p in path.ancestors() {
        let m = fs::symlink_metadata(p).map_err(|e| e.to_string())?;
        if m.uid() != 0 || m.mode() & 0o022 != 0 {
            return Err("host paths must be root-owned and protected".into());
        }
    }
    let m = fs::metadata(path).map_err(|e| e.to_string())?;
    if (directory && !m.is_dir()) || (!directory && !m.is_file()) {
        return Err("unexpected host path type".into());
    }
    Ok(())
}

fn read_bounded(path: &Path) -> Result<Vec<u8>, String> {
    let m = fs::metadata(path).map_err(|e| e.to_string())?;
    if m.len() > 32 * 1024 * 1024 {
        return Err("managed file exceeds 32 MiB".into());
    }
    fs::read(path).map_err(|e| e.to_string())
}

fn replace(path: &Path, bytes: &[u8], mode: u32) -> Result<(), String> {
    let parent = path.parent().ok_or("missing parent directory")?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    // Preserve the existing service group when replacing a restricted file.
    if let Ok(metadata) = fs::symlink_metadata(path) {
        if !metadata.file_type().is_file() {
            return Err("managed target is not a regular file".into());
        }
        let current = tmp.as_file().metadata().map_err(|e| e.to_string())?;
        if current.uid() != metadata.uid() || current.gid() != metadata.gid() {
            chown(tmp.path(), Some(metadata.uid()), Some(metadata.gid()))
                .map_err(|e| e.to_string())?;
        }
    }
    tmp.as_file()
        .set_permissions(fs::Permissions::from_mode(mode))
        .map_err(|e| e.to_string())?;
    tmp.write_all(bytes)
        .and_then(|_| tmp.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    tmp.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}

fn path_str(path: &Path) -> Result<&str, String> {
    path.to_str().ok_or_else(|| "non-UTF8 host path".into())
}

/// Sign using already provisioned BIND keys and their timing metadata.
/// Publishing parent DS records remains the operator's responsibility.
pub fn sign_bind_zone(
    config: &BindSigningConfig,
    runner: &dyn HostCommandRunner,
) -> Result<(), String> {
    if !valid_domain(&config.domain) || config.unsigned_zone == config.signed_zone {
        return Err("invalid zone identity or paths".into());
    }
    trusted_existing(&config.unsigned_zone, false)?;
    trusted_existing(&config.key_dir, true)?;
    trusted_existing(&config.signed_zone, false)?;
    let parent = config
        .signed_zone
        .parent()
        .ok_or("missing signed zone directory")?;
    let staging = tempfile::tempdir_in(parent).map_err(|e| e.to_string())?;
    let signed = staging.path().join("signed.zone");
    let domain = config.domain.as_str();
    runner.run(
        "named-checkzone",
        &[domain, path_str(&config.unsigned_zone)?],
    )?;
    runner.run(
        "dnssec-signzone",
        &[
            "-S",
            "-n",
            "2",
            "-K",
            path_str(&config.key_dir)?,
            "-d",
            path_str(staging.path())?,
            "-o",
            domain,
            "-f",
            path_str(&signed)?,
            path_str(&config.unsigned_zone)?,
        ],
    )?;
    runner.run("dnssec-verify", &["-o", domain, path_str(&signed)?])?;
    runner.run("named-checkzone", &[domain, path_str(&signed)?])?;
    let new = read_bounded(&signed)?;
    let old = read_bounded(&config.signed_zone)?;
    let mode = fs::metadata(&config.signed_zone)
        .map_err(|e| e.to_string())?
        .permissions()
        .mode()
        & 0o777;
    replace(&config.signed_zone, &new, mode)?;
    let result = runner
        .run("named-checkconf", &[])
        .and_then(|_| runner.run("rndc", &["reload", domain]));
    if let Err(error) = result {
        let recovery = replace(&config.signed_zone, &old, mode)
            .and_then(|_| runner.run("rndc", &["reload", domain]));
        return Err(match recovery {
            Ok(()) => format!("signing activation failed; previous zone restored: {error}"),
            Err(e) => format!("signing activation failed: {error}; rollback failed: {e}"),
        });
    }
    Ok(())
}

/// Stage Postfix changes, then synchronize the Rspamd milter listener.
/// Requires an existing managed Rspamd proxy include and Postfix configuration.
pub fn sync_mail_relay(
    config: &MailRelayConfig,
    runner: &dyn HostCommandRunner,
) -> Result<(), String> {
    if !valid_domain(&config.relay_host) || config.relay_port == 0 || config.milter_port < 1024 {
        return Err("invalid relay or milter endpoint".into());
    }
    trusted_existing(&config.postfix_dir, true)?;
    trusted_existing(&config.rspamd_proxy_include, false)?;
    let main = config.postfix_dir.join("main.cf");
    let master = config.postfix_dir.join("master.cf");
    trusted_existing(&main, false)?;
    trusted_existing(&master, false)?;
    let parent = config
        .postfix_dir
        .parent()
        .ok_or("missing postfix parent")?;
    let staging = tempfile::tempdir_in(parent).map_err(|e| e.to_string())?;
    let old_main = read_bounded(&main)?;
    let old_rspamd = read_bounded(&config.rspamd_proxy_include)?;
    let main_mode = fs::metadata(&main)
        .map_err(|e| e.to_string())?
        .permissions()
        .mode()
        & 0o777;
    let rspamd_mode = fs::metadata(&config.rspamd_proxy_include)
        .map_err(|e| e.to_string())?
        .permissions()
        .mode()
        & 0o777;
    replace(&staging.path().join("main.cf"), &old_main, main_mode)?;
    replace(
        &staging.path().join("master.cf"),
        &read_bounded(&master)?,
        0o600,
    )?;
    let relay = format!("relayhost = [{}]:{}", config.relay_host, config.relay_port);
    let existing = runner.output(
        "postconf",
        &["-c", path_str(staging.path())?, "-h", "smtpd_milters"],
    )?;
    let existing = existing.trim();
    if existing.len() > 4096 || existing.chars().any(|c| c.is_control()) {
        return Err("invalid existing Postfix milter configuration".into());
    }
    let endpoint = format!("inet:127.0.0.1:{}", config.milter_port);
    let milters = if existing.is_empty() {
        endpoint
    } else if existing
        .split(|c: char| c == ',' || c.is_whitespace())
        .any(|s| s == endpoint)
    {
        existing.to_owned()
    } else {
        format!("{existing}, {endpoint}")
    };
    let milter = format!("smtpd_milters = {milters}");
    runner.run(
        "postconf",
        &[
            "-c",
            path_str(staging.path())?,
            "-e",
            &relay,
            "smtp_tls_security_level = encrypt",
            &milter,
        ],
    )?;
    runner.run("postconf", &["-c", path_str(staging.path())?, "-n"])?;
    let new_main = read_bounded(&staging.path().join("main.cf"))?;
    let proxy = format!(
        "bind_socket = \"127.0.0.1:{}\";\nmilter = yes;\n",
        config.milter_port
    );
    replace(&config.rspamd_proxy_include, proxy.as_bytes(), rspamd_mode)?;
    if let Err(error) = replace(&main, &new_main, main_mode) {
        let recovery = replace(&config.rspamd_proxy_include, &old_rspamd, rspamd_mode);
        return Err(format!(
            "Postfix write failed: {error}; Rspamd restore: {recovery:?}"
        ));
    }
    let result = runner
        .run("rspamadm", &["configtest"])
        .and_then(|_| runner.run("postfix", &["check"]))
        .and_then(|_| runner.run("systemctl", &["reload", "rspamd"]))
        .and_then(|_| runner.run("systemctl", &["reload", "postfix"]));
    if let Err(error) = result {
        let mut failures = Vec::new();
        for r in [
            replace(&main, &old_main, main_mode),
            replace(&config.rspamd_proxy_include, &old_rspamd, rspamd_mode),
        ] {
            if let Err(e) = r {
                failures.push(e);
            }
        }
        for service in ["rspamd", "postfix"] {
            if let Err(e) = runner.run("systemctl", &["reload", service]) {
                failures.push(e);
            }
        }
        return Err(format!(
            "mail activation failed: {error}; rollback errors: {}",
            failures.join(", ")
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_invalid_domains() {
        assert!(valid_domain("relay.example.org"));
        for domain in ["", "a; b", "-bad.example", "a..b", "a.example\n"] {
            assert!(!valid_domain(domain));
        }
    }
}

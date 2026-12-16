//! Bounded host operations for operator-provisioned BIND and mail services.
//! Paths must come from trusted local inventory, never directly from jobs.
#![forbid(unsafe_code)]

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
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

// Host operations never resolve executables through the caller's PATH.
fn executable(program: &str) -> Result<&'static str, String> {
    match program {
        "named-checkzone" => Ok("/usr/bin/named-checkzone"),
        "named-checkconf" => Ok("/usr/bin/named-checkconf"),
        "dnssec-signzone" => Ok("/usr/bin/dnssec-signzone"),
        "dnssec-verify" => Ok("/usr/bin/dnssec-verify"),
        "rndc" => Ok("/usr/sbin/rndc"),
        "postconf" => Ok("/usr/sbin/postconf"),
        "postfix" => Ok("/usr/sbin/postfix"),
        "rspamadm" => Ok("/usr/bin/rspamadm"),
        "systemctl" => Ok("/usr/bin/systemctl"),
        "pdnsutil" => Ok("/usr/bin/pdnsutil"),
        "dig" => Ok("/usr/bin/dig"),
        _ => Err("unsupported host executable".into()),
    }
}

pub struct SystemHostCommandRunner;

impl HostCommandRunner for SystemHostCommandRunner {
    fn output(&self, program: &str, args: &[&str]) -> Result<String, String> {
        let mut child = Command::new(executable(program)?)
            .env_clear()
            .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
            .env("LC_ALL", "C")
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        let stdout = child.stdout.take().ok_or("missing command stdout")?;
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let result = stdout.take(65537).read_to_end(&mut bytes).map(|_| bytes);
            let _ = tx.send(result);
        });
        let bytes = match rx.recv_timeout(Duration::from_secs(90)) {
            Ok(Ok(bytes)) if bytes.len() <= 65536 => bytes,
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{program} output exceeded limit or timed out"));
            }
        };
        let status = child.wait().map_err(|e| e.to_string())?;
        if !status.success() {
            return Err(format!("{program} exited with {status}"));
        }
        String::from_utf8(bytes).map_err(|e| e.to_string())
    }
    fn run(&self, program: &str, args: &[&str]) -> Result<(), String> {
        let mut child = Command::new(executable(program)?)
            .env_clear()
            .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
            .env("LC_ALL", "C")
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
    sign_bind_zone_checked(config, runner, trusted_existing)
}

// The production entry point always uses root-owned path validation. The
// private validator parameter allows user-space integration tests to exercise
// the same signing and rollback logic inside a temporary directory.
fn sign_bind_zone_checked(
    config: &BindSigningConfig,
    runner: &dyn HostCommandRunner,
    validate: impl Fn(&Path, bool) -> Result<(), String>,
) -> Result<(), String> {
    if !valid_domain(&config.domain) || config.unsigned_zone == config.signed_zone {
        return Err("invalid zone identity or paths".into());
    }
    validate(&config.unsigned_zone, false)?;
    validate(&config.key_dir, true)?;
    validate(&config.signed_zone, false)?;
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

/// Dedicated, loopback-only PowerDNS instance backed by one SQLite zone.
/// All fields must come from root-owned inventory, not from a job payload.
#[derive(Debug, Clone)]
pub struct PowerDnsSigningConfig {
    pub domain: String,
    pub config_dir: PathBuf,
    pub database: PathBuf,
    pub local_port: u16,
    /// Explicit authorization for a service-wide stop/start maintenance window.
    pub allow_service_maintenance: bool,
}

fn pdns_config(database: &Path, port: u16) -> Result<String, String> {
    let path = path_str(database)?;
    if !path
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b))
    {
        return Err("unsupported database path characters".into());
    }
    Ok(format!("launch=gsqlite3\ngsqlite3-database={path}\ngsqlite3-dnssec=yes\ninclude-dir=\nlocal-address=127.0.0.1\nlocal-port={port}\nallow-axfr-ips=127.0.0.1\n"))
}

fn no_sqlite_sidecars(path: &Path) -> Result<(), String> {
    let name = path_str(path)?;
    for suffix in ["-wal", "-shm", "-journal"] {
        if Path::new(&format!("{name}{suffix}")).exists() {
            return Err(format!(
                "SQLite sidecar {suffix} present; maintenance refused"
            ));
        }
    }
    Ok(())
}

struct ExclusiveSqlite {
    child: std::process::Child,
    _input: std::process::ChildStdin,
}

impl Drop for ExclusiveSqlite {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn lock_single_zone(database: &Path, domain: &str) -> Result<ExclusiveSqlite, String> {
    // Domain is validated before this function. Hold a real SQLite exclusive
    // transaction until the staged database has been installed.
    let mut child = Command::new("/usr/bin/sqlite3")
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("LC_ALL", "C")
        .args(["-batch", "-bail", path_str(database)?])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut input = child.stdin.take().ok_or("missing SQLite stdin")?;
    let stdout = child.stdout.take().ok_or("missing SQLite stdout")?;
    let sql = format!("BEGIN EXCLUSIVE; SELECT CASE WHEN (SELECT count(*) FROM domains)=1 AND (SELECT count(*) FROM domains WHERE name='{domain}')=1 THEN 'FUSIONPANEL_LOCKED' ELSE 'INVALID_ZONE' END;\n");
    if let Err(e) = input.write_all(sql.as_bytes()).and_then(|_| input.flush()) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(e.to_string());
    }
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        let mut reader = Read::take(BufReader::new(stdout), 256);
        let result = reader.read_line(&mut line).map(|_| line);
        let _ = tx.send(result);
    });
    match rx.recv_timeout(Duration::from_secs(15)) {
        Ok(Ok(line)) if line.trim() == "FUSIONPANEL_LOCKED" => Ok(ExclusiveSqlite {
            child,
            _input: input,
        }),
        _ => {
            let _ = child.kill();
            let _ = child.wait();
            Err("could not lock and verify a single-zone gsqlite3 database".into())
        }
    }
}

fn service_state(runner: &dyn HostCommandRunner) -> Result<String, String> {
    Ok(runner
        .output(
            "systemctl",
            &[
                "show",
                "--value",
                "--property",
                "ActiveState",
                "fusionpanel-pdns.service",
            ],
        )?
        .trim()
        .to_owned())
}

fn stop_dedicated_pdns(runner: &dyn HostCommandRunner) -> Result<(), String> {
    runner.run("systemctl", &["stop", "fusionpanel-pdns.service"])?;
    if service_state(runner)? != "inactive" {
        return Err("PowerDNS did not stop".into());
    }
    Ok(())
}

fn start_dedicated_pdns(runner: &dyn HostCommandRunner) -> Result<(), String> {
    runner.run("systemctl", &["start", "fusionpanel-pdns.service"])?;
    if service_state(runner)? != "active" {
        return Err("PowerDNS did not start".into());
    }
    Ok(())
}

fn record_type(line: &str, kind: &str) -> bool {
    line.split_whitespace().nth(3) == Some(kind)
}

fn verify_authoritative(
    config: &PowerDnsSigningConfig,
    stage: &Path,
    runner: &dyn HostCommandRunner,
) -> Result<(), String> {
    let port = config.local_port.to_string();
    let domain = config.domain.as_str();
    let soa = runner.output(
        "dig",
        &[
            "@127.0.0.1",
            "-p",
            &port,
            domain,
            "SOA",
            "+norecurse",
            "+dnssec",
            "+comments",
            "+answer",
            "+nostats",
        ],
    )?;
    let flags = soa
        .lines()
        .find(|line| line.starts_with(";; flags:"))
        .ok_or("missing authoritative response flags")?;
    let authoritative = flags
        .split_whitespace()
        .any(|f| f.trim_end_matches(';') == "aa");
    if !authoritative
        || !soa
            .lines()
            .any(|line| record_type(line, "RRSIG") && line.split_whitespace().nth(4) == Some("SOA"))
    {
        return Err("PowerDNS did not serve an authoritative signed SOA".into());
    }
    let transfer = runner.output(
        "dig",
        &[
            "@127.0.0.1",
            "-p",
            &port,
            domain,
            "AXFR",
            "+tcp",
            "+dnssec",
            "+noall",
            "+answer",
            "+nostats",
        ],
    )?;
    let mut lines: Vec<&str> = transfer.lines().filter(|l| !l.trim().is_empty()).collect();
    if lines.len() < 3
        || !lines.iter().any(|l| record_type(l, "DNSKEY"))
        || !lines.iter().any(|l| record_type(l, "RRSIG"))
    {
        return Err("authoritative transfer lacks DNSSEC records".into());
    }
    // AXFR repeats the SOA at the end. Remove only an identical final record.
    if lines.first() == lines.last() {
        lines.pop();
    }
    let zone = stage.join("authoritative.zone");
    fs::write(&zone, lines.join("\n") + "\n").map_err(|e| e.to_string())?;
    runner.run("dnssec-verify", &["-o", domain, path_str(&zone)?])
}

/// Secure and rectify one dedicated gsqlite3 zone during an explicitly approved
/// maintenance window. The fixed service and exact managed configuration prevent
/// accidentally stopping a shared PowerDNS instance. Parent DS publication and
/// public-chain rollover remain external operations.
pub fn sign_powerdns_zone(
    config: &PowerDnsSigningConfig,
    runner: &dyn HostCommandRunner,
) -> Result<(), String> {
    if !config.allow_service_maintenance
        || !valid_domain(&config.domain)
        || config.local_port < 1024
    {
        return Err(
            "PowerDNS maintenance not explicitly authorized or invalid configuration".into(),
        );
    }
    trusted_existing(&config.config_dir, true)?;
    trusted_existing(&config.database, false)?;
    let conf = config.config_dir.join("pdns.conf");
    trusted_existing(&conf, false)?;
    if fs::read_to_string(&conf).map_err(|e| e.to_string())?
        != pdns_config(&config.database, config.local_port)?
    {
        return Err(
            "PowerDNS configuration is not the exact dedicated managed configuration".into(),
        );
    }
    let dir = path_str(&config.config_dir)?;
    if !dir
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b))
    {
        return Err("unsupported PowerDNS configuration path".into());
    }
    let exec = runner.output(
        "systemctl",
        &[
            "show",
            "--value",
            "--property",
            "ExecStart",
            "fusionpanel-pdns.service",
        ],
    )?;
    let expected = format!("argv[]=/usr/sbin/pdns_server --config-dir={dir} ;");
    if exec.matches("argv[]=").count() != 1 || !exec.contains(&expected) {
        return Err("dedicated PowerDNS service command does not match inventory".into());
    }
    if service_state(runner)? != "active" {
        return Err("dedicated PowerDNS service is not active".into());
    }
    no_sqlite_sidecars(&config.database)?;
    if let Err(error) = stop_dedicated_pdns(runner) {
        let recovery = start_dedicated_pdns(runner);
        return Err(format!("stop failed: {error}; restart: {recovery:?}"));
    }
    let mut backup: Option<PathBuf> = None;
    let mut swapped = false;
    let result: Result<(), String> = (|| {
        no_sqlite_sidecars(&config.database)?;
        let _lock = lock_single_zone(&config.database, &config.domain)?;
        no_sqlite_sidecars(&config.database)?;
        let metadata = fs::metadata(&config.database).map_err(|e| e.to_string())?;
        if metadata.len() > 256 * 1024 * 1024 {
            return Err("dedicated DNS database exceeds 256 MiB".into());
        }
        let parent = config.database.parent().ok_or("missing database parent")?;
        let stage = tempfile::tempdir_in(parent).map_err(|e| e.to_string())?;
        let staged_db = stage.path().join("staged.sqlite");
        fs::copy(&config.database, &staged_db).map_err(|e| e.to_string())?;
        fs::write(
            stage.path().join("pdns.conf"),
            pdns_config(&staged_db, config.local_port)?,
        )
        .map_err(|e| e.to_string())?;
        let cfg_arg = format!("--config-dir={}", path_str(stage.path())?);
        for action in ["secure-zone", "rectify-zone", "check-zone"] {
            runner.run("pdnsutil", &[&cfg_arg, action, &config.domain])?;
        }
        no_sqlite_sidecars(&staged_db)?;
        chown(&staged_db, Some(metadata.uid()), Some(metadata.gid())).map_err(|e| e.to_string())?;
        fs::set_permissions(&staged_db, metadata.permissions()).map_err(|e| e.to_string())?;
        let backup_path = parent.join(format!(
            ".fusionpanel-pdns-rollback-{}.sqlite",
            uuid::Uuid::new_v4()
        ));
        fs::hard_link(&config.database, &backup_path).map_err(|e| e.to_string())?;
        backup = Some(backup_path);
        fs::rename(&staged_db, &config.database).map_err(|e| e.to_string())?;
        swapped = true;
        drop(_lock);
        start_dedicated_pdns(runner)?;
        verify_authoritative(config, stage.path(), runner)?;
        Ok(())
    })();
    match result {
        Ok(()) => {
            if let Some(path) = backup {
                fs::remove_file(path)
                    .map_err(|e| format!("signed zone active; backup cleanup failed: {e}"))?;
            }
            Ok(())
        }
        Err(error) => {
            if swapped {
                if let Err(e) = stop_dedicated_pdns(runner) {
                    return Err(format!("{error}; cannot stop service for rollback: {e}; backup retained at {backup:?}"));
                }
                if let Err(e) = no_sqlite_sidecars(&config.database) {
                    return Err(format!(
                        "{error}; rollback refused: {e}; backup retained at {backup:?}"
                    ));
                }
                let old = backup.as_ref().ok_or("missing rollback database")?;
                if let Err(e) = fs::rename(old, &config.database) {
                    return Err(format!(
                        "{error}; database rollback failed: {e}; backup retained at {}",
                        old.display()
                    ));
                }
            } else if let Some(path) = &backup {
                let _ = fs::remove_file(path);
            }
            let restart = start_dedicated_pdns(runner);
            Err(format!(
                "{error}; original database retained/restored; restart: {restart:?}"
            ))
        }
    }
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

#[cfg(test)]
mod bind_live_tests;

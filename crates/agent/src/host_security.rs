//! Managed host security configuration. Callers must provision the indicated
//! include locations and authorize the host operation before invoking it.
#![forbid(unsafe_code)]

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub enum HostSecurityConfig {
    /// Enables the already installed ModSecurity nginx module and standard ruleset.
    ModSecurity { enforce: bool, rules_file: PathBuf },
    /// Protects the installed nginx HTTP authentication log using its stock filter.
    Fail2ban { max_retry: u16, ban_seconds: u32 },
    /// Resource controls for the managed sites slice.
    SitesSlice {
        memory_max_mib: u64,
        cpu_weight: u16,
    },
    /// Restricts the managed site service to read-only site content.
    AppArmorSite { site_id: uuid::Uuid },
    /// Sets a restrictive nginx response policy with optional HTTPS image origins.
    ContentSecurityPolicy { image_origins: Vec<String> },
}

impl HostSecurityConfig {
    fn render(&self) -> Result<(PathBuf, String), String> {
        let result = match self {
            Self::ModSecurity {
                enforce,
                rules_file,
            } => {
                let path = trusted_rules_file(rules_file)?;
                (
                    "/etc/nginx/conf.d/fusionpanel-modsecurity.conf",
                    format!(
                        "modsecurity on;\nmodsecurity_rules_file {path};\nmodsecurity_rules 'SecRuleEngine {}';\n",
                        if *enforce { "On" } else { "DetectionOnly" }
                    ),
                )
            }
            Self::Fail2ban {
                max_retry,
                ban_seconds,
            } => {
                if !(1..=100).contains(max_retry) || !(60..=604800).contains(ban_seconds) {
                    return Err("invalid fail2ban limits".into());
                }
                ("/etc/fail2ban/jail.d/fusionpanel-nginx.local", format!("[nginx-http-auth]\nenabled = true\nmaxretry = {max_retry}\nbantime = {ban_seconds}\n"))
            }
            Self::SitesSlice {
                memory_max_mib,
                cpu_weight,
            } => {
                if *memory_max_mib < 64
                    || *memory_max_mib > 1_048_576
                    || !(1..=10000).contains(cpu_weight)
                {
                    return Err("invalid slice limits".into());
                }
                ("/etc/systemd/system/fusionpanel-sites.slice", format!("[Unit]\nDescription=FusionPanel sites\n[Slice]\nMemoryMax={memory_max_mib}M\nCPUWeight={cpu_weight}\n"))
            }
            Self::AppArmorSite { site_id } => {
                if site_id.is_nil() {
                    return Err("invalid site id".into());
                }
                let path = format!("/etc/apparmor.d/fusionpanel-site-{site_id}");
                let body = format!("#include <tunables/global>\nprofile fusionpanel-site-{site_id} {{\n  #include <abstractions/base>\n  /srv/fusionpanel/sites/{site_id}/ r,\n  /srv/fusionpanel/sites/{site_id}/** r,\n}}\n");
                return Ok((PathBuf::from(path), body));
            }
            Self::ContentSecurityPolicy { image_origins } => {
                if image_origins.len() > 32
                    || image_origins
                        .iter()
                        .any(|origin| !valid_https_origin(origin))
                {
                    return Err("invalid HTTPS image origin".into());
                }
                let extras = image_origins
                    .iter()
                    .map(|s| format!(" {s}"))
                    .collect::<String>();
                ("/etc/nginx/conf.d/fusionpanel-csp.conf", format!("add_header Content-Security-Policy \"default-src 'self'; object-src 'none'; base-uri 'self'; img-src 'self'{extras}\" always;\n"))
            }
        };
        Ok((PathBuf::from(result.0), result.1))
    }
}

/// The operator supplies an installed ruleset, including its CRS includes.
/// Reject writable or ambiguous paths before inserting one into Nginx syntax.
fn trusted_rules_file(path: &Path) -> Result<&str, String> {
    let name = path.to_str().ok_or("invalid ModSecurity rules path")?;
    if !path.is_absolute()
        || !name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"/._-".contains(&c))
        || fs::canonicalize(path).map_err(|_| "missing ModSecurity rules file")? != path
    {
        return Err("invalid ModSecurity rules path".into());
    }
    for ancestor in path.ancestors() {
        let metadata = fs::symlink_metadata(ancestor).map_err(|_| "invalid rules metadata")?;
        if metadata.uid() != 0
            || metadata.mode() & 0o022 != 0
            || (ancestor == path && (!metadata.is_file() || metadata.len() > 2_097_152))
            || (ancestor != path && !metadata.is_dir())
        {
            return Err("ModSecurity rules must be root-owned and protected".into());
        }
    }
    let contents = fs::read_to_string(path).map_err(|_| "cannot read ModSecurity rules")?;
    if !contents.lines().map(str::trim_start).any(|line| {
        line.starts_with("SecRule ")
            || line.starts_with("Include ")
            || line.starts_with("SecAction ")
    }) {
        return Err("ModSecurity rules file contains no rules or includes".into());
    }
    Ok(name)
}

fn valid_https_origin(origin: &str) -> bool {
    let Some(host) = origin.strip_prefix("https://") else {
        return false;
    };
    host.len() <= 253
        && host.contains('.')
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

/// The runner permits focused tests without modifying the host.
pub trait SecurityCommandRunner {
    fn run(&self, program: &str, args: &[&str]) -> Result<(), String>;
    fn property(&self, _unit: &str, _property: &str) -> Result<String, String> {
        Err("service property queries unavailable".into())
    }
}

pub struct SystemSecurityCommandRunner;

impl SecurityCommandRunner for SystemSecurityCommandRunner {
    fn property(&self, unit: &str, property: &str) -> Result<String, String> {
        let output = tempfile::NamedTempFile::new().map_err(|e| e.to_string())?;
        let stdout = output.reopen().map_err(|e| e.to_string())?;
        let mut child = Command::new("systemctl")
            .args(["show", "--value", "--property", property, unit])
            .stdin(Stdio::null())
            .stdout(Stdio::from(stdout))
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            match child.try_wait().map_err(|e| e.to_string())? {
                Some(status) if status.success() => break,
                Some(status) => return Err(format!("systemctl show exited with {status}")),
                None if Instant::now() >= deadline => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("systemctl show timed out".into());
                }
                None => std::thread::sleep(Duration::from_millis(50)),
            }
        }
        let value = std::fs::read_to_string(output.path()).map_err(|e| e.to_string())?;
        if value.len() > 4096 {
            return Err("unexpected service property size".into());
        }
        Ok(value.trim().to_owned())
    }
    fn run(&self, program: &str, args: &[&str]) -> Result<(), String> {
        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("{program}: {e}"))?;
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            match child.try_wait().map_err(|e| format!("{program}: {e}"))? {
                Some(status) if status.success() => return Ok(()),
                Some(status) => return Err(format!("{program} exited with {status}")),
                None if Instant::now() >= deadline => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("{program} timed out"));
                }
                None => std::thread::sleep(Duration::from_millis(50)),
            }
        }
    }
}

fn replace_file(path: &Path, content: &[u8]) -> Result<(), String> {
    let tmp = path.with_extension(format!("fp-{}.tmp", uuid::Uuid::new_v4()));
    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o644)
            .open(&tmp)
            .map_err(|e| format!("create {}: {e}", tmp.display()))?;
        file.write_all(content)
            .and_then(|_| file.sync_all())
            .map_err(|e| format!("write: {e}"))?;
        fs::rename(&tmp, path).map_err(|e| format!("rename: {e}"))
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn validate(
    config: &HostSecurityConfig,
    path: &str,
    runner: &dyn SecurityCommandRunner,
) -> Result<(), String> {
    match config {
        HostSecurityConfig::ModSecurity { .. }
        | HostSecurityConfig::ContentSecurityPolicy { .. } => runner.run("nginx", &["-t"]),
        HostSecurityConfig::Fail2ban { .. } => runner.run("fail2ban-client", &["-t"]),
        HostSecurityConfig::SitesSlice { .. } => runner.run("systemd-analyze", &["verify", path]),
        HostSecurityConfig::AppArmorSite { .. } => runner.run("apparmor_parser", &["-Q", path]),
    }
}

fn activate(
    config: &HostSecurityConfig,
    path: &str,
    runner: &dyn SecurityCommandRunner,
) -> Result<(), String> {
    match config {
        HostSecurityConfig::ModSecurity { .. }
        | HostSecurityConfig::ContentSecurityPolicy { .. } => {
            runner.run("systemctl", &["reload", "nginx"])
        }
        HostSecurityConfig::Fail2ban { .. } => runner.run("fail2ban-client", &["reload"]),
        HostSecurityConfig::SitesSlice { .. } => runner.run("systemctl", &["daemon-reload"]),
        HostSecurityConfig::AppArmorSite { .. } => runner.run("apparmor_parser", &["-r", path]),
    }
}

/// Install a managed file, validate the host configuration and activate it.
/// `root` must be `/` for the real host. A different root is useful for tests
/// only with a corresponding runner. The caller must serialize concurrent calls.
pub fn apply_host_security(
    root: &Path,
    config: &HostSecurityConfig,
    runner: &dyn SecurityCommandRunner,
) -> Result<(), String> {
    let (absolute, body) = config.render()?;
    let path = root.join(absolute.strip_prefix("/").map_err(|e| e.to_string())?);
    let previous = match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.file_type().is_file() => {
            Some(fs::read(&path).map_err(|e| e.to_string())?)
        }
        Ok(_) => return Err("managed target is not a regular file".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.to_string()),
    };
    replace_file(&path, body.as_bytes())?;
    let path_str = path.to_str().ok_or("non-UTF8 target path")?;
    let mut activation_attempted = false;
    let activated = validate(config, path_str, runner).and_then(|_| {
        activation_attempted = true;
        activate(config, path_str, runner)
    });
    if let Err(error) = activated {
        let mut recovery_errors = Vec::new();
        if activation_attempted
            && previous.is_none()
            && matches!(config, HostSecurityConfig::AppArmorSite { .. })
        {
            if let Err(e) = runner.run("apparmor_parser", &["-R", path_str]) {
                recovery_errors.push(format!("unload new profile: {e}"));
            }
        }
        let restored = match &previous {
            Some(bytes) => replace_file(&path, bytes),
            None => fs::remove_file(&path).map_err(|e| e.to_string()),
        };
        if let Err(e) = restored {
            recovery_errors.push(format!("restore file: {e}"));
        }
        if activation_attempted
            && (previous.is_some() || !matches!(config, HostSecurityConfig::AppArmorSite { .. }))
        {
            if let Err(e) = activate(config, path_str, runner) {
                recovery_errors.push(format!("restore activation: {e}"));
            }
        }
        return Err(format!(
            "{error}; recovery errors: {}",
            recovery_errors.join(", ")
        ));
    }
    Ok(())
}

/// Remove a managed configuration and reload its service. Existing files are
/// restored on failure. AppArmor additionally unloads the named profile.
pub fn remove_host_security(
    root: &Path,
    config: &HostSecurityConfig,
    runner: &dyn SecurityCommandRunner,
) -> Result<(), String> {
    let (absolute, _) = config.render()?;
    let path = root.join(absolute.strip_prefix("/").map_err(|e| e.to_string())?);
    let metadata = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
    if !metadata.file_type().is_file() {
        return Err("managed target is not a regular file".into());
    }
    let previous = fs::read(&path).map_err(|e| e.to_string())?;
    let path_str = path.to_str().ok_or("non-UTF8 target path")?;
    if matches!(config, HostSecurityConfig::AppArmorSite { .. }) {
        runner.run("apparmor_parser", &["-R", path_str])?;
    }
    fs::remove_file(&path).map_err(|e| e.to_string())?;
    if matches!(config, HostSecurityConfig::AppArmorSite { .. }) {
        return Ok(());
    }
    let result =
        validate(config, path_str, runner).and_then(|_| activate(config, path_str, runner));
    if let Err(error) = result {
        replace_file(&path, &previous)
            .map_err(|e| format!("{error}; restoring configuration failed: {e}"))?;
        activate(config, path_str, runner)
            .map_err(|e| format!("{error}; configuration restored, activation failed: {e}"))?;
        return Err(format!("{error}; previous configuration restored"));
    }
    Ok(())
}

/// Attach a managed slice or AppArmor profile to existing, active site units.
/// Only inventory-resolved UUIDs may be supplied. The caller serializes calls.
pub fn apply_site_service_security(
    root: &Path,
    config: &HostSecurityConfig,
    site_ids: &[uuid::Uuid],
    runner: &dyn SecurityCommandRunner,
) -> Result<(), String> {
    let (dropin_name, setting, property, expected) = match config {
        HostSecurityConfig::SitesSlice { .. } => (
            "50-fusionpanel-slice.conf",
            "Slice=fusionpanel-sites.slice".to_owned(),
            "Slice",
            "fusionpanel-sites.slice".to_owned(),
        ),
        HostSecurityConfig::AppArmorSite { site_id } if site_ids == [*site_id] => {
            let profile = format!("fusionpanel-site-{site_id}");
            (
                "50-fusionpanel-apparmor.conf",
                format!("AppArmorProfile={profile}"),
                "AppArmorProfile",
                profile,
            )
        }
        _ => return Err("expected a site slice or matching AppArmor site".into()),
    };
    if site_ids.is_empty() || site_ids.iter().any(|id| id.is_nil()) {
        return Err("at least one valid site is required".into());
    }
    let mut seen = std::collections::HashSet::new();
    let mut units = Vec::new();
    for id in site_ids {
        if !seen.insert(*id) {
            return Err("duplicate site id".into());
        }
        let unit = format!("fusionpanel-site-{id}.service");
        if runner.property(&unit, "LoadState")? != "loaded"
            || runner.property(&unit, "ActiveState")? != "active"
        {
            return Err(format!("site unit {unit} is not loaded and active"));
        }
        units.push(unit);
    }
    let (absolute, _) = config.render()?;
    let config_path = root.join(absolute.strip_prefix("/").map_err(|e| e.to_string())?);
    let old_config = match fs::symlink_metadata(&config_path) {
        Ok(m) if m.file_type().is_file() => {
            Some(fs::read(&config_path).map_err(|e| e.to_string())?)
        }
        Ok(_) => return Err("managed config is not a regular file".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.to_string()),
    };
    let mut dropins = Vec::new();
    for unit in &units {
        let dir = root.join("etc/systemd/system").join(format!("{unit}.d"));
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let path = dir.join(dropin_name);
        let old = match fs::symlink_metadata(&path) {
            Ok(m) if m.file_type().is_file() => Some(fs::read(&path).map_err(|e| e.to_string())?),
            Ok(_) => return Err("managed drop-in is not a regular file".into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.to_string()),
        };
        dropins.push((path, old));
    }
    apply_host_security(root, config, runner)?;
    let result = (|| {
        for (path, _) in &dropins {
            replace_file(path, format!("[Service]\n{setting}\n").as_bytes())?;
        }
        runner.run("systemctl", &["daemon-reload"])?;
        for unit in &units {
            runner.run("systemctl", &["restart", unit])?;
            if runner.property(unit, "ActiveState")? != "active"
                || runner.property(unit, property)? != expected
            {
                return Err(format!(
                    "unit {unit} did not report the expected {property}"
                ));
            }
        }
        Ok(())
    })();
    if let Err(error) = result {
        let mut recovery_errors = Vec::new();
        for (path, old) in &dropins {
            let restored = match old {
                Some(bytes) => replace_file(path, bytes),
                None => match fs::remove_file(path) {
                    Ok(()) => Ok(()),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                    Err(e) => Err(e.to_string()),
                },
            };
            if let Err(e) = restored {
                recovery_errors.push(e);
            }
        }
        let path_str = config_path.to_str().ok_or("non-UTF8 config path")?;
        let remove_new_profile =
            old_config.is_none() && matches!(config, HostSecurityConfig::AppArmorSite { .. });
        if !remove_new_profile {
            let restored = match old_config {
                Some(bytes) => replace_file(&config_path, &bytes),
                None => fs::remove_file(&config_path).map_err(|e| e.to_string()),
            };
            if let Err(e) = restored {
                recovery_errors.push(e);
            } else if config_path.exists()
                || !matches!(config, HostSecurityConfig::AppArmorSite { .. })
            {
                if let Err(e) = activate(config, path_str, runner) {
                    recovery_errors.push(e);
                }
            }
        }
        if let Err(e) = runner.run("systemctl", &["daemon-reload"]) {
            recovery_errors.push(e);
        }
        for unit in &units {
            if let Err(e) = runner.run("systemctl", &["restart", unit]) {
                recovery_errors.push(e);
            }
        }
        // A newly loaded profile cannot be unloaded while a process still uses it.
        // Keep the file if unloading fails so an operator can reconcile it.
        if remove_new_profile {
            match runner.run("apparmor_parser", &["-R", path_str]) {
                Ok(()) => {
                    if let Err(e) = fs::remove_file(&config_path) {
                        recovery_errors.push(e.to_string());
                    }
                }
                Err(e) => recovery_errors.push(format!("unload new profile: {e}")),
            }
        }
        return Err(format!(
            "{error}; recovery errors: {}",
            recovery_errors.join(", ")
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Reject;
    impl SecurityCommandRunner for Reject {
        fn run(&self, _: &str, _: &[&str]) -> Result<(), String> {
            Err("unavailable".into())
        }
    }
    #[test]
    fn rejects_injected_origins() {
        assert!(valid_https_origin("https://cdn.example.com"));
        assert!(!valid_https_origin("https://example.com\"; add_header"));
        assert!(!valid_https_origin("https://example.com/path"));
    }
    #[test]
    fn restores_previous_file_on_failure() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("etc/nginx/conf.d/fusionpanel-csp.conf");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"previous").unwrap();
        let config = HostSecurityConfig::ContentSecurityPolicy {
            image_origins: vec![],
        };
        assert!(apply_host_security(root.path(), &config, &Reject).is_err());
        assert_eq!(fs::read(path).unwrap(), b"previous");
    }
}

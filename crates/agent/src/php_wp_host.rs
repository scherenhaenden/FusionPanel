//! Managed PHP-FPM pools and fixed WP-CLI operations for trusted site inventory.
#![forbid(unsafe_code)]

use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::{chown, DirBuilderExt, FileTypeExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use uuid::Uuid;

const MARKER: &str = "; Managed by FusionPanel\n";
const NGINX_MARKER: &str = "# Managed by FusionPanel\n";

/// All paths and identities come from root-managed local inventory, never requests.
pub struct PhpPoolTarget {
    pub site_id: Uuid,
    pub user: String,
    pub uid: u32,
    pub nginx_user: String,
    pub site_root: PathBuf,
    pub pool_directory: PathBuf,
    pub nginx_include: PathBuf,
    pub fpm_binary: PathBuf,
    pub fpm_config: PathBuf,
    pub fpm_service: String,
}

#[derive(Debug, Clone, Copy)]
pub enum WordPressAction {
    VerifyCoreChecksums,
    RedisEnable,
    RedisDisable,
    CacheFlush,
}

pub trait HostCommandRunner {
    fn run(&self, program: &Path, args: &[&str]) -> Result<Vec<u8>, String>;
}

pub struct SystemHostCommandRunner;
impl HostCommandRunner for SystemHostCommandRunner {
    fn run(&self, program: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
        let mut child = Command::new(program)
            .args(args)
            .env_clear()
            .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("command start failed: {e}"))?;
        let stdout = child.stdout.take().ok_or("command output unavailable")?;
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let mut out = Vec::new();
            let result = stdout.take(1_048_577).read_to_end(&mut out).map(|_| out);
            let _ = sender.send(result);
        });
        let deadline = Instant::now() + Duration::from_secs(60);
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(25))
                }
                result => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(match result {
                        Err(e) => format!("command wait failed: {e}"),
                        _ => "command timed out".into(),
                    });
                }
            }
        };
        let out = receiver
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .map_err(|_| "command output timed out")?
            .map_err(|e| e.to_string())?;
        if !status.success() {
            return Err(format!("command exited with {status}"));
        }
        if out.len() > 1_048_576 {
            return Err("command output exceeds limit".into());
        }
        Ok(out)
    }
}

fn unix_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 32
        && name != "root"
        && name.as_bytes()[0].is_ascii_lowercase()
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

fn trusted_path(path: &Path, directory: bool) -> Result<(), String> {
    if !path.is_absolute() || fs::canonicalize(path).map_err(|e| e.to_string())? != path {
        return Err("trusted path must be canonical and absolute".into());
    }
    let target = fs::metadata(path).map_err(|e| e.to_string())?;
    if (directory && !target.is_dir()) || (!directory && !target.is_file()) {
        return Err("unexpected trusted path type".into());
    }
    for part in path.ancestors() {
        let meta = fs::symlink_metadata(part).map_err(|e| e.to_string())?;
        if meta.uid() != 0 || meta.mode() & 0o022 != 0 {
            return Err("trusted path must be root-owned and not writable by others".into());
        }
    }
    Ok(())
}

// A tenant may own the site directory, but all parent directories must be
// protected by root so the tenant cannot replace the configured root itself.
fn trusted_site_root(path: &Path, uid: u32) -> Result<(), String> {
    use std::path::Component;
    let base = Path::new("/srv/fusionpanel/sites");
    let relative = path
        .strip_prefix(base)
        .map_err(|_| "site root outside managed sites")?;
    if !relative
        .components()
        .next()
        .is_some_and(|c| matches!(c, Component::Normal(_)))
        || !relative
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
        || !path.to_str().is_some_and(|s| {
            s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b))
        })
        || fs::canonicalize(path).map_err(|e| e.to_string())? != path
    {
        return Err("site root must be a canonical safe managed directory".into());
    }
    let root = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !root.is_dir() || (root.uid() != 0 && root.uid() != uid) || root.mode() & 0o022 != 0 {
        return Err("site root must be protected and owned by root or the site user".into());
    }
    for parent in path.ancestors().skip(1) {
        let meta = fs::symlink_metadata(parent).map_err(|e| e.to_string())?;
        if !meta.is_dir() || meta.uid() != 0 || meta.mode() & 0o022 != 0 {
            return Err("site root parents must be root-owned and protected".into());
        }
    }
    Ok(())
}

fn previous_file(path: &Path, marker: &str) -> Result<Option<Vec<u8>>, String> {
    match fs::symlink_metadata(path) {
        Ok(meta)
            if meta.is_file()
                && meta.uid() == 0
                && meta.mode() & 0o022 == 0
                && meta.len() <= 1_048_576 =>
        {
            let bytes = fs::read(path).map_err(|e| e.to_string())?;
            if !bytes.starts_with(marker.as_bytes()) {
                return Err("refusing to overwrite unmanaged file".into());
            }
            Ok(Some(bytes))
        }
        Ok(_) => Err("managed target must be a protected regular file".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

fn replace(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().ok_or("missing parent")?)
        .map_err(|e| e.to_string())?;
    let mode = match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => {
            let current = tmp.as_file().metadata().map_err(|e| e.to_string())?;
            if current.uid() != meta.uid() || current.gid() != meta.gid() {
                chown(tmp.path(), Some(meta.uid()), Some(meta.gid())).map_err(|e| e.to_string())?;
            }
            meta.mode() & 0o777
        }
        Ok(_) => return Err("managed target is not a regular file".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => 0o644,
        Err(e) => return Err(e.to_string()),
    };
    tmp.as_file()
        .set_permissions(fs::Permissions::from_mode(mode))
        .map_err(|e| e.to_string())?;
    tmp.write_all(bytes)
        .and_then(|_| tmp.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    tmp.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}

fn restore(path: &Path, previous: &Option<Vec<u8>>) -> Result<(), String> {
    match previous {
        Some(bytes) => replace(path, bytes),
        None => match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        },
    }
}

// Shared by the production operation and the real user-space FPM fixture.
fn render_php_pool(target: &PhpPoolTarget, socket: &str) -> (String, String) {
    let pool = format!("{MARKER}[fp-{}]\nuser = {}\ngroup = {}\nlisten = {socket}\nlisten.owner = {}\nlisten.group = {}\nlisten.mode = 0660\npm = ondemand\npm.max_children = 8\npm.process_idle_timeout = 10s\nphp_admin_value[open_basedir] = {}\n", target.site_id, target.user, target.user, target.nginx_user, target.nginx_user, target.site_root.display());
    let nginx = format!("{NGINX_MARKER}fastcgi_pass unix:{socket};\n");
    (pool, nginx)
}

/// Install a per-site socket pool and the operator-included Nginx FastCGI snippet.
/// The include must already be referenced by the correct virtual host location.
pub fn apply_php_pool(
    target: &PhpPoolTarget,
    runner: &dyn HostCommandRunner,
) -> Result<(), String> {
    if target.site_id.is_nil()
        || !unix_name(&target.user)
        || !unix_name(&target.nginx_user)
        || !target.fpm_service.starts_with("php")
        || !target.fpm_service.ends_with("-fpm.service")
        || !target
            .fpm_service
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))
    {
        return Err("invalid PHP pool identity or service".into());
    }
    if target.uid == 0 {
        return Err("PHP pool must not run as root".into());
    }
    let actual_uid = runner.run(Path::new("/usr/bin/id"), &["-u", &target.user])?;
    if std::str::from_utf8(&actual_uid)
        .map_err(|_| "invalid UID output")?
        .trim()
        .parse::<u32>()
        .ok()
        != Some(target.uid)
    {
        return Err("PHP pool user does not match site UID".into());
    }
    trusted_site_root(&target.site_root, target.uid)?;
    trusted_path(&target.pool_directory, true)?;
    trusted_path(&target.fpm_binary, false)?;
    trusted_path(&target.fpm_config, false)?;
    let nginx_uid = runner.run(Path::new("/usr/bin/id"), &["-u", &target.nginx_user])?;
    let nginx_uid = std::str::from_utf8(&nginx_uid)
        .map_err(|_| "invalid nginx UID")?
        .trim()
        .parse::<u32>()
        .map_err(|_| "invalid nginx UID")?;
    if nginx_uid == 0 || nginx_uid == target.uid {
        return Err("nginx must have a distinct non-root UID".into());
    }
    for name in [&target.user, &target.nginx_user] {
        let group = runner.run(Path::new("/usr/bin/id"), &["-gn", name])?;
        if std::str::from_utf8(&group)
            .map_err(|_| "invalid group output")?
            .trim()
            != name
        {
            return Err("PHP pool requires matching primary group names".into());
        }
    }
    let fpm_config = target
        .fpm_config
        .to_str()
        .ok_or("invalid PHP configuration path")?;
    let pool_dir = target
        .pool_directory
        .to_str()
        .ok_or("invalid pool directory")?;
    let include = format!("{pool_dir}/*.conf");
    let config_bytes = fs::read(&target.fpm_config).map_err(|e| e.to_string())?;
    if config_bytes.len() > 1_048_576 {
        return Err("PHP configuration exceeds limit".into());
    }
    let config_text =
        std::str::from_utf8(&config_bytes).map_err(|_| "invalid PHP configuration")?;
    if !config_text
        .lines()
        .filter_map(|line| line.split_once('='))
        .any(|(key, value)| key.trim() == "include" && value.trim() == include)
    {
        return Err("PHP configuration must directly include the managed pool directory".into());
    }
    let binary = target
        .fpm_binary
        .to_str()
        .ok_or("invalid PHP binary path")?;
    let exec_start = runner.run(
        Path::new("/usr/bin/systemctl"),
        &[
            "show",
            "--property=ExecStart",
            "--value",
            &target.fpm_service,
        ],
    )?;
    let exec_start =
        std::str::from_utf8(&exec_start).map_err(|_| "invalid service configuration")?;
    let argv = exec_start
        .split_once("argv[]=")
        .ok_or("cannot verify PHP service command")?
        .1
        .split(" ;")
        .next()
        .ok_or("invalid PHP service command")?;
    let words: Vec<_> = argv.split_whitespace().collect();
    let config_matches = words
        .windows(2)
        .any(|w| matches!(w[0], "-y" | "--fpm-config") && w[1] == fpm_config)
        || words
            .iter()
            .any(|w| w.strip_prefix("--fpm-config=") == Some(fpm_config));
    if words.first().copied() != Some(binary) || !config_matches {
        return Err(
            "PHP service does not explicitly use the validated binary and configuration".into(),
        );
    }
    trusted_path(
        target
            .nginx_include
            .parent()
            .ok_or("missing Nginx include parent")?,
        true,
    )?;
    let pool = target
        .pool_directory
        .join(format!("fusionpanel-{}.conf", target.site_id));
    let socket = format!("/run/php/fusionpanel-{}.sock", target.site_id);
    let (pool_text, nginx_text) = render_php_pool(target, &socket);
    let old_pool = previous_file(&pool, MARKER)?;
    let old_nginx = previous_file(&target.nginx_include, NGINX_MARKER)?;
    replace(&pool, pool_text.as_bytes())?;
    if let Err(error) = replace(&target.nginx_include, nginx_text.as_bytes()) {
        return match restore(&pool, &old_pool) {
            Ok(()) => Err(error),
            Err(e) => Err(format!("{error}; pool restore failed: {e}")),
        };
    }
    let service = target.fpm_service.as_str();
    let result = runner
        .run(Path::new(binary), &["-t", "-y", fpm_config])
        .and_then(|_| runner.run(Path::new("/usr/sbin/nginx"), &["-t"]))
        .and_then(|_| runner.run(Path::new("/usr/bin/systemctl"), &["reload", service]))
        .and_then(|_| {
            runner.run(
                Path::new("/usr/bin/systemctl"),
                &["reload", "nginx.service"],
            )
        });
    if let Err(error) = result {
        let restored_pool = restore(&pool, &old_pool);
        let restored_nginx = restore(&target.nginx_include, &old_nginx);
        if restored_pool.is_err() || restored_nginx.is_err() {
            return Err(format!(
                "PHP configuration failed: {error}; file restoration failed"
            ));
        }
        let reloaded = runner
            .run(Path::new("/usr/bin/systemctl"), &["reload", service])
            .and_then(|_| {
                runner.run(
                    Path::new("/usr/bin/systemctl"),
                    &["reload", "nginx.service"],
                )
            });
        return Err(match reloaded {
            Ok(_) => format!(
                "PHP configuration failed; previous files restored and reload requested: {error}"
            ),
            Err(e) => format!(
                "PHP configuration failed: {error}; previous files restored but reload failed: {e}"
            ),
        });
    }
    Ok(())
}

// The site identity and executable must come from trusted inventory. Commands
// execute as the site user, never as the agent's privileged identity.
fn wordpress_cli(
    user: &str,
    uid: u32,
    root: &Path,
    wp_binary: &Path,
    command: &[&str],
    runner: &dyn HostCommandRunner,
) -> Result<Vec<u8>, String> {
    if !unix_name(user)
        || uid == 0
        || !root.is_absolute()
        || fs::canonicalize(root).map_err(|e| e.to_string())? != root
        || !root.is_dir()
    {
        return Err("invalid WordPress site identity or root".into());
    }
    if fs::metadata(root).map_err(|e| e.to_string())?.uid() != uid {
        return Err("WordPress root owner does not match site UID".into());
    }
    trusted_path(wp_binary, false)?;
    let actual_uid = runner.run(Path::new("/usr/bin/id"), &["-u", user])?;
    if std::str::from_utf8(&actual_uid)
        .map_err(|_| "invalid UID output")?
        .trim()
        .parse::<u32>()
        .ok()
        != Some(uid)
    {
        return Err("WordPress user does not match site UID".into());
    }
    let root = root.to_str().ok_or("invalid WordPress root")?;
    let wp = wp_binary.to_str().ok_or("invalid WP-CLI path")?;
    let path_arg = format!("--path={root}");
    let mut args = vec!["-u", user, "--", wp, &path_arg];
    args.extend_from_slice(command);
    runner.run(Path::new("/usr/sbin/runuser"), &args)
}

/// Run only enumerated WP-CLI actions. Enabling or flushing Redis requires
/// the separately verified isolated configuration below.
pub fn wordpress_action(
    user: &str,
    uid: u32,
    root: &Path,
    wp_binary: &Path,
    action: WordPressAction,
    runner: &dyn HostCommandRunner,
) -> Result<(), String> {
    let command: &[&str] = match action {
        WordPressAction::VerifyCoreChecksums => &["core", "verify-checksums"],
        WordPressAction::RedisDisable => &["redis", "disable"],
        WordPressAction::RedisEnable | WordPressAction::CacheFlush => {
            return Err("Redis operation requires verified per-site isolation".into())
        }
    };
    wordpress_cli(user, uid, root, wp_binary, command, runner).map(|_| ())
}

/// Parameters for a new protected WordPress core staging directory.
pub struct WordPressStage<'a> {
    pub parent: &'a Path,
    pub id: Uuid,
    pub version: &'a str,
    pub locale: &'a str,
}

/// Download a clean core repair candidate into a new protected staging directory.
/// The trusted parent must be root-owned. No live files, wp-config.php or
/// wp-content are copied or modified. The candidate must be reviewed before use.
pub fn stage_wordpress_core(
    user: &str,
    uid: u32,
    stage: WordPressStage<'_>,
    wp_binary: &Path,
    runner: &dyn HostCommandRunner,
) -> Result<PathBuf, String> {
    let WordPressStage {
        parent: staging_parent,
        id: staging_id,
        version,
        locale,
    } = stage;
    if !unix_name(user)
        || uid == 0
        || staging_id.is_nil()
        || version.is_empty()
        || version.len() > 32
        || !version.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        || version.starts_with('.')
        || version.ends_with('.')
        || version.contains("..")
        || locale.is_empty()
        || locale.len() > 16
        || !locale
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err("invalid WordPress staging parameters".into());
    }
    trusted_path(staging_parent, true)?;
    trusted_path(wp_binary, false)?;
    let actual_uid = runner.run(Path::new("/usr/bin/id"), &["-u", user])?;
    if std::str::from_utf8(&actual_uid)
        .map_err(|_| "invalid UID output")?
        .trim()
        .parse::<u32>()
        .ok()
        != Some(uid)
    {
        return Err("site user UID mismatch".into());
    }
    let gid = runner.run(Path::new("/usr/bin/id"), &["-g", user])?;
    let gid = std::str::from_utf8(&gid)
        .map_err(|_| "invalid GID output")?
        .trim()
        .parse::<u32>()
        .map_err(|_| "invalid GID output")?;
    let stage = staging_parent.join(format!("wp-core-{staging_id}"));
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&stage)
        .map_err(|e| format!("create staging directory: {e}"))?;
    let result: Result<(), String> = (|| {
        chown(&stage, Some(uid), Some(gid)).map_err(|e| e.to_string())?;
        let version_arg = format!("--version={version}");
        let locale_arg = format!("--locale={locale}");
        wordpress_cli(
            user,
            uid,
            &stage,
            wp_binary,
            &[
                "core",
                "download",
                "--skip-content",
                &version_arg,
                &locale_arg,
            ],
            runner,
        )?;
        wordpress_cli(
            user,
            uid,
            &stage,
            wp_binary,
            &["core", "verify-checksums", &version_arg, &locale_arg],
            runner,
        )?;
        Ok(())
    })();
    if let Err(error) = result {
        return Err(match fs::remove_dir_all(&stage) {
            Ok(()) => format!("staging failed and was removed: {error}"),
            Err(cleanup) => format!(
                "staging failed: {error}; cleanup failed for {}: {cleanup}",
                stage.display()
            ),
        });
    }
    Ok(stage)
}

/// Enable Redis only when the site's WP configuration already specifies its
/// dedicated socket and a site-specific prefix. The operator must provision a
/// distinct Redis instance/socket per site in the protected socket directory.
pub fn enable_isolated_redis(
    user: &str,
    uid: u32,
    root: &Path,
    wp_binary: &Path,
    site_id: Uuid,
    socket: &Path,
    runner: &dyn HostCommandRunner,
) -> Result<(), String> {
    if site_id.is_nil() || socket != Path::new(&format!("/run/fusionpanel/redis/{site_id}.sock")) {
        return Err("Redis socket must be the dedicated site socket".into());
    }
    trusted_path(socket.parent().ok_or("missing Redis socket parent")?, true)?;
    let meta = fs::symlink_metadata(socket).map_err(|e| e.to_string())?;
    if !meta.file_type().is_socket() {
        return Err("Redis endpoint is not a Unix socket".into());
    }
    let expected_socket = socket.to_str().ok_or("invalid Redis socket path")?;
    let expected_prefix = format!("fp-{site_id}:");
    for (name, expected) in [
        ("WP_REDIS_PATH", expected_socket),
        ("WP_REDIS_PREFIX", expected_prefix.as_str()),
    ] {
        let value = wordpress_cli(
            user,
            uid,
            root,
            wp_binary,
            &["config", "get", name, "--type=constant"],
            runner,
        )?;
        if std::str::from_utf8(&value)
            .map_err(|_| "invalid Redis configuration")?
            .trim()
            != expected
        {
            return Err(format!(
                "{name} does not match the isolated site configuration"
            ));
        }
    }
    wordpress_cli(user, uid, root, wp_binary, &["redis", "enable"], runner).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_unsafe_user_names() {
        for name in ["root", "", "-u", "a;id", "a\nb", "../site"] {
            assert!(!unix_name(name));
        }
        assert!(unix_name("fp_site_123"));
    }
    #[test]
    fn unmanaged_files_are_preserved() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("pool.conf");
        fs::write(&file, b"unmanaged").unwrap();
        assert!(previous_file(&file, MARKER).is_err());
        assert_eq!(fs::read(file).unwrap(), b"unmanaged");
    }
}

#[cfg(test)]
mod live_tests;

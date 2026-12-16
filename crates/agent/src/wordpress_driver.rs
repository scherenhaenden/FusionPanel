#![forbid(unsafe_code)]

use fusionpanel_agent_protocol::{
    WordPressDeletePayload, WordPressInstallPayload, WordPressOperationResult,
    WordPressUpdatePayload,
};
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use tokio::process::Command;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct WordPressDriverError {
    pub code: &'static str,
    pub message: String,
}

impl WordPressDriverError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct WordPressManifest {
    instance_id: Uuid,
    domain: String,
    runtime_version: String,
    container_image: String,
    container_name: String,
    host_port: u16,
    last_restore_point_id: Option<Uuid>,
}

pub trait WordPressRuntimeRunner: Send + Sync {
    fn start_runtime(
        &self,
        container_name: &str,
        image: &str,
        host_port: u16,
        document_root: &Path,
        env_vars: &[(&str, &str)],
    ) -> Result<(), String>;

    fn stop_runtime(&self, container_name: &str) -> Result<(), String>;

    fn check_health(&self, host_port: u16, expected_version: &str) -> Result<(), String>;
}

pub struct DockerWordPressRunner;

impl WordPressRuntimeRunner for DockerWordPressRunner {
    fn start_runtime(
        &self,
        container_name: &str,
        image: &str,
        host_port: u16,
        document_root: &Path,
        env_vars: &[(&str, &str)],
    ) -> Result<(), String> {
        let _ = std::process::Command::new("docker")
            .args(["rm", "-f", container_name])
            .output();

        let mut cmd = std::process::Command::new("docker");
        cmd.args([
            "run",
            "-d",
            "--name",
            container_name,
            "--restart",
            "unless-stopped",
            "-p",
            &format!("127.0.0.1:{host_port}:80"),
            "-v",
            &format!("{}:/var/www/html", document_root.display()),
        ]);
        if std::env::var_os("FUSIONPANEL_WORDPRESS_DB_RESTORE_CONFIG").is_some()
            && std::env::var("GITHUB_ACTIONS").as_deref() == Ok("true")
            && std::env::var("RUNNER_ENVIRONMENT").as_deref() == Ok("github-hosted")
        {
            cmd.args(["--memory=768m", "--cpus=1"]);
            if let (Ok(run), Ok(attempt)) = (
                std::env::var("GITHUB_RUN_ID"),
                std::env::var("GITHUB_RUN_ATTEMPT"),
            ) {
                if run.bytes().all(|b| b.is_ascii_digit())
                    && attempt.bytes().all(|b| b.is_ascii_digit())
                {
                    cmd.arg("--label")
                        .arg(format!("fp.s47.wp-runtime={run}-{attempt}"));
                }
            }
        }
        for (k, v) in env_vars {
            cmd.arg("-e").arg(k).env(k, v);
        }
        cmd.arg(image);

        let output = cmd
            .output()
            .map_err(|e| format!("failed to spawn docker: {e}"))?;
        if !output.status.success() {
            return Err(format!(
                "docker run failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        Ok(())
    }

    fn stop_runtime(&self, container_name: &str) -> Result<(), String> {
        let output = std::process::Command::new("docker")
            .args(["rm", "-f", container_name])
            .output()
            .map_err(|e| format!("failed to spawn docker rm: {e}"))?;
        if !output.status.success() {
            return Err(format!(
                "docker rm failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        Ok(())
    }

    fn check_health(&self, host_port: u16, _expected_version: &str) -> Result<(), String> {
        let url = format!("http://127.0.0.1:{host_port}/");
        for _ in 0..120 {
            if let Ok(out) = std::process::Command::new("curl")
                .args(["-fsS", "-m", "2", &url])
                .output()
            {
                if out.status.success() {
                    return Ok(());
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        Err(format!("wordpress health check failed on {url}"))
    }
}

fn wordpress_root(base_dir: &Path, payload_root: &str) -> PathBuf {
    let rel = payload_root.trim_start_matches('/');
    base_dir.join(rel)
}

fn generate_wp_config(
    db_host: &str,
    db_port: u16,
    db_name: &str,
    db_user: &str,
    db_password: &str,
    runtime_version: &str,
) -> String {
    let esc = |s: &str| s.replace('\\', "\\\\").replace('\'', "\\'");
    format!(
        "<?php\n\
         // Managed by FusionPanel (WordPress {runtime_version})\n\
         define( 'DB_NAME', '{}' );\n\
         define( 'DB_USER', '{}' );\n\
         define( 'DB_PASSWORD', '{}' );\n\
         define( 'DB_HOST', '{}:{}' );\n\
         define( 'DB_CHARSET', 'utf8mb4' );\n\
         define( 'DB_COLLATE', '' );\n\
         $table_prefix = 'wp_';\n\
         define( 'WP_DEBUG', false );\n\
         if ( ! defined( 'ABSPATH' ) ) {{ define( 'ABSPATH', __DIR__ . '/' ); }}\n\
         require_once ABSPATH . 'wp-settings.php';\n",
        esc(db_name),
        esc(db_user),
        esc(db_password),
        esc(db_host),
        db_port,
    )
}

fn write_secret_file(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
    }
    // A unique, exclusively created sibling prevents following a pre-existing
    // temporary-file symlink when the agent writes credentials.
    let tmp = path.with_file_name(format!(".wp-config-{}.tmp", Uuid::new_v4()));
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&tmp)
        .map_err(|e| format!("open {}: {e}", tmp.display()))?;
    let result = (|| {
        if let Some(raw_gid) = std::env::var_os("FUSIONPANEL_WORDPRESS_RUNTIME_GID") {
            use std::os::unix::fs::{MetadataExt, PermissionsExt};
            let gid: u32 = raw_gid
                .to_string_lossy()
                .parse()
                .map_err(|_| "invalid WordPress runtime group".to_string())?;
            let actual_gid = file.metadata().map_err(|e| e.to_string())?.gid();
            if actual_gid != gid {
                return Err(
                    "WordPress config group does not match the configured runtime group".into(),
                );
            }
            file.set_permissions(fs::Permissions::from_mode(0o640))
                .map_err(|e| format!("set config group permissions: {e}"))?;
        }
        file.write_all(content.as_bytes())
            .map_err(|e| format!("write {}: {e}", tmp.display()))?;
        file.sync_all()
            .map_err(|e| format!("sync {}: {e}", tmp.display()))?;
        fs::rename(&tmp, path).map_err(|e| format!("rename {}: {e}", tmp.display()))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn save_manifest(root: &Path, manifest: &WordPressManifest) -> Result<(), String> {
    let raw = serde_json::to_string_pretty(manifest).map_err(|e| e.to_string())?;
    let path = root.join(".fusionpanel-wp-manifest.json");
    fs::create_dir_all(root).map_err(|e| e.to_string())?;
    fs::write(path, raw).map_err(|e| e.to_string())
}

fn load_manifest(root: &Path) -> Result<WordPressManifest, String> {
    let path = root.join(".fusionpanel-wp-manifest.json");
    let raw = fs::read_to_string(&path).map_err(|e| format!("read manifest: {e}"))?;
    serde_json::from_str(&raw).map_err(|e| format!("parse manifest: {e}"))
}

pub fn install_wordpress_with_runner(
    base_dir: &Path,
    runner: &dyn WordPressRuntimeRunner,
    payload: &WordPressInstallPayload,
) -> Result<WordPressOperationResult, WordPressDriverError> {
    let root = wordpress_root(base_dir, &payload.document_root);
    fs::create_dir_all(root.join("wp-content/uploads")).map_err(|e| {
        WordPressDriverError::new(
            "wordpress_fs_failed",
            format!("failed to create wordpress directory: {e}"),
        )
    })?;

    let wp_config = generate_wp_config(
        &payload.db_host,
        payload.db_port,
        &payload.db_name,
        &payload.db_user,
        &payload.db_password,
        &payload.runtime_version,
    );
    write_secret_file(&root.join("wp-config.php"), &wp_config)
        .map_err(|e| WordPressDriverError::new("wordpress_config_failed", e))?;

    let manifest = WordPressManifest {
        instance_id: payload.instance_id,
        domain: payload.domain.clone(),
        runtime_version: payload.runtime_version.clone(),
        container_image: payload.container_image.clone(),
        container_name: payload.container_name.clone(),
        host_port: payload.host_port,
        last_restore_point_id: None,
    };
    save_manifest(&root, &manifest)
        .map_err(|e| WordPressDriverError::new("wordpress_manifest_failed", e))?;

    let port_str = payload.db_port.to_string();
    let db_host_port = format!("{}:{port_str}", payload.db_host);
    let env_vars = [
        ("WORDPRESS_DB_HOST", db_host_port.as_str()),
        ("WORDPRESS_DB_NAME", payload.db_name.as_str()),
        ("WORDPRESS_DB_USER", payload.db_user.as_str()),
        ("WORDPRESS_DB_PASSWORD", payload.db_password.as_str()),
    ];

    if let Err(err) = runner.start_runtime(
        &payload.container_name,
        &payload.container_image,
        payload.host_port,
        &root,
        &env_vars,
    ) {
        let _ = runner.stop_runtime(&payload.container_name);
        return Err(WordPressDriverError::new("wordpress_runtime_failed", err));
    }

    if let Err(err) = runner.check_health(payload.host_port, &payload.runtime_version) {
        let _ = runner.stop_runtime(&payload.container_name);
        return Err(WordPressDriverError::new("wordpress_health_failed", err));
    }

    Ok(WordPressOperationResult {
        instance_id: payload.instance_id,
        runtime_version: payload.runtime_version.clone(),
        container_name: payload.container_name.clone(),
        host_port: payload.host_port,
        restore_point_id: None,
        wp_admin_url: Some(format!("https://{}/wp-admin/", payload.domain)),
        rolled_back: false,
    })
}

pub fn update_wordpress_with_runner(
    base_dir: &Path,
    runner: &dyn WordPressRuntimeRunner,
    payload: &WordPressUpdatePayload,
) -> Result<WordPressOperationResult, (WordPressDriverError, Box<WordPressOperationResult>)> {
    let root = wordpress_root(base_dir, &payload.document_root);
    let prev_manifest = load_manifest(&root).map_err(|e| {
        (
            WordPressDriverError::new("wordpress_manifest_missing", e),
            Box::new(WordPressOperationResult {
                instance_id: payload.instance_id,
                runtime_version: payload.current_version.clone(),
                container_name: payload.container_name.clone(),
                host_port: payload.host_port,
                restore_point_id: Some(payload.restore_point_id),
                wp_admin_url: None,
                rolled_back: false,
            }),
        )
    })?;

    // A restore point must be complete before changing configuration or runtime.
    // Never reuse an existing directory, including a symlink.
    let restore_parent = root.parent().unwrap_or(&root).join(".restore-points");
    let restore_dir = restore_parent.join(payload.restore_point_id.to_string());
    let prev_cfg_path = root.join("wp-config.php");
    let mut database_recovery = None;
    let backup = (|| -> Result<(), String> {
        use std::os::unix::fs::DirBuilderExt;
        fs::create_dir_all(&restore_parent).map_err(|e| e.to_string())?;
        let metadata = fs::symlink_metadata(&restore_parent).map_err(|e| e.to_string())?;
        if !metadata.file_type().is_dir() {
            return Err("restore point parent is not a directory".into());
        }
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&restore_dir)
            .map_err(|e| format!("create restore point: {e}"))?;
        let config = fs::read_to_string(&prev_cfg_path)
            .map_err(|e| format!("read current configuration: {e}"))?;
        database_recovery = crate::wordpress_database::configured(payload)?;
        if database_recovery.is_some()
            && config
                != generate_wp_config(
                    &payload.db_host,
                    payload.db_port,
                    &payload.db_name,
                    &payload.db_user,
                    &payload.db_password,
                    &prev_manifest.runtime_version,
                )
        {
            return Err("database recovery requires a managed WordPress configuration".into());
        }
        write_secret_file(&restore_dir.join("wp-config.php"), &config)?;
        if let Some(recovery) = database_recovery.as_ref() {
            recovery.snapshot(payload, &restore_dir)?;
        }
        let manifest = restore_dir.join(".fusionpanel-wp-manifest.json");
        fs::copy(root.join(".fusionpanel-wp-manifest.json"), &manifest)
            .map_err(|e| format!("copy current manifest: {e}"))?;
        fs::File::open(&manifest)
            .and_then(|f| f.sync_all())
            .map_err(|e| format!("sync restore manifest: {e}"))?;
        fs::File::open(&restore_dir)
            .and_then(|f| f.sync_all())
            .map_err(|e| format!("sync restore point: {e}"))?;
        Ok(())
    })();
    if let Err(error) = backup {
        return Err((
            WordPressDriverError::new("wordpress_restore_point_failed", error),
            Box::new(WordPressOperationResult {
                instance_id: payload.instance_id,
                runtime_version: prev_manifest.runtime_version,
                container_name: payload.container_name.clone(),
                host_port: payload.host_port,
                restore_point_id: Some(payload.restore_point_id),
                wp_admin_url: None,
                rolled_back: false,
            }),
        ));
    }

    let new_cfg = generate_wp_config(
        &payload.db_host,
        payload.db_port,
        &payload.db_name,
        &payload.db_user,
        &payload.db_password,
        &payload.target_version,
    );
    if let Err(e) = write_secret_file(&prev_cfg_path, &new_cfg) {
        return Err((
            WordPressDriverError::new("wordpress_config_failed", e),
            Box::new(WordPressOperationResult {
                instance_id: payload.instance_id,
                runtime_version: prev_manifest.runtime_version,
                container_name: payload.container_name.clone(),
                host_port: payload.host_port,
                restore_point_id: Some(payload.restore_point_id),
                wp_admin_url: None,
                rolled_back: true,
            }),
        ));
    }

    let db_host_port = format!("{}:{}", payload.db_host, payload.db_port);
    let env_vars = [
        ("WORDPRESS_DB_HOST", db_host_port.as_str()),
        ("WORDPRESS_DB_NAME", payload.db_name.as_str()),
        ("WORDPRESS_DB_USER", payload.db_user.as_str()),
        ("WORDPRESS_DB_PASSWORD", payload.db_password.as_str()),
    ];

    let start_res = runner.start_runtime(
        &payload.container_name,
        &payload.target_image,
        payload.host_port,
        &root,
        &env_vars,
    );
    let health_res =
        start_res.and_then(|_| runner.check_health(payload.host_port, &payload.target_version));

    if let Err(err) = health_res {
        // Roll back to previous manifest & restore point
        let mut rolled_manifest = prev_manifest.clone();
        rolled_manifest.last_restore_point_id = Some(payload.restore_point_id);
        let restored = (|| -> Result<(), String> {
            let (db_name, db_user, db_password) = if let Some(recovery) = database_recovery.as_ref()
            {
                recovery.restore(&restore_dir)?;
                recovery.target()
            } else {
                (&*payload.db_name, &*payload.db_user, &*payload.db_password)
            };
            let config = if database_recovery.is_some() {
                generate_wp_config(
                    &payload.db_host,
                    payload.db_port,
                    db_name,
                    db_user,
                    db_password,
                    &prev_manifest.runtime_version,
                )
            } else {
                fs::read_to_string(restore_dir.join("wp-config.php"))
                    .map_err(|_| "cannot read restore configuration")?
            };
            write_secret_file(&prev_cfg_path, &config)?;
            save_manifest(&root, &rolled_manifest)?;
            let rollback_env = [
                ("WORDPRESS_DB_HOST", db_host_port.as_str()),
                ("WORDPRESS_DB_NAME", db_name),
                ("WORDPRESS_DB_USER", db_user),
                ("WORDPRESS_DB_PASSWORD", db_password),
            ];
            runner.start_runtime(
                &payload.container_name,
                &prev_manifest.container_image,
                payload.host_port,
                &root,
                &rollback_env,
            )
        })()
        .and_then(|_| runner.check_health(payload.host_port, &prev_manifest.runtime_version));
        let rollback_ok = restored.is_ok();
        return Err((
            WordPressDriverError::new(
                if rollback_ok {
                    "wordpress_update_rolled_back"
                } else {
                    "wordpress_rollback_failed"
                },
                if rollback_ok {
                    format!(
                        "update failed and rolled back to {}: {err}",
                        prev_manifest.runtime_version
                    )
                } else {
                    format!("update failed and previous runtime could not be restored: {err}")
                },
            ),
            Box::new(WordPressOperationResult {
                instance_id: payload.instance_id,
                runtime_version: prev_manifest.runtime_version,
                container_name: payload.container_name.clone(),
                host_port: payload.host_port,
                restore_point_id: Some(payload.restore_point_id),
                wp_admin_url: Some(format!("https://{}/wp-admin/", payload.domain)),
                rolled_back: rollback_ok,
            }),
        ));
    }

    let next_manifest = WordPressManifest {
        instance_id: payload.instance_id,
        domain: payload.domain.clone(),
        runtime_version: payload.target_version.clone(),
        container_image: payload.target_image.clone(),
        container_name: payload.container_name.clone(),
        host_port: payload.host_port,
        last_restore_point_id: Some(payload.restore_point_id),
    };
    let _ = save_manifest(&root, &next_manifest);

    Ok(WordPressOperationResult {
        instance_id: payload.instance_id,
        runtime_version: payload.target_version.clone(),
        container_name: payload.container_name.clone(),
        host_port: payload.host_port,
        restore_point_id: Some(payload.restore_point_id),
        wp_admin_url: Some(format!("https://{}/wp-admin/", payload.domain)),
        rolled_back: false,
    })
}

pub fn delete_wordpress_with_runner(
    runner: &dyn WordPressRuntimeRunner,
    payload: &WordPressDeletePayload,
) -> Result<WordPressOperationResult, WordPressDriverError> {
    runner
        .stop_runtime(&payload.container_name)
        .map_err(|e| WordPressDriverError::new("wordpress_delete_failed", e))?;
    Ok(WordPressOperationResult {
        instance_id: payload.instance_id,
        runtime_version: String::new(),
        container_name: payload.container_name.clone(),
        host_port: 0,
        restore_point_id: None,
        wp_admin_url: None,
        rolled_back: false,
    })
}

pub async fn execute_wordpress_install(
    payload: &WordPressInstallPayload,
) -> Result<WordPressOperationResult, WordPressDriverError> {
    let payload = payload.clone();
    tokio::task::spawn_blocking(move || {
        let runner = DockerWordPressRunner;
        install_wordpress_with_runner(Path::new("/"), &runner, &payload)
    })
    .await
    .map_err(|e| WordPressDriverError::new("wordpress_join_failed", e.to_string()))?
}

pub async fn execute_wordpress_update(
    payload: &WordPressUpdatePayload,
) -> Result<WordPressOperationResult, (WordPressDriverError, Box<WordPressOperationResult>)> {
    let payload = payload.clone();
    tokio::task::spawn_blocking(move || {
        let runner = DockerWordPressRunner;
        update_wordpress_with_runner(Path::new("/"), &runner, &payload)
    })
    .await
    .map_err(|e| {
        (
            WordPressDriverError::new("wordpress_join_failed", e.to_string()),
            Box::new(WordPressOperationResult {
                instance_id: Uuid::nil(),
                runtime_version: String::new(),
                container_name: String::new(),
                host_port: 0,
                restore_point_id: None,
                wp_admin_url: None,
                rolled_back: false,
            }),
        )
    })?
}

pub async fn execute_wordpress_delete(
    payload: &WordPressDeletePayload,
) -> Result<WordPressOperationResult, WordPressDriverError> {
    let payload = payload.clone();
    tokio::task::spawn_blocking(move || {
        let runner = DockerWordPressRunner;
        let _ = Command::new("true");
        delete_wordpress_with_runner(&runner, &payload)
    })
    .await
    .map_err(|e| WordPressDriverError::new("wordpress_join_failed", e.to_string()))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::Mutex;
    use tempfile::TempDir;

    struct FakeRunner {
        active_image: Mutex<Option<String>>,
        fail_health_for_version: Option<String>,
    }

    impl WordPressRuntimeRunner for FakeRunner {
        fn start_runtime(
            &self,
            _container_name: &str,
            image: &str,
            _host_port: u16,
            _document_root: &Path,
            _env_vars: &[(&str, &str)],
        ) -> Result<(), String> {
            *self.active_image.lock().unwrap() = Some(image.to_string());
            Ok(())
        }

        fn stop_runtime(&self, _container_name: &str) -> Result<(), String> {
            *self.active_image.lock().unwrap() = None;
            Ok(())
        }

        fn check_health(&self, _host_port: u16, expected_version: &str) -> Result<(), String> {
            if self.fail_health_for_version.as_deref() == Some(expected_version) {
                return Err(format!("unhealthy {expected_version}"));
            }
            Ok(())
        }
    }

    #[test]
    fn config_write_does_not_follow_legacy_temporary_symlink() {
        let tmp = TempDir::new().unwrap();
        let config = tmp.path().join("wp-config.php");
        let target = tmp.path().join("unrelated");
        fs::write(&target, "preserve").unwrap();
        std::os::unix::fs::symlink(&target, config.with_extension("tmp")).unwrap();
        write_secret_file(&config, "fixture configuration").unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "preserve");
        assert_eq!(
            fs::read_to_string(&config).unwrap(),
            "fixture configuration"
        );
    }

    #[test]
    fn wordpress_install_stages_0600_config_and_failed_update_rolls_back() {
        let tmp = TempDir::new().unwrap();
        let runner = FakeRunner {
            active_image: Mutex::new(None),
            fail_health_for_version: Some("6.7.1".to_string()),
        };

        let inst_id = Uuid::new_v4();
        let site_id = Uuid::new_v4();
        let install_payload = WordPressInstallPayload {
            instance_id: inst_id,
            site_id,
            domain: "blog.example.test".to_string(),
            title: "My Blog".to_string(),
            admin_user: "wpadmin".to_string(),
            admin_email: "admin@example.test".to_string(),
            admin_password: "SecretAdminPassword1!".to_string(),
            db_host: "127.0.0.1".to_string(),
            db_port: 3306,
            db_name: "wpdb1".to_string(),
            db_user: "wpuser1".to_string(),
            db_password: "SecretDbPassword1!".to_string(),
            runtime_version: "6.6.2".to_string(),
            container_image: "php:8.2-fpm-alpine@sha256:0000000000000000000000000000000000000000000000000000000000000000".to_string(),
            container_name: "wp-blog".to_string(),
            host_port: 18080,
            document_root: "/srv/fusionpanel/sites/blog.example.test/wordpress".to_string(),
        };

        let res = install_wordpress_with_runner(tmp.path(), &runner, &install_payload).unwrap();
        assert_eq!(res.runtime_version, "6.6.2");

        let cfg_path = tmp
            .path()
            .join("srv/fusionpanel/sites/blog.example.test/wordpress/wp-config.php");
        let mode = fs::metadata(&cfg_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);

        // Failed update to 6.7.1 must roll back to 6.6.2 and preserve wp-config.php
        let rp_id = Uuid::new_v4();
        let upd_payload = WordPressUpdatePayload {
            instance_id: inst_id,
            site_id,
            domain: "blog.example.test".to_string(),
            current_version: "6.6.2".to_string(),
            target_version: "6.7.1".to_string(),
            target_image: "php:8.3-fpm-alpine@sha256:1111111111111111111111111111111111111111111111111111111111111111".to_string(),
            container_name: "wp-blog".to_string(),
            host_port: 18080,
            document_root: "/srv/fusionpanel/sites/blog.example.test/wordpress".to_string(),
            restore_point_id: rp_id,
            db_host: "127.0.0.1".to_string(),
            db_port: 3306,
            db_name: "wpdb1".to_string(),
            db_user: "wpuser1".to_string(),
            db_password: "SecretDbPassword1!".to_string(),
        };

        // An existing restore point must never be overwritten or treated as a backup.
        let restore_dir = cfg_path
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join(".restore-points")
            .join(rp_id.to_string());
        fs::create_dir_all(&restore_dir).unwrap();
        fs::write(restore_dir.join("sentinel"), "preserve").unwrap();
        let original_config = fs::read(&cfg_path).unwrap();
        let (error, result) =
            update_wordpress_with_runner(tmp.path(), &runner, &upd_payload).unwrap_err();
        assert_eq!(error.code, "wordpress_restore_point_failed");
        assert!(!result.rolled_back);
        assert_eq!(fs::read(&cfg_path).unwrap(), original_config);
        assert_eq!(
            fs::read_to_string(restore_dir.join("sentinel")).unwrap(),
            "preserve"
        );
        fs::remove_dir_all(&restore_dir).unwrap();

        let (_err, rolled) =
            update_wordpress_with_runner(tmp.path(), &runner, &upd_payload).unwrap_err();
        assert!(rolled.rolled_back);
        assert_eq!(rolled.runtime_version, "6.6.2");
        assert_eq!(
            runner.active_image.lock().unwrap().as_deref(),
            Some("php:8.2-fpm-alpine@sha256:0000000000000000000000000000000000000000000000000000000000000000")
        );
        let cfg_text = fs::read_to_string(&cfg_path).unwrap();
        assert!(cfg_text.contains("WordPress 6.6.2"));
    }
}

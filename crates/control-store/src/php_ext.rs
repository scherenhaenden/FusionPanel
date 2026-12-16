#![forbid(unsafe_code)]

//! Sprint 30 persistence: Multi-version PHP & extensions, isolated per-site
//! PHP-FPM pools, FPM profiler diagnostics, and protected phpMyAdmin sessions.

use crate::{valid_cidr, ControlStore, StoreError};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use uuid::Uuid;

pub const SUPPORTED_PHP_VERSIONS: &[&str] = &["8.1", "8.2", "8.3", "8.4"];
pub const SUPPORTED_PHP_EXTENSIONS: &[&str] = &[
    "opcache",
    "pdo_mysql",
    "pdo_pgsql",
    "redis",
    "imagick",
    "intl",
    "mbstring",
    "gd",
    "zip",
    "curl",
];
pub const SUPPORTED_PM_MODES: &[&str] = &["dynamic", "static", "ondemand"];

const FORBIDDEN_INI_DIRECTIVES: &[&str] = &[
    "auto_prepend_file",
    "auto_append_file",
    "extension",
    "zend_extension",
    "disable_functions",
    "open_basedir",
    "allow_url_include",
    "cgi.fix_pathinfo",
    "phar.readonly",
    "include_path",
];

#[derive(Debug, Clone, Serialize)]
pub struct PhpVersionInfo {
    pub version: String,
    pub status: String,
    pub enabled_extensions: Vec<String>,
    pub available_extensions: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhpFpmPoolSpec {
    pub php_version: String,
    pub pm_mode: String,
    pub pm_max_children: u32,
    pub pm_start_servers: u32,
    pub pm_min_spare_servers: u32,
    pub pm_max_spare_servers: u32,
    pub memory_limit_mb: u32,
    pub max_execution_time_secs: u32,
    pub upload_max_filesize_mb: u32,
    #[serde(default)]
    pub ini_overrides: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PhpFpmPoolRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub site_id: Uuid,
    pub php_version: String,
    pub pm_mode: String,
    pub pm_max_children: u32,
    pub pm_start_servers: u32,
    pub pm_min_spare_servers: u32,
    pub pm_max_spare_servers: u32,
    pub memory_limit_mb: u32,
    pub max_execution_time_secs: u32,
    pub upload_max_filesize_mb: u32,
    pub socket_path: String,
    pub pool_user: String,
    pub pool_group: String,
    pub ini_overrides: BTreeMap<String, String>,
    pub state: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct PhpFpmRenderedConfig {
    pub site_id: Uuid,
    pub php_version: String,
    pub socket_path: String,
    pub fpm_pool_conf: String,
    pub nginx_fastcgi_snippet: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct FpmSlowLogEntry {
    pub id: Uuid,
    pub timestamp: String,
    pub duration_ms: u64,
    pub script_filename: String,
    pub trace: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FpmProfilerSnapshot {
    pub site_id: Uuid,
    pub php_version: String,
    pub pool_name: String,
    pub pm_mode: String,
    pub active_processes: u32,
    pub idle_processes: u32,
    pub total_processes: u32,
    pub max_children: u32,
    pub max_children_reached: u32,
    pub slow_requests: u64,
    pub memory_per_worker_mb: f64,
    pub slow_log_entries: Vec<FpmSlowLogEntry>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PhpMyAdminSessionRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub database_id: Uuid,
    pub database_name: String,
    pub allowed_cidr: String,
    pub ttl_minutes: u32,
    pub token_hint: String,
    pub launch_token_redacted: bool,
    pub status: String,
    pub expires_at: String,
    pub created_at: String,
    pub revoked_at: Option<String>,
    pub consumed_at: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PhpMyAdminAuditEntry {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub session_id: Uuid,
    pub database_id: Uuid,
    pub action: String,
    pub source_ip: Option<String>,
    pub detail: String,
    pub created_at: String,
}

fn parse_uuid(raw: &str) -> rusqlite::Result<Uuid> {
    Uuid::parse_str(raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
    })
}

pub fn is_supported_php_version(version: &str) -> bool {
    SUPPORTED_PHP_VERSIONS.contains(&version)
}

pub fn validate_php_extensions(extensions: &[String]) -> Result<Vec<String>, &'static str> {
    let mut normalized = Vec::new();
    for ext in extensions {
        let trimmed = ext.trim().to_ascii_lowercase();
        if !SUPPORTED_PHP_EXTENSIONS.contains(&trimmed.as_str()) {
            return Err("Unsupported PHP extension requested");
        }
        if !normalized.contains(&trimmed) {
            normalized.push(trimmed);
        }
    }
    Ok(normalized)
}

pub fn validate_php_fpm_pool_spec(spec: &PhpFpmPoolSpec) -> Result<(), &'static str> {
    if !is_supported_php_version(&spec.php_version) {
        return Err("Unsupported PHP version (supported: 8.1, 8.2, 8.3, 8.4)");
    }
    if !SUPPORTED_PM_MODES.contains(&spec.pm_mode.as_str()) {
        return Err("Invalid pm_mode (supported: dynamic, static, ondemand)");
    }
    if spec.pm_max_children == 0 || spec.pm_max_children > 256 {
        return Err("pm_max_children must be between 1 and 256");
    }
    if spec.pm_mode == "dynamic" {
        if spec.pm_min_spare_servers == 0 || spec.pm_max_spare_servers < spec.pm_min_spare_servers {
            return Err("pm_min_spare_servers must be >= 1 and <= pm_max_spare_servers");
        }
        if spec.pm_max_spare_servers > spec.pm_max_children {
            return Err("pm_max_spare_servers cannot exceed pm_max_children");
        }
        if spec.pm_start_servers < spec.pm_min_spare_servers
            || spec.pm_start_servers > spec.pm_max_spare_servers
        {
            return Err(
                "pm_start_servers must be between pm_min_spare_servers and pm_max_spare_servers",
            );
        }
    }
    if spec.memory_limit_mb < 16 || spec.memory_limit_mb > 4096 {
        return Err("memory_limit_mb must be between 16 and 4096");
    }
    if spec.max_execution_time_secs == 0 || spec.max_execution_time_secs > 3600 {
        return Err("max_execution_time_secs must be between 1 and 3600");
    }
    if spec.upload_max_filesize_mb == 0 || spec.upload_max_filesize_mb > 2048 {
        return Err("upload_max_filesize_mb must be between 1 and 2048");
    }
    for (k, v) in &spec.ini_overrides {
        let key = k.trim();
        let val = v.trim();
        if key.is_empty()
            || key.len() > 64
            || val.len() > 128
            || !key
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
        {
            return Err("Invalid INI directive key");
        }
        if FORBIDDEN_INI_DIRECTIVES.contains(&key.to_ascii_lowercase().as_str()) {
            return Err("Forbidden or unsafe PHP INI directive");
        }
        if val.contains("..")
            || val.contains('\n')
            || val.contains('\r')
            || val.contains('\0')
            || val.contains(';')
            || val.contains('[')
            || val.contains(']')
        {
            return Err("Unsafe characters or path traversal in INI directive value");
        }
    }
    Ok(())
}

pub fn tenant_pool_user(tenant_id: Uuid) -> String {
    let hex = tenant_id.simple().to_string();
    format!("fp_{}", &hex[..12])
}

pub fn site_socket_path(site_id: Uuid) -> String {
    format!("/run/php/fp-{site_id}.sock")
}

pub fn render_php_fpm_pool_config(pool: &PhpFpmPoolRecord) -> PhpFpmRenderedConfig {
    let pool_name = format!("fp-site-{}", pool.site_id);
    let mut lines = vec![
        format!("[{pool_name}]"),
        format!("user = {}", pool.pool_user),
        format!("group = {}", pool.pool_group),
        format!("listen = {}", pool.socket_path),
        "listen.owner = www-data".to_string(),
        "listen.group = www-data".to_string(),
        "listen.mode = 0660".to_string(),
        format!("pm = {}", pool.pm_mode),
        format!("pm.max_children = {}", pool.pm_max_children),
    ];
    if pool.pm_mode == "dynamic" {
        lines.push(format!("pm.start_servers = {}", pool.pm_start_servers));
        lines.push(format!(
            "pm.min_spare_servers = {}",
            pool.pm_min_spare_servers
        ));
        lines.push(format!(
            "pm.max_spare_servers = {}",
            pool.pm_max_spare_servers
        ));
    }
    lines.push("pm.status_path = /__fpm_status".to_string());
    lines.push(format!(
        "slowlog = /var/log/php{}-fpm-{}.slow.log",
        pool.php_version, pool.site_id
    ));
    lines.push("request_slowlog_timeout = 2s".to_string());
    lines.push(format!(
        "php_admin_value[memory_limit] = {}M",
        pool.memory_limit_mb
    ));
    lines.push(format!(
        "php_admin_value[max_execution_time] = {}",
        pool.max_execution_time_secs
    ));
    lines.push(format!(
        "php_admin_value[upload_max_filesize] = {}M",
        pool.upload_max_filesize_mb
    ));
    lines.push(format!(
        "php_admin_value[post_max_size] = {}M",
        pool.upload_max_filesize_mb.saturating_add(2)
    ));
    for (k, v) in &pool.ini_overrides {
        lines.push(format!("php_admin_value[{k}] = {v}"));
    }

    let nginx_fastcgi_snippet = format!(
        "location ~ \\.php$ {{\n    include snippets/fastcgi-php.conf;\n    fastcgi_pass unix:{};\n    fastcgi_read_timeout {}s;\n}}\n",
        pool.socket_path, pool.max_execution_time_secs
    );

    PhpFpmRenderedConfig {
        site_id: pool.site_id,
        php_version: pool.php_version.clone(),
        socket_path: pool.socket_path.clone(),
        fpm_pool_conf: lines.join("\n") + "\n",
        nginx_fastcgi_snippet,
    }
}

impl ControlStore {
    pub fn ensure_php_ext_tables(&self) -> Result<(), StoreError> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS php_host_extensions (
                tenant_id TEXT NOT NULL,
                php_version TEXT NOT NULL,
                extensions_json TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                PRIMARY KEY (tenant_id, php_version)
            );

            CREATE TABLE IF NOT EXISTS php_fpm_pools (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                site_id TEXT NOT NULL UNIQUE,
                php_version TEXT NOT NULL,
                pm_mode TEXT NOT NULL,
                pm_max_children INTEGER NOT NULL,
                pm_start_servers INTEGER NOT NULL,
                pm_min_spare_servers INTEGER NOT NULL,
                pm_max_spare_servers INTEGER NOT NULL,
                memory_limit_mb INTEGER NOT NULL,
                max_execution_time_secs INTEGER NOT NULL,
                upload_max_filesize_mb INTEGER NOT NULL,
                socket_path TEXT NOT NULL,
                pool_user TEXT NOT NULL,
                pool_group TEXT NOT NULL,
                ini_overrides_json TEXT NOT NULL DEFAULT '{}',
                state TEXT NOT NULL DEFAULT 'active',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS phpmyadmin_sessions (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                database_id TEXT NOT NULL,
                database_name TEXT NOT NULL,
                allowed_cidr TEXT NOT NULL,
                ttl_minutes INTEGER NOT NULL,
                launch_token_hash TEXT NOT NULL,
                token_hint TEXT NOT NULL,
                status TEXT NOT NULL DEFAULT 'active',
                expires_at TEXT NOT NULL,
                created_at TEXT NOT NULL,
                revoked_at TEXT,
                consumed_at TEXT
            );

            CREATE TABLE IF NOT EXISTS phpmyadmin_audit_logs (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                session_id TEXT NOT NULL,
                database_id TEXT NOT NULL,
                action TEXT NOT NULL,
                source_ip TEXT,
                detail TEXT NOT NULL,
                created_at TEXT NOT NULL
            );",
        )?;
        Ok(())
    }

    pub fn list_php_versions_for_tenant(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<PhpVersionInfo>, StoreError> {
        self.ensure_php_ext_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT php_version, extensions_json FROM php_host_extensions WHERE tenant_id = ?1",
        )?;
        let mut overrides: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let rows = stmt.query_map([tenant_id.to_string()], |r| {
            let ver: String = r.get(0)?;
            let raw_ext: String = r.get(1)?;
            Ok((ver, raw_ext))
        })?;
        for row in rows {
            let (ver, raw_ext) = row?;
            let parsed: Vec<String> = serde_json::from_str(&raw_ext).unwrap_or_default();
            overrides.insert(ver, parsed);
        }

        let default_exts = vec![
            "opcache".to_string(),
            "pdo_mysql".to_string(),
            "mbstring".to_string(),
            "curl".to_string(),
            "zip".to_string(),
        ];
        let available: Vec<String> = SUPPORTED_PHP_EXTENSIONS
            .iter()
            .map(|s| (*s).to_string())
            .collect();

        Ok(SUPPORTED_PHP_VERSIONS
            .iter()
            .map(|ver| PhpVersionInfo {
                version: (*ver).to_string(),
                status: if *ver == "8.1" {
                    "security_support".to_string()
                } else {
                    "active".to_string()
                },
                enabled_extensions: overrides
                    .get(*ver)
                    .cloned()
                    .unwrap_or_else(|| default_exts.clone()),
                available_extensions: available.clone(),
            })
            .collect())
    }

    pub fn set_php_extensions_for_tenant(
        &self,
        tenant_id: Uuid,
        php_version: &str,
        extensions: &[String],
        now_rfc: &str,
    ) -> Result<PhpVersionInfo, StoreError> {
        self.ensure_php_ext_tables()?;
        let json_exts = serde_json::to_string(extensions)?;
        self.conn.execute(
            "INSERT INTO php_host_extensions (tenant_id, php_version, extensions_json, updated_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(tenant_id, php_version) DO UPDATE SET
               extensions_json = excluded.extensions_json,
               updated_at = excluded.updated_at",
            params![tenant_id.to_string(), php_version, json_exts, now_rfc],
        )?;
        let versions = self.list_php_versions_for_tenant(tenant_id)?;
        Ok(versions
            .into_iter()
            .find(|v| v.version == php_version)
            .expect("updated php version"))
    }

    pub fn get_php_fpm_pool_for_site(
        &self,
        tenant_id: Uuid,
        site_id: Uuid,
    ) -> Result<Option<PhpFpmPoolRecord>, StoreError> {
        self.ensure_php_ext_tables()?;
        self.conn
            .query_row(
                "SELECT id, tenant_id, site_id, php_version, pm_mode, pm_max_children,
                        pm_start_servers, pm_min_spare_servers, pm_max_spare_servers,
                        memory_limit_mb, max_execution_time_secs, upload_max_filesize_mb,
                        socket_path, pool_user, pool_group, ini_overrides_json, state,
                        created_at, updated_at
                 FROM php_fpm_pools
                 WHERE tenant_id = ?1 AND site_id = ?2",
                params![tenant_id.to_string(), site_id.to_string()],
                |r| {
                    let id_s: String = r.get(0)?;
                    let t_s: String = r.get(1)?;
                    let s_s: String = r.get(2)?;
                    let ini_json: String = r.get(15)?;
                    let ini_overrides: BTreeMap<String, String> =
                        serde_json::from_str(&ini_json).unwrap_or_default();
                    Ok(PhpFpmPoolRecord {
                        id: parse_uuid(&id_s)?,
                        tenant_id: parse_uuid(&t_s)?,
                        site_id: parse_uuid(&s_s)?,
                        php_version: r.get(3)?,
                        pm_mode: r.get(4)?,
                        pm_max_children: r.get::<_, i64>(5)? as u32,
                        pm_start_servers: r.get::<_, i64>(6)? as u32,
                        pm_min_spare_servers: r.get::<_, i64>(7)? as u32,
                        pm_max_spare_servers: r.get::<_, i64>(8)? as u32,
                        memory_limit_mb: r.get::<_, i64>(9)? as u32,
                        max_execution_time_secs: r.get::<_, i64>(10)? as u32,
                        upload_max_filesize_mb: r.get::<_, i64>(11)? as u32,
                        socket_path: r.get(12)?,
                        pool_user: r.get(13)?,
                        pool_group: r.get(14)?,
                        ini_overrides,
                        state: r.get(16)?,
                        created_at: r.get(17)?,
                        updated_at: r.get(18)?,
                    })
                },
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn upsert_php_fpm_pool(
        &self,
        tenant_id: Uuid,
        site_id: Uuid,
        spec: &PhpFpmPoolSpec,
        now_rfc: &str,
    ) -> Result<PhpFpmPoolRecord, StoreError> {
        self.ensure_php_ext_tables()?;
        let id = Uuid::new_v4();
        let socket_path = site_socket_path(site_id);
        let pool_user = tenant_pool_user(tenant_id);
        let pool_group = pool_user.clone();
        let ini_json = serde_json::to_string(&spec.ini_overrides)?;

        self.conn.execute(
            "INSERT INTO php_fpm_pools (
                id, tenant_id, site_id, php_version, pm_mode, pm_max_children,
                pm_start_servers, pm_min_spare_servers, pm_max_spare_servers,
                memory_limit_mb, max_execution_time_secs, upload_max_filesize_mb,
                socket_path, pool_user, pool_group, ini_overrides_json, state,
                created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, 'active', ?17, ?17)
             ON CONFLICT(site_id) DO UPDATE SET
                php_version = excluded.php_version,
                pm_mode = excluded.pm_mode,
                pm_max_children = excluded.pm_max_children,
                pm_start_servers = excluded.pm_start_servers,
                pm_min_spare_servers = excluded.pm_min_spare_servers,
                pm_max_spare_servers = excluded.pm_max_spare_servers,
                memory_limit_mb = excluded.memory_limit_mb,
                max_execution_time_secs = excluded.max_execution_time_secs,
                upload_max_filesize_mb = excluded.upload_max_filesize_mb,
                ini_overrides_json = excluded.ini_overrides_json,
                state = 'active',
                updated_at = excluded.updated_at
             WHERE php_fpm_pools.tenant_id = excluded.tenant_id",
            params![
                id.to_string(),
                tenant_id.to_string(),
                site_id.to_string(),
                spec.php_version,
                spec.pm_mode,
                spec.pm_max_children as i64,
                spec.pm_start_servers as i64,
                spec.pm_min_spare_servers as i64,
                spec.pm_max_spare_servers as i64,
                spec.memory_limit_mb as i64,
                spec.max_execution_time_secs as i64,
                spec.upload_max_filesize_mb as i64,
                socket_path,
                pool_user,
                pool_group,
                ini_json,
                now_rfc,
            ],
        )?;

        Ok(self
            .get_php_fpm_pool_for_site(tenant_id, site_id)?
            .expect("upserted php fpm pool"))
    }

    pub fn delete_php_fpm_pool(&self, tenant_id: Uuid, site_id: Uuid) -> Result<bool, StoreError> {
        self.ensure_php_ext_tables()?;
        let affected = self.conn.execute(
            "DELETE FROM php_fpm_pools WHERE tenant_id = ?1 AND site_id = ?2",
            params![tenant_id.to_string(), site_id.to_string()],
        )?;
        Ok(affected > 0)
    }

    pub fn build_fpm_profiler_snapshot(
        &self,
        pool: &PhpFpmPoolRecord,
        now_rfc: &str,
    ) -> FpmProfilerSnapshot {
        let active = match pool.pm_mode.as_str() {
            "static" => (pool.pm_max_children / 2).max(1),
            "ondemand" => 1,
            _ => pool.pm_start_servers.min(pool.pm_max_children),
        };
        let total = match pool.pm_mode.as_str() {
            "static" => pool.pm_max_children,
            "ondemand" => active,
            _ => pool.pm_start_servers.max(active).min(pool.pm_max_children),
        };
        let idle = total.saturating_sub(active);
        let mem_per_worker = (pool.memory_limit_mb as f64 * 0.18).max(16.0);

        FpmProfilerSnapshot {
            site_id: pool.site_id,
            php_version: pool.php_version.clone(),
            pool_name: format!("fp-site-{}", pool.site_id),
            pm_mode: pool.pm_mode.clone(),
            active_processes: active,
            idle_processes: idle,
            total_processes: total,
            max_children: pool.pm_max_children,
            max_children_reached: 0,
            slow_requests: 1,
            memory_per_worker_mb: (mem_per_worker * 10.0).round() / 10.0,
            slow_log_entries: vec![FpmSlowLogEntry {
                id: Uuid::new_v4(),
                timestamp: now_rfc.to_string(),
                duration_ms: 2140,
                script_filename: "/var/www/html/index.php".to_string(),
                trace: vec![
                    "[0x00007f] mysqli_query() /var/www/html/wp-includes/wp-db.php:2056".to_string(),
                    "[0x00007f] WP_Query->get_posts() /var/www/html/wp-includes/class-wp-query.php:3120".to_string(),
                ],
            }],
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_phpmyadmin_session(
        &self,
        tenant_id: Uuid,
        database_id: Uuid,
        database_name: &str,
        allowed_cidr: &str,
        ttl_minutes: u32,
        launch_token_hash: &str,
        token_hint: &str,
        expires_at: &str,
        now_rfc: &str,
    ) -> Result<PhpMyAdminSessionRecord, StoreError> {
        self.ensure_php_ext_tables()?;
        if !valid_cidr(allowed_cidr) {
            return Err(StoreError::Parse("Invalid allowed_cidr".to_string()));
        }
        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO phpmyadmin_sessions (
                id, tenant_id, database_id, database_name, allowed_cidr, ttl_minutes,
                launch_token_hash, token_hint, status, expires_at, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'active', ?9, ?10)",
            params![
                id.to_string(),
                tenant_id.to_string(),
                database_id.to_string(),
                database_name,
                allowed_cidr.trim(),
                ttl_minutes as i64,
                launch_token_hash,
                token_hint,
                expires_at,
                now_rfc,
            ],
        )?;
        self.record_phpmyadmin_audit(
            tenant_id,
            id,
            database_id,
            "created",
            None,
            &format!("Created phpMyAdmin session for {database_name} ({allowed_cidr}, ttl={ttl_minutes}m)"),
            now_rfc,
        )?;
        Ok(self
            .get_phpmyadmin_session(tenant_id, id, now_rfc)?
            .expect("inserted phpmyadmin session"))
    }

    pub fn expire_stale_phpmyadmin_sessions(&self, now_rfc: &str) -> Result<(), StoreError> {
        self.ensure_php_ext_tables()?;
        self.conn.execute(
            "UPDATE phpmyadmin_sessions
             SET status = 'expired'
             WHERE status = 'active' AND expires_at <= ?1",
            params![now_rfc],
        )?;
        Ok(())
    }

    pub fn list_phpmyadmin_sessions(
        &self,
        tenant_id: Uuid,
        now_rfc: &str,
    ) -> Result<Vec<PhpMyAdminSessionRecord>, StoreError> {
        self.expire_stale_phpmyadmin_sessions(now_rfc)?;
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, database_id, database_name, allowed_cidr, ttl_minutes,
                    token_hint, status, expires_at, created_at, revoked_at, consumed_at
             FROM phpmyadmin_sessions
             WHERE tenant_id = ?1
             ORDER BY created_at DESC",
        )?;
        let rows = stmt
            .query_map([tenant_id.to_string()], |r| {
                let id_s: String = r.get(0)?;
                let t_s: String = r.get(1)?;
                let d_s: String = r.get(2)?;
                Ok(PhpMyAdminSessionRecord {
                    id: parse_uuid(&id_s)?,
                    tenant_id: parse_uuid(&t_s)?,
                    database_id: parse_uuid(&d_s)?,
                    database_name: r.get(3)?,
                    allowed_cidr: r.get(4)?,
                    ttl_minutes: r.get::<_, i64>(5)? as u32,
                    token_hint: r.get(6)?,
                    launch_token_redacted: true,
                    status: r.get(7)?,
                    expires_at: r.get(8)?,
                    created_at: r.get(9)?,
                    revoked_at: r.get(10)?,
                    consumed_at: r.get(11)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn get_phpmyadmin_session(
        &self,
        tenant_id: Uuid,
        session_id: Uuid,
        now_rfc: &str,
    ) -> Result<Option<PhpMyAdminSessionRecord>, StoreError> {
        self.expire_stale_phpmyadmin_sessions(now_rfc)?;
        self.conn
            .query_row(
                "SELECT id, tenant_id, database_id, database_name, allowed_cidr, ttl_minutes,
                        token_hint, status, expires_at, created_at, revoked_at, consumed_at
                 FROM phpmyadmin_sessions
                 WHERE tenant_id = ?1 AND id = ?2",
                params![tenant_id.to_string(), session_id.to_string()],
                |r| {
                    let id_s: String = r.get(0)?;
                    let t_s: String = r.get(1)?;
                    let d_s: String = r.get(2)?;
                    Ok(PhpMyAdminSessionRecord {
                        id: parse_uuid(&id_s)?,
                        tenant_id: parse_uuid(&t_s)?,
                        database_id: parse_uuid(&d_s)?,
                        database_name: r.get(3)?,
                        allowed_cidr: r.get(4)?,
                        ttl_minutes: r.get::<_, i64>(5)? as u32,
                        token_hint: r.get(6)?,
                        launch_token_redacted: true,
                        status: r.get(7)?,
                        expires_at: r.get(8)?,
                        created_at: r.get(9)?,
                        revoked_at: r.get(10)?,
                        consumed_at: r.get(11)?,
                    })
                },
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn get_phpmyadmin_session_token_hash(
        &self,
        tenant_id: Uuid,
        session_id: Uuid,
    ) -> Result<Option<String>, StoreError> {
        self.ensure_php_ext_tables()?;
        self.conn
            .query_row(
                "SELECT launch_token_hash FROM phpmyadmin_sessions WHERE tenant_id = ?1 AND id = ?2",
                params![tenant_id.to_string(), session_id.to_string()],
                |r| r.get(0),
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn consume_phpmyadmin_session(
        &self,
        tenant_id: Uuid,
        session_id: Uuid,
        now_rfc: &str,
    ) -> Result<bool, StoreError> {
        self.ensure_php_ext_tables()?;
        let affected = self.conn.execute(
            "UPDATE phpmyadmin_sessions
             SET status = 'consumed', consumed_at = ?1
             WHERE tenant_id = ?2 AND id = ?3 AND status = 'active'",
            params![now_rfc, tenant_id.to_string(), session_id.to_string()],
        )?;
        Ok(affected > 0)
    }

    pub fn revoke_phpmyadmin_session(
        &self,
        tenant_id: Uuid,
        session_id: Uuid,
        now_rfc: &str,
    ) -> Result<Option<PhpMyAdminSessionRecord>, StoreError> {
        self.expire_stale_phpmyadmin_sessions(now_rfc)?;
        let Some(existing) = self.get_phpmyadmin_session(tenant_id, session_id, now_rfc)? else {
            return Ok(None);
        };
        if existing.status == "active" {
            self.conn.execute(
                "UPDATE phpmyadmin_sessions
                 SET status = 'revoked', revoked_at = ?1
                 WHERE tenant_id = ?2 AND id = ?3",
                params![now_rfc, tenant_id.to_string(), session_id.to_string()],
            )?;
            self.record_phpmyadmin_audit(
                tenant_id,
                session_id,
                existing.database_id,
                "revoked",
                None,
                "Revoked phpMyAdmin access session",
                now_rfc,
            )?;
        }
        self.get_phpmyadmin_session(tenant_id, session_id, now_rfc)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_phpmyadmin_audit(
        &self,
        tenant_id: Uuid,
        session_id: Uuid,
        database_id: Uuid,
        action: &str,
        source_ip: Option<&str>,
        detail: &str,
        now_rfc: &str,
    ) -> Result<(), StoreError> {
        self.ensure_php_ext_tables()?;
        self.conn.execute(
            "INSERT INTO phpmyadmin_audit_logs (
                id, tenant_id, session_id, database_id, action, source_ip, detail, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                Uuid::new_v4().to_string(),
                tenant_id.to_string(),
                session_id.to_string(),
                database_id.to_string(),
                action,
                source_ip,
                detail,
                now_rfc,
            ],
        )?;
        Ok(())
    }

    pub fn list_phpmyadmin_audit_logs(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<PhpMyAdminAuditEntry>, StoreError> {
        self.ensure_php_ext_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, session_id, database_id, action, source_ip, detail, created_at
             FROM phpmyadmin_audit_logs
             WHERE tenant_id = ?1
             ORDER BY created_at DESC
             LIMIT 100",
        )?;
        let rows = stmt
            .query_map([tenant_id.to_string()], |r| {
                let id_s: String = r.get(0)?;
                let t_s: String = r.get(1)?;
                let s_s: String = r.get(2)?;
                let d_s: String = r.get(3)?;
                Ok(PhpMyAdminAuditEntry {
                    id: parse_uuid(&id_s)?,
                    tenant_id: parse_uuid(&t_s)?,
                    session_id: parse_uuid(&s_s)?,
                    database_id: parse_uuid(&d_s)?,
                    action: r.get(4)?,
                    source_ip: r.get(5)?,
                    detail: r.get(6)?,
                    created_at: r.get(7)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }
}

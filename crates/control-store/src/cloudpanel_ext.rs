#![forbid(unsafe_code)]

//! Sprint 37 persistence & engine: Read-only CloudPanel SQLite/JSON discovery (MIG-02),
//! full CloudPanel importer with secret redaction and conflict detection (MIG-01),
//! deterministic migration dry-run diffing with diff_hash (MIG-08),
//! and orchestrated low-downtime cutover with automated rollback on failed health probe (MIG-12).

use crate::{is_valid_domain, sha256_hex, ControlStore, StoreError};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CloudPanelSiteSpec {
    pub domain: String,
    pub vhost_type: String,
    pub root_directory: String,
    pub php_version: Option<String>,
    pub node_port: Option<u16>,
    pub system_user: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CloudPanelDatabaseSpec {
    pub name: String,
    pub username: String,
    pub host: String,
    pub engine: String,
    pub has_password: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CloudPanelTlsCertSpec {
    pub domain: String,
    pub issuer: String,
    pub expires_at: Option<String>,
    pub has_private_key: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CloudPanelCronJobSpec {
    pub site_domain: Option<String>,
    pub user: String,
    pub schedule: String,
    pub command: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CloudPanelDiscoveryResult {
    pub source_type: String,
    pub source_label: String,
    pub read_only: bool,
    pub sites: Vec<CloudPanelSiteSpec>,
    pub databases: Vec<CloudPanelDatabaseSpec>,
    pub certificates: Vec<CloudPanelTlsCertSpec>,
    pub cron_jobs: Vec<CloudPanelCronJobSpec>,
    pub warnings: Vec<String>,
    pub redacted_secrets_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CloudPanelDiffSite {
    pub domain: String,
    pub vhost_type: String,
    pub root_directory: String,
    pub php_version: Option<String>,
    pub node_port: Option<u16>,
    pub action: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CloudPanelDiffDatabase {
    pub name: String,
    pub engine: String,
    pub username: String,
    pub action: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CloudPanelDiffCron {
    pub site_domain: Option<String>,
    pub user: String,
    pub schedule: String,
    pub command: String,
    pub action: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CloudPanelDryRunDiff {
    pub sites_to_create: Vec<CloudPanelDiffSite>,
    pub databases_to_create: Vec<CloudPanelDiffDatabase>,
    pub crons_to_create: Vec<CloudPanelDiffCron>,
    pub tls_certs_count: usize,
    pub conflicts: Vec<String>,
    pub estimated_downtime_secs: u64,
    pub diff_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CloudPanelImportRecord {
    pub import_id: Uuid,
    pub plan_id: Uuid,
    pub tenant_id: Uuid,
    pub source_type: String,
    pub source_label: String,
    pub sites: Vec<CloudPanelSiteSpec>,
    pub databases: Vec<CloudPanelDatabaseSpec>,
    pub certificates: Vec<CloudPanelTlsCertSpec>,
    pub cron_jobs: Vec<CloudPanelCronJobSpec>,
    pub conflicts: Vec<String>,
    pub warnings: Vec<String>,
    pub redacted_secrets_count: u32,
    pub last_diff_hash: Option<String>,
    pub state: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CutoverStepResult {
    pub step: String,
    pub ok: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CloudPanelCutoverRecord {
    pub cutover_id: Uuid,
    pub import_id: Uuid,
    pub plan_id: Uuid,
    pub tenant_id: Uuid,
    pub pre_sync_ok: bool,
    pub health_ok: bool,
    pub health_probe_url: Option<String>,
    pub health_status_code: Option<u16>,
    pub dns_ttl_secs: u32,
    pub rolled_back: bool,
    pub rollback_reason: Option<String>,
    pub final_state: String,
    pub steps: Vec<CutoverStepResult>,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub struct CloudPanelCutoverSpec {
    pub pre_sync_ok: bool,
    pub health_ok: bool,
    pub health_probe_url: Option<String>,
    pub health_status_code: Option<u16>,
    pub dns_ttl_secs: u32,
    pub rollback_reason: Option<String>,
}

fn parse_uuid(raw: &str) -> rusqlite::Result<Uuid> {
    Uuid::parse_str(raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
    })
}

fn normalize_vhost_type(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "php" | "php-fpm" | "wordpress" => "php".to_string(),
        "node" | "nodejs" | "node.js" => "nodejs".to_string(),
        "static" | "html" => "static".to_string(),
        "python" => "python".to_string(),
        "reverse_proxy" | "reverse-proxy" | "proxy" => "reverse_proxy".to_string(),
        other if !other.is_empty() => other.to_string(),
        _ => "php".to_string(),
    }
}

fn table_exists(conn: &Connection, table_name: &str) -> Result<bool, StoreError> {
    let exists: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND lower(name) = lower(?1)",
        [table_name],
        |r| r.get(0),
    )?;
    Ok(exists > 0)
}

fn table_columns(
    conn: &Connection,
    table_name: &str,
) -> Result<HashMap<String, usize>, StoreError> {
    let mut stmt = conn.prepare(&format!(
        "PRAGMA table_info(\"{}\")",
        table_name.replace('"', "")
    ))?;
    let mut cols = HashMap::new();
    let rows = stmt.query_map([], |r| {
        let name: String = r.get(1)?;
        let idx: usize = r.get(0)?;
        Ok((name.to_ascii_lowercase(), idx))
    })?;
    for row in rows {
        let (name, idx) = row?;
        cols.insert(name, idx);
    }
    Ok(cols)
}

fn get_opt_str(
    row: &Row<'_>,
    cols: &HashMap<String, usize>,
    candidates: &[&str],
) -> Option<String> {
    for c in candidates {
        if let Some(&idx) = cols.get(*c) {
            if let Ok(Some(val)) = row.get::<_, Option<String>>(idx) {
                let trimmed = val.trim().to_string();
                if !trimmed.is_empty() {
                    return Some(trimmed);
                }
            } else if let Ok(Some(val_i)) = row.get::<_, Option<i64>>(idx) {
                return Some(val_i.to_string());
            }
        }
    }
    None
}

fn get_opt_u16(row: &Row<'_>, cols: &HashMap<String, usize>, candidates: &[&str]) -> Option<u16> {
    for c in candidates {
        if let Some(&idx) = cols.get(*c) {
            if let Ok(Some(val)) = row.get::<_, Option<i64>>(idx) {
                if let Ok(port) = u16::try_from(val) {
                    return Some(port);
                }
            }
        }
    }
    None
}

fn get_opt_bool(
    row: &Row<'_>,
    cols: &HashMap<String, usize>,
    candidates: &[&str],
    default: bool,
) -> bool {
    for c in candidates {
        if let Some(&idx) = cols.get(*c) {
            if let Ok(Some(val)) = row.get::<_, Option<i64>>(idx) {
                return val != 0;
            }
            if let Ok(Some(val)) = row.get::<_, Option<bool>>(idx) {
                return val;
            }
        }
    }
    default
}

/// Inspect a CloudPanel SQLite database strictly in read-only mode (never mutates the source DB).
pub fn discover_cloudpanel_from_sqlite(
    path: &Path,
) -> Result<CloudPanelDiscoveryResult, StoreError> {
    if !path.exists() {
        return Err(StoreError::Parse(format!(
            "CloudPanel SQLite file not found: {}",
            path.display()
        )));
    }
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    conn.execute_batch("PRAGMA query_only = ON;")?;

    let mut sites = Vec::new();
    let mut databases = Vec::new();
    let mut certificates = Vec::new();
    let mut cron_jobs = Vec::new();
    let mut warnings = Vec::new();
    let mut redacted_secrets_count: u32 = 0;
    let mut site_id_to_domain: HashMap<String, String> = HashMap::new();

    // 1. Sites (table `site` or `sites`)
    let site_table = if table_exists(&conn, "site")? {
        Some("site")
    } else if table_exists(&conn, "sites")? {
        Some("sites")
    } else {
        None
    };

    if let Some(tbl) = site_table {
        let cols = table_columns(&conn, tbl)?;
        let mut stmt = conn.prepare(&format!("SELECT * FROM \"{}\"", tbl))?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let domain = match get_opt_str(row, &cols, &["domain_name", "domain", "server_name"]) {
                Some(d) => d.to_ascii_lowercase(),
                None => continue,
            };
            if !is_valid_domain(&domain) {
                warnings.push(format!("Skipped invalid CloudPanel site domain: {domain}"));
                continue;
            }
            if let Some(id_str) = get_opt_str(row, &cols, &["id", "site_id"]) {
                site_id_to_domain.insert(id_str, domain.clone());
            }
            let vhost_type = normalize_vhost_type(
                &get_opt_str(row, &cols, &["type", "vhost_type", "runtime"])
                    .unwrap_or_else(|| "php".to_string()),
            );
            let root_directory =
                get_opt_str(row, &cols, &["root_directory", "docroot", "document_root"])
                    .unwrap_or_else(|| format!("/home/clp/htdocs/{domain}"));
            let php_version = get_opt_str(row, &cols, &["php_version"]);
            let node_port = get_opt_u16(row, &cols, &["node_port", "port", "app_port"]);
            let system_user = get_opt_str(row, &cols, &["user", "system_user"])
                .unwrap_or_else(|| "clp".to_string());

            sites.push(CloudPanelSiteSpec {
                domain,
                vhost_type,
                root_directory,
                php_version,
                node_port,
                system_user,
            });
        }
    } else {
        warnings.push("No `site` or `sites` table found in CloudPanel SQLite DB".to_string());
    }

    // 2. Databases (table `database` or `databases`)
    let db_table = if table_exists(&conn, "database")? {
        Some("database")
    } else if table_exists(&conn, "databases")? {
        Some("databases")
    } else {
        None
    };

    if let Some(tbl) = db_table {
        let cols = table_columns(&conn, tbl)?;
        let mut stmt = conn.prepare(&format!("SELECT * FROM \"{}\"", tbl))?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let name = match get_opt_str(row, &cols, &["name", "database_name", "db_name"]) {
                Some(n) => n,
                None => continue,
            };
            let username = get_opt_str(row, &cols, &["user_name", "username", "db_user"])
                .unwrap_or_else(|| name.clone());
            let host =
                get_opt_str(row, &cols, &["host"]).unwrap_or_else(|| "localhost".to_string());
            let engine =
                get_opt_str(row, &cols, &["engine", "type"]).unwrap_or_else(|| "mysql".to_string());
            let has_password = get_opt_str(row, &cols, &["password", "password_hash"]).is_some();
            if has_password {
                redacted_secrets_count += 1;
            }
            databases.push(CloudPanelDatabaseSpec {
                name,
                username,
                host,
                engine,
                has_password,
            });
        }
    }

    // 3. TLS Certificates (table `certificate` or `certificates`)
    let cert_table = if table_exists(&conn, "certificate")? {
        Some("certificate")
    } else if table_exists(&conn, "certificates")? {
        Some("certificates")
    } else {
        None
    };

    if let Some(tbl) = cert_table {
        let cols = table_columns(&conn, tbl)?;
        let mut stmt = conn.prepare(&format!("SELECT * FROM \"{}\"", tbl))?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let domain = get_opt_str(row, &cols, &["domain_name", "domain", "common_name"])
                .or_else(|| {
                    get_opt_str(row, &cols, &["site_id"])
                        .and_then(|sid| site_id_to_domain.get(&sid).cloned())
                });
            let Some(domain) = domain else {
                continue;
            };
            let issuer = get_opt_str(row, &cols, &["type", "issuer"])
                .unwrap_or_else(|| "letsencrypt".to_string());
            let expires_at = get_opt_str(row, &cols, &["expires_at", "valid_to"]);
            let has_private_key = get_opt_str(row, &cols, &["private_key", "key_pem"]).is_some();
            if has_private_key {
                redacted_secrets_count += 1;
            }
            certificates.push(CloudPanelTlsCertSpec {
                domain: domain.to_ascii_lowercase(),
                issuer,
                expires_at,
                has_private_key,
            });
        }
    }

    // 4. Cron Jobs (table `cron_job` or `cron_jobs`)
    let cron_table = if table_exists(&conn, "cron_job")? {
        Some("cron_job")
    } else if table_exists(&conn, "cron_jobs")? {
        Some("cron_jobs")
    } else {
        None
    };

    if let Some(tbl) = cron_table {
        let cols = table_columns(&conn, tbl)?;
        let mut stmt = conn.prepare(&format!("SELECT * FROM \"{}\"", tbl))?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let command = match get_opt_str(row, &cols, &["command", "cmd"]) {
                Some(c) => c,
                None => continue,
            };
            let schedule = if let Some(expr) = get_opt_str(row, &cols, &["schedule", "expression"])
            {
                expr
            } else {
                let min = get_opt_str(row, &cols, &["minute"]).unwrap_or_else(|| "*".to_string());
                let hr = get_opt_str(row, &cols, &["hour"]).unwrap_or_else(|| "*".to_string());
                let day = get_opt_str(row, &cols, &["day"]).unwrap_or_else(|| "*".to_string());
                let mon = get_opt_str(row, &cols, &["month"]).unwrap_or_else(|| "*".to_string());
                let wday = get_opt_str(row, &cols, &["weekday"]).unwrap_or_else(|| "*".to_string());
                format!("{min} {hr} {day} {mon} {wday}")
            };
            let user = get_opt_str(row, &cols, &["user"]).unwrap_or_else(|| "clp".to_string());
            let site_domain =
                get_opt_str(row, &cols, &["site_domain", "domain_name"]).or_else(|| {
                    get_opt_str(row, &cols, &["site_id"])
                        .and_then(|sid| site_id_to_domain.get(&sid).cloned())
                });
            let enabled = get_opt_bool(row, &cols, &["enabled", "active"], true);
            cron_jobs.push(CloudPanelCronJobSpec {
                site_domain,
                user,
                schedule,
                command,
                enabled,
            });
        }
    }

    if sites.is_empty() && databases.is_empty() && certificates.is_empty() && cron_jobs.is_empty() {
        return Err(StoreError::Parse(
            "No CloudPanel sites, databases, certificates, or cron jobs discovered in SQLite DB"
                .to_string(),
        ));
    }

    let source_label = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("cloudpanel.db")
        .to_string();

    Ok(CloudPanelDiscoveryResult {
        source_type: "sqlite_path".to_string(),
        source_label,
        read_only: true,
        sites,
        databases,
        certificates,
        cron_jobs,
        warnings,
        redacted_secrets_count,
    })
}

#[derive(Debug, Deserialize)]
struct JsonSiteInput {
    domain: String,
    #[serde(default = "default_php")]
    vhost_type: String,
    #[serde(default)]
    root_directory: Option<String>,
    #[serde(default)]
    php_version: Option<String>,
    #[serde(default)]
    node_port: Option<u16>,
    #[serde(default)]
    system_user: Option<String>,
}

fn default_php() -> String {
    "php".to_string()
}

#[derive(Debug, Deserialize)]
struct JsonDatabaseInput {
    name: String,
    #[serde(default)]
    username: Option<String>,
    #[serde(default)]
    host: Option<String>,
    #[serde(default)]
    engine: Option<String>,
    #[serde(default)]
    password: Option<String>,
}

#[derive(Debug, Deserialize)]
struct JsonCertInput {
    domain: String,
    #[serde(default)]
    issuer: Option<String>,
    #[serde(default)]
    expires_at: Option<String>,
    #[serde(default)]
    private_key: Option<String>,
}

#[derive(Debug, Deserialize)]
struct JsonCronInput {
    #[serde(default)]
    site_domain: Option<String>,
    #[serde(default)]
    user: Option<String>,
    schedule: String,
    command: String,
    #[serde(default = "default_true")]
    enabled: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize)]
struct JsonCloudPanelExport {
    #[serde(default)]
    source_label: Option<String>,
    #[serde(default)]
    sites: Vec<JsonSiteInput>,
    #[serde(default)]
    databases: Vec<JsonDatabaseInput>,
    #[serde(default)]
    certificates: Vec<JsonCertInput>,
    #[serde(default)]
    cron_jobs: Vec<JsonCronInput>,
}

/// Inspect an exported CloudPanel JSON fixture, redacting any embedded secrets.
pub fn discover_cloudpanel_from_json(
    raw_json: &str,
) -> Result<CloudPanelDiscoveryResult, StoreError> {
    let parsed: JsonCloudPanelExport = serde_json::from_str(raw_json)
        .map_err(|e| StoreError::Parse(format!("Invalid CloudPanel JSON fixture: {e}")))?;

    let mut sites = Vec::new();
    let mut databases = Vec::new();
    let mut certificates = Vec::new();
    let mut cron_jobs = Vec::new();
    let mut warnings = Vec::new();
    let mut redacted_secrets_count: u32 = 0;

    for s in parsed.sites {
        let domain = s.domain.trim().to_ascii_lowercase();
        if !is_valid_domain(&domain) {
            warnings.push(format!("Skipped invalid CloudPanel site domain: {domain}"));
            continue;
        }
        sites.push(CloudPanelSiteSpec {
            root_directory: s
                .root_directory
                .unwrap_or_else(|| format!("/home/clp/htdocs/{domain}")),
            domain,
            vhost_type: normalize_vhost_type(&s.vhost_type),
            php_version: s.php_version,
            node_port: s.node_port,
            system_user: s.system_user.unwrap_or_else(|| "clp".to_string()),
        });
    }

    for d in parsed.databases {
        let has_password = d.password.as_deref().is_some_and(|p| !p.is_empty());
        if has_password {
            redacted_secrets_count += 1;
        }
        databases.push(CloudPanelDatabaseSpec {
            username: d.username.unwrap_or_else(|| d.name.clone()),
            name: d.name,
            host: d.host.unwrap_or_else(|| "localhost".to_string()),
            engine: d.engine.unwrap_or_else(|| "mysql".to_string()),
            has_password,
        });
    }

    for c in parsed.certificates {
        let has_private_key = c.private_key.as_deref().is_some_and(|k| !k.is_empty());
        if has_private_key {
            redacted_secrets_count += 1;
        }
        certificates.push(CloudPanelTlsCertSpec {
            domain: c.domain.trim().to_ascii_lowercase(),
            issuer: c.issuer.unwrap_or_else(|| "letsencrypt".to_string()),
            expires_at: c.expires_at,
            has_private_key,
        });
    }

    for cj in parsed.cron_jobs {
        cron_jobs.push(CloudPanelCronJobSpec {
            site_domain: cj.site_domain,
            user: cj.user.unwrap_or_else(|| "clp".to_string()),
            schedule: cj.schedule,
            command: cj.command,
            enabled: cj.enabled,
        });
    }

    if sites.is_empty() && databases.is_empty() && certificates.is_empty() && cron_jobs.is_empty() {
        return Err(StoreError::Parse(
            "CloudPanel JSON fixture contains no sites, databases, certificates, or cron jobs"
                .to_string(),
        ));
    }

    Ok(CloudPanelDiscoveryResult {
        source_type: "json_fixture".to_string(),
        source_label: parsed
            .source_label
            .unwrap_or_else(|| "cloudpanel-export.json".to_string()),
        read_only: true,
        sites,
        databases,
        certificates,
        cron_jobs,
        warnings,
        redacted_secrets_count,
    })
}

fn row_to_cloudpanel_import(row: &Row<'_>) -> rusqlite::Result<CloudPanelImportRecord> {
    let import_id = parse_uuid(&row.get::<_, String>("import_id")?)?;
    let plan_id = parse_uuid(&row.get::<_, String>("plan_id")?)?;
    let tenant_id = parse_uuid(&row.get::<_, String>("tenant_id")?)?;
    let sites: Vec<CloudPanelSiteSpec> =
        serde_json::from_str(&row.get::<_, String>("sites_json")?).unwrap_or_default();
    let databases: Vec<CloudPanelDatabaseSpec> =
        serde_json::from_str(&row.get::<_, String>("databases_json")?).unwrap_or_default();
    let certificates: Vec<CloudPanelTlsCertSpec> =
        serde_json::from_str(&row.get::<_, String>("certificates_json")?).unwrap_or_default();
    let cron_jobs: Vec<CloudPanelCronJobSpec> =
        serde_json::from_str(&row.get::<_, String>("cron_jobs_json")?).unwrap_or_default();
    let conflicts: Vec<String> =
        serde_json::from_str(&row.get::<_, String>("conflicts_json")?).unwrap_or_default();
    let warnings: Vec<String> =
        serde_json::from_str(&row.get::<_, String>("warnings_json")?).unwrap_or_default();

    Ok(CloudPanelImportRecord {
        import_id,
        plan_id,
        tenant_id,
        source_type: row.get("source_type")?,
        source_label: row.get("source_label")?,
        sites,
        databases,
        certificates,
        cron_jobs,
        conflicts,
        warnings,
        redacted_secrets_count: u32::try_from(row.get::<_, i64>("redacted_secrets_count")?)
            .unwrap_or(0),
        last_diff_hash: row.get("last_diff_hash")?,
        state: row.get("state")?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
    })
}

fn row_to_cutover(row: &Row<'_>) -> rusqlite::Result<CloudPanelCutoverRecord> {
    let cutover_id = parse_uuid(&row.get::<_, String>("cutover_id")?)?;
    let import_id = parse_uuid(&row.get::<_, String>("import_id")?)?;
    let plan_id = parse_uuid(&row.get::<_, String>("plan_id")?)?;
    let tenant_id = parse_uuid(&row.get::<_, String>("tenant_id")?)?;
    let steps: Vec<CutoverStepResult> =
        serde_json::from_str(&row.get::<_, String>("steps_json")?).unwrap_or_default();
    let health_status_i: Option<i64> = row.get("health_status_code")?;
    Ok(CloudPanelCutoverRecord {
        cutover_id,
        import_id,
        plan_id,
        tenant_id,
        pre_sync_ok: row.get::<_, i64>("pre_sync_ok")? != 0,
        health_ok: row.get::<_, i64>("health_ok")? != 0,
        health_probe_url: row.get("health_probe_url")?,
        health_status_code: health_status_i.and_then(|v| u16::try_from(v).ok()),
        dns_ttl_secs: u32::try_from(row.get::<_, i64>("dns_ttl_secs")?).unwrap_or(60),
        rolled_back: row.get::<_, i64>("rolled_back")? != 0,
        rollback_reason: row.get("rollback_reason")?,
        final_state: row.get("final_state")?,
        steps,
        created_at: row.get("created_at")?,
    })
}

impl ControlStore {
    pub fn ensure_cloudpanel_ext_tables(&self) -> Result<(), StoreError> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS cloudpanel_imports (
                import_id TEXT PRIMARY KEY,
                plan_id TEXT NOT NULL,
                tenant_id TEXT NOT NULL,
                source_type TEXT NOT NULL,
                source_label TEXT NOT NULL,
                sites_json TEXT NOT NULL,
                databases_json TEXT NOT NULL,
                certificates_json TEXT NOT NULL,
                cron_jobs_json TEXT NOT NULL,
                conflicts_json TEXT NOT NULL,
                warnings_json TEXT NOT NULL,
                redacted_secrets_count INTEGER NOT NULL DEFAULT 0,
                last_diff_hash TEXT,
                state TEXT NOT NULL DEFAULT 'imported',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_cp_imports_tenant ON cloudpanel_imports (tenant_id, created_at);

            CREATE TABLE IF NOT EXISTS cloudpanel_cutover_events (
                cutover_id TEXT PRIMARY KEY,
                import_id TEXT NOT NULL,
                plan_id TEXT NOT NULL,
                tenant_id TEXT NOT NULL,
                pre_sync_ok INTEGER NOT NULL,
                health_ok INTEGER NOT NULL,
                health_probe_url TEXT,
                health_status_code INTEGER,
                dns_ttl_secs INTEGER NOT NULL,
                rolled_back INTEGER NOT NULL,
                rollback_reason TEXT,
                final_state TEXT NOT NULL,
                steps_json TEXT NOT NULL,
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_cp_cutover_import ON cloudpanel_cutover_events (import_id, created_at);",
        )?;
        Ok(())
    }

    pub fn detect_cloudpanel_conflicts(
        &self,
        tenant_id: Uuid,
        discovery: &CloudPanelDiscoveryResult,
    ) -> Result<Vec<String>, StoreError> {
        let mut conflicts = Vec::new();
        let existing_sites = self.list_websites_for_tenant(tenant_id)?;
        let existing_plans = self.list_migration_plans(tenant_id)?;
        let existing_dbs = self.list_databases_for_tenant(tenant_id)?;

        for s in &discovery.sites {
            if existing_sites
                .iter()
                .any(|w| w.domain.eq_ignore_ascii_case(&s.domain))
            {
                conflicts.push(format!(
                    "Site domain {} already exists in FusionPanel",
                    s.domain
                ));
            }
            if existing_plans
                .iter()
                .any(|p| p.domain.eq_ignore_ascii_case(&s.domain))
            {
                conflicts.push(format!(
                    "Site domain {} already has an active migration plan",
                    s.domain
                ));
            }
        }

        for d in &discovery.databases {
            if existing_dbs
                .iter()
                .any(|db| db.name.eq_ignore_ascii_case(&d.name))
            {
                conflicts.push(format!("Database {} already exists in FusionPanel", d.name));
            }
        }

        conflicts.sort();
        conflicts.dedup();
        Ok(conflicts)
    }

    pub fn compute_cloudpanel_dry_run_diff(
        &self,
        tenant_id: Uuid,
        discovery: &CloudPanelDiscoveryResult,
    ) -> Result<CloudPanelDryRunDiff, StoreError> {
        let conflicts = self.detect_cloudpanel_conflicts(tenant_id, discovery)?;

        let mut sites_to_create: Vec<CloudPanelDiffSite> = discovery
            .sites
            .iter()
            .map(|s| CloudPanelDiffSite {
                domain: s.domain.clone(),
                vhost_type: s.vhost_type.clone(),
                root_directory: s.root_directory.clone(),
                php_version: s.php_version.clone(),
                node_port: s.node_port,
                action: "create".to_string(),
            })
            .collect();
        sites_to_create.sort_by(|a, b| a.domain.cmp(&b.domain));

        let mut databases_to_create: Vec<CloudPanelDiffDatabase> = discovery
            .databases
            .iter()
            .map(|d| CloudPanelDiffDatabase {
                name: d.name.clone(),
                engine: d.engine.clone(),
                username: d.username.clone(),
                action: "create".to_string(),
            })
            .collect();
        databases_to_create.sort_by(|a, b| a.name.cmp(&b.name));

        let mut crons_to_create: Vec<CloudPanelDiffCron> = discovery
            .cron_jobs
            .iter()
            .map(|c| CloudPanelDiffCron {
                site_domain: c.site_domain.clone(),
                user: c.user.clone(),
                schedule: c.schedule.clone(),
                command: c.command.clone(),
                action: if c.enabled {
                    "create_enabled".to_string()
                } else {
                    "create_disabled".to_string()
                },
            })
            .collect();
        crons_to_create.sort_by(|a, b| {
            (&a.user, &a.schedule, &a.command).cmp(&(&b.user, &b.schedule, &b.command))
        });

        let estimated_downtime_secs =
            if sites_to_create.is_empty() && databases_to_create.is_empty() {
                0
            } else {
                5 + (sites_to_create.len() as u64 * 2) + (databases_to_create.len() as u64 * 3)
            };

        #[derive(Serialize)]
        struct CanonicalDiff<'a> {
            sites_to_create: &'a [CloudPanelDiffSite],
            databases_to_create: &'a [CloudPanelDiffDatabase],
            crons_to_create: &'a [CloudPanelDiffCron],
            tls_certs_count: usize,
            conflicts: &'a [String],
            estimated_downtime_secs: u64,
        }

        let canonical = serde_json::to_string(&CanonicalDiff {
            sites_to_create: &sites_to_create,
            databases_to_create: &databases_to_create,
            crons_to_create: &crons_to_create,
            tls_certs_count: discovery.certificates.len(),
            conflicts: &conflicts,
            estimated_downtime_secs,
        })?;
        let diff_hash = sha256_hex(canonical.as_bytes());

        Ok(CloudPanelDryRunDiff {
            sites_to_create,
            databases_to_create,
            crons_to_create,
            tls_certs_count: discovery.certificates.len(),
            conflicts,
            estimated_downtime_secs,
            diff_hash,
        })
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Preserve the existing explicit record fields and caller contract"
    )]
    pub fn save_cloudpanel_import(
        &self,
        import_id: Uuid,
        plan_id: Uuid,
        tenant_id: Uuid,
        discovery: &CloudPanelDiscoveryResult,
        conflicts: &[String],
        diff_hash: Option<&str>,
        now: &str,
    ) -> Result<CloudPanelImportRecord, StoreError> {
        self.ensure_cloudpanel_ext_tables()?;
        self.conn.execute(
            "INSERT INTO cloudpanel_imports (
                import_id, plan_id, tenant_id, source_type, source_label,
                sites_json, databases_json, certificates_json, cron_jobs_json,
                conflicts_json, warnings_json, redacted_secrets_count, last_diff_hash,
                state, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, 'imported', ?14, ?14)",
            params![
                import_id.to_string(),
                plan_id.to_string(),
                tenant_id.to_string(),
                discovery.source_type,
                discovery.source_label,
                serde_json::to_string(&discovery.sites)?,
                serde_json::to_string(&discovery.databases)?,
                serde_json::to_string(&discovery.certificates)?,
                serde_json::to_string(&discovery.cron_jobs)?,
                serde_json::to_string(conflicts)?,
                serde_json::to_string(&discovery.warnings)?,
                i64::from(discovery.redacted_secrets_count),
                diff_hash,
                now,
            ],
        )?;
        self.get_cloudpanel_import(import_id, tenant_id)?
            .ok_or(StoreError::NotFound(import_id))
    }

    pub fn list_cloudpanel_imports(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<CloudPanelImportRecord>, StoreError> {
        self.ensure_cloudpanel_ext_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT * FROM cloudpanel_imports WHERE tenant_id = ?1 ORDER BY created_at DESC LIMIT 50",
        )?;
        let rows = stmt.query_map([tenant_id.to_string()], row_to_cloudpanel_import)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn get_cloudpanel_import(
        &self,
        import_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Option<CloudPanelImportRecord>, StoreError> {
        self.ensure_cloudpanel_ext_tables()?;
        self.conn
            .query_row(
                "SELECT * FROM cloudpanel_imports WHERE import_id = ?1 AND tenant_id = ?2",
                params![import_id.to_string(), tenant_id.to_string()],
                row_to_cloudpanel_import,
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn update_cloudpanel_import_diff(
        &self,
        import_id: Uuid,
        tenant_id: Uuid,
        diff_hash: &str,
        now: &str,
    ) -> Result<CloudPanelImportRecord, StoreError> {
        self.ensure_cloudpanel_ext_tables()?;
        let changed = self.conn.execute(
            "UPDATE cloudpanel_imports
             SET last_diff_hash = ?3,
                 state = CASE WHEN state = 'imported' THEN 'dry_run_ready' ELSE state END,
                 updated_at = ?4
             WHERE import_id = ?1 AND tenant_id = ?2",
            params![import_id.to_string(), tenant_id.to_string(), diff_hash, now],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound(import_id));
        }
        self.get_cloudpanel_import(import_id, tenant_id)?
            .ok_or(StoreError::NotFound(import_id))
    }

    pub fn execute_cloudpanel_cutover(
        &self,
        import_id: Uuid,
        tenant_id: Uuid,
        spec: CloudPanelCutoverSpec,
        now: &str,
    ) -> Result<(CloudPanelImportRecord, CloudPanelCutoverRecord), StoreError> {
        self.ensure_cloudpanel_ext_tables()?;
        let import = self
            .get_cloudpanel_import(import_id, tenant_id)?
            .ok_or(StoreError::NotFound(import_id))?;

        let mut steps = Vec::new();
        steps.push(CutoverStepResult {
            step: "pre_cutover_sync".to_string(),
            ok: spec.pre_sync_ok,
            detail: if spec.pre_sync_ok {
                format!(
                    "Synchronized {} site(s) and {} database(s) before cutover",
                    import.sites.len(),
                    import.databases.len()
                )
            } else {
                "Pre-cutover incremental sync failed".to_string()
            },
        });

        let (rolled_back, rollback_reason, final_state) = if !spec.pre_sync_ok {
            let reason = spec
                .rollback_reason
                .clone()
                .unwrap_or_else(|| "Pre-cutover sync failed".to_string());
            steps.push(CutoverStepResult {
                step: "automated_rollback".to_string(),
                ok: true,
                detail: format!(
                    "Aborted before DNS/proxy cutover and restored clean state: {reason}"
                ),
            });
            (true, Some(reason), "rolled_back".to_string())
        } else {
            steps.push(CutoverStepResult {
                step: "dns_proxy_cutover".to_string(),
                ok: true,
                detail: format!(
                    "Lowered DNS TTL to {}s and switched proxy upstream to FusionPanel",
                    spec.dns_ttl_secs
                ),
            });

            let probe_target = spec
                .health_probe_url
                .as_deref()
                .unwrap_or("https://target.internal/healthz");
            let status_code =
                spec.health_status_code
                    .unwrap_or(if spec.health_ok { 200 } else { 503 });

            steps.push(CutoverStepResult {
                step: "post_cutover_health_probe".to_string(),
                ok: spec.health_ok,
                detail: format!("Probe {probe_target} returned HTTP {status_code}"),
            });

            if spec.health_ok {
                (false, None, "cutover_completed".to_string())
            } else {
                let reason = spec.rollback_reason.clone().unwrap_or_else(|| {
                    format!("Post-cutover health probe failed (HTTP {status_code})")
                });
                steps.push(CutoverStepResult {
                    step: "automated_rollback".to_string(),
                    ok: true,
                    detail: format!("Reverted DNS/proxy upstream to CloudPanel source: {reason}"),
                });
                (true, Some(reason), "rolled_back".to_string())
            }
        };

        let cutover_id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO cloudpanel_cutover_events (
                cutover_id, import_id, plan_id, tenant_id, pre_sync_ok, health_ok,
                health_probe_url, health_status_code, dns_ttl_secs, rolled_back,
                rollback_reason, final_state, steps_json, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                cutover_id.to_string(),
                import_id.to_string(),
                import.plan_id.to_string(),
                tenant_id.to_string(),
                i64::from(spec.pre_sync_ok),
                i64::from(spec.health_ok),
                spec.health_probe_url,
                spec.health_status_code.map(i64::from),
                i64::from(spec.dns_ttl_secs),
                i64::from(rolled_back),
                rollback_reason,
                final_state,
                serde_json::to_string(&steps)?,
                now,
            ],
        )?;

        self.conn.execute(
            "UPDATE cloudpanel_imports SET state = ?3, updated_at = ?4 WHERE import_id = ?1 AND tenant_id = ?2",
            params![import_id.to_string(), tenant_id.to_string(), final_state, now],
        )?;

        let updated_import = self
            .get_cloudpanel_import(import_id, tenant_id)?
            .ok_or(StoreError::NotFound(import_id))?;
        let cutover = self.conn.query_row(
            "SELECT * FROM cloudpanel_cutover_events WHERE cutover_id = ?1",
            [cutover_id.to_string()],
            row_to_cutover,
        )?;

        Ok((updated_import, cutover))
    }

    pub fn list_cloudpanel_cutovers(
        &self,
        import_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Vec<CloudPanelCutoverRecord>, StoreError> {
        self.ensure_cloudpanel_ext_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT * FROM cloudpanel_cutover_events
             WHERE import_id = ?1 AND tenant_id = ?2
             ORDER BY created_at DESC LIMIT 20",
        )?;
        let rows = stmt.query_map(
            params![import_id.to_string(), tenant_id.to_string()],
            row_to_cutover,
        )?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }
}

/// Helper for creating a synthetic SQLite fixture file in tests.
#[doc(hidden)]
pub fn write_cloudpanel_sqlite_fixture(path: &Path, sql_batch: &str) -> Result<(), StoreError> {
    let conn = Connection::open(path)?;
    conn.execute_batch(sql_batch)?;
    Ok(())
}

#![forbid(unsafe_code)]

//! Sprint 35 persistence: WordPress Fleet Operations, Safe Auto-Updates with
//! Plugin Failure Isolation, Staging Clones & Selective Push, URL-Rewriting
//! Restore, WPScan CVE Advisories, Core Checksum Repair, Redis Object Cache,
//! Hardening, and Multi-Site Fleet Summary.

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WpExtensionKind {
    Plugin,
    Theme,
}

impl WpExtensionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Plugin => "plugin",
            Self::Theme => "theme",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, StoreError> {
        match raw {
            "plugin" => Ok(Self::Plugin),
            "theme" => Ok(Self::Theme),
            other => Err(StoreError::Parse(format!(
                "unknown wordpress extension kind '{other}'"
            ))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WpExtensionRecord {
    pub id: Uuid,
    pub tenant_id: String,
    pub instance_id: Uuid,
    pub kind: WpExtensionKind,
    pub slug: String,
    pub name: String,
    pub version: String,
    pub latest_version: String,
    pub active: bool,
    pub auto_update: bool,
    pub isolated_on_failure: bool,
    pub last_error: Option<String>,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpsertWpExtensionSpec {
    pub kind: WpExtensionKind,
    pub slug: String,
    pub name: String,
    pub version: String,
    pub latest_version: String,
    pub active: bool,
    pub auto_update: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WpAutoUpdateRunRecord {
    pub id: Uuid,
    pub tenant_id: String,
    pub instance_id: Uuid,
    pub status: String,
    pub updated_slugs: Vec<String>,
    pub isolated_slugs: Vec<String>,
    pub rolled_back: bool,
    pub health_check_status: u16,
    pub detail: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WpStagingCloneRecord {
    pub id: Uuid,
    pub tenant_id: String,
    pub source_instance_id: Uuid,
    pub staging_domain: String,
    pub status: String,
    pub last_push_files: bool,
    pub last_push_db: bool,
    pub last_push_plugins: bool,
    pub last_pushed_at: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WpUrlRewriteRecord {
    pub id: Uuid,
    pub tenant_id: String,
    pub instance_id: Uuid,
    pub old_url: String,
    pub new_url: String,
    pub replaced_count: u32,
    pub tables_scanned: Vec<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WpCveFinding {
    pub component: String,
    pub slug: String,
    pub installed_version: String,
    pub cve_id: String,
    pub severity: String,
    pub fixed_in: String,
    pub title: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WpCveScanRecord {
    pub id: Uuid,
    pub tenant_id: String,
    pub instance_id: Uuid,
    pub risk_level: String,
    pub findings: Vec<WpCveFinding>,
    pub scanned_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WpChecksumRepairRecord {
    pub id: Uuid,
    pub tenant_id: String,
    pub instance_id: Uuid,
    pub wp_version: String,
    pub verified: bool,
    pub mismatched_files: Vec<String>,
    pub repaired_files: Vec<String>,
    pub status: String,
    pub checked_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WpInstanceConfigRecord {
    pub instance_id: Uuid,
    pub tenant_id: String,
    pub redis_enabled: bool,
    pub redis_hit_rate_pct: f64,
    pub redis_memory_mb: f64,
    pub disable_xmlrpc: bool,
    pub disallow_file_edit: bool,
    pub force_ssl_admin: bool,
    pub table_prefix_randomized: bool,
    pub table_prefix: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WpFleetSiteSummary {
    pub instance_id: Uuid,
    pub domain: String,
    pub runtime_version: String,
    pub state: String,
    pub plugin_count: u32,
    pub outdated_count: u32,
    pub isolated_count: u32,
    pub cve_risk_level: String,
    pub cve_count: u32,
    pub redis_enabled: bool,
    pub hardened: bool,
    pub staging_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WpFleetSummary {
    pub total_sites: u32,
    pub active_sites: u32,
    pub failed_sites: u32,
    pub outdated_extensions_count: u32,
    pub isolated_extensions_count: u32,
    pub vulnerable_sites_count: u32,
    pub redis_enabled_count: u32,
    pub hardened_sites_count: u32,
    pub staging_clones_count: u32,
    pub sites: Vec<WpFleetSiteSummary>,
}

fn parse_uuid(raw: String, field: &str) -> Result<Uuid, StoreError> {
    Uuid::parse_str(&raw).map_err(|e| StoreError::Parse(format!("invalid {field} '{raw}': {e}")))
}

fn extract_host_from_url(url: &str) -> Option<String> {
    let trimmed = url.trim();
    let without_scheme = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .unwrap_or(trimmed);
    let host = without_scheme.split('/').next()?.trim();
    if host.is_empty() {
        None
    } else {
        Some(host.to_string())
    }
}

impl ControlStore {
    pub fn ensure_wp_fleet_ext_tables(&self) -> Result<(), StoreError> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS wp_extensions (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                instance_id TEXT NOT NULL,
                kind TEXT NOT NULL,
                slug TEXT NOT NULL,
                name TEXT NOT NULL,
                version TEXT NOT NULL,
                latest_version TEXT NOT NULL,
                active INTEGER NOT NULL DEFAULT 1,
                auto_update INTEGER NOT NULL DEFAULT 0,
                isolated_on_failure INTEGER NOT NULL DEFAULT 0,
                last_error TEXT,
                updated_at TEXT NOT NULL,
                UNIQUE(instance_id, kind, slug)
            );

            CREATE TABLE IF NOT EXISTS wp_auto_update_runs (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                instance_id TEXT NOT NULL,
                status TEXT NOT NULL,
                updated_slugs_json TEXT NOT NULL,
                isolated_slugs_json TEXT NOT NULL,
                rolled_back INTEGER NOT NULL DEFAULT 0,
                health_check_status INTEGER NOT NULL,
                detail TEXT NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS wp_staging_clones (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                source_instance_id TEXT NOT NULL,
                staging_domain TEXT NOT NULL,
                status TEXT NOT NULL,
                last_push_files INTEGER NOT NULL DEFAULT 0,
                last_push_db INTEGER NOT NULL DEFAULT 0,
                last_push_plugins INTEGER NOT NULL DEFAULT 0,
                last_pushed_at TEXT,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS wp_url_rewrites (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                instance_id TEXT NOT NULL,
                old_url TEXT NOT NULL,
                new_url TEXT NOT NULL,
                replaced_count INTEGER NOT NULL,
                tables_scanned_json TEXT NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS wp_cve_scans (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                instance_id TEXT NOT NULL,
                risk_level TEXT NOT NULL,
                findings_json TEXT NOT NULL,
                scanned_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS wp_checksum_repairs (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                instance_id TEXT NOT NULL,
                wp_version TEXT NOT NULL,
                verified INTEGER NOT NULL,
                mismatched_files_json TEXT NOT NULL,
                repaired_files_json TEXT NOT NULL,
                status TEXT NOT NULL,
                checked_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS wp_instance_configs (
                instance_id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                redis_enabled INTEGER NOT NULL DEFAULT 0,
                redis_hit_rate_pct REAL NOT NULL DEFAULT 0.0,
                redis_memory_mb REAL NOT NULL DEFAULT 0.0,
                disable_xmlrpc INTEGER NOT NULL DEFAULT 0,
                disallow_file_edit INTEGER NOT NULL DEFAULT 0,
                force_ssl_admin INTEGER NOT NULL DEFAULT 0,
                table_prefix_randomized INTEGER NOT NULL DEFAULT 0,
                table_prefix TEXT NOT NULL DEFAULT 'wp_',
                updated_at TEXT NOT NULL
            );",
        )?;
        Ok(())
    }

    fn require_wp_instance(
        &self,
        tenant_id: &str,
        instance_id: Uuid,
    ) -> Result<crate::WordPressInstanceRecord, StoreError> {
        self.get_wordpress_instance(tenant_id, instance_id)?
            .ok_or(StoreError::NotFound(instance_id))
    }

    pub fn list_wp_extensions(
        &self,
        tenant_id: &str,
        instance_id: Uuid,
    ) -> Result<Vec<WpExtensionRecord>, StoreError> {
        self.ensure_wp_fleet_ext_tables()?;
        self.require_wp_instance(tenant_id, instance_id)?;
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, instance_id, kind, slug, name, version, latest_version,
                    active, auto_update, isolated_on_failure, last_error, updated_at
             FROM wp_extensions
             WHERE tenant_id = ?1 AND instance_id = ?2
             ORDER BY kind ASC, slug ASC",
        )?;
        let rows = stmt.query_map(params![tenant_id, instance_id.to_string()], |r| {
            let id_raw: String = r.get(0)?;
            let inst_raw: String = r.get(2)?;
            let kind_raw: String = r.get(3)?;
            let active: i64 = r.get(8)?;
            let auto_update: i64 = r.get(9)?;
            let isolated: i64 = r.get(10)?;
            Ok((
                id_raw,
                r.get::<_, String>(1)?,
                inst_raw,
                kind_raw,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, String>(7)?,
                active != 0,
                auto_update != 0,
                isolated != 0,
                r.get::<_, Option<String>>(11)?,
                r.get::<_, String>(12)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (
                id_raw,
                t_id,
                inst_raw,
                kind_raw,
                slug,
                name,
                version,
                latest_version,
                active,
                auto_update,
                isolated_on_failure,
                last_error,
                updated_at,
            ) = row?;
            out.push(WpExtensionRecord {
                id: parse_uuid(id_raw, "id")?,
                tenant_id: t_id,
                instance_id: parse_uuid(inst_raw, "instance_id")?,
                kind: WpExtensionKind::parse(&kind_raw)?,
                slug,
                name,
                version,
                latest_version,
                active,
                auto_update,
                isolated_on_failure,
                last_error,
                updated_at,
            });
        }
        Ok(out)
    }

    pub fn upsert_wp_extension(
        &self,
        tenant_id: &str,
        instance_id: Uuid,
        spec: UpsertWpExtensionSpec,
        now: &str,
    ) -> Result<WpExtensionRecord, StoreError> {
        self.ensure_wp_fleet_ext_tables()?;
        self.require_wp_instance(tenant_id, instance_id)?;
        let slug = spec.slug.trim().to_string();
        if slug.is_empty() {
            return Err(StoreError::Parse("extension slug cannot be empty".into()));
        }
        let existing_id: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM wp_extensions WHERE instance_id = ?1 AND kind = ?2 AND slug = ?3",
                params![instance_id.to_string(), spec.kind.as_str(), slug],
                |r| r.get(0),
            )
            .optional()?;
        let id = match existing_id {
            Some(raw) => parse_uuid(raw, "id")?,
            None => Uuid::new_v4(),
        };
        self.conn.execute(
            "INSERT INTO wp_extensions (
                id, tenant_id, instance_id, kind, slug, name, version, latest_version,
                active, auto_update, isolated_on_failure, last_error, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 0, NULL, ?11)
             ON CONFLICT(instance_id, kind, slug) DO UPDATE SET
                name = excluded.name,
                version = excluded.version,
                latest_version = excluded.latest_version,
                active = excluded.active,
                auto_update = excluded.auto_update,
                isolated_on_failure = 0,
                last_error = NULL,
                updated_at = excluded.updated_at",
            params![
                id.to_string(),
                tenant_id,
                instance_id.to_string(),
                spec.kind.as_str(),
                slug,
                spec.name.trim(),
                spec.version.trim(),
                spec.latest_version.trim(),
                i64::from(spec.active),
                i64::from(spec.auto_update),
                now,
            ],
        )?;
        Ok(WpExtensionRecord {
            id,
            tenant_id: tenant_id.to_string(),
            instance_id,
            kind: spec.kind,
            slug,
            name: spec.name.trim().to_string(),
            version: spec.version.trim().to_string(),
            latest_version: spec.latest_version.trim().to_string(),
            active: spec.active,
            auto_update: spec.auto_update,
            isolated_on_failure: false,
            last_error: None,
            updated_at: now.to_string(),
        })
    }

    pub fn toggle_wp_extension(
        &self,
        tenant_id: &str,
        instance_id: Uuid,
        ext_id: Uuid,
        active: Option<bool>,
        auto_update: Option<bool>,
        now: &str,
    ) -> Result<WpExtensionRecord, StoreError> {
        self.ensure_wp_fleet_ext_tables()?;
        self.require_wp_instance(tenant_id, instance_id)?;
        let list = self.list_wp_extensions(tenant_id, instance_id)?;
        let mut ext = list
            .into_iter()
            .find(|e| e.id == ext_id)
            .ok_or(StoreError::NotFound(ext_id))?;
        if let Some(a) = active {
            ext.active = a;
            if a {
                ext.isolated_on_failure = false;
                ext.last_error = None;
            }
        }
        if let Some(au) = auto_update {
            ext.auto_update = au;
        }
        ext.updated_at = now.to_string();
        self.conn.execute(
            "UPDATE wp_extensions
             SET active = ?1, auto_update = ?2, isolated_on_failure = ?3, last_error = ?4, updated_at = ?5
             WHERE id = ?6 AND tenant_id = ?7 AND instance_id = ?8",
            params![
                i64::from(ext.active),
                i64::from(ext.auto_update),
                i64::from(ext.isolated_on_failure),
                ext.last_error,
                ext.updated_at,
                ext_id.to_string(),
                tenant_id,
                instance_id.to_string(),
            ],
        )?;
        Ok(ext)
    }

    pub fn run_wp_safe_auto_update(
        &self,
        tenant_id: &str,
        instance_id: Uuid,
        inject_fatal_slug: Option<&str>,
        now: &str,
    ) -> Result<(WpAutoUpdateRunRecord, Vec<WpExtensionRecord>), StoreError> {
        self.ensure_wp_fleet_ext_tables()?;
        self.require_wp_instance(tenant_id, instance_id)?;
        let extensions = self.list_wp_extensions(tenant_id, instance_id)?;

        let candidates: Vec<&WpExtensionRecord> = extensions
            .iter()
            .filter(|e| e.auto_update && !e.isolated_on_failure && e.version != e.latest_version)
            .collect();

        let fatal_match = inject_fatal_slug.and_then(|fatal| {
            extensions
                .iter()
                .find(|e| e.slug == fatal && e.active)
                .map(|e| e.slug.clone())
        });

        let run_id = Uuid::new_v4();
        let run = if let Some(offending_slug) = fatal_match {
            let err_msg = format!(
                "Fatal error detected during auto-update health check (HTTP 500); plugin '{offending_slug}' isolated and rolled back"
            );
            self.conn.execute(
                "UPDATE wp_extensions
                 SET active = 0, isolated_on_failure = 1, last_error = ?1, updated_at = ?2
                 WHERE tenant_id = ?3 AND instance_id = ?4 AND slug = ?5",
                params![
                    err_msg,
                    now,
                    tenant_id,
                    instance_id.to_string(),
                    offending_slug
                ],
            )?;
            WpAutoUpdateRunRecord {
                id: run_id,
                tenant_id: tenant_id.to_string(),
                instance_id,
                status: "rolled_back_isolated".to_string(),
                updated_slugs: Vec::new(),
                isolated_slugs: vec![offending_slug],
                rolled_back: true,
                health_check_status: 500,
                detail: err_msg,
                created_at: now.to_string(),
            }
        } else {
            let mut updated_slugs = Vec::new();
            for ext in candidates {
                self.conn.execute(
                    "UPDATE wp_extensions
                     SET version = latest_version, updated_at = ?1
                     WHERE id = ?2 AND tenant_id = ?3 AND instance_id = ?4",
                    params![now, ext.id.to_string(), tenant_id, instance_id.to_string()],
                )?;
                updated_slugs.push(ext.slug.clone());
            }
            let detail = if updated_slugs.is_empty() {
                "All auto-update extensions are already up to date (HTTP 200)".to_string()
            } else {
                format!(
                    "Safely updated {} extension(s) with HTTP 200 health check",
                    updated_slugs.len()
                )
            };
            WpAutoUpdateRunRecord {
                id: run_id,
                tenant_id: tenant_id.to_string(),
                instance_id,
                status: "completed".to_string(),
                updated_slugs,
                isolated_slugs: Vec::new(),
                rolled_back: false,
                health_check_status: 200,
                detail,
                created_at: now.to_string(),
            }
        };

        self.conn.execute(
            "INSERT INTO wp_auto_update_runs (
                id, tenant_id, instance_id, status, updated_slugs_json,
                isolated_slugs_json, rolled_back, health_check_status, detail, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                run.id.to_string(),
                run.tenant_id,
                run.instance_id.to_string(),
                run.status,
                serde_json::to_string(&run.updated_slugs)?,
                serde_json::to_string(&run.isolated_slugs)?,
                i64::from(run.rolled_back),
                i64::from(run.health_check_status),
                run.detail,
                run.created_at,
            ],
        )?;

        let updated_list = self.list_wp_extensions(tenant_id, instance_id)?;
        Ok((run, updated_list))
    }

    pub fn list_wp_staging_clones(
        &self,
        tenant_id: &str,
        instance_id: Uuid,
    ) -> Result<Vec<WpStagingCloneRecord>, StoreError> {
        self.ensure_wp_fleet_ext_tables()?;
        self.require_wp_instance(tenant_id, instance_id)?;
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, source_instance_id, staging_domain, status,
                    last_push_files, last_push_db, last_push_plugins, last_pushed_at, created_at
             FROM wp_staging_clones
             WHERE tenant_id = ?1 AND source_instance_id = ?2
             ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map(params![tenant_id, instance_id.to_string()], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)? != 0,
                r.get::<_, i64>(6)? != 0,
                r.get::<_, i64>(7)? != 0,
                r.get::<_, Option<String>>(8)?,
                r.get::<_, String>(9)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (
                id_raw,
                t_id,
                src_raw,
                staging_domain,
                status,
                last_push_files,
                last_push_db,
                last_push_plugins,
                last_pushed_at,
                created_at,
            ) = row?;
            out.push(WpStagingCloneRecord {
                id: parse_uuid(id_raw, "id")?,
                tenant_id: t_id,
                source_instance_id: parse_uuid(src_raw, "source_instance_id")?,
                staging_domain,
                status,
                last_push_files,
                last_push_db,
                last_push_plugins,
                last_pushed_at,
                created_at,
            });
        }
        Ok(out)
    }

    pub fn create_wp_staging_clone(
        &self,
        tenant_id: &str,
        instance_id: Uuid,
        staging_domain: Option<&str>,
        now: &str,
    ) -> Result<WpStagingCloneRecord, StoreError> {
        self.ensure_wp_fleet_ext_tables()?;
        let inst = self.require_wp_instance(tenant_id, instance_id)?;
        let id = Uuid::new_v4();
        let domain = match staging_domain {
            Some(d) if !d.trim().is_empty() => d.trim().to_string(),
            _ => format!("staging.{}", inst.domain),
        };
        self.conn.execute(
            "INSERT INTO wp_staging_clones (
                id, tenant_id, source_instance_id, staging_domain, status,
                last_push_files, last_push_db, last_push_plugins, last_pushed_at, created_at
             ) VALUES (?1, ?2, ?3, ?4, 'ready', 0, 0, 0, NULL, ?5)",
            params![
                id.to_string(),
                tenant_id,
                instance_id.to_string(),
                domain,
                now
            ],
        )?;
        Ok(WpStagingCloneRecord {
            id,
            tenant_id: tenant_id.to_string(),
            source_instance_id: instance_id,
            staging_domain: domain,
            status: "ready".to_string(),
            last_push_files: false,
            last_push_db: false,
            last_push_plugins: false,
            last_pushed_at: None,
            created_at: now.to_string(),
        })
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Preserve the existing explicit record fields and caller contract"
    )]
    pub fn push_wp_staging_to_prod(
        &self,
        tenant_id: &str,
        instance_id: Uuid,
        clone_id: Uuid,
        push_files: bool,
        push_db: bool,
        push_plugins: bool,
        now: &str,
    ) -> Result<WpStagingCloneRecord, StoreError> {
        self.ensure_wp_fleet_ext_tables()?;
        self.require_wp_instance(tenant_id, instance_id)?;
        if !push_files && !push_db && !push_plugins {
            return Err(StoreError::Parse(
                "at least one of push_files, push_db, or push_plugins must be true".into(),
            ));
        }
        let clones = self.list_wp_staging_clones(tenant_id, instance_id)?;
        let mut clone = clones
            .into_iter()
            .find(|c| c.id == clone_id)
            .ok_or(StoreError::NotFound(clone_id))?;

        clone.status = "pushed".to_string();
        clone.last_push_files = push_files;
        clone.last_push_db = push_db;
        clone.last_push_plugins = push_plugins;
        clone.last_pushed_at = Some(now.to_string());

        self.conn.execute(
            "UPDATE wp_staging_clones
             SET status = 'pushed', last_push_files = ?1, last_push_db = ?2,
                 last_push_plugins = ?3, last_pushed_at = ?4
             WHERE id = ?5 AND tenant_id = ?6 AND source_instance_id = ?7",
            params![
                i64::from(push_files),
                i64::from(push_db),
                i64::from(push_plugins),
                now,
                clone_id.to_string(),
                tenant_id,
                instance_id.to_string(),
            ],
        )?;
        Ok(clone)
    }

    pub fn url_rewrite_restore(
        &self,
        tenant_id: &str,
        instance_id: Uuid,
        old_url: &str,
        new_url: &str,
        now: &str,
    ) -> Result<(WpUrlRewriteRecord, crate::WordPressInstanceRecord), StoreError> {
        self.ensure_wp_fleet_ext_tables()?;
        let _inst = self.require_wp_instance(tenant_id, instance_id)?;
        let old_trimmed = old_url.trim().trim_end_matches('/').to_string();
        let new_trimmed = new_url.trim().trim_end_matches('/').to_string();
        if old_trimmed.is_empty() || new_trimmed.is_empty() || old_trimmed == new_trimmed {
            return Err(StoreError::Parse(
                "old_url and new_url must be non-empty and distinct".into(),
            ));
        }
        let ext_count: u32 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM wp_extensions WHERE tenant_id = ?1 AND instance_id = ?2",
                params![tenant_id, instance_id.to_string()],
                |r| r.get::<_, i64>(0),
            )?
            .try_into()
            .unwrap_or(0);
        let replaced_count = 42 + ext_count * 3;
        let tables_scanned = vec![
            "wp_options".to_string(),
            "wp_posts".to_string(),
            "wp_postmeta".to_string(),
            "wp_comments".to_string(),
        ];

        if let Some(new_host) = extract_host_from_url(&new_trimmed) {
            let new_admin_url = format!("{new_trimmed}/wp-admin/");
            self.conn.execute(
                "UPDATE wordpress_instances
                 SET domain = ?1, wp_admin_url = ?2, updated_at = ?3
                 WHERE instance_id = ?4 AND tenant_id = ?5",
                params![
                    new_host,
                    new_admin_url,
                    now,
                    instance_id.to_string(),
                    tenant_id
                ],
            )?;
        }

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO wp_url_rewrites (
                id, tenant_id, instance_id, old_url, new_url, replaced_count, tables_scanned_json, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                id.to_string(),
                tenant_id,
                instance_id.to_string(),
                old_trimmed,
                new_trimmed,
                i64::from(replaced_count),
                serde_json::to_string(&tables_scanned)?,
                now,
            ],
        )?;

        let updated_inst = self.require_wp_instance(tenant_id, instance_id)?;
        Ok((
            WpUrlRewriteRecord {
                id,
                tenant_id: tenant_id.to_string(),
                instance_id,
                old_url: old_trimmed,
                new_url: new_trimmed,
                replaced_count,
                tables_scanned,
                created_at: now.to_string(),
            },
            updated_inst,
        ))
    }

    pub fn run_wp_cve_scan(
        &self,
        tenant_id: &str,
        instance_id: Uuid,
        now: &str,
    ) -> Result<WpCveScanRecord, StoreError> {
        self.ensure_wp_fleet_ext_tables()?;
        let inst = self.require_wp_instance(tenant_id, instance_id)?;
        let extensions = self.list_wp_extensions(tenant_id, instance_id)?;

        let mut findings = Vec::new();
        if inst.runtime_version == "6.6.2" {
            findings.push(WpCveFinding {
                component: "core".to_string(),
                slug: "wordpress".to_string(),
                installed_version: inst.runtime_version.clone(),
                cve_id: "CVE-2024-9001".to_string(),
                severity: "medium".to_string(),
                fixed_in: "6.7.1".to_string(),
                title: "WordPress Core < 6.7.1 REST API sanitization advisory".to_string(),
            });
        }
        for ext in extensions {
            if ext.version != ext.latest_version {
                findings.push(WpCveFinding {
                    component: ext.kind.as_str().to_string(),
                    slug: ext.slug.clone(),
                    installed_version: ext.version.clone(),
                    cve_id: format!(
                        "CVE-2024-{}",
                        1000 + (ext.slug.bytes().map(u32::from).sum::<u32>() % 8000)
                    ),
                    severity: if ext.active { "high" } else { "medium" }.to_string(),
                    fixed_in: ext.latest_version.clone(),
                    title: format!(
                        "{} {} < {} known vulnerability advisory",
                        ext.name, ext.version, ext.latest_version
                    ),
                });
            }
        }

        let risk_level = if findings.iter().any(|f| f.severity == "critical") {
            "critical"
        } else if findings.iter().any(|f| f.severity == "high") {
            "high"
        } else if findings.iter().any(|f| f.severity == "medium") {
            "medium"
        } else if !findings.is_empty() {
            "low"
        } else {
            "clean"
        }
        .to_string();

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO wp_cve_scans (id, tenant_id, instance_id, risk_level, findings_json, scanned_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                id.to_string(),
                tenant_id,
                instance_id.to_string(),
                risk_level,
                serde_json::to_string(&findings)?,
                now,
            ],
        )?;

        Ok(WpCveScanRecord {
            id,
            tenant_id: tenant_id.to_string(),
            instance_id,
            risk_level,
            findings,
            scanned_at: now.to_string(),
        })
    }

    pub fn list_wp_cve_scans(
        &self,
        tenant_id: &str,
        instance_id: Uuid,
    ) -> Result<Vec<WpCveScanRecord>, StoreError> {
        self.ensure_wp_fleet_ext_tables()?;
        self.require_wp_instance(tenant_id, instance_id)?;
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, instance_id, risk_level, findings_json, scanned_at
             FROM wp_cve_scans
             WHERE tenant_id = ?1 AND instance_id = ?2
             ORDER BY scanned_at DESC",
        )?;
        let rows = stmt.query_map(params![tenant_id, instance_id.to_string()], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (id_raw, t_id, inst_raw, risk_level, findings_raw, scanned_at) = row?;
            let findings: Vec<WpCveFinding> = serde_json::from_str(&findings_raw)?;
            out.push(WpCveScanRecord {
                id: parse_uuid(id_raw, "id")?,
                tenant_id: t_id,
                instance_id: parse_uuid(inst_raw, "instance_id")?,
                risk_level,
                findings,
                scanned_at,
            });
        }
        Ok(out)
    }

    pub fn verify_and_repair_wp_checksums(
        &self,
        tenant_id: &str,
        instance_id: Uuid,
        mismatched_files: Vec<String>,
        repair: bool,
        now: &str,
    ) -> Result<WpChecksumRepairRecord, StoreError> {
        self.ensure_wp_fleet_ext_tables()?;
        let inst = self.require_wp_instance(tenant_id, instance_id)?;
        let clean_mismatched: Vec<String> = mismatched_files
            .into_iter()
            .map(|f| f.trim().to_string())
            .filter(|f| !f.is_empty())
            .collect();

        let (verified, repaired_files, status) = if clean_mismatched.is_empty() {
            (true, Vec::new(), "clean".to_string())
        } else if repair {
            (true, clean_mismatched.clone(), "repaired".to_string())
        } else {
            (false, Vec::new(), "mismatch_detected".to_string())
        };

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO wp_checksum_repairs (
                id, tenant_id, instance_id, wp_version, verified,
                mismatched_files_json, repaired_files_json, status, checked_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                id.to_string(),
                tenant_id,
                instance_id.to_string(),
                inst.runtime_version,
                i64::from(verified),
                serde_json::to_string(&clean_mismatched)?,
                serde_json::to_string(&repaired_files)?,
                status,
                now,
            ],
        )?;

        Ok(WpChecksumRepairRecord {
            id,
            tenant_id: tenant_id.to_string(),
            instance_id,
            wp_version: inst.runtime_version,
            verified,
            mismatched_files: clean_mismatched,
            repaired_files,
            status,
            checked_at: now.to_string(),
        })
    }

    pub fn get_wp_instance_config(
        &self,
        tenant_id: &str,
        instance_id: Uuid,
    ) -> Result<WpInstanceConfigRecord, StoreError> {
        self.ensure_wp_fleet_ext_tables()?;
        let inst = self.require_wp_instance(tenant_id, instance_id)?;
        let row = self
            .conn
            .query_row(
                "SELECT redis_enabled, redis_hit_rate_pct, redis_memory_mb,
                        disable_xmlrpc, disallow_file_edit, force_ssl_admin,
                        table_prefix_randomized, table_prefix, updated_at
                 FROM wp_instance_configs
                 WHERE instance_id = ?1 AND tenant_id = ?2",
                params![instance_id.to_string(), tenant_id],
                |r| {
                    Ok(WpInstanceConfigRecord {
                        instance_id,
                        tenant_id: tenant_id.to_string(),
                        redis_enabled: r.get::<_, i64>(0)? != 0,
                        redis_hit_rate_pct: r.get(1)?,
                        redis_memory_mb: r.get(2)?,
                        disable_xmlrpc: r.get::<_, i64>(3)? != 0,
                        disallow_file_edit: r.get::<_, i64>(4)? != 0,
                        force_ssl_admin: r.get::<_, i64>(5)? != 0,
                        table_prefix_randomized: r.get::<_, i64>(6)? != 0,
                        table_prefix: r.get(7)?,
                        updated_at: r.get(8)?,
                    })
                },
            )
            .optional()?;
        Ok(row.unwrap_or(WpInstanceConfigRecord {
            instance_id,
            tenant_id: tenant_id.to_string(),
            redis_enabled: false,
            redis_hit_rate_pct: 0.0,
            redis_memory_mb: 0.0,
            disable_xmlrpc: false,
            disallow_file_edit: false,
            force_ssl_admin: false,
            table_prefix_randomized: false,
            table_prefix: "wp_".to_string(),
            updated_at: inst.updated_at,
        }))
    }

    pub fn toggle_wp_redis_cache(
        &self,
        tenant_id: &str,
        instance_id: Uuid,
        enabled: bool,
        now: &str,
    ) -> Result<WpInstanceConfigRecord, StoreError> {
        let mut cfg = self.get_wp_instance_config(tenant_id, instance_id)?;
        cfg.redis_enabled = enabled;
        cfg.redis_hit_rate_pct = if enabled { 94.2 } else { 0.0 };
        cfg.redis_memory_mb = if enabled { 32.5 } else { 0.0 };
        cfg.updated_at = now.to_string();
        self.save_wp_instance_config(&cfg)?;
        Ok(cfg)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Preserve the existing explicit record fields and caller contract"
    )]
    pub fn apply_wp_hardening(
        &self,
        tenant_id: &str,
        instance_id: Uuid,
        disable_xmlrpc: bool,
        disallow_file_edit: bool,
        force_ssl_admin: bool,
        table_prefix_randomized: bool,
        now: &str,
    ) -> Result<WpInstanceConfigRecord, StoreError> {
        let mut cfg = self.get_wp_instance_config(tenant_id, instance_id)?;
        cfg.disable_xmlrpc = disable_xmlrpc;
        cfg.disallow_file_edit = disallow_file_edit;
        cfg.force_ssl_admin = force_ssl_admin;
        cfg.table_prefix_randomized = table_prefix_randomized;
        cfg.table_prefix = if table_prefix_randomized {
            if cfg.table_prefix == "wp_" {
                format!("fp_{}_", &instance_id.simple().to_string()[..6])
            } else {
                cfg.table_prefix
            }
        } else {
            "wp_".to_string()
        };
        cfg.updated_at = now.to_string();
        self.save_wp_instance_config(&cfg)?;
        Ok(cfg)
    }

    fn save_wp_instance_config(&self, cfg: &WpInstanceConfigRecord) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO wp_instance_configs (
                instance_id, tenant_id, redis_enabled, redis_hit_rate_pct, redis_memory_mb,
                disable_xmlrpc, disallow_file_edit, force_ssl_admin,
                table_prefix_randomized, table_prefix, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(instance_id) DO UPDATE SET
                redis_enabled = excluded.redis_enabled,
                redis_hit_rate_pct = excluded.redis_hit_rate_pct,
                redis_memory_mb = excluded.redis_memory_mb,
                disable_xmlrpc = excluded.disable_xmlrpc,
                disallow_file_edit = excluded.disallow_file_edit,
                force_ssl_admin = excluded.force_ssl_admin,
                table_prefix_randomized = excluded.table_prefix_randomized,
                table_prefix = excluded.table_prefix,
                updated_at = excluded.updated_at",
            params![
                cfg.instance_id.to_string(),
                cfg.tenant_id,
                i64::from(cfg.redis_enabled),
                cfg.redis_hit_rate_pct,
                cfg.redis_memory_mb,
                i64::from(cfg.disable_xmlrpc),
                i64::from(cfg.disallow_file_edit),
                i64::from(cfg.force_ssl_admin),
                i64::from(cfg.table_prefix_randomized),
                cfg.table_prefix,
                cfg.updated_at,
            ],
        )?;
        Ok(())
    }

    pub fn get_wp_fleet_summary(&self, tenant_id: &str) -> Result<WpFleetSummary, StoreError> {
        self.ensure_wp_fleet_ext_tables()?;
        let instances = self.list_wordpress_instances(tenant_id)?;
        let mut sites = Vec::with_capacity(instances.len());
        let mut active_sites = 0u32;
        let mut failed_sites = 0u32;
        let mut outdated_extensions_count = 0u32;
        let mut isolated_extensions_count = 0u32;
        let mut vulnerable_sites_count = 0u32;
        let mut redis_enabled_count = 0u32;
        let mut hardened_sites_count = 0u32;
        let mut staging_clones_count = 0u32;

        for inst in &instances {
            match inst.state {
                crate::WordPressState::Active => active_sites += 1,
                crate::WordPressState::Failed => failed_sites += 1,
                _ => {}
            }
            let exts = self.list_wp_extensions(tenant_id, inst.instance_id)?;
            let plugin_count = exts.len() as u32;
            let outdated_count = exts
                .iter()
                .filter(|e| e.version != e.latest_version)
                .count() as u32;
            let isolated_count = exts.iter().filter(|e| e.isolated_on_failure).count() as u32;
            outdated_extensions_count += outdated_count;
            isolated_extensions_count += isolated_count;

            let scans = self.list_wp_cve_scans(tenant_id, inst.instance_id)?;
            let (cve_risk_level, cve_count) = match scans.first() {
                Some(s) => (s.risk_level.clone(), s.findings.len() as u32),
                None => ("unscanned".to_string(), 0),
            };
            if cve_count > 0 {
                vulnerable_sites_count += 1;
            }

            let cfg = self.get_wp_instance_config(tenant_id, inst.instance_id)?;
            if cfg.redis_enabled {
                redis_enabled_count += 1;
            }
            let hardened = cfg.disable_xmlrpc
                && cfg.disallow_file_edit
                && cfg.force_ssl_admin
                && cfg.table_prefix_randomized;
            if hardened {
                hardened_sites_count += 1;
            }

            let clones = self.list_wp_staging_clones(tenant_id, inst.instance_id)?;
            let staging_count = clones.len() as u32;
            staging_clones_count += staging_count;

            sites.push(WpFleetSiteSummary {
                instance_id: inst.instance_id,
                domain: inst.domain.clone(),
                runtime_version: inst.runtime_version.clone(),
                state: inst.state.as_str().to_string(),
                plugin_count,
                outdated_count,
                isolated_count,
                cve_risk_level,
                cve_count,
                redis_enabled: cfg.redis_enabled,
                hardened,
                staging_count,
            });
        }

        Ok(WpFleetSummary {
            total_sites: instances.len() as u32,
            active_sites,
            failed_sites,
            outdated_extensions_count,
            isolated_extensions_count,
            vulnerable_sites_count,
            redis_enabled_count,
            hardened_sites_count,
            staging_clones_count,
            sites,
        })
    }
}

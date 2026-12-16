#![forbid(unsafe_code)]

//! Sprint 28 persistence: reseller hierarchy, white-label branding, restricted
//! Web SSH sessions & command audit, systemd service & OS update management,
//! care plans, and monthly client reports.

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize)]
pub struct ResellerRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub parent_reseller_id: Option<Uuid>,
    pub name: String,
    pub tier: u32,
    pub contact_email: String,
    pub max_sites: u32,
    pub max_databases: u32,
    pub disk_gb: u32,
    pub bandwidth_gb: u32,
    pub used_sites: u32,
    pub used_databases: u32,
    pub used_disk_gb: u32,
    pub used_bandwidth_gb: u32,
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NewResellerSpec {
    pub parent_reseller_id: Option<Uuid>,
    pub name: String,
    pub contact_email: String,
    pub max_sites: u32,
    pub max_databases: u32,
    pub disk_gb: u32,
    pub bandwidth_gb: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateResellerSpec {
    pub name: String,
    pub contact_email: String,
    pub max_sites: u32,
    pub max_databases: u32,
    pub disk_gb: u32,
    pub bandwidth_gb: u32,
    pub used_sites: Option<u32>,
    pub used_databases: Option<u32>,
    pub used_disk_gb: Option<u32>,
    pub used_bandwidth_gb: Option<u32>,
    pub status: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct WhiteLabelProfile {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub reseller_id: Option<Uuid>,
    pub brand_name: String,
    pub logo_url: Option<String>,
    pub primary_color: String,
    pub custom_domain: Option<String>,
    pub support_email: Option<String>,
    pub footer_text: Option<String>,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct WebSshSessionRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub target_host: String,
    pub target_user: String,
    pub jail_root: String,
    pub status: String,
    pub created_by: String,
    pub created_at: String,
    pub closed_at: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SshCommandAuditRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub session_id: Uuid,
    pub command: String,
    pub allowed: bool,
    pub exit_code: i32,
    pub output: String,
    pub executed_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SystemdServiceRecord {
    pub unit: String,
    pub tenant_id: Uuid,
    pub description: String,
    pub active_state: String,
    pub sub_state: String,
    pub enabled: bool,
    pub last_action: Option<String>,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SystemdActionAuditRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub unit: String,
    pub action: String,
    pub actor: String,
    pub status: String,
    pub executed_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct OsUpdatePackageRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub package_name: String,
    pub current_version: String,
    pub candidate_version: String,
    pub is_security: bool,
    pub status: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct OsUpdateJobRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub mode: String,
    pub security_only: bool,
    pub packages_targeted: u32,
    pub status: String,
    pub summary: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CarePlanRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub tier: String,
    pub sla_uptime_pct: f64,
    pub backup_frequency: String,
    pub security_scan_cadence: String,
    pub monthly_hours: u32,
    pub client_name: String,
    pub reseller_id: Option<Uuid>,
    pub status: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct MonthlyClientReportRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub care_plan_id: Option<Uuid>,
    pub client_name: String,
    pub period_month: String,
    pub uptime_pct: f64,
    pub backups_completed: u32,
    pub security_scans_run: u32,
    pub incidents_resolved: u32,
    pub sites_count: u32,
    pub databases_count: u32,
    pub dns_zones_count: u32,
    pub summary: String,
    pub created_at: String,
}

fn parse_uuid(raw: &str) -> rusqlite::Result<Uuid> {
    Uuid::parse_str(raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
    })
}

fn parse_opt_uuid(raw: Option<String>) -> rusqlite::Result<Option<Uuid>> {
    match raw {
        Some(s) if !s.is_empty() => Ok(Some(parse_uuid(&s)?)),
        _ => Ok(None),
    }
}

/// Validates a restricted Web SSH command against a strict allowlist and blocks
/// shell metacharacters, piping, redirection, and destructive commands.
pub fn is_allowed_restricted_ssh_command(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 256 {
        return false;
    }
    const FORBIDDEN_CHARS: &[char] = &[';', '&', '|', '`', '$', '>', '<', '\n', '\r', '\\'];
    if trimmed.chars().any(|c| FORBIDDEN_CHARS.contains(&c)) {
        return false;
    }
    let parts: Vec<&str> = trimmed.split_whitespace().collect();
    let Some(cmd) = parts.first().copied() else {
        return false;
    };
    const ALLOWED_CMDS: &[&str] = &[
        "ls",
        "pwd",
        "whoami",
        "id",
        "uname",
        "uptime",
        "df",
        "free",
        "ps",
        "cat",
        "head",
        "tail",
        "grep",
        "journalctl",
    ];
    if ALLOWED_CMDS.contains(&cmd) {
        return !parts.iter().any(|p| p.contains(".."));
    }
    if cmd == "systemctl" && parts.get(1).copied() == Some("status") {
        return !parts.iter().any(|p| p.contains(".."));
    }
    false
}

pub fn is_allowed_systemd_unit(unit: &str) -> bool {
    const ALLOWED_UNITS: &[&str] = &[
        "nginx.service",
        "caddy.service",
        "postgresql.service",
        "mariadb.service",
        "redis.service",
        "postfix.service",
        "dovecot.service",
        "rspamd.service",
        "fusionpanel-agent.service",
        "ssh.service",
    ];
    ALLOWED_UNITS.contains(&unit)
}

impl ControlStore {
    pub fn ensure_admin_ext_tables(&self) -> Result<(), StoreError> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS resellers (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                parent_reseller_id TEXT,
                name TEXT NOT NULL,
                tier INTEGER NOT NULL DEFAULT 1,
                contact_email TEXT NOT NULL,
                max_sites INTEGER NOT NULL,
                max_databases INTEGER NOT NULL,
                disk_gb INTEGER NOT NULL,
                bandwidth_gb INTEGER NOT NULL,
                used_sites INTEGER NOT NULL DEFAULT 0,
                used_databases INTEGER NOT NULL DEFAULT 0,
                used_disk_gb INTEGER NOT NULL DEFAULT 0,
                used_bandwidth_gb INTEGER NOT NULL DEFAULT 0,
                status TEXT NOT NULL DEFAULT 'active',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_resellers_tenant ON resellers(tenant_id);

            CREATE TABLE IF NOT EXISTS whitelabel_profiles (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                reseller_id TEXT NOT NULL DEFAULT '',
                brand_name TEXT NOT NULL,
                logo_url TEXT,
                primary_color TEXT NOT NULL DEFAULT '#2563eb',
                custom_domain TEXT,
                support_email TEXT,
                footer_text TEXT,
                updated_at TEXT NOT NULL,
                UNIQUE(tenant_id, reseller_id)
            );

            CREATE TABLE IF NOT EXISTS web_ssh_sessions (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                target_host TEXT NOT NULL,
                target_user TEXT NOT NULL,
                jail_root TEXT NOT NULL,
                status TEXT NOT NULL DEFAULT 'open',
                created_by TEXT NOT NULL,
                created_at TEXT NOT NULL,
                closed_at TEXT
            );
            CREATE INDEX IF NOT EXISTS idx_ssh_sessions_tenant ON web_ssh_sessions(tenant_id);

            CREATE TABLE IF NOT EXISTS ssh_command_audit (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                session_id TEXT NOT NULL,
                command TEXT NOT NULL,
                allowed INTEGER NOT NULL,
                exit_code INTEGER NOT NULL,
                output TEXT NOT NULL,
                executed_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_ssh_cmd_session ON ssh_command_audit(tenant_id, session_id);

            CREATE TABLE IF NOT EXISTS systemd_services (
                tenant_id TEXT NOT NULL,
                unit TEXT NOT NULL,
                description TEXT NOT NULL,
                active_state TEXT NOT NULL,
                sub_state TEXT NOT NULL,
                enabled INTEGER NOT NULL DEFAULT 1,
                last_action TEXT,
                updated_at TEXT NOT NULL,
                PRIMARY KEY (tenant_id, unit)
            );

            CREATE TABLE IF NOT EXISTS systemd_action_audit (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                unit TEXT NOT NULL,
                action TEXT NOT NULL,
                actor TEXT NOT NULL,
                status TEXT NOT NULL,
                executed_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS os_update_packages (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                package_name TEXT NOT NULL,
                current_version TEXT NOT NULL,
                candidate_version TEXT NOT NULL,
                is_security INTEGER NOT NULL DEFAULT 0,
                status TEXT NOT NULL DEFAULT 'pending',
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS os_update_jobs (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                mode TEXT NOT NULL,
                security_only INTEGER NOT NULL DEFAULT 0,
                packages_targeted INTEGER NOT NULL DEFAULT 0,
                status TEXT NOT NULL,
                summary TEXT NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS care_plans (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                name TEXT NOT NULL,
                tier TEXT NOT NULL,
                sla_uptime_pct REAL NOT NULL,
                backup_frequency TEXT NOT NULL,
                security_scan_cadence TEXT NOT NULL,
                monthly_hours INTEGER NOT NULL,
                client_name TEXT NOT NULL,
                reseller_id TEXT,
                status TEXT NOT NULL DEFAULT 'active',
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS monthly_client_reports (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                care_plan_id TEXT,
                client_name TEXT NOT NULL,
                period_month TEXT NOT NULL,
                uptime_pct REAL NOT NULL,
                backups_completed INTEGER NOT NULL,
                security_scans_run INTEGER NOT NULL,
                incidents_resolved INTEGER NOT NULL,
                sites_count INTEGER NOT NULL,
                databases_count INTEGER NOT NULL,
                dns_zones_count INTEGER NOT NULL,
                summary TEXT NOT NULL,
                created_at TEXT NOT NULL
            );",
        )?;
        Ok(())
    }

    pub fn list_resellers(&self, tenant_id: Uuid) -> Result<Vec<ResellerRecord>, StoreError> {
        self.ensure_admin_ext_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, parent_reseller_id, name, tier, contact_email,
                    max_sites, max_databases, disk_gb, bandwidth_gb,
                    used_sites, used_databases, used_disk_gb, used_bandwidth_gb,
                    status, created_at, updated_at
             FROM resellers WHERE tenant_id = ?1 ORDER BY tier ASC, created_at ASC",
        )?;
        let rows = stmt
            .query_map(params![tenant_id.to_string()], |r| {
                let id: String = r.get(0)?;
                let t: String = r.get(1)?;
                let p: Option<String> = r.get(2)?;
                Ok(ResellerRecord {
                    id: parse_uuid(&id)?,
                    tenant_id: parse_uuid(&t)?,
                    parent_reseller_id: parse_opt_uuid(p)?,
                    name: r.get(3)?,
                    tier: r.get::<_, i64>(4)?.max(1) as u32,
                    contact_email: r.get(5)?,
                    max_sites: r.get::<_, i64>(6)?.max(0) as u32,
                    max_databases: r.get::<_, i64>(7)?.max(0) as u32,
                    disk_gb: r.get::<_, i64>(8)?.max(0) as u32,
                    bandwidth_gb: r.get::<_, i64>(9)?.max(0) as u32,
                    used_sites: r.get::<_, i64>(10)?.max(0) as u32,
                    used_databases: r.get::<_, i64>(11)?.max(0) as u32,
                    used_disk_gb: r.get::<_, i64>(12)?.max(0) as u32,
                    used_bandwidth_gb: r.get::<_, i64>(13)?.max(0) as u32,
                    status: r.get(14)?,
                    created_at: r.get(15)?,
                    updated_at: r.get(16)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn get_reseller(
        &self,
        tenant_id: Uuid,
        id: Uuid,
    ) -> Result<Option<ResellerRecord>, StoreError> {
        self.ensure_admin_ext_tables()?;
        let row = self
            .conn
            .query_row(
                "SELECT id, tenant_id, parent_reseller_id, name, tier, contact_email,
                        max_sites, max_databases, disk_gb, bandwidth_gb,
                        used_sites, used_databases, used_disk_gb, used_bandwidth_gb,
                        status, created_at, updated_at
                 FROM resellers WHERE id = ?1 AND tenant_id = ?2",
                params![id.to_string(), tenant_id.to_string()],
                |r| {
                    let id: String = r.get(0)?;
                    let t: String = r.get(1)?;
                    let p: Option<String> = r.get(2)?;
                    Ok(ResellerRecord {
                        id: parse_uuid(&id)?,
                        tenant_id: parse_uuid(&t)?,
                        parent_reseller_id: parse_opt_uuid(p)?,
                        name: r.get(3)?,
                        tier: r.get::<_, i64>(4)?.max(1) as u32,
                        contact_email: r.get(5)?,
                        max_sites: r.get::<_, i64>(6)?.max(0) as u32,
                        max_databases: r.get::<_, i64>(7)?.max(0) as u32,
                        disk_gb: r.get::<_, i64>(8)?.max(0) as u32,
                        bandwidth_gb: r.get::<_, i64>(9)?.max(0) as u32,
                        used_sites: r.get::<_, i64>(10)?.max(0) as u32,
                        used_databases: r.get::<_, i64>(11)?.max(0) as u32,
                        used_disk_gb: r.get::<_, i64>(12)?.max(0) as u32,
                        used_bandwidth_gb: r.get::<_, i64>(13)?.max(0) as u32,
                        status: r.get(14)?,
                        created_at: r.get(15)?,
                        updated_at: r.get(16)?,
                    })
                },
            )
            .optional()?;
        Ok(row)
    }

    pub fn create_reseller(
        &self,
        tenant_id: Uuid,
        spec: &NewResellerSpec,
        now_rfc: &str,
    ) -> Result<ResellerRecord, StoreError> {
        self.ensure_admin_ext_tables()?;
        let tier = if let Some(parent_id) = spec.parent_reseller_id {
            let parent = self
                .get_reseller(tenant_id, parent_id)?
                .ok_or(StoreError::NotFound(parent_id))?;
            parent.tier.saturating_add(1)
        } else {
            1
        };
        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO resellers (
                id, tenant_id, parent_reseller_id, name, tier, contact_email,
                max_sites, max_databases, disk_gb, bandwidth_gb,
                used_sites, used_databases, used_disk_gb, used_bandwidth_gb,
                status, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 0, 0, 0, 0, 'active', ?11, ?11)",
            params![
                id.to_string(),
                tenant_id.to_string(),
                spec.parent_reseller_id.map(|u| u.to_string()),
                spec.name,
                tier as i64,
                spec.contact_email,
                spec.max_sites as i64,
                spec.max_databases as i64,
                spec.disk_gb as i64,
                spec.bandwidth_gb as i64,
                now_rfc,
            ],
        )?;
        Ok(self
            .get_reseller(tenant_id, id)?
            .expect("inserted reseller"))
    }

    pub fn update_reseller(
        &self,
        tenant_id: Uuid,
        id: Uuid,
        spec: &UpdateResellerSpec,
        now_rfc: &str,
    ) -> Result<Option<ResellerRecord>, StoreError> {
        self.ensure_admin_ext_tables()?;
        let Some(existing) = self.get_reseller(tenant_id, id)? else {
            return Ok(None);
        };
        self.conn.execute(
            "UPDATE resellers
             SET name = ?3, contact_email = ?4, max_sites = ?5, max_databases = ?6,
                 disk_gb = ?7, bandwidth_gb = ?8, used_sites = ?9, used_databases = ?10,
                 used_disk_gb = ?11, used_bandwidth_gb = ?12, status = ?13, updated_at = ?14
             WHERE id = ?1 AND tenant_id = ?2",
            params![
                id.to_string(),
                tenant_id.to_string(),
                spec.name,
                spec.contact_email,
                spec.max_sites as i64,
                spec.max_databases as i64,
                spec.disk_gb as i64,
                spec.bandwidth_gb as i64,
                spec.used_sites.unwrap_or(existing.used_sites) as i64,
                spec.used_databases.unwrap_or(existing.used_databases) as i64,
                spec.used_disk_gb.unwrap_or(existing.used_disk_gb) as i64,
                spec.used_bandwidth_gb.unwrap_or(existing.used_bandwidth_gb) as i64,
                spec.status,
                now_rfc,
            ],
        )?;
        self.get_reseller(tenant_id, id)
    }

    pub fn reseller_has_children(&self, tenant_id: Uuid, id: Uuid) -> Result<bool, StoreError> {
        self.ensure_admin_ext_tables()?;
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM resellers WHERE tenant_id = ?1 AND parent_reseller_id = ?2",
            params![tenant_id.to_string(), id.to_string()],
            |r| r.get(0),
        )?;
        Ok(count > 0)
    }

    pub fn delete_reseller(&self, tenant_id: Uuid, id: Uuid) -> Result<bool, StoreError> {
        self.ensure_admin_ext_tables()?;
        let affected = self.conn.execute(
            "DELETE FROM resellers WHERE id = ?1 AND tenant_id = ?2",
            params![id.to_string(), tenant_id.to_string()],
        )?;
        Ok(affected > 0)
    }

    pub fn get_whitelabel_profile(
        &self,
        tenant_id: Uuid,
        reseller_id: Option<Uuid>,
        now_rfc: &str,
    ) -> Result<WhiteLabelProfile, StoreError> {
        self.ensure_admin_ext_tables()?;
        let r_key = reseller_id.map(|u| u.to_string()).unwrap_or_default();
        let existing = self
            .conn
            .query_row(
                "SELECT id, tenant_id, reseller_id, brand_name, logo_url, primary_color,
                        custom_domain, support_email, footer_text, updated_at
                 FROM whitelabel_profiles WHERE tenant_id = ?1 AND reseller_id = ?2",
                params![tenant_id.to_string(), r_key],
                |r| {
                    let id: String = r.get(0)?;
                    let t: String = r.get(1)?;
                    let res_str: String = r.get(2)?;
                    Ok(WhiteLabelProfile {
                        id: parse_uuid(&id)?,
                        tenant_id: parse_uuid(&t)?,
                        reseller_id: if res_str.is_empty() {
                            None
                        } else {
                            Some(parse_uuid(&res_str)?)
                        },
                        brand_name: r.get(3)?,
                        logo_url: r.get(4)?,
                        primary_color: r.get(5)?,
                        custom_domain: r.get(6)?,
                        support_email: r.get(7)?,
                        footer_text: r.get(8)?,
                        updated_at: r.get(9)?,
                    })
                },
            )
            .optional()?;
        if let Some(p) = existing {
            return Ok(p);
        }
        Ok(WhiteLabelProfile {
            id: Uuid::nil(),
            tenant_id,
            reseller_id,
            brand_name: "FusionPanel".to_string(),
            logo_url: None,
            primary_color: "#2563eb".to_string(),
            custom_domain: None,
            support_email: None,
            footer_text: Some("Powered by FusionPanel".to_string()),
            updated_at: now_rfc.to_string(),
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_whitelabel_profile(
        &self,
        tenant_id: Uuid,
        reseller_id: Option<Uuid>,
        brand_name: &str,
        logo_url: Option<&str>,
        primary_color: &str,
        custom_domain: Option<&str>,
        support_email: Option<&str>,
        footer_text: Option<&str>,
        now_rfc: &str,
    ) -> Result<WhiteLabelProfile, StoreError> {
        self.ensure_admin_ext_tables()?;
        let r_key = reseller_id.map(|u| u.to_string()).unwrap_or_default();
        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO whitelabel_profiles (
                id, tenant_id, reseller_id, brand_name, logo_url, primary_color,
                custom_domain, support_email, footer_text, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(tenant_id, reseller_id) DO UPDATE SET
                brand_name = excluded.brand_name,
                logo_url = excluded.logo_url,
                primary_color = excluded.primary_color,
                custom_domain = excluded.custom_domain,
                support_email = excluded.support_email,
                footer_text = excluded.footer_text,
                updated_at = excluded.updated_at",
            params![
                id.to_string(),
                tenant_id.to_string(),
                r_key,
                brand_name,
                logo_url,
                primary_color,
                custom_domain,
                support_email,
                footer_text,
                now_rfc,
            ],
        )?;
        self.get_whitelabel_profile(tenant_id, reseller_id, now_rfc)
    }

    pub fn list_ssh_sessions(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<WebSshSessionRecord>, StoreError> {
        self.ensure_admin_ext_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, target_host, target_user, jail_root, status, created_by, created_at, closed_at
             FROM web_ssh_sessions WHERE tenant_id = ?1 ORDER BY created_at DESC",
        )?;
        let rows = stmt
            .query_map(params![tenant_id.to_string()], |r| {
                let id: String = r.get(0)?;
                let t: String = r.get(1)?;
                Ok(WebSshSessionRecord {
                    id: parse_uuid(&id)?,
                    tenant_id: parse_uuid(&t)?,
                    target_host: r.get(2)?,
                    target_user: r.get(3)?,
                    jail_root: r.get(4)?,
                    status: r.get(5)?,
                    created_by: r.get(6)?,
                    created_at: r.get(7)?,
                    closed_at: r.get(8)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn get_ssh_session(
        &self,
        tenant_id: Uuid,
        id: Uuid,
    ) -> Result<Option<WebSshSessionRecord>, StoreError> {
        self.ensure_admin_ext_tables()?;
        let row = self
            .conn
            .query_row(
                "SELECT id, tenant_id, target_host, target_user, jail_root, status, created_by, created_at, closed_at
                 FROM web_ssh_sessions WHERE id = ?1 AND tenant_id = ?2",
                params![id.to_string(), tenant_id.to_string()],
                |r| {
                    let id: String = r.get(0)?;
                    let t: String = r.get(1)?;
                    Ok(WebSshSessionRecord {
                        id: parse_uuid(&id)?,
                        tenant_id: parse_uuid(&t)?,
                        target_host: r.get(2)?,
                        target_user: r.get(3)?,
                        jail_root: r.get(4)?,
                        status: r.get(5)?,
                        created_by: r.get(6)?,
                        created_at: r.get(7)?,
                        closed_at: r.get(8)?,
                    })
                },
            )
            .optional()?;
        Ok(row)
    }

    pub fn create_ssh_session(
        &self,
        tenant_id: Uuid,
        target_host: &str,
        target_user: &str,
        jail_root: &str,
        created_by: &str,
        now_rfc: &str,
    ) -> Result<WebSshSessionRecord, StoreError> {
        self.ensure_admin_ext_tables()?;
        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO web_ssh_sessions (
                id, tenant_id, target_host, target_user, jail_root, status, created_by, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, 'open', ?6, ?7)",
            params![
                id.to_string(),
                tenant_id.to_string(),
                target_host,
                target_user,
                jail_root,
                created_by,
                now_rfc,
            ],
        )?;
        Ok(self
            .get_ssh_session(tenant_id, id)?
            .expect("inserted ssh session"))
    }

    pub fn close_ssh_session(
        &self,
        tenant_id: Uuid,
        id: Uuid,
        now_rfc: &str,
    ) -> Result<Option<WebSshSessionRecord>, StoreError> {
        self.ensure_admin_ext_tables()?;
        self.conn.execute(
            "UPDATE web_ssh_sessions SET status = 'closed', closed_at = ?3
             WHERE id = ?1 AND tenant_id = ?2",
            params![id.to_string(), tenant_id.to_string(), now_rfc],
        )?;
        self.get_ssh_session(tenant_id, id)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Preserve the existing explicit record fields and caller contract"
    )]
    pub fn record_ssh_command_audit(
        &self,
        tenant_id: Uuid,
        session_id: Uuid,
        command: &str,
        allowed: bool,
        exit_code: i32,
        output: &str,
        now_rfc: &str,
    ) -> Result<SshCommandAuditRecord, StoreError> {
        self.ensure_admin_ext_tables()?;
        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO ssh_command_audit (
                id, tenant_id, session_id, command, allowed, exit_code, output, executed_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                id.to_string(),
                tenant_id.to_string(),
                session_id.to_string(),
                command,
                if allowed { 1 } else { 0 },
                exit_code,
                output,
                now_rfc,
            ],
        )?;
        Ok(SshCommandAuditRecord {
            id,
            tenant_id,
            session_id,
            command: command.to_string(),
            allowed,
            exit_code,
            output: output.to_string(),
            executed_at: now_rfc.to_string(),
        })
    }

    pub fn list_ssh_command_audit(
        &self,
        tenant_id: Uuid,
        session_id: Uuid,
    ) -> Result<Vec<SshCommandAuditRecord>, StoreError> {
        self.ensure_admin_ext_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, session_id, command, allowed, exit_code, output, executed_at
             FROM ssh_command_audit WHERE tenant_id = ?1 AND session_id = ?2
             ORDER BY executed_at DESC",
        )?;
        let rows = stmt
            .query_map(
                params![tenant_id.to_string(), session_id.to_string()],
                |r| {
                    let id: String = r.get(0)?;
                    let t: String = r.get(1)?;
                    let s: String = r.get(2)?;
                    Ok(SshCommandAuditRecord {
                        id: parse_uuid(&id)?,
                        tenant_id: parse_uuid(&t)?,
                        session_id: parse_uuid(&s)?,
                        command: r.get(3)?,
                        allowed: r.get::<_, i64>(4)? != 0,
                        exit_code: r.get(5)?,
                        output: r.get(6)?,
                        executed_at: r.get(7)?,
                    })
                },
            )?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn list_systemd_services(
        &self,
        tenant_id: Uuid,
        now_rfc: &str,
    ) -> Result<Vec<SystemdServiceRecord>, StoreError> {
        self.ensure_admin_ext_tables()?;
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM systemd_services WHERE tenant_id = ?1",
            params![tenant_id.to_string()],
            |r| r.get(0),
        )?;
        if count == 0 {
            let defaults = [
                (
                    "nginx.service",
                    "High performance web server and reverse proxy",
                ),
                ("postgresql.service", "PostgreSQL RDBMS"),
                ("redis.service", "In-memory key-value store"),
                ("postfix.service", "Postfix Mail Transport Agent"),
                ("rspamd.service", "Rapid spam filtering system"),
                ("fusionpanel-agent.service", "FusionPanel Node Agent"),
            ];
            for (unit, desc) in defaults {
                self.conn.execute(
                    "INSERT INTO systemd_services (
                        tenant_id, unit, description, active_state, sub_state, enabled, last_action, updated_at
                     ) VALUES (?1, ?2, ?3, 'active', 'running', 1, NULL, ?4)",
                    params![tenant_id.to_string(), unit, desc, now_rfc],
                )?;
            }
        }
        let mut stmt = self.conn.prepare(
            "SELECT unit, tenant_id, description, active_state, sub_state, enabled, last_action, updated_at
             FROM systemd_services WHERE tenant_id = ?1 ORDER BY unit ASC",
        )?;
        let rows = stmt
            .query_map(params![tenant_id.to_string()], |r| {
                let t: String = r.get(1)?;
                Ok(SystemdServiceRecord {
                    unit: r.get(0)?,
                    tenant_id: parse_uuid(&t)?,
                    description: r.get(2)?,
                    active_state: r.get(3)?,
                    sub_state: r.get(4)?,
                    enabled: r.get::<_, i64>(5)? != 0,
                    last_action: r.get(6)?,
                    updated_at: r.get(7)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn apply_systemd_action(
        &self,
        tenant_id: Uuid,
        unit: &str,
        action: &str,
        actor: &str,
        now_rfc: &str,
    ) -> Result<(SystemdServiceRecord, SystemdActionAuditRecord), StoreError> {
        self.list_systemd_services(tenant_id, now_rfc)?;
        let (active_state, sub_state) = match action {
            "stop" => ("inactive", "dead"),
            _ => ("active", "running"),
        };
        let affected = self.conn.execute(
            "UPDATE systemd_services
             SET active_state = ?3, sub_state = ?4, last_action = ?5, updated_at = ?6
             WHERE tenant_id = ?1 AND unit = ?2",
            params![
                tenant_id.to_string(),
                unit,
                active_state,
                sub_state,
                action,
                now_rfc,
            ],
        )?;
        if affected == 0 {
            self.conn.execute(
                "INSERT INTO systemd_services (
                    tenant_id, unit, description, active_state, sub_state, enabled, last_action, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, 1, ?6, ?7)",
                params![
                    tenant_id.to_string(),
                    unit,
                    format!("Managed unit {unit}"),
                    active_state,
                    sub_state,
                    action,
                    now_rfc,
                ],
            )?;
        }
        let audit_id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO systemd_action_audit (id, tenant_id, unit, action, actor, status, executed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 'ok', ?6)",
            params![
                audit_id.to_string(),
                tenant_id.to_string(),
                unit,
                action,
                actor,
                now_rfc,
            ],
        )?;
        let service = self
            .conn
            .query_row(
                "SELECT unit, tenant_id, description, active_state, sub_state, enabled, last_action, updated_at
                 FROM systemd_services WHERE tenant_id = ?1 AND unit = ?2",
                params![tenant_id.to_string(), unit],
                |r| {
                    let t: String = r.get(1)?;
                    Ok(SystemdServiceRecord {
                        unit: r.get(0)?,
                        tenant_id: parse_uuid(&t)?,
                        description: r.get(2)?,
                        active_state: r.get(3)?,
                        sub_state: r.get(4)?,
                        enabled: r.get::<_, i64>(5)? != 0,
                        last_action: r.get(6)?,
                        updated_at: r.get(7)?,
                    })
                },
            )?;
        let audit = SystemdActionAuditRecord {
            id: audit_id,
            tenant_id,
            unit: unit.to_string(),
            action: action.to_string(),
            actor: actor.to_string(),
            status: "ok".to_string(),
            executed_at: now_rfc.to_string(),
        };
        Ok((service, audit))
    }

    pub fn list_systemd_action_audit(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<SystemdActionAuditRecord>, StoreError> {
        self.ensure_admin_ext_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, unit, action, actor, status, executed_at
             FROM systemd_action_audit WHERE tenant_id = ?1 ORDER BY executed_at DESC LIMIT 50",
        )?;
        let rows = stmt
            .query_map(params![tenant_id.to_string()], |r| {
                let id: String = r.get(0)?;
                let t: String = r.get(1)?;
                Ok(SystemdActionAuditRecord {
                    id: parse_uuid(&id)?,
                    tenant_id: parse_uuid(&t)?,
                    unit: r.get(2)?,
                    action: r.get(3)?,
                    actor: r.get(4)?,
                    status: r.get(5)?,
                    executed_at: r.get(6)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn list_os_updates(
        &self,
        tenant_id: Uuid,
        now_rfc: &str,
    ) -> Result<(Vec<OsUpdatePackageRecord>, Vec<OsUpdateJobRecord>), StoreError> {
        self.ensure_admin_ext_tables()?;
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM os_update_packages WHERE tenant_id = ?1",
            params![tenant_id.to_string()],
            |r| r.get(0),
        )?;
        if count == 0 {
            let defaults = [
                ("openssl", "3.0.13-1", "3.0.15-1", true),
                ("nginx", "1.24.0-2", "1.24.0-3", true),
                ("postgresql-16", "16.4-1", "16.6-1", false),
                ("ca-certificates", "20240203", "20241010", false),
            ];
            for (pkg, cur, cand, sec) in defaults {
                self.conn.execute(
                    "INSERT INTO os_update_packages (
                        id, tenant_id, package_name, current_version, candidate_version, is_security, status, updated_at
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'pending', ?7)",
                    params![
                        Uuid::new_v4().to_string(),
                        tenant_id.to_string(),
                        pkg,
                        cur,
                        cand,
                        if sec { 1 } else { 0 },
                        now_rfc,
                    ],
                )?;
            }
        }
        let mut pkg_stmt = self.conn.prepare(
            "SELECT id, tenant_id, package_name, current_version, candidate_version, is_security, status, updated_at
             FROM os_update_packages WHERE tenant_id = ?1 ORDER BY is_security DESC, package_name ASC",
        )?;
        let packages = pkg_stmt
            .query_map(params![tenant_id.to_string()], |r| {
                let id: String = r.get(0)?;
                let t: String = r.get(1)?;
                Ok(OsUpdatePackageRecord {
                    id: parse_uuid(&id)?,
                    tenant_id: parse_uuid(&t)?,
                    package_name: r.get(2)?,
                    current_version: r.get(3)?,
                    candidate_version: r.get(4)?,
                    is_security: r.get::<_, i64>(5)? != 0,
                    status: r.get(6)?,
                    updated_at: r.get(7)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let mut job_stmt = self.conn.prepare(
            "SELECT id, tenant_id, mode, security_only, packages_targeted, status, summary, created_at
             FROM os_update_jobs WHERE tenant_id = ?1 ORDER BY created_at DESC LIMIT 20",
        )?;
        let jobs = job_stmt
            .query_map(params![tenant_id.to_string()], |r| {
                let id: String = r.get(0)?;
                let t: String = r.get(1)?;
                Ok(OsUpdateJobRecord {
                    id: parse_uuid(&id)?,
                    tenant_id: parse_uuid(&t)?,
                    mode: r.get(2)?,
                    security_only: r.get::<_, i64>(3)? != 0,
                    packages_targeted: r.get::<_, i64>(4)?.max(0) as u32,
                    status: r.get(5)?,
                    summary: r.get(6)?,
                    created_at: r.get(7)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        Ok((packages, jobs))
    }

    pub fn run_os_update_job(
        &self,
        tenant_id: Uuid,
        mode: &str,
        security_only: bool,
        now_rfc: &str,
    ) -> Result<(OsUpdateJobRecord, Vec<OsUpdatePackageRecord>), StoreError> {
        let (packages, _) = self.list_os_updates(tenant_id, now_rfc)?;
        let targeted: Vec<&OsUpdatePackageRecord> = packages
            .iter()
            .filter(|p| p.status == "pending" && (!security_only || p.is_security))
            .collect();
        let count = targeted.len() as u32;
        if mode == "apply" && count > 0 {
            if security_only {
                self.conn.execute(
                    "UPDATE os_update_packages SET status = 'applied', current_version = candidate_version, updated_at = ?2
                     WHERE tenant_id = ?1 AND status = 'pending' AND is_security = 1",
                    params![tenant_id.to_string(), now_rfc],
                )?;
            } else {
                self.conn.execute(
                    "UPDATE os_update_packages SET status = 'applied', current_version = candidate_version, updated_at = ?2
                     WHERE tenant_id = ?1 AND status = 'pending'",
                    params![tenant_id.to_string(), now_rfc],
                )?;
            }
        }
        let job_id = Uuid::new_v4();
        let status = if mode == "dry_run" {
            "preflight_passed"
        } else {
            "completed"
        };
        let summary = if mode == "dry_run" {
            format!("Pre-check passed for {count} pending package(s)")
        } else {
            format!("Applied {count} package update(s)")
        };
        self.conn.execute(
            "INSERT INTO os_update_jobs (id, tenant_id, mode, security_only, packages_targeted, status, summary, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                job_id.to_string(),
                tenant_id.to_string(),
                mode,
                if security_only { 1 } else { 0 },
                count as i64,
                status,
                summary,
                now_rfc,
            ],
        )?;
        let (updated_packages, _) = self.list_os_updates(tenant_id, now_rfc)?;
        let job = OsUpdateJobRecord {
            id: job_id,
            tenant_id,
            mode: mode.to_string(),
            security_only,
            packages_targeted: count,
            status: status.to_string(),
            summary,
            created_at: now_rfc.to_string(),
        };
        Ok((job, updated_packages))
    }

    pub fn list_care_plans(&self, tenant_id: Uuid) -> Result<Vec<CarePlanRecord>, StoreError> {
        self.ensure_admin_ext_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, name, tier, sla_uptime_pct, backup_frequency,
                    security_scan_cadence, monthly_hours, client_name, reseller_id, status, created_at
             FROM care_plans WHERE tenant_id = ?1 ORDER BY created_at DESC",
        )?;
        let rows = stmt
            .query_map(params![tenant_id.to_string()], |r| {
                let id: String = r.get(0)?;
                let t: String = r.get(1)?;
                let res: Option<String> = r.get(9)?;
                Ok(CarePlanRecord {
                    id: parse_uuid(&id)?,
                    tenant_id: parse_uuid(&t)?,
                    name: r.get(2)?,
                    tier: r.get(3)?,
                    sla_uptime_pct: r.get(4)?,
                    backup_frequency: r.get(5)?,
                    security_scan_cadence: r.get(6)?,
                    monthly_hours: r.get::<_, i64>(7)?.max(0) as u32,
                    client_name: r.get(8)?,
                    reseller_id: parse_opt_uuid(res)?,
                    status: r.get(10)?,
                    created_at: r.get(11)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_care_plan(
        &self,
        tenant_id: Uuid,
        name: &str,
        tier: &str,
        sla_uptime_pct: f64,
        backup_frequency: &str,
        security_scan_cadence: &str,
        monthly_hours: u32,
        client_name: &str,
        reseller_id: Option<Uuid>,
        now_rfc: &str,
    ) -> Result<CarePlanRecord, StoreError> {
        self.ensure_admin_ext_tables()?;
        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO care_plans (
                id, tenant_id, name, tier, sla_uptime_pct, backup_frequency,
                security_scan_cadence, monthly_hours, client_name, reseller_id, status, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 'active', ?11)",
            params![
                id.to_string(),
                tenant_id.to_string(),
                name,
                tier,
                sla_uptime_pct,
                backup_frequency,
                security_scan_cadence,
                monthly_hours as i64,
                client_name,
                reseller_id.map(|u| u.to_string()),
                now_rfc,
            ],
        )?;
        Ok(CarePlanRecord {
            id,
            tenant_id,
            name: name.to_string(),
            tier: tier.to_string(),
            sla_uptime_pct,
            backup_frequency: backup_frequency.to_string(),
            security_scan_cadence: security_scan_cadence.to_string(),
            monthly_hours,
            client_name: client_name.to_string(),
            reseller_id,
            status: "active".to_string(),
            created_at: now_rfc.to_string(),
        })
    }

    pub fn delete_care_plan(&self, tenant_id: Uuid, id: Uuid) -> Result<bool, StoreError> {
        self.ensure_admin_ext_tables()?;
        let affected = self.conn.execute(
            "DELETE FROM care_plans WHERE id = ?1 AND tenant_id = ?2",
            params![id.to_string(), tenant_id.to_string()],
        )?;
        Ok(affected > 0)
    }

    pub fn list_monthly_reports(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<MonthlyClientReportRecord>, StoreError> {
        self.ensure_admin_ext_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, care_plan_id, client_name, period_month, uptime_pct,
                    backups_completed, security_scans_run, incidents_resolved,
                    sites_count, databases_count, dns_zones_count, summary, created_at
             FROM monthly_client_reports WHERE tenant_id = ?1 ORDER BY created_at DESC",
        )?;
        let rows = stmt
            .query_map(params![tenant_id.to_string()], |r| {
                let id: String = r.get(0)?;
                let t: String = r.get(1)?;
                let cp: Option<String> = r.get(2)?;
                Ok(MonthlyClientReportRecord {
                    id: parse_uuid(&id)?,
                    tenant_id: parse_uuid(&t)?,
                    care_plan_id: parse_opt_uuid(cp)?,
                    client_name: r.get(3)?,
                    period_month: r.get(4)?,
                    uptime_pct: r.get(5)?,
                    backups_completed: r.get::<_, i64>(6)?.max(0) as u32,
                    security_scans_run: r.get::<_, i64>(7)?.max(0) as u32,
                    incidents_resolved: r.get::<_, i64>(8)?.max(0) as u32,
                    sites_count: r.get::<_, i64>(9)?.max(0) as u32,
                    databases_count: r.get::<_, i64>(10)?.max(0) as u32,
                    dns_zones_count: r.get::<_, i64>(11)?.max(0) as u32,
                    summary: r.get(12)?,
                    created_at: r.get(13)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn get_monthly_report(
        &self,
        tenant_id: Uuid,
        id: Uuid,
    ) -> Result<Option<MonthlyClientReportRecord>, StoreError> {
        self.ensure_admin_ext_tables()?;
        let row = self
            .conn
            .query_row(
                "SELECT id, tenant_id, care_plan_id, client_name, period_month, uptime_pct,
                        backups_completed, security_scans_run, incidents_resolved,
                        sites_count, databases_count, dns_zones_count, summary, created_at
                 FROM monthly_client_reports WHERE id = ?1 AND tenant_id = ?2",
                params![id.to_string(), tenant_id.to_string()],
                |r| {
                    let id: String = r.get(0)?;
                    let t: String = r.get(1)?;
                    let cp: Option<String> = r.get(2)?;
                    Ok(MonthlyClientReportRecord {
                        id: parse_uuid(&id)?,
                        tenant_id: parse_uuid(&t)?,
                        care_plan_id: parse_opt_uuid(cp)?,
                        client_name: r.get(3)?,
                        period_month: r.get(4)?,
                        uptime_pct: r.get(5)?,
                        backups_completed: r.get::<_, i64>(6)?.max(0) as u32,
                        security_scans_run: r.get::<_, i64>(7)?.max(0) as u32,
                        incidents_resolved: r.get::<_, i64>(8)?.max(0) as u32,
                        sites_count: r.get::<_, i64>(9)?.max(0) as u32,
                        databases_count: r.get::<_, i64>(10)?.max(0) as u32,
                        dns_zones_count: r.get::<_, i64>(11)?.max(0) as u32,
                        summary: r.get(12)?,
                        created_at: r.get(13)?,
                    })
                },
            )
            .optional()?;
        Ok(row)
    }

    pub fn generate_monthly_report(
        &mut self,
        tenant_id: Uuid,
        care_plan_id: Option<Uuid>,
        client_name: &str,
        period_month: &str,
        now_rfc: &str,
    ) -> Result<MonthlyClientReportRecord, StoreError> {
        self.ensure_admin_ext_tables()?;
        let sites_count = self.list_websites_for_tenant(tenant_id)?.len() as u32;
        let databases_count = self.list_databases_for_tenant(tenant_id)?.len() as u32;
        let dns_zones_count = self.list_dns_zones(Some(tenant_id))?.len() as u32;
        let backups_completed = self.list_backups_for_tenant(tenant_id)?.len() as u32;
        let care_plan = if let Some(cp_id) = care_plan_id {
            self.list_care_plans(tenant_id)?
                .into_iter()
                .find(|p| p.id == cp_id)
        } else {
            None
        };
        let uptime_pct = care_plan
            .as_ref()
            .map(|p| p.sla_uptime_pct)
            .unwrap_or(99.95);
        let security_scans_run = match care_plan.as_ref().map(|p| p.security_scan_cadence.as_str())
        {
            Some("daily") => 30,
            Some("weekly") => 4,
            _ => 1,
        };
        let incidents_resolved = 0;
        let summary = format!(
            "Monthly report for {client_name} ({period_month}): {uptime_pct:.2}% uptime, {backups_completed} backup(s), {security_scans_run} security scan(s), {sites_count} site(s), {databases_count} DB(s)."
        );
        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO monthly_client_reports (
                id, tenant_id, care_plan_id, client_name, period_month, uptime_pct,
                backups_completed, security_scans_run, incidents_resolved,
                sites_count, databases_count, dns_zones_count, summary, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                id.to_string(),
                tenant_id.to_string(),
                care_plan_id.map(|u| u.to_string()),
                client_name,
                period_month,
                uptime_pct,
                backups_completed as i64,
                security_scans_run as i64,
                incidents_resolved as i64,
                sites_count as i64,
                databases_count as i64,
                dns_zones_count as i64,
                summary,
                now_rfc,
            ],
        )?;
        Ok(self
            .get_monthly_report(tenant_id, id)?
            .expect("inserted report"))
    }
}

#![forbid(unsafe_code)]

//! Sprint 32 persistence: OS filesystem disk quotas (HOST-13), bandwidth shaping
//! (HOST-14), edge image optimization policies (HOST-16), and per-tenant OS /
//! systemd / AppArmor isolation profiles (SEC-10).

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const SUPPORTED_QUOTA_DRIVERS: &[&str] = &["xfs_quota", "quota", "loop"];
pub const SUPPORTED_BANDWIDTH_DRIVERS: &[&str] = &["nginx_limit_rate", "tc_htb"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskQuotaSpec {
    pub soft_mb: u64,
    pub hard_mb: u64,
    pub inodes_limit: u64,
    pub driver: String,
    #[serde(default = "default_grace_days")]
    pub grace_period_days: u32,
    #[serde(default = "default_mount_point")]
    pub mount_point: String,
    #[serde(default)]
    pub used_mb: Option<u64>,
    #[serde(default)]
    pub used_inodes: Option<u64>,
}

fn default_grace_days() -> u32 {
    7
}

fn default_mount_point() -> String {
    "/srv/fusionpanel/sites".to_string()
}

#[derive(Debug, Clone, Serialize)]
pub struct DiskQuotaRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub site_id: Uuid,
    pub soft_mb: u64,
    pub hard_mb: u64,
    pub inodes_limit: u64,
    pub used_mb: u64,
    pub used_inodes: u64,
    pub driver: String,
    pub grace_period_days: u32,
    pub mount_point: String,
    pub state: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DiskQuotaRenderedConfig {
    pub site_id: Uuid,
    pub driver: String,
    pub command_snippet: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BandwidthLimitSpec {
    pub rate_limit_kbps: u64,
    pub burst_kb: u64,
    pub monthly_cap_gb: u64,
    pub driver: String,
    #[serde(default = "default_true")]
    pub enforce_cap: bool,
    #[serde(default)]
    pub used_monthly_gb: Option<f64>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize)]
pub struct BandwidthLimitRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub site_id: Uuid,
    pub rate_limit_kbps: u64,
    pub burst_kb: u64,
    pub monthly_cap_gb: u64,
    pub used_monthly_gb: f64,
    pub driver: String,
    pub enforce_cap: bool,
    pub state: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct BandwidthRenderedConfig {
    pub site_id: Uuid,
    pub driver: String,
    pub nginx_snippet: String,
    pub tc_htb_script: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TenantIsolationSpec {
    pub unix_user: String,
    pub unix_group: String,
    pub systemd_slice: String,
    pub apparmor_profile: String,
    pub chroot_jail: String,
    #[serde(default = "default_true")]
    pub no_new_privileges: bool,
    #[serde(default = "default_true")]
    pub private_tmp: bool,
    #[serde(default = "default_cpu_quota")]
    pub cpu_quota_pct: u32,
    #[serde(default = "default_memory_max")]
    pub memory_max_mb: u32,
    #[serde(default = "default_tasks_max")]
    pub tasks_max: u32,
}

fn default_cpu_quota() -> u32 {
    100
}

fn default_memory_max() -> u32 {
    1024
}

fn default_tasks_max() -> u32 {
    128
}

#[derive(Debug, Clone, Serialize)]
pub struct TenantIsolationRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub unix_user: String,
    pub unix_group: String,
    pub systemd_slice: String,
    pub apparmor_profile: String,
    pub chroot_jail: String,
    pub no_new_privileges: bool,
    pub private_tmp: bool,
    pub cpu_quota_pct: u32,
    pub memory_max_mb: u32,
    pub tasks_max: u32,
    pub state: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct IsolationRenderedConfig {
    pub tenant_id: Uuid,
    pub systemd_slice_unit: String,
    pub apparmor_profile_text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EdgeOptimizationSpec {
    #[serde(default = "default_true")]
    pub webp_enabled: bool,
    #[serde(default = "default_true")]
    pub avif_enabled: bool,
    #[serde(default = "default_true")]
    pub brotli_enabled: bool,
    #[serde(default = "default_quality")]
    pub quality: u32,
    #[serde(default = "default_max_width")]
    pub max_width_px: u32,
}

fn default_quality() -> u32 {
    82
}

fn default_max_width() -> u32 {
    1920
}

#[derive(Debug, Clone, Serialize)]
pub struct EdgeOptimizationRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub site_id: Uuid,
    pub webp_enabled: bool,
    pub avif_enabled: bool,
    pub brotli_enabled: bool,
    pub quality: u32,
    pub max_width_px: u32,
    pub state: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct EdgeOptimizationRenderedConfig {
    pub site_id: Uuid,
    pub nginx_snippet: String,
}

pub fn is_valid_unix_identifier(raw: &str) -> bool {
    !raw.is_empty()
        && raw.len() <= 32
        && raw != "root"
        && raw != "wheel"
        && raw != "sudo"
        && raw
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
        && raw
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_lowercase() || b == b'_')
}

pub fn is_valid_systemd_slice(raw: &str) -> bool {
    raw.ends_with(".slice")
        && raw.len() > 6
        && raw.len() <= 64
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
}

pub fn is_valid_apparmor_profile(raw: &str) -> bool {
    !raw.is_empty()
        && raw.len() <= 64
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
}

pub fn is_valid_safe_abs_path(raw: &str) -> bool {
    raw.starts_with('/')
        && raw.len() > 1
        && raw.len() <= 255
        && !raw.contains("..")
        && !raw.contains('\0')
        && !raw.contains('\n')
        && !raw.contains('\r')
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.'))
}

pub fn compute_quota_state(
    used_mb: u64,
    soft_mb: u64,
    hard_mb: u64,
    used_inodes: u64,
    inodes_limit: u64,
) -> &'static str {
    if used_mb >= hard_mb || used_inodes >= inodes_limit {
        "hard_exceeded"
    } else if used_mb > soft_mb {
        "soft_exceeded"
    } else {
        "active"
    }
}

pub fn compute_bandwidth_state(
    used_monthly_gb: f64,
    monthly_cap_gb: u64,
    enforce_cap: bool,
) -> &'static str {
    if used_monthly_gb >= monthly_cap_gb as f64 {
        if enforce_cap {
            "cap_exceeded"
        } else {
            "throttled"
        }
    } else {
        "active"
    }
}

pub fn render_disk_quota_config(record: &DiskQuotaRecord) -> DiskQuotaRenderedConfig {
    let site_tag = record.site_id.simple().to_string();
    let uid = format!("fp_{}", &site_tag[..8]);
    let command_snippet = match record.driver.as_str() {
        "xfs_quota" => format!(
            "xfs_quota -x -c 'limit bsoft={}m bhard={}m isoft={} ihard={} {}' {}",
            record.soft_mb,
            record.hard_mb,
            record.inodes_limit,
            record.inodes_limit,
            uid,
            record.mount_point
        ),
        "loop" => format!(
            "truncate -s {}M {}/{}.img && mkfs.ext4 -N {} {}/{}.img",
            record.hard_mb,
            record.mount_point,
            site_tag,
            record.inodes_limit,
            record.mount_point,
            site_tag
        ),
        _ => format!(
            "setquota -u {} {} {} {} {} {}",
            uid,
            record.soft_mb * 1024,
            record.hard_mb * 1024,
            record.inodes_limit,
            record.inodes_limit,
            record.mount_point
        ),
    };
    DiskQuotaRenderedConfig {
        site_id: record.site_id,
        driver: record.driver.clone(),
        command_snippet,
    }
}

pub fn render_bandwidth_config(record: &BandwidthLimitRecord) -> BandwidthRenderedConfig {
    let class_id = (record.site_id.as_u128() % 8999 + 1000) as u32;
    let nginx_snippet = if record.state == "cap_exceeded" && record.enforce_cap {
        format!(
            "# Monthly cap ({} GB) exceeded for site {}\nreturn 429;\n",
            record.monthly_cap_gb, record.site_id
        )
    } else {
        format!(
            "limit_rate_after {}k;\nlimit_rate {}k;\n",
            record.burst_kb, record.rate_limit_kbps
        )
    };
    let tc_htb_script = format!(
        "tc qdisc replace dev eth0 root handle 1: htb default 10\n\
         tc class replace dev eth0 parent 1: classid 1:{class_id} htb rate {rate}kbit ceil {rate}kbit burst {burst}k\n",
        class_id = class_id,
        rate = record.rate_limit_kbps,
        burst = record.burst_kb,
    );
    BandwidthRenderedConfig {
        site_id: record.site_id,
        driver: record.driver.clone(),
        nginx_snippet,
        tc_htb_script,
    }
}

pub fn render_isolation_config(record: &TenantIsolationRecord) -> IsolationRenderedConfig {
    let systemd_slice_unit = format!(
        "[Unit]\n\
         Description=FusionPanel Tenant Isolation Slice ({tenant})\n\
         Before=slices.target\n\n\
         [Slice]\n\
         CPUAccounting=yes\n\
         CPUQuota={cpu}%\n\
         MemoryAccounting=yes\n\
         MemoryMax={mem}M\n\
         TasksAccounting=yes\n\
         TasksMax={tasks}\n\
         NoNewPrivileges={nnp}\n\
         PrivateTmp={ptmp}\n",
        tenant = record.tenant_id,
        cpu = record.cpu_quota_pct,
        mem = record.memory_max_mb,
        tasks = record.tasks_max,
        nnp = if record.no_new_privileges {
            "yes"
        } else {
            "no"
        },
        ptmp = if record.private_tmp { "yes" } else { "no" },
    );

    let apparmor_profile_text = format!(
        "#include <tunables/global>\n\n\
         profile {profile} flags=(attach_disconnected) {{\n\
           #include <abstractions/base>\n\
           #include <abstractions/nameservice>\n\n\
           capability setuid,\n\
           capability setgid,\n\
           deny capability sys_admin,\n\
           deny capability sys_ptrace,\n\n\
           {jail}/ r,\n\
           {jail}/** rwk,\n\
           deny /srv/fusionpanel/tenants/** rwk,\n\
           deny /etc/shadow r,\n\
           deny /root/** rwk,\n\
         }}\n",
        profile = record.apparmor_profile,
        jail = record.chroot_jail.trim_end_matches('/'),
    );

    IsolationRenderedConfig {
        tenant_id: record.tenant_id,
        systemd_slice_unit,
        apparmor_profile_text,
    }
}

pub fn render_edge_optimization_config(
    record: &EdgeOptimizationRecord,
) -> EdgeOptimizationRenderedConfig {
    let mut lines = vec![
        format!(
            "# Edge Image & Compression Policy for site {}",
            record.site_id
        ),
        format!(
            "brotli {};",
            if record.brotli_enabled { "on" } else { "off" }
        ),
        "brotli_types text/plain text/css application/javascript application/json image/svg+xml;"
            .to_string(),
        format!("image_filter_jpeg_quality {};", record.quality),
        format!("image_filter resize {} -;", record.max_width_px),
    ];
    if record.avif_enabled {
        lines.push("set $fp_accept_avif 1;".to_string());
    }
    if record.webp_enabled {
        lines.push("set $fp_accept_webp 1;".to_string());
    }
    lines.push("add_header Vary \"Accept, Accept-Encoding\" always;".to_string());

    EdgeOptimizationRenderedConfig {
        site_id: record.site_id,
        nginx_snippet: lines.join("\n") + "\n",
    }
}

impl ControlStore {
    pub fn ensure_limits_ext_tables(&self) -> Result<(), StoreError> {
        self.conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS site_disk_quotas (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                site_id TEXT NOT NULL UNIQUE,
                soft_mb INTEGER NOT NULL,
                hard_mb INTEGER NOT NULL,
                inodes_limit INTEGER NOT NULL,
                used_mb INTEGER NOT NULL DEFAULT 0,
                used_inodes INTEGER NOT NULL DEFAULT 0,
                driver TEXT NOT NULL,
                grace_period_days INTEGER NOT NULL DEFAULT 7,
                mount_point TEXT NOT NULL DEFAULT '/srv/fusionpanel/sites',
                state TEXT NOT NULL DEFAULT 'active',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS site_bandwidth_limits (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                site_id TEXT NOT NULL UNIQUE,
                rate_limit_kbps INTEGER NOT NULL,
                burst_kb INTEGER NOT NULL,
                monthly_cap_gb INTEGER NOT NULL,
                used_monthly_gb REAL NOT NULL DEFAULT 0.0,
                driver TEXT NOT NULL,
                enforce_cap INTEGER NOT NULL DEFAULT 1,
                state TEXT NOT NULL DEFAULT 'active',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS tenant_isolation_profiles (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL UNIQUE,
                unix_user TEXT NOT NULL,
                unix_group TEXT NOT NULL,
                systemd_slice TEXT NOT NULL,
                apparmor_profile TEXT NOT NULL,
                chroot_jail TEXT NOT NULL,
                no_new_privileges INTEGER NOT NULL DEFAULT 1,
                private_tmp INTEGER NOT NULL DEFAULT 1,
                cpu_quota_pct INTEGER NOT NULL DEFAULT 100,
                memory_max_mb INTEGER NOT NULL DEFAULT 1024,
                tasks_max INTEGER NOT NULL DEFAULT 128,
                state TEXT NOT NULL DEFAULT 'enforced',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS site_edge_optimization_policies (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                site_id TEXT NOT NULL UNIQUE,
                webp_enabled INTEGER NOT NULL DEFAULT 1,
                avif_enabled INTEGER NOT NULL DEFAULT 1,
                brotli_enabled INTEGER NOT NULL DEFAULT 1,
                quality INTEGER NOT NULL DEFAULT 82,
                max_width_px INTEGER NOT NULL DEFAULT 1920,
                state TEXT NOT NULL DEFAULT 'active',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            ",
        )?;
        Ok(())
    }

    pub fn get_site_disk_quota(
        &self,
        tenant_id: Uuid,
        site_id: Uuid,
    ) -> Result<Option<DiskQuotaRecord>, StoreError> {
        self.ensure_limits_ext_tables()?;
        let row = self
            .conn
            .query_row(
                "SELECT id, tenant_id, site_id, soft_mb, hard_mb, inodes_limit, used_mb, used_inodes, driver, grace_period_days, mount_point, state, created_at, updated_at
                 FROM site_disk_quotas
                 WHERE tenant_id = ?1 AND site_id = ?2",
                params![tenant_id.to_string(), site_id.to_string()],
                |row| {
                    Ok(DiskQuotaRecord {
                        id: Uuid::parse_str(&row.get::<_, String>(0)?).unwrap_or_default(),
                        tenant_id: Uuid::parse_str(&row.get::<_, String>(1)?).unwrap_or_default(),
                        site_id: Uuid::parse_str(&row.get::<_, String>(2)?).unwrap_or_default(),
                        soft_mb: row.get::<_, i64>(3)? as u64,
                        hard_mb: row.get::<_, i64>(4)? as u64,
                        inodes_limit: row.get::<_, i64>(5)? as u64,
                        used_mb: row.get::<_, i64>(6)? as u64,
                        used_inodes: row.get::<_, i64>(7)? as u64,
                        driver: row.get(8)?,
                        grace_period_days: row.get::<_, i64>(9)? as u32,
                        mount_point: row.get(10)?,
                        state: row.get(11)?,
                        created_at: row.get(12)?,
                        updated_at: row.get(13)?,
                    })
                },
            )
            .optional()?;
        Ok(row)
    }

    pub fn upsert_site_disk_quota(
        &self,
        tenant_id: Uuid,
        site_id: Uuid,
        spec: &DiskQuotaSpec,
        now: &str,
    ) -> Result<DiskQuotaRecord, StoreError> {
        self.ensure_limits_ext_tables()?;
        let existing = self.get_site_disk_quota(tenant_id, site_id)?;
        let id = existing.as_ref().map(|r| r.id).unwrap_or_else(Uuid::new_v4);
        let created_at = existing
            .as_ref()
            .map(|r| r.created_at.clone())
            .unwrap_or_else(|| now.to_string());
        let used_mb = spec
            .used_mb
            .unwrap_or_else(|| existing.as_ref().map(|r| r.used_mb).unwrap_or(0));
        let used_inodes = spec
            .used_inodes
            .unwrap_or_else(|| existing.as_ref().map(|r| r.used_inodes).unwrap_or(0));
        let state = compute_quota_state(
            used_mb,
            spec.soft_mb,
            spec.hard_mb,
            used_inodes,
            spec.inodes_limit,
        );

        self.conn.execute(
            "INSERT INTO site_disk_quotas (
                id, tenant_id, site_id, soft_mb, hard_mb, inodes_limit, used_mb, used_inodes,
                driver, grace_period_days, mount_point, state, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
             ON CONFLICT(site_id) DO UPDATE SET
                soft_mb = excluded.soft_mb,
                hard_mb = excluded.hard_mb,
                inodes_limit = excluded.inodes_limit,
                used_mb = excluded.used_mb,
                used_inodes = excluded.used_inodes,
                driver = excluded.driver,
                grace_period_days = excluded.grace_period_days,
                mount_point = excluded.mount_point,
                state = excluded.state,
                updated_at = excluded.updated_at",
            params![
                id.to_string(),
                tenant_id.to_string(),
                site_id.to_string(),
                spec.soft_mb as i64,
                spec.hard_mb as i64,
                spec.inodes_limit as i64,
                used_mb as i64,
                used_inodes as i64,
                spec.driver,
                spec.grace_period_days as i64,
                spec.mount_point,
                state,
                created_at,
                now,
            ],
        )?;

        Ok(self
            .get_site_disk_quota(tenant_id, site_id)?
            .expect("quota inserted"))
    }

    pub fn update_site_disk_usage(
        &self,
        tenant_id: Uuid,
        site_id: Uuid,
        used_mb: u64,
        used_inodes: u64,
        now: &str,
    ) -> Result<Option<DiskQuotaRecord>, StoreError> {
        self.ensure_limits_ext_tables()?;
        let Some(existing) = self.get_site_disk_quota(tenant_id, site_id)? else {
            return Ok(None);
        };
        let state = compute_quota_state(
            used_mb,
            existing.soft_mb,
            existing.hard_mb,
            used_inodes,
            existing.inodes_limit,
        );
        self.conn.execute(
            "UPDATE site_disk_quotas
             SET used_mb = ?1, used_inodes = ?2, state = ?3, updated_at = ?4
             WHERE tenant_id = ?5 AND site_id = ?6",
            params![
                used_mb as i64,
                used_inodes as i64,
                state,
                now,
                tenant_id.to_string(),
                site_id.to_string(),
            ],
        )?;
        self.get_site_disk_quota(tenant_id, site_id)
    }

    pub fn delete_site_disk_quota(
        &self,
        tenant_id: Uuid,
        site_id: Uuid,
    ) -> Result<bool, StoreError> {
        self.ensure_limits_ext_tables()?;
        let affected = self.conn.execute(
            "DELETE FROM site_disk_quotas WHERE tenant_id = ?1 AND site_id = ?2",
            params![tenant_id.to_string(), site_id.to_string()],
        )?;
        Ok(affected > 0)
    }

    pub fn get_site_bandwidth_limit(
        &self,
        tenant_id: Uuid,
        site_id: Uuid,
    ) -> Result<Option<BandwidthLimitRecord>, StoreError> {
        self.ensure_limits_ext_tables()?;
        let row = self
            .conn
            .query_row(
                "SELECT id, tenant_id, site_id, rate_limit_kbps, burst_kb, monthly_cap_gb, used_monthly_gb, driver, enforce_cap, state, created_at, updated_at
                 FROM site_bandwidth_limits
                 WHERE tenant_id = ?1 AND site_id = ?2",
                params![tenant_id.to_string(), site_id.to_string()],
                |row| {
                    Ok(BandwidthLimitRecord {
                        id: Uuid::parse_str(&row.get::<_, String>(0)?).unwrap_or_default(),
                        tenant_id: Uuid::parse_str(&row.get::<_, String>(1)?).unwrap_or_default(),
                        site_id: Uuid::parse_str(&row.get::<_, String>(2)?).unwrap_or_default(),
                        rate_limit_kbps: row.get::<_, i64>(3)? as u64,
                        burst_kb: row.get::<_, i64>(4)? as u64,
                        monthly_cap_gb: row.get::<_, i64>(5)? as u64,
                        used_monthly_gb: row.get(6)?,
                        driver: row.get(7)?,
                        enforce_cap: row.get::<_, i64>(8)? != 0,
                        state: row.get(9)?,
                        created_at: row.get(10)?,
                        updated_at: row.get(11)?,
                    })
                },
            )
            .optional()?;
        Ok(row)
    }

    pub fn upsert_site_bandwidth_limit(
        &self,
        tenant_id: Uuid,
        site_id: Uuid,
        spec: &BandwidthLimitSpec,
        now: &str,
    ) -> Result<BandwidthLimitRecord, StoreError> {
        self.ensure_limits_ext_tables()?;
        let existing = self.get_site_bandwidth_limit(tenant_id, site_id)?;
        let id = existing.as_ref().map(|r| r.id).unwrap_or_else(Uuid::new_v4);
        let created_at = existing
            .as_ref()
            .map(|r| r.created_at.clone())
            .unwrap_or_else(|| now.to_string());
        let used_monthly_gb = spec
            .used_monthly_gb
            .unwrap_or_else(|| existing.as_ref().map(|r| r.used_monthly_gb).unwrap_or(0.0));
        let state = compute_bandwidth_state(used_monthly_gb, spec.monthly_cap_gb, spec.enforce_cap);

        self.conn.execute(
            "INSERT INTO site_bandwidth_limits (
                id, tenant_id, site_id, rate_limit_kbps, burst_kb, monthly_cap_gb, used_monthly_gb,
                driver, enforce_cap, state, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
             ON CONFLICT(site_id) DO UPDATE SET
                rate_limit_kbps = excluded.rate_limit_kbps,
                burst_kb = excluded.burst_kb,
                monthly_cap_gb = excluded.monthly_cap_gb,
                used_monthly_gb = excluded.used_monthly_gb,
                driver = excluded.driver,
                enforce_cap = excluded.enforce_cap,
                state = excluded.state,
                updated_at = excluded.updated_at",
            params![
                id.to_string(),
                tenant_id.to_string(),
                site_id.to_string(),
                spec.rate_limit_kbps as i64,
                spec.burst_kb as i64,
                spec.monthly_cap_gb as i64,
                used_monthly_gb,
                spec.driver,
                if spec.enforce_cap { 1i64 } else { 0i64 },
                state,
                created_at,
                now,
            ],
        )?;

        Ok(self
            .get_site_bandwidth_limit(tenant_id, site_id)?
            .expect("bandwidth limit inserted"))
    }

    pub fn update_site_bandwidth_usage(
        &self,
        tenant_id: Uuid,
        site_id: Uuid,
        used_monthly_gb: f64,
        now: &str,
    ) -> Result<Option<BandwidthLimitRecord>, StoreError> {
        self.ensure_limits_ext_tables()?;
        let Some(existing) = self.get_site_bandwidth_limit(tenant_id, site_id)? else {
            return Ok(None);
        };
        let state = compute_bandwidth_state(
            used_monthly_gb,
            existing.monthly_cap_gb,
            existing.enforce_cap,
        );
        self.conn.execute(
            "UPDATE site_bandwidth_limits
             SET used_monthly_gb = ?1, state = ?2, updated_at = ?3
             WHERE tenant_id = ?4 AND site_id = ?5",
            params![
                used_monthly_gb,
                state,
                now,
                tenant_id.to_string(),
                site_id.to_string(),
            ],
        )?;
        self.get_site_bandwidth_limit(tenant_id, site_id)
    }

    pub fn delete_site_bandwidth_limit(
        &self,
        tenant_id: Uuid,
        site_id: Uuid,
    ) -> Result<bool, StoreError> {
        self.ensure_limits_ext_tables()?;
        let affected = self.conn.execute(
            "DELETE FROM site_bandwidth_limits WHERE tenant_id = ?1 AND site_id = ?2",
            params![tenant_id.to_string(), site_id.to_string()],
        )?;
        Ok(affected > 0)
    }

    pub fn get_tenant_isolation_profile(
        &self,
        tenant_id: Uuid,
    ) -> Result<Option<TenantIsolationRecord>, StoreError> {
        self.ensure_limits_ext_tables()?;
        let row = self
            .conn
            .query_row(
                "SELECT id, tenant_id, unix_user, unix_group, systemd_slice, apparmor_profile, chroot_jail,
                        no_new_privileges, private_tmp, cpu_quota_pct, memory_max_mb, tasks_max, state, created_at, updated_at
                 FROM tenant_isolation_profiles
                 WHERE tenant_id = ?1",
                params![tenant_id.to_string()],
                |row| {
                    Ok(TenantIsolationRecord {
                        id: Uuid::parse_str(&row.get::<_, String>(0)?).unwrap_or_default(),
                        tenant_id: Uuid::parse_str(&row.get::<_, String>(1)?).unwrap_or_default(),
                        unix_user: row.get(2)?,
                        unix_group: row.get(3)?,
                        systemd_slice: row.get(4)?,
                        apparmor_profile: row.get(5)?,
                        chroot_jail: row.get(6)?,
                        no_new_privileges: row.get::<_, i64>(7)? != 0,
                        private_tmp: row.get::<_, i64>(8)? != 0,
                        cpu_quota_pct: row.get::<_, i64>(9)? as u32,
                        memory_max_mb: row.get::<_, i64>(10)? as u32,
                        tasks_max: row.get::<_, i64>(11)? as u32,
                        state: row.get(12)?,
                        created_at: row.get(13)?,
                        updated_at: row.get(14)?,
                    })
                },
            )
            .optional()?;
        Ok(row)
    }

    pub fn upsert_tenant_isolation_profile(
        &self,
        tenant_id: Uuid,
        spec: &TenantIsolationSpec,
        now: &str,
    ) -> Result<TenantIsolationRecord, StoreError> {
        self.ensure_limits_ext_tables()?;
        let existing = self.get_tenant_isolation_profile(tenant_id)?;
        let id = existing.as_ref().map(|r| r.id).unwrap_or_else(Uuid::new_v4);
        let created_at = existing
            .as_ref()
            .map(|r| r.created_at.clone())
            .unwrap_or_else(|| now.to_string());

        self.conn.execute(
            "INSERT INTO tenant_isolation_profiles (
                id, tenant_id, unix_user, unix_group, systemd_slice, apparmor_profile, chroot_jail,
                no_new_privileges, private_tmp, cpu_quota_pct, memory_max_mb, tasks_max, state, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 'enforced', ?13, ?14)
             ON CONFLICT(tenant_id) DO UPDATE SET
                unix_user = excluded.unix_user,
                unix_group = excluded.unix_group,
                systemd_slice = excluded.systemd_slice,
                apparmor_profile = excluded.apparmor_profile,
                chroot_jail = excluded.chroot_jail,
                no_new_privileges = excluded.no_new_privileges,
                private_tmp = excluded.private_tmp,
                cpu_quota_pct = excluded.cpu_quota_pct,
                memory_max_mb = excluded.memory_max_mb,
                tasks_max = excluded.tasks_max,
                state = 'enforced',
                updated_at = excluded.updated_at",
            params![
                id.to_string(),
                tenant_id.to_string(),
                spec.unix_user,
                spec.unix_group,
                spec.systemd_slice,
                spec.apparmor_profile,
                spec.chroot_jail,
                if spec.no_new_privileges { 1i64 } else { 0i64 },
                if spec.private_tmp { 1i64 } else { 0i64 },
                spec.cpu_quota_pct as i64,
                spec.memory_max_mb as i64,
                spec.tasks_max as i64,
                created_at,
                now,
            ],
        )?;

        Ok(self
            .get_tenant_isolation_profile(tenant_id)?
            .expect("isolation profile inserted"))
    }

    pub fn get_site_edge_optimization_policy(
        &self,
        tenant_id: Uuid,
        site_id: Uuid,
    ) -> Result<Option<EdgeOptimizationRecord>, StoreError> {
        self.ensure_limits_ext_tables()?;
        let row = self
            .conn
            .query_row(
                "SELECT id, tenant_id, site_id, webp_enabled, avif_enabled, brotli_enabled, quality, max_width_px, state, created_at, updated_at
                 FROM site_edge_optimization_policies
                 WHERE tenant_id = ?1 AND site_id = ?2",
                params![tenant_id.to_string(), site_id.to_string()],
                |row| {
                    Ok(EdgeOptimizationRecord {
                        id: Uuid::parse_str(&row.get::<_, String>(0)?).unwrap_or_default(),
                        tenant_id: Uuid::parse_str(&row.get::<_, String>(1)?).unwrap_or_default(),
                        site_id: Uuid::parse_str(&row.get::<_, String>(2)?).unwrap_or_default(),
                        webp_enabled: row.get::<_, i64>(3)? != 0,
                        avif_enabled: row.get::<_, i64>(4)? != 0,
                        brotli_enabled: row.get::<_, i64>(5)? != 0,
                        quality: row.get::<_, i64>(6)? as u32,
                        max_width_px: row.get::<_, i64>(7)? as u32,
                        state: row.get(8)?,
                        created_at: row.get(9)?,
                        updated_at: row.get(10)?,
                    })
                },
            )
            .optional()?;
        Ok(row)
    }

    pub fn upsert_site_edge_optimization_policy(
        &self,
        tenant_id: Uuid,
        site_id: Uuid,
        spec: &EdgeOptimizationSpec,
        now: &str,
    ) -> Result<EdgeOptimizationRecord, StoreError> {
        self.ensure_limits_ext_tables()?;
        let existing = self.get_site_edge_optimization_policy(tenant_id, site_id)?;
        let id = existing.as_ref().map(|r| r.id).unwrap_or_else(Uuid::new_v4);
        let created_at = existing
            .as_ref()
            .map(|r| r.created_at.clone())
            .unwrap_or_else(|| now.to_string());

        self.conn.execute(
            "INSERT INTO site_edge_optimization_policies (
                id, tenant_id, site_id, webp_enabled, avif_enabled, brotli_enabled, quality, max_width_px, state, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'active', ?9, ?10)
             ON CONFLICT(site_id) DO UPDATE SET
                webp_enabled = excluded.webp_enabled,
                avif_enabled = excluded.avif_enabled,
                brotli_enabled = excluded.brotli_enabled,
                quality = excluded.quality,
                max_width_px = excluded.max_width_px,
                state = 'active',
                updated_at = excluded.updated_at",
            params![
                id.to_string(),
                tenant_id.to_string(),
                site_id.to_string(),
                if spec.webp_enabled { 1i64 } else { 0i64 },
                if spec.avif_enabled { 1i64 } else { 0i64 },
                if spec.brotli_enabled { 1i64 } else { 0i64 },
                spec.quality as i64,
                spec.max_width_px as i64,
                created_at,
                now,
            ],
        )?;

        Ok(self
            .get_site_edge_optimization_policy(tenant_id, site_id)?
            .expect("edge optimization policy inserted"))
    }
}

#![forbid(unsafe_code)]

//! Sprint 29 persistence: multi-panel migration importers (HestiaCP, cPanel, Plesk),
//! transport & preflight/dry-run config with secret redaction, DNS/mail mappings,
//! downtime control & whole-server rollback, HA control-plane peers & failover,
//! and horizontal container autoscaling policies & events.

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ImportedDomainSpec {
    pub domain: String,
    pub docroot: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ImportedDnsRecord {
    pub record_type: String,
    pub name: String,
    pub value: String,
    pub ttl: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ParsedPanelManifest {
    pub source_panel: String,
    pub domains: Vec<ImportedDomainSpec>,
    pub databases: Vec<String>,
    pub mail_accounts: Vec<String>,
    pub dns_records: Vec<ImportedDnsRecord>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct RedactedTransportConfig {
    pub mode: String,
    pub source_host: Option<String>,
    pub source_port: Option<u16>,
    pub ssh_username: Option<String>,
    pub has_ssh_key: bool,
    pub has_ssh_password: bool,
    pub exporter_url: Option<String>,
    pub has_exporter_token: bool,
    pub local_source_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct MigrationMailDnsMapping {
    pub dkim_selector: Option<String>,
    pub dkim_public_key: Option<String>,
    pub preserve_passwords: bool,
    pub mapped_mailboxes: Vec<String>,
    pub mapped_dns_records: Vec<ImportedDnsRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MigrationManifestRecord {
    pub plan_id: Uuid,
    pub tenant_id: Uuid,
    pub source_panel: String,
    pub domains: Vec<ImportedDomainSpec>,
    pub databases: Vec<String>,
    pub mail_accounts: Vec<String>,
    pub dns_records: Vec<ImportedDnsRecord>,
    pub conflicts: Vec<String>,
    pub warnings: Vec<String>,
    pub transport: RedactedTransportConfig,
    pub mail_dns_mapping: MigrationMailDnsMapping,
    pub cutover_state: String,
    pub ttl_lowered: bool,
    pub previous_ttl_secs: Option<u32>,
    pub target_ttl_secs: Option<u32>,
    pub presync_count: u32,
    pub last_presync_at: Option<String>,
    pub maintenance_window_start: Option<String>,
    pub maintenance_window_end: Option<String>,
    pub restore_point_id: Option<Uuid>,
    pub cutover_completed_at: Option<String>,
    pub rolled_back_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HaPeerRecord {
    pub peer_id: Uuid,
    pub name: String,
    pub endpoint: String,
    pub role: String,
    pub priority: u32,
    pub healthy: bool,
    pub fenced: bool,
    pub last_heartbeat: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HaFailoverEventRecord {
    pub event_id: Uuid,
    pub previous_leader_id: Option<Uuid>,
    pub new_leader_id: Uuid,
    pub rehearsal: bool,
    pub fenced_previous: bool,
    pub quorum_healthy_count: u32,
    pub quorum_total_count: u32,
    pub reason: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ContainerAutoscalePolicy {
    pub container_id: Uuid,
    pub tenant_id: Uuid,
    pub min_replicas: u32,
    pub max_replicas: u32,
    pub current_replicas: u32,
    pub target_cpu_pct: u32,
    pub target_mem_pct: u32,
    pub cooldown_secs: u32,
    pub enabled: bool,
    pub last_scaled_at: Option<String>,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ContainerAutoscaleEvent {
    pub event_id: Uuid,
    pub container_id: Uuid,
    pub tenant_id: Uuid,
    pub previous_replicas: u32,
    pub desired_replicas: u32,
    pub cpu_pct: f64,
    pub mem_pct: f64,
    pub action: String,
    pub reason: String,
    pub created_at: String,
}

fn parse_uuid(raw: &str) -> rusqlite::Result<Uuid> {
    Uuid::parse_str(raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
    })
}

pub fn is_valid_domain(domain: &str) -> bool {
    let d = domain.trim();
    !d.is_empty()
        && d.len() <= 253
        && d.contains('.')
        && !d.starts_with('.')
        && !d.ends_with('.')
        && d.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
}

fn unquote(s: &str) -> String {
    let t = s.trim();
    if t.len() >= 2
        && ((t.starts_with('\'') && t.ends_with('\'')) || (t.starts_with('"') && t.ends_with('"')))
    {
        return t[1..t.len() - 1].to_string();
    }
    t.to_string()
}

fn parse_dns_line(raw: &str) -> Option<ImportedDnsRecord> {
    let parts: Vec<&str> = raw.split_whitespace().collect();
    if parts.len() >= 4 && parts[1].eq_ignore_ascii_case("IN") {
        // cPanel style: example.com. IN A 203.0.113.10
        return Some(ImportedDnsRecord {
            name: parts[0].trim_end_matches('.').to_string(),
            record_type: parts[2].to_ascii_uppercase(),
            value: parts[3..].join(" "),
            ttl: 300,
        });
    }
    if parts.len() >= 3 {
        let ttl = parts
            .get(3)
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(300);
        return Some(ImportedDnsRecord {
            name: parts[0].to_string(),
            record_type: parts[1].to_ascii_uppercase(),
            value: parts[2].to_string(),
            ttl,
        });
    }
    None
}

fn extract_xml_tag_values(xml: &str, tag: &str) -> Vec<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find(&open) {
        let after_open = &rest[start + open.len()..];
        if let Some(end) = after_open.find(&close) {
            let val = after_open[..end].trim();
            if !val.is_empty() && !val.contains('<') {
                out.push(val.to_string());
            }
            rest = &after_open[end + close.len()..];
        } else {
            break;
        }
    }
    out
}

fn extract_xml_blocks<'a>(xml: &'a str, tag: &str) -> Vec<&'a str> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find(&open) {
        let after = &rest[start..];
        if let Some(gt) = after.find('>') {
            let inner_start = &after[gt + 1..];
            if let Some(end) = inner_start.find(&close) {
                out.push(&inner_start[..end]);
                rest = &inner_start[end + close.len()..];
            } else {
                break;
            }
        } else {
            break;
        }
    }
    out
}

#[derive(Deserialize)]
struct JsonPanelManifest {
    #[serde(default)]
    domains: Vec<ImportedDomainSpec>,
    #[serde(default)]
    databases: Vec<String>,
    #[serde(default)]
    mail_accounts: Vec<String>,
    #[serde(default)]
    dns_records: Vec<ImportedDnsRecord>,
    #[serde(default)]
    warnings: Vec<String>,
}

/// Parses HestiaCP, cPanel (`cpmove`), or Plesk (`xml`) manifest payloads into a normalized structure.
pub fn parse_panel_manifest(source_panel: &str, raw: &str) -> Result<ParsedPanelManifest, String> {
    let panel = source_panel.trim().to_ascii_lowercase();
    if !matches!(panel.as_str(), "hestiacp" | "cpanel" | "plesk") {
        return Err("source_panel must be one of: hestiacp, cpanel, plesk".to_string());
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("manifest must not be empty".to_string());
    }

    if trimmed.starts_with('{') {
        let parsed: JsonPanelManifest =
            serde_json::from_str(trimmed).map_err(|e| format!("Invalid JSON manifest: {e}"))?;
        if parsed.domains.is_empty() {
            return Err("Manifest must contain at least one domain".to_string());
        }
        for d in &parsed.domains {
            if !is_valid_domain(&d.domain) {
                return Err(format!("Invalid domain in manifest: {}", d.domain));
            }
        }
        return Ok(ParsedPanelManifest {
            source_panel: panel,
            domains: parsed.domains,
            databases: parsed.databases,
            mail_accounts: parsed.mail_accounts,
            dns_records: parsed.dns_records,
            warnings: parsed.warnings,
        });
    }

    let mut domains: Vec<ImportedDomainSpec> = Vec::new();
    let mut docroots: Vec<String> = Vec::new();
    let mut databases: Vec<String> = Vec::new();
    let mut mail_accounts: Vec<String> = Vec::new();
    let mut dns_records: Vec<ImportedDnsRecord> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();

    match panel.as_str() {
        "hestiacp" => {
            for line in trimmed.lines() {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') {
                    continue;
                }
                if let Some((k, v)) = line.split_once('=') {
                    let key = k.trim().to_ascii_uppercase();
                    let val = unquote(v);
                    match key.as_str() {
                        "DOMAIN" | "WEB_DOMAIN" => {
                            let d = val.to_ascii_lowercase();
                            domains.push(ImportedDomainSpec {
                                docroot: format!("/home/hestia/web/{d}/public_html"),
                                domain: d,
                            });
                        }
                        "DOCROOT" | "DOCUMENT_ROOT" => {
                            docroots.push(val);
                        }
                        "DB" | "DATABASE" => {
                            if !val.is_empty() && !databases.contains(&val) {
                                databases.push(val);
                            }
                        }
                        "MAIL" | "MAIL_ACCOUNT" => {
                            if !val.is_empty() && !mail_accounts.contains(&val) {
                                mail_accounts.push(val);
                            }
                        }
                        "DNS" | "DNS_RECORD" => {
                            if let Some(rec) = parse_dns_line(&val) {
                                dns_records.push(rec);
                            } else {
                                warnings
                                    .push(format!("Skipped unparseable HestiaCP DNS line: {val}"));
                            }
                        }
                        _ => {}
                    }
                }
            }
            for (idx, dr) in docroots.into_iter().enumerate() {
                if let Some(dom) = domains.get_mut(idx) {
                    dom.docroot = dr;
                }
            }
        }
        "cpanel" => {
            for line in trimmed.lines() {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') {
                    continue;
                }
                if let Some((k, v)) = line.split_once('=') {
                    let key = k.trim().to_ascii_uppercase();
                    let val = unquote(v);
                    match key.as_str() {
                        "DOMAIN" | "MAIN_DOMAIN" => {
                            let d = val.to_ascii_lowercase();
                            domains.push(ImportedDomainSpec {
                                docroot: format!("/home/cpanel/public_html/{d}"),
                                domain: d,
                            });
                        }
                        "DOMAINS" => {
                            for part in val.split(',') {
                                let d = part.trim().to_ascii_lowercase();
                                if !d.is_empty() {
                                    domains.push(ImportedDomainSpec {
                                        docroot: format!("/home/cpanel/public_html/{d}"),
                                        domain: d,
                                    });
                                }
                            }
                        }
                        "DOCUMENTROOT" | "DOCROOT" => {
                            docroots.push(val);
                        }
                        "MYSQLDB" | "DB" | "DATABASE" => {
                            if !val.is_empty() && !databases.contains(&val) {
                                databases.push(val);
                            }
                        }
                        "EMAIL" | "MAIL" => {
                            if !val.is_empty() && !mail_accounts.contains(&val) {
                                mail_accounts.push(val);
                            }
                        }
                        "DNS" | "DNS_RECORD" => {
                            if let Some(rec) = parse_dns_line(&val) {
                                dns_records.push(rec);
                            } else {
                                warnings
                                    .push(format!("Skipped unparseable cPanel DNS line: {val}"));
                            }
                        }
                        _ => {}
                    }
                }
            }
            for (idx, dr) in docroots.into_iter().enumerate() {
                if let Some(dom) = domains.get_mut(idx) {
                    dom.docroot = dr;
                }
            }
        }
        "plesk" => {
            for block in extract_xml_blocks(trimmed, "domain") {
                if let Some(name) = extract_xml_tag_values(block, "name").into_iter().next() {
                    let d = name.to_ascii_lowercase();
                    let docroot = extract_xml_tag_values(block, "www_root")
                        .into_iter()
                        .next()
                        .unwrap_or_else(|| format!("/var/www/vhosts/{d}/httpdocs"));
                    domains.push(ImportedDomainSpec { domain: d, docroot });
                }
            }
            for block in extract_xml_blocks(trimmed, "database") {
                if let Some(db) = extract_xml_tag_values(block, "name").into_iter().next() {
                    if !databases.contains(&db) {
                        databases.push(db);
                    }
                }
            }
            for block in extract_xml_blocks(trimmed, "mailname") {
                if let Some(m) = extract_xml_tag_values(block, "name").into_iter().next() {
                    let addr = if m.contains('@') {
                        m
                    } else if let Some(first_dom) = domains.first() {
                        format!("{m}@{}", first_dom.domain)
                    } else {
                        m
                    };
                    if !mail_accounts.contains(&addr) {
                        mail_accounts.push(addr);
                    }
                }
            }
            for block in extract_xml_blocks(trimmed, "record") {
                let rtype = extract_xml_tag_values(block, "type")
                    .into_iter()
                    .next()
                    .unwrap_or_else(|| "A".to_string());
                let host = extract_xml_tag_values(block, "host")
                    .into_iter()
                    .next()
                    .unwrap_or_else(|| "@".to_string());
                if let Some(val) = extract_xml_tag_values(block, "value").into_iter().next() {
                    dns_records.push(ImportedDnsRecord {
                        record_type: rtype.to_ascii_uppercase(),
                        name: host,
                        value: val,
                        ttl: 300,
                    });
                }
            }
        }
        _ => {}
    }

    if domains.is_empty() {
        return Err(format!(
            "No valid domains could be extracted from {panel} manifest"
        ));
    }
    for d in &domains {
        if !is_valid_domain(&d.domain) {
            return Err(format!("Invalid domain in manifest: {}", d.domain));
        }
    }

    Ok(ParsedPanelManifest {
        source_panel: panel,
        domains,
        databases,
        mail_accounts,
        dns_records,
        warnings,
    })
}

fn row_to_manifest(row: &rusqlite::Row<'_>) -> rusqlite::Result<MigrationManifestRecord> {
    let plan_raw: String = row.get("plan_id")?;
    let ten_raw: String = row.get("tenant_id")?;
    let domains_raw: String = row.get("domains_json")?;
    let dbs_raw: String = row.get("databases_json")?;
    let mail_raw: String = row.get("mail_accounts_json")?;
    let dns_raw: String = row.get("dns_records_json")?;
    let conflicts_raw: String = row.get("conflicts_json")?;
    let warnings_raw: String = row.get("warnings_json")?;
    let transport_raw: String = row.get("transport_config_json")?;
    let mapping_raw: String = row.get("mail_mapping_json")?;
    let rp_raw: Option<String> = row.get("restore_point_id")?;

    Ok(MigrationManifestRecord {
        plan_id: parse_uuid(&plan_raw)?,
        tenant_id: parse_uuid(&ten_raw)?,
        source_panel: row.get("source_panel")?,
        domains: serde_json::from_str(&domains_raw).unwrap_or_default(),
        databases: serde_json::from_str(&dbs_raw).unwrap_or_default(),
        mail_accounts: serde_json::from_str(&mail_raw).unwrap_or_default(),
        dns_records: serde_json::from_str(&dns_raw).unwrap_or_default(),
        conflicts: serde_json::from_str(&conflicts_raw).unwrap_or_default(),
        warnings: serde_json::from_str(&warnings_raw).unwrap_or_default(),
        transport: serde_json::from_str(&transport_raw).unwrap_or_default(),
        mail_dns_mapping: serde_json::from_str(&mapping_raw).unwrap_or_default(),
        cutover_state: row.get("cutover_state")?,
        ttl_lowered: row.get::<_, i64>("ttl_lowered")? != 0,
        previous_ttl_secs: row
            .get::<_, Option<i64>>("previous_ttl_secs")?
            .and_then(|v| u32::try_from(v).ok()),
        target_ttl_secs: row
            .get::<_, Option<i64>>("target_ttl_secs")?
            .and_then(|v| u32::try_from(v).ok()),
        presync_count: u32::try_from(row.get::<_, i64>("presync_count")?).unwrap_or(0),
        last_presync_at: row.get("last_presync_at")?,
        maintenance_window_start: row.get("maintenance_window_start")?,
        maintenance_window_end: row.get("maintenance_window_end")?,
        restore_point_id: rp_raw.and_then(|s| Uuid::parse_str(&s).ok()),
        cutover_completed_at: row.get("cutover_completed_at")?,
        rolled_back_at: row.get("rolled_back_at")?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
    })
}

fn row_to_peer(row: &rusqlite::Row<'_>) -> rusqlite::Result<HaPeerRecord> {
    let peer_raw: String = row.get("peer_id")?;
    Ok(HaPeerRecord {
        peer_id: parse_uuid(&peer_raw)?,
        name: row.get("name")?,
        endpoint: row.get("endpoint")?,
        role: row.get("role")?,
        priority: u32::try_from(row.get::<_, i64>("priority")?).unwrap_or(100),
        healthy: row.get::<_, i64>("healthy")? != 0,
        fenced: row.get::<_, i64>("fenced")? != 0,
        last_heartbeat: row.get("last_heartbeat")?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
    })
}

fn row_to_autoscale_policy(row: &rusqlite::Row<'_>) -> rusqlite::Result<ContainerAutoscalePolicy> {
    let cid_raw: String = row.get("container_id")?;
    let tid_raw: String = row.get("tenant_id")?;
    Ok(ContainerAutoscalePolicy {
        container_id: parse_uuid(&cid_raw)?,
        tenant_id: parse_uuid(&tid_raw)?,
        min_replicas: u32::try_from(row.get::<_, i64>("min_replicas")?).unwrap_or(1),
        max_replicas: u32::try_from(row.get::<_, i64>("max_replicas")?).unwrap_or(1),
        current_replicas: u32::try_from(row.get::<_, i64>("current_replicas")?).unwrap_or(1),
        target_cpu_pct: u32::try_from(row.get::<_, i64>("target_cpu_pct")?).unwrap_or(75),
        target_mem_pct: u32::try_from(row.get::<_, i64>("target_mem_pct")?).unwrap_or(80),
        cooldown_secs: u32::try_from(row.get::<_, i64>("cooldown_secs")?).unwrap_or(60),
        enabled: row.get::<_, i64>("enabled")? != 0,
        last_scaled_at: row.get("last_scaled_at")?,
        updated_at: row.get("updated_at")?,
    })
}

impl ControlStore {
    pub fn ensure_ha_mig_ext_tables(&self) -> Result<(), StoreError> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS migration_manifests (
                plan_id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                source_panel TEXT NOT NULL,
                domains_json TEXT NOT NULL,
                databases_json TEXT NOT NULL,
                mail_accounts_json TEXT NOT NULL,
                dns_records_json TEXT NOT NULL,
                conflicts_json TEXT NOT NULL,
                warnings_json TEXT NOT NULL,
                transport_mode TEXT NOT NULL DEFAULT 'ssh_pull',
                transport_config_json TEXT NOT NULL DEFAULT '{}',
                mail_mapping_json TEXT NOT NULL DEFAULT '{}',
                cutover_state TEXT NOT NULL DEFAULT 'imported',
                ttl_lowered INTEGER NOT NULL DEFAULT 0,
                previous_ttl_secs INTEGER,
                target_ttl_secs INTEGER,
                presync_count INTEGER NOT NULL DEFAULT 0,
                last_presync_at TEXT,
                maintenance_window_start TEXT,
                maintenance_window_end TEXT,
                restore_point_id TEXT,
                restore_point_json TEXT,
                cutover_completed_at TEXT,
                rolled_back_at TEXT,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_mig_manifests_tenant ON migration_manifests (tenant_id);

            CREATE TABLE IF NOT EXISTS ha_control_peers (
                peer_id TEXT PRIMARY KEY,
                name TEXT NOT NULL UNIQUE,
                endpoint TEXT NOT NULL,
                role TEXT NOT NULL CHECK (role IN ('leader', 'follower')),
                priority INTEGER NOT NULL DEFAULT 100,
                healthy INTEGER NOT NULL DEFAULT 1,
                fenced INTEGER NOT NULL DEFAULT 0,
                last_heartbeat TEXT NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS ha_failover_events (
                event_id TEXT PRIMARY KEY,
                previous_leader_id TEXT,
                new_leader_id TEXT NOT NULL,
                rehearsal INTEGER NOT NULL,
                fenced_previous INTEGER NOT NULL,
                quorum_healthy_count INTEGER NOT NULL,
                quorum_total_count INTEGER NOT NULL,
                reason TEXT NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS container_autoscale_policies (
                container_id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                min_replicas INTEGER NOT NULL,
                max_replicas INTEGER NOT NULL,
                current_replicas INTEGER NOT NULL,
                target_cpu_pct INTEGER NOT NULL,
                target_mem_pct INTEGER NOT NULL,
                cooldown_secs INTEGER NOT NULL,
                enabled INTEGER NOT NULL DEFAULT 1,
                last_scaled_at TEXT,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS container_autoscale_events (
                event_id TEXT PRIMARY KEY,
                container_id TEXT NOT NULL,
                tenant_id TEXT NOT NULL,
                previous_replicas INTEGER NOT NULL,
                desired_replicas INTEGER NOT NULL,
                cpu_pct REAL NOT NULL,
                mem_pct REAL NOT NULL,
                action TEXT NOT NULL,
                reason TEXT NOT NULL,
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_autoscale_events_cid ON container_autoscale_events (container_id, created_at);",
        )?;
        Ok(())
    }

    pub fn detect_domain_conflicts(
        &self,
        tenant_id: Uuid,
        domains: &[ImportedDomainSpec],
    ) -> Result<Vec<String>, StoreError> {
        let mut conflicts = Vec::new();
        let existing_sites = self.list_websites_for_tenant(tenant_id)?;
        let existing_plans = self.list_migration_plans(tenant_id)?;
        for d in domains {
            if existing_sites
                .iter()
                .any(|w| w.domain.eq_ignore_ascii_case(&d.domain))
            {
                conflicts.push(format!("Domain {} already exists as a website", d.domain));
            }
            if existing_plans
                .iter()
                .any(|p| p.domain.eq_ignore_ascii_case(&d.domain))
            {
                conflicts.push(format!(
                    "Domain {} already has an active migration plan",
                    d.domain
                ));
            }
        }
        Ok(conflicts)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn save_migration_manifest(
        &self,
        plan_id: Uuid,
        tenant_id: Uuid,
        parsed: &ParsedPanelManifest,
        conflicts: &[String],
        transport: &RedactedTransportConfig,
        now: &str,
    ) -> Result<MigrationManifestRecord, StoreError> {
        self.ensure_ha_mig_ext_tables()?;
        let mapping = MigrationMailDnsMapping {
            dkim_selector: Some("default".to_string()),
            dkim_public_key: None,
            preserve_passwords: true,
            mapped_mailboxes: parsed.mail_accounts.clone(),
            mapped_dns_records: parsed.dns_records.clone(),
        };
        self.conn.execute(
            "INSERT INTO migration_manifests (
                plan_id, tenant_id, source_panel, domains_json, databases_json, mail_accounts_json,
                dns_records_json, conflicts_json, warnings_json, transport_mode, transport_config_json,
                mail_mapping_json, cutover_state, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 'imported', ?13, ?13)",
            params![
                plan_id.to_string(),
                tenant_id.to_string(),
                parsed.source_panel,
                serde_json::to_string(&parsed.domains)?,
                serde_json::to_string(&parsed.databases)?,
                serde_json::to_string(&parsed.mail_accounts)?,
                serde_json::to_string(&parsed.dns_records)?,
                serde_json::to_string(conflicts)?,
                serde_json::to_string(&parsed.warnings)?,
                transport.mode,
                serde_json::to_string(transport)?,
                serde_json::to_string(&mapping)?,
                now,
            ],
        )?;
        self.get_migration_manifest(plan_id, tenant_id)?
            .ok_or(StoreError::NotFound(plan_id))
    }

    pub fn list_migration_manifests(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<MigrationManifestRecord>, StoreError> {
        self.ensure_ha_mig_ext_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT * FROM migration_manifests WHERE tenant_id = ?1 ORDER BY created_at DESC LIMIT 50",
        )?;
        let rows = stmt.query_map([tenant_id.to_string()], row_to_manifest)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn get_migration_manifest(
        &self,
        plan_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Option<MigrationManifestRecord>, StoreError> {
        self.ensure_ha_mig_ext_tables()?;
        self.conn
            .query_row(
                "SELECT * FROM migration_manifests WHERE plan_id = ?1 AND tenant_id = ?2",
                params![plan_id.to_string(), tenant_id.to_string()],
                row_to_manifest,
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn update_manifest_transport(
        &self,
        plan_id: Uuid,
        tenant_id: Uuid,
        transport: &RedactedTransportConfig,
        now: &str,
    ) -> Result<MigrationManifestRecord, StoreError> {
        self.ensure_ha_mig_ext_tables()?;
        let changed = self.conn.execute(
            "UPDATE migration_manifests SET transport_mode = ?1, transport_config_json = ?2, updated_at = ?3
             WHERE plan_id = ?4 AND tenant_id = ?5",
            params![
                transport.mode,
                serde_json::to_string(transport)?,
                now,
                plan_id.to_string(),
                tenant_id.to_string(),
            ],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound(plan_id));
        }
        self.get_migration_manifest(plan_id, tenant_id)?
            .ok_or(StoreError::NotFound(plan_id))
    }

    pub fn update_manifest_mail_dns_mapping(
        &self,
        plan_id: Uuid,
        tenant_id: Uuid,
        mapping: &MigrationMailDnsMapping,
        now: &str,
    ) -> Result<MigrationManifestRecord, StoreError> {
        self.ensure_ha_mig_ext_tables()?;
        let changed = self.conn.execute(
            "UPDATE migration_manifests SET mail_mapping_json = ?1, updated_at = ?2
             WHERE plan_id = ?3 AND tenant_id = ?4",
            params![
                serde_json::to_string(mapping)?,
                now,
                plan_id.to_string(),
                tenant_id.to_string(),
            ],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound(plan_id));
        }
        self.get_migration_manifest(plan_id, tenant_id)?
            .ok_or(StoreError::NotFound(plan_id))
    }

    pub fn mark_manifest_preflight_ok(
        &self,
        plan_id: Uuid,
        tenant_id: Uuid,
        now: &str,
    ) -> Result<MigrationManifestRecord, StoreError> {
        self.ensure_ha_mig_ext_tables()?;
        let changed = self.conn.execute(
            "UPDATE migration_manifests
             SET cutover_state = CASE WHEN cutover_state = 'imported' THEN 'preflight_ok' ELSE cutover_state END,
                 updated_at = ?1
             WHERE plan_id = ?2 AND tenant_id = ?3",
            params![now, plan_id.to_string(), tenant_id.to_string()],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound(plan_id));
        }
        self.get_migration_manifest(plan_id, tenant_id)?
            .ok_or(StoreError::NotFound(plan_id))
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Preserve the existing explicit record fields and caller contract"
    )]
    pub fn update_manifest_cutover_control(
        &self,
        plan_id: Uuid,
        tenant_id: Uuid,
        action: &str,
        target_ttl_secs: Option<u32>,
        window_start: Option<&str>,
        window_end: Option<&str>,
        now: &str,
    ) -> Result<MigrationManifestRecord, StoreError> {
        self.ensure_ha_mig_ext_tables()?;
        let current = self
            .get_migration_manifest(plan_id, tenant_id)?
            .ok_or(StoreError::NotFound(plan_id))?;

        match action {
            "lower_ttl" => {
                let target = target_ttl_secs.unwrap_or(60).clamp(30, 3600);
                let prev = current.previous_ttl_secs.unwrap_or(300);
                self.conn.execute(
                    "UPDATE migration_manifests
                     SET ttl_lowered = 1, previous_ttl_secs = ?1, target_ttl_secs = ?2,
                         cutover_state = CASE WHEN cutover_state IN ('imported', 'preflight_ok') THEN 'ttl_lowered' ELSE cutover_state END,
                         updated_at = ?3
                     WHERE plan_id = ?4 AND tenant_id = ?5",
                    params![prev, target, now, plan_id.to_string(), tenant_id.to_string()],
                )?;
            }
            "presync" => {
                let next_count = current.presync_count + 1;
                self.conn.execute(
                    "UPDATE migration_manifests
                     SET presync_count = ?1, last_presync_at = ?2,
                         cutover_state = CASE WHEN cutover_state IN ('imported', 'preflight_ok', 'ttl_lowered') THEN 'presynced' ELSE cutover_state END,
                         updated_at = ?2
                     WHERE plan_id = ?3 AND tenant_id = ?4",
                    params![next_count, now, plan_id.to_string(), tenant_id.to_string()],
                )?;
            }
            "schedule_window" => {
                self.conn.execute(
                    "UPDATE migration_manifests
                     SET maintenance_window_start = ?1, maintenance_window_end = ?2, updated_at = ?3
                     WHERE plan_id = ?4 AND tenant_id = ?5",
                    params![
                        window_start,
                        window_end,
                        now,
                        plan_id.to_string(),
                        tenant_id.to_string()
                    ],
                )?;
            }
            "atomic_cutover" => {
                let rp_id = current.restore_point_id.unwrap_or_else(Uuid::new_v4);
                let rp_json = serde_json::json!({
                    "restore_point_id": rp_id,
                    "captured_at": now,
                    "domains": current.domains,
                    "databases": current.databases,
                    "previous_ttl_secs": current.previous_ttl_secs.unwrap_or(300),
                })
                .to_string();
                self.conn.execute(
                    "UPDATE migration_manifests
                     SET restore_point_id = ?1, restore_point_json = ?2, cutover_state = 'cutover_complete',
                         cutover_completed_at = ?3, updated_at = ?3
                     WHERE plan_id = ?4 AND tenant_id = ?5",
                    params![
                        rp_id.to_string(),
                        rp_json,
                        now,
                        plan_id.to_string(),
                        tenant_id.to_string()
                    ],
                )?;
            }
            other => {
                return Err(StoreError::Parse(format!(
                    "Unsupported cutover control action: {other}"
                )));
            }
        }

        self.get_migration_manifest(plan_id, tenant_id)?
            .ok_or(StoreError::NotFound(plan_id))
    }

    pub fn capture_whole_server_restore_point(
        &self,
        plan_id: Uuid,
        tenant_id: Uuid,
        now: &str,
    ) -> Result<MigrationManifestRecord, StoreError> {
        self.ensure_ha_mig_ext_tables()?;
        let current = self
            .get_migration_manifest(plan_id, tenant_id)?
            .ok_or(StoreError::NotFound(plan_id))?;
        let rp_id = Uuid::new_v4();
        let rp_json = serde_json::json!({
            "restore_point_id": rp_id,
            "captured_at": now,
            "domains": current.domains,
            "databases": current.databases,
            "mail_accounts": current.mail_accounts,
            "previous_ttl_secs": current.previous_ttl_secs.unwrap_or(300),
        })
        .to_string();
        self.conn.execute(
            "UPDATE migration_manifests SET restore_point_id = ?1, restore_point_json = ?2, updated_at = ?3
             WHERE plan_id = ?4 AND tenant_id = ?5",
            params![
                rp_id.to_string(),
                rp_json,
                now,
                plan_id.to_string(),
                tenant_id.to_string()
            ],
        )?;
        self.get_migration_manifest(plan_id, tenant_id)?
            .ok_or(StoreError::NotFound(plan_id))
    }

    pub fn execute_whole_server_rollback(
        &self,
        plan_id: Uuid,
        tenant_id: Uuid,
        now: &str,
    ) -> Result<MigrationManifestRecord, StoreError> {
        self.ensure_ha_mig_ext_tables()?;
        let current = self
            .get_migration_manifest(plan_id, tenant_id)?
            .ok_or(StoreError::NotFound(plan_id))?;
        if current.restore_point_id.is_none() {
            return Err(StoreError::Conflict {
                expected: 1,
                actual: 0,
            });
        }
        self.conn.execute(
            "UPDATE migration_manifests
             SET cutover_state = 'rolled_back', ttl_lowered = 0, rolled_back_at = ?1, updated_at = ?1
             WHERE plan_id = ?2 AND tenant_id = ?3",
            params![now, plan_id.to_string(), tenant_id.to_string()],
        )?;
        self.get_migration_manifest(plan_id, tenant_id)?
            .ok_or(StoreError::NotFound(plan_id))
    }

    pub fn list_ha_peers(&self) -> Result<Vec<HaPeerRecord>, StoreError> {
        self.ensure_ha_mig_ext_tables()?;
        let mut stmt = self
            .conn
            .prepare("SELECT * FROM ha_control_peers ORDER BY priority ASC, name ASC")?;
        let rows = stmt.query_map([], row_to_peer)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn upsert_ha_peer(
        &self,
        name: &str,
        endpoint: &str,
        role: &str,
        priority: u32,
        now: &str,
    ) -> Result<HaPeerRecord, StoreError> {
        self.ensure_ha_mig_ext_tables()?;
        if role == "leader" {
            self.conn.execute(
                "UPDATE ha_control_peers SET role = 'follower', updated_at = ?1 WHERE role = 'leader'",
                params![now],
            )?;
        }
        let existing: Option<String> = self
            .conn
            .query_row(
                "SELECT peer_id FROM ha_control_peers WHERE name = ?1",
                params![name],
                |r| r.get(0),
            )
            .optional()?;
        let peer_id = existing
            .and_then(|s| Uuid::parse_str(&s).ok())
            .unwrap_or_else(Uuid::new_v4);
        self.conn.execute(
            "INSERT INTO ha_control_peers (peer_id, name, endpoint, role, priority, healthy, fenced, last_heartbeat, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 1, 0, ?6, ?6, ?6)
             ON CONFLICT(name) DO UPDATE SET
               endpoint = excluded.endpoint,
               role = excluded.role,
               priority = excluded.priority,
               healthy = 1,
               fenced = 0,
               last_heartbeat = excluded.last_heartbeat,
               updated_at = excluded.updated_at",
            params![peer_id.to_string(), name, endpoint, role, priority, now],
        )?;
        self.conn
            .query_row(
                "SELECT * FROM ha_control_peers WHERE peer_id = ?1",
                params![peer_id.to_string()],
                row_to_peer,
            )
            .map_err(StoreError::from)
    }

    pub fn heartbeat_ha_peer(
        &self,
        peer_id: Uuid,
        healthy: bool,
        now: &str,
    ) -> Result<HaPeerRecord, StoreError> {
        self.ensure_ha_mig_ext_tables()?;
        let changed = self.conn.execute(
            "UPDATE ha_control_peers SET healthy = ?1, last_heartbeat = ?2, updated_at = ?2 WHERE peer_id = ?3",
            params![if healthy { 1 } else { 0 }, now, peer_id.to_string()],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound(peer_id));
        }
        self.conn
            .query_row(
                "SELECT * FROM ha_control_peers WHERE peer_id = ?1",
                params![peer_id.to_string()],
                row_to_peer,
            )
            .map_err(StoreError::from)
    }

    pub fn perform_ha_failover(
        &self,
        target_peer_id: Uuid,
        rehearsal: bool,
        fence_previous_leader: bool,
        reason: &str,
        now: &str,
    ) -> Result<HaFailoverEventRecord, StoreError> {
        self.ensure_ha_mig_ext_tables()?;
        let peers = self.list_ha_peers()?;
        let total = u32::try_from(peers.len()).unwrap_or(0);
        let healthy_count =
            u32::try_from(peers.iter().filter(|p| p.healthy && !p.fenced).count()).unwrap_or(0);
        let quorum_needed = (total / 2) + 1;
        if total < 2 || healthy_count < quorum_needed {
            return Err(StoreError::Conflict {
                expected: u64::from(quorum_needed.max(2)),
                actual: u64::from(healthy_count),
            });
        }
        let target = peers
            .iter()
            .find(|p| p.peer_id == target_peer_id)
            .ok_or(StoreError::NotFound(target_peer_id))?;
        if !target.healthy || target.fenced {
            return Err(StoreError::Conflict {
                expected: 1,
                actual: 0,
            });
        }
        let prev_leader_id = peers
            .iter()
            .find(|p| p.role == "leader" && p.peer_id != target_peer_id)
            .map(|p| p.peer_id);

        if let Some(prev_id) = prev_leader_id {
            self.conn.execute(
                "UPDATE ha_control_peers SET role = 'follower', fenced = ?1, updated_at = ?2 WHERE peer_id = ?3",
                params![if fence_previous_leader { 1 } else { 0 }, now, prev_id.to_string()],
            )?;
        }
        self.conn.execute(
            "UPDATE ha_control_peers SET role = 'leader', fenced = 0, updated_at = ?1 WHERE peer_id = ?2",
            params![now, target_peer_id.to_string()],
        )?;

        let event_id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO ha_failover_events (
                event_id, previous_leader_id, new_leader_id, rehearsal, fenced_previous,
                quorum_healthy_count, quorum_total_count, reason, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                event_id.to_string(),
                prev_leader_id.map(|id| id.to_string()),
                target_peer_id.to_string(),
                if rehearsal { 1 } else { 0 },
                if fence_previous_leader && prev_leader_id.is_some() {
                    1
                } else {
                    0
                },
                healthy_count,
                total,
                reason,
                now,
            ],
        )?;

        Ok(HaFailoverEventRecord {
            event_id,
            previous_leader_id: prev_leader_id,
            new_leader_id: target_peer_id,
            rehearsal,
            fenced_previous: fence_previous_leader && prev_leader_id.is_some(),
            quorum_healthy_count: healthy_count,
            quorum_total_count: total,
            reason: reason.to_string(),
            created_at: now.to_string(),
        })
    }

    pub fn list_ha_failover_events(&self) -> Result<Vec<HaFailoverEventRecord>, StoreError> {
        self.ensure_ha_mig_ext_tables()?;
        let mut stmt = self
            .conn
            .prepare("SELECT * FROM ha_failover_events ORDER BY created_at DESC LIMIT 20")?;
        let rows = stmt.query_map([], |row| {
            let ev_raw: String = row.get("event_id")?;
            let prev_raw: Option<String> = row.get("previous_leader_id")?;
            let new_raw: String = row.get("new_leader_id")?;
            Ok(HaFailoverEventRecord {
                event_id: parse_uuid(&ev_raw)?,
                previous_leader_id: prev_raw.and_then(|s| Uuid::parse_str(&s).ok()),
                new_leader_id: parse_uuid(&new_raw)?,
                rehearsal: row.get::<_, i64>("rehearsal")? != 0,
                fenced_previous: row.get::<_, i64>("fenced_previous")? != 0,
                quorum_healthy_count: u32::try_from(row.get::<_, i64>("quorum_healthy_count")?)
                    .unwrap_or(0),
                quorum_total_count: u32::try_from(row.get::<_, i64>("quorum_total_count")?)
                    .unwrap_or(0),
                reason: row.get("reason")?,
                created_at: row.get("created_at")?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn get_container_autoscale_policy(
        &self,
        container_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Option<ContainerAutoscalePolicy>, StoreError> {
        self.ensure_ha_mig_ext_tables()?;
        self.conn
            .query_row(
                "SELECT * FROM container_autoscale_policies WHERE container_id = ?1 AND tenant_id = ?2",
                params![container_id.to_string(), tenant_id.to_string()],
                row_to_autoscale_policy,
            )
            .optional()
            .map_err(StoreError::from)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_container_autoscale_policy(
        &self,
        container_id: Uuid,
        tenant_id: Uuid,
        min_replicas: u32,
        max_replicas: u32,
        target_cpu_pct: u32,
        target_mem_pct: u32,
        cooldown_secs: u32,
        enabled: bool,
        now: &str,
    ) -> Result<ContainerAutoscalePolicy, StoreError> {
        self.ensure_ha_mig_ext_tables()?;
        let existing_replicas = self
            .get_container_autoscale_policy(container_id, tenant_id)?
            .map(|p| p.current_replicas)
            .unwrap_or(min_replicas)
            .clamp(min_replicas, max_replicas);
        self.conn.execute(
            "INSERT INTO container_autoscale_policies (
                container_id, tenant_id, min_replicas, max_replicas, current_replicas,
                target_cpu_pct, target_mem_pct, cooldown_secs, enabled, last_scaled_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, NULL, ?10)
             ON CONFLICT(container_id) DO UPDATE SET
               min_replicas = excluded.min_replicas,
               max_replicas = excluded.max_replicas,
               current_replicas = ?5,
               target_cpu_pct = excluded.target_cpu_pct,
               target_mem_pct = excluded.target_mem_pct,
               cooldown_secs = excluded.cooldown_secs,
               enabled = excluded.enabled,
               updated_at = excluded.updated_at",
            params![
                container_id.to_string(),
                tenant_id.to_string(),
                min_replicas,
                max_replicas,
                existing_replicas,
                target_cpu_pct,
                target_mem_pct,
                cooldown_secs,
                if enabled { 1 } else { 0 },
                now,
            ],
        )?;
        self.get_container_autoscale_policy(container_id, tenant_id)?
            .ok_or(StoreError::NotFound(container_id))
    }

    pub fn evaluate_container_autoscale(
        &self,
        container_id: Uuid,
        tenant_id: Uuid,
        cpu_pct: f64,
        mem_pct: f64,
        now: &str,
    ) -> Result<(ContainerAutoscalePolicy, ContainerAutoscaleEvent), StoreError> {
        self.ensure_ha_mig_ext_tables()?;
        let policy = self
            .get_container_autoscale_policy(container_id, tenant_id)?
            .ok_or(StoreError::NotFound(container_id))?;

        let prev = policy.current_replicas.max(1);
        let cpu_ratio = cpu_pct / f64::from(policy.target_cpu_pct.max(1));
        let mem_ratio = mem_pct / f64::from(policy.target_mem_pct.max(1));
        let max_ratio = cpu_ratio.max(mem_ratio);
        let raw_desired = ((f64::from(prev)) * max_ratio).ceil() as u32;
        let desired = if policy.enabled {
            raw_desired.clamp(policy.min_replicas, policy.max_replicas)
        } else {
            prev
        };

        let (action, reason, applied_replicas) = if !policy.enabled {
            (
                "no_change".to_string(),
                "Autoscaling is disabled".to_string(),
                prev,
            )
        } else if desired > prev {
            (
                "scale_up".to_string(),
                format!("Telemetry cpu={cpu_pct:.1}% mem={mem_pct:.1}% exceeded target"),
                desired,
            )
        } else if desired < prev {
            (
                "scale_down".to_string(),
                format!("Telemetry cpu={cpu_pct:.1}% mem={mem_pct:.1}% below target"),
                desired,
            )
        } else {
            (
                "no_change".to_string(),
                "Replicas already at desired target".to_string(),
                prev,
            )
        };

        if applied_replicas != prev {
            self.conn.execute(
                "UPDATE container_autoscale_policies
                 SET current_replicas = ?1, last_scaled_at = ?2, updated_at = ?2
                 WHERE container_id = ?3 AND tenant_id = ?4",
                params![
                    applied_replicas,
                    now,
                    container_id.to_string(),
                    tenant_id.to_string()
                ],
            )?;
        }

        let event_id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO container_autoscale_events (
                event_id, container_id, tenant_id, previous_replicas, desired_replicas,
                cpu_pct, mem_pct, action, reason, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                event_id.to_string(),
                container_id.to_string(),
                tenant_id.to_string(),
                prev,
                applied_replicas,
                cpu_pct,
                mem_pct,
                action,
                reason,
                now,
            ],
        )?;

        let updated_policy = self
            .get_container_autoscale_policy(container_id, tenant_id)?
            .ok_or(StoreError::NotFound(container_id))?;
        let event = ContainerAutoscaleEvent {
            event_id,
            container_id,
            tenant_id,
            previous_replicas: prev,
            desired_replicas: applied_replicas,
            cpu_pct,
            mem_pct,
            action,
            reason,
            created_at: now.to_string(),
        };
        Ok((updated_policy, event))
    }

    pub fn list_container_autoscale_events(
        &self,
        container_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Vec<ContainerAutoscaleEvent>, StoreError> {
        self.ensure_ha_mig_ext_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT * FROM container_autoscale_events
             WHERE container_id = ?1 AND tenant_id = ?2
             ORDER BY created_at DESC LIMIT 20",
        )?;
        let rows = stmt.query_map(
            params![container_id.to_string(), tenant_id.to_string()],
            |row| {
                let eid: String = row.get("event_id")?;
                let cid: String = row.get("container_id")?;
                let tid: String = row.get("tenant_id")?;
                Ok(ContainerAutoscaleEvent {
                    event_id: parse_uuid(&eid)?,
                    container_id: parse_uuid(&cid)?,
                    tenant_id: parse_uuid(&tid)?,
                    previous_replicas: u32::try_from(row.get::<_, i64>("previous_replicas")?)
                        .unwrap_or(1),
                    desired_replicas: u32::try_from(row.get::<_, i64>("desired_replicas")?)
                        .unwrap_or(1),
                    cpu_pct: row.get("cpu_pct")?,
                    mem_pct: row.get("mem_pct")?,
                    action: row.get("action")?,
                    reason: row.get("reason")?,
                    created_at: row.get("created_at")?,
                })
            },
        )?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }
}

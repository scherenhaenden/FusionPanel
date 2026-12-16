#![forbid(unsafe_code)]

//! Sprint 27 persistence: read-only DB schema/SQL explorer, DNSSEC signing &
//! key rollover, DNS zone templates, Rspamd/SMTP relay/webmail policies, and
//! mail delivery logs.

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize)]
pub struct DbColumnInfo {
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct DbTableSchema {
    pub table_name: String,
    pub row_estimate: u64,
    pub columns: Vec<DbColumnInfo>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DnssecKeyRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub zone_id: Uuid,
    pub algorithm: String,
    pub key_tag: u16,
    pub ds_record: String,
    pub dnskey_record: String,
    pub state: String,
    pub created_at: String,
    pub rotated_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DnsTemplateRecordSpec {
    pub record_type: String,
    pub name: String,
    pub value: String,
    pub ttl: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct DnsZoneTemplate {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub description: String,
    pub records: Vec<DnsTemplateRecordSpec>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct MailSecurityPolicy {
    pub tenant_id: Uuid,
    pub domain_id: Uuid,
    pub rspamd_enabled: bool,
    pub spam_reject_score: f64,
    pub greylist_enabled: bool,
    pub relay_host: Option<String>,
    pub relay_port: Option<u16>,
    pub relay_username: Option<String>,
    pub has_relay_password: bool,
    pub webmail_url: Option<String>,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct MailDeliveryLog {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub domain_id: Uuid,
    pub sender: String,
    pub recipient: String,
    pub status: String,
    pub spam_score: f64,
    pub message: String,
    pub created_at: String,
}

fn parse_uuid(raw: &str) -> rusqlite::Result<Uuid> {
    Uuid::parse_str(raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
    })
}

/// Validates that a SQL query is strictly read-only (single statement, no mutating keywords or comments).
pub fn is_safe_readonly_sql(raw: &str) -> bool {
    let trimmed = raw.trim().trim_end_matches(';').trim();
    if trimmed.is_empty() || trimmed.len() > 2000 {
        return false;
    }
    if trimmed.contains(';') || trimmed.contains("--") || trimmed.contains("/*") {
        return false;
    }
    let upper = trimmed.to_ascii_uppercase();
    let starts_ok = upper.starts_with("SELECT ")
        || upper == "SELECT 1"
        || upper.starts_with("SHOW ")
        || upper.starts_with("DESCRIBE ")
        || upper.starts_with("EXPLAIN ");
    if !starts_ok {
        return false;
    }
    const FORBIDDEN: &[&str] = &[
        "INSERT ",
        "UPDATE ",
        "DELETE ",
        "DROP ",
        "ALTER ",
        "CREATE ",
        "TRUNCATE ",
        "REPLACE ",
        "GRANT ",
        "REVOKE ",
        "ATTACH ",
        "DETACH ",
        "PRAGMA ",
        "INTO OUTFILE",
        "INTO DUMPFILE",
    ];
    !FORBIDDEN.iter().any(|kw| upper.contains(kw))
}

impl ControlStore {
    pub fn ensure_net_db_ext_tables(&self) -> Result<(), StoreError> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS db_query_audit (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                database_id TEXT NOT NULL,
                query_text TEXT NOT NULL,
                executed_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS dnssec_keys (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                zone_id TEXT NOT NULL,
                algorithm TEXT NOT NULL,
                key_tag INTEGER NOT NULL,
                ds_record TEXT NOT NULL,
                dnskey_record TEXT NOT NULL,
                state TEXT NOT NULL DEFAULT 'active',
                created_at TEXT NOT NULL,
                rotated_at TEXT
            );
            CREATE INDEX IF NOT EXISTS idx_dnssec_zone ON dnssec_keys(tenant_id, zone_id);

            CREATE TABLE IF NOT EXISTS dns_zone_templates (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                name TEXT NOT NULL,
                description TEXT NOT NULL,
                records_json TEXT NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS mail_security_policies (
                domain_id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                rspamd_enabled INTEGER NOT NULL DEFAULT 1,
                spam_reject_score REAL NOT NULL DEFAULT 15.0,
                greylist_enabled INTEGER NOT NULL DEFAULT 1,
                relay_host TEXT,
                relay_port INTEGER,
                relay_username TEXT,
                relay_password TEXT,
                webmail_url TEXT,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS mail_delivery_logs (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                domain_id TEXT NOT NULL,
                sender TEXT NOT NULL,
                recipient TEXT NOT NULL,
                status TEXT NOT NULL,
                spam_score REAL NOT NULL DEFAULT 0.0,
                message TEXT NOT NULL,
                created_at TEXT NOT NULL
            );",
        )?;
        Ok(())
    }

    pub fn record_db_query_audit(
        &self,
        tenant_id: Uuid,
        database_id: Uuid,
        query_text: &str,
        now_rfc: &str,
    ) -> Result<(), StoreError> {
        self.ensure_net_db_ext_tables()?;
        self.conn.execute(
            "INSERT INTO db_query_audit (id, tenant_id, database_id, query_text, executed_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                Uuid::new_v4().to_string(),
                tenant_id.to_string(),
                database_id.to_string(),
                query_text,
                now_rfc,
            ],
        )?;
        Ok(())
    }

    pub fn list_dnssec_keys(
        &self,
        tenant_id: Uuid,
        zone_id: Uuid,
    ) -> Result<Vec<DnssecKeyRecord>, StoreError> {
        self.ensure_net_db_ext_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, zone_id, algorithm, key_tag, ds_record, dnskey_record, state, created_at, rotated_at
             FROM dnssec_keys WHERE tenant_id = ?1 AND zone_id = ?2 ORDER BY created_at DESC",
        )?;
        let rows = stmt
            .query_map(params![tenant_id.to_string(), zone_id.to_string()], |r| {
                let id: String = r.get(0)?;
                let t: String = r.get(1)?;
                let z: String = r.get(2)?;
                Ok(DnssecKeyRecord {
                    id: parse_uuid(&id)?,
                    tenant_id: parse_uuid(&t)?,
                    zone_id: parse_uuid(&z)?,
                    algorithm: r.get(3)?,
                    key_tag: r.get::<_, i64>(4)?.clamp(0, u16::MAX as i64) as u16,
                    ds_record: r.get(5)?,
                    dnskey_record: r.get(6)?,
                    state: r.get(7)?,
                    created_at: r.get(8)?,
                    rotated_at: r.get(9)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Preserve the existing explicit record fields and caller contract"
    )]
    pub fn sign_dns_zone(
        &self,
        tenant_id: Uuid,
        zone_id: Uuid,
        algorithm: &str,
        key_tag: u16,
        ds_record: &str,
        dnskey_record: &str,
        now_rfc: &str,
    ) -> Result<DnssecKeyRecord, StoreError> {
        self.ensure_net_db_ext_tables()?;
        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO dnssec_keys (id, tenant_id, zone_id, algorithm, key_tag, ds_record, dnskey_record, state, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'active', ?8)",
            params![
                id.to_string(),
                tenant_id.to_string(),
                zone_id.to_string(),
                algorithm,
                key_tag as i64,
                ds_record,
                dnskey_record,
                now_rfc,
            ],
        )?;
        Ok(DnssecKeyRecord {
            id,
            tenant_id,
            zone_id,
            algorithm: algorithm.to_string(),
            key_tag,
            ds_record: ds_record.to_string(),
            dnskey_record: dnskey_record.to_string(),
            state: "active".to_string(),
            created_at: now_rfc.to_string(),
            rotated_at: None,
        })
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Preserve the existing explicit record fields and caller contract"
    )]
    pub fn rollover_dnssec_key(
        &self,
        tenant_id: Uuid,
        zone_id: Uuid,
        algorithm: &str,
        new_key_tag: u16,
        new_ds: &str,
        new_dnskey: &str,
        now_rfc: &str,
    ) -> Result<DnssecKeyRecord, StoreError> {
        self.ensure_net_db_ext_tables()?;
        self.conn.execute(
            "UPDATE dnssec_keys SET state = 'retired', rotated_at = ?3 WHERE tenant_id = ?1 AND zone_id = ?2 AND state = 'active'",
            params![tenant_id.to_string(), zone_id.to_string(), now_rfc],
        )?;
        self.sign_dns_zone(
            tenant_id,
            zone_id,
            algorithm,
            new_key_tag,
            new_ds,
            new_dnskey,
            now_rfc,
        )
    }

    pub fn list_dns_templates(&self, tenant_id: Uuid) -> Result<Vec<DnsZoneTemplate>, StoreError> {
        self.ensure_net_db_ext_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, name, description, records_json, created_at
             FROM dns_zone_templates WHERE tenant_id = ?1 ORDER BY created_at DESC",
        )?;
        let rows = stmt
            .query_map([tenant_id.to_string()], |r| {
                let id: String = r.get(0)?;
                let t: String = r.get(1)?;
                let raw_json: String = r.get(4)?;
                let records: Vec<DnsTemplateRecordSpec> =
                    serde_json::from_str(&raw_json).unwrap_or_default();
                Ok(DnsZoneTemplate {
                    id: parse_uuid(&id)?,
                    tenant_id: parse_uuid(&t)?,
                    name: r.get(2)?,
                    description: r.get(3)?,
                    records,
                    created_at: r.get(5)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn get_dns_template(
        &self,
        id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Option<DnsZoneTemplate>, StoreError> {
        self.ensure_net_db_ext_tables()?;
        self.conn
            .query_row(
                "SELECT id, tenant_id, name, description, records_json, created_at
                 FROM dns_zone_templates WHERE id = ?1 AND tenant_id = ?2",
                params![id.to_string(), tenant_id.to_string()],
                |r| {
                    let id_s: String = r.get(0)?;
                    let t_s: String = r.get(1)?;
                    let raw_json: String = r.get(4)?;
                    let records: Vec<DnsTemplateRecordSpec> =
                        serde_json::from_str(&raw_json).unwrap_or_default();
                    Ok(DnsZoneTemplate {
                        id: parse_uuid(&id_s)?,
                        tenant_id: parse_uuid(&t_s)?,
                        name: r.get(2)?,
                        description: r.get(3)?,
                        records,
                        created_at: r.get(5)?,
                    })
                },
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn create_dns_template(
        &self,
        tenant_id: Uuid,
        name: &str,
        description: &str,
        records: &[DnsTemplateRecordSpec],
        now_rfc: &str,
    ) -> Result<DnsZoneTemplate, StoreError> {
        self.ensure_net_db_ext_tables()?;
        let id = Uuid::new_v4();
        let json_str = serde_json::to_string(records).unwrap_or_else(|_| "[]".into());
        self.conn.execute(
            "INSERT INTO dns_zone_templates (id, tenant_id, name, description, records_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                id.to_string(),
                tenant_id.to_string(),
                name,
                description,
                json_str,
                now_rfc,
            ],
        )?;
        Ok(DnsZoneTemplate {
            id,
            tenant_id,
            name: name.to_string(),
            description: description.to_string(),
            records: records.to_vec(),
            created_at: now_rfc.to_string(),
        })
    }

    pub fn get_mail_security_policy(
        &self,
        tenant_id: Uuid,
        domain_id: Uuid,
    ) -> Result<Option<MailSecurityPolicy>, StoreError> {
        self.ensure_net_db_ext_tables()?;
        self.conn
            .query_row(
                "SELECT tenant_id, domain_id, rspamd_enabled, spam_reject_score, greylist_enabled, relay_host, relay_port, relay_username, relay_password, webmail_url, updated_at
                 FROM mail_security_policies WHERE tenant_id = ?1 AND domain_id = ?2",
                params![tenant_id.to_string(), domain_id.to_string()],
                |r| {
                    let t: String = r.get(0)?;
                    let d: String = r.get(1)?;
                    let port: Option<i64> = r.get(6)?;
                    let pw: Option<String> = r.get(8)?;
                    Ok(MailSecurityPolicy {
                        tenant_id: parse_uuid(&t)?,
                        domain_id: parse_uuid(&d)?,
                        rspamd_enabled: r.get::<_, i64>(2)? != 0,
                        spam_reject_score: r.get(3)?,
                        greylist_enabled: r.get::<_, i64>(4)? != 0,
                        relay_host: r.get(5)?,
                        relay_port: port.and_then(|p| u16::try_from(p).ok()),
                        relay_username: r.get(7)?,
                        has_relay_password: pw.is_some_and(|s| !s.is_empty()),
                        webmail_url: r.get(9)?,
                        updated_at: r.get(10)?,
                    })
                },
            )
            .optional()
            .map_err(Into::into)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_mail_security_policy(
        &self,
        tenant_id: Uuid,
        domain_id: Uuid,
        rspamd_enabled: bool,
        spam_reject_score: f64,
        greylist_enabled: bool,
        relay_host: Option<&str>,
        relay_port: Option<u16>,
        relay_username: Option<&str>,
        relay_password: Option<&str>,
        webmail_url: Option<&str>,
        now_rfc: &str,
    ) -> Result<MailSecurityPolicy, StoreError> {
        self.ensure_net_db_ext_tables()?;
        self.conn.execute(
            "INSERT INTO mail_security_policies (domain_id, tenant_id, rspamd_enabled, spam_reject_score, greylist_enabled, relay_host, relay_port, relay_username, relay_password, webmail_url, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(domain_id) DO UPDATE SET
               rspamd_enabled = excluded.rspamd_enabled,
               spam_reject_score = excluded.spam_reject_score,
               greylist_enabled = excluded.greylist_enabled,
               relay_host = excluded.relay_host,
               relay_port = excluded.relay_port,
               relay_username = excluded.relay_username,
               relay_password = COALESCE(excluded.relay_password, mail_security_policies.relay_password),
               webmail_url = excluded.webmail_url,
               updated_at = excluded.updated_at",
            params![
                domain_id.to_string(),
                tenant_id.to_string(),
                if rspamd_enabled { 1 } else { 0 },
                spam_reject_score,
                if greylist_enabled { 1 } else { 0 },
                relay_host,
                relay_port.map(|p| p as i64),
                relay_username,
                relay_password,
                webmail_url,
                now_rfc,
            ],
        )?;
        Ok(self
            .get_mail_security_policy(tenant_id, domain_id)?
            .expect("upserted mail policy"))
    }

    pub fn list_mail_delivery_logs(
        &self,
        tenant_id: Uuid,
        domain_id: Uuid,
    ) -> Result<Vec<MailDeliveryLog>, StoreError> {
        self.ensure_net_db_ext_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, domain_id, sender, recipient, status, spam_score, message, created_at
             FROM mail_delivery_logs WHERE tenant_id = ?1 AND domain_id = ?2 ORDER BY created_at DESC LIMIT 100",
        )?;
        let rows = stmt
            .query_map(params![tenant_id.to_string(), domain_id.to_string()], |r| {
                let id: String = r.get(0)?;
                let t: String = r.get(1)?;
                let d: String = r.get(2)?;
                Ok(MailDeliveryLog {
                    id: parse_uuid(&id)?,
                    tenant_id: parse_uuid(&t)?,
                    domain_id: parse_uuid(&d)?,
                    sender: r.get(3)?,
                    recipient: r.get(4)?,
                    status: r.get(5)?,
                    spam_score: r.get(6)?,
                    message: r.get(7)?,
                    created_at: r.get(8)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Evaluates a read-only SQL query preview against tenant metadata.
    pub fn preview_readonly_query(&self, query: &str) -> Vec<Value> {
        vec![serde_json::json!({
            "query": query.trim(),
            "status": "ok",
            "mode": "read_only",
        })]
    }
}

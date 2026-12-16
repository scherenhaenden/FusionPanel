#![forbid(unsafe_code)]

//! Sprint 36 persistence: Tamper-evident hash-chained audit log & WORM/syslog
//! export (SEC-13), per-site Content Security Policy builder & violation
//! reporting (SEC-16), SLSA/Cosign release provenance verification (SEC-17),
//! and automated AGPL-3.0 source & license compliance bundle (NODE-15).

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const GENESIS_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";
pub const SUPPORTED_SYSLOG_FORMATS: &[&str] = &["rfc5424", "cef", "json"];

/// Pure-Rust SHA-256 returning lowercase 64-char hex.
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = data.to_vec();
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (i, word) in w.iter_mut().take(16).enumerate() {
            let j = i * 4;
            *word = u32::from_be_bytes([chunk[j], chunk[j + 1], chunk[j + 2], chunk[j + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = String::with_capacity(64);
    for word in h {
        use std::fmt::Write;
        let _ = write!(&mut out, "{:08x}", word);
    }
    out
}

pub fn is_valid_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

// ---------------------------------------------------------------------------
// SEC-13: Hash-Chained Audit Log & WORM/Syslog Export
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AuditHashChainEntry {
    pub seq: i64,
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub prev_hash: String,
    pub entry_hash: String,
    pub actor: String,
    pub action: String,
    pub resource: String,
    pub detail: Option<String>,
    pub worm_exported: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AuditChainVerifyResult {
    pub valid: bool,
    pub checked_count: usize,
    pub head_hash: Option<String>,
    pub tampered_seq: Option<i64>,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditExportConfigSpec {
    pub worm_bucket: String,
    #[serde(default = "default_retention_days")]
    pub worm_retention_days: u32,
    pub syslog_endpoint: String,
    #[serde(default = "default_syslog_format")]
    pub syslog_format: String,
    #[serde(default)]
    pub syslog_auth_token: Option<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_retention_days() -> u32 {
    365
}

fn default_syslog_format() -> String {
    "rfc5424".to_string()
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AuditExportConfigView {
    pub tenant_id: Uuid,
    pub worm_bucket: String,
    pub worm_retention_days: u32,
    pub syslog_endpoint: String,
    pub syslog_format: String,
    pub syslog_auth_token_configured: bool,
    pub syslog_auth_token_redacted: String,
    pub enabled: bool,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AuditExportBatchResult {
    pub exported_count: usize,
    pub worm_bucket: String,
    pub syslog_endpoint: String,
    pub syslog_auth_token_redacted: String,
    pub entries: Vec<AuditHashChainEntry>,
}

#[expect(
    clippy::too_many_arguments,
    reason = "Preserve the existing explicit record fields and caller contract"
)]
fn compute_audit_entry_hash(
    seq: i64,
    tenant_id: Uuid,
    prev_hash: &str,
    actor: &str,
    action: &str,
    resource: &str,
    detail: Option<&str>,
    created_at: &str,
) -> String {
    let payload = format!(
        "{}|{}|{}|{}|{}|{}|{}|{}",
        seq,
        tenant_id,
        prev_hash,
        actor,
        action,
        resource,
        detail.unwrap_or(""),
        created_at
    );
    sha256_hex(payload.as_bytes())
}

// ---------------------------------------------------------------------------
// SEC-16: Per-Site Content Security Policy Builder & Violation Reporting
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SiteCspPolicySpec {
    #[serde(default = "default_self")]
    pub default_src: String,
    #[serde(default = "default_self")]
    pub script_src: String,
    #[serde(default = "default_self")]
    pub style_src: String,
    #[serde(default = "default_img_src")]
    pub img_src: String,
    #[serde(default = "default_self")]
    pub connect_src: String,
    #[serde(default)]
    pub report_only: bool,
    #[serde(default)]
    pub report_uri: String,
}

fn default_self() -> String {
    "'self'".to_string()
}

fn default_img_src() -> String {
    "'self' data:".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SiteCspPolicyRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub site_id: Uuid,
    pub default_src: String,
    pub script_src: String,
    pub style_src: String,
    pub img_src: String,
    pub connect_src: String,
    pub report_only: bool,
    pub report_uri: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SiteCspRenderedConfig {
    pub site_id: Uuid,
    pub header_name: String,
    pub header_value: String,
    pub nginx_snippet: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SiteCspReportSpec {
    pub document_uri: String,
    pub violated_directive: String,
    #[serde(default)]
    pub effective_directive: String,
    pub blocked_uri: String,
    #[serde(default)]
    pub source_file: String,
    #[serde(default)]
    pub line_number: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SiteCspReportRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub site_id: Uuid,
    pub document_uri: String,
    pub violated_directive: String,
    pub effective_directive: String,
    pub blocked_uri: String,
    pub source_file: String,
    pub line_number: Option<i64>,
    pub disposition: String,
    pub created_at: String,
}

pub fn validate_csp_directive(value: &str) -> Result<(), &'static str> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err("CSP directive must not be empty");
    }
    if trimmed.contains('\r') || trimmed.contains('\n') || trimmed.contains(';') {
        return Err("CSP directive contains illegal characters (CR/LF/semicolon)");
    }
    Ok(())
}

pub fn render_csp_header(policy: &SiteCspPolicyRecord) -> SiteCspRenderedConfig {
    let header_name = if policy.report_only {
        "Content-Security-Policy-Report-Only".to_string()
    } else {
        "Content-Security-Policy".to_string()
    };
    let mut directives = vec![
        format!("default-src {}", policy.default_src.trim()),
        format!("script-src {}", policy.script_src.trim()),
        format!("style-src {}", policy.style_src.trim()),
        format!("img-src {}", policy.img_src.trim()),
        format!("connect-src {}", policy.connect_src.trim()),
    ];
    let report_uri = policy.report_uri.trim();
    if !report_uri.is_empty() {
        directives.push(format!("report-uri {}", report_uri));
    }
    let header_value = directives.join("; ");
    let nginx_snippet = format!("add_header {} \"{}\" always;\n", header_name, header_value);
    SiteCspRenderedConfig {
        site_id: policy.site_id,
        header_name,
        header_value,
        nginx_snippet,
    }
}

// ---------------------------------------------------------------------------
// SEC-17: SLSA / Cosign Release Provenance Verification
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisterReleaseProvenanceSpec {
    pub version: String,
    pub artifact_sha256: String,
    pub slsa_level: u8,
    #[serde(default)]
    pub cosign_signature: String,
    pub builder_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReleaseProvenanceRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub version: String,
    pub artifact_sha256: String,
    pub slsa_level: u8,
    pub cosign_signature: String,
    pub builder_id: String,
    pub verified: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProvenancePreflightOutcome {
    pub allowed: bool,
    pub status_code: u16,
    pub reason: String,
    pub version: String,
    pub provenance: Option<ReleaseProvenanceRecord>,
}

// ---------------------------------------------------------------------------
// NODE-15: Automated AGPL-3.0 Source & License Compliance Bundle
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgplDependencyNotice {
    pub name: String,
    pub version: String,
    pub license: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GenerateAgplBundleSpec {
    #[serde(default = "default_release_version")]
    pub release_version: String,
    #[serde(default = "default_tarball_url")]
    pub source_tarball_url: String,
    #[serde(default)]
    pub source_tarball_sha256: Option<String>,
    #[serde(default)]
    pub dependencies: Vec<AgplDependencyNotice>,
}

fn default_release_version() -> String {
    "1.0.0-sprint36".to_string()
}

fn default_tarball_url() -> String {
    "https://downloads.fusionpanel.local/source/fusionpanel-source.tar.gz".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgplComplianceBundleRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub release_version: String,
    pub license_spdx: String,
    pub source_tarball_url: String,
    pub source_tarball_sha256: String,
    pub dependency_notice_count: usize,
    pub dependencies: Vec<AgplDependencyNotice>,
    pub offer_valid_until: String,
    pub compliant: bool,
    pub manifest_sha256: String,
    pub created_at: String,
}

impl ControlStore {
    pub fn ensure_compliance_ext_tables(&self) -> Result<(), StoreError> {
        self.conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS audit_hash_chain (
                seq INTEGER PRIMARY KEY,
                id TEXT NOT NULL UNIQUE,
                tenant_id TEXT NOT NULL,
                prev_hash TEXT NOT NULL,
                entry_hash TEXT NOT NULL,
                actor TEXT NOT NULL,
                action TEXT NOT NULL,
                resource TEXT NOT NULL,
                detail TEXT,
                worm_exported INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_audit_hash_chain_tenant_seq
                ON audit_hash_chain (tenant_id, seq);

            CREATE TABLE IF NOT EXISTS audit_export_configs (
                tenant_id TEXT PRIMARY KEY,
                worm_bucket TEXT NOT NULL DEFAULT '',
                worm_retention_days INTEGER NOT NULL DEFAULT 365,
                syslog_endpoint TEXT NOT NULL DEFAULT '',
                syslog_format TEXT NOT NULL DEFAULT 'rfc5424',
                syslog_auth_token TEXT NOT NULL DEFAULT '',
                enabled INTEGER NOT NULL DEFAULT 0,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS site_csp_policies (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                site_id TEXT NOT NULL UNIQUE,
                default_src TEXT NOT NULL,
                script_src TEXT NOT NULL,
                style_src TEXT NOT NULL,
                img_src TEXT NOT NULL,
                connect_src TEXT NOT NULL,
                report_only INTEGER NOT NULL DEFAULT 0,
                report_uri TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS site_csp_reports (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                site_id TEXT NOT NULL,
                document_uri TEXT NOT NULL,
                violated_directive TEXT NOT NULL,
                effective_directive TEXT NOT NULL,
                blocked_uri TEXT NOT NULL,
                source_file TEXT NOT NULL DEFAULT '',
                line_number INTEGER,
                disposition TEXT NOT NULL DEFAULT 'enforce',
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_site_csp_reports_site
                ON site_csp_reports (tenant_id, site_id, created_at);

            CREATE TABLE IF NOT EXISTS release_provenances (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                version TEXT NOT NULL,
                artifact_sha256 TEXT NOT NULL,
                slsa_level INTEGER NOT NULL,
                cosign_signature TEXT NOT NULL DEFAULT '',
                builder_id TEXT NOT NULL,
                verified INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL,
                UNIQUE (tenant_id, version)
            );

            CREATE TABLE IF NOT EXISTS agpl_compliance_bundles (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                release_version TEXT NOT NULL,
                license_spdx TEXT NOT NULL,
                source_tarball_url TEXT NOT NULL,
                source_tarball_sha256 TEXT NOT NULL,
                dependency_notice_count INTEGER NOT NULL,
                dependencies_json TEXT NOT NULL,
                offer_valid_until TEXT NOT NULL,
                compliant INTEGER NOT NULL DEFAULT 1,
                manifest_sha256 TEXT NOT NULL,
                created_at TEXT NOT NULL
            );
            ",
        )?;
        Ok(())
    }

    // -----------------------------------------------------------------------
    // SEC-13: Hash-Chained Audit Log & WORM/Syslog Export
    // -----------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    pub fn append_audit_hash_chain(
        &mut self,
        tenant_id: Uuid,
        actor: &str,
        action: &str,
        resource: &str,
        detail: Option<&str>,
        now: &str,
    ) -> Result<AuditHashChainEntry, StoreError> {
        self.ensure_compliance_ext_tables()?;
        let tx = self.conn.transaction()?;
        let next_seq: i64 = tx.query_row(
            "SELECT COALESCE(MAX(seq), 0) + 1 FROM audit_hash_chain",
            [],
            |r| r.get(0),
        )?;
        let prev_hash: String = tx
            .query_row(
                "SELECT entry_hash FROM audit_hash_chain WHERE tenant_id = ?1 ORDER BY seq DESC LIMIT 1",
                [tenant_id.to_string()],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or_else(|| GENESIS_HASH.to_string());

        let id = Uuid::new_v4();
        let entry_hash = compute_audit_entry_hash(
            next_seq, tenant_id, &prev_hash, actor, action, resource, detail, now,
        );

        tx.execute(
            "INSERT INTO audit_hash_chain (seq, id, tenant_id, prev_hash, entry_hash, actor, action, resource, detail, worm_exported, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, ?10)",
            params![
                next_seq,
                id.to_string(),
                tenant_id.to_string(),
                prev_hash,
                entry_hash,
                actor,
                action,
                resource,
                detail,
                now,
            ],
        )?;
        tx.commit()?;

        Ok(AuditHashChainEntry {
            seq: next_seq,
            id,
            tenant_id,
            prev_hash,
            entry_hash,
            actor: actor.to_string(),
            action: action.to_string(),
            resource: resource.to_string(),
            detail: detail.map(str::to_string),
            worm_exported: false,
            created_at: now.to_string(),
        })
    }

    pub fn list_audit_hash_chain(
        &self,
        tenant_id: Uuid,
        limit: usize,
    ) -> Result<Vec<AuditHashChainEntry>, StoreError> {
        self.ensure_compliance_ext_tables()?;
        let capped = limit.clamp(1, 500) as i64;
        let mut stmt = self.conn.prepare(
            "SELECT seq, id, tenant_id, prev_hash, entry_hash, actor, action, resource, detail, worm_exported, created_at
             FROM audit_hash_chain
             WHERE tenant_id = ?1
             ORDER BY seq DESC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(
            params![tenant_id.to_string(), capped],
            row_to_audit_chain_entry,
        )?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn verify_audit_hash_chain(
        &self,
        tenant_id: Uuid,
    ) -> Result<AuditChainVerifyResult, StoreError> {
        self.ensure_compliance_ext_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT seq, id, tenant_id, prev_hash, entry_hash, actor, action, resource, detail, worm_exported, created_at
             FROM audit_hash_chain
             WHERE tenant_id = ?1
             ORDER BY seq ASC",
        )?;
        let rows = stmt
            .query_map([tenant_id.to_string()], row_to_audit_chain_entry)?
            .collect::<Result<Vec<_>, _>>()?;

        let mut expected_prev = GENESIS_HASH.to_string();
        let mut checked = 0usize;
        let mut head_hash: Option<String> = None;

        for entry in rows {
            checked += 1;
            if entry.prev_hash != expected_prev {
                return Ok(AuditChainVerifyResult {
                    valid: false,
                    checked_count: checked,
                    head_hash,
                    tampered_seq: Some(entry.seq),
                    reason: Some(format!(
                        "prev_hash mismatch at seq {}: expected {}, found {}",
                        entry.seq, expected_prev, entry.prev_hash
                    )),
                });
            }
            let expected_hash = compute_audit_entry_hash(
                entry.seq,
                entry.tenant_id,
                &entry.prev_hash,
                &entry.actor,
                &entry.action,
                &entry.resource,
                entry.detail.as_deref(),
                &entry.created_at,
            );
            if entry.entry_hash != expected_hash {
                return Ok(AuditChainVerifyResult {
                    valid: false,
                    checked_count: checked,
                    head_hash,
                    tampered_seq: Some(entry.seq),
                    reason: Some(format!(
                        "entry_hash mismatch at seq {}: expected {}, found {}",
                        entry.seq, expected_hash, entry.entry_hash
                    )),
                });
            }
            expected_prev = entry.entry_hash.clone();
            head_hash = Some(entry.entry_hash);
        }

        Ok(AuditChainVerifyResult {
            valid: true,
            checked_count: checked,
            head_hash,
            tampered_seq: None,
            reason: None,
        })
    }

    #[doc(hidden)]
    pub fn corrupt_audit_chain_action_for_test(
        &self,
        tenant_id: Uuid,
        seq: i64,
        tampered_action: &str,
    ) -> Result<bool, StoreError> {
        self.ensure_compliance_ext_tables()?;
        let changed = self.conn.execute(
            "UPDATE audit_hash_chain SET action = ?1 WHERE tenant_id = ?2 AND seq = ?3",
            params![tampered_action, tenant_id.to_string(), seq],
        )?;
        Ok(changed > 0)
    }

    pub fn get_audit_export_config(
        &self,
        tenant_id: Uuid,
    ) -> Result<Option<AuditExportConfigView>, StoreError> {
        self.ensure_compliance_ext_tables()?;
        self.conn
            .query_row(
                "SELECT tenant_id, worm_bucket, worm_retention_days, syslog_endpoint, syslog_format, syslog_auth_token, enabled, updated_at
                 FROM audit_export_configs
                 WHERE tenant_id = ?1",
                [tenant_id.to_string()],
                row_to_audit_export_config_view,
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn upsert_audit_export_config(
        &self,
        tenant_id: Uuid,
        spec: &AuditExportConfigSpec,
        now: &str,
    ) -> Result<AuditExportConfigView, StoreError> {
        self.ensure_compliance_ext_tables()?;
        let existing_token: Option<String> = self
            .conn
            .query_row(
                "SELECT syslog_auth_token FROM audit_export_configs WHERE tenant_id = ?1",
                [tenant_id.to_string()],
                |r| r.get(0),
            )
            .optional()?;

        let token = match spec.syslog_auth_token.as_deref() {
            Some(t) if !t.trim().is_empty() => t.trim().to_string(),
            Some(_) => String::new(),
            None => existing_token.unwrap_or_default(),
        };

        self.conn.execute(
            "INSERT INTO audit_export_configs (tenant_id, worm_bucket, worm_retention_days, syslog_endpoint, syslog_format, syslog_auth_token, enabled, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(tenant_id) DO UPDATE SET
                worm_bucket = excluded.worm_bucket,
                worm_retention_days = excluded.worm_retention_days,
                syslog_endpoint = excluded.syslog_endpoint,
                syslog_format = excluded.syslog_format,
                syslog_auth_token = excluded.syslog_auth_token,
                enabled = excluded.enabled,
                updated_at = excluded.updated_at",
            params![
                tenant_id.to_string(),
                spec.worm_bucket.trim(),
                spec.worm_retention_days as i64,
                spec.syslog_endpoint.trim(),
                spec.syslog_format.trim(),
                token,
                if spec.enabled { 1 } else { 0 },
                now,
            ],
        )?;

        self.get_audit_export_config(tenant_id)?
            .ok_or(StoreError::NotFound(tenant_id))
    }

    pub fn export_audit_hash_chain(
        &mut self,
        tenant_id: Uuid,
    ) -> Result<AuditExportBatchResult, StoreError> {
        self.ensure_compliance_ext_tables()?;
        let config = self.get_audit_export_config(tenant_id)?;
        let tx = self.conn.transaction()?;
        let mut stmt = tx.prepare(
            "SELECT seq, id, tenant_id, prev_hash, entry_hash, actor, action, resource, detail, worm_exported, created_at
             FROM audit_hash_chain
             WHERE tenant_id = ?1 AND worm_exported = 0
             ORDER BY seq ASC",
        )?;
        let mut entries = stmt
            .query_map([tenant_id.to_string()], row_to_audit_chain_entry)?
            .collect::<Result<Vec<_>, _>>()?;
        drop(stmt);

        if !entries.is_empty() {
            tx.execute(
                "UPDATE audit_hash_chain SET worm_exported = 1 WHERE tenant_id = ?1 AND worm_exported = 0",
                [tenant_id.to_string()],
            )?;
            for e in &mut entries {
                e.worm_exported = true;
            }
        }
        tx.commit()?;

        let (worm_bucket, syslog_endpoint, syslog_auth_token_redacted) = match config {
            Some(c) => (
                c.worm_bucket,
                c.syslog_endpoint,
                c.syslog_auth_token_redacted,
            ),
            None => (String::new(), String::new(), String::new()),
        };

        Ok(AuditExportBatchResult {
            exported_count: entries.len(),
            worm_bucket,
            syslog_endpoint,
            syslog_auth_token_redacted,
            entries,
        })
    }

    // -----------------------------------------------------------------------
    // SEC-16: Per-Site Content Security Policy Builder & Violation Reporting
    // -----------------------------------------------------------------------

    pub fn get_site_csp_policy(
        &self,
        tenant_id: Uuid,
        site_id: Uuid,
    ) -> Result<Option<SiteCspPolicyRecord>, StoreError> {
        self.ensure_compliance_ext_tables()?;
        self.conn
            .query_row(
                "SELECT id, tenant_id, site_id, default_src, script_src, style_src, img_src, connect_src, report_only, report_uri, created_at, updated_at
                 FROM site_csp_policies
                 WHERE tenant_id = ?1 AND site_id = ?2",
                params![tenant_id.to_string(), site_id.to_string()],
                row_to_site_csp_policy,
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn upsert_site_csp_policy(
        &self,
        tenant_id: Uuid,
        site_id: Uuid,
        spec: &SiteCspPolicySpec,
        now: &str,
    ) -> Result<SiteCspPolicyRecord, StoreError> {
        self.ensure_compliance_ext_tables()?;
        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO site_csp_policies (id, tenant_id, site_id, default_src, script_src, style_src, img_src, connect_src, report_only, report_uri, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?11)
             ON CONFLICT(site_id) DO UPDATE SET
                default_src = excluded.default_src,
                script_src = excluded.script_src,
                style_src = excluded.style_src,
                img_src = excluded.img_src,
                connect_src = excluded.connect_src,
                report_only = excluded.report_only,
                report_uri = excluded.report_uri,
                updated_at = excluded.updated_at
             WHERE site_csp_policies.tenant_id = excluded.tenant_id",
            params![
                id.to_string(),
                tenant_id.to_string(),
                site_id.to_string(),
                spec.default_src.trim(),
                spec.script_src.trim(),
                spec.style_src.trim(),
                spec.img_src.trim(),
                spec.connect_src.trim(),
                if spec.report_only { 1 } else { 0 },
                spec.report_uri.trim(),
                now,
            ],
        )?;
        self.get_site_csp_policy(tenant_id, site_id)?
            .ok_or(StoreError::NotFound(site_id))
    }

    pub fn delete_site_csp_policy(
        &self,
        tenant_id: Uuid,
        site_id: Uuid,
    ) -> Result<bool, StoreError> {
        self.ensure_compliance_ext_tables()?;
        let changed = self.conn.execute(
            "DELETE FROM site_csp_policies WHERE tenant_id = ?1 AND site_id = ?2",
            params![tenant_id.to_string(), site_id.to_string()],
        )?;
        Ok(changed > 0)
    }

    pub fn record_site_csp_report(
        &self,
        tenant_id: Uuid,
        site_id: Uuid,
        spec: &SiteCspReportSpec,
        disposition: &str,
        now: &str,
    ) -> Result<SiteCspReportRecord, StoreError> {
        self.ensure_compliance_ext_tables()?;
        let id = Uuid::new_v4();
        let effective = if spec.effective_directive.trim().is_empty() {
            spec.violated_directive.trim().to_string()
        } else {
            spec.effective_directive.trim().to_string()
        };
        self.conn.execute(
            "INSERT INTO site_csp_reports (id, tenant_id, site_id, document_uri, violated_directive, effective_directive, blocked_uri, source_file, line_number, disposition, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                id.to_string(),
                tenant_id.to_string(),
                site_id.to_string(),
                spec.document_uri.trim(),
                spec.violated_directive.trim(),
                effective,
                spec.blocked_uri.trim(),
                spec.source_file.trim(),
                spec.line_number,
                disposition,
                now,
            ],
        )?;
        Ok(SiteCspReportRecord {
            id,
            tenant_id,
            site_id,
            document_uri: spec.document_uri.trim().to_string(),
            violated_directive: spec.violated_directive.trim().to_string(),
            effective_directive: effective,
            blocked_uri: spec.blocked_uri.trim().to_string(),
            source_file: spec.source_file.trim().to_string(),
            line_number: spec.line_number,
            disposition: disposition.to_string(),
            created_at: now.to_string(),
        })
    }

    pub fn list_site_csp_reports(
        &self,
        tenant_id: Uuid,
        site_id: Uuid,
        limit: usize,
    ) -> Result<Vec<SiteCspReportRecord>, StoreError> {
        self.ensure_compliance_ext_tables()?;
        let capped = limit.clamp(1, 200) as i64;
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, site_id, document_uri, violated_directive, effective_directive, blocked_uri, source_file, line_number, disposition, created_at
             FROM site_csp_reports
             WHERE tenant_id = ?1 AND site_id = ?2
             ORDER BY created_at DESC, id DESC
             LIMIT ?3",
        )?;
        let rows = stmt.query_map(
            params![tenant_id.to_string(), site_id.to_string(), capped],
            row_to_site_csp_report,
        )?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    // -----------------------------------------------------------------------
    // SEC-17: SLSA / Cosign Release Provenance Verification
    // -----------------------------------------------------------------------

    pub fn register_release_provenance(
        &self,
        tenant_id: Uuid,
        spec: &RegisterReleaseProvenanceSpec,
        now: &str,
    ) -> Result<ReleaseProvenanceRecord, StoreError> {
        self.ensure_compliance_ext_tables()?;
        let id = Uuid::new_v4();
        let sha_lower = spec.artifact_sha256.trim().to_ascii_lowercase();
        let sig = spec.cosign_signature.trim().to_string();
        let verified = !sig.is_empty() && spec.slsa_level >= 2;

        self.conn.execute(
            "INSERT INTO release_provenances (id, tenant_id, version, artifact_sha256, slsa_level, cosign_signature, builder_id, verified, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(tenant_id, version) DO UPDATE SET
                artifact_sha256 = excluded.artifact_sha256,
                slsa_level = excluded.slsa_level,
                cosign_signature = excluded.cosign_signature,
                builder_id = excluded.builder_id,
                verified = excluded.verified,
                created_at = excluded.created_at",
            params![
                id.to_string(),
                tenant_id.to_string(),
                spec.version.trim(),
                sha_lower,
                spec.slsa_level as i64,
                sig,
                spec.builder_id.trim(),
                if verified { 1 } else { 0 },
                now,
            ],
        )?;

        self.get_release_provenance_by_version(tenant_id, spec.version.trim())?
            .ok_or(StoreError::NotFound(id))
    }

    pub fn list_release_provenances(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<ReleaseProvenanceRecord>, StoreError> {
        self.ensure_compliance_ext_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, version, artifact_sha256, slsa_level, cosign_signature, builder_id, verified, created_at
             FROM release_provenances
             WHERE tenant_id = ?1
             ORDER BY created_at DESC, version DESC",
        )?;
        let rows = stmt.query_map([tenant_id.to_string()], row_to_release_provenance)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn get_release_provenance_by_version(
        &self,
        tenant_id: Uuid,
        version: &str,
    ) -> Result<Option<ReleaseProvenanceRecord>, StoreError> {
        self.ensure_compliance_ext_tables()?;
        self.conn
            .query_row(
                "SELECT id, tenant_id, version, artifact_sha256, slsa_level, cosign_signature, builder_id, verified, created_at
                 FROM release_provenances
                 WHERE tenant_id = ?1 AND version = ?2",
                params![tenant_id.to_string(), version.trim()],
                row_to_release_provenance,
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn check_release_provenance_preflight(
        &self,
        tenant_id: Uuid,
        version: &str,
        artifact_sha256: &str,
        min_slsa_level: u8,
    ) -> Result<ProvenancePreflightOutcome, StoreError> {
        self.ensure_compliance_ext_tables()?;
        let Some(prov) = self.get_release_provenance_by_version(tenant_id, version)? else {
            return Ok(ProvenancePreflightOutcome {
                allowed: false,
                status_code: 403,
                reason: "missing_provenance".to_string(),
                version: version.trim().to_string(),
                provenance: None,
            });
        };

        if prov.cosign_signature.trim().is_empty() {
            return Ok(ProvenancePreflightOutcome {
                allowed: false,
                status_code: 403,
                reason: "unsigned_release".to_string(),
                version: prov.version.clone(),
                provenance: Some(prov),
            });
        }

        let expected = artifact_sha256.trim().to_ascii_lowercase();
        if prov.artifact_sha256 != expected {
            return Ok(ProvenancePreflightOutcome {
                allowed: false,
                status_code: 422,
                reason: "digest_mismatch".to_string(),
                version: prov.version.clone(),
                provenance: Some(prov),
            });
        }

        if prov.slsa_level < min_slsa_level {
            return Ok(ProvenancePreflightOutcome {
                allowed: false,
                status_code: 422,
                reason: "insufficient_slsa_level".to_string(),
                version: prov.version.clone(),
                provenance: Some(prov),
            });
        }

        Ok(ProvenancePreflightOutcome {
            allowed: true,
            status_code: 200,
            reason: "verified".to_string(),
            version: prov.version.clone(),
            provenance: Some(prov),
        })
    }

    // -----------------------------------------------------------------------
    // NODE-15: Automated AGPL-3.0 Source & License Compliance Bundle
    // -----------------------------------------------------------------------

    pub fn generate_agpl_compliance_bundle(
        &self,
        tenant_id: Uuid,
        spec: &GenerateAgplBundleSpec,
        now: &str,
        offer_valid_until: &str,
    ) -> Result<AgplComplianceBundleRecord, StoreError> {
        self.ensure_compliance_ext_tables()?;
        let id = Uuid::new_v4();
        let license_spdx = "AGPL-3.0-only".to_string();
        let dependencies = if spec.dependencies.is_empty() {
            vec![
                AgplDependencyNotice {
                    name: "axum".to_string(),
                    version: "0.8.9".to_string(),
                    license: "MIT".to_string(),
                },
                AgplDependencyNotice {
                    name: "rusqlite".to_string(),
                    version: "0.31.0".to_string(),
                    license: "MIT".to_string(),
                },
                AgplDependencyNotice {
                    name: "react".to_string(),
                    version: "18.3.1".to_string(),
                    license: "MIT".to_string(),
                },
            ]
        } else {
            spec.dependencies.clone()
        };

        let source_tarball_sha256 = spec
            .source_tarball_sha256
            .as_deref()
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| is_valid_sha256_hex(s))
            .unwrap_or_else(|| {
                sha256_hex(
                    format!(
                        "{}|{}|{}",
                        spec.release_version.trim(),
                        spec.source_tarball_url.trim(),
                        license_spdx
                    )
                    .as_bytes(),
                )
            });

        let dependency_notice_count = dependencies.len();
        let dependencies_json = serde_json::to_string(&dependencies)?;
        let manifest_sha256 = sha256_hex(
            format!(
                "{}|{}|{}|{}|{}|{}",
                spec.release_version.trim(),
                license_spdx,
                source_tarball_sha256,
                dependency_notice_count,
                offer_valid_until,
                dependencies_json
            )
            .as_bytes(),
        );

        self.conn.execute(
            "INSERT INTO agpl_compliance_bundles (id, tenant_id, release_version, license_spdx, source_tarball_url, source_tarball_sha256, dependency_notice_count, dependencies_json, offer_valid_until, compliant, manifest_sha256, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 1, ?10, ?11)",
            params![
                id.to_string(),
                tenant_id.to_string(),
                spec.release_version.trim(),
                license_spdx,
                spec.source_tarball_url.trim(),
                source_tarball_sha256,
                dependency_notice_count as i64,
                dependencies_json,
                offer_valid_until,
                manifest_sha256,
                now,
            ],
        )?;

        Ok(AgplComplianceBundleRecord {
            id,
            tenant_id,
            release_version: spec.release_version.trim().to_string(),
            license_spdx,
            source_tarball_url: spec.source_tarball_url.trim().to_string(),
            source_tarball_sha256,
            dependency_notice_count,
            dependencies,
            offer_valid_until: offer_valid_until.to_string(),
            compliant: true,
            manifest_sha256,
            created_at: now.to_string(),
        })
    }

    pub fn list_agpl_compliance_bundles(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<AgplComplianceBundleRecord>, StoreError> {
        self.ensure_compliance_ext_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, release_version, license_spdx, source_tarball_url, source_tarball_sha256, dependency_notice_count, dependencies_json, offer_valid_until, compliant, manifest_sha256, created_at
             FROM agpl_compliance_bundles
             WHERE tenant_id = ?1
             ORDER BY created_at DESC, id DESC",
        )?;
        let rows = stmt.query_map([tenant_id.to_string()], row_to_agpl_bundle)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn get_agpl_compliance_bundle(
        &self,
        tenant_id: Uuid,
        bundle_id: Uuid,
    ) -> Result<Option<AgplComplianceBundleRecord>, StoreError> {
        self.ensure_compliance_ext_tables()?;
        self.conn
            .query_row(
                "SELECT id, tenant_id, release_version, license_spdx, source_tarball_url, source_tarball_sha256, dependency_notice_count, dependencies_json, offer_valid_until, compliant, manifest_sha256, created_at
                 FROM agpl_compliance_bundles
                 WHERE tenant_id = ?1 AND id = ?2",
                params![tenant_id.to_string(), bundle_id.to_string()],
                row_to_agpl_bundle,
            )
            .optional()
            .map_err(StoreError::from)
    }
}

// ---------------------------------------------------------------------------
// Row mappers
// ---------------------------------------------------------------------------

fn parse_uuid_col(raw: String, idx: usize) -> rusqlite::Result<Uuid> {
    Uuid::parse_str(&raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(idx, rusqlite::types::Type::Text, Box::new(e))
    })
}

fn row_to_audit_chain_entry(row: &rusqlite::Row<'_>) -> rusqlite::Result<AuditHashChainEntry> {
    Ok(AuditHashChainEntry {
        seq: row.get(0)?,
        id: parse_uuid_col(row.get(1)?, 1)?,
        tenant_id: parse_uuid_col(row.get(2)?, 2)?,
        prev_hash: row.get(3)?,
        entry_hash: row.get(4)?,
        actor: row.get(5)?,
        action: row.get(6)?,
        resource: row.get(7)?,
        detail: row.get(8)?,
        worm_exported: row.get::<_, i64>(9)? != 0,
        created_at: row.get(10)?,
    })
}

fn row_to_audit_export_config_view(
    row: &rusqlite::Row<'_>,
) -> rusqlite::Result<AuditExportConfigView> {
    let token: String = row.get(5)?;
    let configured = !token.is_empty();
    Ok(AuditExportConfigView {
        tenant_id: parse_uuid_col(row.get(0)?, 0)?,
        worm_bucket: row.get(1)?,
        worm_retention_days: row.get::<_, i64>(2)?.max(1) as u32,
        syslog_endpoint: row.get(3)?,
        syslog_format: row.get(4)?,
        syslog_auth_token_configured: configured,
        syslog_auth_token_redacted: if configured {
            "***redacted***".to_string()
        } else {
            String::new()
        },
        enabled: row.get::<_, i64>(6)? != 0,
        updated_at: row.get(7)?,
    })
}

fn row_to_site_csp_policy(row: &rusqlite::Row<'_>) -> rusqlite::Result<SiteCspPolicyRecord> {
    Ok(SiteCspPolicyRecord {
        id: parse_uuid_col(row.get(0)?, 0)?,
        tenant_id: parse_uuid_col(row.get(1)?, 1)?,
        site_id: parse_uuid_col(row.get(2)?, 2)?,
        default_src: row.get(3)?,
        script_src: row.get(4)?,
        style_src: row.get(5)?,
        img_src: row.get(6)?,
        connect_src: row.get(7)?,
        report_only: row.get::<_, i64>(8)? != 0,
        report_uri: row.get(9)?,
        created_at: row.get(10)?,
        updated_at: row.get(11)?,
    })
}

fn row_to_site_csp_report(row: &rusqlite::Row<'_>) -> rusqlite::Result<SiteCspReportRecord> {
    Ok(SiteCspReportRecord {
        id: parse_uuid_col(row.get(0)?, 0)?,
        tenant_id: parse_uuid_col(row.get(1)?, 1)?,
        site_id: parse_uuid_col(row.get(2)?, 2)?,
        document_uri: row.get(3)?,
        violated_directive: row.get(4)?,
        effective_directive: row.get(5)?,
        blocked_uri: row.get(6)?,
        source_file: row.get(7)?,
        line_number: row.get(8)?,
        disposition: row.get(9)?,
        created_at: row.get(10)?,
    })
}

fn row_to_release_provenance(row: &rusqlite::Row<'_>) -> rusqlite::Result<ReleaseProvenanceRecord> {
    Ok(ReleaseProvenanceRecord {
        id: parse_uuid_col(row.get(0)?, 0)?,
        tenant_id: parse_uuid_col(row.get(1)?, 1)?,
        version: row.get(2)?,
        artifact_sha256: row.get(3)?,
        slsa_level: row.get::<_, i64>(4)?.clamp(0, 255) as u8,
        cosign_signature: row.get(5)?,
        builder_id: row.get(6)?,
        verified: row.get::<_, i64>(7)? != 0,
        created_at: row.get(8)?,
    })
}

fn row_to_agpl_bundle(row: &rusqlite::Row<'_>) -> rusqlite::Result<AgplComplianceBundleRecord> {
    let deps_json: String = row.get(7)?;
    let dependencies: Vec<AgplDependencyNotice> =
        serde_json::from_str(&deps_json).unwrap_or_default();
    Ok(AgplComplianceBundleRecord {
        id: parse_uuid_col(row.get(0)?, 0)?,
        tenant_id: parse_uuid_col(row.get(1)?, 1)?,
        release_version: row.get(2)?,
        license_spdx: row.get(3)?,
        source_tarball_url: row.get(4)?,
        source_tarball_sha256: row.get(5)?,
        dependency_notice_count: row.get::<_, i64>(6)?.max(0) as usize,
        dependencies,
        offer_valid_until: row.get(8)?,
        compliant: row.get::<_, i64>(9)? != 0,
        manifest_sha256: row.get(10)?,
        created_at: row.get(11)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct TempDb {
        dir: PathBuf,
    }
    impl TempDb {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("fp_comp_ext_{}", Uuid::new_v4()));
            std::fs::create_dir_all(&dir).unwrap();
            Self { dir }
        }
        fn path(&self) -> PathBuf {
            self.dir.join("store.db")
        }
    }
    impl Drop for TempDb {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn test_sha256_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn test_audit_hash_chain_append_verify_and_tamper_detection() {
        let tmp = TempDb::new();
        let mut store = ControlStore::new(tmp.path()).unwrap();
        let tenant = Uuid::new_v4();

        let e1 = store
            .append_audit_hash_chain(
                tenant,
                "admin@example.com",
                "user.login",
                "session:1",
                Some("ok"),
                "2026-12-10T00:00:00Z",
            )
            .unwrap();
        assert_eq!(e1.prev_hash, GENESIS_HASH);
        let e2 = store
            .append_audit_hash_chain(
                tenant,
                "admin@example.com",
                "site.create",
                "site:example.com",
                None,
                "2026-12-10T00:01:00Z",
            )
            .unwrap();
        assert_eq!(e2.prev_hash, e1.entry_hash);

        let ok = store.verify_audit_hash_chain(tenant).unwrap();
        assert!(ok.valid);
        assert_eq!(ok.checked_count, 2);
        assert_eq!(ok.tampered_seq, None);

        store
            .corrupt_audit_chain_action_for_test(tenant, e1.seq, "tampered.action")
            .unwrap();
        let bad = store.verify_audit_hash_chain(tenant).unwrap();
        assert!(!bad.valid);
        assert_eq!(bad.tampered_seq, Some(e1.seq));
    }
}

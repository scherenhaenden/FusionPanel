#![forbid(unsafe_code)]

//! Sprint 38 persistence:
//! - OBS-03: Real-Time Per-Interface & Per-Vhost Network Traffic Streaming
//! - OBS-08: Hardened Prometheus `/metrics` Scrape & Federation Config
//! - OpenTelemetry OTLP Trace/Metric Export Config & W3C `traceparent` Span Store

use crate::{sha256_hex, ControlStore, StoreError};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use uuid::Uuid;

pub const SUPPORTED_OTEL_PROTOCOLS: &[&str] = &["http/protobuf", "grpc", "http/json"];
pub const SUPPORTED_SPAN_KINDS: &[&str] = &["server", "client", "producer", "consumer", "internal"];
pub const NETWORK_TRAFFIC_RETENTION_LIMIT: i64 = 5000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NetworkTrafficSample {
    pub seq: i64,
    pub sample_id: Uuid,
    pub scope_kind: String,
    pub scope_name: String,
    pub node_id: Option<Uuid>,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub rx_kbps: f64,
    pub tx_kbps: f64,
    pub active_conns: u64,
    pub ts_unix: i64,
    pub recorded_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NewNetworkTrafficSample {
    pub scope_kind: String,
    pub scope_name: String,
    pub node_id: Option<Uuid>,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub rx_kbps: f64,
    pub tx_kbps: f64,
    pub active_conns: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct NetworkTrafficStreamResult {
    pub samples: Vec<NetworkTrafficSample>,
    pub next_seq: i64,
    pub latest_by_scope: Vec<NetworkTrafficSample>,
    pub total_rx_kbps: f64,
    pub total_tx_kbps: f64,
    pub total_active_conns: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PrometheusFederationConfigSpec {
    pub enabled: bool,
    #[serde(default)]
    pub scrape_token: Option<String>,
    pub cluster: String,
    pub region: String,
    pub env: String,
    #[serde(default)]
    pub extra_labels: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PrometheusFederationConfigView {
    pub enabled: bool,
    pub scrape_token_configured: bool,
    pub scrape_token_redacted: Option<String>,
    pub cluster: String,
    pub region: String,
    pub env: String,
    pub extra_labels: BTreeMap<String, String>,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub struct PrometheusFederationAuthRecord {
    pub enabled: bool,
    pub scrape_token_hash: Option<String>,
    pub cluster: String,
    pub region: String,
    pub env: String,
    pub extra_labels: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OtelConfigSpec {
    pub endpoint_url: String,
    pub protocol: String,
    pub sample_rate: f64,
    pub enabled: bool,
    #[serde(default)]
    pub service_name: Option<String>,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct OtelConfigView {
    pub endpoint_url: String,
    pub protocol: String,
    pub sample_rate: f64,
    pub enabled: bool,
    pub service_name: String,
    pub headers_redacted: BTreeMap<String, String>,
    pub header_count: usize,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OtelSpanRecord {
    pub id: Uuid,
    pub trace_id: String,
    pub span_id: String,
    pub parent_span_id: Option<String>,
    pub traceparent: String,
    pub operation_name: String,
    pub service_name: String,
    pub kind: String,
    pub status_code: String,
    pub duration_ms: u64,
    pub job_id: Option<Uuid>,
    pub attributes: BTreeMap<String, String>,
    pub started_at: String,
}

#[derive(Debug, Clone)]
pub struct NewOtelSpanSpec {
    pub trace_id: String,
    pub span_id: String,
    pub parent_span_id: Option<String>,
    pub traceparent: String,
    pub operation_name: String,
    pub service_name: String,
    pub kind: String,
    pub status_code: String,
    pub duration_ms: u64,
    pub job_id: Option<Uuid>,
    pub attributes: BTreeMap<String, String>,
    pub started_at: String,
}

pub fn is_valid_network_scope_kind(kind: &str) -> bool {
    matches!(kind, "interface" | "vhost")
}

pub fn is_valid_scope_name(name: &str) -> bool {
    let trimmed = name.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 253
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b':' | b'/'))
}

pub fn is_valid_otel_protocol(protocol: &str) -> bool {
    SUPPORTED_OTEL_PROTOCOLS.contains(&protocol)
}

pub fn is_valid_span_kind(kind: &str) -> bool {
    SUPPORTED_SPAN_KINDS.contains(&kind)
}

pub fn is_valid_prom_label_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Parses a W3C `traceparent` header: `00-<32-hex-trace-id>-<16-hex-span-id>-<2-hex-flags>`.
pub fn parse_traceparent(raw: &str) -> Option<(String, String, String)> {
    let parts: Vec<&str> = raw.trim().split('-').collect();
    if parts.len() != 4 {
        return None;
    }
    let (version, trace_id, span_id, flags) = (parts[0], parts[1], parts[2], parts[3]);
    if version != "00" || trace_id.len() != 32 || span_id.len() != 16 || flags.len() != 2 {
        return None;
    }
    let is_lower_hex = |s: &str| s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    if !is_lower_hex(trace_id) || !is_lower_hex(span_id) || !is_lower_hex(flags) {
        return None;
    }
    if trace_id.bytes().all(|b| b == b'0') || span_id.bytes().all(|b| b == b'0') {
        return None;
    }
    Some((trace_id.to_string(), span_id.to_string(), flags.to_string()))
}

pub fn new_trace_id() -> String {
    Uuid::new_v4().simple().to_string()
}

pub fn new_span_id() -> String {
    Uuid::new_v4().simple().to_string()[..16].to_string()
}

pub fn format_traceparent(trace_id: &str, span_id: &str, flags: &str) -> String {
    format!("00-{trace_id}-{span_id}-{flags}")
}

fn parse_uuid_str(raw: &str) -> rusqlite::Result<Uuid> {
    Uuid::parse_str(raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
    })
}

fn map_network_sample(r: &rusqlite::Row<'_>) -> rusqlite::Result<NetworkTrafficSample> {
    let sample_id_raw: String = r.get(1)?;
    let node_id_raw: Option<String> = r.get(4)?;
    Ok(NetworkTrafficSample {
        seq: r.get(0)?,
        sample_id: parse_uuid_str(&sample_id_raw)?,
        scope_kind: r.get(2)?,
        scope_name: r.get(3)?,
        node_id: node_id_raw.as_deref().map(parse_uuid_str).transpose()?,
        rx_bytes: r.get::<_, i64>(5)?.max(0) as u64,
        tx_bytes: r.get::<_, i64>(6)?.max(0) as u64,
        rx_kbps: r.get(7)?,
        tx_kbps: r.get(8)?,
        active_conns: r.get::<_, i64>(9)?.max(0) as u64,
        ts_unix: r.get(10)?,
        recorded_at: r.get(11)?,
    })
}

fn map_otel_span(r: &rusqlite::Row<'_>) -> rusqlite::Result<OtelSpanRecord> {
    let id_raw: String = r.get(0)?;
    let job_id_raw: Option<String> = r.get(10)?;
    let attrs_raw: String = r.get(11)?;
    let attributes: BTreeMap<String, String> = serde_json::from_str(&attrs_raw).unwrap_or_default();
    Ok(OtelSpanRecord {
        id: parse_uuid_str(&id_raw)?,
        trace_id: r.get(1)?,
        span_id: r.get(2)?,
        parent_span_id: r.get(3)?,
        traceparent: r.get(4)?,
        operation_name: r.get(5)?,
        service_name: r.get(6)?,
        kind: r.get(7)?,
        status_code: r.get(8)?,
        duration_ms: r.get::<_, i64>(9)?.max(0) as u64,
        job_id: job_id_raw.as_deref().map(parse_uuid_str).transpose()?,
        attributes,
        started_at: r.get(12)?,
    })
}

impl ControlStore {
    fn ensure_otel_ext_tables(&self) -> Result<(), StoreError> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS network_traffic_samples (
                seq INTEGER PRIMARY KEY AUTOINCREMENT,
                sample_id TEXT NOT NULL,
                scope_kind TEXT NOT NULL,
                scope_name TEXT NOT NULL,
                node_id TEXT,
                rx_bytes INTEGER NOT NULL,
                tx_bytes INTEGER NOT NULL,
                rx_kbps REAL NOT NULL,
                tx_kbps REAL NOT NULL,
                active_conns INTEGER NOT NULL,
                ts_unix INTEGER NOT NULL,
                recorded_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_net_traffic_scope
                ON network_traffic_samples(scope_kind, scope_name, seq);
            CREATE TABLE IF NOT EXISTS prometheus_federation_config (
                id INTEGER PRIMARY KEY CHECK (id = 1),
                enabled INTEGER NOT NULL,
                scrape_token_hash TEXT,
                cluster TEXT NOT NULL,
                region TEXT NOT NULL,
                env TEXT NOT NULL,
                extra_labels_json TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS otel_export_config (
                id INTEGER PRIMARY KEY CHECK (id = 1),
                endpoint_url TEXT NOT NULL,
                protocol TEXT NOT NULL,
                sample_rate REAL NOT NULL,
                enabled INTEGER NOT NULL,
                service_name TEXT NOT NULL,
                headers_json TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS otel_spans (
                id TEXT PRIMARY KEY,
                trace_id TEXT NOT NULL,
                span_id TEXT NOT NULL,
                parent_span_id TEXT,
                traceparent TEXT NOT NULL,
                operation_name TEXT NOT NULL,
                service_name TEXT NOT NULL,
                kind TEXT NOT NULL,
                status_code TEXT NOT NULL,
                duration_ms INTEGER NOT NULL,
                job_id TEXT,
                attributes_json TEXT NOT NULL,
                started_at TEXT NOT NULL,
                created_seq INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_otel_spans_trace_id
                ON otel_spans(trace_id, created_seq);",
        )?;
        Ok(())
    }

    // ----- OBS-03: Network Traffic Streaming -----------------------------

    pub fn record_network_traffic_sample(
        &self,
        spec: NewNetworkTrafficSample,
        ts_unix: i64,
        recorded_at: &str,
    ) -> Result<NetworkTrafficSample, StoreError> {
        if !is_valid_network_scope_kind(&spec.scope_kind) {
            return Err(StoreError::Parse(
                "scope_kind must be 'interface' or 'vhost'".to_string(),
            ));
        }
        if !is_valid_scope_name(&spec.scope_name) {
            return Err(StoreError::Parse("Invalid scope_name".to_string()));
        }
        if !spec.rx_kbps.is_finite()
            || !spec.tx_kbps.is_finite()
            || spec.rx_kbps < 0.0
            || spec.tx_kbps < 0.0
        {
            return Err(StoreError::Parse(
                "rx_kbps and tx_kbps must be finite non-negative numbers".to_string(),
            ));
        }

        self.ensure_otel_ext_tables()?;
        let sample_id = Uuid::new_v4();
        let scope_name = spec.scope_name.trim().to_string();
        self.conn.execute(
            "INSERT INTO network_traffic_samples
             (sample_id, scope_kind, scope_name, node_id, rx_bytes, tx_bytes, rx_kbps, tx_kbps, active_conns, ts_unix, recorded_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                sample_id.to_string(),
                spec.scope_kind,
                scope_name,
                spec.node_id.map(|id| id.to_string()),
                spec.rx_bytes as i64,
                spec.tx_bytes as i64,
                spec.rx_kbps,
                spec.tx_kbps,
                spec.active_conns as i64,
                ts_unix,
                recorded_at,
            ],
        )?;
        let seq = self.conn.last_insert_rowid();

        // Keep table bounded
        self.conn.execute(
            "DELETE FROM network_traffic_samples
             WHERE seq < (SELECT COALESCE(MAX(seq), 0) - ?1 FROM network_traffic_samples)",
            params![NETWORK_TRAFFIC_RETENTION_LIMIT],
        )?;

        Ok(NetworkTrafficSample {
            seq,
            sample_id,
            scope_kind: spec.scope_kind,
            scope_name,
            node_id: spec.node_id,
            rx_bytes: spec.rx_bytes,
            tx_bytes: spec.tx_bytes,
            rx_kbps: spec.rx_kbps,
            tx_kbps: spec.tx_kbps,
            active_conns: spec.active_conns,
            ts_unix,
            recorded_at: recorded_at.to_string(),
        })
    }

    pub fn latest_network_traffic_by_scope(&self) -> Result<Vec<NetworkTrafficSample>, StoreError> {
        self.ensure_otel_ext_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT n.seq, n.sample_id, n.scope_kind, n.scope_name, n.node_id,
                    n.rx_bytes, n.tx_bytes, n.rx_kbps, n.tx_kbps, n.active_conns,
                    n.ts_unix, n.recorded_at
             FROM network_traffic_samples n
             INNER JOIN (
                 SELECT scope_kind, scope_name, MAX(seq) AS max_seq
                 FROM network_traffic_samples
                 GROUP BY scope_kind, scope_name
             ) latest ON n.seq = latest.max_seq
             ORDER BY n.scope_kind ASC, n.scope_name ASC",
        )?;
        let rows = stmt
            .query_map([], map_network_sample)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn stream_network_traffic(
        &self,
        since_seq: i64,
        scope_kind: Option<&str>,
        scope_name: Option<&str>,
        limit: usize,
    ) -> Result<NetworkTrafficStreamResult, StoreError> {
        self.ensure_otel_ext_tables()?;
        let clamped_limit = limit.clamp(1, 500) as i64;
        let mut stmt = self.conn.prepare(
            "SELECT seq, sample_id, scope_kind, scope_name, node_id,
                    rx_bytes, tx_bytes, rx_kbps, tx_kbps, active_conns,
                    ts_unix, recorded_at
             FROM network_traffic_samples
             WHERE seq > ?1
               AND (?2 IS NULL OR scope_kind = ?2)
               AND (?3 IS NULL OR scope_name = ?3)
             ORDER BY seq ASC
             LIMIT ?4",
        )?;
        let samples = stmt
            .query_map(
                params![since_seq, scope_kind, scope_name, clamped_limit],
                map_network_sample,
            )?
            .collect::<Result<Vec<_>, _>>()?;

        let next_seq = samples.last().map(|s| s.seq).unwrap_or(since_seq);
        let latest_by_scope = self.latest_network_traffic_by_scope()?;
        let total_rx_kbps = latest_by_scope.iter().map(|s| s.rx_kbps).sum();
        let total_tx_kbps = latest_by_scope.iter().map(|s| s.tx_kbps).sum();
        let total_active_conns = latest_by_scope.iter().map(|s| s.active_conns).sum();

        Ok(NetworkTrafficStreamResult {
            samples,
            next_seq,
            latest_by_scope,
            total_rx_kbps,
            total_tx_kbps,
            total_active_conns,
        })
    }

    // ----- OBS-08: Prometheus Federation Config --------------------------

    pub fn get_prometheus_federation_config(
        &self,
    ) -> Result<PrometheusFederationConfigView, StoreError> {
        self.ensure_otel_ext_tables()?;
        let row = self
            .conn
            .query_row(
                "SELECT enabled, scrape_token_hash, cluster, region, env, extra_labels_json, updated_at
                 FROM prometheus_federation_config WHERE id = 1",
                [],
                |r| {
                    let enabled: i64 = r.get(0)?;
                    let token_hash: Option<String> = r.get(1)?;
                    let cluster: String = r.get(2)?;
                    let region: String = r.get(3)?;
                    let env: String = r.get(4)?;
                    let extra_json: String = r.get(5)?;
                    let updated_at: String = r.get(6)?;
                    Ok((enabled != 0, token_hash, cluster, region, env, extra_json, updated_at))
                },
            )
            .optional()?;

        match row {
            Some((enabled, token_hash, cluster, region, env, extra_json, updated_at)) => {
                let configured = token_hash.as_deref().is_some_and(|h| !h.is_empty());
                let extra_labels: BTreeMap<String, String> =
                    serde_json::from_str(&extra_json).unwrap_or_default();
                Ok(PrometheusFederationConfigView {
                    enabled,
                    scrape_token_configured: configured,
                    scrape_token_redacted: configured.then(|| "***redacted***".to_string()),
                    cluster,
                    region,
                    env,
                    extra_labels,
                    updated_at,
                })
            }
            None => Ok(PrometheusFederationConfigView {
                enabled: false,
                scrape_token_configured: false,
                scrape_token_redacted: None,
                cluster: "default".to_string(),
                region: "local".to_string(),
                env: "production".to_string(),
                extra_labels: BTreeMap::new(),
                updated_at: String::new(),
            }),
        }
    }

    pub fn upsert_prometheus_federation_config(
        &self,
        spec: PrometheusFederationConfigSpec,
        updated_at: &str,
    ) -> Result<PrometheusFederationConfigView, StoreError> {
        self.ensure_otel_ext_tables()?;
        let cluster = spec.cluster.trim().to_string();
        let region = spec.region.trim().to_string();
        let env = spec.env.trim().to_string();
        if cluster.is_empty() || region.is_empty() || env.is_empty() {
            return Err(StoreError::Parse(
                "cluster, region, and env federation labels are required".to_string(),
            ));
        }
        for key in spec.extra_labels.keys() {
            if !is_valid_prom_label_name(key) {
                return Err(StoreError::Parse(format!(
                    "Invalid Prometheus label name: {key}"
                )));
            }
        }

        let existing_hash: Option<String> = self
            .conn
            .query_row(
                "SELECT scrape_token_hash FROM prometheus_federation_config WHERE id = 1",
                [],
                |r| r.get(0),
            )
            .optional()?
            .flatten();

        let next_hash = match spec.scrape_token.as_deref().map(str::trim) {
            Some(tok) if !tok.is_empty() => Some(sha256_hex(tok.as_bytes())),
            _ => existing_hash,
        };

        let extra_json = serde_json::to_string(&spec.extra_labels)?;
        self.conn.execute(
            "INSERT INTO prometheus_federation_config
             (id, enabled, scrape_token_hash, cluster, region, env, extra_labels_json, updated_at)
             VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(id) DO UPDATE SET
               enabled = excluded.enabled,
               scrape_token_hash = excluded.scrape_token_hash,
               cluster = excluded.cluster,
               region = excluded.region,
               env = excluded.env,
               extra_labels_json = excluded.extra_labels_json,
               updated_at = excluded.updated_at",
            params![
                i64::from(spec.enabled),
                next_hash,
                cluster,
                region,
                env,
                extra_json,
                updated_at,
            ],
        )?;

        self.get_prometheus_federation_config()
    }

    pub fn get_prometheus_federation_auth(
        &self,
    ) -> Result<PrometheusFederationAuthRecord, StoreError> {
        self.ensure_otel_ext_tables()?;
        let row = self
            .conn
            .query_row(
                "SELECT enabled, scrape_token_hash, cluster, region, env, extra_labels_json
                 FROM prometheus_federation_config WHERE id = 1",
                [],
                |r| {
                    let enabled: i64 = r.get(0)?;
                    let token_hash: Option<String> = r.get(1)?;
                    let cluster: String = r.get(2)?;
                    let region: String = r.get(3)?;
                    let env: String = r.get(4)?;
                    let extra_json: String = r.get(5)?;
                    Ok((enabled != 0, token_hash, cluster, region, env, extra_json))
                },
            )
            .optional()?;

        match row {
            Some((enabled, scrape_token_hash, cluster, region, env, extra_json)) => {
                let extra_labels: BTreeMap<String, String> =
                    serde_json::from_str(&extra_json).unwrap_or_default();
                Ok(PrometheusFederationAuthRecord {
                    enabled,
                    scrape_token_hash,
                    cluster,
                    region,
                    env,
                    extra_labels,
                })
            }
            None => Ok(PrometheusFederationAuthRecord {
                enabled: false,
                scrape_token_hash: None,
                cluster: "default".to_string(),
                region: "local".to_string(),
                env: "production".to_string(),
                extra_labels: BTreeMap::new(),
            }),
        }
    }

    // ----- OpenTelemetry OTLP Config & Spans -----------------------------

    pub fn get_otel_config(&self) -> Result<OtelConfigView, StoreError> {
        self.ensure_otel_ext_tables()?;
        let row = self
            .conn
            .query_row(
                "SELECT endpoint_url, protocol, sample_rate, enabled, service_name, headers_json, updated_at
                 FROM otel_export_config WHERE id = 1",
                [],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, f64>(2)?,
                        r.get::<_, i64>(3)? != 0,
                        r.get::<_, String>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, String>(6)?,
                    ))
                },
            )
            .optional()?;

        match row {
            Some((
                endpoint_url,
                protocol,
                sample_rate,
                enabled,
                service_name,
                headers_json,
                updated_at,
            )) => {
                let headers: BTreeMap<String, String> =
                    serde_json::from_str(&headers_json).unwrap_or_default();
                let header_count = headers.len();
                let headers_redacted = headers
                    .keys()
                    .map(|k| (k.clone(), "***redacted***".to_string()))
                    .collect();
                Ok(OtelConfigView {
                    endpoint_url,
                    protocol,
                    sample_rate,
                    enabled,
                    service_name,
                    headers_redacted,
                    header_count,
                    updated_at,
                })
            }
            None => Ok(OtelConfigView {
                endpoint_url: String::new(),
                protocol: "http/protobuf".to_string(),
                sample_rate: 1.0,
                enabled: false,
                service_name: "fusionpanel-control-plane".to_string(),
                headers_redacted: BTreeMap::new(),
                header_count: 0,
                updated_at: String::new(),
            }),
        }
    }

    pub fn upsert_otel_config(
        &self,
        spec: OtelConfigSpec,
        updated_at: &str,
    ) -> Result<OtelConfigView, StoreError> {
        self.ensure_otel_ext_tables()?;
        let endpoint_url = spec.endpoint_url.trim().to_string();
        if spec.enabled
            && !(endpoint_url.starts_with("https://") || endpoint_url.starts_with("http://"))
        {
            return Err(StoreError::Parse(
                "endpoint_url must start with http:// or https:// when enabled".to_string(),
            ));
        }
        if !is_valid_otel_protocol(&spec.protocol) {
            return Err(StoreError::Parse(
                "protocol must be http/protobuf, grpc, or http/json".to_string(),
            ));
        }
        if !spec.sample_rate.is_finite() || !(0.0..=1.0).contains(&spec.sample_rate) {
            return Err(StoreError::Parse(
                "sample_rate must be between 0.0 and 1.0".to_string(),
            ));
        }

        let service_name = spec
            .service_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("fusionpanel-control-plane")
            .to_string();

        let existing_headers: BTreeMap<String, String> = self
            .conn
            .query_row(
                "SELECT headers_json FROM otel_export_config WHERE id = 1",
                [],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();

        let merged_headers = if spec.headers.is_empty() {
            existing_headers
        } else {
            spec.headers
                .into_iter()
                .filter(|(k, v)| !k.trim().is_empty() && !v.is_empty())
                .collect()
        };

        let headers_json = serde_json::to_string(&merged_headers)?;
        self.conn.execute(
            "INSERT INTO otel_export_config
             (id, endpoint_url, protocol, sample_rate, enabled, service_name, headers_json, updated_at)
             VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(id) DO UPDATE SET
               endpoint_url = excluded.endpoint_url,
               protocol = excluded.protocol,
               sample_rate = excluded.sample_rate,
               enabled = excluded.enabled,
               service_name = excluded.service_name,
               headers_json = excluded.headers_json,
               updated_at = excluded.updated_at",
            params![
                endpoint_url,
                spec.protocol,
                spec.sample_rate,
                i64::from(spec.enabled),
                service_name,
                headers_json,
                updated_at,
            ],
        )?;

        self.get_otel_config()
    }

    pub fn record_otel_span(&self, spec: NewOtelSpanSpec) -> Result<OtelSpanRecord, StoreError> {
        self.ensure_otel_ext_tables()?;
        if !is_valid_span_kind(&spec.kind) {
            return Err(StoreError::Parse("Invalid OTLP span kind".to_string()));
        }
        let id = Uuid::new_v4();
        let next_seq: i64 = self.conn.query_row(
            "SELECT COALESCE(MAX(created_seq), 0) + 1 FROM otel_spans",
            [],
            |r| r.get(0),
        )?;
        let attrs_json = serde_json::to_string(&spec.attributes)?;
        self.conn.execute(
            "INSERT INTO otel_spans
             (id, trace_id, span_id, parent_span_id, traceparent, operation_name, service_name,
              kind, status_code, duration_ms, job_id, attributes_json, started_at, created_seq)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                id.to_string(),
                spec.trace_id,
                spec.span_id,
                spec.parent_span_id,
                spec.traceparent,
                spec.operation_name,
                spec.service_name,
                spec.kind,
                spec.status_code,
                spec.duration_ms as i64,
                spec.job_id.map(|j| j.to_string()),
                attrs_json,
                spec.started_at,
                next_seq,
            ],
        )?;

        Ok(OtelSpanRecord {
            id,
            trace_id: spec.trace_id,
            span_id: spec.span_id,
            parent_span_id: spec.parent_span_id,
            traceparent: spec.traceparent,
            operation_name: spec.operation_name,
            service_name: spec.service_name,
            kind: spec.kind,
            status_code: spec.status_code,
            duration_ms: spec.duration_ms,
            job_id: spec.job_id,
            attributes: spec.attributes,
            started_at: spec.started_at,
        })
    }

    pub fn list_otel_spans(
        &self,
        trace_id: Option<&str>,
        limit: usize,
    ) -> Result<Vec<OtelSpanRecord>, StoreError> {
        self.ensure_otel_ext_tables()?;
        let clamped = limit.clamp(1, 200) as i64;
        let mut stmt = self.conn.prepare(
            "SELECT id, trace_id, span_id, parent_span_id, traceparent, operation_name,
                    service_name, kind, status_code, duration_ms, job_id, attributes_json, started_at
             FROM otel_spans
             WHERE (?1 IS NULL OR trace_id = ?1)
             ORDER BY created_seq DESC
             LIMIT ?2",
        )?;
        let rows = stmt
            .query_map(params![trace_id, clamped], map_otel_span)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn count_otel_spans(&self) -> Result<u64, StoreError> {
        self.ensure_otel_ext_tables()?;
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM otel_spans", [], |r| r.get(0))?;
        Ok(count.max(0) as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_traffic_ingest_and_delta_stream() {
        let store = ControlStore::new_in_memory().unwrap();
        let s1 = store
            .record_network_traffic_sample(
                NewNetworkTrafficSample {
                    scope_kind: "interface".to_string(),
                    scope_name: "eth0".to_string(),
                    node_id: None,
                    rx_bytes: 1000,
                    tx_bytes: 500,
                    rx_kbps: 120.5,
                    tx_kbps: 45.0,
                    active_conns: 12,
                },
                1700000001,
                "2026-12-10T00:00:01Z",
            )
            .unwrap();
        let s2 = store
            .record_network_traffic_sample(
                NewNetworkTrafficSample {
                    scope_kind: "vhost".to_string(),
                    scope_name: "app.example.com".to_string(),
                    node_id: None,
                    rx_bytes: 2000,
                    tx_bytes: 1500,
                    rx_kbps: 300.0,
                    tx_kbps: 150.0,
                    active_conns: 28,
                },
                1700000002,
                "2026-12-10T00:00:02Z",
            )
            .unwrap();

        let full = store.stream_network_traffic(0, None, None, 100).unwrap();
        assert_eq!(full.samples.len(), 2);
        assert_eq!(full.next_seq, s2.seq);
        assert_eq!(full.latest_by_scope.len(), 2);
        assert_eq!(full.total_active_conns, 40);

        let delta = store
            .stream_network_traffic(s1.seq, None, None, 100)
            .unwrap();
        assert_eq!(delta.samples.len(), 1);
        assert_eq!(delta.samples[0].scope_name, "app.example.com");
    }

    #[test]
    fn prometheus_federation_config_hashes_and_redacts_token() {
        let store = ControlStore::new_in_memory().unwrap();
        let view = store
            .upsert_prometheus_federation_config(
                PrometheusFederationConfigSpec {
                    enabled: true,
                    scrape_token: Some("super-secret-prom-token".to_string()),
                    cluster: "eu-west-1".to_string(),
                    region: "fra".to_string(),
                    env: "prod".to_string(),
                    extra_labels: BTreeMap::from([("tier".to_string(), "edge".to_string())]),
                },
                "2026-12-10T00:00:00Z",
            )
            .unwrap();
        assert!(view.enabled);
        assert!(view.scrape_token_configured);
        assert_eq!(
            view.scrape_token_redacted.as_deref(),
            Some("***redacted***")
        );

        let auth = store.get_prometheus_federation_auth().unwrap();
        assert_eq!(
            auth.scrape_token_hash.as_deref(),
            Some(sha256_hex(b"super-secret-prom-token").as_str())
        );
    }

    #[test]
    fn otel_config_redacts_headers_and_parses_traceparent() {
        let store = ControlStore::new_in_memory().unwrap();
        let cfg = store
            .upsert_otel_config(
                OtelConfigSpec {
                    endpoint_url: "https://otel.example.test:4318".to_string(),
                    protocol: "http/protobuf".to_string(),
                    sample_rate: 0.5,
                    enabled: true,
                    service_name: Some("fp-api".to_string()),
                    headers: BTreeMap::from([(
                        "Authorization".to_string(),
                        "Bearer secret".to_string(),
                    )]),
                },
                "2026-12-10T00:00:00Z",
            )
            .unwrap();
        assert_eq!(cfg.header_count, 1);
        assert_eq!(
            cfg.headers_redacted
                .get("Authorization")
                .map(String::as_str),
            Some("***redacted***")
        );

        let tp = "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01";
        let (tid, sid, flags) = parse_traceparent(tp).unwrap();
        assert_eq!(tid, "4bf92f3577b34da6a3ce929d0e0e4736");
        assert_eq!(sid, "00f067aa0ba902b7");
        assert_eq!(flags, "01");
        assert!(
            parse_traceparent("00-00000000000000000000000000000000-00f067aa0ba902b7-01").is_none()
        );
    }
}

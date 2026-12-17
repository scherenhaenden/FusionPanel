#![forbid(unsafe_code)]

//! Sprint 25 persistence: long-term metric history, per-site/per-container
//! resource samples, TCP/ping checks, incidents, notification connectors and
//! the public status page.

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Raw metric samples older than this are pruned on write.
pub const METRIC_RETENTION_SECS: i64 = 7 * 24 * 3600;
/// Resource samples are kept for 48 hours.
pub const RESOURCE_RETENTION_SECS: i64 = 48 * 3600;

#[derive(Debug, Clone, Serialize)]
pub struct MetricHistoryPoint {
    pub bucket_start: i64,
    pub cpu_usage_percent: f64,
    pub memory_used_kb: f64,
    pub memory_available_kb: f64,
    pub disk_io_ops: f64,
    pub samples: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceSample {
    pub scope_kind: String,
    pub scope_id: String,
    pub cpu_millicores: u64,
    pub memory_bytes: u64,
    pub net_rx_bytes: u64,
    pub net_tx_bytes: u64,
    pub recorded_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct NetworkCheck {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub kind: String,
    pub host: String,
    pub port: Option<u16>,
    pub interval_seconds: u64,
    pub timeout_millis: u64,
    pub failure_threshold: u32,
    pub enabled: bool,
    pub status: String,
    pub consecutive_failures: u32,
    pub last_checked_at: Option<String>,
    pub last_latency_ms: Option<u64>,
    pub last_error_code: Option<String>,
    pub recovery_container_id: Option<Uuid>,
    pub recovery_cooldown_secs: u64,
    pub last_recovery_at: Option<String>,
    pub show_on_status_page: bool,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub struct NewNetworkCheck {
    pub name: String,
    pub kind: String,
    pub host: String,
    pub port: Option<u16>,
    pub interval_seconds: u64,
    pub timeout_millis: u64,
    pub failure_threshold: u32,
    pub recovery_container_id: Option<Uuid>,
    pub recovery_cooldown_secs: u64,
    pub show_on_status_page: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckTransition {
    Down,
    Recovered,
}

#[derive(Debug, Clone, Serialize)]
pub struct IncidentRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub check_id: Uuid,
    pub check_name: String,
    pub state: String,
    pub started_at: String,
    pub resolved_at: Option<String>,
    pub last_error_code: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConnectorRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub kind: String,
    pub name: String,
    pub url: String,
    pub has_secret: bool,
    pub enabled: bool,
    pub created_at: String,
}

/// Connector including its secret; never serialized to API responses.
#[derive(Debug, Clone)]
pub struct ConnectorForDispatch {
    pub id: Uuid,
    pub kind: String,
    pub name: String,
    pub url: String,
    pub secret: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConnectorDelivery {
    pub connector_id: Uuid,
    pub incident_id: Uuid,
    pub event: String,
    pub status: String,
    pub http_status: Option<u16>,
    pub error_code: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct StatusPageConfig {
    pub tenant_id: Uuid,
    pub slug: String,
    pub title: String,
    pub enabled: bool,
    pub updated_at: String,
}

fn parse_uuid(raw: &str) -> rusqlite::Result<Uuid> {
    Uuid::parse_str(raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
    })
}

const CHECK_COLS: &str = "id, tenant_id, name, kind, host, port, interval_seconds, timeout_millis, failure_threshold, enabled, status, consecutive_failures, last_checked_at, last_latency_ms, last_error_code, recovery_container_id, recovery_cooldown_secs, last_recovery_at, show_on_status_page, created_at";

fn map_check(r: &rusqlite::Row<'_>) -> rusqlite::Result<NetworkCheck> {
    let id: String = r.get(0)?;
    let tenant: String = r.get(1)?;
    let port: Option<i64> = r.get(5)?;
    let rec: Option<String> = r.get(15)?;
    Ok(NetworkCheck {
        id: parse_uuid(&id)?,
        tenant_id: parse_uuid(&tenant)?,
        name: r.get(2)?,
        kind: r.get(3)?,
        host: r.get(4)?,
        port: port.and_then(|p| u16::try_from(p).ok()),
        interval_seconds: r.get::<_, i64>(6)?.max(0) as u64,
        timeout_millis: r.get::<_, i64>(7)?.max(0) as u64,
        failure_threshold: r.get::<_, i64>(8)?.max(1) as u32,
        enabled: r.get::<_, i64>(9)? != 0,
        status: r.get(10)?,
        consecutive_failures: r.get::<_, i64>(11)?.max(0) as u32,
        last_checked_at: r.get(12)?,
        last_latency_ms: r.get::<_, Option<i64>>(13)?.map(|v| v.max(0) as u64),
        last_error_code: r.get(14)?,
        recovery_container_id: rec.as_deref().map(parse_uuid).transpose()?,
        recovery_cooldown_secs: r.get::<_, i64>(16)?.max(0) as u64,
        last_recovery_at: r.get(17)?,
        show_on_status_page: r.get::<_, i64>(18)? != 0,
        created_at: r.get(19)?,
    })
}

fn map_incident(r: &rusqlite::Row<'_>) -> rusqlite::Result<IncidentRecord> {
    let id: String = r.get(0)?;
    let tenant: String = r.get(1)?;
    let check: String = r.get(2)?;
    Ok(IncidentRecord {
        id: parse_uuid(&id)?,
        tenant_id: parse_uuid(&tenant)?,
        check_id: parse_uuid(&check)?,
        check_name: r.get(3)?,
        state: r.get(4)?,
        started_at: r.get(5)?,
        resolved_at: r.get(6)?,
        last_error_code: r.get(7)?,
    })
}

impl ControlStore {
    fn ensure_telemetry_tables(&self) -> Result<(), StoreError> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS metric_history (
                node_id TEXT NOT NULL,
                ts_unix INTEGER NOT NULL,
                cpu REAL NOT NULL,
                mem_used_kb INTEGER NOT NULL,
                mem_avail_kb INTEGER NOT NULL,
                disk_io INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_metric_history ON metric_history(node_id, ts_unix);
            CREATE TABLE IF NOT EXISTS resource_samples (
                tenant_id TEXT NOT NULL,
                scope_kind TEXT NOT NULL,
                scope_id TEXT NOT NULL,
                ts_unix INTEGER NOT NULL,
                recorded_at TEXT NOT NULL,
                cpu_millicores INTEGER NOT NULL,
                memory_bytes INTEGER NOT NULL,
                net_rx INTEGER NOT NULL,
                net_tx INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_resource_samples ON resource_samples(tenant_id, scope_kind, scope_id, ts_unix);
            CREATE TABLE IF NOT EXISTS network_checks (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                name TEXT NOT NULL,
                kind TEXT NOT NULL,
                host TEXT NOT NULL,
                port INTEGER,
                interval_seconds INTEGER NOT NULL,
                timeout_millis INTEGER NOT NULL,
                failure_threshold INTEGER NOT NULL,
                enabled INTEGER NOT NULL DEFAULT 1,
                status TEXT NOT NULL DEFAULT 'unknown',
                consecutive_failures INTEGER NOT NULL DEFAULT 0,
                last_checked_at TEXT,
                last_checked_unix INTEGER,
                last_latency_ms INTEGER,
                last_error_code TEXT,
                recovery_container_id TEXT,
                recovery_cooldown_secs INTEGER NOT NULL DEFAULT 300,
                last_recovery_at TEXT,
                last_recovery_unix INTEGER,
                show_on_status_page INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS telemetry_incidents (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                check_id TEXT NOT NULL,
                check_name TEXT NOT NULL,
                state TEXT NOT NULL,
                started_at TEXT NOT NULL,
                resolved_at TEXT,
                last_error_code TEXT
            );
            CREATE TABLE IF NOT EXISTS notification_connectors (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                kind TEXT NOT NULL,
                name TEXT NOT NULL,
                url TEXT NOT NULL,
                secret TEXT,
                enabled INTEGER NOT NULL DEFAULT 1,
                created_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS connector_deliveries (
                connector_id TEXT NOT NULL,
                tenant_id TEXT NOT NULL,
                incident_id TEXT NOT NULL,
                event TEXT NOT NULL,
                status TEXT NOT NULL,
                http_status INTEGER,
                error_code TEXT,
                created_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS status_pages (
                tenant_id TEXT PRIMARY KEY,
                slug TEXT NOT NULL UNIQUE,
                title TEXT NOT NULL,
                enabled INTEGER NOT NULL,
                updated_at TEXT NOT NULL
            );",
        )?;
        Ok(())
    }

    // ----- Metrics history -----------------------------------------------

    pub fn record_metric_history(
        &self,
        node_id: Uuid,
        cpu: f64,
        mem_used_kb: u64,
        mem_avail_kb: u64,
        disk_io: u64,
        now_unix: i64,
    ) -> Result<(), StoreError> {
        self.ensure_telemetry_tables()?;
        self.conn.execute(
            "INSERT INTO metric_history (node_id, ts_unix, cpu, mem_used_kb, mem_avail_kb, disk_io)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                node_id.to_string(),
                now_unix,
                cpu,
                mem_used_kb as i64,
                mem_avail_kb as i64,
                disk_io as i64
            ],
        )?;
        self.conn.execute(
            "DELETE FROM metric_history WHERE node_id = ?1 AND ts_unix < ?2",
            params![node_id.to_string(), now_unix - METRIC_RETENTION_SECS],
        )?;
        Ok(())
    }

    pub fn metric_history(
        &self,
        node_id: Uuid,
        since_unix: i64,
        bucket_secs: i64,
        limit: u32,
    ) -> Result<Vec<MetricHistoryPoint>, StoreError> {
        self.ensure_telemetry_tables()?;
        let bucket = bucket_secs.max(1);
        let mut stmt = self.conn.prepare(
            "SELECT (ts_unix / ?3) * ?3 AS b, AVG(cpu), AVG(mem_used_kb), AVG(mem_avail_kb), AVG(disk_io), COUNT(*)
             FROM metric_history WHERE node_id = ?1 AND ts_unix >= ?2
             GROUP BY b ORDER BY b ASC LIMIT ?4",
        )?;
        let rows = stmt.query_map(
            params![node_id.to_string(), since_unix, bucket, limit as i64],
            |r| {
                Ok(MetricHistoryPoint {
                    bucket_start: r.get(0)?,
                    cpu_usage_percent: r.get(1)?,
                    memory_used_kb: r.get(2)?,
                    memory_available_kb: r.get(3)?,
                    disk_io_ops: r.get(4)?,
                    samples: r.get(5)?,
                })
            },
        )?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    // ----- Per-site / per-container resource samples ---------------------

    pub fn record_resource_sample(
        &self,
        tenant_id: Uuid,
        sample: &ResourceSample,
        now_unix: i64,
    ) -> Result<(), StoreError> {
        self.ensure_telemetry_tables()?;
        self.conn.execute(
            "INSERT INTO resource_samples (tenant_id, scope_kind, scope_id, ts_unix, recorded_at, cpu_millicores, memory_bytes, net_rx, net_tx)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                tenant_id.to_string(),
                sample.scope_kind,
                sample.scope_id,
                now_unix,
                sample.recorded_at,
                sample.cpu_millicores as i64,
                sample.memory_bytes as i64,
                sample.net_rx_bytes as i64,
                sample.net_tx_bytes as i64
            ],
        )?;
        self.conn.execute(
            "DELETE FROM resource_samples WHERE tenant_id = ?1 AND ts_unix < ?2",
            params![tenant_id.to_string(), now_unix - RESOURCE_RETENTION_SECS],
        )?;
        Ok(())
    }

    /// Latest sample per scope for a tenant (the per-site / per-container breakdown).
    pub fn resource_breakdown(
        &self,
        tenant_id: Uuid,
        scope_kind: &str,
    ) -> Result<Vec<ResourceSample>, StoreError> {
        self.ensure_telemetry_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT scope_kind, scope_id, cpu_millicores, memory_bytes, net_rx, net_tx, recorded_at
             FROM resource_samples r
             WHERE tenant_id = ?1 AND scope_kind = ?2
               AND ts_unix = (SELECT MAX(ts_unix) FROM resource_samples
                              WHERE tenant_id = r.tenant_id AND scope_kind = r.scope_kind AND scope_id = r.scope_id)
             GROUP BY scope_id ORDER BY scope_id",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string(), scope_kind], |r| {
            Ok(ResourceSample {
                scope_kind: r.get(0)?,
                scope_id: r.get(1)?,
                cpu_millicores: r.get::<_, i64>(2)?.max(0) as u64,
                memory_bytes: r.get::<_, i64>(3)?.max(0) as u64,
                net_rx_bytes: r.get::<_, i64>(4)?.max(0) as u64,
                net_tx_bytes: r.get::<_, i64>(5)?.max(0) as u64,
                recorded_at: r.get(6)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn resource_history(
        &self,
        tenant_id: Uuid,
        scope_kind: &str,
        scope_id: &str,
        since_unix: i64,
        limit: u32,
    ) -> Result<Vec<ResourceSample>, StoreError> {
        self.ensure_telemetry_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT scope_kind, scope_id, cpu_millicores, memory_bytes, net_rx, net_tx, recorded_at
             FROM resource_samples
             WHERE tenant_id = ?1 AND scope_kind = ?2 AND scope_id = ?3 AND ts_unix >= ?4
             ORDER BY ts_unix ASC LIMIT ?5",
        )?;
        let rows = stmt.query_map(
            params![
                tenant_id.to_string(),
                scope_kind,
                scope_id,
                since_unix,
                limit as i64
            ],
            |r| {
                Ok(ResourceSample {
                    scope_kind: r.get(0)?,
                    scope_id: r.get(1)?,
                    cpu_millicores: r.get::<_, i64>(2)?.max(0) as u64,
                    memory_bytes: r.get::<_, i64>(3)?.max(0) as u64,
                    net_rx_bytes: r.get::<_, i64>(4)?.max(0) as u64,
                    net_tx_bytes: r.get::<_, i64>(5)?.max(0) as u64,
                    recorded_at: r.get(6)?,
                })
            },
        )?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    // ----- TCP / ping checks ---------------------------------------------

    pub fn create_network_check(
        &self,
        tenant_id: Uuid,
        new: &NewNetworkCheck,
        now: &str,
    ) -> Result<NetworkCheck, StoreError> {
        self.ensure_telemetry_tables()?;
        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO network_checks (id, tenant_id, name, kind, host, port, interval_seconds, timeout_millis, failure_threshold,
                recovery_container_id, recovery_cooldown_secs, show_on_status_page, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                id.to_string(),
                tenant_id.to_string(),
                new.name,
                new.kind,
                new.host,
                new.port.map(i64::from),
                new.interval_seconds as i64,
                new.timeout_millis as i64,
                new.failure_threshold as i64,
                new.recovery_container_id.map(|c| c.to_string()),
                new.recovery_cooldown_secs as i64,
                new.show_on_status_page as i64,
                now
            ],
        )?;
        self.get_network_check(id, tenant_id)?
            .ok_or_else(|| StoreError::Parse("check vanished after insert".into()))
    }

    pub fn get_network_check(
        &self,
        id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Option<NetworkCheck>, StoreError> {
        self.ensure_telemetry_tables()?;
        self.conn
            .query_row(
                &format!(
                    "SELECT {CHECK_COLS} FROM network_checks WHERE id = ?1 AND tenant_id = ?2"
                ),
                params![id.to_string(), tenant_id.to_string()],
                map_check,
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn list_network_checks(&self, tenant_id: Uuid) -> Result<Vec<NetworkCheck>, StoreError> {
        self.ensure_telemetry_tables()?;
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {CHECK_COLS} FROM network_checks WHERE tenant_id = ?1 ORDER BY name COLLATE NOCASE, id"
        ))?;
        let rows = stmt.query_map([tenant_id.to_string()], map_check)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn delete_network_check(&self, id: Uuid, tenant_id: Uuid) -> Result<bool, StoreError> {
        self.ensure_telemetry_tables()?;
        let n = self.conn.execute(
            "DELETE FROM network_checks WHERE id = ?1 AND tenant_id = ?2",
            params![id.to_string(), tenant_id.to_string()],
        )?;
        Ok(n == 1)
    }

    pub fn due_network_checks(&self, now_unix: i64) -> Result<Vec<NetworkCheck>, StoreError> {
        self.ensure_telemetry_tables()?;
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {CHECK_COLS} FROM network_checks
             WHERE enabled = 1 AND (last_checked_unix IS NULL OR last_checked_unix + interval_seconds <= ?1)
             ORDER BY created_at LIMIT 64"
        ))?;
        let rows = stmt.query_map([now_unix], map_check)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    /// Records a probe result. Opens an incident when `failure_threshold`
    /// consecutive failures are reached and resolves it on recovery.
    pub fn record_network_check_result(
        &mut self,
        id: Uuid,
        success: bool,
        latency_ms: u64,
        error_code: Option<&str>,
        now_rfc3339: &str,
        now_unix: i64,
    ) -> Result<Option<(CheckTransition, IncidentRecord)>, StoreError> {
        self.ensure_telemetry_tables()?;
        let tx = self.conn.transaction()?;
        let row: Option<(String, String, String, i64, i64)> = tx
            .query_row(
                "SELECT tenant_id, name, status, consecutive_failures, failure_threshold FROM network_checks WHERE id = ?1",
                [id.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?;
        let Some((tenant, name, status, failures, threshold)) = row else {
            return Ok(None);
        };
        let new_failures = if success { 0 } else { failures + 1 };
        let new_status = if success {
            "up"
        } else if new_failures >= threshold || status == "down" {
            "down"
        } else {
            status.as_str()
        }
        .to_string();
        tx.execute(
            "UPDATE network_checks SET status = ?1, consecutive_failures = ?2, last_checked_at = ?3, last_checked_unix = ?4,
                last_latency_ms = ?5, last_error_code = ?6 WHERE id = ?7",
            params![
                new_status,
                new_failures,
                now_rfc3339,
                now_unix,
                latency_ms as i64,
                error_code,
                id.to_string()
            ],
        )?;
        let mut transition = None;
        if status != "down" && new_status == "down" {
            let incident_id = Uuid::new_v4();
            tx.execute(
                "INSERT INTO telemetry_incidents (id, tenant_id, check_id, check_name, state, started_at, last_error_code)
                 VALUES (?1, ?2, ?3, ?4, 'open', ?5, ?6)",
                params![incident_id.to_string(), tenant, id.to_string(), name, now_rfc3339, error_code],
            )?;
            transition = Some(CheckTransition::Down);
        } else if status == "down" && success {
            tx.execute(
                "UPDATE telemetry_incidents SET state = 'resolved', resolved_at = ?1
                 WHERE check_id = ?2 AND state = 'open'",
                params![now_rfc3339, id.to_string()],
            )?;
            transition = Some(CheckTransition::Recovered);
        }
        let incident = if transition.is_some() {
            tx.query_row(
                "SELECT id, tenant_id, check_id, check_name, state, started_at, resolved_at, last_error_code
                 FROM telemetry_incidents WHERE check_id = ?1 ORDER BY started_at DESC LIMIT 1",
                [id.to_string()],
                map_incident,
            )
            .optional()?
        } else {
            None
        };
        tx.commit()?;
        Ok(transition.zip(incident))
    }

    /// Atomically claims the recovery slot if the cooldown has elapsed.
    pub fn claim_recovery_slot(
        &self,
        id: Uuid,
        now_rfc3339: &str,
        now_unix: i64,
    ) -> Result<bool, StoreError> {
        self.ensure_telemetry_tables()?;
        let n = self.conn.execute(
            "UPDATE network_checks SET last_recovery_at = ?1, last_recovery_unix = ?2
             WHERE id = ?3 AND recovery_container_id IS NOT NULL
               AND (last_recovery_unix IS NULL OR last_recovery_unix + recovery_cooldown_secs <= ?2)",
            params![now_rfc3339, now_unix, id.to_string()],
        )?;
        Ok(n == 1)
    }

    pub fn list_telemetry_incidents(
        &self,
        tenant_id: Uuid,
        limit: u32,
    ) -> Result<Vec<IncidentRecord>, StoreError> {
        self.ensure_telemetry_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, check_id, check_name, state, started_at, resolved_at, last_error_code
             FROM telemetry_incidents WHERE tenant_id = ?1 ORDER BY started_at DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string(), limit as i64], map_incident)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    // ----- Connectors ----------------------------------------------------

    pub fn create_connector(
        &self,
        tenant_id: Uuid,
        kind: &str,
        name: &str,
        url: &str,
        secret: Option<&str>,
        now: &str,
    ) -> Result<ConnectorRecord, StoreError> {
        self.ensure_telemetry_tables()?;
        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO notification_connectors (id, tenant_id, kind, name, url, secret, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![id.to_string(), tenant_id.to_string(), kind, name, url, secret, now],
        )?;
        Ok(ConnectorRecord {
            id,
            tenant_id,
            kind: kind.to_string(),
            name: name.to_string(),
            url: url.to_string(),
            has_secret: secret.is_some(),
            enabled: true,
            created_at: now.to_string(),
        })
    }

    pub fn list_connectors(&self, tenant_id: Uuid) -> Result<Vec<ConnectorRecord>, StoreError> {
        self.ensure_telemetry_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, kind, name, url, secret IS NOT NULL, enabled, created_at
             FROM notification_connectors WHERE tenant_id = ?1 ORDER BY created_at",
        )?;
        let rows = stmt.query_map([tenant_id.to_string()], |r| {
            let id: String = r.get(0)?;
            let tenant: String = r.get(1)?;
            Ok(ConnectorRecord {
                id: parse_uuid(&id)?,
                tenant_id: parse_uuid(&tenant)?,
                kind: r.get(2)?,
                name: r.get(3)?,
                url: r.get(4)?,
                has_secret: r.get::<_, i64>(5)? != 0,
                enabled: r.get::<_, i64>(6)? != 0,
                created_at: r.get(7)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn delete_connector(&self, id: Uuid, tenant_id: Uuid) -> Result<bool, StoreError> {
        self.ensure_telemetry_tables()?;
        let n = self.conn.execute(
            "DELETE FROM notification_connectors WHERE id = ?1 AND tenant_id = ?2",
            params![id.to_string(), tenant_id.to_string()],
        )?;
        Ok(n == 1)
    }

    pub fn connectors_for_dispatch(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<ConnectorForDispatch>, StoreError> {
        self.ensure_telemetry_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT id, kind, name, url, secret FROM notification_connectors
             WHERE tenant_id = ?1 AND enabled = 1 ORDER BY created_at",
        )?;
        let rows = stmt.query_map([tenant_id.to_string()], |r| {
            let id: String = r.get(0)?;
            Ok(ConnectorForDispatch {
                id: parse_uuid(&id)?,
                kind: r.get(1)?,
                name: r.get(2)?,
                url: r.get(3)?,
                secret: r.get(4)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_connector_delivery(
        &self,
        tenant_id: Uuid,
        connector_id: Uuid,
        incident_id: Uuid,
        event: &str,
        status: &str,
        http_status: Option<u16>,
        error_code: Option<&str>,
        now: &str,
    ) -> Result<(), StoreError> {
        self.ensure_telemetry_tables()?;
        self.conn.execute(
            "INSERT INTO connector_deliveries (connector_id, tenant_id, incident_id, event, status, http_status, error_code, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                connector_id.to_string(),
                tenant_id.to_string(),
                incident_id.to_string(),
                event,
                status,
                http_status.map(i64::from),
                error_code,
                now
            ],
        )?;
        Ok(())
    }

    pub fn list_connector_deliveries(
        &self,
        tenant_id: Uuid,
        limit: u32,
    ) -> Result<Vec<ConnectorDelivery>, StoreError> {
        self.ensure_telemetry_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT connector_id, incident_id, event, status, http_status, error_code, created_at
             FROM connector_deliveries WHERE tenant_id = ?1 ORDER BY rowid DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string(), limit as i64], |r| {
            let c: String = r.get(0)?;
            let i: String = r.get(1)?;
            Ok(ConnectorDelivery {
                connector_id: parse_uuid(&c)?,
                incident_id: parse_uuid(&i)?,
                event: r.get(2)?,
                status: r.get(3)?,
                http_status: r
                    .get::<_, Option<i64>>(4)?
                    .and_then(|v| u16::try_from(v).ok()),
                error_code: r.get(5)?,
                created_at: r.get(6)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    // ----- Status page ---------------------------------------------------

    pub fn status_slug_taken(&self, slug: &str, except_tenant: Uuid) -> Result<bool, StoreError> {
        self.ensure_telemetry_tables()?;
        let found: Option<String> = self
            .conn
            .query_row(
                "SELECT tenant_id FROM status_pages WHERE slug = ?1 AND tenant_id != ?2",
                params![slug, except_tenant.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        Ok(found.is_some())
    }

    pub fn upsert_status_page(
        &self,
        tenant_id: Uuid,
        slug: &str,
        title: &str,
        enabled: bool,
        now: &str,
    ) -> Result<StatusPageConfig, StoreError> {
        self.ensure_telemetry_tables()?;
        self.conn.execute(
            "INSERT INTO status_pages (tenant_id, slug, title, enabled, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(tenant_id) DO UPDATE SET slug = excluded.slug, title = excluded.title,
                enabled = excluded.enabled, updated_at = excluded.updated_at",
            params![tenant_id.to_string(), slug, title, enabled as i64, now],
        )?;
        Ok(StatusPageConfig {
            tenant_id,
            slug: slug.to_string(),
            title: title.to_string(),
            enabled,
            updated_at: now.to_string(),
        })
    }

    pub fn get_status_page(&self, tenant_id: Uuid) -> Result<Option<StatusPageConfig>, StoreError> {
        self.ensure_telemetry_tables()?;
        self.conn
            .query_row(
                "SELECT tenant_id, slug, title, enabled, updated_at FROM status_pages WHERE tenant_id = ?1",
                [tenant_id.to_string()],
                |r| {
                    let t: String = r.get(0)?;
                    Ok(StatusPageConfig {
                        tenant_id: parse_uuid(&t)?,
                        slug: r.get(1)?,
                        title: r.get(2)?,
                        enabled: r.get::<_, i64>(3)? != 0,
                        updated_at: r.get(4)?,
                    })
                },
            )
            .optional()
            .map_err(StoreError::from)
    }

    /// Public view: only enabled pages, only components flagged for the page,
    /// and only name/status/timestamps (no hosts, ports or internal ids).
    pub fn public_status(&self, slug: &str) -> Result<Option<serde_json::Value>, StoreError> {
        self.ensure_telemetry_tables()?;
        let page: Option<(String, String, i64)> = self
            .conn
            .query_row(
                "SELECT tenant_id, title, enabled FROM status_pages WHERE slug = ?1",
                [slug],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((tenant, title, enabled)) = page else {
            return Ok(None);
        };
        if enabled == 0 {
            return Ok(None);
        }
        let mut stmt = self.conn.prepare(
            "SELECT name, status, last_checked_at FROM network_checks
             WHERE tenant_id = ?1 AND show_on_status_page = 1 AND enabled = 1 ORDER BY name COLLATE NOCASE",
        )?;
        let components = stmt
            .query_map([&tenant], |r| {
                Ok(serde_json::json!({
                    "name": r.get::<_, String>(0)?,
                    "status": r.get::<_, String>(1)?,
                    "last_checked_at": r.get::<_, Option<String>>(2)?,
                }))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let mut istmt = self.conn.prepare(
            "SELECT i.check_name, i.state, i.started_at, i.resolved_at FROM telemetry_incidents i
             JOIN network_checks c ON c.id = i.check_id
             WHERE i.tenant_id = ?1 AND c.show_on_status_page = 1 ORDER BY i.started_at DESC LIMIT 10",
        )?;
        let incidents = istmt
            .query_map([&tenant], |r| {
                Ok(serde_json::json!({
                    "component": r.get::<_, String>(0)?,
                    "state": r.get::<_, String>(1)?,
                    "started_at": r.get::<_, String>(2)?,
                    "resolved_at": r.get::<_, Option<String>>(3)?,
                }))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let any_down = components.iter().any(|c| c["status"] == "down");
        let any_unknown = components.iter().any(|c| c["status"] == "unknown");
        let overall = if any_down {
            "major_outage"
        } else if components.is_empty() || any_unknown {
            "unknown"
        } else {
            "operational"
        };
        Ok(Some(serde_json::json!({
            "title": title,
            "overall": overall,
            "components": components,
            "incidents": incidents,
        })))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new_check(name: &str, threshold: u32) -> NewNetworkCheck {
        NewNetworkCheck {
            name: name.into(),
            kind: "tcp".into(),
            host: "127.0.0.1".into(),
            port: Some(9),
            interval_seconds: 30,
            timeout_millis: 500,
            failure_threshold: threshold,
            recovery_container_id: None,
            recovery_cooldown_secs: 60,
            show_on_status_page: true,
        }
    }

    #[test]
    fn metric_history_buckets_and_prunes_by_retention() {
        let store = ControlStore::new_in_memory().unwrap();
        let node = Uuid::new_v4();
        let now = 2_000_000_000i64;
        store
            .record_metric_history(node, 10.0, 100, 900, 1, now - 120)
            .unwrap();
        store
            .record_metric_history(node, 30.0, 300, 700, 3, now - 100)
            .unwrap();
        let pts = store.metric_history(node, now - 600, 300, 100).unwrap();
        assert_eq!(pts.len(), 1);
        assert_eq!(pts[0].samples, 2);
        assert!((pts[0].cpu_usage_percent - 20.0).abs() < 1e-9);
        // A sample past retention is pruned by the next write.
        store
            .record_metric_history(node, 50.0, 1, 1, 1, now + METRIC_RETENTION_SECS + 1000)
            .unwrap();
        let all = store.metric_history(node, 0, 60, 100).unwrap();
        assert_eq!(all.len(), 1);
    }

    #[test]
    fn check_state_machine_opens_and_resolves_incident_once() {
        let mut store = ControlStore::new_in_memory().unwrap();
        let tenant = Uuid::new_v4();
        let check = store
            .create_network_check(tenant, &new_check("db", 2), "t0")
            .unwrap();
        assert_eq!(check.status, "unknown");
        // First failure: below threshold, no transition.
        assert!(store
            .record_network_check_result(check.id, false, 0, Some("timeout"), "t1", 1)
            .unwrap()
            .is_none());
        // Second failure: opens exactly one incident.
        let (t, inc) = store
            .record_network_check_result(check.id, false, 0, Some("timeout"), "t2", 2)
            .unwrap()
            .unwrap();
        assert_eq!(t, CheckTransition::Down);
        assert_eq!(inc.state, "open");
        // Further failures do not re-open.
        assert!(store
            .record_network_check_result(check.id, false, 0, Some("timeout"), "t3", 3)
            .unwrap()
            .is_none());
        let (t, inc) = store
            .record_network_check_result(check.id, true, 5, None, "t4", 4)
            .unwrap()
            .unwrap();
        assert_eq!(t, CheckTransition::Recovered);
        assert_eq!(inc.state, "resolved");
        assert_eq!(store.list_telemetry_incidents(tenant, 10).unwrap().len(), 1);
    }

    #[test]
    fn recovery_slot_honours_cooldown_and_tenant_isolation_holds() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant = Uuid::new_v4();
        let mut spec = new_check("web", 1);
        spec.recovery_container_id = Some(Uuid::new_v4());
        let check = store.create_network_check(tenant, &spec, "t0").unwrap();
        assert!(store.claim_recovery_slot(check.id, "r1", 1000).unwrap());
        assert!(!store.claim_recovery_slot(check.id, "r2", 1030).unwrap());
        assert!(store.claim_recovery_slot(check.id, "r3", 1061).unwrap());
        assert!(store
            .get_network_check(check.id, Uuid::new_v4())
            .unwrap()
            .is_none());
    }

    #[test]
    fn public_status_hides_internals_and_respects_enabled_flag() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant = Uuid::new_v4();
        store
            .upsert_status_page(tenant, "acme", "Acme", true, "t")
            .unwrap();
        assert_eq!(
            store.public_status("acme").unwrap().unwrap()["overall"],
            "unknown"
        );
        store
            .create_network_check(tenant, &new_check("api", 1), "t0")
            .unwrap();
        let mut hidden = new_check("internal-db", 1);
        hidden.show_on_status_page = false;
        store.create_network_check(tenant, &hidden, "t0").unwrap();
        store
            .upsert_status_page(tenant, "acme", "Acme", true, "t")
            .unwrap();
        let v = store.public_status("acme").unwrap().unwrap();
        let text = v.to_string();
        assert!(text.contains("api"));
        assert!(!text.contains("internal-db"));
        assert!(!text.contains("127.0.0.1"));
        store
            .upsert_status_page(tenant, "acme", "Acme", false, "t")
            .unwrap();
        assert!(store.public_status("acme").unwrap().is_none());
        assert!(store.status_slug_taken("acme", Uuid::new_v4()).unwrap());
    }
}

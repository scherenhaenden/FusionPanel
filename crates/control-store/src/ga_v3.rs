#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const GA_V3_TARGET_VERSION: &str = "v3.0.0";
pub const GA_V3_MIN_SITES: u64 = 100_000;
pub const GA_V3_MIN_NODES: u64 = 10_000;
pub const GA_V3_MAX_P99_LATENCY_MS: u64 = 500;
pub const GA_V3_MIN_CONTINENTS: usize = 2;
pub const GA_V3_MAX_RTO_SECONDS: u64 = 300;
pub const GA_V3_MAX_RPO_SECONDS: u64 = 60;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GaV3ScaleBenchmark {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub nodes_simulated: u64,
    pub sites_simulated: u64,
    pub p99_latency_ms: u64,
    pub passed: bool,
    pub recorded_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GaV3ContinentDrDrill {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub continents: Vec<String>,
    pub rto_seconds: u64,
    pub rpo_seconds: u64,
    pub data_loss_detected: bool,
    pub passed: bool,
    pub executed_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GaV3ReleaseSignoff {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub version: String,
    pub signed_by: String,
    pub pentest_remediated: bool,
    pub benchmark_id: Uuid,
    pub dr_drill_id: Uuid,
    pub signed_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GaV3StatusSummary {
    pub tenant_id: Uuid,
    pub target_version: String,
    pub scale_benchmark_passed: bool,
    pub dr_drill_passed: bool,
    pub signed_off: bool,
    pub latest_benchmark: Option<GaV3ScaleBenchmark>,
    pub latest_dr_drill: Option<GaV3ContinentDrDrill>,
    pub latest_signoff: Option<GaV3ReleaseSignoff>,
}

fn parse_uuid_col(col: usize, raw: String) -> Result<Uuid, rusqlite::Error> {
    Uuid::parse_str(&raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(col, rusqlite::types::Type::Text, Box::new(e))
    })
}

fn row_to_benchmark(row: &Row<'_>) -> Result<GaV3ScaleBenchmark, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let passed_int: i64 = row.get(5)?;
    Ok(GaV3ScaleBenchmark {
        id: parse_uuid_col(0, id_str)?,
        tenant_id: parse_uuid_col(1, tenant_str)?,
        nodes_simulated: row.get(2)?,
        sites_simulated: row.get(3)?,
        p99_latency_ms: row.get(4)?,
        passed: passed_int != 0,
        recorded_at: row.get(6)?,
    })
}

fn row_to_dr_drill(row: &Row<'_>) -> Result<GaV3ContinentDrDrill, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let continents_json: String = row.get(2)?;
    let continents: Vec<String> = serde_json::from_str(&continents_json).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
    })?;
    let data_loss_int: i64 = row.get(5)?;
    let passed_int: i64 = row.get(6)?;
    Ok(GaV3ContinentDrDrill {
        id: parse_uuid_col(0, id_str)?,
        tenant_id: parse_uuid_col(1, tenant_str)?,
        continents,
        rto_seconds: row.get(3)?,
        rpo_seconds: row.get(4)?,
        data_loss_detected: data_loss_int != 0,
        passed: passed_int != 0,
        executed_at: row.get(7)?,
    })
}

fn row_to_signoff(row: &Row<'_>) -> Result<GaV3ReleaseSignoff, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let pentest_int: i64 = row.get(4)?;
    let benchmark_str: String = row.get(5)?;
    let dr_drill_str: String = row.get(6)?;
    Ok(GaV3ReleaseSignoff {
        id: parse_uuid_col(0, id_str)?,
        tenant_id: parse_uuid_col(1, tenant_str)?,
        version: row.get(2)?,
        signed_by: row.get(3)?,
        pentest_remediated: pentest_int != 0,
        benchmark_id: parse_uuid_col(5, benchmark_str)?,
        dr_drill_id: parse_uuid_col(6, dr_drill_str)?,
        signed_at: row.get(7)?,
    })
}

impl ControlStore {
    pub fn record_v3_scale_benchmark(
        &self,
        tenant_id: Uuid,
        nodes_simulated: u64,
        sites_simulated: u64,
        p99_latency_ms: u64,
        now: &str,
    ) -> Result<GaV3ScaleBenchmark, StoreError> {
        if nodes_simulated == 0 || sites_simulated == 0 || now.trim().is_empty() {
            return Err(StoreError::Parse(
                "invalid v3.0.0 scale benchmark parameters".to_string(),
            ));
        }

        let passed = sites_simulated >= GA_V3_MIN_SITES
            && nodes_simulated >= GA_V3_MIN_NODES
            && p99_latency_ms <= GA_V3_MAX_P99_LATENCY_MS;

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO ga_v3_benchmarks (
                id, tenant_id, nodes_simulated, sites_simulated, p99_latency_ms, passed, recorded_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                id.to_string(),
                tenant_id.to_string(),
                nodes_simulated,
                sites_simulated,
                p99_latency_ms,
                if passed { 1 } else { 0 },
                now.trim(),
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, nodes_simulated, sites_simulated, p99_latency_ms, passed, recorded_at
                 FROM ga_v3_benchmarks WHERE id = ?1",
                params![id.to_string()],
                row_to_benchmark,
            )
            .map_err(StoreError::from)
    }

    pub fn record_v3_continent_dr_drill(
        &self,
        tenant_id: Uuid,
        continents: Vec<String>,
        rto_seconds: u64,
        rpo_seconds: u64,
        data_loss_detected: bool,
        now: &str,
    ) -> Result<GaV3ContinentDrDrill, StoreError> {
        let mut normalized = Vec::new();
        for continent in continents {
            let trimmed = continent.trim().to_ascii_lowercase();
            if !trimmed.is_empty() && !normalized.contains(&trimmed) {
                normalized.push(trimmed);
            }
        }
        if normalized.is_empty() || now.trim().is_empty() {
            return Err(StoreError::Parse(
                "invalid multi-continent DR drill parameters".to_string(),
            ));
        }

        let passed = normalized.len() >= GA_V3_MIN_CONTINENTS
            && !data_loss_detected
            && rto_seconds <= GA_V3_MAX_RTO_SECONDS
            && rpo_seconds <= GA_V3_MAX_RPO_SECONDS;

        let id = Uuid::new_v4();
        let continents_json = serde_json::to_string(&normalized)?;
        self.conn.execute(
            "INSERT INTO ga_v3_dr_drills (
                id, tenant_id, continents_json, rto_seconds, rpo_seconds,
                data_loss_detected, passed, executed_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                id.to_string(),
                tenant_id.to_string(),
                continents_json,
                rto_seconds,
                rpo_seconds,
                if data_loss_detected { 1 } else { 0 },
                if passed { 1 } else { 0 },
                now.trim(),
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, continents_json, rto_seconds, rpo_seconds,
                        data_loss_detected, passed, executed_at
                 FROM ga_v3_dr_drills WHERE id = ?1",
                params![id.to_string()],
                row_to_dr_drill,
            )
            .map_err(StoreError::from)
    }

    pub fn signoff_v3_ga_release(
        &self,
        tenant_id: Uuid,
        version: &str,
        signed_by: &str,
        pentest_remediated: bool,
        now: &str,
    ) -> Result<GaV3ReleaseSignoff, StoreError> {
        let version = version.trim();
        let signed_by = signed_by.trim();
        if version.is_empty() || signed_by.is_empty() || now.trim().is_empty() {
            return Err(StoreError::Parse(
                "version and signed_by must not be empty".to_string(),
            ));
        }
        if !pentest_remediated {
            return Err(StoreError::GaGateBlocked(
                "external pen-test remediation must be signed off".to_string(),
            ));
        }

        let latest_passing_benchmark: Option<GaV3ScaleBenchmark> = self
            .conn
            .query_row(
                "SELECT id, tenant_id, nodes_simulated, sites_simulated, p99_latency_ms, passed, recorded_at
                 FROM ga_v3_benchmarks
                 WHERE tenant_id = ?1 AND passed = 1
                 ORDER BY recorded_at DESC, rowid DESC
                 LIMIT 1",
                params![tenant_id.to_string()],
                row_to_benchmark,
            )
            .optional()?;
        let benchmark = latest_passing_benchmark.ok_or_else(|| {
            StoreError::GaGateBlocked(
                "100,000-site scale benchmark gate has not passed".to_string(),
            )
        })?;

        let latest_passing_dr_drill: Option<GaV3ContinentDrDrill> = self
            .conn
            .query_row(
                "SELECT id, tenant_id, continents_json, rto_seconds, rpo_seconds,
                        data_loss_detected, passed, executed_at
                 FROM ga_v3_dr_drills
                 WHERE tenant_id = ?1 AND passed = 1
                 ORDER BY executed_at DESC, rowid DESC
                 LIMIT 1",
                params![tenant_id.to_string()],
                row_to_dr_drill,
            )
            .optional()?;
        let dr_drill = latest_passing_dr_drill.ok_or_else(|| {
            StoreError::GaGateBlocked("multi-continent DR drill gate has not passed".to_string())
        })?;

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO ga_v3_signoffs (
                id, tenant_id, version, signed_by, pentest_remediated,
                benchmark_id, dr_drill_id, signed_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                id.to_string(),
                tenant_id.to_string(),
                version,
                signed_by,
                1,
                benchmark.id.to_string(),
                dr_drill.id.to_string(),
                now.trim(),
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, version, signed_by, pentest_remediated,
                        benchmark_id, dr_drill_id, signed_at
                 FROM ga_v3_signoffs WHERE id = ?1",
                params![id.to_string()],
                row_to_signoff,
            )
            .map_err(StoreError::from)
    }

    pub fn get_v3_ga_status(&self, tenant_id: Uuid) -> Result<GaV3StatusSummary, StoreError> {
        let latest_benchmark = self
            .conn
            .query_row(
                "SELECT id, tenant_id, nodes_simulated, sites_simulated, p99_latency_ms, passed, recorded_at
                 FROM ga_v3_benchmarks
                 WHERE tenant_id = ?1
                 ORDER BY recorded_at DESC, rowid DESC
                 LIMIT 1",
                params![tenant_id.to_string()],
                row_to_benchmark,
            )
            .optional()?;

        let latest_dr_drill = self
            .conn
            .query_row(
                "SELECT id, tenant_id, continents_json, rto_seconds, rpo_seconds,
                        data_loss_detected, passed, executed_at
                 FROM ga_v3_dr_drills
                 WHERE tenant_id = ?1
                 ORDER BY executed_at DESC, rowid DESC
                 LIMIT 1",
                params![tenant_id.to_string()],
                row_to_dr_drill,
            )
            .optional()?;

        let latest_signoff = self
            .conn
            .query_row(
                "SELECT id, tenant_id, version, signed_by, pentest_remediated,
                        benchmark_id, dr_drill_id, signed_at
                 FROM ga_v3_signoffs
                 WHERE tenant_id = ?1
                 ORDER BY signed_at DESC, rowid DESC
                 LIMIT 1",
                params![tenant_id.to_string()],
                row_to_signoff,
            )
            .optional()?;

        let scale_benchmark_passed = latest_benchmark.as_ref().is_some_and(|b| b.passed);
        let dr_drill_passed = latest_dr_drill.as_ref().is_some_and(|d| d.passed);
        let signed_off = latest_signoff.is_some();

        Ok(GaV3StatusSummary {
            tenant_id,
            target_version: GA_V3_TARGET_VERSION.to_string(),
            scale_benchmark_passed,
            dr_drill_passed,
            signed_off,
            latest_benchmark,
            latest_dr_drill,
            latest_signoff,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_benchmark_gate_requires_100k_sites() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant = Uuid::new_v4();

        let under_scale = store
            .record_v3_scale_benchmark(tenant, 10_000, 99_999, 180, "2026-12-17T17:00:00Z")
            .unwrap();
        assert!(!under_scale.passed);

        let at_scale = store
            .record_v3_scale_benchmark(tenant, 10_000, 100_000, 195, "2026-12-17T17:01:00Z")
            .unwrap();
        assert!(at_scale.passed);
        assert_eq!(at_scale.sites_simulated, 100_000);
    }

    #[test]
    fn multi_continent_dr_drill_gate_requires_two_continents_and_zero_data_loss() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant = Uuid::new_v4();

        let single_continent = store
            .record_v3_continent_dr_drill(
                tenant,
                vec!["eu".to_string()],
                120,
                15,
                false,
                "2026-12-17T17:00:00Z",
            )
            .unwrap();
        assert!(!single_continent.passed);

        let data_loss = store
            .record_v3_continent_dr_drill(
                tenant,
                vec!["eu".to_string(), "na".to_string()],
                120,
                15,
                true,
                "2026-12-17T17:01:00Z",
            )
            .unwrap();
        assert!(!data_loss.passed);

        let green = store
            .record_v3_continent_dr_drill(
                tenant,
                vec!["eu".to_string(), "na".to_string(), "apac".to_string()],
                90,
                10,
                false,
                "2026-12-17T17:02:00Z",
            )
            .unwrap();
        assert!(green.passed);
        assert_eq!(green.continents, vec!["eu", "na", "apac"]);
    }

    #[test]
    fn signoff_blocked_when_under_100k_sites() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant = Uuid::new_v4();

        let bench = store
            .record_v3_scale_benchmark(tenant, 10_000, 50_000, 120, "2026-12-17T17:00:00Z")
            .unwrap();
        assert!(!bench.passed);

        let drill = store
            .record_v3_continent_dr_drill(
                tenant,
                vec!["eu".to_string(), "na".to_string()],
                95,
                12,
                false,
                "2026-12-17T17:01:00Z",
            )
            .unwrap();
        assert!(drill.passed);

        let err = store
            .signoff_v3_ga_release(
                tenant,
                "v3.0.0",
                "release-eng@fusionpanel.io",
                true,
                "2026-12-17T17:02:00Z",
            )
            .unwrap_err();
        assert!(matches!(err, StoreError::GaGateBlocked(_)));

        let status = store.get_v3_ga_status(tenant).unwrap();
        assert!(!status.scale_benchmark_passed);
        assert!(status.dr_drill_passed);
        assert!(!status.signed_off);
    }

    #[test]
    fn green_v3_ga_signoff_succeeds_after_all_gates_pass() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant = Uuid::new_v4();

        let bench = store
            .record_v3_scale_benchmark(tenant, 10_000, 100_000, 210, "2026-12-17T17:00:00Z")
            .unwrap();
        assert!(bench.passed);

        let drill = store
            .record_v3_continent_dr_drill(
                tenant,
                vec!["na".to_string(), "eu".to_string(), "apac".to_string()],
                85,
                5,
                false,
                "2026-12-17T17:01:00Z",
            )
            .unwrap();
        assert!(drill.passed);

        let signoff = store
            .signoff_v3_ga_release(
                tenant,
                "v3.0.0",
                "release-lead@fusionpanel.io",
                true,
                "2026-12-17T17:02:00Z",
            )
            .unwrap();
        assert_eq!(signoff.version, "v3.0.0");
        assert_eq!(signoff.benchmark_id, bench.id);
        assert_eq!(signoff.dr_drill_id, drill.id);
        assert!(signoff.pentest_remediated);

        let status = store.get_v3_ga_status(tenant).unwrap();
        assert!(status.scale_benchmark_passed);
        assert!(status.dr_drill_passed);
        assert!(status.signed_off);
        assert_eq!(status.target_version, "v3.0.0");
    }
}

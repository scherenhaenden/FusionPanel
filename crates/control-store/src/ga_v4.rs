#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const GA_V4_TARGET_VERSION: &str = "v4.0.0";
pub const GA_V4_MIN_SITES: u64 = 500_000;
pub const GA_V4_MIN_NODES: u64 = 50_000;
pub const GA_V4_MAX_P99_LATENCY_MS: u64 = 500;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GaV4PlanetBenchmark {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub nodes_simulated: u64,
    pub sites_simulated: u64,
    pub p99_latency_ms: u64,
    pub active_active_dr_verified: bool,
    pub passed: bool,
    pub recorded_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GaV4ReleaseSignoff {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub version: String,
    pub signed_by: String,
    pub active_active_dr_verified: bool,
    pub benchmark_id: Uuid,
    pub signed_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GaV4StatusSummary {
    pub tenant_id: Uuid,
    pub target_version: String,
    pub planet_benchmark_passed: bool,
    pub active_active_dr_verified: bool,
    pub signed_off: bool,
    pub latest_benchmark: Option<GaV4PlanetBenchmark>,
    pub latest_signoff: Option<GaV4ReleaseSignoff>,
}

fn parse_uuid_col(col: usize, raw: String) -> Result<Uuid, rusqlite::Error> {
    Uuid::parse_str(&raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(col, rusqlite::types::Type::Text, Box::new(e))
    })
}

fn row_to_benchmark(row: &Row<'_>) -> Result<GaV4PlanetBenchmark, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let dr_int: i64 = row.get(5)?;
    let passed_int: i64 = row.get(6)?;
    Ok(GaV4PlanetBenchmark {
        id: parse_uuid_col(0, id_str)?,
        tenant_id: parse_uuid_col(1, tenant_str)?,
        nodes_simulated: row.get(2)?,
        sites_simulated: row.get(3)?,
        p99_latency_ms: row.get(4)?,
        active_active_dr_verified: dr_int != 0,
        passed: passed_int != 0,
        recorded_at: row.get(7)?,
    })
}

fn row_to_signoff(row: &Row<'_>) -> Result<GaV4ReleaseSignoff, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let dr_int: i64 = row.get(4)?;
    let benchmark_str: String = row.get(5)?;
    Ok(GaV4ReleaseSignoff {
        id: parse_uuid_col(0, id_str)?,
        tenant_id: parse_uuid_col(1, tenant_str)?,
        version: row.get(2)?,
        signed_by: row.get(3)?,
        active_active_dr_verified: dr_int != 0,
        benchmark_id: parse_uuid_col(5, benchmark_str)?,
        signed_at: row.get(6)?,
    })
}

impl ControlStore {
    pub fn record_v4_planet_benchmark(
        &self,
        tenant_id: Uuid,
        nodes_simulated: u64,
        sites_simulated: u64,
        p99_latency_ms: u64,
        active_active_dr_verified: bool,
        now: &str,
    ) -> Result<GaV4PlanetBenchmark, StoreError> {
        if nodes_simulated == 0 || sites_simulated == 0 || now.trim().is_empty() {
            return Err(StoreError::Parse(
                "invalid v4.0.0 planet-scale benchmark parameters".to_string(),
            ));
        }

        let passed = sites_simulated >= GA_V4_MIN_SITES
            && nodes_simulated >= GA_V4_MIN_NODES
            && p99_latency_ms <= GA_V4_MAX_P99_LATENCY_MS
            && active_active_dr_verified;

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO ga_v4_benchmarks (
                id, tenant_id, nodes_simulated, sites_simulated, p99_latency_ms,
                active_active_dr_verified, passed, recorded_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                id.to_string(),
                tenant_id.to_string(),
                nodes_simulated,
                sites_simulated,
                p99_latency_ms,
                if active_active_dr_verified { 1 } else { 0 },
                if passed { 1 } else { 0 },
                now.trim(),
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, nodes_simulated, sites_simulated, p99_latency_ms,
                        active_active_dr_verified, passed, recorded_at
                 FROM ga_v4_benchmarks WHERE id = ?1",
                params![id.to_string()],
                row_to_benchmark,
            )
            .map_err(StoreError::from)
    }

    pub fn signoff_v4_ga_release(
        &self,
        tenant_id: Uuid,
        version: &str,
        signed_by: &str,
        active_active_dr_verified: bool,
        now: &str,
    ) -> Result<GaV4ReleaseSignoff, StoreError> {
        let version = version.trim();
        let signed_by = signed_by.trim();
        if version.is_empty() || signed_by.is_empty() || now.trim().is_empty() {
            return Err(StoreError::Parse(
                "version and signed_by must not be empty".to_string(),
            ));
        }
        if !active_active_dr_verified {
            return Err(StoreError::GaGateBlocked(
                "active-active DR verification must be signed off".to_string(),
            ));
        }

        let latest_passing_benchmark: Option<GaV4PlanetBenchmark> = self
            .conn
            .query_row(
                "SELECT id, tenant_id, nodes_simulated, sites_simulated, p99_latency_ms,
                        active_active_dr_verified, passed, recorded_at
                 FROM ga_v4_benchmarks
                 WHERE tenant_id = ?1 AND passed = 1
                 ORDER BY recorded_at DESC, rowid DESC
                 LIMIT 1",
                params![tenant_id.to_string()],
                row_to_benchmark,
            )
            .optional()?;
        let benchmark = latest_passing_benchmark.ok_or_else(|| {
            StoreError::GaGateBlocked(
                "500,000-site / 50,000-node planet-scale benchmark gate has not passed".to_string(),
            )
        })?;

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO ga_v4_signoffs (
                id, tenant_id, version, signed_by, active_active_dr_verified,
                benchmark_id, signed_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                id.to_string(),
                tenant_id.to_string(),
                version,
                signed_by,
                1,
                benchmark.id.to_string(),
                now.trim(),
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, version, signed_by, active_active_dr_verified,
                        benchmark_id, signed_at
                 FROM ga_v4_signoffs WHERE id = ?1",
                params![id.to_string()],
                row_to_signoff,
            )
            .map_err(StoreError::from)
    }

    pub fn get_v4_ga_status(&self, tenant_id: Uuid) -> Result<GaV4StatusSummary, StoreError> {
        let latest_benchmark = self
            .conn
            .query_row(
                "SELECT id, tenant_id, nodes_simulated, sites_simulated, p99_latency_ms,
                        active_active_dr_verified, passed, recorded_at
                 FROM ga_v4_benchmarks
                 WHERE tenant_id = ?1
                 ORDER BY recorded_at DESC, rowid DESC
                 LIMIT 1",
                params![tenant_id.to_string()],
                row_to_benchmark,
            )
            .optional()?;

        let latest_signoff = self
            .conn
            .query_row(
                "SELECT id, tenant_id, version, signed_by, active_active_dr_verified,
                        benchmark_id, signed_at
                 FROM ga_v4_signoffs
                 WHERE tenant_id = ?1
                 ORDER BY signed_at DESC, rowid DESC
                 LIMIT 1",
                params![tenant_id.to_string()],
                row_to_signoff,
            )
            .optional()?;

        let planet_benchmark_passed = latest_benchmark.as_ref().is_some_and(|b| b.passed);
        let active_active_dr_verified = latest_benchmark
            .as_ref()
            .is_some_and(|b| b.active_active_dr_verified);
        let signed_off = latest_signoff.is_some();

        Ok(GaV4StatusSummary {
            tenant_id,
            target_version: GA_V4_TARGET_VERSION.to_string(),
            planet_benchmark_passed,
            active_active_dr_verified,
            signed_off,
            latest_benchmark,
            latest_signoff,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn planet_benchmark_gate_requires_500k_sites_50k_nodes_and_active_active_dr() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant = Uuid::new_v4();

        let under_sites = store
            .record_v4_planet_benchmark(tenant, 50_000, 499_999, 180, true, "2026-12-17T18:00:00Z")
            .unwrap();
        assert!(!under_sites.passed);

        let under_nodes = store
            .record_v4_planet_benchmark(tenant, 49_999, 500_000, 180, true, "2026-12-17T18:01:00Z")
            .unwrap();
        assert!(!under_nodes.passed);

        let without_dr = store
            .record_v4_planet_benchmark(tenant, 50_000, 500_000, 180, false, "2026-12-17T18:02:00Z")
            .unwrap();
        assert!(!without_dr.passed);

        let at_scale = store
            .record_v4_planet_benchmark(tenant, 50_000, 500_000, 195, true, "2026-12-17T18:03:00Z")
            .unwrap();
        assert!(at_scale.passed);
        assert_eq!(at_scale.sites_simulated, 500_000);
        assert_eq!(at_scale.nodes_simulated, 50_000);
    }

    #[test]
    fn signoff_blocked_when_below_500k_sites_or_50k_nodes_threshold() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant = Uuid::new_v4();

        let bench = store
            .record_v4_planet_benchmark(tenant, 25_000, 250_000, 140, true, "2026-12-17T18:00:00Z")
            .unwrap();
        assert!(!bench.passed);

        let err = store
            .signoff_v4_ga_release(
                tenant,
                "v4.0.0",
                "release-eng@fusionpanel.io",
                true,
                "2026-12-17T18:01:00Z",
            )
            .unwrap_err();
        assert!(matches!(err, StoreError::GaGateBlocked(_)));

        let status = store.get_v4_ga_status(tenant).unwrap();
        assert!(!status.planet_benchmark_passed);
        assert!(status.active_active_dr_verified);
        assert!(!status.signed_off);
    }

    #[test]
    fn green_v4_ga_signoff_succeeds_after_planet_gate_passes() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant = Uuid::new_v4();

        let bench = store
            .record_v4_planet_benchmark(tenant, 50_000, 500_000, 190, true, "2026-12-17T18:00:00Z")
            .unwrap();
        assert!(bench.passed);

        let signoff = store
            .signoff_v4_ga_release(
                tenant,
                "v4.0.0",
                "release-lead@fusionpanel.io",
                true,
                "2026-12-17T18:01:00Z",
            )
            .unwrap();
        assert_eq!(signoff.version, "v4.0.0");
        assert_eq!(signoff.benchmark_id, bench.id);
        assert!(signoff.active_active_dr_verified);

        let status = store.get_v4_ga_status(tenant).unwrap();
        assert!(status.planet_benchmark_passed);
        assert!(status.active_active_dr_verified);
        assert!(status.signed_off);
        assert_eq!(status.target_version, "v4.0.0");
    }
}

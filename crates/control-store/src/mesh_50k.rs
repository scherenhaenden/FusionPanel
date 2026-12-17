#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const MIN_MESH_50K_NODES: u64 = 50_000;
pub const MIN_MESH_50K_SITES: u64 = 500_000;
pub const MAX_GOSSIP_CONVERGENCE_MS: u64 = 5_000;
pub const MAX_P99_SYNC_LATENCY_MS: u64 = 500;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewContinentalSuperCellSpec {
    pub tenant_id: Uuid,
    pub name: String,
    pub continent: String,
    pub region_cells: u32,
    pub node_capacity: u64,
    pub site_capacity: u64,
    pub gossip_fanout: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ContinentalSuperCell {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub continent: String,
    pub region_cells: u32,
    pub node_capacity: u64,
    pub site_capacity: u64,
    pub gossip_fanout: u32,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Run50kBenchmarkSpec {
    pub tenant_id: Uuid,
    pub nodes_simulated: u64,
    pub sites_simulated: u64,
    pub gossip_rounds: u32,
    pub convergence_ms: u64,
    pub p99_sync_latency_ms: u64,
    pub converged: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GossipSyncBenchmark {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub super_cell_count: u32,
    pub nodes_simulated: u64,
    pub sites_simulated: u64,
    pub gossip_rounds: u32,
    pub convergence_ms: u64,
    pub p99_sync_latency_ms: u64,
    pub converged: bool,
    pub passed: bool,
    pub recorded_at: String,
}

fn parse_uuid_col(col: usize, raw: String) -> Result<Uuid, rusqlite::Error> {
    Uuid::parse_str(&raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(col, rusqlite::types::Type::Text, Box::new(e))
    })
}

fn row_to_super_cell(row: &Row<'_>) -> Result<ContinentalSuperCell, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    Ok(ContinentalSuperCell {
        id: parse_uuid_col(0, id_str)?,
        tenant_id: parse_uuid_col(1, tenant_str)?,
        name: row.get(2)?,
        continent: row.get(3)?,
        region_cells: row.get(4)?,
        node_capacity: row.get(5)?,
        site_capacity: row.get(6)?,
        gossip_fanout: row.get(7)?,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
    })
}

fn row_to_benchmark(row: &Row<'_>) -> Result<GossipSyncBenchmark, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let converged_int: i64 = row.get(8)?;
    let passed_int: i64 = row.get(9)?;
    Ok(GossipSyncBenchmark {
        id: parse_uuid_col(0, id_str)?,
        tenant_id: parse_uuid_col(1, tenant_str)?,
        super_cell_count: row.get(2)?,
        nodes_simulated: row.get(3)?,
        sites_simulated: row.get(4)?,
        gossip_rounds: row.get(5)?,
        convergence_ms: row.get(6)?,
        p99_sync_latency_ms: row.get(7)?,
        converged: converged_int != 0,
        passed: passed_int != 0,
        recorded_at: row.get(10)?,
    })
}

impl ControlStore {
    pub fn register_continental_super_cell(
        &self,
        spec: NewContinentalSuperCellSpec,
        now: &str,
    ) -> Result<ContinentalSuperCell, StoreError> {
        let name = spec.name.trim().to_ascii_lowercase();
        let continent = spec.continent.trim().to_ascii_lowercase();
        if name.is_empty()
            || continent.is_empty()
            || spec.region_cells == 0
            || spec.node_capacity == 0
            || spec.site_capacity == 0
            || spec.gossip_fanout == 0
        {
            return Err(StoreError::Parse(
                "invalid continental super-cell specification".to_string(),
            ));
        }

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO continental_super_cells (
                id, tenant_id, name, continent, region_cells, node_capacity, site_capacity,
                gossip_fanout, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                name,
                continent,
                spec.region_cells,
                spec.node_capacity,
                spec.site_capacity,
                spec.gossip_fanout,
                now,
            ],
        )?;
        self.conn
            .query_row(
                "SELECT id, tenant_id, name, continent, region_cells, node_capacity, site_capacity,
                        gossip_fanout, created_at, updated_at
                 FROM continental_super_cells WHERE id = ?1",
                params![id.to_string()],
                row_to_super_cell,
            )
            .map_err(StoreError::from)
    }

    pub fn list_continental_super_cells(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<ContinentalSuperCell>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, name, continent, region_cells, node_capacity, site_capacity,
                    gossip_fanout, created_at, updated_at
             FROM continental_super_cells WHERE tenant_id = ?1 ORDER BY name ASC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_super_cell)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn run_50k_node_500k_site_benchmark(
        &self,
        spec: Run50kBenchmarkSpec,
        now: &str,
    ) -> Result<GossipSyncBenchmark, StoreError> {
        let super_cell_count: u32 = self.conn.query_row(
            "SELECT COUNT(*) FROM continental_super_cells WHERE tenant_id = ?1",
            params![spec.tenant_id.to_string()],
            |row| row.get(0),
        )?;

        let passed = super_cell_count >= 1
            && spec.converged
            && spec.gossip_rounds >= 1
            && spec.nodes_simulated >= MIN_MESH_50K_NODES
            && spec.sites_simulated >= MIN_MESH_50K_SITES
            && spec.convergence_ms <= MAX_GOSSIP_CONVERGENCE_MS
            && spec.p99_sync_latency_ms <= MAX_P99_SYNC_LATENCY_MS;

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO mesh_50k_benchmarks (
                id, tenant_id, super_cell_count, nodes_simulated, sites_simulated,
                gossip_rounds, convergence_ms, p99_sync_latency_ms, converged, passed, recorded_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                super_cell_count,
                spec.nodes_simulated,
                spec.sites_simulated,
                spec.gossip_rounds,
                spec.convergence_ms,
                spec.p99_sync_latency_ms,
                if spec.converged { 1 } else { 0 },
                if passed { 1 } else { 0 },
                now,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, super_cell_count, nodes_simulated, sites_simulated,
                        gossip_rounds, convergence_ms, p99_sync_latency_ms, converged, passed,
                        recorded_at
                 FROM mesh_50k_benchmarks WHERE id = ?1",
                params![id.to_string()],
                row_to_benchmark,
            )
            .map_err(StoreError::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_gate_requires_50k_nodes_and_500k_sites_with_tenant_isolation() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();

        let cell = store
            .register_continental_super_cell(
                NewContinentalSuperCellSpec {
                    tenant_id: tenant_a,
                    name: "eu-central-super".to_string(),
                    continent: "EU".to_string(),
                    region_cells: 16,
                    node_capacity: 25_000,
                    site_capacity: 250_000,
                    gossip_fanout: 8,
                },
                "2026-12-17T18:00:00Z",
            )
            .unwrap();
        assert_eq!(cell.name, "eu-central-super");
        assert_eq!(cell.continent, "eu");
        assert_eq!(
            store.list_continental_super_cells(tenant_a).unwrap().len(),
            1
        );
        assert!(store
            .list_continental_super_cells(tenant_b)
            .unwrap()
            .is_empty());

        // Below 50k nodes -> fails scale gate
        let below_nodes = store
            .run_50k_node_500k_site_benchmark(
                Run50kBenchmarkSpec {
                    tenant_id: tenant_a,
                    nodes_simulated: 49_999,
                    sites_simulated: 500_000,
                    gossip_rounds: 6,
                    convergence_ms: 1_200,
                    p99_sync_latency_ms: 180,
                    converged: true,
                },
                "2026-12-17T18:01:00Z",
            )
            .unwrap();
        assert!(!below_nodes.passed);

        // Below 500k sites -> fails scale gate
        let below_sites = store
            .run_50k_node_500k_site_benchmark(
                Run50kBenchmarkSpec {
                    tenant_id: tenant_a,
                    nodes_simulated: 50_000,
                    sites_simulated: 499_999,
                    gossip_rounds: 6,
                    convergence_ms: 1_200,
                    p99_sync_latency_ms: 180,
                    converged: true,
                },
                "2026-12-17T18:02:00Z",
            )
            .unwrap();
        assert!(!below_sites.passed);

        // Meets 50k nodes and 500k sites -> passes scale gate
        let passed = store
            .run_50k_node_500k_site_benchmark(
                Run50kBenchmarkSpec {
                    tenant_id: tenant_a,
                    nodes_simulated: 52_000,
                    sites_simulated: 520_000,
                    gossip_rounds: 7,
                    convergence_ms: 1_450,
                    p99_sync_latency_ms: 210,
                    converged: true,
                },
                "2026-12-17T18:03:00Z",
            )
            .unwrap();
        assert!(passed.passed);
        assert_eq!(passed.super_cell_count, 1);
    }

    #[test]
    fn gossip_convergence_gate_rejects_unconverged_or_slow_sync() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant = Uuid::new_v4();

        store
            .register_continental_super_cell(
                NewContinentalSuperCellSpec {
                    tenant_id: tenant,
                    name: "na-east-super".to_string(),
                    continent: "NA".to_string(),
                    region_cells: 24,
                    node_capacity: 60_000,
                    site_capacity: 600_000,
                    gossip_fanout: 10,
                },
                "2026-12-17T18:10:00Z",
            )
            .unwrap();

        let unconverged = store
            .run_50k_node_500k_site_benchmark(
                Run50kBenchmarkSpec {
                    tenant_id: tenant,
                    nodes_simulated: 50_000,
                    sites_simulated: 500_000,
                    gossip_rounds: 8,
                    convergence_ms: 2_000,
                    p99_sync_latency_ms: 250,
                    converged: false,
                },
                "2026-12-17T18:11:00Z",
            )
            .unwrap();
        assert!(!unconverged.passed);

        let slow_convergence = store
            .run_50k_node_500k_site_benchmark(
                Run50kBenchmarkSpec {
                    tenant_id: tenant,
                    nodes_simulated: 50_000,
                    sites_simulated: 500_000,
                    gossip_rounds: 8,
                    convergence_ms: 5_001,
                    p99_sync_latency_ms: 250,
                    converged: true,
                },
                "2026-12-17T18:12:00Z",
            )
            .unwrap();
        assert!(!slow_convergence.passed);

        let healthy = store
            .run_50k_node_500k_site_benchmark(
                Run50kBenchmarkSpec {
                    tenant_id: tenant,
                    nodes_simulated: 55_000,
                    sites_simulated: 550_000,
                    gossip_rounds: 6,
                    convergence_ms: 1_800,
                    p99_sync_latency_ms: 190,
                    converged: true,
                },
                "2026-12-17T18:13:00Z",
            )
            .unwrap();
        assert!(healthy.passed);
    }
}

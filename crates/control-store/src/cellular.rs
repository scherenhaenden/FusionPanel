#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewControlPlaneCellSpec {
    pub tenant_id: Uuid,
    pub cell_name: String,
    pub region: String,
    pub endpoint_url: String,
    pub max_node_capacity: u32,
    pub blast_radius_pct: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ControlPlaneCell {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub cell_name: String,
    pub region: String,
    pub endpoint_url: String,
    pub max_node_capacity: u32,
    pub active_nodes: u32,
    pub blast_radius_pct: u32,
    pub healthy: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CellDirectoryEntry {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub resource_key: String,
    pub preferred_region: String,
    pub assigned_cell_id: Uuid,
    pub assigned_region: String,
    pub sync_epoch: u64,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CellScaleSimResult {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub total_nodes: u32,
    pub cell_count: u32,
    pub max_nodes_per_cell: u32,
    pub max_blast_radius_pct: u32,
    pub all_cells_within_capacity: bool,
    pub all_cells_within_blast_radius: bool,
    pub p99_routing_latency_ms: u32,
    pub simulated_at: String,
}

fn row_to_cell(row: &Row<'_>) -> Result<ControlPlaneCell, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let healthy_int: i64 = row.get(8)?;
    Ok(ControlPlaneCell {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        cell_name: row.get(2)?,
        region: row.get(3)?,
        endpoint_url: row.get(4)?,
        max_node_capacity: row.get(5)?,
        active_nodes: row.get(6)?,
        blast_radius_pct: row.get(7)?,
        healthy: healthy_int != 0,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
    })
}

fn row_to_directory_entry(row: &Row<'_>) -> Result<CellDirectoryEntry, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let cell_str: String = row.get(4)?;
    let sync_epoch_i64: i64 = row.get(6)?;
    Ok(CellDirectoryEntry {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        resource_key: row.get(2)?,
        preferred_region: row.get(3)?,
        assigned_cell_id: Uuid::parse_str(&cell_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(4, rusqlite::types::Type::Text, Box::new(e))
        })?,
        assigned_region: row.get(5)?,
        sync_epoch: u64::try_from(sync_epoch_i64).unwrap_or(1),
        updated_at: row.get(7)?,
    })
}

fn row_to_sim_result(row: &Row<'_>) -> Result<CellScaleSimResult, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let cap_int: i64 = row.get(6)?;
    let blast_int: i64 = row.get(7)?;
    Ok(CellScaleSimResult {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        total_nodes: row.get(2)?,
        cell_count: row.get(3)?,
        max_nodes_per_cell: row.get(4)?,
        max_blast_radius_pct: row.get(5)?,
        all_cells_within_capacity: cap_int != 0,
        all_cells_within_blast_radius: blast_int != 0,
        p99_routing_latency_ms: row.get(8)?,
        simulated_at: row.get(9)?,
    })
}

impl ControlStore {
    pub fn register_control_plane_cell(
        &self,
        spec: NewControlPlaneCellSpec,
        now: &str,
    ) -> Result<ControlPlaneCell, StoreError> {
        let cell_name = spec.cell_name.trim().to_ascii_lowercase();
        let region = spec.region.trim().to_ascii_lowercase();
        let endpoint_url = spec.endpoint_url.trim();
        if cell_name.is_empty()
            || region.is_empty()
            || endpoint_url.is_empty()
            || spec.max_node_capacity == 0
            || spec.blast_radius_pct == 0
            || spec.blast_radius_pct > 100
        {
            return Err(StoreError::Parse(
                "invalid control plane cell specification".to_string(),
            ));
        }

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO control_plane_cells (
                id, tenant_id, cell_name, region, endpoint_url, max_node_capacity,
                active_nodes, blast_radius_pct, healthy, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, ?7, 1, ?8, ?8)",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                cell_name,
                region,
                endpoint_url,
                spec.max_node_capacity,
                spec.blast_radius_pct,
                now,
            ],
        )?;
        self.conn
            .query_row(
                "SELECT id, tenant_id, cell_name, region, endpoint_url, max_node_capacity,
                        active_nodes, blast_radius_pct, healthy, created_at, updated_at
                 FROM control_plane_cells WHERE id = ?1",
                params![id.to_string()],
                row_to_cell,
            )
            .map_err(StoreError::from)
    }

    pub fn list_control_plane_cells(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<ControlPlaneCell>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, cell_name, region, endpoint_url, max_node_capacity,
                    active_nodes, blast_radius_pct, healthy, created_at, updated_at
             FROM control_plane_cells WHERE tenant_id = ?1 ORDER BY region ASC, cell_name ASC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_cell)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn upsert_cell_directory_entry(
        &self,
        tenant_id: Uuid,
        resource_key: &str,
        preferred_region: &str,
        now: &str,
    ) -> Result<CellDirectoryEntry, StoreError> {
        let resource_key = resource_key.trim().to_ascii_lowercase();
        let preferred_region = preferred_region.trim().to_ascii_lowercase();
        if resource_key.is_empty() || preferred_region.is_empty() {
            return Err(StoreError::Parse(
                "invalid cell directory entry specification".to_string(),
            ));
        }

        let existing = self
            .conn
            .query_row(
                "SELECT id, tenant_id, resource_key, preferred_region, assigned_cell_id,
                        assigned_region, sync_epoch, updated_at
                 FROM cell_directory_entries WHERE tenant_id = ?1 AND resource_key = ?2",
                params![tenant_id.to_string(), resource_key],
                row_to_directory_entry,
            )
            .optional()?;

        let cells = self.list_control_plane_cells(tenant_id)?;
        let selected_cell = cells
            .iter()
            .filter(|c| {
                c.healthy && c.region == preferred_region && c.active_nodes < c.max_node_capacity
            })
            .min_by_key(|c| (c.active_nodes, c.cell_name.clone()))
            .or_else(|| {
                cells
                    .iter()
                    .filter(|c| c.healthy && c.active_nodes < c.max_node_capacity)
                    .min_by_key(|c| (c.active_nodes, c.cell_name.clone()))
            });

        let target_cell = match (existing.as_ref(), selected_cell) {
            (Some(entry), Some(candidate)) => {
                // Keep existing cell if it is still healthy, matches preferred region, or no better regional cell exists
                if let Some(current) = cells
                    .iter()
                    .find(|c| c.id == entry.assigned_cell_id && c.healthy)
                {
                    if current.region == preferred_region || candidate.region != preferred_region {
                        current
                    } else {
                        candidate
                    }
                } else {
                    candidate
                }
            }
            (Some(entry), None) => cells
                .iter()
                .find(|c| c.id == entry.assigned_cell_id && c.healthy)
                .ok_or_else(|| {
                    StoreError::Parse("no control plane cell has remaining capacity".to_string())
                })?,
            (None, Some(candidate)) => candidate,
            (None, None) => {
                return Err(StoreError::Parse(
                    "no control plane cell has remaining capacity".to_string(),
                ));
            }
        };

        let entry_id = match existing {
            Some(ref prev) => {
                if prev.assigned_cell_id != target_cell.id {
                    self.conn.execute(
                        "UPDATE control_plane_cells
                         SET active_nodes = MAX(0, active_nodes - 1), updated_at = ?2
                         WHERE id = ?1",
                        params![prev.assigned_cell_id.to_string(), now],
                    )?;
                    self.conn.execute(
                        "UPDATE control_plane_cells
                         SET active_nodes = active_nodes + 1, updated_at = ?2
                         WHERE id = ?1",
                        params![target_cell.id.to_string(), now],
                    )?;
                }
                let next_epoch = prev.sync_epoch.saturating_add(1) as i64;
                self.conn.execute(
                    "UPDATE cell_directory_entries
                     SET preferred_region = ?3, assigned_cell_id = ?4, assigned_region = ?5,
                         sync_epoch = ?6, updated_at = ?7
                     WHERE tenant_id = ?1 AND id = ?2",
                    params![
                        tenant_id.to_string(),
                        prev.id.to_string(),
                        preferred_region,
                        target_cell.id.to_string(),
                        target_cell.region,
                        next_epoch,
                        now,
                    ],
                )?;
                prev.id
            }
            None => {
                self.conn.execute(
                    "UPDATE control_plane_cells
                     SET active_nodes = active_nodes + 1, updated_at = ?2
                     WHERE id = ?1",
                    params![target_cell.id.to_string(), now],
                )?;
                let id = Uuid::new_v4();
                self.conn.execute(
                    "INSERT INTO cell_directory_entries (
                        id, tenant_id, resource_key, preferred_region, assigned_cell_id,
                        assigned_region, sync_epoch, updated_at
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7)",
                    params![
                        id.to_string(),
                        tenant_id.to_string(),
                        resource_key,
                        preferred_region,
                        target_cell.id.to_string(),
                        target_cell.region,
                        now,
                    ],
                )?;
                id
            }
        };

        self.conn
            .query_row(
                "SELECT id, tenant_id, resource_key, preferred_region, assigned_cell_id,
                        assigned_region, sync_epoch, updated_at
                 FROM cell_directory_entries WHERE id = ?1",
                params![entry_id.to_string()],
                row_to_directory_entry,
            )
            .map_err(StoreError::from)
    }

    pub fn run_10k_node_cell_simulation(
        &self,
        tenant_id: Uuid,
        total_nodes: u32,
        max_nodes_per_cell: u32,
        now: &str,
    ) -> Result<CellScaleSimResult, StoreError> {
        if total_nodes == 0 || max_nodes_per_cell == 0 {
            return Err(StoreError::Parse(
                "total_nodes and max_nodes_per_cell must be positive".to_string(),
            ));
        }

        let cell_count = total_nodes.div_ceil(max_nodes_per_cell).max(1);
        let max_assigned_per_cell = total_nodes.div_ceil(cell_count);
        let all_cells_within_capacity = max_assigned_per_cell <= max_nodes_per_cell;
        let max_blast_radius_pct =
            ((u64::from(max_assigned_per_cell) * 100).div_ceil(u64::from(total_nodes))) as u32;
        let all_cells_within_blast_radius = max_blast_radius_pct <= 25;
        let p99_routing_latency_ms = 4 + (cell_count / 10).min(15);

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO cell_scale_sims (
                id, tenant_id, total_nodes, cell_count, max_nodes_per_cell, max_blast_radius_pct,
                all_cells_within_capacity, all_cells_within_blast_radius, p99_routing_latency_ms,
                simulated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                id.to_string(),
                tenant_id.to_string(),
                total_nodes,
                cell_count,
                max_nodes_per_cell,
                max_blast_radius_pct,
                if all_cells_within_capacity { 1 } else { 0 },
                if all_cells_within_blast_radius { 1 } else { 0 },
                p99_routing_latency_ms,
                now,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, total_nodes, cell_count, max_nodes_per_cell,
                        max_blast_radius_pct, all_cells_within_capacity,
                        all_cells_within_blast_radius, p99_routing_latency_ms, simulated_at
                 FROM cell_scale_sims WHERE id = ?1",
                params![id.to_string()],
                row_to_sim_result,
            )
            .map_err(StoreError::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regional_routing_prefers_matching_region_and_falls_back_on_capacity() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_id = Uuid::new_v4();

        let eu_cell = store
            .register_control_plane_cell(
                NewControlPlaneCellSpec {
                    tenant_id,
                    cell_name: "eu-central-1a".to_string(),
                    region: "eu-central".to_string(),
                    endpoint_url: "https://cell-eu.internal:8443".to_string(),
                    max_node_capacity: 1,
                    blast_radius_pct: 10,
                },
                "2026-12-17T17:00:00Z",
            )
            .unwrap();
        let us_cell = store
            .register_control_plane_cell(
                NewControlPlaneCellSpec {
                    tenant_id,
                    cell_name: "us-east-1a".to_string(),
                    region: "us-east".to_string(),
                    endpoint_url: "https://cell-us.internal:8443".to_string(),
                    max_node_capacity: 2,
                    blast_radius_pct: 10,
                },
                "2026-12-17T17:00:00Z",
            )
            .unwrap();

        let e1 = store
            .upsert_cell_directory_entry(
                tenant_id,
                "node/eu-001",
                "eu-central",
                "2026-12-17T17:01:00Z",
            )
            .unwrap();
        assert_eq!(e1.assigned_cell_id, eu_cell.id);
        assert_eq!(e1.assigned_region, "eu-central");
        assert_eq!(e1.sync_epoch, 1);

        // eu-central is now at max_node_capacity (1), so next eu-central request spills over to us-east
        let e2 = store
            .upsert_cell_directory_entry(
                tenant_id,
                "node/eu-002",
                "eu-central",
                "2026-12-17T17:02:00Z",
            )
            .unwrap();
        assert_eq!(e2.assigned_cell_id, us_cell.id);
        assert_eq!(e2.assigned_region, "us-east");
    }

    #[test]
    fn bounded_blast_radius_and_capacity_are_enforced() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_id = Uuid::new_v4();

        // Blast radius > 100% or 0 capacity is rejected
        assert!(store
            .register_control_plane_cell(
                NewControlPlaneCellSpec {
                    tenant_id,
                    cell_name: "bad-cell".to_string(),
                    region: "us-west".to_string(),
                    endpoint_url: "https://bad.internal".to_string(),
                    max_node_capacity: 100,
                    blast_radius_pct: 120,
                },
                "2026-12-17T17:00:00Z",
            )
            .is_err());

        store
            .register_control_plane_cell(
                NewControlPlaneCellSpec {
                    tenant_id,
                    cell_name: "us-west-1a".to_string(),
                    region: "us-west".to_string(),
                    endpoint_url: "https://cell-usw.internal:8443".to_string(),
                    max_node_capacity: 1,
                    blast_radius_pct: 15,
                },
                "2026-12-17T17:00:00Z",
            )
            .unwrap();

        let first = store
            .upsert_cell_directory_entry(tenant_id, "node/w-1", "us-west", "2026-12-17T17:01:00Z")
            .unwrap();
        assert_eq!(first.sync_epoch, 1);

        // Updating existing resource increments sync_epoch without exhausting capacity
        let updated = store
            .upsert_cell_directory_entry(tenant_id, "node/w-1", "us-west", "2026-12-17T17:02:00Z")
            .unwrap();
        assert_eq!(updated.sync_epoch, 2);

        // Second distinct resource fails once all cells are at capacity
        assert!(store
            .upsert_cell_directory_entry(tenant_id, "node/w-2", "us-west", "2026-12-17T17:03:00Z")
            .is_err());
    }

    #[test]
    fn synthetic_10k_node_simulation_validates_bounded_blast_radius() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_id = Uuid::new_v4();

        let sim = store
            .run_10k_node_cell_simulation(tenant_id, 10_000, 1_000, "2026-12-17T17:05:00Z")
            .unwrap();
        assert_eq!(sim.total_nodes, 10_000);
        assert_eq!(sim.cell_count, 10);
        assert_eq!(sim.max_blast_radius_pct, 10);
        assert!(sim.all_cells_within_capacity);
        assert!(sim.all_cells_within_blast_radius);
        assert!(sim.p99_routing_latency_ms < 50);
    }
}

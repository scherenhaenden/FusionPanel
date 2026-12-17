#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EdgeMeshPopState {
    Connected,
    PartitionedAutonomous,
    Resyncing,
}

impl EdgeMeshPopState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Connected => "connected",
            Self::PartitionedAutonomous => "partitioned_autonomous",
            Self::Resyncing => "resyncing",
        }
    }

    pub fn parse(value: &str) -> Result<Self, StoreError> {
        match value {
            "connected" => Ok(Self::Connected),
            "partitioned_autonomous" => Ok(Self::PartitionedAutonomous),
            "resyncing" => Ok(Self::Resyncing),
            other => Err(StoreError::Parse(format!(
                "unknown edge mesh POP state '{other}'"
            ))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewSovereignEdgePopSpec {
    pub tenant_id: Uuid,
    pub pop_code: String,
    pub region: String,
    pub cache_capacity_mb: u64,
    pub autonomous_ttl_seconds: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SovereignEdgePop {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub pop_code: String,
    pub region: String,
    pub state: EdgeMeshPopState,
    pub cache_capacity_mb: u64,
    pub autonomous_ttl_seconds: u64,
    pub cached_entries: u64,
    pub pending_mutations: u64,
    pub last_synced_revision: u64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EdgePartitionResync {
    pub id: Uuid,
    pub pop_id: Uuid,
    pub tenant_id: Uuid,
    pub replayed_mutations: u64,
    pub conflict_count: u64,
    pub target_revision: u64,
    pub deterministic_digest: String,
    pub completed_at: String,
}

fn row_to_pop(row: &Row<'_>) -> Result<SovereignEdgePop, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let state_str: String = row.get(4)?;
    let state = EdgeMeshPopState::parse(&state_str).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(4, rusqlite::types::Type::Text, Box::new(e))
    })?;
    Ok(SovereignEdgePop {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        pop_code: row.get(2)?,
        region: row.get(3)?,
        state,
        cache_capacity_mb: row.get(5)?,
        autonomous_ttl_seconds: row.get(6)?,
        cached_entries: row.get(7)?,
        pending_mutations: row.get(8)?,
        last_synced_revision: row.get(9)?,
        created_at: row.get(10)?,
        updated_at: row.get(11)?,
    })
}

fn row_to_resync(row: &Row<'_>) -> Result<EdgePartitionResync, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let pop_str: String = row.get(1)?;
    let tenant_str: String = row.get(2)?;
    Ok(EdgePartitionResync {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        pop_id: Uuid::parse_str(&pop_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
        })?,
        replayed_mutations: row.get(3)?,
        conflict_count: row.get(4)?,
        target_revision: row.get(5)?,
        deterministic_digest: row.get(6)?,
        completed_at: row.get(7)?,
    })
}

impl ControlStore {
    pub fn register_sovereign_pop(
        &self,
        spec: NewSovereignEdgePopSpec,
        now: &str,
    ) -> Result<SovereignEdgePop, StoreError> {
        let pop_code = spec.pop_code.trim().to_ascii_lowercase();
        let region = spec.region.trim().to_ascii_lowercase();
        if pop_code.is_empty()
            || region.is_empty()
            || spec.cache_capacity_mb == 0
            || spec.autonomous_ttl_seconds == 0
        {
            return Err(StoreError::Parse(
                "invalid sovereign edge POP specification".to_string(),
            ));
        }

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO sovereign_edge_pops (
                id, tenant_id, pop_code, region, state, cache_capacity_mb,
                autonomous_ttl_seconds, cached_entries, pending_mutations,
                last_synced_revision, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, 0, 1, ?8, ?8)",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                pop_code,
                region,
                EdgeMeshPopState::Connected.as_str(),
                spec.cache_capacity_mb,
                spec.autonomous_ttl_seconds,
                now,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, pop_code, region, state, cache_capacity_mb,
                        autonomous_ttl_seconds, cached_entries, pending_mutations,
                        last_synced_revision, created_at, updated_at
                 FROM sovereign_edge_pops WHERE id = ?1",
                params![id.to_string()],
                row_to_pop,
            )
            .map_err(StoreError::from)
    }

    pub fn list_sovereign_pops(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<SovereignEdgePop>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, pop_code, region, state, cache_capacity_mb,
                    autonomous_ttl_seconds, cached_entries, pending_mutations,
                    last_synced_revision, created_at, updated_at
             FROM sovereign_edge_pops WHERE tenant_id = ?1 ORDER BY pop_code ASC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_pop)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn mark_pop_partitioned(
        &self,
        tenant_id: Uuid,
        pop_id: Uuid,
        cached_entries: u64,
        pending_mutations: u64,
        now: &str,
    ) -> Result<SovereignEdgePop, StoreError> {
        let existing = self
            .conn
            .query_row(
                "SELECT id, tenant_id, pop_code, region, state, cache_capacity_mb,
                        autonomous_ttl_seconds, cached_entries, pending_mutations,
                        last_synced_revision, created_at, updated_at
                 FROM sovereign_edge_pops WHERE tenant_id = ?1 AND id = ?2",
                params![tenant_id.to_string(), pop_id.to_string()],
                row_to_pop,
            )
            .optional()?
            .ok_or(StoreError::NotFound(pop_id))?;

        self.conn.execute(
            "UPDATE sovereign_edge_pops
             SET state = ?3, cached_entries = ?4, pending_mutations = ?5, updated_at = ?6
             WHERE tenant_id = ?1 AND id = ?2",
            params![
                tenant_id.to_string(),
                existing.id.to_string(),
                EdgeMeshPopState::PartitionedAutonomous.as_str(),
                cached_entries,
                pending_mutations,
                now,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, pop_code, region, state, cache_capacity_mb,
                        autonomous_ttl_seconds, cached_entries, pending_mutations,
                        last_synced_revision, created_at, updated_at
                 FROM sovereign_edge_pops WHERE tenant_id = ?1 AND id = ?2",
                params![tenant_id.to_string(), pop_id.to_string()],
                row_to_pop,
            )
            .map_err(StoreError::from)
    }

    pub fn resync_partitioned_pop(
        &self,
        tenant_id: Uuid,
        pop_id: Uuid,
        target_revision: u64,
        conflict_count: u64,
        deterministic_digest: &str,
        now: &str,
    ) -> Result<(EdgePartitionResync, SovereignEdgePop), StoreError> {
        let digest = deterministic_digest.trim();
        if digest.is_empty() {
            return Err(StoreError::Parse(
                "deterministic_digest must not be empty".to_string(),
            ));
        }

        let pop = self
            .conn
            .query_row(
                "SELECT id, tenant_id, pop_code, region, state, cache_capacity_mb,
                        autonomous_ttl_seconds, cached_entries, pending_mutations,
                        last_synced_revision, created_at, updated_at
                 FROM sovereign_edge_pops WHERE tenant_id = ?1 AND id = ?2",
                params![tenant_id.to_string(), pop_id.to_string()],
                row_to_pop,
            )
            .optional()?
            .ok_or(StoreError::NotFound(pop_id))?;

        if pop.state == EdgeMeshPopState::Connected {
            return Err(StoreError::Parse(
                "sovereign edge POP is not partitioned".to_string(),
            ));
        }
        if target_revision < pop.last_synced_revision {
            return Err(StoreError::Parse(
                "target_revision must not regress below last_synced_revision".to_string(),
            ));
        }

        self.conn.execute(
            "UPDATE sovereign_edge_pops
             SET state = ?3, updated_at = ?4
             WHERE tenant_id = ?1 AND id = ?2",
            params![
                tenant_id.to_string(),
                pop_id.to_string(),
                EdgeMeshPopState::Resyncing.as_str(),
                now,
            ],
        )?;

        let resync_id = Uuid::new_v4();
        let replayed_mutations = pop.pending_mutations;
        self.conn.execute(
            "INSERT INTO edge_partition_resyncs (
                id, pop_id, tenant_id, replayed_mutations, conflict_count,
                target_revision, deterministic_digest, completed_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                resync_id.to_string(),
                pop_id.to_string(),
                tenant_id.to_string(),
                replayed_mutations,
                conflict_count,
                target_revision,
                digest,
                now,
            ],
        )?;

        self.conn.execute(
            "UPDATE sovereign_edge_pops
             SET state = ?3, pending_mutations = 0, last_synced_revision = ?4, updated_at = ?5
             WHERE tenant_id = ?1 AND id = ?2",
            params![
                tenant_id.to_string(),
                pop_id.to_string(),
                EdgeMeshPopState::Connected.as_str(),
                target_revision,
                now,
            ],
        )?;

        let resync = self.conn.query_row(
            "SELECT id, pop_id, tenant_id, replayed_mutations, conflict_count,
                    target_revision, deterministic_digest, completed_at
             FROM edge_partition_resyncs WHERE id = ?1",
            params![resync_id.to_string()],
            row_to_resync,
        )?;

        let updated_pop = self.conn.query_row(
            "SELECT id, tenant_id, pop_code, region, state, cache_capacity_mb,
                    autonomous_ttl_seconds, cached_entries, pending_mutations,
                    last_synced_revision, created_at, updated_at
             FROM sovereign_edge_pops WHERE tenant_id = ?1 AND id = ?2",
            params![tenant_id.to_string(), pop_id.to_string()],
            row_to_pop,
        )?;

        Ok((resync, updated_pop))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn autonomous_partition_caching_and_deterministic_resync() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant = Uuid::new_v4();

        let pop = store
            .register_sovereign_pop(
                NewSovereignEdgePopSpec {
                    tenant_id: tenant,
                    pop_code: "fra-edge-01".to_string(),
                    region: "eu-central".to_string(),
                    cache_capacity_mb: 16_384,
                    autonomous_ttl_seconds: 86_400,
                },
                "2026-12-17T18:00:00Z",
            )
            .unwrap();
        assert_eq!(pop.state, EdgeMeshPopState::Connected);
        assert_eq!(pop.last_synced_revision, 1);

        let partitioned = store
            .mark_pop_partitioned(tenant, pop.id, 4_200, 37, "2026-12-17T18:05:00Z")
            .unwrap();
        assert_eq!(partitioned.state, EdgeMeshPopState::PartitionedAutonomous);
        assert_eq!(partitioned.cached_entries, 4_200);
        assert_eq!(partitioned.pending_mutations, 37);

        let (resync, recovered) = store
            .resync_partitioned_pop(
                tenant,
                pop.id,
                42,
                2,
                "sha256:deterministic-wan-resync-v33",
                "2026-12-17T18:10:00Z",
            )
            .unwrap();
        assert_eq!(resync.replayed_mutations, 37);
        assert_eq!(resync.conflict_count, 2);
        assert_eq!(resync.target_revision, 42);
        assert_eq!(
            resync.deterministic_digest,
            "sha256:deterministic-wan-resync-v33"
        );

        assert_eq!(recovered.state, EdgeMeshPopState::Connected);
        assert_eq!(recovered.pending_mutations, 0);
        assert_eq!(recovered.last_synced_revision, 42);
        assert_eq!(recovered.cached_entries, 4_200);

        // Connected POP cannot be resynced again until partitioned.
        assert!(store
            .resync_partitioned_pop(tenant, pop.id, 43, 0, "sha256:noop", "2026-12-17T18:11:00Z",)
            .is_err());
    }

    #[test]
    fn sovereign_edge_pops_are_tenant_isolated() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();

        let pop_a = store
            .register_sovereign_pop(
                NewSovereignEdgePopSpec {
                    tenant_id: tenant_a,
                    pop_code: "iad-edge-01".to_string(),
                    region: "us-east".to_string(),
                    cache_capacity_mb: 8_192,
                    autonomous_ttl_seconds: 43_200,
                },
                "2026-12-17T18:00:00Z",
            )
            .unwrap();

        assert_eq!(store.list_sovereign_pops(tenant_a).unwrap().len(), 1);
        assert!(store.list_sovereign_pops(tenant_b).unwrap().is_empty());

        // Tenant B cannot partition or resync Tenant A's POP.
        assert!(store
            .mark_pop_partitioned(tenant_b, pop_a.id, 100, 5, "2026-12-17T18:01:00Z")
            .is_err());
        store
            .mark_pop_partitioned(tenant_a, pop_a.id, 100, 5, "2026-12-17T18:01:00Z")
            .unwrap();
        assert!(store
            .resync_partitioned_pop(
                tenant_b,
                pop_a.id,
                2,
                0,
                "sha256:cross-tenant",
                "2026-12-17T18:02:00Z",
            )
            .is_err());
    }
}

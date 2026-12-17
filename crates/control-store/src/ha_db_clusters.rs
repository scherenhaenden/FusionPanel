#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum HaDbEngine {
    PostgresPatroni,
    MariadbGalera,
}

impl HaDbEngine {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PostgresPatroni => "postgres_patroni",
            Self::MariadbGalera => "mariadb_galera",
        }
    }

    pub fn parse(value: &str) -> Result<Self, StoreError> {
        match value {
            "postgres_patroni" => Ok(Self::PostgresPatroni),
            "mariadb_galera" => Ok(Self::MariadbGalera),
            other => Err(StoreError::Parse(format!("unknown ha db engine '{other}'"))),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum HaDbReplicationMode {
    Sync,
    Async,
}

impl HaDbReplicationMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sync => "sync",
            Self::Async => "async",
        }
    }

    pub fn parse(value: &str) -> Result<Self, StoreError> {
        match value {
            "sync" => Ok(Self::Sync),
            "async" => Ok(Self::Async),
            other => Err(StoreError::Parse(format!(
                "unknown replication mode '{other}'"
            ))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewHaDbClusterSpec {
    pub tenant_id: Uuid,
    pub name: String,
    pub engine: HaDbEngine,
    pub primary_node_id: Uuid,
    pub wal_archiving_enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HaDbCluster {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub engine: HaDbEngine,
    pub primary_node_id: Uuid,
    pub wal_archiving_enabled: bool,
    pub failover_epoch: u64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HaDbReplica {
    pub id: Uuid,
    pub cluster_id: Uuid,
    pub tenant_id: Uuid,
    pub node_id: Uuid,
    pub region: String,
    pub replication_mode: HaDbReplicationMode,
    pub lag_bytes: u64,
    pub promoted: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HaDbPitrRestore {
    pub id: Uuid,
    pub cluster_id: Uuid,
    pub tenant_id: Uuid,
    pub target_timestamp: String,
    pub restored_cluster_name: String,
    pub status: String,
    pub created_at: String,
}

fn row_to_cluster(row: &Row<'_>) -> Result<HaDbCluster, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let engine_str: String = row.get(3)?;
    let primary_str: String = row.get(4)?;
    let wal_int: i64 = row.get(5)?;
    let epoch: i64 = row.get(6)?;
    Ok(HaDbCluster {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        name: row.get(2)?,
        engine: HaDbEngine::parse(&engine_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(e))
        })?,
        primary_node_id: Uuid::parse_str(&primary_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(4, rusqlite::types::Type::Text, Box::new(e))
        })?,
        wal_archiving_enabled: wal_int != 0,
        failover_epoch: u64::try_from(epoch).unwrap_or(0),
        created_at: row.get(7)?,
        updated_at: row.get(8)?,
    })
}

fn row_to_replica(row: &Row<'_>) -> Result<HaDbReplica, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let cluster_str: String = row.get(1)?;
    let tenant_str: String = row.get(2)?;
    let node_str: String = row.get(3)?;
    let mode_str: String = row.get(5)?;
    let lag: i64 = row.get(6)?;
    let promoted_int: i64 = row.get(7)?;
    Ok(HaDbReplica {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        cluster_id: Uuid::parse_str(&cluster_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
        })?,
        node_id: Uuid::parse_str(&node_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(e))
        })?,
        region: row.get(4)?,
        replication_mode: HaDbReplicationMode::parse(&mode_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(5, rusqlite::types::Type::Text, Box::new(e))
        })?,
        lag_bytes: u64::try_from(lag).unwrap_or(0),
        promoted: promoted_int != 0,
        created_at: row.get(8)?,
    })
}

fn row_to_pitr(row: &Row<'_>) -> Result<HaDbPitrRestore, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let cluster_str: String = row.get(1)?;
    let tenant_str: String = row.get(2)?;
    Ok(HaDbPitrRestore {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        cluster_id: Uuid::parse_str(&cluster_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
        })?,
        target_timestamp: row.get(3)?,
        restored_cluster_name: row.get(4)?,
        status: row.get(5)?,
        created_at: row.get(6)?,
    })
}

impl ControlStore {
    pub fn create_ha_db_cluster(
        &self,
        spec: NewHaDbClusterSpec,
        now: &str,
    ) -> Result<HaDbCluster, StoreError> {
        let name = spec.name.trim().to_ascii_lowercase();
        if name.is_empty() {
            return Err(StoreError::Parse(
                "cluster name must not be empty".to_string(),
            ));
        }
        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO ha_db_clusters (
                id, tenant_id, name, engine, primary_node_id, wal_archiving_enabled, failover_epoch, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7, ?7)",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                name,
                spec.engine.as_str(),
                spec.primary_node_id.to_string(),
                if spec.wal_archiving_enabled { 1 } else { 0 },
                now,
            ],
        )?;
        self.conn
            .query_row(
                "SELECT id, tenant_id, name, engine, primary_node_id, wal_archiving_enabled, failover_epoch, created_at, updated_at
                 FROM ha_db_clusters WHERE id = ?1",
                params![id.to_string()],
                row_to_cluster,
            )
            .map_err(StoreError::from)
    }

    pub fn list_ha_db_clusters(&self, tenant_id: Uuid) -> Result<Vec<HaDbCluster>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, name, engine, primary_node_id, wal_archiving_enabled, failover_epoch, created_at, updated_at
             FROM ha_db_clusters WHERE tenant_id = ?1 ORDER BY name ASC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_cluster)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn add_ha_db_replica(
        &self,
        tenant_id: Uuid,
        cluster_id: Uuid,
        node_id: Uuid,
        region: &str,
        replication_mode: HaDbReplicationMode,
        now: &str,
    ) -> Result<HaDbReplica, StoreError> {
        let cluster_exists: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM ha_db_clusters WHERE tenant_id = ?1 AND id = ?2",
                params![tenant_id.to_string(), cluster_id.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        if cluster_exists.is_none() {
            return Err(StoreError::NotFound(cluster_id));
        }
        if region.trim().is_empty() {
            return Err(StoreError::Parse(
                "replica region must not be empty".to_string(),
            ));
        }

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO ha_db_replicas (
                id, cluster_id, tenant_id, node_id, region, replication_mode, lag_bytes, promoted, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, 0, ?7)",
            params![
                id.to_string(),
                cluster_id.to_string(),
                tenant_id.to_string(),
                node_id.to_string(),
                region.trim(),
                replication_mode.as_str(),
                now,
            ],
        )?;
        self.conn
            .query_row(
                "SELECT id, cluster_id, tenant_id, node_id, region, replication_mode, lag_bytes, promoted, created_at
                 FROM ha_db_replicas WHERE id = ?1",
                params![id.to_string()],
                row_to_replica,
            )
            .map_err(StoreError::from)
    }

    pub fn failover_ha_db_cluster(
        &self,
        tenant_id: Uuid,
        cluster_id: Uuid,
        target_replica_id: Uuid,
        expected_epoch: u64,
        now: &str,
    ) -> Result<HaDbCluster, StoreError> {
        let cluster = self
            .conn
            .query_row(
                "SELECT id, tenant_id, name, engine, primary_node_id, wal_archiving_enabled, failover_epoch, created_at, updated_at
                 FROM ha_db_clusters WHERE tenant_id = ?1 AND id = ?2",
                params![tenant_id.to_string(), cluster_id.to_string()],
                row_to_cluster,
            )
            .optional()?
            .ok_or(StoreError::NotFound(cluster_id))?;

        if cluster.failover_epoch != expected_epoch {
            return Err(StoreError::Conflict {
                expected: expected_epoch,
                actual: cluster.failover_epoch,
            });
        }

        let replica = self
            .conn
            .query_row(
                "SELECT id, cluster_id, tenant_id, node_id, region, replication_mode, lag_bytes, promoted, created_at
                 FROM ha_db_replicas WHERE tenant_id = ?1 AND cluster_id = ?2 AND id = ?3",
                params![
                    tenant_id.to_string(),
                    cluster_id.to_string(),
                    target_replica_id.to_string()
                ],
                row_to_replica,
            )
            .optional()?
            .ok_or(StoreError::NotFound(target_replica_id))?;

        let next_epoch = i64::try_from(cluster.failover_epoch + 1).unwrap_or(i64::MAX);
        self.conn.execute(
            "UPDATE ha_db_replicas SET promoted = 1 WHERE id = ?1",
            params![replica.id.to_string()],
        )?;
        self.conn.execute(
            "UPDATE ha_db_clusters SET primary_node_id = ?3, failover_epoch = ?4, updated_at = ?5 WHERE id = ?1 AND tenant_id = ?2",
            params![
                cluster_id.to_string(),
                tenant_id.to_string(),
                replica.node_id.to_string(),
                next_epoch,
                now,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, name, engine, primary_node_id, wal_archiving_enabled, failover_epoch, created_at, updated_at
                 FROM ha_db_clusters WHERE id = ?1",
                params![cluster_id.to_string()],
                row_to_cluster,
            )
            .map_err(StoreError::from)
    }

    pub fn trigger_ha_db_pitr_restore(
        &self,
        tenant_id: Uuid,
        cluster_id: Uuid,
        target_timestamp: &str,
        restored_cluster_name: &str,
        now: &str,
    ) -> Result<HaDbPitrRestore, StoreError> {
        let cluster = self
            .conn
            .query_row(
                "SELECT id, tenant_id, name, engine, primary_node_id, wal_archiving_enabled, failover_epoch, created_at, updated_at
                 FROM ha_db_clusters WHERE tenant_id = ?1 AND id = ?2",
                params![tenant_id.to_string(), cluster_id.to_string()],
                row_to_cluster,
            )
            .optional()?
            .ok_or(StoreError::NotFound(cluster_id))?;

        if !cluster.wal_archiving_enabled {
            return Err(StoreError::Parse(
                "PITR requires WAL/binlog archiving to be enabled".to_string(),
            ));
        }
        if target_timestamp.trim().is_empty() || restored_cluster_name.trim().is_empty() {
            return Err(StoreError::Parse(
                "target_timestamp and restored_cluster_name must be non-empty".to_string(),
            ));
        }

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO ha_db_pitr_restores (
                id, cluster_id, tenant_id, target_timestamp, restored_cluster_name, status, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, 'completed', ?6)",
            params![
                id.to_string(),
                cluster_id.to_string(),
                tenant_id.to_string(),
                target_timestamp.trim(),
                restored_cluster_name.trim(),
                now,
            ],
        )?;
        self.conn
            .query_row(
                "SELECT id, cluster_id, tenant_id, target_timestamp, restored_cluster_name, status, created_at
                 FROM ha_db_pitr_restores WHERE id = ?1",
                params![id.to_string()],
                row_to_pitr,
            )
            .map_err(StoreError::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ha_db_cluster_fenced_failover_and_pitr_work() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();
        let primary_node = Uuid::new_v4();
        let replica_node = Uuid::new_v4();

        let cluster = store
            .create_ha_db_cluster(
                NewHaDbClusterSpec {
                    tenant_id: tenant_a,
                    name: "pg-prod-eu".to_string(),
                    engine: HaDbEngine::PostgresPatroni,
                    primary_node_id: primary_node,
                    wal_archiving_enabled: true,
                },
                "2026-12-17T16:00:00Z",
            )
            .unwrap();
        assert_eq!(cluster.failover_epoch, 1);

        let replica = store
            .add_ha_db_replica(
                tenant_a,
                cluster.id,
                replica_node,
                "eu-west-1",
                HaDbReplicationMode::Sync,
                "2026-12-17T16:01:00Z",
            )
            .unwrap();

        // Stale epoch is rejected
        assert!(matches!(
            store.failover_ha_db_cluster(
                tenant_a,
                cluster.id,
                replica.id,
                99,
                "2026-12-17T16:02:00Z"
            ),
            Err(StoreError::Conflict {
                expected: 99,
                actual: 1
            })
        ));

        let promoted = store
            .failover_ha_db_cluster(tenant_a, cluster.id, replica.id, 1, "2026-12-17T16:02:00Z")
            .unwrap();
        assert_eq!(promoted.primary_node_id, replica_node);
        assert_eq!(promoted.failover_epoch, 2);

        let pitr = store
            .trigger_ha_db_pitr_restore(
                tenant_a,
                cluster.id,
                "2026-12-17T15:59:30Z",
                "pg-prod-eu-pitr",
                "2026-12-17T16:03:00Z",
            )
            .unwrap();
        assert_eq!(pitr.status, "completed");
    }
}

#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ReplicationMirrorDriver {
    CephRbdMirror,
    Drbd,
}

impl ReplicationMirrorDriver {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CephRbdMirror => "ceph_rbd_mirror",
            Self::Drbd => "drbd",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, StoreError> {
        match raw.trim() {
            "ceph_rbd_mirror" => Ok(Self::CephRbdMirror),
            "drbd" => Ok(Self::Drbd),
            other => Err(StoreError::Parse(format!(
                "unsupported replication mirror driver: {other}"
            ))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewLiveVolumeMigrationSpec {
    pub tenant_id: Uuid,
    pub workload_name: String,
    pub volume_name: String,
    pub source_region: String,
    pub target_region: String,
    pub driver: ReplicationMirrorDriver,
    pub volume_size_gb: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LiveVolumeMigration {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub workload_name: String,
    pub volume_name: String,
    pub source_region: String,
    pub target_region: String,
    pub driver: ReplicationMirrorDriver,
    pub volume_size_gb: u64,
    pub mirror_in_sync: bool,
    pub mirror_lag_bytes: u64,
    pub status: String,
    pub downtime_ms: u64,
    pub created_at: String,
    pub updated_at: String,
}

fn row_to_migration(row: &Row<'_>) -> Result<LiveVolumeMigration, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let driver_str: String = row.get(6)?;
    let volume_size_gb: i64 = row.get(7)?;
    let mirror_in_sync_int: i64 = row.get(8)?;
    let mirror_lag_bytes: i64 = row.get(9)?;
    let downtime_ms: i64 = row.get(11)?;

    let driver = ReplicationMirrorDriver::parse(&driver_str).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(6, rusqlite::types::Type::Text, Box::new(e))
    })?;

    Ok(LiveVolumeMigration {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        workload_name: row.get(2)?,
        volume_name: row.get(3)?,
        source_region: row.get(4)?,
        target_region: row.get(5)?,
        driver,
        volume_size_gb: volume_size_gb.max(0) as u64,
        mirror_in_sync: mirror_in_sync_int != 0,
        mirror_lag_bytes: mirror_lag_bytes.max(0) as u64,
        status: row.get(10)?,
        downtime_ms: downtime_ms.max(0) as u64,
        created_at: row.get(12)?,
        updated_at: row.get(13)?,
    })
}

impl ControlStore {
    pub fn start_live_volume_migration(
        &self,
        spec: NewLiveVolumeMigrationSpec,
        now: &str,
    ) -> Result<LiveVolumeMigration, StoreError> {
        let workload_name = spec.workload_name.trim().to_ascii_lowercase();
        let volume_name = spec.volume_name.trim().to_ascii_lowercase();
        let source_region = spec.source_region.trim().to_ascii_lowercase();
        let target_region = spec.target_region.trim().to_ascii_lowercase();

        if workload_name.is_empty()
            || volume_name.is_empty()
            || source_region.is_empty()
            || target_region.is_empty()
            || source_region == target_region
            || spec.volume_size_gb == 0
        {
            return Err(StoreError::Parse(
                "invalid live volume migration specification".to_string(),
            ));
        }

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO live_volume_migrations (
                id, tenant_id, workload_name, volume_name, source_region, target_region,
                driver, volume_size_gb, mirror_in_sync, mirror_lag_bytes, status, downtime_ms,
                created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, 0, 'mirroring', 0, ?9, ?9)",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                workload_name,
                volume_name,
                source_region,
                target_region,
                spec.driver.as_str(),
                spec.volume_size_gb as i64,
                now,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, workload_name, volume_name, source_region, target_region,
                        driver, volume_size_gb, mirror_in_sync, mirror_lag_bytes, status,
                        downtime_ms, created_at, updated_at
                 FROM live_volume_migrations WHERE id = ?1",
                params![id.to_string()],
                row_to_migration,
            )
            .map_err(StoreError::from)
    }

    pub fn cutover_live_volume_migration(
        &self,
        tenant_id: Uuid,
        migration_id: Uuid,
        mirror_in_sync: bool,
        mirror_lag_bytes: u64,
        now: &str,
    ) -> Result<LiveVolumeMigration, StoreError> {
        let migration = self
            .conn
            .query_row(
                "SELECT id, tenant_id, workload_name, volume_name, source_region, target_region,
                        driver, volume_size_gb, mirror_in_sync, mirror_lag_bytes, status,
                        downtime_ms, created_at, updated_at
                 FROM live_volume_migrations WHERE tenant_id = ?1 AND id = ?2",
                params![tenant_id.to_string(), migration_id.to_string()],
                row_to_migration,
            )
            .optional()?
            .ok_or(StoreError::NotFound(migration_id))?;

        if migration.status == "cutover_complete" {
            return Err(StoreError::Parse(
                "live volume migration already cut over".to_string(),
            ));
        }

        if !mirror_in_sync || mirror_lag_bytes > 0 {
            return Err(StoreError::Parse(
                "mirror must be in sync with zero lag before zero-downtime cutover".to_string(),
            ));
        }

        self.conn.execute(
            "UPDATE live_volume_migrations
             SET mirror_in_sync = 1, mirror_lag_bytes = 0, status = 'cutover_complete',
                 downtime_ms = 0, updated_at = ?3
             WHERE tenant_id = ?1 AND id = ?2",
            params![tenant_id.to_string(), migration_id.to_string(), now],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, workload_name, volume_name, source_region, target_region,
                        driver, volume_size_gb, mirror_in_sync, mirror_lag_bytes, status,
                        downtime_ms, created_at, updated_at
                 FROM live_volume_migrations WHERE id = ?1",
                params![migration_id.to_string()],
                row_to_migration,
            )
            .map_err(StoreError::from)
    }

    pub fn list_live_migrations(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<LiveVolumeMigration>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, workload_name, volume_name, source_region, target_region,
                    driver, volume_size_gb, mirror_in_sync, mirror_lag_bytes, status,
                    downtime_ms, created_at, updated_at
             FROM live_volume_migrations
             WHERE tenant_id = ?1
             ORDER BY created_at DESC, workload_name ASC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_migration)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_volume_cutover_requires_mirror_sync_and_enforces_tenant_isolation() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();

        let migration = store
            .start_live_volume_migration(
                NewLiveVolumeMigrationSpec {
                    tenant_id: tenant_a,
                    workload_name: "pg-primary".to_string(),
                    volume_name: "vol-pg-data".to_string(),
                    source_region: "eu-central-1".to_string(),
                    target_region: "eu-west-1".to_string(),
                    driver: ReplicationMirrorDriver::CephRbdMirror,
                    volume_size_gb: 250,
                },
                "2026-12-17T18:00:00Z",
            )
            .unwrap();

        assert_eq!(migration.status, "mirroring");
        assert!(!migration.mirror_in_sync);

        // Tenant B cannot see or cut over Tenant A's migration
        assert!(store.list_live_migrations(tenant_b).unwrap().is_empty());
        let cross_tenant = store.cutover_live_volume_migration(
            tenant_b,
            migration.id,
            true,
            0,
            "2026-12-17T18:01:00Z",
        );
        assert!(matches!(cross_tenant, Err(StoreError::NotFound(_))));

        // Cutover blocked when mirror is not in sync or has lag
        assert!(matches!(
            store.cutover_live_volume_migration(
                tenant_a,
                migration.id,
                false,
                0,
                "2026-12-17T18:01:00Z",
            ),
            Err(StoreError::Parse(_))
        ));
        assert!(matches!(
            store.cutover_live_volume_migration(
                tenant_a,
                migration.id,
                true,
                4096,
                "2026-12-17T18:01:30Z",
            ),
            Err(StoreError::Parse(_))
        ));

        // Zero-downtime cutover succeeds once mirror is synced with zero lag
        let completed = store
            .cutover_live_volume_migration(tenant_a, migration.id, true, 0, "2026-12-17T18:02:00Z")
            .unwrap();
        assert_eq!(completed.status, "cutover_complete");
        assert!(completed.mirror_in_sync);
        assert_eq!(completed.mirror_lag_bytes, 0);
        assert_eq!(completed.downtime_ms, 0);
        assert_eq!(store.list_live_migrations(tenant_a).unwrap().len(), 1);
    }

    #[test]
    fn live_volume_migration_supports_drbd_driver_and_validates_regions() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant = Uuid::new_v4();

        // Same source and target region rejected
        assert!(matches!(
            store.start_live_volume_migration(
                NewLiveVolumeMigrationSpec {
                    tenant_id: tenant,
                    workload_name: "redis-state".to_string(),
                    volume_name: "vol-redis".to_string(),
                    source_region: "us-east-1".to_string(),
                    target_region: "us-east-1".to_string(),
                    driver: ReplicationMirrorDriver::Drbd,
                    volume_size_gb: 50,
                },
                "2026-12-17T18:05:00Z",
            ),
            Err(StoreError::Parse(_))
        ));

        let drbd_mig = store
            .start_live_volume_migration(
                NewLiveVolumeMigrationSpec {
                    tenant_id: tenant,
                    workload_name: "redis-state".to_string(),
                    volume_name: "vol-redis".to_string(),
                    source_region: "us-east-1".to_string(),
                    target_region: "us-west-2".to_string(),
                    driver: ReplicationMirrorDriver::Drbd,
                    volume_size_gb: 50,
                },
                "2026-12-17T18:05:00Z",
            )
            .unwrap();
        assert_eq!(drbd_mig.driver, ReplicationMirrorDriver::Drbd);
    }
}

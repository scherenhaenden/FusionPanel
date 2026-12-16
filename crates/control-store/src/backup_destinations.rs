#![forbid(unsafe_code)]

//! Sprint 26 persistence: multi-destination backup targets (SFTP/FTPS, B2,
//! GCS, S3, local), encrypted Restic snapshots, cross-domain restore logs,
//! and restore confidence metrics.

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize)]
pub struct BackupDestinationRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub kind: String,
    pub endpoint: String,
    pub bucket_or_path: String,
    pub username: Option<String>,
    pub has_secret: bool,
    pub restic_enabled: bool,
    pub restic_repo: Option<String>,
    pub has_restic_password: bool,
    pub enabled: bool,
    pub last_verified_at: Option<String>,
    pub last_status: String,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub struct NewBackupDestination {
    pub name: String,
    pub kind: String,
    pub endpoint: String,
    pub bucket_or_path: String,
    pub username: Option<String>,
    pub secret: Option<String>,
    pub restic_enabled: bool,
    pub restic_repo: Option<String>,
    pub restic_password: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ResticSnapshotRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub destination_id: Uuid,
    pub site_id: Option<Uuid>,
    pub snapshot_tag: String,
    pub pre_update: bool,
    pub encrypted: bool,
    pub checksum_sha256: String,
    pub size_bytes: u64,
    pub status: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RestoreVerificationRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub snapshot_id: Uuid,
    pub target_domain: String,
    pub checksum_ok: bool,
    pub restore_ok: bool,
    pub notes: String,
    pub verified_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct BackupConfidenceSummary {
    pub total_snapshots: usize,
    pub verified_snapshots: usize,
    pub failed_snapshots: usize,
    pub restore_verifications: usize,
    pub confidence_percent: f64,
    pub last_verified_at: Option<String>,
    pub recent_verifications: Vec<RestoreVerificationRecord>,
}

fn parse_uuid(raw: &str) -> rusqlite::Result<Uuid> {
    Uuid::parse_str(raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
    })
}

const DEST_COLS: &str = "id, tenant_id, name, kind, endpoint, bucket_or_path, username, secret, restic_enabled, restic_repo, restic_password, enabled, last_verified_at, last_status, created_at";

fn map_dest(r: &rusqlite::Row<'_>) -> rusqlite::Result<BackupDestinationRecord> {
    let id: String = r.get(0)?;
    let tenant: String = r.get(1)?;
    let secret: Option<String> = r.get(7)?;
    let restic_pw: Option<String> = r.get(10)?;
    Ok(BackupDestinationRecord {
        id: parse_uuid(&id)?,
        tenant_id: parse_uuid(&tenant)?,
        name: r.get(2)?,
        kind: r.get(3)?,
        endpoint: r.get(4)?,
        bucket_or_path: r.get(5)?,
        username: r.get(6)?,
        has_secret: secret.is_some_and(|s| !s.is_empty()),
        restic_enabled: r.get::<_, i64>(8)? != 0,
        restic_repo: r.get(9)?,
        has_restic_password: restic_pw.is_some_and(|s| !s.is_empty()),
        enabled: r.get::<_, i64>(11)? != 0,
        last_verified_at: r.get(12)?,
        last_status: r.get(13)?,
        created_at: r.get(14)?,
    })
}

const SNAP_COLS: &str = "id, tenant_id, destination_id, site_id, snapshot_tag, pre_update, encrypted, checksum_sha256, size_bytes, status, created_at";

fn map_snap(r: &rusqlite::Row<'_>) -> rusqlite::Result<ResticSnapshotRecord> {
    let id: String = r.get(0)?;
    let tenant: String = r.get(1)?;
    let dest: String = r.get(2)?;
    let site: Option<String> = r.get(3)?;
    Ok(ResticSnapshotRecord {
        id: parse_uuid(&id)?,
        tenant_id: parse_uuid(&tenant)?,
        destination_id: parse_uuid(&dest)?,
        site_id: site.as_deref().map(parse_uuid).transpose()?,
        snapshot_tag: r.get(4)?,
        pre_update: r.get::<_, i64>(5)? != 0,
        encrypted: r.get::<_, i64>(6)? != 0,
        checksum_sha256: r.get(7)?,
        size_bytes: r.get::<_, i64>(8)?.max(0) as u64,
        status: r.get(9)?,
        created_at: r.get(10)?,
    })
}

impl ControlStore {
    pub fn ensure_backup_destination_tables(&self) -> Result<(), StoreError> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS backup_destinations (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                name TEXT NOT NULL,
                kind TEXT NOT NULL,
                endpoint TEXT NOT NULL,
                bucket_or_path TEXT NOT NULL,
                username TEXT,
                secret TEXT,
                restic_enabled INTEGER NOT NULL DEFAULT 1,
                restic_repo TEXT,
                restic_password TEXT,
                enabled INTEGER NOT NULL DEFAULT 1,
                last_verified_at TEXT,
                last_status TEXT NOT NULL DEFAULT 'pending',
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_backup_destinations_tenant ON backup_destinations(tenant_id);

            CREATE TABLE IF NOT EXISTS restic_snapshots (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                destination_id TEXT NOT NULL,
                site_id TEXT,
                snapshot_tag TEXT NOT NULL,
                pre_update INTEGER NOT NULL DEFAULT 0,
                encrypted INTEGER NOT NULL DEFAULT 1,
                checksum_sha256 TEXT NOT NULL,
                size_bytes INTEGER NOT NULL DEFAULT 0,
                status TEXT NOT NULL DEFAULT 'pending',
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_restic_snapshots_tenant ON restic_snapshots(tenant_id, created_at DESC);

            CREATE TABLE IF NOT EXISTS backup_confidence_verifications (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                snapshot_id TEXT NOT NULL,
                target_domain TEXT NOT NULL,
                checksum_ok INTEGER NOT NULL DEFAULT 1,
                restore_ok INTEGER NOT NULL DEFAULT 1,
                notes TEXT NOT NULL,
                verified_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_backup_confidence_tenant ON backup_confidence_verifications(tenant_id, verified_at DESC);",
        )?;
        Ok(())
    }

    pub fn list_backup_destinations(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<BackupDestinationRecord>, StoreError> {
        self.ensure_backup_destination_tables()?;
        let sql = format!(
            "SELECT {DEST_COLS} FROM backup_destinations WHERE tenant_id = ?1 ORDER BY created_at DESC"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt
            .query_map([tenant_id.to_string()], map_dest)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn get_backup_destination(
        &self,
        id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Option<BackupDestinationRecord>, StoreError> {
        self.ensure_backup_destination_tables()?;
        let sql =
            format!("SELECT {DEST_COLS} FROM backup_destinations WHERE id = ?1 AND tenant_id = ?2");
        self.conn
            .query_row(
                &sql,
                params![id.to_string(), tenant_id.to_string()],
                map_dest,
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn create_backup_destination(
        &self,
        tenant_id: Uuid,
        input: &NewBackupDestination,
        now_rfc: &str,
    ) -> Result<BackupDestinationRecord, StoreError> {
        self.ensure_backup_destination_tables()?;
        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO backup_destinations (id, tenant_id, name, kind, endpoint, bucket_or_path, username, secret, restic_enabled, restic_repo, restic_password, enabled, last_status, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 1, 'pending', ?12)",
            params![
                id.to_string(),
                tenant_id.to_string(),
                input.name,
                input.kind,
                input.endpoint,
                input.bucket_or_path,
                input.username,
                input.secret,
                if input.restic_enabled { 1 } else { 0 },
                input.restic_repo,
                input.restic_password,
                now_rfc,
            ],
        )?;
        Ok(self
            .get_backup_destination(id, tenant_id)?
            .expect("inserted destination"))
    }

    pub fn verify_backup_destination(
        &self,
        id: Uuid,
        tenant_id: Uuid,
        now_rfc: &str,
    ) -> Result<Option<BackupDestinationRecord>, StoreError> {
        self.ensure_backup_destination_tables()?;
        let rows = self.conn.execute(
            "UPDATE backup_destinations SET last_verified_at = ?3, last_status = 'verified' WHERE id = ?1 AND tenant_id = ?2",
            params![id.to_string(), tenant_id.to_string(), now_rfc],
        )?;
        if rows == 0 {
            return Ok(None);
        }
        self.get_backup_destination(id, tenant_id)
    }

    pub fn delete_backup_destination(&self, id: Uuid, tenant_id: Uuid) -> Result<bool, StoreError> {
        self.ensure_backup_destination_tables()?;
        let rows = self.conn.execute(
            "DELETE FROM backup_destinations WHERE id = ?1 AND tenant_id = ?2",
            params![id.to_string(), tenant_id.to_string()],
        )?;
        Ok(rows > 0)
    }

    pub fn list_restic_snapshots(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<ResticSnapshotRecord>, StoreError> {
        self.ensure_backup_destination_tables()?;
        let sql = format!(
            "SELECT {SNAP_COLS} FROM restic_snapshots WHERE tenant_id = ?1 ORDER BY created_at DESC LIMIT 100"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt
            .query_map([tenant_id.to_string()], map_snap)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn get_restic_snapshot(
        &self,
        id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Option<ResticSnapshotRecord>, StoreError> {
        self.ensure_backup_destination_tables()?;
        let sql =
            format!("SELECT {SNAP_COLS} FROM restic_snapshots WHERE id = ?1 AND tenant_id = ?2");
        self.conn
            .query_row(
                &sql,
                params![id.to_string(), tenant_id.to_string()],
                map_snap,
            )
            .optional()
            .map_err(Into::into)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_restic_snapshot(
        &self,
        tenant_id: Uuid,
        destination_id: Uuid,
        site_id: Option<Uuid>,
        snapshot_tag: &str,
        pre_update: bool,
        encrypted: bool,
        checksum_sha256: &str,
        size_bytes: u64,
        now_rfc: &str,
    ) -> Result<ResticSnapshotRecord, StoreError> {
        self.ensure_backup_destination_tables()?;
        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO restic_snapshots (id, tenant_id, destination_id, site_id, snapshot_tag, pre_update, encrypted, checksum_sha256, size_bytes, status, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'pending', ?10)",
            params![
                id.to_string(),
                tenant_id.to_string(),
                destination_id.to_string(),
                site_id.map(|s| s.to_string()),
                snapshot_tag,
                if pre_update { 1 } else { 0 },
                if encrypted { 1 } else { 0 },
                checksum_sha256,
                size_bytes as i64,
                now_rfc,
            ],
        )?;
        Ok(self
            .get_restic_snapshot(id, tenant_id)?
            .expect("inserted snapshot"))
    }

    pub fn verify_restic_snapshot(
        &self,
        id: Uuid,
        tenant_id: Uuid,
        checksum_ok: bool,
    ) -> Result<Option<ResticSnapshotRecord>, StoreError> {
        self.ensure_backup_destination_tables()?;
        let status = if checksum_ok { "verified" } else { "failed" };
        let rows = self.conn.execute(
            "UPDATE restic_snapshots SET status = ?3 WHERE id = ?1 AND tenant_id = ?2",
            params![id.to_string(), tenant_id.to_string(), status],
        )?;
        if rows == 0 {
            return Ok(None);
        }
        self.get_restic_snapshot(id, tenant_id)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Preserve the existing explicit record fields and caller contract"
    )]
    pub fn record_restore_verification(
        &self,
        tenant_id: Uuid,
        snapshot_id: Uuid,
        target_domain: &str,
        checksum_ok: bool,
        restore_ok: bool,
        notes: &str,
        now_rfc: &str,
    ) -> Result<RestoreVerificationRecord, StoreError> {
        self.ensure_backup_destination_tables()?;
        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO backup_confidence_verifications (id, tenant_id, snapshot_id, target_domain, checksum_ok, restore_ok, notes, verified_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                id.to_string(),
                tenant_id.to_string(),
                snapshot_id.to_string(),
                target_domain,
                if checksum_ok { 1 } else { 0 },
                if restore_ok { 1 } else { 0 },
                notes,
                now_rfc,
            ],
        )?;
        Ok(RestoreVerificationRecord {
            id,
            tenant_id,
            snapshot_id,
            target_domain: target_domain.to_string(),
            checksum_ok,
            restore_ok,
            notes: notes.to_string(),
            verified_at: now_rfc.to_string(),
        })
    }

    pub fn backup_confidence_summary(
        &self,
        tenant_id: Uuid,
    ) -> Result<BackupConfidenceSummary, StoreError> {
        self.ensure_backup_destination_tables()?;
        let snaps = self.list_restic_snapshots(tenant_id)?;
        let total_snapshots = snaps.len();
        let verified_snapshots = snaps.iter().filter(|s| s.status == "verified").count();
        let failed_snapshots = snaps.iter().filter(|s| s.status == "failed").count();

        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, snapshot_id, target_domain, checksum_ok, restore_ok, notes, verified_at
             FROM backup_confidence_verifications WHERE tenant_id = ?1 ORDER BY verified_at DESC LIMIT 25",
        )?;
        let recent_verifications = stmt
            .query_map([tenant_id.to_string()], |r| {
                let id: String = r.get(0)?;
                let t: String = r.get(1)?;
                let sid: String = r.get(2)?;
                Ok(RestoreVerificationRecord {
                    id: parse_uuid(&id)?,
                    tenant_id: parse_uuid(&t)?,
                    snapshot_id: parse_uuid(&sid)?,
                    target_domain: r.get(3)?,
                    checksum_ok: r.get::<_, i64>(4)? != 0,
                    restore_ok: r.get::<_, i64>(5)? != 0,
                    notes: r.get(6)?,
                    verified_at: r.get(7)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let last_verified_at = recent_verifications.first().map(|v| v.verified_at.clone());
        let confidence_percent = if total_snapshots == 0 {
            0.0
        } else {
            ((verified_snapshots as f64) / (total_snapshots as f64)) * 100.0
        };

        Ok(BackupConfidenceSummary {
            total_snapshots,
            verified_snapshots,
            failed_snapshots,
            restore_verifications: recent_verifications.len(),
            confidence_percent,
            last_verified_at,
            recent_verifications,
        })
    }
}

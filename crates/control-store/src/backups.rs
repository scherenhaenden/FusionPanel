#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension, Row, Transaction};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BackupState {
    Creating,
    Ready,
    Restoring,
    Failed,
}

impl BackupState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Creating => "creating",
            Self::Ready => "ready",
            Self::Restoring => "restoring",
            Self::Failed => "failed",
        }
    }

    pub fn parse(value: &str) -> Result<Self, StoreError> {
        match value {
            "creating" => Ok(Self::Creating),
            "ready" => Ok(Self::Ready),
            "restoring" => Ok(Self::Restoring),
            "failed" => Ok(Self::Failed),
            other => Err(StoreError::Parse(format!("unknown backup state '{other}'"))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BackupRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub archive_key: String,
    pub target: Value,
    pub destination_kind: String,
    pub destination_summary: String,
    pub state: BackupState,
    pub manifest_sha256: Option<String>,
    pub last_error: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum BackupOperation {
    #[serde(rename = "backup.create")]
    Create,
    #[serde(rename = "backup.restore")]
    Restore,
}

impl BackupOperation {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Create => "backup.create",
            Self::Restore => "backup.restore",
        }
    }
}

#[derive(Debug, Clone)]
pub struct BackupOperationReservation {
    pub backup: BackupRecord,
    pub request_id: Uuid,
    pub existing_job_id: Option<Uuid>,
    pub already_existed: bool,
}

impl ControlStore {
    pub fn list_backups_for_tenant(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<BackupRecord>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT backup_id, tenant_id, archive_key, target_json, destination_kind, destination_summary, state, manifest_sha256, last_error, created_at, updated_at
             FROM backups
             WHERE tenant_id = ?1
             ORDER BY created_at DESC, backup_id ASC",
        )?;
        let rows = stmt.query_map([tenant_id.to_string()], backup_from_row)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn get_backup_for_tenant(
        &self,
        backup_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Option<BackupRecord>, StoreError> {
        self.conn
            .query_row(
                "SELECT backup_id, tenant_id, archive_key, target_json, destination_kind, destination_summary, state, manifest_sha256, last_error, created_at, updated_at
                 FROM backups
                 WHERE backup_id = ?1 AND tenant_id = ?2",
                params![backup_id.to_string(), tenant_id.to_string()],
                backup_from_row,
            )
            .optional()
            .map_err(StoreError::from)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn reserve_backup_create(
        &mut self,
        tenant_id: Uuid,
        backup_id: Uuid,
        archive_key: &str,
        target: Value,
        destination_kind: &str,
        destination_summary: &str,
        idempotency_key: &str,
        fingerprint: &str,
        now: &str,
    ) -> Result<BackupOperationReservation, StoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        if let Some(existing) = load_backup_operation(&tx, idempotency_key, fingerprint)? {
            tx.commit()?;
            return Ok(existing);
        }

        let request_id = Uuid::new_v4();
        let record = BackupRecord {
            id: backup_id,
            tenant_id,
            archive_key: archive_key.to_string(),
            target: target.clone(),
            destination_kind: destination_kind.to_string(),
            destination_summary: destination_summary.to_string(),
            state: BackupState::Creating,
            manifest_sha256: None,
            last_error: None,
            created_at: now.to_string(),
            updated_at: now.to_string(),
        };
        let target_json = serde_json::to_string(&target)?;
        tx.execute(
            "INSERT INTO backups (backup_id, tenant_id, archive_key, target_json, destination_kind, destination_summary, state, manifest_sha256, last_error, created_at, updated_at, operation_request_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'creating', NULL, NULL, ?7, ?8, ?9)",
            params![
                record.id.to_string(),
                record.tenant_id.to_string(),
                record.archive_key,
                target_json,
                record.destination_kind,
                record.destination_summary,
                record.created_at,
                record.updated_at,
                request_id.to_string(),
            ],
        )?;
        let snapshot = serde_json::to_string(&record)?;
        tx.execute(
            "INSERT INTO backup_operations (idempotency_key, fingerprint, operation, backup_id, request_id, snapshot, job_id)
             VALUES (?1, ?2, 'backup.create', ?3, ?4, ?5, NULL)",
            params![
                idempotency_key,
                fingerprint,
                record.id.to_string(),
                request_id.to_string(),
                snapshot,
            ],
        )?;
        tx.commit()?;

        Ok(BackupOperationReservation {
            backup: record,
            request_id,
            existing_job_id: None,
            already_existed: false,
        })
    }

    pub fn reserve_backup_restore(
        &mut self,
        backup_id: Uuid,
        tenant_id: Uuid,
        idempotency_key: &str,
        fingerprint: &str,
        now: &str,
    ) -> Result<Option<BackupOperationReservation>, StoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        if let Some(existing) = load_backup_operation(&tx, idempotency_key, fingerprint)? {
            if existing.backup.tenant_id != tenant_id {
                return Ok(None);
            }
            tx.commit()?;
            return Ok(Some(existing));
        }

        let current = tx
            .query_row(
                "SELECT backup_id, tenant_id, archive_key, target_json, destination_kind, destination_summary, state, manifest_sha256, last_error, created_at, updated_at
                 FROM backups
                 WHERE backup_id = ?1 AND tenant_id = ?2",
                params![backup_id.to_string(), tenant_id.to_string()],
                backup_from_row,
            )
            .optional()?;
        let Some(mut record) = current else {
            return Ok(None);
        };

        if record.state != BackupState::Ready {
            return Err(StoreError::DatabaseOperationInProgress);
        }

        let request_id = Uuid::new_v4();
        record.state = BackupState::Restoring;
        record.last_error = None;
        record.updated_at = now.to_string();

        tx.execute(
            "UPDATE backups SET state = 'restoring', last_error = NULL, updated_at = ?1, operation_request_id = ?2
             WHERE backup_id = ?3",
            params![now, request_id.to_string(), record.id.to_string()],
        )?;
        let snapshot = serde_json::to_string(&record)?;
        tx.execute(
            "INSERT INTO backup_operations (idempotency_key, fingerprint, operation, backup_id, request_id, snapshot, job_id)
             VALUES (?1, ?2, 'backup.restore', ?3, ?4, ?5, NULL)",
            params![
                idempotency_key,
                fingerprint,
                record.id.to_string(),
                request_id.to_string(),
                snapshot,
            ],
        )?;
        tx.commit()?;

        Ok(Some(BackupOperationReservation {
            backup: record,
            request_id,
            existing_job_id: None,
            already_existed: false,
        }))
    }

    pub fn attach_backup_operation_job(
        &mut self,
        idempotency_key: &str,
        job_id: Uuid,
    ) -> Result<(), StoreError> {
        self.conn.execute(
            "UPDATE backup_operations SET job_id = COALESCE(job_id, ?1) WHERE idempotency_key = ?2",
            params![job_id.to_string(), idempotency_key],
        )?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn complete_backup_operation(
        &mut self,
        operation: BackupOperation,
        backup_id: Uuid,
        request_id: Uuid,
        succeeded: bool,
        manifest_sha256: Option<&str>,
        error_text: Option<&str>,
        now: &str,
    ) -> Result<(), StoreError> {
        let next_state = if succeeded { "ready" } else { "failed" };
        let next_error = if succeeded { None } else { error_text };
        match operation {
            BackupOperation::Create => {
                self.conn.execute(
                    "UPDATE backups SET state = ?1, manifest_sha256 = COALESCE(?2, manifest_sha256), last_error = ?3, updated_at = ?4
                     WHERE backup_id = ?5 AND operation_request_id = ?6",
                    params![
                        next_state,
                        manifest_sha256,
                        next_error,
                        now,
                        backup_id.to_string(),
                        request_id.to_string()
                    ],
                )?;
            }
            BackupOperation::Restore => {
                self.conn.execute(
                    "UPDATE backups SET state = ?1, last_error = ?2, updated_at = ?3
                     WHERE backup_id = ?4 AND operation_request_id = ?5",
                    params![
                        next_state,
                        next_error,
                        now,
                        backup_id.to_string(),
                        request_id.to_string()
                    ],
                )?;
            }
        }
        Ok(())
    }
}

fn load_backup_operation(
    tx: &Transaction<'_>,
    idempotency_key: &str,
    fingerprint: &str,
) -> Result<Option<BackupOperationReservation>, StoreError> {
    let existing = tx
        .query_row(
            "SELECT fingerprint, request_id, snapshot, job_id
             FROM backup_operations WHERE idempotency_key = ?1",
            [idempotency_key],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<String>>(3)?,
                ))
            },
        )
        .optional()?;
    let Some((saved_fp, req_raw, snapshot_raw, job_raw)) = existing else {
        return Ok(None);
    };
    if saved_fp != fingerprint {
        return Err(StoreError::IdempotencyConflict);
    }
    let backup: BackupRecord = serde_json::from_str(&snapshot_raw)?;
    let request_id = Uuid::parse_str(&req_raw)
        .map_err(|e| StoreError::Parse(format!("invalid request_id UUID: {e}")))?;
    let existing_job_id = job_raw
        .map(|raw| Uuid::parse_str(&raw))
        .transpose()
        .map_err(|e| StoreError::Parse(format!("invalid job_id UUID: {e}")))?;
    Ok(Some(BackupOperationReservation {
        backup,
        request_id,
        existing_job_id,
        already_existed: true,
    }))
}

fn backup_from_row(row: &Row<'_>) -> rusqlite::Result<BackupRecord> {
    let id_raw: String = row.get(0)?;
    let tenant_raw: String = row.get(1)?;
    let target_raw: String = row.get(3)?;
    let state_raw: String = row.get(6)?;

    let id = Uuid::parse_str(&id_raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
    })?;
    let tenant_id = Uuid::parse_str(&tenant_raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
    })?;
    let target: Value = serde_json::from_str(&target_raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(e))
    })?;
    let state = BackupState::parse(&state_raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(6, rusqlite::types::Type::Text, Box::new(e))
    })?;

    Ok(BackupRecord {
        id,
        tenant_id,
        archive_key: row.get(2)?,
        target,
        destination_kind: row.get(4)?,
        destination_summary: row.get(5)?,
        state,
        manifest_sha256: row.get(7)?,
        last_error: row.get(8)?,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn backup_create_and_restore_lifecycle_is_idempotent_and_tenant_scoped() {
        let mut store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();
        let backup_id = Uuid::new_v4();

        let created = store
            .reserve_backup_create(
                tenant_a,
                backup_id,
                "tenant/backup-1.tar.gz",
                json!({"kind":"site"}),
                "local",
                "/var/backups/fusionpanel",
                "bk-1",
                "fp-1",
                "2026-11-17T12:00:00Z",
            )
            .unwrap();
        assert!(!created.already_existed);
        assert_eq!(created.backup.state, BackupState::Creating);

        let sha = "0".repeat(64);
        store
            .complete_backup_operation(
                BackupOperation::Create,
                backup_id,
                created.request_id,
                true,
                Some(&sha),
                None,
                "2026-11-17T12:00:01Z",
            )
            .unwrap();

        let fetched = store
            .get_backup_for_tenant(backup_id, tenant_a)
            .unwrap()
            .unwrap();
        assert_eq!(fetched.state, BackupState::Ready);
        assert_eq!(fetched.manifest_sha256.as_deref(), Some(sha.as_str()));
        assert!(store
            .get_backup_for_tenant(backup_id, tenant_b)
            .unwrap()
            .is_none());

        let restored = store
            .reserve_backup_restore(
                backup_id,
                tenant_a,
                "bk-restore-1",
                "fp-restore-1",
                "2026-11-17T12:00:02Z",
            )
            .unwrap()
            .unwrap();
        assert_eq!(restored.backup.state, BackupState::Restoring);

        store
            .complete_backup_operation(
                BackupOperation::Restore,
                backup_id,
                restored.request_id,
                true,
                None,
                None,
                "2026-11-17T12:00:03Z",
            )
            .unwrap();
        assert_eq!(
            store
                .get_backup_for_tenant(backup_id, tenant_a)
                .unwrap()
                .unwrap()
                .state,
            BackupState::Ready
        );
    }

    #[test]
    fn backup_schedule_slot_idempotency_overlap_and_retention_hold() {
        let mut store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();
        let sched = store
            .create_backup_schedule(
                NewBackupScheduleSpec {
                    schedule_id: Uuid::new_v4(),
                    tenant_id: tenant_a,
                    name: "nightly-pg".to_string(),
                    cron_expr: "0 2 * * *".to_string(),
                    timezone: "UTC".to_string(),
                    target: serde_json::json!({"kind":"database","engine":"postgres","database_name":"appdb"}),
                    destination_kind: "s3".to_string(),
                    destination_summary: "s3://backups/nightly".to_string(),
                    retention_count: 1,
                    overlap_policy: BackupOverlapPolicy::Skip,
                    next_run_at: Some("2026-12-06T02:00:00Z".to_string()),
                },
                "2026-12-05T12:00:00Z",
            )
            .unwrap();
        assert_eq!(sched.retention_count, 1);

        // Tenant B cannot see Tenant A's schedule
        assert!(store
            .get_backup_schedule_for_tenant(sched.id, tenant_b)
            .unwrap()
            .is_none());

        // Trigger slot 1 -> Running
        let job_1 = Uuid::new_v4();
        let trig_1 = store
            .trigger_backup_schedule_slot(
                sched.id,
                tenant_a,
                "2026-12-06T02:00Z",
                Some(job_1),
                Some("2026-12-07T02:00:00Z"),
                "2026-12-06T02:00:01Z",
            )
            .unwrap();
        assert!(!trig_1.duplicate_slot);
        assert!(!trig_1.skipped_overlap);

        // Restart / duplicate slot -> must not create a second run
        let trig_dup = store
            .trigger_backup_schedule_slot(
                sched.id,
                tenant_a,
                "2026-12-06T02:00Z",
                Some(Uuid::new_v4()),
                None,
                "2026-12-06T02:00:05Z",
            )
            .unwrap();
        assert!(trig_dup.duplicate_slot);

        // Next slot while job_1 is still running -> Skip overlap policy records Skipped
        let trig_overlap = store
            .trigger_backup_schedule_slot(
                sched.id,
                tenant_a,
                "2026-12-06T02:05Z",
                Some(Uuid::new_v4()),
                None,
                "2026-12-06T02:05:00Z",
            )
            .unwrap();
        assert!(trig_overlap.skipped_overlap);
        assert_eq!(trig_overlap.run.status, BackupScheduleRunStatus::Skipped);

        // Cancel active run
        let cancelled = store
            .cancel_backup_schedule_run(sched.id, tenant_a, "2026-12-06T02:06:00Z")
            .unwrap()
            .unwrap();
        assert_eq!(cancelled.last_status, BackupScheduleRunStatus::Cancelled);
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BackupOverlapPolicy {
    Skip,
    Queue,
    CancelPrevious,
}

impl BackupOverlapPolicy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Skip => "skip",
            Self::Queue => "queue",
            Self::CancelPrevious => "cancel_previous",
        }
    }

    pub fn parse(value: &str) -> Result<Self, StoreError> {
        match value {
            "skip" => Ok(Self::Skip),
            "queue" => Ok(Self::Queue),
            "cancel_previous" => Ok(Self::CancelPrevious),
            other => Err(StoreError::Parse(format!(
                "unknown backup overlap policy '{other}'"
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BackupScheduleRunStatus {
    Idle,
    Running,
    Succeeded,
    Failed,
    Skipped,
    Cancelled,
}

impl BackupScheduleRunStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Skipped => "skipped",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(value: &str) -> Result<Self, StoreError> {
        match value {
            "idle" => Ok(Self::Idle),
            "running" => Ok(Self::Running),
            "succeeded" => Ok(Self::Succeeded),
            "failed" => Ok(Self::Failed),
            "skipped" => Ok(Self::Skipped),
            "cancelled" => Ok(Self::Cancelled),
            other => Err(StoreError::Parse(format!(
                "unknown backup schedule run status '{other}'"
            ))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BackupScheduleRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub cron_expr: String,
    pub timezone: String,
    pub target: Value,
    pub destination_kind: String,
    pub destination_summary: String,
    pub retention_count: u32,
    /// Retention is recorded for planning. No archive deletion is performed by this scheduler.
    pub retention_enforced: bool,
    pub overlap_policy: BackupOverlapPolicy,
    pub enabled: bool,
    pub last_run_at: Option<String>,
    pub next_run_at: Option<String>,
    pub last_status: BackupScheduleRunStatus,
    pub last_error: Option<String>,
    pub active_job_id: Option<Uuid>,
    pub bound_node_id: Option<Uuid>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BackupScheduleRunRecord {
    pub run_id: Uuid,
    pub schedule_id: Uuid,
    pub tenant_id: Uuid,
    pub slot_key: String,
    pub backup_id: Option<Uuid>,
    pub job_id: Option<Uuid>,
    pub status: BackupScheduleRunStatus,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub error_text: Option<String>,
}

#[derive(Debug, Clone)]
pub struct NewBackupScheduleSpec {
    pub schedule_id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub cron_expr: String,
    pub timezone: String,
    pub target: Value,
    pub destination_kind: String,
    pub destination_summary: String,
    pub retention_count: u32,
    pub overlap_policy: BackupOverlapPolicy,
    pub next_run_at: Option<String>,
}

#[derive(Debug, Clone)]
pub struct TriggerScheduleSlotResult {
    pub schedule: BackupScheduleRecord,
    pub run: BackupScheduleRunRecord,
    pub duplicate_slot: bool,
    pub skipped_overlap: bool,
}

fn schedule_from_row(row: &Row<'_>) -> rusqlite::Result<BackupScheduleRecord> {
    let id_raw: String = row.get("schedule_id")?;
    let tenant_raw: String = row.get("tenant_id")?;
    let target_raw: String = row.get("target_json")?;
    let overlap_raw: String = row.get("overlap_policy")?;
    let status_raw: String = row.get("last_status")?;
    let active_job_raw: Option<String> = row.get("active_job_id")?;
    let retention_i64: i64 = row.get("retention_count")?;
    let enabled_i64: i64 = row.get("enabled")?;

    let to_err = |msg: String| {
        rusqlite::Error::FromSqlConversionFailure(
            0,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(std::io::ErrorKind::InvalidData, msg)),
        )
    };

    Ok(BackupScheduleRecord {
        id: Uuid::parse_str(&id_raw).map_err(|e| to_err(e.to_string()))?,
        tenant_id: Uuid::parse_str(&tenant_raw).map_err(|e| to_err(e.to_string()))?,
        name: row.get("name")?,
        cron_expr: row.get("cron_expr")?,
        timezone: row.get("timezone")?,
        target: serde_json::from_str(&target_raw).map_err(|e| to_err(e.to_string()))?,
        destination_kind: row.get("destination_kind")?,
        destination_summary: row.get("destination_summary")?,
        retention_count: u32::try_from(retention_i64)
            .map_err(|_| to_err("invalid retention_count".into()))?,
        retention_enforced: false,
        overlap_policy: BackupOverlapPolicy::parse(&overlap_raw)
            .map_err(|e| to_err(e.to_string()))?,
        enabled: enabled_i64 != 0,
        last_run_at: row.get("last_run_at")?,
        next_run_at: row.get("next_run_at")?,
        last_status: BackupScheduleRunStatus::parse(&status_raw)
            .map_err(|e| to_err(e.to_string()))?,
        last_error: row.get("last_error")?,
        active_job_id: active_job_raw
            .map(|j| Uuid::parse_str(&j))
            .transpose()
            .map_err(|e| to_err(e.to_string()))?,
        bound_node_id: row
            .get::<_, Option<String>>("bound_node_id")?
            .map(|id| Uuid::parse_str(&id))
            .transpose()
            .map_err(|e| to_err(e.to_string()))?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
    })
}

fn schedule_run_from_row(row: &Row<'_>) -> rusqlite::Result<BackupScheduleRunRecord> {
    let run_raw: String = row.get("run_id")?;
    let sched_raw: String = row.get("schedule_id")?;
    let tenant_raw: String = row.get("tenant_id")?;
    let backup_raw: Option<String> = row.get("backup_id")?;
    let job_raw: Option<String> = row.get("job_id")?;
    let status_raw: String = row.get("status")?;

    let to_err = |msg: String| {
        rusqlite::Error::FromSqlConversionFailure(
            0,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(std::io::ErrorKind::InvalidData, msg)),
        )
    };

    Ok(BackupScheduleRunRecord {
        run_id: Uuid::parse_str(&run_raw).map_err(|e| to_err(e.to_string()))?,
        schedule_id: Uuid::parse_str(&sched_raw).map_err(|e| to_err(e.to_string()))?,
        tenant_id: Uuid::parse_str(&tenant_raw).map_err(|e| to_err(e.to_string()))?,
        slot_key: row.get("slot_key")?,
        backup_id: backup_raw
            .map(|b| Uuid::parse_str(&b))
            .transpose()
            .map_err(|e| to_err(e.to_string()))?,
        job_id: job_raw
            .map(|j| Uuid::parse_str(&j))
            .transpose()
            .map_err(|e| to_err(e.to_string()))?,
        status: BackupScheduleRunStatus::parse(&status_raw).map_err(|e| to_err(e.to_string()))?,
        started_at: row.get("started_at")?,
        finished_at: row.get("finished_at")?,
        error_text: row.get("error_text")?,
    })
}

impl ControlStore {
    pub fn list_backup_schedules_for_tenant(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<BackupScheduleRecord>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT * FROM backup_schedules WHERE tenant_id = ?1 ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map([tenant_id.to_string()], schedule_from_row)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn get_backup_schedule_for_tenant(
        &self,
        schedule_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Option<BackupScheduleRecord>, StoreError> {
        self.conn
            .query_row(
                "SELECT * FROM backup_schedules WHERE schedule_id = ?1 AND tenant_id = ?2",
                params![schedule_id.to_string(), tenant_id.to_string()],
                schedule_from_row,
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn list_backup_schedule_runs(
        &self,
        schedule_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Vec<BackupScheduleRunRecord>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT * FROM backup_schedule_runs
             WHERE schedule_id = ?1 AND tenant_id = ?2
             ORDER BY started_at DESC LIMIT 50",
        )?;
        let rows = stmt.query_map(
            params![schedule_id.to_string(), tenant_id.to_string()],
            schedule_run_from_row,
        )?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn create_backup_schedule(
        &mut self,
        spec: NewBackupScheduleSpec,
        now: &str,
    ) -> Result<BackupScheduleRecord, StoreError> {
        self.create_bound_backup_schedule(spec, now, None)
    }

    pub fn create_bound_backup_schedule(
        &mut self,
        spec: NewBackupScheduleSpec,
        now: &str,
        node: Option<Uuid>,
    ) -> Result<BackupScheduleRecord, StoreError> {
        let target_json = serde_json::to_string(&spec.target)?;
        self.conn.execute(
            "INSERT INTO backup_schedules (
                schedule_id, tenant_id, name, cron_expr, timezone,
                target_json, destination_kind, destination_summary,
                retention_count, overlap_policy, enabled,
                last_run_at, next_run_at, last_status, last_error, active_job_id,
                created_at, updated_at, bound_node_id
             ) VALUES (
                ?1, ?2, ?3, ?4, ?5,
                ?6, ?7, ?8,
                ?9, ?10, 1,
                NULL, ?11, 'idle', NULL, NULL,
                ?12, ?12, ?13
             )",
            params![
                spec.schedule_id.to_string(),
                spec.tenant_id.to_string(),
                spec.name,
                spec.cron_expr,
                spec.timezone,
                target_json,
                spec.destination_kind,
                spec.destination_summary,
                i64::from(spec.retention_count),
                spec.overlap_policy.as_str(),
                spec.next_run_at,
                now,
                node.map(|id| id.to_string()),
            ],
        )?;
        self.get_backup_schedule_for_tenant(spec.schedule_id, spec.tenant_id)?
            .ok_or(StoreError::NotFound(spec.schedule_id))
    }

    pub fn due_bound_backup_schedules(
        &self,
        now: &str,
    ) -> Result<Vec<BackupScheduleRecord>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT * FROM backup_schedules WHERE enabled = 1 AND bound_node_id IS NOT NULL
             AND next_run_at <= ?1 ORDER BY next_run_at LIMIT 32",
        )?;
        let rows = stmt.query_map([now], schedule_from_row)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn pending_bound_backup_slots(
        &self,
    ) -> Result<Vec<(BackupScheduleRecord, String)>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT s.*, r.slot_key FROM backup_schedules s JOIN backup_schedule_runs r
             ON s.schedule_id = r.schedule_id AND s.tenant_id = r.tenant_id
             WHERE s.bound_node_id IS NOT NULL AND s.enabled = 1
             AND r.status = 'running' AND r.job_id IS NULL ORDER BY r.started_at LIMIT 32",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((schedule_from_row(row)?, row.get("slot_key")?))
        })?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn active_bound_backup_jobs(&self) -> Result<Vec<Uuid>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT s.active_job_id FROM backup_schedules s JOIN jobs j ON j.id = s.active_job_id
             WHERE s.bound_node_id IS NOT NULL AND s.last_status = 'running'
             AND j.state IN ('succeeded','failed','cancelled') LIMIT 32",
        )?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        let mut result = Vec::new();
        for row in rows {
            result.push(Uuid::parse_str(&row?).map_err(|e| StoreError::Parse(e.to_string()))?);
        }
        Ok(result)
    }

    /// Reserve a slot before enqueueing. Replaying a slot recovers the same reservation.
    pub fn reserve_bound_backup_slot(
        &mut self,
        schedule: Uuid,
        tenant: Uuid,
        slot: &str,
        now: &str,
    ) -> Result<TriggerScheduleSlotResult, StoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let sched = tx
            .query_row(
                "SELECT * FROM backup_schedules WHERE schedule_id = ?1 AND tenant_id = ?2",
                params![schedule.to_string(), tenant.to_string()],
                schedule_from_row,
            )
            .optional()?
            .ok_or(StoreError::NotFound(schedule))?;
        if !sched.enabled
            || sched.bound_node_id.is_none()
            || sched.overlap_policy != BackupOverlapPolicy::Skip
        {
            return Err(StoreError::DatabaseConflict(
                "Schedule is not executable".into(),
            ));
        }
        if let Some(run) = tx
            .query_row(
                "SELECT * FROM backup_schedule_runs WHERE schedule_id = ?1 AND slot_key = ?2",
                params![schedule.to_string(), slot],
                schedule_run_from_row,
            )
            .optional()?
        {
            tx.commit()?;
            return Ok(TriggerScheduleSlotResult {
                schedule: sched,
                run,
                duplicate_slot: true,
                skipped_overlap: false,
            });
        }
        let skipped = sched.last_status == BackupScheduleRunStatus::Running;
        let run_id = Uuid::new_v4();
        tx.execute(
            "INSERT INTO backup_schedule_runs
             (run_id,schedule_id,tenant_id,slot_key,status,started_at,finished_at,error_text)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
            params![
                run_id.to_string(),
                schedule.to_string(),
                tenant.to_string(),
                slot,
                if skipped { "skipped" } else { "running" },
                now,
                if skipped { Some(now) } else { None },
                if skipped {
                    Some("previous run still active")
                } else {
                    None
                }
            ],
        )?;
        if !skipped {
            tx.execute(
                "UPDATE backup_schedules SET last_run_at = ?1, last_status = 'running',
                 active_job_id = NULL, last_error = NULL, updated_at = ?1 WHERE schedule_id = ?2",
                params![now, schedule.to_string()],
            )?;
        }
        let sched = tx.query_row(
            "SELECT * FROM backup_schedules WHERE schedule_id = ?1",
            [schedule.to_string()],
            schedule_from_row,
        )?;
        let run = tx.query_row(
            "SELECT * FROM backup_schedule_runs WHERE run_id = ?1",
            [run_id.to_string()],
            schedule_run_from_row,
        )?;
        tx.commit()?;
        Ok(TriggerScheduleSlotResult {
            schedule: sched,
            run,
            duplicate_slot: false,
            skipped_overlap: skipped,
        })
    }

    pub fn attach_bound_backup_slot(
        &mut self,
        run: Uuid,
        tenant: Uuid,
        backup: Uuid,
        job: Uuid,
        next: Option<&str>,
        now: &str,
    ) -> Result<(), StoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let schedule: String = tx.query_row(
            "SELECT schedule_id FROM backup_schedule_runs WHERE run_id = ?1 AND tenant_id = ?2
             AND status = 'running' AND (job_id IS NULL OR job_id = ?3)
             AND (backup_id IS NULL OR backup_id = ?4)",
            params![
                run.to_string(),
                tenant.to_string(),
                job.to_string(),
                backup.to_string()
            ],
            |row| row.get(0),
        )?;
        tx.execute(
            "UPDATE backup_schedule_runs SET backup_id = ?1, job_id = ?2 WHERE run_id = ?3",
            params![backup.to_string(), job.to_string(), run.to_string()],
        )?;
        tx.execute(
            "UPDATE backup_schedules SET active_job_id = ?1, next_run_at = COALESCE(?2, next_run_at),
             updated_at = ?3 WHERE schedule_id = ?4 AND tenant_id = ?5 AND last_status = 'running'",
            params![job.to_string(), next, now, schedule, tenant.to_string()],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn advance_bound_backup_schedule(
        &mut self,
        schedule: Uuid,
        tenant: Uuid,
        expected: &str,
        next: &str,
    ) -> Result<(), StoreError> {
        self.conn.execute(
            "UPDATE backup_schedules SET next_run_at = ?1 WHERE schedule_id = ?2 AND tenant_id = ?3 AND next_run_at = ?4",
            params![next, schedule.to_string(), tenant.to_string(), expected],
        )?;
        Ok(())
    }

    pub fn complete_bound_backup_slot(
        &mut self,
        job: Uuid,
        succeeded: bool,
        error: Option<&str>,
        now: &str,
    ) -> Result<(), StoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let status = if succeeded { "succeeded" } else { "failed" };
        tx.execute(
            "UPDATE backup_schedules SET last_status = ?1, last_error = ?2, active_job_id = NULL, updated_at = ?3
             WHERE active_job_id = ?4 AND last_status = 'running'",
            params![status, error, now, job.to_string()],
        )?;
        tx.execute(
            "UPDATE backup_schedule_runs SET status = ?1, error_text = ?2, finished_at = ?3
             WHERE job_id = ?4 AND status = 'running'",
            params![status, error, now, job.to_string()],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn delete_backup_schedule_for_tenant(
        &mut self,
        schedule_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<bool, StoreError> {
        let tx = self.conn.transaction()?;
        let running: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM backup_schedules WHERE schedule_id = ?1
             AND tenant_id = ?2 AND bound_node_id IS NOT NULL AND last_status = 'running')",
            params![schedule_id.to_string(), tenant_id.to_string()],
            |row| row.get(0),
        )?;
        if running {
            return Err(StoreError::DatabaseConflict(
                "Schedule has an active run".into(),
            ));
        }
        tx.execute(
            "DELETE FROM backup_schedule_runs WHERE schedule_id = ?1 AND tenant_id = ?2",
            params![schedule_id.to_string(), tenant_id.to_string()],
        )?;
        let deleted = tx.execute(
            "DELETE FROM backup_schedules WHERE schedule_id = ?1 AND tenant_id = ?2",
            params![schedule_id.to_string(), tenant_id.to_string()],
        )?;
        tx.commit()?;
        Ok(deleted > 0)
    }

    pub fn trigger_backup_schedule_slot(
        &mut self,
        schedule_id: Uuid,
        tenant_id: Uuid,
        slot_key: &str,
        job_id: Option<Uuid>,
        next_run_at: Option<&str>,
        now: &str,
    ) -> Result<TriggerScheduleSlotResult, StoreError> {
        let tx = self.conn.transaction()?;
        let sched: BackupScheduleRecord = tx
            .query_row(
                "SELECT * FROM backup_schedules WHERE schedule_id = ?1 AND tenant_id = ?2",
                params![schedule_id.to_string(), tenant_id.to_string()],
                schedule_from_row,
            )
            .optional()?
            .ok_or(StoreError::NotFound(schedule_id))?;

        // Check duplicate slot (idempotency across restarts)
        if let Some(existing_run) = tx
            .query_row(
                "SELECT * FROM backup_schedule_runs WHERE schedule_id = ?1 AND slot_key = ?2",
                params![schedule_id.to_string(), slot_key],
                schedule_run_from_row,
            )
            .optional()?
        {
            tx.commit()?;
            return Ok(TriggerScheduleSlotResult {
                schedule: sched,
                run: existing_run,
                duplicate_slot: true,
                skipped_overlap: false,
            });
        }

        let is_overlapping =
            sched.active_job_id.is_some() && sched.last_status == BackupScheduleRunStatus::Running;
        if is_overlapping && sched.overlap_policy == BackupOverlapPolicy::Skip {
            let run_id = Uuid::new_v4();
            tx.execute(
                "INSERT INTO backup_schedule_runs (
                    run_id, schedule_id, tenant_id, slot_key, backup_id, job_id, status, started_at, finished_at, error_text
                 ) VALUES (?1, ?2, ?3, ?4, NULL, NULL, 'skipped', ?5, ?5, 'previous run still active')",
                params![
                    run_id.to_string(),
                    schedule_id.to_string(),
                    tenant_id.to_string(),
                    slot_key,
                    now,
                ],
            )?;
            let run = tx.query_row(
                "SELECT * FROM backup_schedule_runs WHERE run_id = ?1",
                params![run_id.to_string()],
                schedule_run_from_row,
            )?;
            tx.commit()?;
            return Ok(TriggerScheduleSlotResult {
                schedule: sched,
                run,
                duplicate_slot: false,
                skipped_overlap: true,
            });
        }

        if is_overlapping && sched.overlap_policy == BackupOverlapPolicy::CancelPrevious {
            tx.execute(
                "UPDATE backup_schedule_runs
                 SET status = 'cancelled', finished_at = ?1, error_text = 'superseded by overlap policy'
                 WHERE schedule_id = ?2 AND status = 'running'",
                params![now, schedule_id.to_string()],
            )?;
        }

        let run_id = Uuid::new_v4();
        tx.execute(
            "INSERT INTO backup_schedule_runs (
                run_id, schedule_id, tenant_id, slot_key, backup_id, job_id, status, started_at, finished_at, error_text
             ) VALUES (?1, ?2, ?3, ?4, NULL, ?5, 'running', ?6, NULL, NULL)",
            params![
                run_id.to_string(),
                schedule_id.to_string(),
                tenant_id.to_string(),
                slot_key,
                job_id.map(|j| j.to_string()),
                now,
            ],
        )?;
        tx.execute(
            "UPDATE backup_schedules
             SET last_run_at = ?1, next_run_at = COALESCE(?2, next_run_at),
                 last_status = 'running', active_job_id = ?3, updated_at = ?1
             WHERE schedule_id = ?4",
            params![
                now,
                next_run_at,
                job_id.map(|j| j.to_string()),
                schedule_id.to_string(),
            ],
        )?;

        let updated_sched = tx.query_row(
            "SELECT * FROM backup_schedules WHERE schedule_id = ?1",
            params![schedule_id.to_string()],
            schedule_from_row,
        )?;
        let run = tx.query_row(
            "SELECT * FROM backup_schedule_runs WHERE run_id = ?1",
            params![run_id.to_string()],
            schedule_run_from_row,
        )?;
        tx.commit()?;
        Ok(TriggerScheduleSlotResult {
            schedule: updated_sched,
            run,
            duplicate_slot: false,
            skipped_overlap: false,
        })
    }

    pub fn cancel_backup_schedule_run(
        &mut self,
        schedule_id: Uuid,
        tenant_id: Uuid,
        now: &str,
    ) -> Result<Option<BackupScheduleRecord>, StoreError> {
        let tx = self.conn.transaction()?;
        let existing = tx
            .query_row(
                "SELECT * FROM backup_schedules WHERE schedule_id = ?1 AND tenant_id = ?2",
                params![schedule_id.to_string(), tenant_id.to_string()],
                schedule_from_row,
            )
            .optional()?;
        if existing.is_none() {
            return Ok(None);
        }
        tx.execute(
            "UPDATE backup_schedule_runs
             SET status = 'cancelled', finished_at = ?1, error_text = 'cancelled by user'
             WHERE schedule_id = ?2 AND status = 'running'",
            params![now, schedule_id.to_string()],
        )?;
        tx.execute(
            "UPDATE backup_schedules
             SET last_status = 'cancelled', active_job_id = NULL, updated_at = ?1
             WHERE schedule_id = ?2",
            params![now, schedule_id.to_string()],
        )?;
        let updated = tx.query_row(
            "SELECT * FROM backup_schedules WHERE schedule_id = ?1",
            params![schedule_id.to_string()],
            schedule_from_row,
        )?;
        tx.commit()?;
        Ok(Some(updated))
    }

    /// Returns backup IDs eligible for retention pruning while ALWAYS retaining at least
    /// the latest usable (`Ready`) generation.
    pub fn list_prunable_backup_generations(
        &self,
        tenant_id: Uuid,
        keep_count: usize,
    ) -> Result<Vec<BackupRecord>, StoreError> {
        let effective_keep = keep_count.max(1);
        let ready_backups: Vec<BackupRecord> = self
            .list_backups_for_tenant(tenant_id)?
            .into_iter()
            .filter(|b| b.state == BackupState::Ready)
            .collect();
        if ready_backups.len() <= effective_keep {
            return Ok(Vec::new());
        }
        Ok(ready_backups.into_iter().skip(effective_keep).collect())
    }
}

impl ControlStore {
    fn ensure_backup_node_bindings(&self) -> Result<(), StoreError> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS backup_node_bindings (
                backup_id TEXT PRIMARY KEY, tenant_id TEXT NOT NULL, node_id TEXT NOT NULL
            );",
        )?;
        Ok(())
    }

    /// Record the node used for a backup so restores cannot drift to another node.
    pub fn bind_backup_node(
        &self,
        backup_id: Uuid,
        tenant_id: Uuid,
        node_id: Uuid,
    ) -> Result<(), StoreError> {
        self.ensure_backup_node_bindings()?;
        self.get_backup_for_tenant(backup_id, tenant_id)?
            .ok_or(StoreError::NotFound(backup_id))?;
        self.conn.execute(
            "INSERT OR IGNORE INTO backup_node_bindings(backup_id, tenant_id, node_id) VALUES (?1, ?2, ?3)",
            params![backup_id.to_string(), tenant_id.to_string(), node_id.to_string()],
        )?;
        if self.backup_node_binding(backup_id, tenant_id)? != Some(node_id) {
            return Err(StoreError::DatabaseConflict(
                "Backup is bound to another node".into(),
            ));
        }
        Ok(())
    }

    pub fn backup_node_binding(
        &self,
        backup_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Option<Uuid>, StoreError> {
        self.ensure_backup_node_bindings()?;
        let value: Option<String> = self
            .conn
            .query_row(
                "SELECT node_id FROM backup_node_bindings WHERE backup_id=?1 AND tenant_id=?2",
                params![backup_id.to_string(), tenant_id.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        value
            .map(|s| Uuid::parse_str(&s).map_err(|e| StoreError::Parse(e.to_string())))
            .transpose()
    }
}

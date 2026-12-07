#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension, Row, Transaction};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DeploymentProjectState {
    Idle,
    Promoting,
    RollingBack,
    Ready,
    Failed,
    Uncertain,
}

impl DeploymentProjectState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Promoting => "promoting",
            Self::RollingBack => "rolling_back",
            Self::Ready => "ready",
            Self::Failed => "failed",
            Self::Uncertain => "uncertain",
        }
    }

    pub fn parse(value: &str) -> Result<Self, StoreError> {
        match value {
            "idle" => Ok(Self::Idle),
            "promoting" => Ok(Self::Promoting),
            "rolling_back" => Ok(Self::RollingBack),
            "ready" => Ok(Self::Ready),
            "failed" => Ok(Self::Failed),
            "uncertain" => Ok(Self::Uncertain),
            other => Err(StoreError::Parse(format!(
                "unknown deployment project state '{other}'"
            ))),
        }
    }

    pub fn is_in_progress(self) -> bool {
        matches!(self, Self::Promoting | Self::RollingBack)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DeploymentRevisionState {
    Queued,
    Staging,
    Active,
    Retained,
    Failed,
    RolledBack,
    Uncertain,
}

impl DeploymentRevisionState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Staging => "staging",
            Self::Active => "active",
            Self::Retained => "retained",
            Self::Failed => "failed",
            Self::RolledBack => "rolled_back",
            Self::Uncertain => "uncertain",
        }
    }

    pub fn parse(value: &str) -> Result<Self, StoreError> {
        match value {
            "queued" => Ok(Self::Queued),
            "staging" => Ok(Self::Staging),
            "active" => Ok(Self::Active),
            "retained" => Ok(Self::Retained),
            "failed" => Ok(Self::Failed),
            "rolled_back" => Ok(Self::RolledBack),
            "uncertain" => Ok(Self::Uncertain),
            other => Err(StoreError::Parse(format!(
                "unknown deployment revision state '{other}'"
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DeploymentOperation {
    Promote,
    Rollback,
}

impl DeploymentOperation {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Promote => "promote",
            Self::Rollback => "rollback",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeploymentProjectRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub node_id: Uuid,
    pub name: String,
    pub site_id: Option<Uuid>,
    pub domain: Option<String>,
    pub container_port: u16,
    pub health_path: String,
    pub active_revision_id: Option<Uuid>,
    pub active_revision_number: Option<u64>,
    pub active_host_port: Option<u16>,
    pub previous_revision_id: Option<Uuid>,
    pub previous_revision_number: Option<u64>,
    pub state: DeploymentProjectState,
    pub pending_job_id: Option<Uuid>,
    pub last_error: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeploymentRevisionRecord {
    pub id: Uuid,
    pub project_id: Uuid,
    pub tenant_id: Uuid,
    pub revision_number: u64,
    pub image_digest: String,
    pub source_ref: Option<String>,
    pub source_commit: Option<String>,
    pub env: BTreeMap<String, String>,
    pub cpu_millicores: u32,
    pub memory_bytes: u64,
    pub host_port: Option<u16>,
    pub container_name: String,
    pub state: DeploymentRevisionState,
    pub job_id: Option<Uuid>,
    pub error_text: Option<String>,
    pub created_at: String,
    pub promoted_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeploymentOperationReservation {
    pub project: DeploymentProjectRecord,
    pub revision: DeploymentRevisionRecord,
    pub job_id: Uuid,
    pub replayed: bool,
}

#[derive(Debug, Clone)]
pub struct NewDeploymentProjectSpec {
    pub project_id: Uuid,
    pub tenant_id: Uuid,
    pub node_id: Uuid,
    pub name: String,
    pub site_id: Option<Uuid>,
    pub domain: Option<String>,
    pub container_port: u16,
    pub health_path: String,
}

#[derive(Debug, Clone)]
pub struct PromoteDeploymentSpec {
    pub revision_id: Uuid,
    pub image_digest: String,
    pub source_ref: Option<String>,
    pub source_commit: Option<String>,
    pub env: BTreeMap<String, String>,
    pub cpu_millicores: u32,
    pub memory_bytes: u64,
}

impl ControlStore {
    pub fn create_deployment_project(
        &mut self,
        spec: &NewDeploymentProjectSpec,
        now: &str,
    ) -> Result<DeploymentProjectRecord, StoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;

        let dup: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM deployment_projects WHERE tenant_id = ?1 AND name = ?2)",
            params![spec.tenant_id.to_string(), spec.name],
            |row| row.get(0),
        )?;
        if dup {
            return Err(StoreError::Conflict {
                expected: 0,
                actual: 1,
            });
        }

        tx.execute(
            r#"
            INSERT INTO deployment_projects (
                id, tenant_id, node_id, name, site_id, domain, container_port, health_path,
                active_revision_id, active_revision_number, active_host_port,
                previous_revision_id, previous_revision_number,
                state, pending_job_id, last_error, created_at, updated_at
            )
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL, NULL, NULL, NULL, NULL, 'idle', NULL, NULL, ?9, ?9)
            "#,
            params![
                spec.project_id.to_string(),
                spec.tenant_id.to_string(),
                spec.node_id.to_string(),
                spec.name,
                spec.site_id.map(|id| id.to_string()),
                spec.domain,
                i64::from(spec.container_port),
                spec.health_path,
                now,
            ],
        )?;

        let project = load_project_tx(&tx, spec.project_id, spec.tenant_id)?
            .ok_or(StoreError::NotFound(spec.project_id))?;
        tx.commit()?;
        Ok(project)
    }

    pub fn list_deployment_projects_for_tenant(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<DeploymentProjectRecord>, StoreError> {
        let mut stmt = self.conn.prepare(
            r#"
            SELECT id, tenant_id, node_id, name, site_id, domain, container_port, health_path,
                   active_revision_id, active_revision_number, active_host_port,
                   previous_revision_id, previous_revision_number,
                   state, pending_job_id, last_error, created_at, updated_at
            FROM deployment_projects
            WHERE tenant_id = ?1
            ORDER BY created_at DESC, id DESC
            "#,
        )?;
        let rows = stmt.query_map([tenant_id.to_string()], row_to_project)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row??);
        }
        Ok(out)
    }

    pub fn get_deployment_project_for_tenant(
        &self,
        project_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Option<DeploymentProjectRecord>, StoreError> {
        self.conn
            .query_row(
                r#"
                SELECT id, tenant_id, node_id, name, site_id, domain, container_port, health_path,
                       active_revision_id, active_revision_number, active_host_port,
                       previous_revision_id, previous_revision_number,
                       state, pending_job_id, last_error, created_at, updated_at
                FROM deployment_projects
                WHERE id = ?1 AND tenant_id = ?2
                "#,
                params![project_id.to_string(), tenant_id.to_string()],
                row_to_project,
            )
            .optional()?
            .transpose()
    }

    pub fn list_deployment_revisions_for_project(
        &self,
        project_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Vec<DeploymentRevisionRecord>, StoreError> {
        let mut stmt = self.conn.prepare(
            r#"
            SELECT id, project_id, tenant_id, revision_number, image_digest, source_ref, source_commit,
                   env_json, cpu_millicores, memory_bytes, host_port, container_name, state,
                   job_id, error_text, created_at, promoted_at
            FROM deployment_revisions
            WHERE project_id = ?1 AND tenant_id = ?2
            ORDER BY revision_number DESC
            "#,
        )?;
        let rows = stmt.query_map(
            params![project_id.to_string(), tenant_id.to_string()],
            row_to_revision,
        )?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row??);
        }
        Ok(out)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn reserve_deployment_promote(
        &mut self,
        idempotency_key: &str,
        fingerprint: &str,
        project_id: Uuid,
        tenant_id: Uuid,
        spec: &PromoteDeploymentSpec,
        job_id: Uuid,
        now: &str,
    ) -> Result<DeploymentOperationReservation, StoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;

        if let Some(replayed) =
            check_replay_tx(&tx, idempotency_key, fingerprint, tenant_id, "promote")?
        {
            tx.commit()?;
            return Ok(replayed);
        }

        let project =
            load_project_tx(&tx, project_id, tenant_id)?.ok_or(StoreError::NotFound(project_id))?;
        if project.state.is_in_progress() || project.pending_job_id.is_some() {
            return Err(StoreError::ContainerOperationInProgress);
        }

        let max_rev: u64 = tx.query_row(
            "SELECT COALESCE(MAX(revision_number), 0) FROM deployment_revisions WHERE project_id = ?1",
            [project_id.to_string()],
            |row| row.get::<_, i64>(0),
        )? as u64;
        let next_rev = max_rev + 1;
        let container_name = format!("fp-dep-{}-r{}", short_id(project.id), next_rev);
        let env_json =
            serde_json::to_string(&spec.env).map_err(|e| StoreError::Parse(e.to_string()))?;

        tx.execute(
            r#"
            INSERT INTO deployment_revisions (
                id, project_id, tenant_id, revision_number, image_digest, source_ref, source_commit,
                env_json, cpu_millicores, memory_bytes, host_port, container_name, state,
                job_id, error_text, created_at, promoted_at
            )
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, NULL, ?11, 'queued', ?12, NULL, ?13, NULL)
            "#,
            params![
                spec.revision_id.to_string(),
                project_id.to_string(),
                tenant_id.to_string(),
                next_rev as i64,
                spec.image_digest,
                spec.source_ref,
                spec.source_commit,
                env_json,
                i64::from(spec.cpu_millicores),
                spec.memory_bytes as i64,
                container_name,
                job_id.to_string(),
                now,
            ],
        )?;

        tx.execute(
            r#"
            UPDATE deployment_projects
            SET state = 'promoting', pending_job_id = ?1, last_error = NULL, updated_at = ?2
            WHERE id = ?3 AND tenant_id = ?4
            "#,
            params![
                job_id.to_string(),
                now,
                project_id.to_string(),
                tenant_id.to_string(),
            ],
        )?;

        tx.execute(
            r#"
            INSERT INTO deployment_operations (
                idempotency_key, fingerprint, tenant_id, project_id, revision_id, operation, job_id, created_at
            )
            VALUES (?1, ?2, ?3, ?4, ?5, 'promote', ?6, ?7)
            "#,
            params![
                idempotency_key,
                fingerprint,
                tenant_id.to_string(),
                project_id.to_string(),
                spec.revision_id.to_string(),
                job_id.to_string(),
                now,
            ],
        )?;

        let updated_project =
            load_project_tx(&tx, project_id, tenant_id)?.ok_or(StoreError::NotFound(project_id))?;
        let revision = load_revision_tx(&tx, spec.revision_id, tenant_id)?
            .ok_or(StoreError::NotFound(spec.revision_id))?;
        tx.commit()?;
        Ok(DeploymentOperationReservation {
            project: updated_project,
            revision,
            job_id,
            replayed: false,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn reserve_deployment_rollback(
        &mut self,
        idempotency_key: &str,
        fingerprint: &str,
        project_id: Uuid,
        tenant_id: Uuid,
        target_revision_id: Option<Uuid>,
        job_id: Uuid,
        now: &str,
    ) -> Result<DeploymentOperationReservation, StoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;

        if let Some(replayed) =
            check_replay_tx(&tx, idempotency_key, fingerprint, tenant_id, "rollback")?
        {
            tx.commit()?;
            return Ok(replayed);
        }

        let project =
            load_project_tx(&tx, project_id, tenant_id)?.ok_or(StoreError::NotFound(project_id))?;
        if project.state.is_in_progress() || project.pending_job_id.is_some() {
            return Err(StoreError::ContainerOperationInProgress);
        }

        let resolved_target_id = target_revision_id
            .or(project.previous_revision_id)
            .ok_or_else(|| {
                StoreError::Parse("no prior revision available to roll back to".into())
            })?;

        let target_rev = load_revision_tx(&tx, resolved_target_id, tenant_id)?
            .ok_or(StoreError::NotFound(resolved_target_id))?;
        if target_rev.project_id != project_id {
            return Err(StoreError::NotFound(resolved_target_id));
        }
        if matches!(target_rev.state, DeploymentRevisionState::Failed) {
            return Err(StoreError::Conflict {
                expected: 1,
                actual: 0,
            });
        }
        if project.active_revision_id == Some(target_rev.id) {
            return Err(StoreError::Conflict {
                expected: 0,
                actual: 1,
            });
        }

        tx.execute(
            r#"
            UPDATE deployment_revisions
            SET state = 'queued', job_id = ?1, error_text = NULL
            WHERE id = ?2 AND tenant_id = ?3
            "#,
            params![
                job_id.to_string(),
                target_rev.id.to_string(),
                tenant_id.to_string(),
            ],
        )?;

        tx.execute(
            r#"
            UPDATE deployment_projects
            SET state = 'rolling_back', pending_job_id = ?1, last_error = NULL, updated_at = ?2
            WHERE id = ?3 AND tenant_id = ?4
            "#,
            params![
                job_id.to_string(),
                now,
                project_id.to_string(),
                tenant_id.to_string(),
            ],
        )?;

        tx.execute(
            r#"
            INSERT INTO deployment_operations (
                idempotency_key, fingerprint, tenant_id, project_id, revision_id, operation, job_id, created_at
            )
            VALUES (?1, ?2, ?3, ?4, ?5, 'rollback', ?6, ?7)
            "#,
            params![
                idempotency_key,
                fingerprint,
                tenant_id.to_string(),
                project_id.to_string(),
                target_rev.id.to_string(),
                job_id.to_string(),
                now,
            ],
        )?;

        let updated_project =
            load_project_tx(&tx, project_id, tenant_id)?.ok_or(StoreError::NotFound(project_id))?;
        let revision = load_revision_tx(&tx, target_rev.id, tenant_id)?
            .ok_or(StoreError::NotFound(target_rev.id))?;
        tx.commit()?;
        Ok(DeploymentOperationReservation {
            project: updated_project,
            revision,
            job_id,
            replayed: false,
        })
    }

    pub fn record_deployment_completion(
        &mut self,
        job_id: Uuid,
        succeeded: bool,
        active_host_port: Option<u16>,
        uncertain: bool,
        error_text: Option<&str>,
        now: &str,
    ) -> Result<bool, StoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;

        let row: Option<(String, String, String, String)> = tx
            .query_row(
                r#"
                SELECT p.id, p.tenant_id, r.id, o.operation
                FROM deployment_projects p
                JOIN deployment_operations o ON o.job_id = p.pending_job_id
                JOIN deployment_revisions r ON r.id = o.revision_id
                WHERE p.pending_job_id = ?1
                "#,
                [job_id.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;

        let Some((project_id_str, tenant_id_str, revision_id_str, operation)) = row else {
            // Out-of-order or stale job result: ignore without mutating active state.
            return Ok(false);
        };

        let project_id =
            Uuid::parse_str(&project_id_str).map_err(|e| StoreError::Parse(e.to_string()))?;
        let tenant_id =
            Uuid::parse_str(&tenant_id_str).map_err(|e| StoreError::Parse(e.to_string()))?;
        let revision_id =
            Uuid::parse_str(&revision_id_str).map_err(|e| StoreError::Parse(e.to_string()))?;

        let project =
            load_project_tx(&tx, project_id, tenant_id)?.ok_or(StoreError::NotFound(project_id))?;
        let target_rev = load_revision_tx(&tx, revision_id, tenant_id)?
            .ok_or(StoreError::NotFound(revision_id))?;

        if succeeded {
            let prev_id = project.active_revision_id.filter(|id| *id != revision_id);
            let prev_num = if prev_id.is_some() {
                project.active_revision_number
            } else {
                project.previous_revision_number
            };

            if let Some(old_active_id) = prev_id {
                let old_state = if operation == "rollback" {
                    "rolled_back"
                } else {
                    "retained"
                };
                tx.execute(
                    "UPDATE deployment_revisions SET state = ?1 WHERE id = ?2 AND tenant_id = ?3",
                    params![old_state, old_active_id.to_string(), tenant_id_str],
                )?;
            }

            tx.execute(
                r#"
                UPDATE deployment_revisions
                SET state = 'active', host_port = COALESCE(?1, host_port), error_text = NULL, promoted_at = ?2
                WHERE id = ?3 AND tenant_id = ?4
                "#,
                params![
                    active_host_port.map(i64::from),
                    now,
                    revision_id_str,
                    tenant_id_str,
                ],
            )?;

            tx.execute(
                r#"
                UPDATE deployment_projects
                SET active_revision_id = ?1,
                    active_revision_number = ?2,
                    active_host_port = COALESCE(?3, active_host_port),
                    previous_revision_id = COALESCE(?4, previous_revision_id),
                    previous_revision_number = COALESCE(?5, previous_revision_number),
                    state = 'ready',
                    pending_job_id = NULL,
                    last_error = NULL,
                    updated_at = ?6
                WHERE id = ?7 AND tenant_id = ?8
                "#,
                params![
                    revision_id_str,
                    target_rev.revision_number as i64,
                    active_host_port.map(i64::from),
                    prev_id.map(|id| id.to_string()),
                    prev_num.map(|n| n as i64),
                    now,
                    project_id_str,
                    tenant_id_str,
                ],
            )?;
        } else {
            let rev_state = if uncertain { "uncertain" } else { "failed" };
            tx.execute(
                "UPDATE deployment_revisions SET state = ?1, error_text = ?2 WHERE id = ?3 AND tenant_id = ?4",
                params![rev_state, error_text, revision_id_str, tenant_id_str],
            )?;

            let project_state = if uncertain {
                "uncertain"
            } else if project.active_revision_id.is_some() {
                "ready"
            } else {
                "failed"
            };
            tx.execute(
                r#"
                UPDATE deployment_projects
                SET state = ?1, pending_job_id = NULL, last_error = ?2, updated_at = ?3
                WHERE id = ?4 AND tenant_id = ?5
                "#,
                params![
                    project_state,
                    error_text,
                    now,
                    project_id_str,
                    tenant_id_str,
                ],
            )?;
        }

        tx.commit()?;
        Ok(true)
    }

    pub fn update_deployment_pending_job_id(
        &mut self,
        project_id: Uuid,
        old_job_id: Uuid,
        new_job_id: Uuid,
    ) -> Result<(), StoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        tx.execute(
            "UPDATE deployment_projects SET pending_job_id = ?1 WHERE id = ?2",
            params![new_job_id.to_string(), project_id.to_string()],
        )?;
        tx.execute(
            "UPDATE deployment_operations SET job_id = ?1 WHERE project_id = ?2 AND job_id = ?3",
            params![
                new_job_id.to_string(),
                project_id.to_string(),
                old_job_id.to_string()
            ],
        )?;
        tx.commit()?;
        Ok(())
    }
}

fn short_id(id: Uuid) -> String {
    id.simple().to_string()[..8].to_string()
}

fn check_replay_tx(
    tx: &Transaction<'_>,
    idempotency_key: &str,
    fingerprint: &str,
    tenant_id: Uuid,
    expected_op: &str,
) -> Result<Option<DeploymentOperationReservation>, StoreError> {
    let existing: Option<(String, String, String, String, String)> = tx
        .query_row(
            r#"
            SELECT fingerprint, tenant_id, project_id, revision_id, job_id
            FROM deployment_operations
            WHERE idempotency_key = ?1 AND operation = ?2
            "#,
            params![idempotency_key, expected_op],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )
        .optional()?;

    let Some((stored_fp, stored_tenant, project_id_str, revision_id_str, job_id_str)) = existing
    else {
        return Ok(None);
    };

    if stored_tenant != tenant_id.to_string() || stored_fp != fingerprint {
        return Err(StoreError::IdempotencyConflict);
    }

    let project_id =
        Uuid::parse_str(&project_id_str).map_err(|e| StoreError::Parse(e.to_string()))?;
    let revision_id =
        Uuid::parse_str(&revision_id_str).map_err(|e| StoreError::Parse(e.to_string()))?;
    let job_id = Uuid::parse_str(&job_id_str).map_err(|e| StoreError::Parse(e.to_string()))?;

    let project =
        load_project_tx(tx, project_id, tenant_id)?.ok_or(StoreError::NotFound(project_id))?;
    let revision =
        load_revision_tx(tx, revision_id, tenant_id)?.ok_or(StoreError::NotFound(revision_id))?;
    Ok(Some(DeploymentOperationReservation {
        project,
        revision,
        job_id,
        replayed: true,
    }))
}

fn load_project_tx(
    tx: &Transaction<'_>,
    project_id: Uuid,
    tenant_id: Uuid,
) -> Result<Option<DeploymentProjectRecord>, StoreError> {
    tx.query_row(
        r#"
        SELECT id, tenant_id, node_id, name, site_id, domain, container_port, health_path,
               active_revision_id, active_revision_number, active_host_port,
               previous_revision_id, previous_revision_number,
               state, pending_job_id, last_error, created_at, updated_at
        FROM deployment_projects
        WHERE id = ?1 AND tenant_id = ?2
        "#,
        params![project_id.to_string(), tenant_id.to_string()],
        row_to_project,
    )
    .optional()?
    .transpose()
}

fn load_revision_tx(
    tx: &Transaction<'_>,
    revision_id: Uuid,
    tenant_id: Uuid,
) -> Result<Option<DeploymentRevisionRecord>, StoreError> {
    tx.query_row(
        r#"
        SELECT id, project_id, tenant_id, revision_number, image_digest, source_ref, source_commit,
               env_json, cpu_millicores, memory_bytes, host_port, container_name, state,
               job_id, error_text, created_at, promoted_at
        FROM deployment_revisions
        WHERE id = ?1 AND tenant_id = ?2
        "#,
        params![revision_id.to_string(), tenant_id.to_string()],
        row_to_revision,
    )
    .optional()?
    .transpose()
}

fn parse_opt_uuid(val: Option<String>) -> Result<Option<Uuid>, StoreError> {
    val.map(|s| Uuid::parse_str(&s).map_err(|e| StoreError::Parse(e.to_string())))
        .transpose()
}

fn row_to_project(row: &Row<'_>) -> rusqlite::Result<Result<DeploymentProjectRecord, StoreError>> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let node_str: String = row.get(2)?;
    let name: String = row.get(3)?;
    let site_str: Option<String> = row.get(4)?;
    let domain: Option<String> = row.get(5)?;
    let container_port: i64 = row.get(6)?;
    let health_path: String = row.get(7)?;
    let active_rev_id: Option<String> = row.get(8)?;
    let active_rev_num: Option<i64> = row.get(9)?;
    let active_host_port: Option<i64> = row.get(10)?;
    let prev_rev_id: Option<String> = row.get(11)?;
    let prev_rev_num: Option<i64> = row.get(12)?;
    let state_str: String = row.get(13)?;
    let pending_job_str: Option<String> = row.get(14)?;
    let last_error: Option<String> = row.get(15)?;
    let created_at: String = row.get(16)?;
    let updated_at: String = row.get(17)?;

    Ok((|| {
        Ok(DeploymentProjectRecord {
            id: Uuid::parse_str(&id_str).map_err(|e| StoreError::Parse(e.to_string()))?,
            tenant_id: Uuid::parse_str(&tenant_str)
                .map_err(|e| StoreError::Parse(e.to_string()))?,
            node_id: Uuid::parse_str(&node_str).map_err(|e| StoreError::Parse(e.to_string()))?,
            name,
            site_id: parse_opt_uuid(site_str)?,
            domain,
            container_port: u16::try_from(container_port)
                .map_err(|e| StoreError::Parse(e.to_string()))?,
            health_path,
            active_revision_id: parse_opt_uuid(active_rev_id)?,
            active_revision_number: active_rev_num.map(|n| n as u64),
            active_host_port: active_host_port
                .map(|p| u16::try_from(p).map_err(|e| StoreError::Parse(e.to_string())))
                .transpose()?,
            previous_revision_id: parse_opt_uuid(prev_rev_id)?,
            previous_revision_number: prev_rev_num.map(|n| n as u64),
            state: DeploymentProjectState::parse(&state_str)?,
            pending_job_id: parse_opt_uuid(pending_job_str)?,
            last_error,
            created_at,
            updated_at,
        })
    })())
}

fn row_to_revision(
    row: &Row<'_>,
) -> rusqlite::Result<Result<DeploymentRevisionRecord, StoreError>> {
    let id_str: String = row.get(0)?;
    let project_str: String = row.get(1)?;
    let tenant_str: String = row.get(2)?;
    let revision_number: i64 = row.get(3)?;
    let image_digest: String = row.get(4)?;
    let source_ref: Option<String> = row.get(5)?;
    let source_commit: Option<String> = row.get(6)?;
    let env_json: String = row.get(7)?;
    let cpu_millicores: i64 = row.get(8)?;
    let memory_bytes: i64 = row.get(9)?;
    let host_port: Option<i64> = row.get(10)?;
    let container_name: String = row.get(11)?;
    let state_str: String = row.get(12)?;
    let job_str: Option<String> = row.get(13)?;
    let error_text: Option<String> = row.get(14)?;
    let created_at: String = row.get(15)?;
    let promoted_at: Option<String> = row.get(16)?;

    Ok((|| {
        Ok(DeploymentRevisionRecord {
            id: Uuid::parse_str(&id_str).map_err(|e| StoreError::Parse(e.to_string()))?,
            project_id: Uuid::parse_str(&project_str)
                .map_err(|e| StoreError::Parse(e.to_string()))?,
            tenant_id: Uuid::parse_str(&tenant_str)
                .map_err(|e| StoreError::Parse(e.to_string()))?,
            revision_number: revision_number as u64,
            image_digest,
            source_ref,
            source_commit,
            env: serde_json::from_str(&env_json).map_err(|e| StoreError::Parse(e.to_string()))?,
            cpu_millicores: u32::try_from(cpu_millicores)
                .map_err(|e| StoreError::Parse(e.to_string()))?,
            memory_bytes: memory_bytes as u64,
            host_port: host_port
                .map(|p| u16::try_from(p).map_err(|e| StoreError::Parse(e.to_string())))
                .transpose()?,
            container_name,
            state: DeploymentRevisionState::parse(&state_str)?,
            job_id: parse_opt_uuid(job_str)?,
            error_text,
            created_at,
            promoted_at,
        })
    })())
}

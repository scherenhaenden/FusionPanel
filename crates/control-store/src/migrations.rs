#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MigrationPlanRecord {
    pub plan_id: Uuid,
    pub tenant_id: Uuid,
    pub node_id: Uuid,
    pub source_profile: String,
    pub domain: String,
    pub database_name: String,
    pub expected_sha256: String,
    pub preflight: serde_json::Value,
    pub unsupported_count: u64,
    pub approved: bool,
    pub plan_revision: u64,
    pub state: String,
    pub checkpoint: String,
    pub last_error: Option<String>,
    pub job_id: Option<Uuid>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub struct NewMigrationPlanSpec {
    pub tenant_id: Uuid,
    pub node_id: Uuid,
    pub source_profile: String,
    pub domain: String,
    pub database_name: String,
    pub expected_sha256: String,
    pub preflight: serde_json::Value,
    pub unsupported_count: u64,
}

fn row_to_plan(row: &Row<'_>) -> rusqlite::Result<MigrationPlanRecord> {
    let plan_raw: String = row.get("plan_id")?;
    let ten_raw: String = row.get("tenant_id")?;
    let node_raw: String = row.get("node_id")?;
    let preflight_raw: String = row.get("preflight_json")?;
    let unsupported_i64: i64 = row.get("unsupported_count")?;
    let approved_i64: i64 = row.get("approved")?;
    let rev_i64: i64 = row.get("plan_revision")?;
    let job_raw: Option<String> = row.get("job_id")?;

    Ok(MigrationPlanRecord {
        plan_id: Uuid::parse_str(&plan_raw).unwrap_or_else(|_| Uuid::nil()),
        tenant_id: Uuid::parse_str(&ten_raw).unwrap_or_else(|_| Uuid::nil()),
        node_id: Uuid::parse_str(&node_raw).unwrap_or_else(|_| Uuid::nil()),
        source_profile: row.get("source_profile")?,
        domain: row.get("domain")?,
        database_name: row.get("database_name")?,
        expected_sha256: row.get("expected_sha256")?,
        preflight: serde_json::from_str(&preflight_raw).unwrap_or(serde_json::Value::Null),
        unsupported_count: u64::try_from(unsupported_i64).unwrap_or(0),
        approved: approved_i64 != 0,
        plan_revision: u64::try_from(rev_i64).unwrap_or(1),
        state: row.get("state")?,
        checkpoint: row.get("checkpoint")?,
        last_error: row.get("last_error")?,
        job_id: job_raw.and_then(|j| Uuid::parse_str(&j).ok()),
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
    })
}

impl ControlStore {
    pub fn list_migration_plans(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<MigrationPlanRecord>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT * FROM migration_plans WHERE tenant_id = ?1 ORDER BY created_at DESC LIMIT 50",
        )?;
        let rows = stmt.query_map([tenant_id.to_string()], row_to_plan)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn get_migration_plan(
        &self,
        plan_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Option<MigrationPlanRecord>, StoreError> {
        self.conn
            .query_row(
                "SELECT * FROM migration_plans WHERE plan_id = ?1 AND tenant_id = ?2",
                params![plan_id.to_string(), tenant_id.to_string()],
                row_to_plan,
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn create_migration_plan(
        &mut self,
        spec: NewMigrationPlanSpec,
        now: &str,
    ) -> Result<MigrationPlanRecord, StoreError> {
        let plan_id = Uuid::new_v4();
        let preflight_json = serde_json::to_string(&spec.preflight)?;
        self.conn.execute(
            "INSERT INTO migration_plans (
                plan_id, tenant_id, node_id, source_profile, domain, database_name,
                expected_sha256, preflight_json, unsupported_count, approved, plan_revision,
                state, checkpoint, last_error, job_id, created_at, updated_at
             ) VALUES (
                ?1, ?2, ?3, ?4, ?5, ?6,
                ?7, ?8, ?9, 0, 1,
                'draft', 'preflight_recorded', NULL, NULL, ?10, ?10
             )",
            params![
                plan_id.to_string(),
                spec.tenant_id.to_string(),
                spec.node_id.to_string(),
                spec.source_profile,
                spec.domain,
                spec.database_name,
                spec.expected_sha256,
                preflight_json,
                i64::try_from(spec.unsupported_count).unwrap_or(0),
                now,
            ],
        )?;
        self.get_migration_plan(plan_id, spec.tenant_id)?
            .ok_or(StoreError::NotFound(plan_id))
    }

    pub fn approve_migration_plan(
        &mut self,
        plan_id: Uuid,
        tenant_id: Uuid,
        expected_revision: u64,
        now: &str,
    ) -> Result<MigrationPlanRecord, StoreError> {
        let current = self
            .get_migration_plan(plan_id, tenant_id)?
            .ok_or(StoreError::NotFound(plan_id))?;
        if current.plan_revision != expected_revision {
            return Err(StoreError::Conflict {
                expected: expected_revision,
                actual: current.plan_revision,
            });
        }
        self.conn.execute(
            "UPDATE migration_plans
             SET approved = 1, plan_revision = plan_revision + 1, state = 'approved',
                 checkpoint = 'operator_approved', updated_at = ?1
             WHERE plan_id = ?2 AND tenant_id = ?3",
            params![now, plan_id.to_string(), tenant_id.to_string()],
        )?;
        self.get_migration_plan(plan_id, tenant_id)?
            .ok_or(StoreError::NotFound(plan_id))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn transition_migration_plan(
        &mut self,
        plan_id: Uuid,
        tenant_id: Uuid,
        expected_revision: Option<u64>,
        require_approved: bool,
        new_state: &str,
        checkpoint: &str,
        job_id: Option<Uuid>,
        last_error: Option<&str>,
        now: &str,
    ) -> Result<MigrationPlanRecord, StoreError> {
        let current = self
            .get_migration_plan(plan_id, tenant_id)?
            .ok_or(StoreError::NotFound(plan_id))?;
        if require_approved && !current.approved {
            return Err(StoreError::WebsiteConflict);
        }
        if let Some(exp) = expected_revision {
            if current.plan_revision != exp {
                return Err(StoreError::Conflict {
                    expected: exp,
                    actual: current.plan_revision,
                });
            }
        }
        self.conn.execute(
            "UPDATE migration_plans
             SET state = ?1, checkpoint = ?2, plan_revision = plan_revision + 1,
                 job_id = COALESCE(?3, job_id), last_error = ?4, updated_at = ?5
             WHERE plan_id = ?6 AND tenant_id = ?7",
            params![
                new_state,
                checkpoint,
                job_id.map(|j| j.to_string()),
                last_error,
                now,
                plan_id.to_string(),
                tenant_id.to_string(),
            ],
        )?;
        self.get_migration_plan(plan_id, tenant_id)?
            .ok_or(StoreError::NotFound(plan_id))
    }

    pub fn complete_migration_job(
        &mut self,
        job_id: Uuid,
        succeeded: bool,
        checkpoint: Option<&str>,
        rolled_back: bool,
        error_text: Option<&str>,
        now: &str,
    ) -> Result<Option<MigrationPlanRecord>, StoreError> {
        let plan: Option<MigrationPlanRecord> = self
            .conn
            .query_row(
                "SELECT * FROM migration_plans WHERE job_id = ?1",
                [job_id.to_string()],
                row_to_plan,
            )
            .optional()?;
        let Some(plan) = plan else {
            return Ok(None);
        };
        let (new_state, default_cp) = match (plan.state.as_str(), succeeded, rolled_back) {
            (_, false, true) => ("rolled_back", "rolled_back_on_failure"),
            (_, false, false) => ("failed", "failed"),
            ("staging", true, _) => ("staged", "independent_target_staged"),
            ("cutting_over", true, _) => ("active", "cutover_completed"),
            ("rolled_back", true, _) => ("rolled_back", "rollback_completed"),
            (_, true, _) => ("active", "completed"),
        };
        self.conn.execute(
            "UPDATE migration_plans
             SET state = ?1, checkpoint = ?2, last_error = ?3, updated_at = ?4
             WHERE plan_id = ?5",
            params![
                new_state,
                checkpoint.unwrap_or(default_cp),
                error_text,
                now,
                plan.plan_id.to_string(),
            ],
        )?;
        self.get_migration_plan(plan.plan_id, plan.tenant_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migration_plan_enforces_approval_boundary_and_stale_revision() {
        let mut store = ControlStore::new_in_memory().unwrap();
        let tenant_id = Uuid::new_v4();
        let node_id = Uuid::new_v4();
        let plan = store
            .create_migration_plan(
                NewMigrationPlanSpec {
                    tenant_id,
                    node_id,
                    source_profile: "cloudpanel_2_x".to_string(),
                    domain: "mig.example.test".to_string(),
                    database_name: "migdb".to_string(),
                    expected_sha256: "a".repeat(64),
                    preflight: serde_json::json!({"can_proceed": true}),
                    unsupported_count: 1,
                },
                "2026-12-05T23:00:00Z",
            )
            .unwrap();
        assert!(!plan.approved);

        // Cannot stage unapproved plan
        assert!(matches!(
            store.transition_migration_plan(
                plan.plan_id,
                tenant_id,
                Some(1),
                true,
                "staging",
                "staging_started",
                None,
                None,
                "2026-12-05T23:00:01Z",
            ),
            Err(StoreError::WebsiteConflict)
        ));

        // Approve plan -> rev 2
        let approved = store
            .approve_migration_plan(plan.plan_id, tenant_id, 1, "2026-12-05T23:00:02Z")
            .unwrap();
        assert!(approved.approved);
        assert_eq!(approved.plan_revision, 2);

        // Stale revision 1 rejected
        assert!(matches!(
            store.transition_migration_plan(
                plan.plan_id,
                tenant_id,
                Some(1),
                true,
                "staging",
                "staging_started",
                None,
                None,
                "2026-12-05T23:00:03Z",
            ),
            Err(StoreError::Conflict {
                expected: 1,
                actual: 2
            })
        ));
    }
}

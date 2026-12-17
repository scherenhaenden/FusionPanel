#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewGitOpsAppSpec {
    pub tenant_id: Uuid,
    pub name: String,
    pub repo_url: String,
    pub target_revision: String,
    pub auto_heal: bool,
    pub canary_weight_pct: u32,
    pub max_5xx_rate_pct: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GitOpsApp {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub repo_url: String,
    pub target_revision: String,
    pub synced_revision: String,
    pub auto_heal: bool,
    pub canary_weight_pct: u32,
    pub max_5xx_rate_pct: u32,
    pub rolled_back: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GitOpsReconcileRun {
    pub id: Uuid,
    pub app_id: Uuid,
    pub tenant_id: Uuid,
    pub drift_detected: bool,
    pub auto_healed: bool,
    pub observed_5xx_rate_pct: u32,
    pub canary_rolled_back: bool,
    pub resulting_canary_weight_pct: u32,
    pub reconciled_at: String,
}

fn row_to_app(row: &Row<'_>) -> Result<GitOpsApp, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let auto_heal_int: i64 = row.get(6)?;
    let rolled_back_int: i64 = row.get(9)?;
    Ok(GitOpsApp {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        name: row.get(2)?,
        repo_url: row.get(3)?,
        target_revision: row.get(4)?,
        synced_revision: row.get(5)?,
        auto_heal: auto_heal_int != 0,
        canary_weight_pct: row.get(7)?,
        max_5xx_rate_pct: row.get(8)?,
        rolled_back: rolled_back_int != 0,
        created_at: row.get(10)?,
        updated_at: row.get(11)?,
    })
}

fn row_to_run(row: &Row<'_>) -> Result<GitOpsReconcileRun, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let app_str: String = row.get(1)?;
    let tenant_str: String = row.get(2)?;
    let drift_int: i64 = row.get(3)?;
    let heal_int: i64 = row.get(4)?;
    let rb_int: i64 = row.get(6)?;
    Ok(GitOpsReconcileRun {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        app_id: Uuid::parse_str(&app_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
        })?,
        drift_detected: drift_int != 0,
        auto_healed: heal_int != 0,
        observed_5xx_rate_pct: row.get(5)?,
        canary_rolled_back: rb_int != 0,
        resulting_canary_weight_pct: row.get(7)?,
        reconciled_at: row.get(8)?,
    })
}

impl ControlStore {
    pub fn create_gitops_app(
        &self,
        spec: NewGitOpsAppSpec,
        now: &str,
    ) -> Result<GitOpsApp, StoreError> {
        let name = spec.name.trim().to_ascii_lowercase();
        if name.is_empty()
            || spec.repo_url.trim().is_empty()
            || spec.target_revision.trim().is_empty()
            || spec.canary_weight_pct > 100
            || spec.max_5xx_rate_pct > 100
        {
            return Err(StoreError::Parse(
                "invalid GitOps application specification".to_string(),
            ));
        }

        let id = Uuid::new_v4();
        let rev = spec.target_revision.trim();
        self.conn.execute(
            "INSERT INTO gitops_apps (
                id, tenant_id, name, repo_url, target_revision, synced_revision, auto_heal,
                canary_weight_pct, max_5xx_rate_pct, rolled_back, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?5, ?6, ?7, ?8, 0, ?9, ?9)",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                name,
                spec.repo_url.trim(),
                rev,
                if spec.auto_heal { 1 } else { 0 },
                spec.canary_weight_pct,
                spec.max_5xx_rate_pct,
                now,
            ],
        )?;
        self.conn
            .query_row(
                "SELECT id, tenant_id, name, repo_url, target_revision, synced_revision, auto_heal,
                        canary_weight_pct, max_5xx_rate_pct, rolled_back, created_at, updated_at
                 FROM gitops_apps WHERE id = ?1",
                params![id.to_string()],
                row_to_app,
            )
            .map_err(StoreError::from)
    }

    pub fn list_gitops_apps(&self, tenant_id: Uuid) -> Result<Vec<GitOpsApp>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, name, repo_url, target_revision, synced_revision, auto_heal,
                    canary_weight_pct, max_5xx_rate_pct, rolled_back, created_at, updated_at
             FROM gitops_apps WHERE tenant_id = ?1 ORDER BY name ASC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_app)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn reconcile_gitops_app(
        &self,
        tenant_id: Uuid,
        app_id: Uuid,
        observed_revision: &str,
        observed_5xx_rate_pct: u32,
        now: &str,
    ) -> Result<(GitOpsReconcileRun, GitOpsApp), StoreError> {
        let app = self
            .conn
            .query_row(
                "SELECT id, tenant_id, name, repo_url, target_revision, synced_revision, auto_heal,
                        canary_weight_pct, max_5xx_rate_pct, rolled_back, created_at, updated_at
                 FROM gitops_apps WHERE tenant_id = ?1 AND id = ?2",
                params![tenant_id.to_string(), app_id.to_string()],
                row_to_app,
            )
            .optional()?
            .ok_or(StoreError::NotFound(app_id))?;

        let drift_detected = observed_revision.trim() != app.target_revision;
        let auto_healed = drift_detected && app.auto_heal;
        let next_synced_rev = if auto_healed {
            app.target_revision.clone()
        } else {
            observed_revision.trim().to_string()
        };

        let canary_rolled_back =
            observed_5xx_rate_pct > app.max_5xx_rate_pct && app.canary_weight_pct > 0;
        let next_canary_weight = if canary_rolled_back {
            0
        } else {
            app.canary_weight_pct
        };
        let next_rolled_back = app.rolled_back || canary_rolled_back;

        self.conn.execute(
            "UPDATE gitops_apps
             SET synced_revision = ?3, canary_weight_pct = ?4, rolled_back = ?5, updated_at = ?6
             WHERE tenant_id = ?1 AND id = ?2",
            params![
                tenant_id.to_string(),
                app_id.to_string(),
                next_synced_rev,
                next_canary_weight,
                if next_rolled_back { 1 } else { 0 },
                now,
            ],
        )?;

        let run_id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO gitops_reconcile_runs (
                id, app_id, tenant_id, drift_detected, auto_healed, observed_5xx_rate_pct,
                canary_rolled_back, resulting_canary_weight_pct, reconciled_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                run_id.to_string(),
                app_id.to_string(),
                tenant_id.to_string(),
                if drift_detected { 1 } else { 0 },
                if auto_healed { 1 } else { 0 },
                observed_5xx_rate_pct,
                if canary_rolled_back { 1 } else { 0 },
                next_canary_weight,
                now,
            ],
        )?;

        let run = self.conn.query_row(
            "SELECT id, app_id, tenant_id, drift_detected, auto_healed, observed_5xx_rate_pct,
                    canary_rolled_back, resulting_canary_weight_pct, reconciled_at
             FROM gitops_reconcile_runs WHERE id = ?1",
            params![run_id.to_string()],
            row_to_run,
        )?;
        let updated_app = self.conn.query_row(
            "SELECT id, tenant_id, name, repo_url, target_revision, synced_revision, auto_heal,
                    canary_weight_pct, max_5xx_rate_pct, rolled_back, created_at, updated_at
             FROM gitops_apps WHERE id = ?1",
            params![app_id.to_string()],
            row_to_app,
        )?;
        Ok((run, updated_app))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gitops_reconciler_heals_drift_and_rolls_back_canary_on_5xx_spike() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();

        let app = store
            .create_gitops_app(
                NewGitOpsAppSpec {
                    tenant_id: tenant_a,
                    name: "edge-gateway".to_string(),
                    repo_url: "https://git.example.net/platform/edge-gateway".to_string(),
                    target_revision: "v2.6.0".to_string(),
                    auto_heal: true,
                    canary_weight_pct: 20,
                    max_5xx_rate_pct: 2,
                },
                "2026-12-17T16:00:00Z",
            )
            .unwrap();

        // Drift observed with healthy 5xx -> auto-heals without rollback
        let (run1, app1) = store
            .reconcile_gitops_app(
                tenant_a,
                app.id,
                "v2.5.9-drifted",
                1,
                "2026-12-17T16:01:00Z",
            )
            .unwrap();
        assert!(run1.drift_detected);
        assert!(run1.auto_healed);
        assert!(!run1.canary_rolled_back);
        assert_eq!(app1.synced_revision, "v2.6.0");
        assert_eq!(app1.canary_weight_pct, 20);

        // Tenant B cannot reconcile Tenant A's app
        assert!(store
            .reconcile_gitops_app(tenant_b, app.id, "v2.6.0", 0, "2026-12-17T16:01:00Z")
            .is_err());

        // 5xx spike -> canary automatically rolls back to 0%
        let (run2, app2) = store
            .reconcile_gitops_app(tenant_a, app.id, "v2.6.0", 8, "2026-12-17T16:02:00Z")
            .unwrap();
        assert!(run2.canary_rolled_back);
        assert_eq!(run2.resulting_canary_weight_pct, 0);
        assert!(app2.rolled_back);
        assert_eq!(app2.canary_weight_pct, 0);
    }
}

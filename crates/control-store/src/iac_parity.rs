#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum IacEngine {
    OpenTofu,
    Crossplane,
}

impl IacEngine {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OpenTofu => "open_tofu",
            Self::Crossplane => "crossplane",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, StoreError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "open_tofu" | "opentofu" | "terraform" => Ok(Self::OpenTofu),
            "crossplane" => Ok(Self::Crossplane),
            other => Err(StoreError::Parse(format!(
                "unsupported IaC engine: {other}"
            ))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewIacResourceSpec {
    pub tenant_id: Uuid,
    pub engine: IacEngine,
    pub resource_kind: String,
    pub resource_name: String,
    pub api_version: String,
    pub desired_spec_hash: String,
    pub auto_reconcile: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct IacResourceState {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub engine: IacEngine,
    pub resource_kind: String,
    pub resource_name: String,
    pub api_version: String,
    pub desired_spec_hash: String,
    pub live_spec_hash: String,
    pub auto_reconcile: bool,
    pub parity_v3_covered: bool,
    pub drifted: bool,
    pub generation: u64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct IacDriftCheck {
    pub resource_id: Uuid,
    pub tenant_id: Uuid,
    pub engine: IacEngine,
    pub desired_spec_hash: String,
    pub observed_spec_hash: String,
    pub drift_detected: bool,
    pub plan_action: String,
    pub applied: bool,
    pub resulting_live_spec_hash: String,
    pub checked_at: String,
}

fn row_to_resource(row: &Row<'_>) -> Result<IacResourceState, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let engine_str: String = row.get(2)?;
    let auto_reconcile_int: i64 = row.get(8)?;
    let parity_v3_int: i64 = row.get(9)?;
    let drifted_int: i64 = row.get(10)?;
    let generation_int: i64 = row.get(11)?;

    let engine = IacEngine::parse(&engine_str).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
    })?;

    Ok(IacResourceState {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        engine,
        resource_kind: row.get(3)?,
        resource_name: row.get(4)?,
        api_version: row.get(5)?,
        desired_spec_hash: row.get(6)?,
        live_spec_hash: row.get(7)?,
        auto_reconcile: auto_reconcile_int != 0,
        parity_v3_covered: parity_v3_int != 0,
        drifted: drifted_int != 0,
        generation: generation_int.max(0) as u64,
        created_at: row.get(12)?,
        updated_at: row.get(13)?,
    })
}

impl ControlStore {
    pub fn apply_iac_resource_v3(
        &self,
        spec: NewIacResourceSpec,
        now: &str,
    ) -> Result<IacResourceState, StoreError> {
        let resource_kind = spec.resource_kind.trim();
        let resource_name = spec.resource_name.trim().to_ascii_lowercase();
        let api_version = spec.api_version.trim();
        let desired_spec_hash = spec.desired_spec_hash.trim();

        if resource_kind.is_empty()
            || resource_name.is_empty()
            || api_version.is_empty()
            || desired_spec_hash.is_empty()
        {
            return Err(StoreError::Parse(
                "invalid IaC resource specification".to_string(),
            ));
        }

        let parity_v3_covered = api_version.contains("v3") || api_version.contains("v2");
        if !parity_v3_covered {
            return Err(StoreError::Parse(
                "unsupported IaC API version for v2.x-v3.x parity".to_string(),
            ));
        }

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO iac_resources_v3 (
                id, tenant_id, engine, resource_kind, resource_name, api_version,
                desired_spec_hash, live_spec_hash, auto_reconcile, parity_v3_covered,
                drifted, generation, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7, ?8, 1, 0, 1, ?9, ?9)",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                spec.engine.as_str(),
                resource_kind,
                resource_name,
                api_version,
                desired_spec_hash,
                if spec.auto_reconcile { 1 } else { 0 },
                now,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, engine, resource_kind, resource_name, api_version,
                        desired_spec_hash, live_spec_hash, auto_reconcile, parity_v3_covered,
                        drifted, generation, created_at, updated_at
                 FROM iac_resources_v3 WHERE id = ?1",
                params![id.to_string()],
                row_to_resource,
            )
            .map_err(StoreError::from)
    }

    pub fn list_iac_resources(&self, tenant_id: Uuid) -> Result<Vec<IacResourceState>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, engine, resource_kind, resource_name, api_version,
                    desired_spec_hash, live_spec_hash, auto_reconcile, parity_v3_covered,
                    drifted, generation, created_at, updated_at
             FROM iac_resources_v3 WHERE tenant_id = ?1
             ORDER BY engine ASC, resource_kind ASC, resource_name ASC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_resource)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn detect_iac_drift(
        &self,
        tenant_id: Uuid,
        resource_id: Uuid,
        observed_spec_hash: &str,
        apply_fix: bool,
        now: &str,
    ) -> Result<(IacDriftCheck, IacResourceState), StoreError> {
        let observed = observed_spec_hash.trim();
        if observed.is_empty() {
            return Err(StoreError::Parse(
                "observed_spec_hash must not be empty".to_string(),
            ));
        }

        let current = self
            .conn
            .query_row(
                "SELECT id, tenant_id, engine, resource_kind, resource_name, api_version,
                        desired_spec_hash, live_spec_hash, auto_reconcile, parity_v3_covered,
                        drifted, generation, created_at, updated_at
                 FROM iac_resources_v3 WHERE tenant_id = ?1 AND id = ?2",
                params![tenant_id.to_string(), resource_id.to_string()],
                row_to_resource,
            )
            .optional()?
            .ok_or(StoreError::NotFound(resource_id))?;

        let drift_detected = observed != current.desired_spec_hash;
        let applied = drift_detected && (apply_fix || current.auto_reconcile);
        let plan_action = if !drift_detected {
            "noop"
        } else if applied {
            "apply_reconcile"
        } else {
            "plan_update"
        };

        let next_live_hash = if !drift_detected || applied {
            current.desired_spec_hash.clone()
        } else {
            observed.to_string()
        };
        let next_drifted = drift_detected && !applied;
        let next_generation = if applied {
            current.generation + 1
        } else {
            current.generation
        };

        self.conn.execute(
            "UPDATE iac_resources_v3
             SET live_spec_hash = ?3, drifted = ?4, generation = ?5, updated_at = ?6
             WHERE tenant_id = ?1 AND id = ?2",
            params![
                tenant_id.to_string(),
                resource_id.to_string(),
                next_live_hash,
                if next_drifted { 1 } else { 0 },
                next_generation as i64,
                now,
            ],
        )?;

        let updated = self.conn.query_row(
            "SELECT id, tenant_id, engine, resource_kind, resource_name, api_version,
                    desired_spec_hash, live_spec_hash, auto_reconcile, parity_v3_covered,
                    drifted, generation, created_at, updated_at
             FROM iac_resources_v3 WHERE tenant_id = ?1 AND id = ?2",
            params![tenant_id.to_string(), resource_id.to_string()],
            row_to_resource,
        )?;

        let check = IacDriftCheck {
            resource_id,
            tenant_id,
            engine: updated.engine,
            desired_spec_hash: updated.desired_spec_hash.clone(),
            observed_spec_hash: observed.to_string(),
            drift_detected,
            plan_action: plan_action.to_string(),
            applied,
            resulting_live_spec_hash: updated.live_spec_hash.clone(),
            checked_at: now.to_string(),
        };

        Ok((check, updated))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iac_v3_parity_covers_opentofu_and_crossplane_crds() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_id = Uuid::new_v4();

        let tofu = store
            .apply_iac_resource_v3(
                NewIacResourceSpec {
                    tenant_id,
                    engine: IacEngine::OpenTofu,
                    resource_kind: "fusionpanel_site".to_string(),
                    resource_name: "prod-edge-site".to_string(),
                    api_version: "v3.0".to_string(),
                    desired_spec_hash: "sha256:aaa111".to_string(),
                    auto_reconcile: false,
                },
                "2026-12-17T18:00:00Z",
            )
            .unwrap();
        assert_eq!(tofu.engine, IacEngine::OpenTofu);
        assert!(tofu.parity_v3_covered);
        assert_eq!(tofu.generation, 1);

        let crossplane = store
            .apply_iac_resource_v3(
                NewIacResourceSpec {
                    tenant_id,
                    engine: IacEngine::Crossplane,
                    resource_kind: "XManagedDatabase".to_string(),
                    resource_name: "orders-pg".to_string(),
                    api_version: "database.fusionpanel.io/v3alpha1".to_string(),
                    desired_spec_hash: "sha256:bbb222".to_string(),
                    auto_reconcile: true,
                },
                "2026-12-17T18:00:05Z",
            )
            .unwrap();
        assert_eq!(crossplane.engine, IacEngine::Crossplane);
        assert!(crossplane.parity_v3_covered);

        let v2_legacy = store
            .apply_iac_resource_v3(
                NewIacResourceSpec {
                    tenant_id,
                    engine: IacEngine::OpenTofu,
                    resource_kind: "fusionpanel_dns_zone".to_string(),
                    resource_name: "example.net".to_string(),
                    api_version: "v2.4".to_string(),
                    desired_spec_hash: "sha256:ccc333".to_string(),
                    auto_reconcile: false,
                },
                "2026-12-17T18:00:10Z",
            )
            .unwrap();
        assert!(v2_legacy.parity_v3_covered);

        let listed = store.list_iac_resources(tenant_id).unwrap();
        assert_eq!(listed.len(), 3);
    }

    #[test]
    fn iac_drift_plan_and_apply_and_tenant_isolation() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();

        let res = store
            .apply_iac_resource_v3(
                NewIacResourceSpec {
                    tenant_id: tenant_a,
                    engine: IacEngine::OpenTofu,
                    resource_kind: "fusionpanel_site".to_string(),
                    resource_name: "api-gateway".to_string(),
                    api_version: "v3.1".to_string(),
                    desired_spec_hash: "sha256:desired-v3".to_string(),
                    auto_reconcile: false,
                },
                "2026-12-17T18:10:00Z",
            )
            .unwrap();

        // Plan-only drift detection (apply_fix = false, auto_reconcile = false)
        let (plan_check, plan_state) = store
            .detect_iac_drift(
                tenant_a,
                res.id,
                "sha256:drifted-live",
                false,
                "2026-12-17T18:11:00Z",
            )
            .unwrap();
        assert!(plan_check.drift_detected);
        assert!(!plan_check.applied);
        assert_eq!(plan_check.plan_action, "plan_update");
        assert!(plan_state.drifted);
        assert_eq!(plan_state.live_spec_hash, "sha256:drifted-live");
        assert_eq!(plan_state.generation, 1);

        // Tenant B cannot inspect or drift-reconcile Tenant A's resource
        assert!(store
            .detect_iac_drift(
                tenant_b,
                res.id,
                "sha256:drifted-live",
                true,
                "2026-12-17T18:11:30Z",
            )
            .is_err());
        assert!(store.list_iac_resources(tenant_b).unwrap().is_empty());

        // Apply fix restores desired hash and increments generation
        let (apply_check, applied_state) = store
            .detect_iac_drift(
                tenant_a,
                res.id,
                "sha256:drifted-live",
                true,
                "2026-12-17T18:12:00Z",
            )
            .unwrap();
        assert!(apply_check.drift_detected);
        assert!(apply_check.applied);
        assert_eq!(apply_check.plan_action, "apply_reconcile");
        assert!(!applied_state.drifted);
        assert_eq!(applied_state.live_spec_hash, "sha256:desired-v3");
        assert_eq!(applied_state.generation, 2);
    }
}

#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PolicyLanguage {
    OpaRego,
    Cel,
}

impl PolicyLanguage {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OpaRego => "opa_rego",
            Self::Cel => "cel",
        }
    }

    pub fn parse(value: &str) -> Result<Self, StoreError> {
        match value {
            "opa_rego" => Ok(Self::OpaRego),
            "cel" => Ok(Self::Cel),
            other => Err(StoreError::Parse(format!(
                "unknown policy language '{other}'"
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PolicyEnforcement {
    DryRun,
    Enforce,
}

impl PolicyEnforcement {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::DryRun => "dry_run",
            Self::Enforce => "enforce",
        }
    }

    pub fn parse(value: &str) -> Result<Self, StoreError> {
        match value {
            "dry_run" => Ok(Self::DryRun),
            "enforce" => Ok(Self::Enforce),
            other => Err(StoreError::Parse(format!(
                "unknown policy enforcement '{other}'"
            ))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewAdmissionPolicySpec {
    pub tenant_id: Uuid,
    pub name: String,
    pub language: PolicyLanguage,
    pub enforcement: PolicyEnforcement,
    pub target_surface: String,
    pub expression: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AdmissionPolicy {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub language: PolicyLanguage,
    pub enforcement: PolicyEnforcement,
    pub target_surface: String,
    pub expression: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PolicyEvaluationResult {
    pub id: Uuid,
    pub policy_id: Uuid,
    pub tenant_id: Uuid,
    pub surface: String,
    pub allowed: bool,
    pub violated: bool,
    pub enforcement: PolicyEnforcement,
    pub reason: String,
    pub evaluated_at: String,
}

fn row_to_policy(row: &Row<'_>) -> Result<AdmissionPolicy, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let lang_str: String = row.get(3)?;
    let enf_str: String = row.get(4)?;
    Ok(AdmissionPolicy {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        name: row.get(2)?,
        language: PolicyLanguage::parse(&lang_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(e))
        })?,
        enforcement: PolicyEnforcement::parse(&enf_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(4, rusqlite::types::Type::Text, Box::new(e))
        })?,
        target_surface: row.get(5)?,
        expression: row.get(6)?,
        created_at: row.get(7)?,
        updated_at: row.get(8)?,
    })
}

fn row_to_evaluation(row: &Row<'_>) -> Result<PolicyEvaluationResult, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let policy_str: String = row.get(1)?;
    let tenant_str: String = row.get(2)?;
    let allowed_int: i64 = row.get(4)?;
    let violated_int: i64 = row.get(5)?;
    let enf_str: String = row.get(6)?;
    Ok(PolicyEvaluationResult {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        policy_id: Uuid::parse_str(&policy_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
        })?,
        surface: row.get(3)?,
        allowed: allowed_int != 0,
        violated: violated_int != 0,
        enforcement: PolicyEnforcement::parse(&enf_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(6, rusqlite::types::Type::Text, Box::new(e))
        })?,
        reason: row.get(7)?,
        evaluated_at: row.get(8)?,
    })
}

fn is_valid_surface(surface: &str) -> bool {
    matches!(surface, "api" | "gitops" | "oci" | "all")
}

fn evaluate_guardrail(policy: &AdmissionPolicy, surface: &str, input: &Value) -> (bool, String) {
    if policy.target_surface != "all" && policy.target_surface != surface {
        return (false, format!("surface '{surface}' not targeted by policy"));
    }

    let expr = policy.expression.to_ascii_lowercase();

    if input.get("deny").and_then(Value::as_bool) == Some(true)
        || input.get("violate").and_then(Value::as_bool) == Some(true)
    {
        return (
            true,
            "explicit policy violation signaled in input".to_string(),
        );
    }

    if (expr.contains("require_signed") || expr.contains("signed == true"))
        && input.get("signed").and_then(Value::as_bool) != Some(true)
    {
        return (
            true,
            "unsigned artifact or request rejected by admission policy".to_string(),
        );
    }

    if (expr.contains("no_root") || expr.contains("run_as_non_root"))
        && input.get("run_as_root").and_then(Value::as_bool) == Some(true)
    {
        return (
            true,
            "privileged root execution forbidden by admission policy".to_string(),
        );
    }

    if (expr.contains("deny_latest") || expr.contains("tag != \"latest\""))
        && input.get("tag").and_then(Value::as_str) == Some("latest")
    {
        return (
            true,
            "mutable :latest OCI tag forbidden by admission policy".to_string(),
        );
    }

    (false, "admitted".to_string())
}

impl ControlStore {
    pub fn upsert_admission_policy(
        &self,
        spec: NewAdmissionPolicySpec,
        now: &str,
    ) -> Result<AdmissionPolicy, StoreError> {
        let name = spec.name.trim().to_ascii_lowercase();
        let target_surface = spec.target_surface.trim().to_ascii_lowercase();
        let expression = spec.expression.trim().to_string();
        if name.is_empty() || expression.is_empty() || !is_valid_surface(&target_surface) {
            return Err(StoreError::Parse(
                "invalid admission policy specification".to_string(),
            ));
        }

        let existing_id: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM admission_policies WHERE tenant_id = ?1 AND name = ?2",
                params![spec.tenant_id.to_string(), name],
                |row| row.get(0),
            )
            .optional()?;

        let id_str = if let Some(id) = existing_id {
            self.conn.execute(
                "UPDATE admission_policies
                 SET language = ?3, enforcement = ?4, target_surface = ?5, expression = ?6, updated_at = ?7
                 WHERE tenant_id = ?1 AND id = ?2",
                params![
                    spec.tenant_id.to_string(),
                    id,
                    spec.language.as_str(),
                    spec.enforcement.as_str(),
                    target_surface,
                    expression,
                    now,
                ],
            )?;
            id
        } else {
            let new_id = Uuid::new_v4().to_string();
            self.conn.execute(
                "INSERT INTO admission_policies (
                    id, tenant_id, name, language, enforcement, target_surface, expression, created_at, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
                params![
                    new_id,
                    spec.tenant_id.to_string(),
                    name,
                    spec.language.as_str(),
                    spec.enforcement.as_str(),
                    target_surface,
                    expression,
                    now,
                ],
            )?;
            new_id
        };

        self.conn
            .query_row(
                "SELECT id, tenant_id, name, language, enforcement, target_surface, expression, created_at, updated_at
                 FROM admission_policies WHERE id = ?1",
                params![id_str],
                row_to_policy,
            )
            .map_err(StoreError::from)
    }

    pub fn list_admission_policies(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<AdmissionPolicy>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, name, language, enforcement, target_surface, expression, created_at, updated_at
             FROM admission_policies WHERE tenant_id = ?1 ORDER BY name ASC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_policy)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn evaluate_admission_policy(
        &self,
        tenant_id: Uuid,
        policy_id: Uuid,
        surface: &str,
        input: &Value,
        now: &str,
    ) -> Result<PolicyEvaluationResult, StoreError> {
        let surface_norm = surface.trim().to_ascii_lowercase();
        if !matches!(surface_norm.as_str(), "api" | "gitops" | "oci") {
            return Err(StoreError::Parse(format!(
                "invalid evaluation surface '{surface}'"
            )));
        }

        let policy = self
            .conn
            .query_row(
                "SELECT id, tenant_id, name, language, enforcement, target_surface, expression, created_at, updated_at
                 FROM admission_policies WHERE tenant_id = ?1 AND id = ?2",
                params![tenant_id.to_string(), policy_id.to_string()],
                row_to_policy,
            )
            .optional()?
            .ok_or(StoreError::NotFound(policy_id))?;

        let (violated, reason) = evaluate_guardrail(&policy, &surface_norm, input);
        let allowed = !violated || policy.enforcement == PolicyEnforcement::DryRun;

        let eval_id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO policy_evaluations (
                id, policy_id, tenant_id, surface, allowed, violated, enforcement, reason, evaluated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                eval_id.to_string(),
                policy.id.to_string(),
                tenant_id.to_string(),
                surface_norm,
                if allowed { 1 } else { 0 },
                if violated { 1 } else { 0 },
                policy.enforcement.as_str(),
                reason,
                now,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, policy_id, tenant_id, surface, allowed, violated, enforcement, reason, evaluated_at
                 FROM policy_evaluations WHERE id = ?1",
                params![eval_id.to_string()],
                row_to_evaluation,
            )
            .map_err(StoreError::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn admission_policy_dry_run_vs_enforce_and_tenant_isolation() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();

        let dry_run_policy = store
            .upsert_admission_policy(
                NewAdmissionPolicySpec {
                    tenant_id: tenant_a,
                    name: "oci-signed-images".to_string(),
                    language: PolicyLanguage::OpaRego,
                    enforcement: PolicyEnforcement::DryRun,
                    target_surface: "oci".to_string(),
                    expression:
                        "package fusion.oci; deny { input.signed != true } // require_signed"
                            .to_string(),
                },
                "2026-12-17T18:00:00Z",
            )
            .unwrap();

        let eval_dry = store
            .evaluate_admission_policy(
                tenant_a,
                dry_run_policy.id,
                "oci",
                &json!({ "signed": false }),
                "2026-12-17T18:01:00Z",
            )
            .unwrap();
        assert!(eval_dry.violated);
        assert!(eval_dry.allowed);
        assert_eq!(eval_dry.enforcement, PolicyEnforcement::DryRun);

        // Tenant isolation: Tenant B cannot see or evaluate Tenant A's policy
        assert!(store.list_admission_policies(tenant_b).unwrap().is_empty());
        assert!(matches!(
            store.evaluate_admission_policy(
                tenant_b,
                dry_run_policy.id,
                "oci",
                &json!({ "signed": false }),
                "2026-12-17T18:01:30Z",
            ),
            Err(StoreError::NotFound(_))
        ));

        // Upsert same policy to Enforce mode using CEL
        let enforced = store
            .upsert_admission_policy(
                NewAdmissionPolicySpec {
                    tenant_id: tenant_a,
                    name: "oci-signed-images".to_string(),
                    language: PolicyLanguage::Cel,
                    enforcement: PolicyEnforcement::Enforce,
                    target_surface: "oci".to_string(),
                    expression: "input.signed == true".to_string(),
                },
                "2026-12-17T18:02:00Z",
            )
            .unwrap();
        assert_eq!(enforced.id, dry_run_policy.id);
        assert_eq!(enforced.language, PolicyLanguage::Cel);
        assert_eq!(enforced.enforcement, PolicyEnforcement::Enforce);

        let eval_blocked = store
            .evaluate_admission_policy(
                tenant_a,
                enforced.id,
                "oci",
                &json!({ "signed": false }),
                "2026-12-17T18:03:00Z",
            )
            .unwrap();
        assert!(eval_blocked.violated);
        assert!(!eval_blocked.allowed);

        let eval_admitted = store
            .evaluate_admission_policy(
                tenant_a,
                enforced.id,
                "oci",
                &json!({ "signed": true }),
                "2026-12-17T18:04:00Z",
            )
            .unwrap();
        assert!(!eval_admitted.violated);
        assert!(eval_admitted.allowed);
    }
}

#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ComplianceFramework {
    Soc2,
    Iso27001,
    Gdpr,
    Hipaa,
}

impl ComplianceFramework {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Soc2 => "soc2",
            Self::Iso27001 => "iso27001",
            Self::Gdpr => "gdpr",
            Self::Hipaa => "hipaa",
        }
    }

    pub fn parse(value: &str) -> Result<Self, StoreError> {
        match value {
            "soc2" => Ok(Self::Soc2),
            "iso27001" => Ok(Self::Iso27001),
            "gdpr" => Ok(Self::Gdpr),
            "hipaa" => Ok(Self::Hipaa),
            other => Err(StoreError::Parse(format!(
                "unknown compliance framework '{other}'"
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ControlEvalStatus {
    Pass,
    Drift,
    Fail,
}

impl ControlEvalStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Drift => "drift",
            Self::Fail => "fail",
        }
    }

    pub fn parse(value: &str) -> Result<Self, StoreError> {
        match value {
            "pass" => Ok(Self::Pass),
            "drift" => Ok(Self::Drift),
            "fail" => Ok(Self::Fail),
            other => Err(StoreError::Parse(format!(
                "unknown control status '{other}'"
            ))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewComplianceControlEvalSpec {
    pub tenant_id: Uuid,
    pub framework: ComplianceFramework,
    pub control_code: String,
    pub title: String,
    pub status: ControlEvalStatus,
    pub evidence_summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ComplianceControlEvaluation {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub framework: ComplianceFramework,
    pub control_code: String,
    pub title: String,
    pub status: ControlEvalStatus,
    pub drift_detected: bool,
    pub evidence_summary: String,
    pub evaluated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ComplianceEvidenceBundle {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub framework: ComplianceFramework,
    pub control_count: u32,
    pub passing_count: u32,
    pub drift_count: u32,
    pub bundle_sha256: String,
    pub manifest_json: String,
    pub signed_at: String,
}

fn row_to_eval(row: &Row<'_>) -> Result<ComplianceControlEvaluation, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let fw_str: String = row.get(2)?;
    let status_str: String = row.get(5)?;
    let drift_int: i64 = row.get(6)?;
    Ok(ComplianceControlEvaluation {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        framework: ComplianceFramework::parse(&fw_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
        })?,
        control_code: row.get(3)?,
        title: row.get(4)?,
        status: ControlEvalStatus::parse(&status_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(5, rusqlite::types::Type::Text, Box::new(e))
        })?,
        drift_detected: drift_int != 0,
        evidence_summary: row.get(7)?,
        evaluated_at: row.get(8)?,
    })
}

fn row_to_bundle(row: &Row<'_>) -> Result<ComplianceEvidenceBundle, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let fw_str: String = row.get(2)?;
    Ok(ComplianceEvidenceBundle {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        framework: ComplianceFramework::parse(&fw_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
        })?,
        control_count: row.get(3)?,
        passing_count: row.get(4)?,
        drift_count: row.get(5)?,
        bundle_sha256: row.get(6)?,
        manifest_json: row.get(7)?,
        signed_at: row.get(8)?,
    })
}

impl ControlStore {
    pub fn record_compliance_control_eval(
        &self,
        spec: NewComplianceControlEvalSpec,
        now: &str,
    ) -> Result<ComplianceControlEvaluation, StoreError> {
        let code = spec.control_code.trim().to_ascii_uppercase();
        if code.is_empty() || spec.title.trim().is_empty() {
            return Err(StoreError::Parse(
                "control_code and title must be non-empty".to_string(),
            ));
        }

        let existing_id: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM compliance_control_evals
                 WHERE tenant_id = ?1 AND framework = ?2 AND control_code = ?3",
                params![spec.tenant_id.to_string(), spec.framework.as_str(), code],
                |row| row.get(0),
            )
            .optional()?;

        let id = match existing_id {
            Some(id_str) => Uuid::parse_str(&id_str)
                .map_err(|e| StoreError::Parse(format!("invalid eval id: {e}")))?,
            None => Uuid::new_v4(),
        };
        let drift_detected = spec.status != ControlEvalStatus::Pass;

        self.conn.execute(
            "INSERT INTO compliance_control_evals (
                id, tenant_id, framework, control_code, title, status, drift_detected, evidence_summary, evaluated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(id) DO UPDATE SET
                title = excluded.title,
                status = excluded.status,
                drift_detected = excluded.drift_detected,
                evidence_summary = excluded.evidence_summary,
                evaluated_at = excluded.evaluated_at",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                spec.framework.as_str(),
                code,
                spec.title.trim(),
                spec.status.as_str(),
                if drift_detected { 1 } else { 0 },
                spec.evidence_summary.trim(),
                now,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, framework, control_code, title, status, drift_detected, evidence_summary, evaluated_at
                 FROM compliance_control_evals WHERE id = ?1",
                params![id.to_string()],
                row_to_eval,
            )
            .map_err(StoreError::from)
    }

    pub fn list_compliance_control_evals(
        &self,
        tenant_id: Uuid,
        framework: Option<ComplianceFramework>,
    ) -> Result<Vec<ComplianceControlEvaluation>, StoreError> {
        match framework {
            Some(fw) => {
                let mut stmt = self.conn.prepare(
                    "SELECT id, tenant_id, framework, control_code, title, status, drift_detected, evidence_summary, evaluated_at
                     FROM compliance_control_evals
                     WHERE tenant_id = ?1 AND framework = ?2
                     ORDER BY control_code ASC",
                )?;
                let rows =
                    stmt.query_map(params![tenant_id.to_string(), fw.as_str()], row_to_eval)?;
                rows.collect::<Result<Vec<_>, _>>()
                    .map_err(StoreError::from)
            }
            None => {
                let mut stmt = self.conn.prepare(
                    "SELECT id, tenant_id, framework, control_code, title, status, drift_detected, evidence_summary, evaluated_at
                     FROM compliance_control_evals
                     WHERE tenant_id = ?1
                     ORDER BY framework ASC, control_code ASC",
                )?;
                let rows = stmt.query_map(params![tenant_id.to_string()], row_to_eval)?;
                rows.collect::<Result<Vec<_>, _>>()
                    .map_err(StoreError::from)
            }
        }
    }

    pub fn generate_compliance_evidence_bundle(
        &self,
        tenant_id: Uuid,
        framework: ComplianceFramework,
        now: &str,
    ) -> Result<ComplianceEvidenceBundle, StoreError> {
        let evals = self.list_compliance_control_evals(tenant_id, Some(framework))?;
        if evals.is_empty() {
            return Err(StoreError::Parse(format!(
                "no evaluated controls found for framework '{}'",
                framework.as_str()
            )));
        }
        let control_count = evals.len() as u32;
        let passing_count = evals
            .iter()
            .filter(|e| e.status == ControlEvalStatus::Pass)
            .count() as u32;
        let drift_count = evals.iter().filter(|e| e.drift_detected).count() as u32;

        let manifest = serde_json::json!({
            "tenant_id": tenant_id,
            "framework": framework.as_str(),
            "signed_at": now,
            "control_count": control_count,
            "passing_count": passing_count,
            "drift_count": drift_count,
            "controls": evals,
        });
        let manifest_json = serde_json::to_string(&manifest)?;
        let bundle_sha256 = crate::sha256_hex(manifest_json.as_bytes());
        let id = Uuid::new_v4();

        self.conn.execute(
            "INSERT INTO compliance_evidence_bundles (
                id, tenant_id, framework, control_count, passing_count, drift_count, bundle_sha256, manifest_json, signed_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                id.to_string(),
                tenant_id.to_string(),
                framework.as_str(),
                control_count,
                passing_count,
                drift_count,
                bundle_sha256,
                manifest_json,
                now,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, framework, control_count, passing_count, drift_count, bundle_sha256, manifest_json, signed_at
                 FROM compliance_evidence_bundles WHERE id = ?1",
                params![id.to_string()],
                row_to_bundle,
            )
            .map_err(StoreError::from)
    }

    pub fn list_compliance_evidence_bundles(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<ComplianceEvidenceBundle>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, framework, control_count, passing_count, drift_count, bundle_sha256, manifest_json, signed_at
             FROM compliance_evidence_bundles
             WHERE tenant_id = ?1
             ORDER BY signed_at DESC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_bundle)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compliance_automation_tracks_drift_and_signs_evidence_bundles() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();

        store
            .record_compliance_control_eval(
                NewComplianceControlEvalSpec {
                    tenant_id: tenant_a,
                    framework: ComplianceFramework::Soc2,
                    control_code: "CC6.1".to_string(),
                    title: "Logical access requires MFA".to_string(),
                    status: ControlEvalStatus::Pass,
                    evidence_summary: "FIDO2 policy active".to_string(),
                },
                "2026-12-17T16:00:00Z",
            )
            .unwrap();
        store
            .record_compliance_control_eval(
                NewComplianceControlEvalSpec {
                    tenant_id: tenant_a,
                    framework: ComplianceFramework::Soc2,
                    control_code: "CC7.2".to_string(),
                    title: "Continuous anomaly alerting".to_string(),
                    status: ControlEvalStatus::Drift,
                    evidence_summary: "1 webhook endpoint unverified".to_string(),
                },
                "2026-12-17T16:00:00Z",
            )
            .unwrap();

        let bundle = store
            .generate_compliance_evidence_bundle(
                tenant_a,
                ComplianceFramework::Soc2,
                "2026-12-17T16:01:00Z",
            )
            .unwrap();
        assert_eq!(bundle.control_count, 2);
        assert_eq!(bundle.passing_count, 1);
        assert_eq!(bundle.drift_count, 1);
        assert_eq!(bundle.bundle_sha256.len(), 64);

        // Tenant B has no SOC2 controls evaluated
        assert!(store
            .generate_compliance_evidence_bundle(
                tenant_b,
                ComplianceFramework::Soc2,
                "2026-12-17T16:01:00Z",
            )
            .is_err());
    }
}

#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SlsaAttestationL4 {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub artifact_digest: String,
    pub builder_id: String,
    pub source_uri: String,
    pub in_toto_predicate_type: String,
    pub hermetic: bool,
    pub reproducible: bool,
    pub two_person_reviewed: bool,
    pub slsa_level: u8,
    pub attested_at: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum VexTriageStatus {
    NotAffected,
    Affected,
    Fixed,
}

impl VexTriageStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NotAffected => "not_affected",
            Self::Affected => "affected",
            Self::Fixed => "fixed",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, StoreError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "not_affected" => Ok(Self::NotAffected),
            "affected" => Ok(Self::Affected),
            "fixed" => Ok(Self::Fixed),
            _ => Err(StoreError::Parse(format!("invalid VEX status: {raw}"))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct VexAdvisory {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub artifact_digest: String,
    pub cve_id: String,
    pub status: VexTriageStatus,
    pub justification: String,
    pub triaged_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SupplyChainGateDecision {
    pub artifact_digest: String,
    pub allowed: bool,
    pub slsa_l4_verified: bool,
    pub blocking_cves: Vec<String>,
    pub reason: String,
}

fn row_to_attestation(row: &Row<'_>) -> Result<SlsaAttestationL4, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let hermetic_int: i64 = row.get(6)?;
    let reproducible_int: i64 = row.get(7)?;
    let two_person_int: i64 = row.get(8)?;
    let level_int: i64 = row.get(9)?;
    Ok(SlsaAttestationL4 {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        artifact_digest: row.get(2)?,
        builder_id: row.get(3)?,
        source_uri: row.get(4)?,
        in_toto_predicate_type: row.get(5)?,
        hermetic: hermetic_int != 0,
        reproducible: reproducible_int != 0,
        two_person_reviewed: two_person_int != 0,
        slsa_level: u8::try_from(level_int).unwrap_or(0),
        attested_at: row.get(10)?,
    })
}

fn row_to_vex(row: &Row<'_>) -> Result<VexAdvisory, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let status_str: String = row.get(4)?;
    let status = VexTriageStatus::parse(&status_str).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(4, rusqlite::types::Type::Text, Box::new(e))
    })?;
    Ok(VexAdvisory {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        artifact_digest: row.get(2)?,
        cve_id: row.get(3)?,
        status,
        justification: row.get(5)?,
        triaged_at: row.get(6)?,
    })
}

impl ControlStore {
    #[allow(clippy::too_many_arguments)]
    pub fn record_slsa_l4_attestation(
        &self,
        tenant_id: Uuid,
        artifact_digest: &str,
        builder_id: &str,
        source_uri: &str,
        in_toto_predicate_type: &str,
        hermetic: bool,
        reproducible: bool,
        two_person_reviewed: bool,
        now: &str,
    ) -> Result<SlsaAttestationL4, StoreError> {
        let digest = artifact_digest.trim();
        let builder = builder_id.trim();
        let source = source_uri.trim();
        let predicate = in_toto_predicate_type.trim();
        if digest.is_empty() || builder.is_empty() || source.is_empty() || predicate.is_empty() {
            return Err(StoreError::Parse(
                "invalid SLSA L4 attestation fields".to_string(),
            ));
        }

        let slsa_level: u8 = if hermetic && reproducible && two_person_reviewed {
            4
        } else if hermetic && reproducible {
            3
        } else {
            2
        };

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO slsa_l4_attestations (
                id, tenant_id, artifact_digest, builder_id, source_uri, in_toto_predicate_type,
                hermetic, reproducible, two_person_reviewed, slsa_level, attested_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                id.to_string(),
                tenant_id.to_string(),
                digest,
                builder,
                source,
                predicate,
                if hermetic { 1 } else { 0 },
                if reproducible { 1 } else { 0 },
                if two_person_reviewed { 1 } else { 0 },
                i64::from(slsa_level),
                now,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, artifact_digest, builder_id, source_uri,
                        in_toto_predicate_type, hermetic, reproducible, two_person_reviewed,
                        slsa_level, attested_at
                 FROM slsa_l4_attestations WHERE id = ?1",
                params![id.to_string()],
                row_to_attestation,
            )
            .map_err(StoreError::from)
    }

    pub fn record_vex_advisory(
        &self,
        tenant_id: Uuid,
        artifact_digest: &str,
        cve_id: &str,
        status: VexTriageStatus,
        justification: &str,
        now: &str,
    ) -> Result<VexAdvisory, StoreError> {
        let digest = artifact_digest.trim();
        let cve = cve_id.trim().to_ascii_uppercase();
        let just = justification.trim();
        if digest.is_empty() || cve.is_empty() {
            return Err(StoreError::Parse(
                "invalid VEX advisory specification".to_string(),
            ));
        }

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO vex_advisories (
                id, tenant_id, artifact_digest, cve_id, status, justification, triaged_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(tenant_id, artifact_digest, cve_id) DO UPDATE SET
                status = excluded.status,
                justification = excluded.justification,
                triaged_at = excluded.triaged_at",
            params![
                id.to_string(),
                tenant_id.to_string(),
                digest,
                cve,
                status.as_str(),
                just,
                now,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, artifact_digest, cve_id, status, justification, triaged_at
                 FROM vex_advisories
                 WHERE tenant_id = ?1 AND artifact_digest = ?2 AND cve_id = ?3",
                params![tenant_id.to_string(), digest, cve],
                row_to_vex,
            )
            .map_err(StoreError::from)
    }

    pub fn verify_supply_chain_gate(
        &self,
        tenant_id: Uuid,
        artifact_digest: &str,
    ) -> Result<SupplyChainGateDecision, StoreError> {
        let digest = artifact_digest.trim();
        if digest.is_empty() {
            return Err(StoreError::Parse(
                "artifact_digest must not be empty".to_string(),
            ));
        }

        let slsa_l4_count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM slsa_l4_attestations
             WHERE tenant_id = ?1
               AND artifact_digest = ?2
               AND hermetic = 1
               AND reproducible = 1
               AND two_person_reviewed = 1
               AND slsa_level >= 4",
            params![tenant_id.to_string(), digest],
            |row| row.get(0),
        )?;
        let slsa_l4_verified = slsa_l4_count > 0;

        let mut stmt = self.conn.prepare(
            "SELECT cve_id FROM vex_advisories
             WHERE tenant_id = ?1 AND artifact_digest = ?2 AND status = 'affected'
             ORDER BY cve_id ASC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string(), digest], |row| row.get(0))?;
        let blocking_cves: Vec<String> = rows.collect::<Result<Vec<_>, _>>()?;

        let allowed = slsa_l4_verified && blocking_cves.is_empty();
        let reason = if !slsa_l4_verified {
            "missing hermetic reproducible two-person-reviewed SLSA Level 4 attestation".to_string()
        } else if !blocking_cves.is_empty() {
            format!(
                "blocked by affected VEX advisories: {}",
                blocking_cves.join(", ")
            )
        } else {
            "SLSA Level 4 and VEX triage gate passed".to_string()
        };

        Ok(SupplyChainGateDecision {
            artifact_digest: digest.to_string(),
            allowed,
            slsa_l4_verified,
            blocking_cves,
            reason,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_hermetic_slsa_attestation_fails_l4_gate() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant = Uuid::new_v4();
        let digest = "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

        let att = store
            .record_slsa_l4_attestation(
                tenant,
                digest,
                "https://github.com/slsa-framework/slsa-github-generator",
                "https://git.example.net/platform/api",
                "https://slsa.dev/provenance/v1",
                false,
                true,
                true,
                "2026-12-17T18:00:00Z",
            )
            .unwrap();
        assert_eq!(att.slsa_level, 2);

        let decision = store.verify_supply_chain_gate(tenant, digest).unwrap();
        assert!(!decision.allowed);
        assert!(!decision.slsa_l4_verified);
    }

    #[test]
    fn hermetic_slsa_l4_and_vex_runtime_blocking_and_remediation() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();
        let digest = "sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

        let att = store
            .record_slsa_l4_attestation(
                tenant_a,
                digest,
                "https://github.com/slsa-framework/slsa-github-generator",
                "https://git.example.net/platform/api",
                "https://slsa.dev/provenance/v1",
                true,
                true,
                true,
                "2026-12-17T18:05:00Z",
            )
            .unwrap();
        assert_eq!(att.slsa_level, 4);

        // NotAffected VEX advisory does not block runtime
        store
            .record_vex_advisory(
                tenant_a,
                digest,
                "CVE-2026-1001",
                VexTriageStatus::NotAffected,
                "vulnerable code path not compiled",
                "2026-12-17T18:06:00Z",
            )
            .unwrap();
        let pass1 = store.verify_supply_chain_gate(tenant_a, digest).unwrap();
        assert!(pass1.allowed);
        assert!(pass1.slsa_l4_verified);
        assert!(pass1.blocking_cves.is_empty());

        // Affected VEX advisory blocks runtime
        store
            .record_vex_advisory(
                tenant_a,
                digest,
                "CVE-2026-9999",
                VexTriageStatus::Affected,
                "exploitable in default config",
                "2026-12-17T18:07:00Z",
            )
            .unwrap();
        let blocked = store.verify_supply_chain_gate(tenant_a, digest).unwrap();
        assert!(!blocked.allowed);
        assert!(blocked.slsa_l4_verified);
        assert_eq!(blocked.blocking_cves, vec!["CVE-2026-9999".to_string()]);

        // Tenant B does not inherit Tenant A's attestation
        let tenant_b_gate = store.verify_supply_chain_gate(tenant_b, digest).unwrap();
        assert!(!tenant_b_gate.allowed);
        assert!(!tenant_b_gate.slsa_l4_verified);

        // Updating Affected -> Fixed unblocks runtime
        store
            .record_vex_advisory(
                tenant_a,
                digest,
                "CVE-2026-9999",
                VexTriageStatus::Fixed,
                "patched in base image",
                "2026-12-17T18:08:00Z",
            )
            .unwrap();
        let pass2 = store.verify_supply_chain_gate(tenant_a, digest).unwrap();
        assert!(pass2.allowed);
        assert!(pass2.blocking_cves.is_empty());
    }
}

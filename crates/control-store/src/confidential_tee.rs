#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TeeArchitecture {
    AmdSevSnp,
    IntelTdx,
}

impl TeeArchitecture {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AmdSevSnp => "amd_sev_snp",
            Self::IntelTdx => "intel_tdx",
        }
    }

    pub fn parse(value: &str) -> Result<Self, StoreError> {
        match value.trim().to_ascii_lowercase().as_str() {
            "amd_sev_snp" | "sev_snp" | "sev-snp" => Ok(Self::AmdSevSnp),
            "intel_tdx" | "tdx" => Ok(Self::IntelTdx),
            _ => Err(StoreError::Parse(format!(
                "unsupported TEE architecture: {value}"
            ))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewConfidentialEnclaveSpec {
    pub tenant_id: Uuid,
    pub name: String,
    pub architecture: TeeArchitecture,
    pub expected_measurement: String,
    pub sealed_secret_ref: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ConfidentialEnclave {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub architecture: TeeArchitecture,
    pub expected_measurement: String,
    pub sealed_secret_ref: String,
    pub attested: bool,
    pub last_tcb_version: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TeeAttestationReport {
    pub id: Uuid,
    pub enclave_id: Uuid,
    pub tenant_id: Uuid,
    pub architecture: TeeArchitecture,
    pub observed_measurement: String,
    pub quote_signature_valid: bool,
    pub tcb_version: String,
    pub verified: bool,
    pub secret_unsealed: bool,
    pub failure_reason: Option<String>,
    pub attested_at: String,
}

fn row_to_enclave(row: &Row<'_>) -> Result<ConfidentialEnclave, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let arch_str: String = row.get(3)?;
    let attested_int: i64 = row.get(6)?;
    Ok(ConfidentialEnclave {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        name: row.get(2)?,
        architecture: TeeArchitecture::parse(&arch_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(e))
        })?,
        expected_measurement: row.get(4)?,
        sealed_secret_ref: row.get(5)?,
        attested: attested_int != 0,
        last_tcb_version: row.get(7)?,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
    })
}

fn row_to_report(row: &Row<'_>) -> Result<TeeAttestationReport, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let enclave_str: String = row.get(1)?;
    let tenant_str: String = row.get(2)?;
    let arch_str: String = row.get(3)?;
    let sig_int: i64 = row.get(5)?;
    let verified_int: i64 = row.get(7)?;
    let unsealed_int: i64 = row.get(8)?;
    Ok(TeeAttestationReport {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        enclave_id: Uuid::parse_str(&enclave_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
        })?,
        architecture: TeeArchitecture::parse(&arch_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(e))
        })?,
        observed_measurement: row.get(4)?,
        quote_signature_valid: sig_int != 0,
        tcb_version: row.get(6)?,
        verified: verified_int != 0,
        secret_unsealed: unsealed_int != 0,
        failure_reason: row.get(9)?,
        attested_at: row.get(10)?,
    })
}

impl ControlStore {
    pub fn register_tee_enclave(
        &self,
        spec: NewConfidentialEnclaveSpec,
        now: &str,
    ) -> Result<ConfidentialEnclave, StoreError> {
        let name = spec.name.trim().to_ascii_lowercase();
        let expected_measurement = spec.expected_measurement.trim();
        let sealed_secret_ref = spec.sealed_secret_ref.trim();
        if name.is_empty() || expected_measurement.is_empty() || sealed_secret_ref.is_empty() {
            return Err(StoreError::Parse(
                "invalid confidential TEE enclave specification".to_string(),
            ));
        }

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO confidential_enclaves (
                id, tenant_id, name, architecture, expected_measurement, sealed_secret_ref,
                attested, last_tcb_version, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, NULL, ?7, ?7)",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                name,
                spec.architecture.as_str(),
                expected_measurement,
                sealed_secret_ref,
                now,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, name, architecture, expected_measurement, sealed_secret_ref,
                        attested, last_tcb_version, created_at, updated_at
                 FROM confidential_enclaves WHERE id = ?1",
                params![id.to_string()],
                row_to_enclave,
            )
            .map_err(StoreError::from)
    }

    pub fn list_tee_enclaves(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<ConfidentialEnclave>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, name, architecture, expected_measurement, sealed_secret_ref,
                    attested, last_tcb_version, created_at, updated_at
             FROM confidential_enclaves WHERE tenant_id = ?1 ORDER BY name ASC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_enclave)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn verify_tee_attestation(
        &self,
        tenant_id: Uuid,
        enclave_id: Uuid,
        observed_measurement: &str,
        quote_signature_valid: bool,
        tcb_version: &str,
        now: &str,
    ) -> Result<(TeeAttestationReport, ConfidentialEnclave), StoreError> {
        let observed = observed_measurement.trim();
        let tcb = tcb_version.trim();
        if observed.is_empty() || tcb.is_empty() {
            return Err(StoreError::Parse(
                "observed_measurement and tcb_version are required".to_string(),
            ));
        }

        let enclave = self
            .conn
            .query_row(
                "SELECT id, tenant_id, name, architecture, expected_measurement, sealed_secret_ref,
                        attested, last_tcb_version, created_at, updated_at
                 FROM confidential_enclaves WHERE tenant_id = ?1 AND id = ?2",
                params![tenant_id.to_string(), enclave_id.to_string()],
                row_to_enclave,
            )
            .optional()?
            .ok_or(StoreError::NotFound(enclave_id))?;

        let failure_reason = if !quote_signature_valid {
            Some("untrusted hardware quote signature".to_string())
        } else if observed != enclave.expected_measurement {
            Some("enclave measurement mismatch".to_string())
        } else {
            None
        };
        let verified = failure_reason.is_none();
        let secret_unsealed = verified;
        let next_tcb = if verified {
            Some(tcb.to_string())
        } else {
            enclave.last_tcb_version.clone()
        };

        self.conn.execute(
            "UPDATE confidential_enclaves
             SET attested = ?3, last_tcb_version = ?4, updated_at = ?5
             WHERE tenant_id = ?1 AND id = ?2",
            params![
                tenant_id.to_string(),
                enclave_id.to_string(),
                if verified { 1 } else { 0 },
                next_tcb,
                now,
            ],
        )?;

        let report_id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO tee_attestations (
                id, enclave_id, tenant_id, architecture, observed_measurement,
                quote_signature_valid, tcb_version, verified, secret_unsealed,
                failure_reason, attested_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                report_id.to_string(),
                enclave_id.to_string(),
                tenant_id.to_string(),
                enclave.architecture.as_str(),
                observed,
                if quote_signature_valid { 1 } else { 0 },
                tcb,
                if verified { 1 } else { 0 },
                if secret_unsealed { 1 } else { 0 },
                failure_reason,
                now,
            ],
        )?;

        let report = self.conn.query_row(
            "SELECT id, enclave_id, tenant_id, architecture, observed_measurement,
                    quote_signature_valid, tcb_version, verified, secret_unsealed,
                    failure_reason, attested_at
             FROM tee_attestations WHERE id = ?1",
            params![report_id.to_string()],
            row_to_report,
        )?;
        let updated_enclave = self.conn.query_row(
            "SELECT id, tenant_id, name, architecture, expected_measurement, sealed_secret_ref,
                    attested, last_tcb_version, created_at, updated_at
             FROM confidential_enclaves WHERE id = ?1",
            params![enclave_id.to_string()],
            row_to_enclave,
        )?;
        Ok((report, updated_enclave))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sev_snp_and_tdx_attestation_verifies_measurements_and_unseals_secrets() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant = Uuid::new_v4();

        let sev = store
            .register_tee_enclave(
                NewConfidentialEnclaveSpec {
                    tenant_id: tenant,
                    name: "sev-billing-enclave".to_string(),
                    architecture: TeeArchitecture::AmdSevSnp,
                    expected_measurement: "sev-launch-digest-9a8b7c".to_string(),
                    sealed_secret_ref: "kms://vault/sev-billing-dek".to_string(),
                },
                "2026-12-17T18:00:00Z",
            )
            .unwrap();
        assert!(!sev.attested);
        assert_eq!(sev.architecture, TeeArchitecture::AmdSevSnp);

        let (sev_report, sev_updated) = store
            .verify_tee_attestation(
                tenant,
                sev.id,
                "sev-launch-digest-9a8b7c",
                true,
                "1.55.0",
                "2026-12-17T18:01:00Z",
            )
            .unwrap();
        assert!(sev_report.verified);
        assert!(sev_report.secret_unsealed);
        assert_eq!(sev_report.failure_reason, None);
        assert!(sev_updated.attested);
        assert_eq!(sev_updated.last_tcb_version.as_deref(), Some("1.55.0"));

        let tdx = store
            .register_tee_enclave(
                NewConfidentialEnclaveSpec {
                    tenant_id: tenant,
                    name: "tdx-kms-enclave".to_string(),
                    architecture: TeeArchitecture::IntelTdx,
                    expected_measurement: "tdx-mrtd-4d5e6f".to_string(),
                    sealed_secret_ref: "kms://vault/tdx-root-kek".to_string(),
                },
                "2026-12-17T18:02:00Z",
            )
            .unwrap();

        let (tdx_report, tdx_updated) = store
            .verify_tee_attestation(
                tenant,
                tdx.id,
                "tdx-mrtd-4d5e6f",
                true,
                "2026.09",
                "2026-12-17T18:03:00Z",
            )
            .unwrap();
        assert!(tdx_report.verified);
        assert!(tdx_report.secret_unsealed);
        assert!(tdx_updated.attested);
        assert_eq!(store.list_tee_enclaves(tenant).unwrap().len(), 2);
    }

    #[test]
    fn untrusted_quote_or_measurement_mismatch_is_rejected_and_tenant_isolated() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();

        let enclave = store
            .register_tee_enclave(
                NewConfidentialEnclaveSpec {
                    tenant_id: tenant_a,
                    name: "isolated-enclave".to_string(),
                    architecture: TeeArchitecture::AmdSevSnp,
                    expected_measurement: "expected-digest-1111".to_string(),
                    sealed_secret_ref: "kms://vault/tenant-a-secret".to_string(),
                },
                "2026-12-17T18:00:00Z",
            )
            .unwrap();

        // Invalid quote signature -> rejected, secret remains sealed
        let (bad_sig_report, after_bad_sig) = store
            .verify_tee_attestation(
                tenant_a,
                enclave.id,
                "expected-digest-1111",
                false,
                "1.55.0",
                "2026-12-17T18:01:00Z",
            )
            .unwrap();
        assert!(!bad_sig_report.verified);
        assert!(!bad_sig_report.secret_unsealed);
        assert!(bad_sig_report.failure_reason.is_some());
        assert!(!after_bad_sig.attested);

        // Measurement mismatch -> rejected, secret remains sealed
        let (mismatch_report, after_mismatch) = store
            .verify_tee_attestation(
                tenant_a,
                enclave.id,
                "tampered-digest-9999",
                true,
                "1.55.0",
                "2026-12-17T18:02:00Z",
            )
            .unwrap();
        assert!(!mismatch_report.verified);
        assert!(!mismatch_report.secret_unsealed);
        assert!(mismatch_report.failure_reason.is_some());
        assert!(!after_mismatch.attested);

        // Tenant B cannot list or attest Tenant A's enclave
        assert!(store.list_tee_enclaves(tenant_b).unwrap().is_empty());
        let cross_tenant = store.verify_tee_attestation(
            tenant_b,
            enclave.id,
            "expected-digest-1111",
            true,
            "1.55.0",
            "2026-12-17T18:03:00Z",
        );
        assert!(matches!(cross_tenant, Err(StoreError::NotFound(_))));
    }
}

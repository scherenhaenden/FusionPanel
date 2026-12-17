#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PqKemAlgorithm {
    MlKem768X25519,
    MlKem1024X25519,
}

impl PqKemAlgorithm {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::MlKem768X25519 => "ml_kem768_x25519",
            Self::MlKem1024X25519 => "ml_kem1024_x25519",
        }
    }

    pub fn parse(value: &str) -> Result<Self, StoreError> {
        match value.trim() {
            "ml_kem768_x25519" | "ml_kem_768_x25519" | "ML-KEM-768-X25519" => {
                Ok(Self::MlKem768X25519)
            }
            "ml_kem1024_x25519" | "ml_kem_1024_x25519" | "ML-KEM-1024-X25519" => {
                Ok(Self::MlKem1024X25519)
            }
            other => Err(StoreError::Parse(format!(
                "unknown post-quantum KEM algorithm '{other}'"
            ))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PqTlsPolicy {
    pub tenant_id: Uuid,
    pub kem_algorithm: PqKemAlgorithm,
    pub require_hybrid_pq: bool,
    pub allow_classical_fallback: bool,
    pub min_tls_version: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PqSpiffeCertRotation {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub spiffe_id: String,
    pub kem_algorithm: PqKemAlgorithm,
    pub previous_serial: String,
    pub new_serial: String,
    pub hybrid_enforced: bool,
    pub rotated_at: String,
}

fn row_to_policy(row: &Row<'_>) -> Result<PqTlsPolicy, rusqlite::Error> {
    let tenant_str: String = row.get(0)?;
    let kem_str: String = row.get(1)?;
    let require_int: i64 = row.get(2)?;
    let fallback_int: i64 = row.get(3)?;
    Ok(PqTlsPolicy {
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        kem_algorithm: PqKemAlgorithm::parse(&kem_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        require_hybrid_pq: require_int != 0,
        allow_classical_fallback: fallback_int != 0,
        min_tls_version: row.get(4)?,
        updated_at: row.get(5)?,
    })
}

fn row_to_rotation(row: &Row<'_>) -> Result<PqSpiffeCertRotation, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let kem_str: String = row.get(3)?;
    let hybrid_int: i64 = row.get(6)?;
    Ok(PqSpiffeCertRotation {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        spiffe_id: row.get(2)?,
        kem_algorithm: PqKemAlgorithm::parse(&kem_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(e))
        })?,
        previous_serial: row.get(4)?,
        new_serial: row.get(5)?,
        hybrid_enforced: hybrid_int != 0,
        rotated_at: row.get(7)?,
    })
}

impl ControlStore {
    pub fn upsert_pq_tls_policy(
        &self,
        tenant_id: Uuid,
        kem_algorithm: PqKemAlgorithm,
        require_hybrid_pq: bool,
        allow_classical_fallback: bool,
        min_tls_version: &str,
        now: &str,
    ) -> Result<PqTlsPolicy, StoreError> {
        let min_tls = min_tls_version.trim();
        if min_tls.is_empty() || (require_hybrid_pq && min_tls != "1.3") {
            return Err(StoreError::Parse(
                "hybrid post-quantum TLS requires min_tls_version '1.3'".to_string(),
            ));
        }
        if require_hybrid_pq && allow_classical_fallback {
            return Err(StoreError::Parse(
                "classical fallback cannot be enabled when hybrid PQ is enforced".to_string(),
            ));
        }

        self.conn.execute(
            "INSERT INTO pq_tls_policies (
                tenant_id, kem_algorithm, require_hybrid_pq, allow_classical_fallback,
                min_tls_version, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(tenant_id) DO UPDATE SET
                kem_algorithm = excluded.kem_algorithm,
                require_hybrid_pq = excluded.require_hybrid_pq,
                allow_classical_fallback = excluded.allow_classical_fallback,
                min_tls_version = excluded.min_tls_version,
                updated_at = excluded.updated_at",
            params![
                tenant_id.to_string(),
                kem_algorithm.as_str(),
                if require_hybrid_pq { 1 } else { 0 },
                if allow_classical_fallback { 1 } else { 0 },
                min_tls,
                now,
            ],
        )?;

        self.get_pq_tls_policy(tenant_id)?
            .ok_or(StoreError::NotFound(tenant_id))
    }

    pub fn get_pq_tls_policy(&self, tenant_id: Uuid) -> Result<Option<PqTlsPolicy>, StoreError> {
        self.conn
            .query_row(
                "SELECT tenant_id, kem_algorithm, require_hybrid_pq, allow_classical_fallback,
                        min_tls_version, updated_at
                 FROM pq_tls_policies WHERE tenant_id = ?1",
                params![tenant_id.to_string()],
                row_to_policy,
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn rotate_pq_spiffe_cert(
        &self,
        tenant_id: Uuid,
        spiffe_id: &str,
        kem_algorithm: PqKemAlgorithm,
        previous_serial: &str,
        new_serial: &str,
        now: &str,
    ) -> Result<PqSpiffeCertRotation, StoreError> {
        let spiffe = spiffe_id.trim();
        let prev = previous_serial.trim();
        let next = new_serial.trim();
        if !spiffe.starts_with("spiffe://")
            || spiffe.len() <= "spiffe://".len()
            || prev.is_empty()
            || next.is_empty()
            || prev == next
        {
            return Err(StoreError::Parse(
                "invalid SPIFFE PQ certificate rotation parameters".to_string(),
            ));
        }

        let hybrid_enforced = match self.get_pq_tls_policy(tenant_id)? {
            Some(policy) => {
                if policy.require_hybrid_pq && policy.kem_algorithm != kem_algorithm {
                    return Err(StoreError::Parse(
                        "rotation KEM algorithm violates tenant hybrid PQ TLS policy".to_string(),
                    ));
                }
                policy.require_hybrid_pq && !policy.allow_classical_fallback
            }
            None => true,
        };

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO pq_spiffe_rotations (
                id, tenant_id, spiffe_id, kem_algorithm, previous_serial, new_serial,
                hybrid_enforced, rotated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                id.to_string(),
                tenant_id.to_string(),
                spiffe,
                kem_algorithm.as_str(),
                prev,
                next,
                if hybrid_enforced { 1 } else { 0 },
                now,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, spiffe_id, kem_algorithm, previous_serial, new_serial,
                        hybrid_enforced, rotated_at
                 FROM pq_spiffe_rotations WHERE id = ?1",
                params![id.to_string()],
                row_to_rotation,
            )
            .map_err(StoreError::from)
    }

    pub fn list_pq_cert_rotations(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<PqSpiffeCertRotation>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, spiffe_id, kem_algorithm, previous_serial, new_serial,
                    hybrid_enforced, rotated_at
             FROM pq_spiffe_rotations WHERE tenant_id = ?1 ORDER BY rotated_at DESC, id ASC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_rotation)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pq_tls_policy_enforces_hybrid_ml_kem_and_blocks_classical_fallback() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_id = Uuid::new_v4();

        // Classical fallback cannot be enabled when hybrid PQ is required
        assert!(store
            .upsert_pq_tls_policy(
                tenant_id,
                PqKemAlgorithm::MlKem768X25519,
                true,
                true,
                "1.3",
                "2026-12-17T18:00:00Z",
            )
            .is_err());

        // TLS 1.2 is rejected when hybrid PQ is required
        assert!(store
            .upsert_pq_tls_policy(
                tenant_id,
                PqKemAlgorithm::MlKem768X25519,
                true,
                false,
                "1.2",
                "2026-12-17T18:00:00Z",
            )
            .is_err());

        let policy = store
            .upsert_pq_tls_policy(
                tenant_id,
                PqKemAlgorithm::MlKem1024X25519,
                true,
                false,
                "1.3",
                "2026-12-17T18:01:00Z",
            )
            .unwrap();
        assert_eq!(policy.kem_algorithm, PqKemAlgorithm::MlKem1024X25519);
        assert!(policy.require_hybrid_pq);
        assert!(!policy.allow_classical_fallback);
        assert_eq!(policy.min_tls_version, "1.3");

        // Mismatched KEM algorithm is rejected during SPIFFE rotation
        assert!(store
            .rotate_pq_spiffe_cert(
                tenant_id,
                "spiffe://mesh.example.net/ns/prod/sa/api",
                PqKemAlgorithm::MlKem768X25519,
                "serial-01",
                "serial-02",
                "2026-12-17T18:02:00Z",
            )
            .is_err());

        let rotation = store
            .rotate_pq_spiffe_cert(
                tenant_id,
                "spiffe://mesh.example.net/ns/prod/sa/api",
                PqKemAlgorithm::MlKem1024X25519,
                "serial-01",
                "serial-02",
                "2026-12-17T18:02:00Z",
            )
            .unwrap();
        assert!(rotation.hybrid_enforced);
        assert_eq!(rotation.kem_algorithm, PqKemAlgorithm::MlKem1024X25519);
    }

    #[test]
    fn pq_crypto_isolates_policies_and_rotations_across_tenants() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();

        store
            .upsert_pq_tls_policy(
                tenant_a,
                PqKemAlgorithm::MlKem768X25519,
                true,
                false,
                "1.3",
                "2026-12-17T18:00:00Z",
            )
            .unwrap();
        store
            .rotate_pq_spiffe_cert(
                tenant_a,
                "spiffe://mesh.example.net/ns/a/sa/edge",
                PqKemAlgorithm::MlKem768X25519,
                "aa-001",
                "aa-002",
                "2026-12-17T18:01:00Z",
            )
            .unwrap();

        assert!(store.get_pq_tls_policy(tenant_a).unwrap().is_some());
        assert!(store.get_pq_tls_policy(tenant_b).unwrap().is_none());
        assert_eq!(store.list_pq_cert_rotations(tenant_a).unwrap().len(), 1);
        assert!(store.list_pq_cert_rotations(tenant_b).unwrap().is_empty());
    }
}

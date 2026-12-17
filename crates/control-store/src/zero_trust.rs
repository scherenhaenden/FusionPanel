#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SpiffeWorkloadIdentity {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub spiffe_id: String,
    pub trust_domain: String,
    pub mtls_enforced: bool,
    pub cert_serial: String,
    pub expires_at: String,
    pub revoked: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewSpiffeIdentitySpec {
    pub tenant_id: Uuid,
    pub spiffe_id: String,
    pub trust_domain: String,
    pub mtls_enforced: bool,
    pub cert_serial: String,
    pub expires_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HardwareAuthPolicy {
    pub tenant_id: Uuid,
    pub require_fido2_for_root: bool,
    pub require_pkcs11_hsm: bool,
    pub allowed_aaguids: Vec<String>,
    pub max_session_ttl_seconds: u32,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BastionSession {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub operator_id: String,
    pub target_node_id: Uuid,
    pub reason: String,
    pub ttl_seconds: u32,
    pub hardware_verified: bool,
    pub expires_at: String,
    pub revoked: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewBastionSessionSpec {
    pub tenant_id: Uuid,
    pub operator_id: String,
    pub target_node_id: Uuid,
    pub reason: String,
    pub ttl_seconds: u32,
    pub hardware_verified: bool,
    pub expires_at: String,
}

fn row_to_spiffe(row: &Row<'_>) -> Result<SpiffeWorkloadIdentity, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let mtls_int: i64 = row.get(4)?;
    let revoked_int: i64 = row.get(7)?;
    Ok(SpiffeWorkloadIdentity {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        spiffe_id: row.get(2)?,
        trust_domain: row.get(3)?,
        mtls_enforced: mtls_int != 0,
        cert_serial: row.get(5)?,
        expires_at: row.get(6)?,
        revoked: revoked_int != 0,
        created_at: row.get(8)?,
    })
}

fn row_to_hw_policy(row: &Row<'_>) -> Result<HardwareAuthPolicy, rusqlite::Error> {
    let tenant_str: String = row.get(0)?;
    let fido_int: i64 = row.get(1)?;
    let pkcs11_int: i64 = row.get(2)?;
    let aaguids_json: String = row.get(3)?;
    let allowed_aaguids: Vec<String> = serde_json::from_str(&aaguids_json).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(e))
    })?;
    Ok(HardwareAuthPolicy {
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        require_fido2_for_root: fido_int != 0,
        require_pkcs11_hsm: pkcs11_int != 0,
        allowed_aaguids,
        max_session_ttl_seconds: row.get(4)?,
        updated_at: row.get(5)?,
    })
}

fn row_to_bastion(row: &Row<'_>) -> Result<BastionSession, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let node_str: String = row.get(3)?;
    let hw_int: i64 = row.get(6)?;
    let revoked_int: i64 = row.get(8)?;
    Ok(BastionSession {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        operator_id: row.get(2)?,
        target_node_id: Uuid::parse_str(&node_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(e))
        })?,
        reason: row.get(4)?,
        ttl_seconds: row.get(5)?,
        hardware_verified: hw_int != 0,
        expires_at: row.get(7)?,
        revoked: revoked_int != 0,
        created_at: row.get(9)?,
    })
}

impl ControlStore {
    pub fn register_spiffe_identity(
        &self,
        spec: NewSpiffeIdentitySpec,
        now: &str,
    ) -> Result<SpiffeWorkloadIdentity, StoreError> {
        let spiffe_id = spec.spiffe_id.trim();
        let trust_domain = spec.trust_domain.trim();
        let cert_serial = spec.cert_serial.trim();
        if !spiffe_id.starts_with("spiffe://") || trust_domain.is_empty() || cert_serial.is_empty()
        {
            return Err(StoreError::Parse(
                "spiffe_id must start with spiffe:// and trust_domain/cert_serial must be non-empty"
                    .to_string(),
            ));
        }

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO spiffe_identities (
                id, tenant_id, spiffe_id, trust_domain, mtls_enforced, cert_serial, expires_at, revoked, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8)",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                spiffe_id,
                trust_domain,
                if spec.mtls_enforced { 1 } else { 0 },
                cert_serial,
                spec.expires_at,
                now,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, spiffe_id, trust_domain, mtls_enforced, cert_serial, expires_at, revoked, created_at
                 FROM spiffe_identities WHERE id = ?1",
                params![id.to_string()],
                row_to_spiffe,
            )
            .map_err(StoreError::from)
    }

    pub fn list_spiffe_identities(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<SpiffeWorkloadIdentity>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, spiffe_id, trust_domain, mtls_enforced, cert_serial, expires_at, revoked, created_at
             FROM spiffe_identities WHERE tenant_id = ?1 ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_spiffe)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn revoke_spiffe_identity(
        &self,
        tenant_id: Uuid,
        id: Uuid,
    ) -> Result<SpiffeWorkloadIdentity, StoreError> {
        let affected = self.conn.execute(
            "UPDATE spiffe_identities SET revoked = 1 WHERE tenant_id = ?1 AND id = ?2",
            params![tenant_id.to_string(), id.to_string()],
        )?;
        if affected == 0 {
            return Err(StoreError::NotFound(id));
        }
        self.conn
            .query_row(
                "SELECT id, tenant_id, spiffe_id, trust_domain, mtls_enforced, cert_serial, expires_at, revoked, created_at
                 FROM spiffe_identities WHERE id = ?1",
                params![id.to_string()],
                row_to_spiffe,
            )
            .map_err(StoreError::from)
    }

    pub fn upsert_hardware_auth_policy(
        &self,
        tenant_id: Uuid,
        require_fido2_for_root: bool,
        require_pkcs11_hsm: bool,
        allowed_aaguids: Vec<String>,
        max_session_ttl_seconds: u32,
        now: &str,
    ) -> Result<HardwareAuthPolicy, StoreError> {
        if max_session_ttl_seconds == 0 || max_session_ttl_seconds > 86_400 {
            return Err(StoreError::Parse(
                "max_session_ttl_seconds must be between 1 and 86400".to_string(),
            ));
        }
        let aaguids_json = serde_json::to_string(&allowed_aaguids)?;
        self.conn.execute(
            "INSERT INTO hardware_auth_policies (
                tenant_id, require_fido2_for_root, require_pkcs11_hsm, allowed_aaguids_json, max_session_ttl_seconds, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(tenant_id) DO UPDATE SET
                require_fido2_for_root = excluded.require_fido2_for_root,
                require_pkcs11_hsm = excluded.require_pkcs11_hsm,
                allowed_aaguids_json = excluded.allowed_aaguids_json,
                max_session_ttl_seconds = excluded.max_session_ttl_seconds,
                updated_at = excluded.updated_at",
            params![
                tenant_id.to_string(),
                if require_fido2_for_root { 1 } else { 0 },
                if require_pkcs11_hsm { 1 } else { 0 },
                aaguids_json,
                max_session_ttl_seconds,
                now,
            ],
        )?;
        self.get_hardware_auth_policy(tenant_id)?
            .ok_or_else(|| StoreError::NotFound(tenant_id))
    }

    pub fn get_hardware_auth_policy(
        &self,
        tenant_id: Uuid,
    ) -> Result<Option<HardwareAuthPolicy>, StoreError> {
        self.conn
            .query_row(
                "SELECT tenant_id, require_fido2_for_root, require_pkcs11_hsm, allowed_aaguids_json, max_session_ttl_seconds, updated_at
                 FROM hardware_auth_policies WHERE tenant_id = ?1",
                params![tenant_id.to_string()],
                row_to_hw_policy,
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn issue_bastion_session(
        &self,
        spec: NewBastionSessionSpec,
        now: &str,
    ) -> Result<BastionSession, StoreError> {
        if spec.operator_id.trim().is_empty() || spec.reason.trim().is_empty() {
            return Err(StoreError::Parse(
                "operator_id and reason must be non-empty".to_string(),
            ));
        }
        if spec.ttl_seconds == 0 {
            return Err(StoreError::Parse(
                "bastion session ttl_seconds must be >= 1".to_string(),
            ));
        }

        if let Some(policy) = self.get_hardware_auth_policy(spec.tenant_id)? {
            if policy.require_fido2_for_root && !spec.hardware_verified {
                return Err(StoreError::Parse(
                    "hardware FIDO2/YubiKey verification required by tenant policy".to_string(),
                ));
            }
            if spec.ttl_seconds > policy.max_session_ttl_seconds {
                return Err(StoreError::Parse(format!(
                    "requested ttl_seconds ({}) exceeds policy max ({})",
                    spec.ttl_seconds, policy.max_session_ttl_seconds
                )));
            }
        }

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO bastion_sessions (
                id, tenant_id, operator_id, target_node_id, reason, ttl_seconds, hardware_verified, expires_at, revoked, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, ?9)",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                spec.operator_id.trim(),
                spec.target_node_id.to_string(),
                spec.reason.trim(),
                spec.ttl_seconds,
                if spec.hardware_verified { 1 } else { 0 },
                spec.expires_at,
                now,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, operator_id, target_node_id, reason, ttl_seconds, hardware_verified, expires_at, revoked, created_at
                 FROM bastion_sessions WHERE id = ?1",
                params![id.to_string()],
                row_to_bastion,
            )
            .map_err(StoreError::from)
    }

    pub fn list_bastion_sessions(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<BastionSession>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, operator_id, target_node_id, reason, ttl_seconds, hardware_verified, expires_at, revoked, created_at
             FROM bastion_sessions WHERE tenant_id = ?1 ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_bastion)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn revoke_bastion_session(
        &self,
        tenant_id: Uuid,
        id: Uuid,
    ) -> Result<BastionSession, StoreError> {
        let affected = self.conn.execute(
            "UPDATE bastion_sessions SET revoked = 1 WHERE tenant_id = ?1 AND id = ?2",
            params![tenant_id.to_string(), id.to_string()],
        )?;
        if affected == 0 {
            return Err(StoreError::NotFound(id));
        }
        self.conn
            .query_row(
                "SELECT id, tenant_id, operator_id, target_node_id, reason, ttl_seconds, hardware_verified, expires_at, revoked, created_at
                 FROM bastion_sessions WHERE id = ?1",
                params![id.to_string()],
                row_to_bastion,
            )
            .map_err(StoreError::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_trust_spiffe_hardware_policy_and_bastion_ttl_are_enforced() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();
        let node_id = Uuid::new_v4();

        let ident = store
            .register_spiffe_identity(
                NewSpiffeIdentitySpec {
                    tenant_id: tenant_a,
                    spiffe_id: "spiffe://fusionpanel.internal/ns/prod/sa/api".to_string(),
                    trust_domain: "fusionpanel.internal".to_string(),
                    mtls_enforced: true,
                    cert_serial: "ab:cd:ef:01".to_string(),
                    expires_at: "2026-12-18T16:00:00Z".to_string(),
                },
                "2026-12-17T16:00:00Z",
            )
            .unwrap();
        assert!(!ident.revoked);

        // Tenant B cannot revoke Tenant A's SPIFFE identity
        assert!(store.revoke_spiffe_identity(tenant_b, ident.id).is_err());
        let revoked = store.revoke_spiffe_identity(tenant_a, ident.id).unwrap();
        assert!(revoked.revoked);

        // Enable FIDO2 + 900s max TTL policy
        store
            .upsert_hardware_auth_policy(
                tenant_a,
                true,
                true,
                vec!["yubikey-5-fips".to_string()],
                900,
                "2026-12-17T16:01:00Z",
            )
            .unwrap();

        // Unverified bastion session is rejected
        assert!(store
            .issue_bastion_session(
                NewBastionSessionSpec {
                    tenant_id: tenant_a,
                    operator_id: "alice".to_string(),
                    target_node_id: node_id,
                    reason: "emergency-inspect".to_string(),
                    ttl_seconds: 300,
                    hardware_verified: false,
                    expires_at: "2026-12-17T16:06:00Z".to_string(),
                },
                "2026-12-17T16:01:00Z",
            )
            .is_err());

        // TTL exceeding max_session_ttl_seconds is rejected
        assert!(store
            .issue_bastion_session(
                NewBastionSessionSpec {
                    tenant_id: tenant_a,
                    operator_id: "alice".to_string(),
                    target_node_id: node_id,
                    reason: "emergency-inspect".to_string(),
                    ttl_seconds: 1800,
                    hardware_verified: true,
                    expires_at: "2026-12-17T16:31:00Z".to_string(),
                },
                "2026-12-17T16:01:00Z",
            )
            .is_err());

        // Hardware-verified within TTL succeeds and can be revoked
        let session = store
            .issue_bastion_session(
                NewBastionSessionSpec {
                    tenant_id: tenant_a,
                    operator_id: "alice".to_string(),
                    target_node_id: node_id,
                    reason: "emergency-inspect".to_string(),
                    ttl_seconds: 600,
                    hardware_verified: true,
                    expires_at: "2026-12-17T16:11:00Z".to_string(),
                },
                "2026-12-17T16:01:00Z",
            )
            .unwrap();
        assert!(!session.revoked);
        let closed = store.revoke_bastion_session(tenant_a, session.id).unwrap();
        assert!(closed.revoked);
    }
}

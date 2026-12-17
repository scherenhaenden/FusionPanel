#![forbid(unsafe_code)]

use crate::{is_valid_sha256_hex, sha256_hex, ControlStore, StoreError};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewAirgapBundleSpec {
    pub tenant_id: Uuid,
    pub bundle_name: String,
    pub source_cluster: String,
    pub target_cluster: String,
    pub payload_json: String,
    pub signing_key_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AirgapBundle {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub bundle_name: String,
    pub source_cluster: String,
    pub target_cluster: String,
    pub payload_json: String,
    pub payload_sha256: String,
    pub signing_key_id: String,
    pub signature_sha256: String,
    pub imported: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OfflineSyncReceipt {
    pub id: Uuid,
    pub bundle_id: Uuid,
    pub tenant_id: Uuid,
    pub verified_payload_sha256: String,
    pub verified_signature_sha256: String,
    pub status: String,
    pub imported_by_node: String,
    pub imported_at: String,
}

fn compute_bundle_signature(
    tenant_id: Uuid,
    bundle_name: &str,
    source_cluster: &str,
    target_cluster: &str,
    payload_sha256: &str,
    signing_key_id: &str,
) -> String {
    let canonical = format!(
        "airgap-v1:{tenant_id}:{bundle_name}:{source_cluster}:{target_cluster}:{payload_sha256}:{signing_key_id}"
    );
    sha256_hex(canonical.as_bytes())
}

fn row_to_bundle(row: &Row<'_>) -> Result<AirgapBundle, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let imported_int: i64 = row.get(9)?;
    Ok(AirgapBundle {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        bundle_name: row.get(2)?,
        source_cluster: row.get(3)?,
        target_cluster: row.get(4)?,
        payload_json: row.get(5)?,
        payload_sha256: row.get(6)?,
        signing_key_id: row.get(7)?,
        signature_sha256: row.get(8)?,
        imported: imported_int != 0,
        created_at: row.get(10)?,
        updated_at: row.get(11)?,
    })
}

fn row_to_receipt(row: &Row<'_>) -> Result<OfflineSyncReceipt, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let bundle_str: String = row.get(1)?;
    let tenant_str: String = row.get(2)?;
    Ok(OfflineSyncReceipt {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        bundle_id: Uuid::parse_str(&bundle_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
        })?,
        verified_payload_sha256: row.get(3)?,
        verified_signature_sha256: row.get(4)?,
        status: row.get(5)?,
        imported_by_node: row.get(6)?,
        imported_at: row.get(7)?,
    })
}

impl ControlStore {
    pub fn export_airgap_bundle(
        &self,
        spec: NewAirgapBundleSpec,
        now: &str,
    ) -> Result<AirgapBundle, StoreError> {
        let bundle_name = spec.bundle_name.trim().to_ascii_lowercase();
        let source_cluster = spec.source_cluster.trim().to_string();
        let target_cluster = spec.target_cluster.trim().to_string();
        let payload_json = spec.payload_json.trim().to_string();
        let signing_key_id = spec.signing_key_id.trim().to_string();

        if bundle_name.is_empty()
            || source_cluster.is_empty()
            || target_cluster.is_empty()
            || payload_json.is_empty()
            || signing_key_id.is_empty()
            || serde_json::from_str::<serde_json::Value>(&payload_json).is_err()
        {
            return Err(StoreError::Parse(
                "invalid air-gapped sovereign bundle specification".to_string(),
            ));
        }

        let payload_sha256 = sha256_hex(payload_json.as_bytes());
        let signature_sha256 = compute_bundle_signature(
            spec.tenant_id,
            &bundle_name,
            &source_cluster,
            &target_cluster,
            &payload_sha256,
            &signing_key_id,
        );

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO airgap_bundles (
                id, tenant_id, bundle_name, source_cluster, target_cluster, payload_json,
                payload_sha256, signing_key_id, signature_sha256, imported, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, ?10, ?10)",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                bundle_name,
                source_cluster,
                target_cluster,
                payload_json,
                payload_sha256,
                signing_key_id,
                signature_sha256,
                now,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, bundle_name, source_cluster, target_cluster, payload_json,
                        payload_sha256, signing_key_id, signature_sha256, imported, created_at, updated_at
                 FROM airgap_bundles WHERE id = ?1",
                params![id.to_string()],
                row_to_bundle,
            )
            .map_err(StoreError::from)
    }

    pub fn list_airgap_bundles(&self, tenant_id: Uuid) -> Result<Vec<AirgapBundle>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, bundle_name, source_cluster, target_cluster, payload_json,
                    payload_sha256, signing_key_id, signature_sha256, imported, created_at, updated_at
             FROM airgap_bundles WHERE tenant_id = ?1 ORDER BY created_at DESC, bundle_name ASC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_bundle)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn import_airgap_bundle(
        &self,
        tenant_id: Uuid,
        bundle_id: Uuid,
        observed_payload_sha256: &str,
        observed_signature_sha256: &str,
        imported_by_node: &str,
        now: &str,
    ) -> Result<(OfflineSyncReceipt, AirgapBundle), StoreError> {
        let node = imported_by_node.trim();
        let obs_payload = observed_payload_sha256.trim();
        let obs_sig = observed_signature_sha256.trim();
        if node.is_empty() || !is_valid_sha256_hex(obs_payload) || !is_valid_sha256_hex(obs_sig) {
            return Err(StoreError::Parse(
                "invalid offline sync verification parameters".to_string(),
            ));
        }

        let bundle = self
            .conn
            .query_row(
                "SELECT id, tenant_id, bundle_name, source_cluster, target_cluster, payload_json,
                        payload_sha256, signing_key_id, signature_sha256, imported, created_at, updated_at
                 FROM airgap_bundles WHERE tenant_id = ?1 AND id = ?2",
                params![tenant_id.to_string(), bundle_id.to_string()],
                row_to_bundle,
            )
            .optional()?
            .ok_or(StoreError::NotFound(bundle_id))?;

        let expected_payload_sha256 = sha256_hex(bundle.payload_json.as_bytes());
        let expected_signature_sha256 = compute_bundle_signature(
            bundle.tenant_id,
            &bundle.bundle_name,
            &bundle.source_cluster,
            &bundle.target_cluster,
            &expected_payload_sha256,
            &bundle.signing_key_id,
        );

        if obs_payload != expected_payload_sha256
            || obs_sig != expected_signature_sha256
            || bundle.payload_sha256 != expected_payload_sha256
            || bundle.signature_sha256 != expected_signature_sha256
        {
            return Err(StoreError::Parse(
                "tampered or invalid air-gapped bundle digest or signature".to_string(),
            ));
        }

        self.conn.execute(
            "UPDATE airgap_bundles SET imported = 1, updated_at = ?3 WHERE tenant_id = ?1 AND id = ?2",
            params![tenant_id.to_string(), bundle_id.to_string(), now],
        )?;

        let receipt_id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO offline_sync_receipts (
                id, bundle_id, tenant_id, verified_payload_sha256, verified_signature_sha256,
                status, imported_by_node, imported_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, 'applied', ?6, ?7)",
            params![
                receipt_id.to_string(),
                bundle_id.to_string(),
                tenant_id.to_string(),
                expected_payload_sha256,
                expected_signature_sha256,
                node,
                now,
            ],
        )?;

        let receipt = self.conn.query_row(
            "SELECT id, bundle_id, tenant_id, verified_payload_sha256, verified_signature_sha256,
                    status, imported_by_node, imported_at
             FROM offline_sync_receipts WHERE id = ?1",
            params![receipt_id.to_string()],
            row_to_receipt,
        )?;
        let updated_bundle = self.conn.query_row(
            "SELECT id, tenant_id, bundle_name, source_cluster, target_cluster, payload_json,
                    payload_sha256, signing_key_id, signature_sha256, imported, created_at, updated_at
             FROM airgap_bundles WHERE id = ?1",
            params![bundle_id.to_string()],
            row_to_bundle,
        )?;
        Ok((receipt, updated_bundle))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn airgap_bundle_seals_with_sha256_and_imports_offline() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant = Uuid::new_v4();

        let bundle = store
            .export_airgap_bundle(
                NewAirgapBundleSpec {
                    tenant_id: tenant,
                    bundle_name: "Sovereign-Core-v3".to_string(),
                    source_cluster: "hub-eu-central-1".to_string(),
                    target_cluster: "airgap-bunker-01".to_string(),
                    payload_json: r#"{"sites":["gov.example.net"],"revision":"v3.1.0"}"#
                        .to_string(),
                    signing_key_id: "hsm-key-2026-01".to_string(),
                },
                "2026-12-17T18:00:00Z",
            )
            .unwrap();

        assert_eq!(bundle.bundle_name, "sovereign-core-v3");
        assert!(is_valid_sha256_hex(&bundle.payload_sha256));
        assert!(is_valid_sha256_hex(&bundle.signature_sha256));
        assert!(!bundle.imported);

        let (receipt, updated) = store
            .import_airgap_bundle(
                tenant,
                bundle.id,
                &bundle.payload_sha256,
                &bundle.signature_sha256,
                "airgap-node-01",
                "2026-12-17T18:05:00Z",
            )
            .unwrap();

        assert_eq!(receipt.status, "applied");
        assert_eq!(receipt.verified_payload_sha256, bundle.payload_sha256);
        assert_eq!(receipt.verified_signature_sha256, bundle.signature_sha256);
        assert!(updated.imported);
    }

    #[test]
    fn airgap_bundle_rejects_tampered_digest_or_payload() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant = Uuid::new_v4();

        let bundle = store
            .export_airgap_bundle(
                NewAirgapBundleSpec {
                    tenant_id: tenant,
                    bundle_name: "tamper-test".to_string(),
                    source_cluster: "hub-01".to_string(),
                    target_cluster: "bunker-02".to_string(),
                    payload_json: r#"{"policies":["strict"]}"#.to_string(),
                    signing_key_id: "hsm-key-02".to_string(),
                },
                "2026-12-17T18:10:00Z",
            )
            .unwrap();

        // Wrong signature is rejected
        let bad_sig = "f".repeat(64);
        assert!(store
            .import_airgap_bundle(
                tenant,
                bundle.id,
                &bundle.payload_sha256,
                &bad_sig,
                "bunker-node-02",
                "2026-12-17T18:11:00Z",
            )
            .is_err());

        // Tampered payload in storage is rejected even with original digests
        store
            .conn
            .execute(
                "UPDATE airgap_bundles SET payload_json = ?2 WHERE id = ?1",
                params![bundle.id.to_string(), r#"{"policies":["permissive"]}"#],
            )
            .unwrap();

        assert!(store
            .import_airgap_bundle(
                tenant,
                bundle.id,
                &bundle.payload_sha256,
                &bundle.signature_sha256,
                "bunker-node-02",
                "2026-12-17T18:12:00Z",
            )
            .is_err());
    }

    #[test]
    fn airgap_bundle_enforces_tenant_isolation() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();

        let bundle = store
            .export_airgap_bundle(
                NewAirgapBundleSpec {
                    tenant_id: tenant_a,
                    bundle_name: "tenant-a-bundle".to_string(),
                    source_cluster: "hub-a".to_string(),
                    target_cluster: "bunker-a".to_string(),
                    payload_json: r#"{"tenant":"a"}"#.to_string(),
                    signing_key_id: "hsm-a".to_string(),
                },
                "2026-12-17T18:15:00Z",
            )
            .unwrap();

        assert_eq!(store.list_airgap_bundles(tenant_a).unwrap().len(), 1);
        assert!(store.list_airgap_bundles(tenant_b).unwrap().is_empty());

        let err = store
            .import_airgap_bundle(
                tenant_b,
                bundle.id,
                &bundle.payload_sha256,
                &bundle.signature_sha256,
                "bunker-b-node",
                "2026-12-17T18:16:00Z",
            )
            .unwrap_err();
        assert!(matches!(err, StoreError::NotFound(_)));
    }
}

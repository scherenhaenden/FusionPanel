#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewOciRepositorySpec {
    pub tenant_id: Uuid,
    pub name: String,
    pub pull_through_upstream: Option<String>,
    pub require_cosign: bool,
    pub block_critical_cves: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OciRepository {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub pull_through_upstream: Option<String>,
    pub require_cosign: bool,
    pub block_critical_cves: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewOciArtifactSpec {
    pub tenant_id: Uuid,
    pub repository_id: Uuid,
    pub tag: String,
    pub digest_sha256: String,
    pub cosign_signed: bool,
    pub cosign_key_id: Option<String>,
    pub critical_cves: u32,
    pub high_cves: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OciArtifactManifest {
    pub id: Uuid,
    pub repository_id: Uuid,
    pub tenant_id: Uuid,
    pub tag: String,
    pub digest_sha256: String,
    pub cosign_signed: bool,
    pub cosign_key_id: Option<String>,
    pub critical_cves: u32,
    pub high_cves: u32,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OciAdmissionDecision {
    pub allowed: bool,
    pub reason: String,
    pub cosign_verified: bool,
    pub critical_cves: u32,
}

fn row_to_repo(row: &Row<'_>) -> Result<OciRepository, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let cosign_int: i64 = row.get(4)?;
    let block_int: i64 = row.get(5)?;
    Ok(OciRepository {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        name: row.get(2)?,
        pull_through_upstream: row.get(3)?,
        require_cosign: cosign_int != 0,
        block_critical_cves: block_int != 0,
        created_at: row.get(6)?,
        updated_at: row.get(7)?,
    })
}

fn row_to_artifact(row: &Row<'_>) -> Result<OciArtifactManifest, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let repo_str: String = row.get(1)?;
    let tenant_str: String = row.get(2)?;
    let signed_int: i64 = row.get(5)?;
    Ok(OciArtifactManifest {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        repository_id: Uuid::parse_str(&repo_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tag: row.get(3)?,
        digest_sha256: row.get(4)?,
        cosign_signed: signed_int != 0,
        cosign_key_id: row.get(6)?,
        critical_cves: row.get(7)?,
        high_cves: row.get(8)?,
        created_at: row.get(9)?,
    })
}

impl ControlStore {
    pub fn create_oci_repository(
        &self,
        spec: NewOciRepositorySpec,
        now: &str,
    ) -> Result<OciRepository, StoreError> {
        let name = spec.name.trim().to_ascii_lowercase();
        if name.is_empty() {
            return Err(StoreError::Parse(
                "repository name must not be empty".to_string(),
            ));
        }
        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO oci_repositories (
                id, tenant_id, name, pull_through_upstream, require_cosign, block_critical_cves, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                name,
                spec.pull_through_upstream
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty()),
                if spec.require_cosign { 1 } else { 0 },
                if spec.block_critical_cves { 1 } else { 0 },
                now,
            ],
        )?;
        self.conn
            .query_row(
                "SELECT id, tenant_id, name, pull_through_upstream, require_cosign, block_critical_cves, created_at, updated_at
                 FROM oci_repositories WHERE id = ?1",
                params![id.to_string()],
                row_to_repo,
            )
            .map_err(StoreError::from)
    }

    pub fn list_oci_repositories(&self, tenant_id: Uuid) -> Result<Vec<OciRepository>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, name, pull_through_upstream, require_cosign, block_critical_cves, created_at, updated_at
             FROM oci_repositories WHERE tenant_id = ?1 ORDER BY name ASC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_repo)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn push_and_sign_oci_artifact(
        &self,
        spec: NewOciArtifactSpec,
        now: &str,
    ) -> Result<OciArtifactManifest, StoreError> {
        let exists: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM oci_repositories WHERE tenant_id = ?1 AND id = ?2",
                params![spec.tenant_id.to_string(), spec.repository_id.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Err(StoreError::NotFound(spec.repository_id));
        }

        let tag = spec.tag.trim();
        let digest = spec.digest_sha256.trim().to_ascii_lowercase();
        let hex_part = digest.strip_prefix("sha256:").unwrap_or(&digest);
        if tag.is_empty() || !crate::is_valid_sha256_hex(hex_part) {
            return Err(StoreError::Parse(
                "invalid OCI tag or sha256 digest".to_string(),
            ));
        }
        let canonical_digest = format!("sha256:{hex_part}");

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO oci_artifact_manifests (
                id, repository_id, tenant_id, tag, digest_sha256, cosign_signed, cosign_key_id, critical_cves, high_cves, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                id.to_string(),
                spec.repository_id.to_string(),
                spec.tenant_id.to_string(),
                tag,
                canonical_digest,
                if spec.cosign_signed { 1 } else { 0 },
                spec.cosign_key_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty()),
                spec.critical_cves,
                spec.high_cves,
                now,
            ],
        )?;
        self.conn
            .query_row(
                "SELECT id, repository_id, tenant_id, tag, digest_sha256, cosign_signed, cosign_key_id, critical_cves, high_cves, created_at
                 FROM oci_artifact_manifests WHERE id = ?1",
                params![id.to_string()],
                row_to_artifact,
            )
            .map_err(StoreError::from)
    }

    pub fn evaluate_oci_admission(
        &self,
        tenant_id: Uuid,
        repository_id: Uuid,
        digest_sha256: &str,
    ) -> Result<OciAdmissionDecision, StoreError> {
        let repo = self
            .conn
            .query_row(
                "SELECT id, tenant_id, name, pull_through_upstream, require_cosign, block_critical_cves, created_at, updated_at
                 FROM oci_repositories WHERE tenant_id = ?1 AND id = ?2",
                params![tenant_id.to_string(), repository_id.to_string()],
                row_to_repo,
            )
            .optional()?
            .ok_or(StoreError::NotFound(repository_id))?;

        let raw = digest_sha256.trim().to_ascii_lowercase();
        let canonical = if raw.starts_with("sha256:") {
            raw
        } else {
            format!("sha256:{raw}")
        };

        let artifact = self
            .conn
            .query_row(
                "SELECT id, repository_id, tenant_id, tag, digest_sha256, cosign_signed, cosign_key_id, critical_cves, high_cves, created_at
                 FROM oci_artifact_manifests
                 WHERE tenant_id = ?1 AND repository_id = ?2 AND digest_sha256 = ?3
                 ORDER BY created_at DESC LIMIT 1",
                params![tenant_id.to_string(), repository_id.to_string(), canonical],
                row_to_artifact,
            )
            .optional()?
            .ok_or(StoreError::NotFound(repository_id))?;

        if repo.require_cosign && !artifact.cosign_signed {
            return Ok(OciAdmissionDecision {
                allowed: false,
                reason: "cosign_signature_required".to_string(),
                cosign_verified: false,
                critical_cves: artifact.critical_cves,
            });
        }
        if repo.block_critical_cves && artifact.critical_cves > 0 {
            return Ok(OciAdmissionDecision {
                allowed: false,
                reason: "critical_cves_blocked".to_string(),
                cosign_verified: artifact.cosign_signed,
                critical_cves: artifact.critical_cves,
            });
        }

        Ok(OciAdmissionDecision {
            allowed: true,
            reason: "admitted".to_string(),
            cosign_verified: artifact.cosign_signed,
            critical_cves: artifact.critical_cves,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oci_registry_enforces_cosign_and_cve_admission_policy() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();

        let repo = store
            .create_oci_repository(
                NewOciRepositorySpec {
                    tenant_id: tenant_a,
                    name: "apps/api-server".to_string(),
                    pull_through_upstream: Some("ghcr.io".to_string()),
                    require_cosign: true,
                    block_critical_cves: true,
                },
                "2026-12-17T16:00:00Z",
            )
            .unwrap();

        let unsigned_digest = format!("sha256:{}", "1".repeat(64));
        store
            .push_and_sign_oci_artifact(
                NewOciArtifactSpec {
                    tenant_id: tenant_a,
                    repository_id: repo.id,
                    tag: "v1.0.0-unsigned".to_string(),
                    digest_sha256: unsigned_digest.clone(),
                    cosign_signed: false,
                    cosign_key_id: None,
                    critical_cves: 0,
                    high_cves: 0,
                },
                "2026-12-17T16:01:00Z",
            )
            .unwrap();
        let d1 = store
            .evaluate_oci_admission(tenant_a, repo.id, &unsigned_digest)
            .unwrap();
        assert!(!d1.allowed);
        assert_eq!(d1.reason, "cosign_signature_required");

        let clean_digest = format!("sha256:{}", "2".repeat(64));
        store
            .push_and_sign_oci_artifact(
                NewOciArtifactSpec {
                    tenant_id: tenant_a,
                    repository_id: repo.id,
                    tag: "v1.0.1-signed".to_string(),
                    digest_sha256: clean_digest.clone(),
                    cosign_signed: true,
                    cosign_key_id: Some("cosign-kms-1".to_string()),
                    critical_cves: 0,
                    high_cves: 1,
                },
                "2026-12-17T16:02:00Z",
            )
            .unwrap();
        let d2 = store
            .evaluate_oci_admission(tenant_a, repo.id, &clean_digest)
            .unwrap();
        assert!(d2.allowed);
        assert!(d2.cosign_verified);
    }
}

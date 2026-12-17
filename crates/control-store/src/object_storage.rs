#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ObjectDriver {
    Minio,
    CephRgw,
}

impl ObjectDriver {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Minio => "minio",
            Self::CephRgw => "ceph_rgw",
        }
    }

    pub fn parse(value: &str) -> Result<Self, StoreError> {
        match value {
            "minio" => Ok(Self::Minio),
            "ceph_rgw" => Ok(Self::CephRgw),
            other => Err(StoreError::Parse(format!(
                "unknown object storage driver '{other}'"
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ObjectKeyPermission {
    ReadOnly,
    ReadWrite,
}

impl ObjectKeyPermission {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReadOnly => "read_only",
            Self::ReadWrite => "read_write",
        }
    }

    pub fn parse(value: &str) -> Result<Self, StoreError> {
        match value {
            "read_only" => Ok(Self::ReadOnly),
            "read_write" => Ok(Self::ReadWrite),
            other => Err(StoreError::Parse(format!(
                "unknown object key permission '{other}'"
            ))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewObjectBucketSpec {
    pub tenant_id: Uuid,
    pub name: String,
    pub driver: ObjectDriver,
    pub region: String,
    pub worm_retention_days: u32,
    pub lifecycle_expire_days: Option<u32>,
    pub replication_target_region: Option<String>,
    pub versioning_enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ObjectBucket {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub driver: ObjectDriver,
    pub region: String,
    pub worm_retention_days: u32,
    pub lifecycle_expire_days: Option<u32>,
    pub replication_target_region: Option<String>,
    pub versioning_enabled: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ObjectBucketKey {
    pub id: Uuid,
    pub bucket_id: Uuid,
    pub tenant_id: Uuid,
    pub label: String,
    pub access_key: String,
    pub permission: ObjectKeyPermission,
    pub revoked: bool,
    pub created_at: String,
}

fn is_valid_bucket_name(name: &str) -> bool {
    (3..=63).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !name.starts_with('-')
        && !name.ends_with('-')
}

fn row_to_bucket(row: &Row<'_>) -> Result<ObjectBucket, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let driver_str: String = row.get(3)?;
    let versioning_int: i64 = row.get(8)?;
    Ok(ObjectBucket {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        name: row.get(2)?,
        driver: ObjectDriver::parse(&driver_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(e))
        })?,
        region: row.get(4)?,
        worm_retention_days: row.get(5)?,
        lifecycle_expire_days: row.get(6)?,
        replication_target_region: row.get(7)?,
        versioning_enabled: versioning_int != 0,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
    })
}

fn row_to_key(row: &Row<'_>) -> Result<ObjectBucketKey, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let bucket_str: String = row.get(1)?;
    let tenant_str: String = row.get(2)?;
    let perm_str: String = row.get(5)?;
    let revoked_int: i64 = row.get(6)?;
    Ok(ObjectBucketKey {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        bucket_id: Uuid::parse_str(&bucket_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
        })?,
        label: row.get(3)?,
        access_key: row.get(4)?,
        permission: ObjectKeyPermission::parse(&perm_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(5, rusqlite::types::Type::Text, Box::new(e))
        })?,
        revoked: revoked_int != 0,
        created_at: row.get(7)?,
    })
}

impl ControlStore {
    pub fn create_object_bucket(
        &self,
        spec: NewObjectBucketSpec,
        now: &str,
    ) -> Result<ObjectBucket, StoreError> {
        let name = spec.name.trim().to_ascii_lowercase();
        if !is_valid_bucket_name(&name) {
            return Err(StoreError::Parse(
                "bucket name must be 3-63 lowercase alphanumeric/hyphen characters".to_string(),
            ));
        }
        if spec.region.trim().is_empty() {
            return Err(StoreError::Parse("region must not be empty".to_string()));
        }
        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO object_buckets (
                id, tenant_id, name, driver, region, worm_retention_days, lifecycle_expire_days,
                replication_target_region, versioning_enabled, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                name,
                spec.driver.as_str(),
                spec.region.trim(),
                spec.worm_retention_days,
                spec.lifecycle_expire_days,
                spec.replication_target_region
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty()),
                if spec.versioning_enabled { 1 } else { 0 },
                now,
            ],
        )?;
        self.conn
            .query_row(
                "SELECT id, tenant_id, name, driver, region, worm_retention_days, lifecycle_expire_days,
                        replication_target_region, versioning_enabled, created_at, updated_at
                 FROM object_buckets WHERE id = ?1",
                params![id.to_string()],
                row_to_bucket,
            )
            .map_err(StoreError::from)
    }

    pub fn list_object_buckets(&self, tenant_id: Uuid) -> Result<Vec<ObjectBucket>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, name, driver, region, worm_retention_days, lifecycle_expire_days,
                    replication_target_region, versioning_enabled, created_at, updated_at
             FROM object_buckets WHERE tenant_id = ?1 ORDER BY name ASC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_bucket)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn update_object_bucket_lifecycle(
        &self,
        tenant_id: Uuid,
        bucket_id: Uuid,
        worm_retention_days: u32,
        lifecycle_expire_days: Option<u32>,
        replication_target_region: Option<String>,
        now: &str,
    ) -> Result<ObjectBucket, StoreError> {
        let current: Option<u32> = self
            .conn
            .query_row(
                "SELECT worm_retention_days FROM object_buckets WHERE tenant_id = ?1 AND id = ?2",
                params![tenant_id.to_string(), bucket_id.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        let Some(existing_worm) = current else {
            return Err(StoreError::NotFound(bucket_id));
        };
        if worm_retention_days < existing_worm {
            return Err(StoreError::Parse(format!(
                "WORM retention ({existing_worm}d) cannot be shortened to {worm_retention_days}d"
            )));
        }

        self.conn.execute(
            "UPDATE object_buckets
             SET worm_retention_days = ?3,
                 lifecycle_expire_days = ?4,
                 replication_target_region = ?5,
                 updated_at = ?6
             WHERE tenant_id = ?1 AND id = ?2",
            params![
                tenant_id.to_string(),
                bucket_id.to_string(),
                worm_retention_days,
                lifecycle_expire_days,
                replication_target_region
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty()),
                now,
            ],
        )?;
        self.conn
            .query_row(
                "SELECT id, tenant_id, name, driver, region, worm_retention_days, lifecycle_expire_days,
                        replication_target_region, versioning_enabled, created_at, updated_at
                 FROM object_buckets WHERE id = ?1",
                params![bucket_id.to_string()],
                row_to_bucket,
            )
            .map_err(StoreError::from)
    }

    pub fn issue_object_bucket_key(
        &self,
        tenant_id: Uuid,
        bucket_id: Uuid,
        label: &str,
        permission: ObjectKeyPermission,
        now: &str,
    ) -> Result<(ObjectBucketKey, String), StoreError> {
        let exists: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM object_buckets WHERE tenant_id = ?1 AND id = ?2",
                params![tenant_id.to_string(), bucket_id.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Err(StoreError::NotFound(bucket_id));
        }
        if label.trim().is_empty() {
            return Err(StoreError::Parse("key label must not be empty".to_string()));
        }

        let id = Uuid::new_v4();
        let access_key = format!("FP{}", Uuid::new_v4().simple());
        let plaintext_secret =
            format!("fps_{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        let secret_hash = crate::sha256_hex(plaintext_secret.as_bytes());

        self.conn.execute(
            "INSERT INTO object_bucket_keys (
                id, bucket_id, tenant_id, label, access_key, secret_hash, permission, revoked, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8)",
            params![
                id.to_string(),
                bucket_id.to_string(),
                tenant_id.to_string(),
                label.trim(),
                access_key,
                secret_hash,
                permission.as_str(),
                now,
            ],
        )?;

        let key = self.conn.query_row(
            "SELECT id, bucket_id, tenant_id, label, access_key, permission, revoked, created_at
             FROM object_bucket_keys WHERE id = ?1",
            params![id.to_string()],
            row_to_key,
        )?;
        Ok((key, plaintext_secret))
    }

    pub fn list_object_bucket_keys(
        &self,
        tenant_id: Uuid,
        bucket_id: Uuid,
    ) -> Result<Vec<ObjectBucketKey>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, bucket_id, tenant_id, label, access_key, permission, revoked, created_at
             FROM object_bucket_keys
             WHERE tenant_id = ?1 AND bucket_id = ?2
             ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map(
            params![tenant_id.to_string(), bucket_id.to_string()],
            row_to_key,
        )?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn revoke_object_bucket_key(
        &self,
        tenant_id: Uuid,
        key_id: Uuid,
    ) -> Result<ObjectBucketKey, StoreError> {
        let affected = self.conn.execute(
            "UPDATE object_bucket_keys SET revoked = 1 WHERE tenant_id = ?1 AND id = ?2",
            params![tenant_id.to_string(), key_id.to_string()],
        )?;
        if affected == 0 {
            return Err(StoreError::NotFound(key_id));
        }
        self.conn
            .query_row(
                "SELECT id, bucket_id, tenant_id, label, access_key, permission, revoked, created_at
                 FROM object_bucket_keys WHERE id = ?1",
                params![key_id.to_string()],
                row_to_key,
            )
            .map_err(StoreError::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn object_buckets_enforce_worm_retention_and_redact_keys() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();

        let bucket = store
            .create_object_bucket(
                NewObjectBucketSpec {
                    tenant_id: tenant_a,
                    name: "tenant-backups-eu".to_string(),
                    driver: ObjectDriver::Minio,
                    region: "eu-central-1".to_string(),
                    worm_retention_days: 30,
                    lifecycle_expire_days: Some(365),
                    replication_target_region: Some("eu-west-1".to_string()),
                    versioning_enabled: true,
                },
                "2026-12-17T16:00:00Z",
            )
            .unwrap();
        assert_eq!(bucket.worm_retention_days, 30);

        // Shortening WORM retention is rejected
        assert!(store
            .update_object_bucket_lifecycle(
                tenant_a,
                bucket.id,
                7,
                Some(365),
                None,
                "2026-12-17T16:01:00Z",
            )
            .is_err());

        // Extending WORM retention succeeds
        let updated = store
            .update_object_bucket_lifecycle(
                tenant_a,
                bucket.id,
                90,
                Some(365),
                Some("us-east-1".to_string()),
                "2026-12-17T16:02:00Z",
            )
            .unwrap();
        assert_eq!(updated.worm_retention_days, 90);

        // Issue key and verify tenant isolation + revocation
        let (key, secret) = store
            .issue_object_bucket_key(
                tenant_a,
                bucket.id,
                "backup-writer",
                ObjectKeyPermission::ReadWrite,
                "2026-12-17T16:03:00Z",
            )
            .unwrap();
        assert!(secret.starts_with("fps_"));
        assert!(store
            .issue_object_bucket_key(
                tenant_b,
                bucket.id,
                "intruder",
                ObjectKeyPermission::ReadOnly,
                "2026-12-17T16:03:00Z",
            )
            .is_err());

        let revoked = store.revoke_object_bucket_key(tenant_a, key.id).unwrap();
        assert!(revoked.revoked);
    }
}

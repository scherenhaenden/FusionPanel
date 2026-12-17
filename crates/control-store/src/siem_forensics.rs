#![forbid(unsafe_code)]

use crate::{sha256_hex, ControlStore, StoreError};
use rusqlite::{params, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SiemPlatform {
    Splunk,
    Elastic,
    Sentinel,
}

impl SiemPlatform {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Splunk => "splunk",
            Self::Elastic => "elastic",
            Self::Sentinel => "sentinel",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, StoreError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "splunk" => Ok(Self::Splunk),
            "elastic" => Ok(Self::Elastic),
            "sentinel" => Ok(Self::Sentinel),
            other => Err(StoreError::Parse(format!(
                "unsupported SIEM platform: {other}"
            ))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewSiemConnectorSpec {
    pub tenant_id: Uuid,
    pub name: String,
    pub platform: SiemPlatform,
    pub endpoint_url: String,
    pub ocsf_version: String,
    pub auth_token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SiemConnector {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub platform: SiemPlatform,
    pub endpoint_url: String,
    pub ocsf_version: String,
    pub token_sha256: String,
    pub token_redacted: String,
    pub enabled: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewForensicsSnapshotSpec {
    pub tenant_id: Uuid,
    pub workload_id: String,
    pub incident_ref: String,
    pub memory_payload: Vec<u8>,
    pub disk_payload: Vec<u8>,
    pub legal_hold_until: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ForensicsSnapshot {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub workload_id: String,
    pub incident_ref: String,
    pub memory_sha256: String,
    pub disk_sha256: String,
    pub bundle_sha256: String,
    pub memory_bytes: u64,
    pub disk_bytes: u64,
    pub immutable_locked: bool,
    pub legal_hold_until: String,
    pub locked_at: String,
}

fn redact_token(token: &str) -> String {
    let trimmed = token.trim();
    if trimmed.len() >= 8 {
        format!("***{}", &trimmed[trimmed.len() - 4..])
    } else {
        "***".to_string()
    }
}

fn row_to_connector(row: &Row<'_>) -> Result<SiemConnector, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let platform_str: String = row.get(3)?;
    let enabled_int: i64 = row.get(8)?;
    Ok(SiemConnector {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        name: row.get(2)?,
        platform: SiemPlatform::parse(&platform_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(e))
        })?,
        endpoint_url: row.get(4)?,
        ocsf_version: row.get(5)?,
        token_sha256: row.get(6)?,
        token_redacted: row.get(7)?,
        enabled: enabled_int != 0,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
    })
}

fn row_to_snapshot(row: &Row<'_>) -> Result<ForensicsSnapshot, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let locked_int: i64 = row.get(9)?;
    Ok(ForensicsSnapshot {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        workload_id: row.get(2)?,
        incident_ref: row.get(3)?,
        memory_sha256: row.get(4)?,
        disk_sha256: row.get(5)?,
        bundle_sha256: row.get(6)?,
        memory_bytes: row.get(7)?,
        disk_bytes: row.get(8)?,
        immutable_locked: locked_int != 0,
        legal_hold_until: row.get(10)?,
        locked_at: row.get(11)?,
    })
}

impl ControlStore {
    pub fn configure_siem_connector(
        &self,
        spec: NewSiemConnectorSpec,
        now: &str,
    ) -> Result<SiemConnector, StoreError> {
        let name = spec.name.trim().to_ascii_lowercase();
        let endpoint_url = spec.endpoint_url.trim();
        let ocsf_version = spec.ocsf_version.trim();
        let auth_token = spec.auth_token.trim();

        if name.is_empty()
            || (!endpoint_url.starts_with("https://") && !endpoint_url.starts_with("http://"))
            || ocsf_version.is_empty()
            || auth_token.is_empty()
        {
            return Err(StoreError::Parse(
                "invalid SIEM connector specification".to_string(),
            ));
        }

        let id = Uuid::new_v4();
        let token_sha256 = sha256_hex(auth_token.as_bytes());
        let token_redacted = redact_token(auth_token);

        self.conn.execute(
            "INSERT INTO siem_connectors (
                id, tenant_id, name, platform, endpoint_url, ocsf_version,
                token_sha256, token_redacted, enabled, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 1, ?9, ?9)",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                name,
                spec.platform.as_str(),
                endpoint_url,
                ocsf_version,
                token_sha256,
                token_redacted,
                now,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, name, platform, endpoint_url, ocsf_version,
                        token_sha256, token_redacted, enabled, created_at, updated_at
                 FROM siem_connectors WHERE id = ?1",
                params![id.to_string()],
                row_to_connector,
            )
            .map_err(StoreError::from)
    }

    pub fn list_siem_connectors(&self, tenant_id: Uuid) -> Result<Vec<SiemConnector>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, name, platform, endpoint_url, ocsf_version,
                    token_sha256, token_redacted, enabled, created_at, updated_at
             FROM siem_connectors WHERE tenant_id = ?1 ORDER BY name ASC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_connector)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn lock_forensics_snapshot(
        &self,
        spec: NewForensicsSnapshotSpec,
        now: &str,
    ) -> Result<ForensicsSnapshot, StoreError> {
        let workload_id = spec.workload_id.trim();
        let incident_ref = spec.incident_ref.trim();
        let legal_hold_until = spec.legal_hold_until.trim();

        if workload_id.is_empty()
            || incident_ref.is_empty()
            || legal_hold_until.is_empty()
            || spec.memory_payload.is_empty()
            || spec.disk_payload.is_empty()
        {
            return Err(StoreError::Parse(
                "invalid forensics snapshot specification".to_string(),
            ));
        }

        let id = Uuid::new_v4();
        let memory_sha256 = sha256_hex(&spec.memory_payload);
        let disk_sha256 = sha256_hex(&spec.disk_payload);
        let bundle_sha256 = sha256_hex(format!("{memory_sha256}:{disk_sha256}").as_bytes());
        let memory_bytes = spec.memory_payload.len() as u64;
        let disk_bytes = spec.disk_payload.len() as u64;

        self.conn.execute(
            "INSERT INTO forensics_snapshots (
                id, tenant_id, workload_id, incident_ref, memory_sha256, disk_sha256,
                bundle_sha256, memory_bytes, disk_bytes, immutable_locked,
                legal_hold_until, locked_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 1, ?10, ?11)",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                workload_id,
                incident_ref,
                memory_sha256,
                disk_sha256,
                bundle_sha256,
                memory_bytes,
                disk_bytes,
                legal_hold_until,
                now,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, workload_id, incident_ref, memory_sha256, disk_sha256,
                        bundle_sha256, memory_bytes, disk_bytes, immutable_locked,
                        legal_hold_until, locked_at
                 FROM forensics_snapshots WHERE id = ?1",
                params![id.to_string()],
                row_to_snapshot,
            )
            .map_err(StoreError::from)
    }

    pub fn list_forensics_snapshots(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<ForensicsSnapshot>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, workload_id, incident_ref, memory_sha256, disk_sha256,
                    bundle_sha256, memory_bytes, disk_bytes, immutable_locked,
                    legal_hold_until, locked_at
             FROM forensics_snapshots WHERE tenant_id = ?1 ORDER BY locked_at DESC, id ASC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_snapshot)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ocsf_connector_creation_redacts_token_with_sha256() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_id = Uuid::new_v4();
        let secret = "splunk-hec-super-secret-token-9f8e";

        let connector = store
            .configure_siem_connector(
                NewSiemConnectorSpec {
                    tenant_id,
                    name: "Prod-Splunk-OCSF".to_string(),
                    platform: SiemPlatform::Splunk,
                    endpoint_url: "https://siem.example.net:8088/services/collector".to_string(),
                    ocsf_version: "1.1.0".to_string(),
                    auth_token: secret.to_string(),
                },
                "2026-12-17T17:00:00Z",
            )
            .unwrap();

        assert_eq!(connector.name, "prod-splunk-ocsf");
        assert_eq!(connector.platform, SiemPlatform::Splunk);
        assert_eq!(connector.ocsf_version, "1.1.0");
        assert_eq!(connector.token_sha256, sha256_hex(secret.as_bytes()));
        assert_eq!(connector.token_sha256.len(), 64);
        assert_eq!(connector.token_redacted, "***9f8e");
        assert!(!connector.token_redacted.contains("super-secret"));
        assert!(connector.enabled);

        let listed = store.list_siem_connectors(tenant_id).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, connector.id);
    }

    #[test]
    fn immutable_forensics_locker_computes_memory_and_disk_sha256() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_id = Uuid::new_v4();
        let mem = b"ELF-core-memory-dump-segment-001".to_vec();
        let disk = b"qcow2-immutable-disk-image-layer".to_vec();

        let snap = store
            .lock_forensics_snapshot(
                NewForensicsSnapshotSpec {
                    tenant_id,
                    workload_id: "wl-edge-07".to_string(),
                    incident_ref: "INC-2026-6801".to_string(),
                    memory_payload: mem.clone(),
                    disk_payload: disk.clone(),
                    legal_hold_until: "2027-12-31T23:59:59Z".to_string(),
                },
                "2026-12-17T17:05:00Z",
            )
            .unwrap();

        assert!(snap.immutable_locked);
        assert_eq!(snap.memory_sha256, sha256_hex(&mem));
        assert_eq!(snap.disk_sha256, sha256_hex(&disk));
        assert_eq!(
            snap.bundle_sha256,
            sha256_hex(format!("{}:{}", snap.memory_sha256, snap.disk_sha256).as_bytes())
        );
        assert_eq!(snap.memory_bytes, mem.len() as u64);
        assert_eq!(snap.disk_bytes, disk.len() as u64);

        // Immutable locker rejects overwriting an existing (tenant_id, workload_id, incident_ref)
        let dup = store.lock_forensics_snapshot(
            NewForensicsSnapshotSpec {
                tenant_id,
                workload_id: "wl-edge-07".to_string(),
                incident_ref: "INC-2026-6801".to_string(),
                memory_payload: b"tampered".to_vec(),
                disk_payload: b"tampered".to_vec(),
                legal_hold_until: "2027-12-31T23:59:59Z".to_string(),
            },
            "2026-12-17T17:06:00Z",
        );
        assert!(dup.is_err());
    }

    #[test]
    fn siem_and_forensics_enforce_tenant_isolation() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();

        store
            .configure_siem_connector(
                NewSiemConnectorSpec {
                    tenant_id: tenant_a,
                    name: "elastic-soc".to_string(),
                    platform: SiemPlatform::Elastic,
                    endpoint_url: "https://elastic.example.net:9200/_bulk".to_string(),
                    ocsf_version: "1.1.0".to_string(),
                    auth_token: "elastic-api-key-12345678".to_string(),
                },
                "2026-12-17T17:10:00Z",
            )
            .unwrap();

        store
            .lock_forensics_snapshot(
                NewForensicsSnapshotSpec {
                    tenant_id: tenant_a,
                    workload_id: "wl-db-01".to_string(),
                    incident_ref: "INC-2026-6802".to_string(),
                    memory_payload: b"mem-bytes".to_vec(),
                    disk_payload: b"disk-bytes".to_vec(),
                    legal_hold_until: "2027-06-01T00:00:00Z".to_string(),
                },
                "2026-12-17T17:11:00Z",
            )
            .unwrap();

        assert_eq!(store.list_siem_connectors(tenant_a).unwrap().len(), 1);
        assert_eq!(store.list_forensics_snapshots(tenant_a).unwrap().len(), 1);

        assert!(store.list_siem_connectors(tenant_b).unwrap().is_empty());
        assert!(store.list_forensics_snapshots(tenant_b).unwrap().is_empty());
    }
}

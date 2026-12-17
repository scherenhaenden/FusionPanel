#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum OsProvisionFormat {
    CloudInit,
    Ignition,
}

impl OsProvisionFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CloudInit => "cloud_init",
            Self::Ignition => "ignition",
        }
    }

    pub fn parse(value: &str) -> Result<Self, StoreError> {
        match value {
            "cloud_init" => Ok(Self::CloudInit),
            "ignition" => Ok(Self::Ignition),
            other => Err(StoreError::Parse(format!(
                "unknown os provision format '{other}'"
            ))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewImmutableOsProfileSpec {
    pub tenant_id: Uuid,
    pub name: String,
    pub image_uri: String,
    pub sha256: String,
    pub provision_format: OsProvisionFormat,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ImmutableOsProfile {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub image_uri: String,
    pub sha256: String,
    pub provision_format: OsProvisionFormat,
    pub active_slot: String,
    pub rollback_slot: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BareMetalEnrollRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub profile_id: Uuid,
    pub hostname: String,
    pub mac_address: String,
    pub rendered_userdata: String,
    pub enrolled: bool,
    pub enrolled_node_id: Option<Uuid>,
    pub created_at: String,
    pub updated_at: String,
}

fn row_to_profile(row: &Row<'_>) -> Result<ImmutableOsProfile, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let fmt_str: String = row.get(5)?;
    Ok(ImmutableOsProfile {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        name: row.get(2)?,
        image_uri: row.get(3)?,
        sha256: row.get(4)?,
        provision_format: OsProvisionFormat::parse(&fmt_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(5, rusqlite::types::Type::Text, Box::new(e))
        })?,
        active_slot: row.get(6)?,
        rollback_slot: row.get(7)?,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
    })
}

fn row_to_enroll(row: &Row<'_>) -> Result<BareMetalEnrollRecord, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let profile_str: String = row.get(2)?;
    let enrolled_int: i64 = row.get(6)?;
    let node_opt: Option<String> = row.get(7)?;
    let enrolled_node_id = node_opt
        .as_deref()
        .map(Uuid::parse_str)
        .transpose()
        .map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(7, rusqlite::types::Type::Text, Box::new(e))
        })?;
    Ok(BareMetalEnrollRecord {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        profile_id: Uuid::parse_str(&profile_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
        })?,
        hostname: row.get(3)?,
        mac_address: row.get(4)?,
        rendered_userdata: row.get(5)?,
        enrolled: enrolled_int != 0,
        enrolled_node_id,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
    })
}

impl ControlStore {
    pub fn create_immutable_os_profile(
        &self,
        spec: NewImmutableOsProfileSpec,
        now: &str,
    ) -> Result<ImmutableOsProfile, StoreError> {
        if spec.name.trim().is_empty() || spec.image_uri.trim().is_empty() {
            return Err(StoreError::Parse(
                "profile name and image_uri must be non-empty".to_string(),
            ));
        }
        let sha = spec.sha256.trim().to_ascii_lowercase();
        if !crate::is_valid_sha256_hex(&sha) {
            return Err(StoreError::Parse(
                "sha256 must be 64 lowercase/uppercase hex characters".to_string(),
            ));
        }
        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO immutable_os_profiles (
                id, tenant_id, name, image_uri, sha256, provision_format, active_slot, rollback_slot, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'a', NULL, ?7, ?7)",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                spec.name.trim(),
                spec.image_uri.trim(),
                sha,
                spec.provision_format.as_str(),
                now,
            ],
        )?;
        self.conn
            .query_row(
                "SELECT id, tenant_id, name, image_uri, sha256, provision_format, active_slot, rollback_slot, created_at, updated_at
                 FROM immutable_os_profiles WHERE id = ?1",
                params![id.to_string()],
                row_to_profile,
            )
            .map_err(StoreError::from)
    }

    pub fn list_immutable_os_profiles(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<ImmutableOsProfile>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, name, image_uri, sha256, provision_format, active_slot, rollback_slot, created_at, updated_at
             FROM immutable_os_profiles WHERE tenant_id = ?1 ORDER BY name ASC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_profile)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn rollback_immutable_os_profile_slot(
        &self,
        tenant_id: Uuid,
        profile_id: Uuid,
        now: &str,
    ) -> Result<ImmutableOsProfile, StoreError> {
        let current_slot: Option<String> = self
            .conn
            .query_row(
                "SELECT active_slot FROM immutable_os_profiles WHERE tenant_id = ?1 AND id = ?2",
                params![tenant_id.to_string(), profile_id.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        let Some(prev) = current_slot else {
            return Err(StoreError::NotFound(profile_id));
        };
        let next = if prev == "a" { "b" } else { "a" };
        self.conn.execute(
            "UPDATE immutable_os_profiles
             SET active_slot = ?3, rollback_slot = ?4, updated_at = ?5
             WHERE tenant_id = ?1 AND id = ?2",
            params![
                tenant_id.to_string(),
                profile_id.to_string(),
                next,
                prev,
                now,
            ],
        )?;
        self.conn
            .query_row(
                "SELECT id, tenant_id, name, image_uri, sha256, provision_format, active_slot, rollback_slot, created_at, updated_at
                 FROM immutable_os_profiles WHERE id = ?1",
                params![profile_id.to_string()],
                row_to_profile,
            )
            .map_err(StoreError::from)
    }

    pub fn generate_baremetal_enroll(
        &self,
        tenant_id: Uuid,
        profile_id: Uuid,
        hostname: &str,
        mac_address: &str,
        control_plane_url: &str,
        now: &str,
    ) -> Result<BareMetalEnrollRecord, StoreError> {
        let profile = self
            .conn
            .query_row(
                "SELECT id, tenant_id, name, image_uri, sha256, provision_format, active_slot, rollback_slot, created_at, updated_at
                 FROM immutable_os_profiles WHERE tenant_id = ?1 AND id = ?2",
                params![tenant_id.to_string(), profile_id.to_string()],
                row_to_profile,
            )
            .optional()?
            .ok_or(StoreError::NotFound(profile_id))?;

        let host = hostname.trim();
        let mac = mac_address.trim().to_ascii_lowercase();
        let cp = control_plane_url.trim();
        if host.is_empty() || mac.is_empty() || cp.is_empty() {
            return Err(StoreError::Parse(
                "hostname, mac_address, and control_plane_url must be non-empty".to_string(),
            ));
        }

        let id = Uuid::new_v4();
        let rendered_userdata = match profile.provision_format {
            OsProvisionFormat::CloudInit => format!(
                "#cloud-config\nhostname: {host}\nmanage_etc_hosts: true\nfusionpanel:\n  enroll_id: {id}\n  profile: {}\n  image_uri: {}\n  sha256: {}\n  slot: {}\n  control_plane: {cp}\n",
                profile.name, profile.image_uri, profile.sha256, profile.active_slot
            ),
            OsProvisionFormat::Ignition => serde_json::json!({
                "ignition": { "version": "3.4.0" },
                "storage": {
                    "files": [{
                        "path": "/etc/fusionpanel/enroll.json",
                        "contents": {
                            "enroll_id": id,
                            "hostname": host,
                            "mac_address": mac,
                            "image_uri": profile.image_uri,
                            "sha256": profile.sha256,
                            "slot": profile.active_slot,
                            "control_plane": cp
                        }
                    }]
                }
            })
            .to_string(),
        };

        self.conn.execute(
            "INSERT INTO baremetal_enrollments (
                id, tenant_id, profile_id, hostname, mac_address, rendered_userdata, enrolled, enrolled_node_id, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, NULL, ?7, ?7)",
            params![
                id.to_string(),
                tenant_id.to_string(),
                profile_id.to_string(),
                host,
                mac,
                rendered_userdata,
                now,
            ],
        )?;
        self.conn
            .query_row(
                "SELECT id, tenant_id, profile_id, hostname, mac_address, rendered_userdata, enrolled, enrolled_node_id, created_at, updated_at
                 FROM baremetal_enrollments WHERE id = ?1",
                params![id.to_string()],
                row_to_enroll,
            )
            .map_err(StoreError::from)
    }

    pub fn complete_baremetal_auto_enroll(
        &self,
        tenant_id: Uuid,
        enroll_id: Uuid,
        node_id: Uuid,
        now: &str,
    ) -> Result<BareMetalEnrollRecord, StoreError> {
        let affected = self.conn.execute(
            "UPDATE baremetal_enrollments
             SET enrolled = 1, enrolled_node_id = ?3, updated_at = ?4
             WHERE tenant_id = ?1 AND id = ?2",
            params![
                tenant_id.to_string(),
                enroll_id.to_string(),
                node_id.to_string(),
                now,
            ],
        )?;
        if affected == 0 {
            return Err(StoreError::NotFound(enroll_id));
        }
        self.conn
            .query_row(
                "SELECT id, tenant_id, profile_id, hostname, mac_address, rendered_userdata, enrolled, enrolled_node_id, created_at, updated_at
                 FROM baremetal_enrollments WHERE id = ?1",
                params![enroll_id.to_string()],
                row_to_enroll,
            )
            .map_err(StoreError::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn baremetal_profiles_generate_cloud_init_rollback_ab_and_auto_enroll() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();
        let digest = "a".repeat(64);

        let profile = store
            .create_immutable_os_profile(
                NewImmutableOsProfileSpec {
                    tenant_id: tenant_a,
                    name: "debian-12-immutable".to_string(),
                    image_uri: "oci://registry.example.net/os/debian12:2.3".to_string(),
                    sha256: digest,
                    provision_format: OsProvisionFormat::CloudInit,
                },
                "2026-12-17T16:00:00Z",
            )
            .unwrap();
        assert_eq!(profile.active_slot, "a");

        // Rollback toggles to slot b
        let rolled = store
            .rollback_immutable_os_profile_slot(tenant_a, profile.id, "2026-12-17T16:01:00Z")
            .unwrap();
        assert_eq!(rolled.active_slot, "b");
        assert_eq!(rolled.rollback_slot.as_deref(), Some("a"));

        // Tenant B cannot use Tenant A's profile
        assert!(store
            .generate_baremetal_enroll(
                tenant_b,
                profile.id,
                "bm-01",
                "aa:bb:cc:dd:ee:ff",
                "https://cp.example.net",
                "2026-12-17T16:02:00Z",
            )
            .is_err());

        let enroll = store
            .generate_baremetal_enroll(
                tenant_a,
                profile.id,
                "bm-01",
                "aa:bb:cc:dd:ee:ff",
                "https://cp.example.net",
                "2026-12-17T16:02:00Z",
            )
            .unwrap();
        assert!(enroll.rendered_userdata.contains("#cloud-config"));
        assert!(!enroll.enrolled);

        let node_id = Uuid::new_v4();
        let completed = store
            .complete_baremetal_auto_enroll(tenant_a, enroll.id, node_id, "2026-12-17T16:03:00Z")
            .unwrap();
        assert!(completed.enrolled);
        assert_eq!(completed.enrolled_node_id, Some(node_id));
    }
}

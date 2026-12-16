//! Version 3 requests reference managed resources, never paths or credentials.
#![forbid(unsafe_code)]
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct HostServiceRequest {
    pub version: u32,
    pub request_id: Uuid,
    pub node_id: Uuid,
    pub operation: ServiceOperation,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ServiceOperation {
    BackupCreate {
        tenant_id: Uuid,
        site_id: Uuid,
    },
    BackupRestore {
        tenant_id: Uuid,
        site_id: Uuid,
        snapshot_id: String,
        restore_id: Uuid,
    },
    DnsSign {
        zone_id: Uuid,
    },
    MailRelay {
        domain_id: Uuid,
    },
    PhpPool {
        tenant_id: Uuid,
        site_id: Uuid,
    },
    WordPress {
        tenant_id: Uuid,
        site_id: Uuid,
        action: WordPressAction,
    },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WordPressAction {
    VerifyCoreChecksums,
    StageCoreRepair,
    RedisEnable,
    RedisDisable,
    CacheFlush,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceValidationError {
    UnsupportedVersion,
    InvalidIdentity,
    InvalidSnapshot,
}

impl HostServiceRequest {
    pub fn validate(&self) -> Result<(), ServiceValidationError> {
        if self.version != 3 {
            return Err(ServiceValidationError::UnsupportedVersion);
        }
        if self.request_id.is_nil() || self.node_id.is_nil() {
            return Err(ServiceValidationError::InvalidIdentity);
        }
        let valid = match &self.operation {
            ServiceOperation::BackupCreate { tenant_id, site_id }
            | ServiceOperation::PhpPool { tenant_id, site_id }
            | ServiceOperation::WordPress {
                tenant_id, site_id, ..
            } => !tenant_id.is_nil() && !site_id.is_nil(),
            ServiceOperation::BackupRestore {
                tenant_id,
                site_id,
                snapshot_id,
                restore_id,
            } => {
                if snapshot_id.len() != 64 || !snapshot_id.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err(ServiceValidationError::InvalidSnapshot);
                }
                !tenant_id.is_nil() && !site_id.is_nil() && !restore_id.is_nil()
            }
            ServiceOperation::DnsSign { zone_id } => !zone_id.is_nil(),
            ServiceOperation::MailRelay { domain_id } => !domain_id.is_nil(),
        };
        if !valid {
            return Err(ServiceValidationError::InvalidIdentity);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_restore_and_strict_wire_format() {
        let mut req = HostServiceRequest {
            version: 3,
            request_id: Uuid::new_v4(),
            node_id: Uuid::new_v4(),
            operation: ServiceOperation::BackupRestore {
                tenant_id: Uuid::new_v4(),
                site_id: Uuid::new_v4(),
                snapshot_id: "a".repeat(64),
                restore_id: Uuid::new_v4(),
            },
        };
        assert_eq!(req.validate(), Ok(()));
        let mut json = serde_json::to_value(&req).unwrap();
        json["operation"]["path"] = "/etc".into();
        assert!(serde_json::from_value::<HostServiceRequest>(json).is_err());
        if let ServiceOperation::BackupRestore { snapshot_id, .. } = &mut req.operation {
            *snapshot_id = "latest".into();
        }
        assert_eq!(req.validate(), Err(ServiceValidationError::InvalidSnapshot));
    }
}

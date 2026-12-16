//! Version 2 host operations. Resource identity is resolved by the agent against
//! its local inventory; callers cannot supply executable paths or interface names.
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct HostRequest {
    pub version: u32,
    pub request_id: Uuid,
    #[serde(flatten)]
    pub operation: HostOperation,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "operation", content = "payload", deny_unknown_fields)]
pub enum HostOperation {
    #[serde(rename = "host.quota.apply")]
    Quota(QuotaRequest),
    #[serde(rename = "host.bandwidth.apply")]
    Bandwidth(BandwidthRequest),
    #[serde(rename = "host.security.apply")]
    Security(SecurityRequest),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct QuotaRequest {
    pub tenant_id: Uuid,
    pub site_id: Uuid,
    pub block_soft_kib: u64,
    pub block_hard_kib: u64,
    pub inode_soft: u64,
    pub inode_hard: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct BandwidthRequest {
    pub tenant_id: Uuid,
    pub site_id: Uuid,
    pub rate_bps: u64,
    pub burst_bytes: u64,
    pub nginx_bytes_per_second: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SecurityRequest {
    pub node_id: Uuid,
    pub config: HostSecuritySpec,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum HostSecuritySpec {
    ModSecurity {
        enforce: bool,
    },
    Fail2ban {
        max_retry: u16,
        ban_seconds: u32,
    },
    SitesSlice {
        memory_max_mib: u64,
        cpu_weight: u16,
    },
    AppArmorSite {
        site_id: Uuid,
    },
    ContentSecurityPolicy {
        image_origins: Vec<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostValidationError {
    UnsupportedVersion,
    InvalidIdentity,
    InvalidLimits,
    InvalidDomain,
}

impl HostRequest {
    pub fn validate(&self) -> Result<(), HostValidationError> {
        if self.version != 2 {
            return Err(HostValidationError::UnsupportedVersion);
        }
        if self.request_id.is_nil() {
            return Err(HostValidationError::InvalidIdentity);
        }
        let (tenant, site) = match &self.operation {
            HostOperation::Quota(p) => {
                if p.block_hard_kib == 0
                    || p.block_soft_kib > p.block_hard_kib
                    || p.inode_hard == 0
                    || p.inode_soft > p.inode_hard
                {
                    return Err(HostValidationError::InvalidLimits);
                }
                (p.tenant_id, p.site_id)
            }
            HostOperation::Bandwidth(p) => {
                if p.rate_bps == 0 || p.burst_bytes == 0 || p.nginx_bytes_per_second == 0 {
                    return Err(HostValidationError::InvalidLimits);
                }
                (p.tenant_id, p.site_id)
            }
            HostOperation::Security(p) => {
                let valid = match &p.config {
                    HostSecuritySpec::ModSecurity { .. } => true,
                    HostSecuritySpec::Fail2ban {
                        max_retry,
                        ban_seconds,
                    } => *max_retry > 0 && *ban_seconds > 0,
                    HostSecuritySpec::SitesSlice {
                        memory_max_mib,
                        cpu_weight,
                    } => *memory_max_mib > 0 && (1..=10000).contains(cpu_weight),
                    HostSecuritySpec::AppArmorSite { site_id } => !site_id.is_nil(),
                    HostSecuritySpec::ContentSecurityPolicy { image_origins } => {
                        image_origins.len() <= 32 && image_origins.iter().all(|s| s.len() <= 256)
                    }
                };
                if !valid {
                    return Err(HostValidationError::InvalidLimits);
                }
                (p.node_id, p.node_id)
            }
        };
        if tenant.is_nil() || site.is_nil() {
            return Err(HostValidationError::InvalidIdentity);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quota_envelope_rejects_invalid_limits_and_versions() {
        let mut request = HostRequest {
            version: 2,
            request_id: Uuid::new_v4(),
            operation: HostOperation::Quota(QuotaRequest {
                tenant_id: Uuid::new_v4(),
                site_id: Uuid::new_v4(),
                block_soft_kib: 10,
                block_hard_kib: 20,
                inode_soft: 1,
                inode_hard: 2,
            }),
        };
        assert_eq!(request.validate(), Ok(()));
        let json = serde_json::to_value(&request).unwrap();
        assert_eq!(json["operation"], "host.quota.apply");
        assert_eq!(
            serde_json::from_value::<HostRequest>(json).unwrap(),
            request
        );
        if let HostOperation::Quota(p) = &mut request.operation {
            p.block_soft_kib = 21;
        }
        assert_eq!(request.validate(), Err(HostValidationError::InvalidLimits));
        request.version = 1;
        assert_eq!(
            request.validate(),
            Err(HostValidationError::UnsupportedVersion)
        );
    }
}

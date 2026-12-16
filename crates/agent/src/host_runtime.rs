//! Dispatch host operations only against an explicitly configured local inventory.
#![forbid(unsafe_code)]

use crate::host_network::{self, DedicatedInterface, EgressLimit};
use crate::host_security::{self, HostSecurityConfig, SystemSecurityCommandRunner};
use crate::quota_driver::{self, QuotaLimits, SystemQuotaCommand};
use fusionpanel_agent_protocol::host_v2::{HostOperation, HostRequest, HostSecuritySpec};
use serde::Deserialize;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use uuid::Uuid;

pub(crate) static HOST_OPERATION_LOCK: Mutex<()> = Mutex::new(());

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostInventory {
    pub node_id: Uuid,
    #[serde(default)]
    pub allow_host_security: bool,
    pub sites: Vec<SiteInventory>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SiteInventory {
    pub tenant_id: Uuid,
    pub site_id: Uuid,
    pub uid: u32,
    pub quota_mount: PathBuf,
    /// Must be a dedicated interface exclusively assigned to this site.
    pub interface: String,
    /// Existing, operator-managed Nginx include for this site's location.
    pub nginx_include: PathBuf,
}

fn trusted_path(path: &Path) -> Result<(), String> {
    if !path.is_absolute() || fs::canonicalize(path).map_err(|e| e.to_string())? != path {
        return Err("trusted path must be absolute and canonical".into());
    }
    for part in path.ancestors() {
        let metadata = fs::symlink_metadata(part).map_err(|e| e.to_string())?;
        if metadata.uid() != 0 || metadata.mode() & 0o022 != 0 {
            return Err(
                "trusted path and ancestors must be root-owned and not group/world writable".into(),
            );
        }
    }
    Ok(())
}

impl HostInventory {
    pub fn from_environment() -> Result<Self, String> {
        let path = std::env::var_os("FUSIONPANEL_HOST_INVENTORY")
            .ok_or("FUSIONPANEL_HOST_INVENTORY is not configured")?;
        Self::load(Path::new(&path))
    }

    fn load(path: &Path) -> Result<Self, String> {
        trusted_path(path)?;
        let metadata = fs::metadata(path).map_err(|e| e.to_string())?;
        if !metadata.is_file() || metadata.len() > 1_048_576 {
            return Err("inventory must be a regular file under 1 MiB".into());
        }
        let bytes = fs::read(path).map_err(|e| e.to_string())?;
        let inventory: Self =
            serde_json::from_slice(&bytes).map_err(|e| format!("invalid inventory: {e}"))?;
        inventory.validate()?;
        Ok(inventory)
    }

    fn validate(&self) -> Result<(), String> {
        if self.node_id.is_nil() {
            return Err("invalid inventory node id".into());
        }
        for (i, site) in self.sites.iter().enumerate() {
            if site.tenant_id.is_nil()
                || site.site_id.is_nil()
                || site.uid == 0
                || !site.quota_mount.is_absolute()
                || !site.nginx_include.is_absolute()
            {
                return Err("invalid site inventory entry".into());
            }
            DedicatedInterface::new(&site.interface)?;
            for other in &self.sites[..i] {
                if other.site_id == site.site_id
                    || other.interface == site.interface
                    || other.nginx_include == site.nginx_include
                    || (other.uid == site.uid && other.quota_mount == site.quota_mount)
                {
                    return Err("duplicate or shared site resource in inventory".into());
                }
            }
        }
        Ok(())
    }

    fn site(&self, tenant: Uuid, site: Uuid) -> Result<&SiteInventory, String> {
        self.sites
            .iter()
            .find(|s| s.tenant_id == tenant && s.site_id == site)
            .ok_or_else(|| "site not found in trusted inventory".into())
    }
}

/// Apply a validated operation. No live action is possible without a trusted
/// inventory. Existing managed qdiscs are rejected because their previous
/// state cannot yet be independently verified for rollback.
pub fn dispatch_host_operation(expected_node: Uuid, request: &HostRequest) -> Result<(), String> {
    request
        .validate()
        .map_err(|e| format!("invalid host request: {e:?}"))?;
    let _guard = HOST_OPERATION_LOCK
        .lock()
        .map_err(|_| "host operation lock poisoned")?;
    let inventory = HostInventory::from_environment()?;
    if expected_node.is_nil() || inventory.node_id != expected_node {
        return Err("inventory node does not match registered agent".into());
    }
    match &request.operation {
        HostOperation::Quota(request) => {
            let site = inventory.site(request.tenant_id, request.site_id)?;
            quota_driver::apply_user_quota(
                &SystemQuotaCommand,
                &site.quota_mount,
                &site.quota_mount,
                site.uid,
                QuotaLimits {
                    block_soft: request.block_soft_kib,
                    block_hard: request.block_hard_kib,
                    inode_soft: request.inode_soft,
                    inode_hard: request.inode_hard,
                },
            )
        }
        HostOperation::Bandwidth(request) => {
            let site = inventory.site(request.tenant_id, request.site_id)?;
            trusted_path(&site.nginx_include)?;
            if request.rate_bps == 0
                || request.burst_bytes == 0
                || request.nginx_bytes_per_second == 0
            {
                return Err("bandwidth rates and burst must be positive".into());
            }
            let device = DedicatedInterface::new(&site.interface)?;
            let limit = EgressLimit {
                rate_bps: request.rate_bps,
                burst_bytes: request.burst_bytes,
            };
            host_network::apply_egress(&device, limit, None)?;
            if let Err(error) =
                host_network::apply_nginx_rate(&site.nginx_include, request.nginx_bytes_per_second)
            {
                return match host_network::restore_egress(&device, limit, None) {
                    Ok(()) => Err(format!("nginx failed; egress restored: {error}")),
                    Err(rollback) => Err(format!(
                        "nginx failed: {error}; egress rollback failed: {rollback}"
                    )),
                };
            }
            Ok(())
        }
        HostOperation::Security(request) => {
            if request.node_id != inventory.node_id {
                return Err("security request node does not match local inventory".into());
            }
            if !inventory.allow_host_security {
                return Err("host-wide security operations are not enabled".into());
            }
            let config = match &request.config {
                HostSecuritySpec::ModSecurity { enforce } => {
                    let rules_file = std::env::var_os("FUSIONPANEL_MODSEC_RULES_FILE")
                        .map(PathBuf::from)
                        .ok_or("ModSecurity rules file not configured")?;
                    trusted_path(&rules_file)?;
                    HostSecurityConfig::ModSecurity {
                        enforce: *enforce,
                        rules_file,
                    }
                }
                HostSecuritySpec::Fail2ban {
                    max_retry,
                    ban_seconds,
                } => HostSecurityConfig::Fail2ban {
                    max_retry: *max_retry,
                    ban_seconds: *ban_seconds,
                },
                HostSecuritySpec::SitesSlice {
                    memory_max_mib,
                    cpu_weight,
                } => HostSecurityConfig::SitesSlice {
                    memory_max_mib: *memory_max_mib,
                    cpu_weight: *cpu_weight,
                },
                HostSecuritySpec::AppArmorSite { site_id } => {
                    if !inventory.sites.iter().any(|s| s.site_id == *site_id) {
                        return Err("AppArmor site not in inventory".into());
                    }
                    HostSecurityConfig::AppArmorSite { site_id: *site_id }
                }
                HostSecuritySpec::ContentSecurityPolicy { image_origins } => {
                    HostSecurityConfig::ContentSecurityPolicy {
                        image_origins: image_origins.clone(),
                    }
                }
            };
            match &config {
                HostSecurityConfig::SitesSlice { .. } => {
                    let ids: Vec<_> = inventory.sites.iter().map(|s| s.site_id).collect();
                    host_security::apply_site_service_security(
                        Path::new("/"),
                        &config,
                        &ids,
                        &SystemSecurityCommandRunner,
                    )
                }
                HostSecurityConfig::AppArmorSite { site_id } => {
                    host_security::apply_site_service_security(
                        Path::new("/"),
                        &config,
                        &[*site_id],
                        &SystemSecurityCommandRunner,
                    )
                }
                _ => host_security::apply_host_security(
                    Path::new("/"),
                    &config,
                    &SystemSecurityCommandRunner,
                ),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_shared_resources() {
        let site = |id| SiteInventory {
            tenant_id: Uuid::new_v4(),
            site_id: id,
            uid: 1001,
            quota_mount: "/srv/sites".into(),
            interface: "fp-veth".into(),
            nginx_include: "/etc/nginx/site.conf".into(),
        };
        let inventory = HostInventory {
            node_id: Uuid::new_v4(),
            allow_host_security: false,
            sites: vec![site(Uuid::new_v4()), site(Uuid::new_v4())],
        };
        assert!(inventory.validate().is_err());
    }
}

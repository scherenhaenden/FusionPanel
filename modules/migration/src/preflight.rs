#![forbid(unsafe_code)]

use crate::discovery::{CloudPanelDiscovery, DiscoveryError};
use crate::inventory::InventoryItemType;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UnsupportedResource {
    pub kind: String,
    pub identifier: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PreflightSite {
    pub domain: String,
    pub kind: String,
    pub estimated_mb: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PreflightDatabase {
    pub name: String,
    pub engine: String,
    pub estimated_mb: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PreflightReport {
    pub source_profile: String,
    pub source_version: String,
    pub tenant_id: String,
    pub supported_sites: Vec<PreflightSite>,
    pub supported_databases: Vec<PreflightDatabase>,
    pub unsupported_resources: Vec<UnsupportedResource>,
    pub required_disk_mb: u64,
    pub available_disk_mb: u64,
    pub capacity_ok: bool,
    pub can_proceed: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CloudPanelExportBundle {
    pub panel: String,
    pub version: String,
    pub tenant_id: String,
    pub sites: Vec<ExportSite>,
    pub databases: Vec<ExportDatabase>,
    #[serde(default)]
    pub extras: Vec<ExportExtra>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ExportSite {
    pub domain: String,
    pub kind: String,
    pub size_mb: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ExportDatabase {
    pub name: String,
    pub engine: String,
    pub size_mb: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ExportExtra {
    pub kind: String,
    pub identifier: String,
}

pub fn preflight_cloudpanel_export(
    bundle: &CloudPanelExportBundle,
    expected_tenant_id: &str,
    available_disk_mb: u64,
) -> Result<PreflightReport, String> {
    if bundle.panel != "CloudPanel" {
        return Err(format!("unsupported source panel '{}'", bundle.panel));
    }
    if !bundle.version.starts_with("2.4") && !bundle.version.starts_with("2.3") {
        return Err(format!(
            "unsupported CloudPanel version '{}'",
            bundle.version
        ));
    }
    if bundle.tenant_id != expected_tenant_id {
        return Err("export tenant_id does not match authenticated tenant".to_string());
    }

    let mut supported_sites = Vec::new();
    let mut supported_databases = Vec::new();
    let mut unsupported_resources = Vec::new();
    let mut required_disk_mb = 0u64;

    for site in &bundle.sites {
        if site.domain.trim().is_empty() || site.domain.contains("..") {
            return Err(format!("inconsistent export site domain '{}'", site.domain));
        }
        if site.kind == "static" {
            supported_sites.push(PreflightSite {
                domain: site.domain.clone(),
                kind: site.kind.clone(),
                estimated_mb: site.size_mb,
            });
            required_disk_mb = required_disk_mb.saturating_add(site.size_mb);
        } else {
            unsupported_resources.push(UnsupportedResource {
                kind: format!("site:{}", site.kind),
                identifier: site.domain.clone(),
                reason: "Only static sites are supported in Sprint 19 cutover lane".to_string(),
            });
        }
    }

    for db in &bundle.databases {
        if db.name.trim().is_empty() {
            return Err("inconsistent export: empty database name".to_string());
        }
        if matches!(db.engine.as_str(), "postgresql" | "mariadb" | "mysql") {
            supported_databases.push(PreflightDatabase {
                name: db.name.clone(),
                engine: db.engine.clone(),
                estimated_mb: db.size_mb,
            });
            required_disk_mb = required_disk_mb.saturating_add(db.size_mb);
        } else {
            unsupported_resources.push(UnsupportedResource {
                kind: format!("database:{}", db.engine),
                identifier: db.name.clone(),
                reason: "Unsupported database engine".to_string(),
            });
        }
    }

    for extra in &bundle.extras {
        unsupported_resources.push(UnsupportedResource {
            kind: extra.kind.clone(),
            identifier: extra.identifier.clone(),
            reason: "Out-of-scope resource inventoried during preflight".to_string(),
        });
    }

    let capacity_ok = available_disk_mb >= required_disk_mb;
    let can_proceed =
        capacity_ok && (!supported_sites.is_empty() || !supported_databases.is_empty());

    Ok(PreflightReport {
        source_profile: "cloudpanel_2_x".to_string(),
        source_version: bundle.version.clone(),
        tenant_id: bundle.tenant_id.clone(),
        supported_sites,
        supported_databases,
        unsupported_resources,
        required_disk_mb,
        available_disk_mb,
        capacity_ok,
        can_proceed,
    })
}

pub fn preflight_cloudpanel_sqlite<P: AsRef<Path>>(
    db_path: P,
    tenant_id: &str,
    available_disk_mb: u64,
) -> Result<PreflightReport, DiscoveryError> {
    let inventory = CloudPanelDiscovery::discover(db_path)?;
    let mut supported_sites = Vec::new();
    let mut supported_databases = Vec::new();
    let mut unsupported_resources = Vec::new();

    for item in inventory.items {
        match item.item_type {
            InventoryItemType::Site => supported_sites.push(PreflightSite {
                domain: item.name,
                kind: "static".to_string(),
                estimated_mb: 10,
            }),
            InventoryItemType::Database => supported_databases.push(PreflightDatabase {
                name: item.name,
                engine: "mariadb".to_string(),
                estimated_mb: 10,
            }),
            other => unsupported_resources.push(UnsupportedResource {
                kind: format!("{other:?}"),
                identifier: item.name,
                reason: "Inventoried as unsupported for automated cutover".to_string(),
            }),
        }
    }

    let required_disk_mb = (supported_sites.len() as u64 + supported_databases.len() as u64) * 10;
    let capacity_ok = available_disk_mb >= required_disk_mb;
    let can_proceed =
        capacity_ok && (!supported_sites.is_empty() || !supported_databases.is_empty());

    Ok(PreflightReport {
        source_profile: "cloudpanel_sqlite".to_string(),
        source_version: inventory.source_version,
        tenant_id: tenant_id.to_string(),
        supported_sites,
        supported_databases,
        unsupported_resources,
        required_disk_mb,
        available_disk_mb,
        capacity_ok,
        can_proceed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preflight_inventories_unsupported_and_blocks_tenant_mismatch() {
        let bundle = CloudPanelExportBundle {
            panel: "CloudPanel".to_string(),
            version: "2.4.1".to_string(),
            tenant_id: "tenant-a".to_string(),
            sites: vec![
                ExportSite {
                    domain: "static.example.test".to_string(),
                    kind: "static".to_string(),
                    size_mb: 50,
                },
                ExportSite {
                    domain: "legacy.example.test".to_string(),
                    kind: "php".to_string(),
                    size_mb: 20,
                },
            ],
            databases: vec![ExportDatabase {
                name: "appdb".to_string(),
                engine: "mariadb".to_string(),
                size_mb: 30,
            }],
            extras: vec![ExportExtra {
                kind: "mail_domain".to_string(),
                identifier: "example.test".to_string(),
            }],
        };

        // Tenant mismatch rejected
        assert!(preflight_cloudpanel_export(&bundle, "tenant-b", 500).is_err());

        // Insufficient disk blocks can_proceed
        let low_disk = preflight_cloudpanel_export(&bundle, "tenant-a", 10).unwrap();
        assert!(!low_disk.capacity_ok);
        assert!(!low_disk.can_proceed);

        // Sufficient disk inventories supported + unsupported cleanly
        let ok = preflight_cloudpanel_export(&bundle, "tenant-a", 500).unwrap();
        assert!(ok.can_proceed);
        assert_eq!(ok.supported_sites.len(), 1);
        assert_eq!(ok.supported_databases.len(), 1);
        assert_eq!(ok.unsupported_resources.len(), 2);
    }
}

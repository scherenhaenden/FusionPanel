// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2024 FusionPanel

#![forbid(unsafe_code)]

use crate::inventory::{InventoryItemType, MigrationInventory};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreflightCapacity {
    pub required_disk_bytes: u64,
    pub available_disk_bytes: u64,
    pub required_ram_mb: u64,
    pub available_ram_mb: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnsupportedResource {
    pub item_id: String,
    pub item_name: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreflightReport {
    pub ready: bool,
    pub unsupported_resources: Vec<UnsupportedResource>,
    pub capacity_ok: bool,
    pub capacity_issues: Vec<String>,
}

/// Performs a read-only preflight check against a discovered migration inventory
/// and target node capacity without mutating either source or target.
pub fn run_read_only_preflight(
    inventory: &MigrationInventory,
    capacity: &PreflightCapacity,
) -> PreflightReport {
    let mut unsupported_resources = Vec::new();
    let mut capacity_issues = Vec::new();

    if !inventory.source_panel.eq_ignore_ascii_case("CloudPanel")
        && !inventory.source_panel.eq_ignore_ascii_case("HestiaCP")
    {
        unsupported_resources.push(UnsupportedResource {
            item_id: "panel".to_string(),
            item_name: inventory.source_panel.clone(),
            reason: format!("Unsupported source panel '{}'", inventory.source_panel),
        });
    }

    for item in &inventory.items {
        if item.name.trim().is_empty() {
            unsupported_resources.push(UnsupportedResource {
                item_id: item.id.clone(),
                item_name: item.name.clone(),
                reason: "Empty resource name in export".to_string(),
            });
            continue;
        }

        match &item.item_type {
            InventoryItemType::Unknown(kind) => {
                unsupported_resources.push(UnsupportedResource {
                    item_id: item.id.clone(),
                    item_name: item.name.clone(),
                    reason: format!("Unsupported resource type '{kind}'"),
                });
            }
            InventoryItemType::Site => {
                if item
                    .metadata
                    .get("multisite")
                    .is_some_and(|v| v == "true" || v == "1")
                {
                    unsupported_resources.push(UnsupportedResource {
                        item_id: item.id.clone(),
                        item_name: item.name.clone(),
                        reason: "Multisite configurations are out of scope".to_string(),
                    });
                }
            }
            InventoryItemType::Database => {
                if let Some(engine) = item.metadata.get("engine") {
                    if !matches!(
                        engine.to_ascii_lowercase().as_str(),
                        "mariadb" | "mysql" | "postgresql" | "postgres"
                    ) {
                        unsupported_resources.push(UnsupportedResource {
                            item_id: item.id.clone(),
                            item_name: item.name.clone(),
                            reason: format!("Unsupported database engine '{engine}'"),
                        });
                    }
                }
            }
            InventoryItemType::User => {}
        }
    }

    if capacity.available_disk_bytes < capacity.required_disk_bytes {
        capacity_issues.push(format!(
            "Insufficient disk: required {} bytes, available {} bytes",
            capacity.required_disk_bytes, capacity.available_disk_bytes
        ));
    }
    if capacity.available_ram_mb < capacity.required_ram_mb {
        capacity_issues.push(format!(
            "Insufficient RAM: required {} MB, available {} MB",
            capacity.required_ram_mb, capacity.available_ram_mb
        ));
    }

    let capacity_ok = capacity_issues.is_empty();
    let ready = unsupported_resources.is_empty() && capacity_ok;

    PreflightReport {
        ready,
        unsupported_resources,
        capacity_ok,
        capacity_issues,
    }
}

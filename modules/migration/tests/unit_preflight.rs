// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2024 FusionPanel

#![forbid(unsafe_code)]

use migration::inventory::{InventoryItem, InventoryItemType, MigrationInventory};
use migration::preflight::{run_read_only_preflight, PreflightCapacity};
use std::collections::HashMap;

fn make_item(id: &str, item_type: InventoryItemType, name: &str) -> InventoryItem {
    InventoryItem {
        id: id.to_string(),
        item_type,
        name: name.to_string(),
        version: None,
        metadata: HashMap::new(),
        associations: Vec::new(),
        ownership: None,
        aliases: Vec::new(),
        schedules: Vec::new(),
        variants: Vec::new(),
        user_mappings: HashMap::new(),
    }
}

#[test]
fn test_preflight_passes_supported_inventory_and_capacity() {
    let mut inv = MigrationInventory::new("CloudPanel".to_string(), "2.4.0".to_string());
    inv.items
        .push(make_item("site-1", InventoryItemType::Site, "example.com"));
    inv.items
        .push(make_item("db-1", InventoryItemType::Database, "example_db"));

    let cap = PreflightCapacity {
        required_disk_bytes: 1_000_000,
        available_disk_bytes: 5_000_000,
        required_ram_mb: 512,
        available_ram_mb: 2048,
    };

    let report = run_read_only_preflight(&inv, &cap);
    assert!(report.ready);
    assert!(report.capacity_ok);
    assert!(report.unsupported_resources.is_empty());
}

#[test]
fn test_preflight_detects_unsupported_resources_and_insufficient_capacity() {
    let mut inv = MigrationInventory::new("CloudPanel".to_string(), "2.4.0".to_string());
    inv.items.push(make_item(
        "mail-1",
        InventoryItemType::Unknown("mailbox".to_string()),
        "user@example.com",
    ));
    let mut ms_site = make_item("site-ms", InventoryItemType::Site, "ms.example.com");
    ms_site
        .metadata
        .insert("multisite".to_string(), "true".to_string());
    inv.items.push(ms_site);

    let cap = PreflightCapacity {
        required_disk_bytes: 10_000_000,
        available_disk_bytes: 1_000_000,
        required_ram_mb: 4096,
        available_ram_mb: 1024,
    };

    let report = run_read_only_preflight(&inv, &cap);
    assert!(!report.ready);
    assert!(!report.capacity_ok);
    assert_eq!(report.unsupported_resources.len(), 2);
    assert_eq!(report.capacity_issues.len(), 2);
}

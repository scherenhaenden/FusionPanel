#![forbid(unsafe_code)]

use migration::discovery::CloudPanelDiscovery;
use migration::inventory::InventoryItemType;
use migration::planner::Planner;
use rusqlite::Connection;
use std::path::Path;

fn verify_plan(path: &Path) {
    let inventory = CloudPanelDiscovery::discover(path).expect("CloudPanel discovery");
    assert_eq!(inventory.source_panel, "CloudPanel");
    let plan = Planner::create_plan(&inventory, true);
    assert!(plan.is_dry_run);
    assert!(!plan.actions.is_empty());
}

#[test]
fn synthetic_cloudpanel_discovery_and_planning() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("synthetic-cloudpanel.sqlite");
    {
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(include_str!("../fixtures/cloudpanel-synthetic.sql"))
            .unwrap();
    }
    let inventory = CloudPanelDiscovery::discover(&path).unwrap();
    assert_eq!(inventory.source_version, "2.4.1");
    assert_eq!(inventory.items.len(), 7);
    let alpha = inventory
        .items
        .iter()
        .find(|item| item.id == "site_1")
        .unwrap();
    assert_eq!(alpha.item_type, InventoryItemType::Site);
    assert_eq!(alpha.associations, ["db_10", "db_11"]);
    let beta = inventory
        .items
        .iter()
        .find(|item| item.id == "db_12")
        .unwrap();
    assert_eq!(beta.associations, ["site_2"]);
    verify_plan(&path);
}

#[test]
#[ignore = "requires a sanitized real CloudPanel export via FP_CLOUDPANEL_REAL_FIXTURE"]
fn real_cloudpanel_discovery_and_planning() {
    let path = std::env::var_os("FP_CLOUDPANEL_REAL_FIXTURE")
        .expect("set FP_CLOUDPANEL_REAL_FIXTURE to a sanitized real export");
    verify_plan(Path::new(&path));
}

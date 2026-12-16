#![forbid(unsafe_code)]

use migration::discovery::CloudPanelDiscovery;
use migration::inventory::MigrationInventory;
use migration::planner::{Planner, ReviewEvidence};
use rusqlite::Connection;
use std::path::{Path, PathBuf};

struct FixtureDirectory(PathBuf);

impl FixtureDirectory {
    fn new() -> Self {
        let path =
            std::env::temp_dir().join(format!("fp-cloudpanel-synthetic-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&path).expect("create isolated synthetic fixture directory");
        Self(path)
    }
}

impl Drop for FixtureDirectory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn verify_plan(fixture_path: &Path) {
    let inventory = CloudPanelDiscovery::discover(fixture_path)
        .expect("Failed to discover CloudPanel inventory");
    assert_eq!(inventory.source_panel, "CloudPanel");
    assert!(!inventory.source_version.is_empty());

    let plan = Planner::create_plan(&inventory, true);
    assert!(plan.is_dry_run);
    assert!(!plan.actions.is_empty());

    let review_evidence = ReviewEvidence {
        execution_completed: true,
        target_verified: true,
        restore_verified: true,
        handoff_completed: false,
    };
    let review_plan = Planner::create_review_plan(&inventory, false, Some(&review_evidence));
    assert!(!review_plan.decommission_allowed);

    let empty_inventory = MigrationInventory::new("CloudPanel".to_string(), "2.4.0".to_string());
    let empty_review_plan = Planner::create_review_plan(
        &empty_inventory,
        false,
        Some(&ReviewEvidence {
            execution_completed: true,
            target_verified: true,
            restore_verified: true,
            handoff_completed: true,
        }),
    );
    assert!(!empty_review_plan.decommission_allowed);
}

#[test]
fn synthetic_cloudpanel_discovery_and_planning() {
    let dir = FixtureDirectory::new();
    let path = dir.0.join("cloudpanel-synthetic.sqlite");
    {
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(include_str!(
            "../../../../modules/migration/fixtures/cloudpanel-synthetic.sql"
        ))
        .unwrap();
    }
    verify_plan(&path);
}

#[test]
#[ignore = "requires a sanitized real CloudPanel export via FP_CLOUDPANEL_REAL_FIXTURE"]
fn real_cloudpanel_discovery_and_planning() {
    let path = std::env::var_os("FP_CLOUDPANEL_REAL_FIXTURE")
        .expect("set FP_CLOUDPANEL_REAL_FIXTURE to a sanitized real export");
    verify_plan(Path::new(&path));
}

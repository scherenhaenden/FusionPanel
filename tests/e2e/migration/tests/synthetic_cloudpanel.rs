#![forbid(unsafe_code)]

use migration::discovery::CloudPanelDiscovery;
use migration::planner::Planner;
use rusqlite::Connection;
use std::path::PathBuf;
use uuid::Uuid;

// This schema models the fields consumed by discovery. It is not a CloudPanel export.
struct Fixture(PathBuf);

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn fixture(version: &str) -> (Fixture, PathBuf) {
    let dir = std::env::temp_dir().join(format!("fp-cloudpanel-synthetic-{}", Uuid::new_v4()));
    std::fs::create_dir(&dir).expect("create isolated fixture directory");
    let fixture = Fixture(dir);
    let path = fixture.0.join("synthetic.sqlite");
    let conn = Connection::open(&path).unwrap();
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         CREATE TABLE setting (name TEXT PRIMARY KEY, value TEXT NOT NULL);
         CREATE TABLE site (id INTEGER PRIMARY KEY, domain_name TEXT NOT NULL, php_version TEXT);
         CREATE TABLE database (id INTEGER PRIMARY KEY, database_name TEXT NOT NULL,
                                site_id INTEGER REFERENCES site(id));
         CREATE TABLE user (id INTEGER PRIMARY KEY, user_name TEXT NOT NULL, role TEXT NOT NULL);
         INSERT INTO site VALUES (1, 'alpha.example.test', '8.2'), (2, 'beta.example.test', NULL);
         INSERT INTO database VALUES (10, 'alpha_db', 1), (11, 'beta_db', 2);
         INSERT INTO user VALUES (1, 'fixture_user', 'user');",
    )
    .unwrap();
    conn.execute("INSERT INTO setting VALUES ('version', ?1)", [version])
        .unwrap();
    drop(conn);
    (fixture, path)
}

#[test]
fn synthetic_schema_discovers_and_plans_without_writing() {
    let (_fixture, path) = fixture("2.4.1");
    let before = std::fs::read(&path).unwrap();
    let inventory = CloudPanelDiscovery::discover(&path).unwrap();
    assert_eq!(inventory.source_panel, "CloudPanel");
    assert_eq!(inventory.source_version, "2.4.1");
    assert_eq!(inventory.items.len(), 5);
    let site = inventory
        .items
        .iter()
        .find(|item| item.id == "site_1")
        .unwrap();
    assert_eq!(site.name, "alpha.example.test");
    assert_eq!(site.associations, vec!["db_10"]);
    let plan = Planner::create_plan(&inventory, true);
    assert!(plan.is_dry_run);
    assert!(!plan.actions.is_empty());
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

#[test]
fn synthetic_unsupported_version_is_rejected() {
    let (_fixture, path) = fixture("9.0.0");
    assert!(CloudPanelDiscovery::discover(&path).is_err());
}

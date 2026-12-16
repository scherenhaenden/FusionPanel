//! Bounded SQLite disk-full recovery using the real control store.
#![forbid(unsafe_code)]

use super::{ControlStore, OwnershipMode, StoreError};
use rusqlite::ErrorCode;
use serde_json::json;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;
use uuid::Uuid;

const CHILD: &str = "FP_S50_DISK_FULL_CHILD";
const SEED: Uuid = Uuid::from_u128(1);
const FAILED: Uuid = Uuid::from_u128(2);

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn sqlite_full_recovers_after_process_restart() {
    if let Some(directory) = std::env::var_os(CHILD) {
        let directory = PathBuf::from(directory);
        let mut store = ControlStore::new(directory.join("control.sqlite")).unwrap();
        // This limit applies to this connection only. No host filesystem is filled.
        store
            .conn
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
            .unwrap();
        let pages: u32 = store
            .conn
            .pragma_query_value(None, "page_count", |r| r.get(0))
            .unwrap();
        let limit: u32 = store
            .conn
            .pragma_update_and_check(None, "max_page_count", pages, |r| r.get(0))
            .unwrap();
        assert_eq!(limit, pages);
        let error = store
            .create_resource(
                SEED,
                FAILED,
                OwnershipMode::PlatformManaged,
                json!({"payload": "x".repeat(512 * 1024)}),
            )
            .unwrap_err();
        assert!(
            matches!(error, StoreError::Database(rusqlite::Error::SqliteFailure(ref e, _))
            if e.code == ErrorCode::DiskFull),
            "expected SQLITE_FULL, got {error:?}"
        );
        assert!(store.get_resource(SEED).is_ok());
        assert!(store.get_resource(FAILED).is_err());
        std::fs::write(directory.join("full-observed"), b"SQLITE_FULL").unwrap();
        // Exit without dropping the SQLite connection to exercise reopening its WAL.
        std::process::exit(0);
    }

    let directory = std::env::temp_dir().join(format!("fp-s50-disk-{}", Uuid::new_v4()));
    std::fs::create_dir(&directory).unwrap();
    let scratch = Scratch(directory);
    std::fs::set_permissions(&scratch.0, std::fs::Permissions::from_mode(0o700)).unwrap();
    let db = scratch.0.join("control.sqlite");
    {
        let mut store = ControlStore::new(&db).unwrap();
        store
            .create_resource(
                SEED,
                SEED,
                OwnershipMode::PlatformManaged,
                json!({"stable": true}),
            )
            .unwrap();
    }
    let status = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "s50_disk_full_tests::sqlite_full_recovers_after_process_restart",
            "--nocapture",
        ])
        .env(CHILD, &scratch.0)
        .status()
        .unwrap();
    assert!(status.success(), "disk-full child failed");
    assert_eq!(
        std::fs::read(scratch.0.join("full-observed")).unwrap(),
        b"SQLITE_FULL"
    );

    // A fresh store connection must recover the committed state and accept new writes.
    let mut store = ControlStore::new(&db).unwrap();
    let integrity: String = store
        .conn
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .unwrap();
    assert_eq!(integrity, "ok");
    assert!(store.get_resource(SEED).is_ok());
    assert!(store.get_resource(FAILED).is_err());
    store
        .create_resource(
            SEED,
            FAILED,
            OwnershipMode::PlatformManaged,
            json!({"recovered": true}),
        )
        .unwrap();
    assert!(store.get_resource(FAILED).is_ok());
    drop(store);
    let reopened = ControlStore::new(&db).unwrap();
    assert!(reopened.get_resource(SEED).is_ok() && reopened.get_resource(FAILED).is_ok());
}

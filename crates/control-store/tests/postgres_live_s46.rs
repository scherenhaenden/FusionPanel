//! Live PostgreSQL acceptance. Run only through the disposable hosted CI fixture.
#![forbid(unsafe_code)]
use fusionpanel_control_store::{
    ControlResourceBackend, ControlStore, OwnershipMode, PostgresControlStore, SqliteReplication,
};
use postgres::{config::SslMode, Config};
use rusqlite::Connection;
use serde_json::json;
use std::{path::PathBuf, time::Duration};
use tokio_postgres_rustls::MakeRustlsConnect;
use uuid::Uuid;

#[test]
#[ignore = "requires the disposable hosted PostgreSQL TLS fixture"]
fn postgres_tls_replication_fence_and_leases() {
    assert_eq!(std::env::var("GITHUB_ACTIONS").as_deref(), Ok("true"));
    assert_eq!(
        std::env::var("RUNNER_ENVIRONMENT").as_deref(),
        Ok("github-hosted")
    );
    let _ = rustls::crypto::ring::default_provider().install_default();
    let dsn = std::env::var("FP_S46_PG_DSN").expect("fixture DSN required");
    let wrong_dsn = std::env::var("FP_S46_PG_WRONG_HOST_DSN").expect("wrong-host DSN required");
    let ca = std::fs::read(std::env::var("FP_S46_PG_CA_DER").expect("CA required")).unwrap();
    let wrong_ca =
        std::fs::read(std::env::var("FP_S46_PG_WRONG_CA_DER").expect("wrong CA required")).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let path: PathBuf = temp.path().join("source.sqlite");
    let mut sqlite = ControlStore::new(&path).unwrap();
    let tenant = Uuid::new_v4();
    let first = Uuid::new_v4();
    let second = Uuid::new_v4();
    let third = Uuid::new_v4();
    sqlite
        .create_resource(
            tenant,
            first,
            OwnershipMode::PlatformManaged,
            json!({"value": 1}),
        )
        .unwrap();
    let conn = Connection::open(&path).unwrap();
    conn.execute_batch("CREATE TABLE sample(id INTEGER PRIMARY KEY AUTOINCREMENT, payload BLOB); CREATE INDEX sample_payload ON sample(payload); CREATE VIEW sample_view AS SELECT id,payload FROM sample; INSERT INTO sample VALUES(1,x'00ff'); INSERT INTO sample VALUES(2,x'01'); DELETE FROM sample WHERE id=2;").unwrap();
    let mut replication = SqliteReplication::open(&path).unwrap();
    let source = replication.source_id();

    // Both untrusted CA and hostname mismatch must fail, even on loopback.
    assert!(PostgresControlStore::connect(&dsn, source).is_err());
    assert!(PostgresControlStore::connect_with_ca(&dsn, source, &[wrong_ca]).is_err());
    assert!(
        PostgresControlStore::connect_with_ca(&wrong_dsn, source, std::slice::from_ref(&ca))
            .is_err()
    );
    let mut target =
        PostgresControlStore::connect_with_ca(&dsn, source, std::slice::from_ref(&ca)).unwrap();
    assert!(
        target.get_resource(first).is_err(),
        "writes/reads must remain inactive before cutover"
    );

    // Independently inspect TLS and the actual archived rows.
    let mut roots = rustls::RootCertStore::empty();
    roots
        .add(rustls::pki_types::CertificateDer::from(ca.clone()))
        .unwrap();
    let tls = rustls::ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let mut config: Config = dsn.parse().unwrap();
    config.ssl_mode(SslMode::Require);
    let mut inspect = config.connect(MakeRustlsConnect::new(tls)).unwrap();
    let encrypted: bool = inspect
        .query_one(
            "SELECT ssl FROM pg_stat_ssl WHERE pid=pg_backend_pid()",
            &[],
        )
        .unwrap()
        .get(0);
    assert!(encrypted);

    let snapshot = replication.snapshot(&mut target).unwrap();
    assert_eq!(snapshot.source_id, source);
    assert!(replication.snapshot(&mut target).is_err());
    sqlite
        .create_resource(
            tenant,
            second,
            OwnershipMode::TenantOwned,
            json!({"value": 2}),
        )
        .unwrap();
    conn.execute("UPDATE sample SET payload=x'1234' WHERE id=1", [])
        .unwrap();
    let export = temp.path().join("verified.sqlite");
    assert!(replication
        .export_verified_sqlite(&mut target, &export)
        .is_err());
    assert!(!export.exists());
    let synced = replication.sync(&mut target).unwrap();
    assert!(synced.caught_up && synced.changes >= 3);
    let data: serde_json::Value = inspect.query_one(
        "SELECT data FROM fp_replica_rows WHERE source_id=$1 AND table_name='sample' AND row_id=1",
        &[&source],
    ).unwrap().get(0);
    assert!(data.to_string().contains("1234"));
    assert_eq!(replication.sync(&mut target).unwrap().changes, 0);

    // Reconstruct all tables and schema objects from the archive, and verify
    // binary values and AUTOINCREMENT high-water marks before activation.
    let restored = replication
        .export_verified_sqlite(&mut target, &export)
        .unwrap();
    assert!(restored.caught_up && restored.changes > 0);
    assert!(replication
        .export_verified_sqlite(&mut target, &export)
        .is_err());
    let restored_db = Connection::open(&export).unwrap();
    let payload: Vec<u8> = restored_db
        .query_row("SELECT payload FROM sample_view WHERE id=1", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(payload, vec![0x12, 0x34]);
    restored_db
        .execute("INSERT INTO sample(payload) VALUES(x'ff')", [])
        .unwrap();
    let next_id: i64 = restored_db
        .query_row("SELECT MAX(id) FROM sample", [], |r| r.get(0))
        .unwrap();
    assert_eq!(next_id, 3);
    let index_exists: bool = restored_db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='sample_payload')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(index_exists);
    drop(restored_db);

    // Cutover must replay the last resource write and fence all SQLite resource writes.
    sqlite
        .create_resource(
            tenant,
            third,
            OwnershipMode::ExternallyManaged,
            json!({"value": 3}),
        )
        .unwrap();
    replication.activate_resources(&mut target).unwrap();
    replication.activate_resources(&mut target).unwrap();
    assert!(sqlite
        .create_resource(
            tenant,
            Uuid::new_v4(),
            OwnershipMode::PlatformManaged,
            json!({})
        )
        .is_err());
    assert_eq!(
        target.get_resource(third).unwrap().desired_state,
        json!({"value": 3})
    );
    assert_eq!(target.list_tenant_resources(tenant).unwrap().len(), 3);
    assert!(target
        .list_tenant_resources(Uuid::new_v4())
        .unwrap()
        .is_empty());
    assert!(replication.sync(&mut target).is_err());
    let new_id = Uuid::new_v4();
    target
        .create_resource(
            tenant,
            new_id,
            OwnershipMode::PlatformManaged,
            json!({"value": 4}),
        )
        .unwrap();
    assert_eq!(target.get_resource(new_id).unwrap().revision, 1);

    // Competing connections, expiry, monotonically increasing fencing tokens.
    let mut rival = PostgresControlStore::connect_with_ca(&dsn, source, &[ca]).unwrap();
    let owner = Uuid::new_v4();
    let lease = target
        .acquire_leader("s46-live", owner, Duration::from_secs(2))
        .unwrap()
        .unwrap();
    assert!(rival
        .acquire_leader("s46-live", Uuid::new_v4(), Duration::from_secs(2))
        .unwrap()
        .is_none());
    assert!(target.renew_leader(&lease, Duration::from_secs(2)).unwrap());
    target
        .with_leader(&lease, |tx| {
            tx.query_one("SELECT 1", &[])?;
            Ok(())
        })
        .unwrap();
    std::thread::sleep(Duration::from_secs(3));
    let next = rival
        .acquire_leader("s46-live", Uuid::new_v4(), Duration::from_secs(5))
        .unwrap()
        .unwrap();
    assert!(next.fencing_token > lease.fencing_token);
    assert!(!target.renew_leader(&lease, Duration::from_secs(2)).unwrap());
    assert!(target.with_leader(&lease, |_| Ok(())).is_err());
    rival
        .with_leader(&next, |tx| {
            tx.query_one("SELECT 1", &[])?;
            Ok(())
        })
        .unwrap();
}

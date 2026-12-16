#![forbid(unsafe_code)]
//! Hosted-only qualification of the actual database and backup drivers.
use agent::{
    backup_driver,
    database_driver::{DatabaseDriver, RealDatabaseDriver},
};
use fusionpanel_agent_protocol::{
    BackupCreatePayload, BackupDestination, BackupRestorePayload, BackupTarget, DatabaseEngineKind,
};
use std::process::Command;
use uuid::Uuid;

fn query(
    engine: DatabaseEngineKind,
    database: &str,
    user: &str,
    password: &str,
    sql: &str,
) -> (bool, String) {
    let mut command = match engine {
        DatabaseEngineKind::Postgresql => {
            let mut command = Command::new("psql");
            command
                .args([
                    "-h",
                    "127.0.0.1",
                    "-p",
                    "5432",
                    "-U",
                    user,
                    "-d",
                    database,
                    "-v",
                    "ON_ERROR_STOP=1",
                    "-t",
                    "-A",
                    "-c",
                    sql,
                ])
                .env("PGPASSWORD", password);
            command
        }
        DatabaseEngineKind::Mariadb => {
            let mut command = Command::new("mariadb");
            command
                .args([
                    "--host=127.0.0.1",
                    "--port=3306",
                    &format!("--user={user}"),
                    "--batch",
                    "--skip-column-names",
                    database,
                    "-e",
                    sql,
                ])
                .env("MYSQL_PWD", password);
            command
        }
    };
    let output = command
        .output()
        .expect("hosted database client wrapper unavailable");
    (
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).trim().to_owned(),
    )
}

fn require_query(
    engine: DatabaseEngineKind,
    database: &str,
    user: &str,
    password: &str,
    sql: &str,
) -> String {
    let (ok, output) = query(engine, database, user, password, sql);
    assert!(ok, "database query failed");
    output
}

async fn exercise(engine: DatabaseEngineKind, destination: BackupDestination) {
    let suffix = Uuid::new_v4().simple().to_string()[..10].to_owned();
    let source = format!("src_{suffix}");
    let restored = format!("dst_{suffix}");
    // A name matching an unescaped MariaDB underscore must remain inaccessible.
    let other = format!("srcx{suffix}");
    let owner = format!("usr_{suffix}");
    let outsider = format!("out_{suffix}");
    let password = Uuid::new_v4().simple().to_string();
    let admin = match engine {
        DatabaseEngineKind::Postgresql => "postgres",
        DatabaseEngineKind::Mariadb => "root",
    };
    let admin_password = std::env::var(match engine {
        DatabaseEngineKind::Postgresql => "FUSIONPANEL_PG_PASSWORD",
        DatabaseEngineKind::Mariadb => "FUSIONPANEL_MARIADB_PASSWORD",
    })
    .expect("missing isolated database credential");
    let driver = RealDatabaseDriver;
    for name in [&source, &restored, &other] {
        driver
            .apply_database(engine, name)
            .await
            .expect("create database");
    }
    require_query(engine, &source, admin, &admin_password,
        "CREATE TABLE records (id INT PRIMARY KEY, payload VARCHAR(80)); INSERT INTO records VALUES (1, 'snapshot-v1');");
    driver
        .create_user(engine, &source, &owner, &password)
        .await
        .expect("grant source");
    driver
        .create_user(engine, &other, &outsider, &password)
        .await
        .expect("grant other database");
    assert_eq!(
        require_query(
            engine,
            &source,
            &owner,
            &password,
            "SELECT payload FROM records WHERE id=1;"
        ),
        "snapshot-v1"
    );
    require_query(engine, &source, &owner, &password, "CREATE TABLE owned_by_user (id INT PRIMARY KEY); UPDATE records SET payload='snapshot-v1' WHERE id=1;");
    assert_eq!(
        require_query(engine, &other, &outsider, &password, "SELECT 1;"),
        "1"
    );
    assert!(
        !query(
            engine,
            &source,
            &outsider,
            &password,
            "SELECT * FROM records;"
        )
        .0,
        "foreign user accessed source"
    );
    assert!(
        !query(engine, &other, &owner, &password, "SELECT 1;").0,
        "source user accessed foreign database"
    );
    let backup_id = Uuid::new_v4();
    let tenant_id = Uuid::new_v4();
    let archive_key = format!("tenant-{tenant_id}/{backup_id}.tar.gz");
    let create = BackupCreatePayload {
        backup_id,
        tenant_id,
        archive_key: archive_key.clone(),
        target: BackupTarget::Database {
            database_id: Uuid::new_v4(),
            name: source.clone(),
            engine,
        },
        destination: destination.clone(),
    };
    let digest = backup_driver::execute_backup_create(&create)
        .await
        .expect("create actual backup");
    assert_eq!(digest.len(), 64);
    require_query(
        engine,
        &source,
        admin,
        &admin_password,
        "UPDATE records SET payload='live-v2' WHERE id=1;",
    );
    let restore = BackupRestorePayload {
        backup_id,
        tenant_id,
        archive_key,
        target: BackupTarget::Database {
            database_id: Uuid::new_v4(),
            name: restored.clone(),
            engine,
        },
        destination,
        expected_sha256: Some("0".repeat(64)),
    };
    assert!(
        backup_driver::execute_backup_restore(&restore)
            .await
            .is_err(),
        "corrupt checksum accepted"
    );
    let schema = match engine {
        DatabaseEngineKind::Postgresql => "'public'",
        DatabaseEngineKind::Mariadb => "DATABASE()",
    };
    assert_eq!(require_query(engine, &restored, admin, &admin_password,
        &format!("SELECT COUNT(*) FROM information_schema.tables WHERE table_name='records' AND table_schema={schema};")), "0");
    let restore = BackupRestorePayload {
        expected_sha256: Some(digest),
        ..restore
    };
    backup_driver::execute_backup_restore(&restore)
        .await
        .expect("restore independent database");
    assert_eq!(
        require_query(
            engine,
            &restored,
            admin,
            &admin_password,
            "SELECT payload FROM records WHERE id=1;"
        ),
        "snapshot-v1"
    );
    assert_eq!(
        require_query(
            engine,
            &source,
            admin,
            &admin_password,
            "SELECT payload FROM records WHERE id=1;"
        ),
        "live-v2"
    );
    for name in [&source, &restored, &other] {
        driver
            .delete_database(engine, name)
            .await
            .expect("remove fixture database");
    }
    let maintenance = match engine {
        DatabaseEngineKind::Postgresql => "postgres",
        DatabaseEngineKind::Mariadb => "mysql",
    };
    for user in [&owner, &outsider] {
        let drop = match engine {
            DatabaseEngineKind::Postgresql => format!("DROP USER \"{user}\";"),
            DatabaseEngineKind::Mariadb => format!("DROP USER '{user}'@'%';"),
        };
        require_query(engine, maintenance, admin, &admin_password, &drop);
    }
}

#[tokio::test]
#[ignore = "requires isolated hosted PostgreSQL, MariaDB and S3-compatible services"]
async fn hosted_database_grants_and_local_remote_restore() {
    assert_eq!(std::env::var("GITHUB_ACTIONS").as_deref(), Ok("true"));
    assert_eq!(
        std::env::var("RUNNER_ENVIRONMENT").as_deref(),
        Ok("github-hosted")
    );
    assert_eq!(std::env::var("FP_S44_LIVE").as_deref(), Ok("1"));
    let scratch = tempfile::tempdir().unwrap();
    let local = BackupDestination::Local {
        base_dir: scratch.path().to_string_lossy().into_owned(),
    };
    let remote = BackupDestination::S3 {
        endpoint: std::env::var("FP_S44_S3_ENDPOINT").expect("missing S3 endpoint"),
        bucket: "fp-s44-backups".into(),
        region: "us-east-1".into(),
        access_key: std::env::var("FP_S44_S3_ACCESS").expect("missing S3 access"),
        secret_key: std::env::var("FP_S44_S3_SECRET").expect("missing S3 secret"),
        prefix: None,
    };
    for engine in [DatabaseEngineKind::Postgresql, DatabaseEngineKind::Mariadb] {
        exercise(engine, local.clone()).await;
        exercise(engine, remote.clone()).await;
    }
}

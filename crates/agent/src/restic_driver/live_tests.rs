//! Real local Restic acceptance. Run only with an explicitly provided binary.
use super::*;

fn credentials(password: &str) -> Credentials {
    Credentials {
        password: password.into(),
        aws_access_key: None,
        aws_secret_key: None,
        b2_account_id: None,
        b2_account_key: None,
        google_credentials_file: None,
        ssh_auth_sock: None,
        s3_ca_file: None,
        sftp_transport: None,
    }
}

#[tokio::test]
#[ignore = "requires an explicitly supplied real Restic binary"]
async fn local_restic_backup_restore_and_tenant_isolation() {
    // An ordinary unit-test run does not silently qualify this live gate.
    let binary = std::env::var_os("FP_TEST_RESTIC")
        .expect("BLOCKED: set FP_TEST_RESTIC to a real Restic executable");
    let binary = std::fs::canonicalize(binary).expect("Restic executable is missing");
    assert!(binary.is_file());
    let temp = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(temp.path()).unwrap();
    let sites = root.join("sites");
    let source_a = sites.join("a.example");
    let source_b = sites.join("b.example");
    let repository = root.join("repo");
    let restores = root.join("restores");
    for path in [&source_a, &source_b, &repository, &restores] {
        std::fs::create_dir_all(path).unwrap();
    }
    let policy = PathPolicy::Fixture {
        root: root.clone(),
        executable: binary,
    };
    let restic = Restic {
        repository: Repository::Local(repository.clone()),
        credentials: credentials("local-acceptance-password-only"),
        timeout: Duration::from_secs(60),
    };
    restic.run(&["init"], &policy).await.unwrap();
    std::fs::write(source_a.join("index.txt"), b"tenant A original").unwrap();
    std::fs::write(source_b.join("index.txt"), b"tenant B private").unwrap();
    let a = restic
        .backup_with(&source_a, "tenant-a-site-a", &policy)
        .await
        .unwrap();
    let b = restic
        .backup_with(&source_b, "tenant-b-site-b", &policy)
        .await
        .unwrap();
    assert_ne!(a.id, b.id);
    std::fs::write(source_a.join("index.txt"), b"tenant A changed").unwrap();

    let denied = restores.join("denied");
    assert!(restic
        .restore_with(&b.id, "tenant-a-site-a", &source_a, &denied, &policy)
        .await
        .is_err());
    assert!(!denied.exists());
    // Even a snapshot carrying the expected tag must match the trusted site path.
    let forged = restic
        .backup_with(&source_b, "tenant-a-site-a", &policy)
        .await
        .unwrap();
    assert!(restic
        .restore_with(&forged.id, "tenant-a-site-a", &source_a, &denied, &policy)
        .await
        .is_err());
    assert!(!denied.exists());

    // Restore the A snapshot into an independent directory named for domain B.
    // The existing B source must remain unchanged. URL rewriting is outside this driver.
    let destination = restores.join("b.example");
    restic
        .restore_with(&a.id, "tenant-a-site-a", &source_a, &destination, &policy)
        .await
        .unwrap();
    assert_eq!(
        std::fs::read(destination.join("index.txt")).unwrap(),
        b"tenant A original"
    );
    assert_eq!(
        std::fs::read(source_a.join("index.txt")).unwrap(),
        b"tenant A changed"
    );
    assert_eq!(
        std::fs::read(source_b.join("index.txt")).unwrap(),
        b"tenant B private"
    );
    assert!(restic
        .restore_with(&a.id, "tenant-a-site-a", &source_a, &destination, &policy)
        .await
        .is_err());
    let wrong = Restic {
        repository: Repository::Local(repository),
        credentials: credentials("incorrect-local-password"),
        timeout: Duration::from_secs(60),
    };
    assert!(wrong
        .restore_with(&a.id, "tenant-a-site-a", &source_a, &denied, &policy)
        .await
        .is_err());
    assert!(!denied.exists());
}

#[tokio::test]
#[ignore = "requires an isolated TLS MinIO service and a real Restic binary"]
async fn minio_s3_backup_restore_and_tenant_isolation() {
    let binary = std::fs::canonicalize(std::env::var_os("FP_TEST_RESTIC").expect("Restic binary"))
        .expect("Restic executable");
    let endpoint = std::env::var("FP_TEST_S3_ENDPOINT").expect("isolated MinIO TLS endpoint");
    assert!(endpoint.starts_with("https://127.0.0.1:"));
    let ca = std::env::var_os("FP_TEST_S3_CA").expect("fixture CA");
    let access = std::env::var("FP_TEST_S3_ACCESS").expect("fixture access key");
    let secret = std::env::var("FP_TEST_S3_SECRET").expect("fixture secret key");
    let temp = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(temp.path()).unwrap();
    let source_a = root.join("sites/a.example");
    let source_b = root.join("sites/b.example");
    let restores = root.join("restores");
    for path in [&source_a, &source_b, &restores] {
        std::fs::create_dir_all(path).unwrap();
    }
    let ca_file = root.join("fixture-ca.pem");
    std::fs::copy(ca, &ca_file).unwrap();
    let policy = PathPolicy::Fixture {
        root: root.clone(),
        executable: binary,
    };
    let repository = || Repository::S3 {
        endpoint: endpoint.clone(),
        bucket: "fp-restic-fixture".into(),
        path: "repository".into(),
    };
    let s3_credentials = || Credentials {
        password: "fixture-encryption-password".into(),
        aws_access_key: Some(access.clone()),
        aws_secret_key: Some(secret.clone()),
        b2_account_id: None,
        b2_account_key: None,
        google_credentials_file: None,
        ssh_auth_sock: None,
        s3_ca_file: Some(ca_file.clone()),
        sftp_transport: None,
    };
    let restic = Restic {
        repository: repository(),
        credentials: s3_credentials(),
        timeout: Duration::from_secs(60),
    };
    restic
        .run(&["init"], &policy)
        .await
        .expect("initialize S3 repository");
    std::fs::write(source_a.join("index.txt"), b"tenant A original").unwrap();
    std::fs::write(source_b.join("index.txt"), b"tenant B private").unwrap();
    let a = restic
        .backup_with(&source_a, "tenant-a-site-a", &policy)
        .await
        .unwrap();
    let b = restic
        .backup_with(&source_b, "tenant-b-site-b", &policy)
        .await
        .unwrap();
    assert_ne!(a.id, b.id);
    std::fs::write(source_a.join("index.txt"), b"tenant A changed").unwrap();
    let denied = restores.join("denied");
    assert!(restic
        .restore_with(&b.id, "tenant-a-site-a", &source_a, &denied, &policy)
        .await
        .is_err());
    let forged = restic
        .backup_with(&source_b, "tenant-a-site-a", &policy)
        .await
        .unwrap();
    assert!(restic
        .restore_with(&forged.id, "tenant-a-site-a", &source_a, &denied, &policy)
        .await
        .is_err());
    assert!(!denied.exists());
    let destination = restores.join("b.example");
    restic
        .restore_with(&a.id, "tenant-a-site-a", &source_a, &destination, &policy)
        .await
        .unwrap();
    assert_eq!(
        std::fs::read(destination.join("index.txt")).unwrap(),
        b"tenant A original"
    );
    assert_eq!(
        std::fs::read(source_a.join("index.txt")).unwrap(),
        b"tenant A changed"
    );
    assert_eq!(
        std::fs::read(source_b.join("index.txt")).unwrap(),
        b"tenant B private"
    );
    assert!(restic
        .restore_with(&a.id, "tenant-a-site-a", &source_a, &destination, &policy)
        .await
        .is_err());
    let mut invalid_credentials = s3_credentials();
    invalid_credentials.aws_secret_key = Some("incorrect-fixture-secret".into());
    let invalid = Restic {
        repository: repository(),
        credentials: invalid_credentials,
        timeout: Duration::from_secs(30),
    };
    assert!(invalid
        .restore_with(&a.id, "tenant-a-site-a", &source_a, &denied, &policy)
        .await
        .is_err());
    assert!(!denied.exists());
}

#[tokio::test]
#[ignore = "requires an isolated real SFTP server and a real Restic binary"]
async fn sftp_backup_restore_and_tenant_isolation() {
    use std::os::unix::fs::PermissionsExt;

    let binary = std::fs::canonicalize(std::env::var_os("FP_TEST_RESTIC").expect("Restic binary"))
        .expect("Restic executable");
    let port: u16 = std::env::var("FP_TEST_SFTP_PORT")
        .expect("isolated SFTP port")
        .parse()
        .expect("valid SFTP port");
    assert_ne!(port, 0);
    let temp = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(temp.path()).unwrap();
    let source_a = root.join("sites/a.example");
    let source_b = root.join("sites/b.example");
    let restores = root.join("restores");
    for path in [&source_a, &source_b, &restores] {
        std::fs::create_dir_all(path).unwrap();
    }
    let identity = root.join("identity");
    let bad_identity = root.join("bad_identity");
    let known_hosts = root.join("known_hosts");
    let bad_hosts = root.join("bad_hosts");
    for (variable, destination) in [
        ("FP_TEST_SFTP_IDENTITY", &identity),
        ("FP_TEST_SFTP_BAD_IDENTITY", &bad_identity),
        ("FP_TEST_SFTP_KNOWN_HOSTS", &known_hosts),
        ("FP_TEST_SFTP_BAD_HOSTS", &bad_hosts),
    ] {
        std::fs::copy(std::env::var_os(variable).expect(variable), destination).unwrap();
        std::fs::set_permissions(destination, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
    let policy = PathPolicy::Fixture {
        root: root.clone(),
        executable: binary,
    };
    let repository = || Repository::Sftp {
        user: "fixture".into(),
        host: "127.0.0.1".into(),
        path: "/repository".into(),
    };
    let transport = |identity_file: PathBuf, known_hosts: PathBuf| {
        let mut credentials = credentials("sftp-fixture-encryption-password");
        credentials.sftp_transport = Some(SftpTransport {
            port,
            identity_file,
            known_hosts,
        });
        credentials
    };
    let restic = Restic {
        repository: repository(),
        credentials: transport(identity.clone(), known_hosts.clone()),
        timeout: Duration::from_secs(90),
    };
    restic
        .run(&["init"], &policy)
        .await
        .expect("initialize SFTP repository");
    std::fs::write(source_a.join("index.txt"), b"tenant A original").unwrap();
    std::fs::write(source_b.join("index.txt"), b"tenant B private").unwrap();
    let a = restic
        .backup_with(&source_a, "tenant-a-site-a", &policy)
        .await
        .unwrap();
    let b = restic
        .backup_with(&source_b, "tenant-b-site-b", &policy)
        .await
        .unwrap();
    assert_ne!(a.id, b.id);
    std::fs::write(source_a.join("index.txt"), b"tenant A changed").unwrap();
    let denied = restores.join("denied");
    assert!(restic
        .restore_with(&b.id, "tenant-a-site-a", &source_a, &denied, &policy)
        .await
        .is_err());
    let forged = restic
        .backup_with(&source_b, "tenant-a-site-a", &policy)
        .await
        .unwrap();
    assert!(restic
        .restore_with(&forged.id, "tenant-a-site-a", &source_a, &denied, &policy)
        .await
        .is_err());
    assert!(!denied.exists());
    let destination = restores.join("b.example");
    restic
        .restore_with(&a.id, "tenant-a-site-a", &source_a, &destination, &policy)
        .await
        .unwrap();
    assert_eq!(
        std::fs::read(destination.join("index.txt")).unwrap(),
        b"tenant A original"
    );
    assert_eq!(
        std::fs::read(source_a.join("index.txt")).unwrap(),
        b"tenant A changed"
    );
    assert_eq!(
        std::fs::read(source_b.join("index.txt")).unwrap(),
        b"tenant B private"
    );
    assert!(restic
        .restore_with(&a.id, "tenant-a-site-a", &source_a, &destination, &policy)
        .await
        .is_err());
    for (key, hosts) in [(bad_identity, known_hosts), (identity, bad_hosts)] {
        let invalid = Restic {
            repository: repository(),
            credentials: transport(key, hosts),
            timeout: Duration::from_secs(30),
        };
        assert!(invalid
            .run(&["snapshots", "--json"], &policy)
            .await
            .is_err());
    }
}

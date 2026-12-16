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

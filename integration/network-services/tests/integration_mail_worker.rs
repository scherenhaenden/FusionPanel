#![forbid(unsafe_code)]

// Exercise the worker against real Postfix map tools and running daemons in a
// disposable container. SMTP quota enforcement and IMAP authentication are
// separate product acceptance journeys.
use mail::domain::{EmailAddress, MailQuota, MailboxAccount, PasswordHash};
use network_services::mail_worker::MailWorker;
use sqlx::sqlite::SqlitePoolOptions;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};
use uuid::Uuid;

const CONTAINER: &str = "fusionpanel-test-mail-stack";

fn docker(args: &[&str]) -> String {
    let output = Command::new("docker")
        .args(args)
        .output()
        .expect("docker required");
    assert!(
        output.status.success(),
        "docker {:?}: {}",
        args,
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .expect("docker output must be UTF-8")
        .trim()
        .to_owned()
}

struct Fixture {
    image: String,
    started: bool,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        if self.started {
            let _ = Command::new("docker")
                .args(["rm", "-f", CONTAINER])
                .output();
        }
        let _ = Command::new("docker")
            .args(["image", "rm", &self.image])
            .output();
    }
}

fn executable(path: &Path, contents: &str) {
    std::fs::write(path, contents).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[tokio::test]
async fn test_real_disposable_mail_integration() {
    assert!(
        !Command::new("docker")
            .args(["container", "inspect", CONTAINER])
            .output()
            .expect("docker required")
            .status
            .success(),
        "container name already in use"
    );
    let dir = tempfile::tempdir().unwrap();
    let context = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/e2e/network-services/fixtures/sprint11");
    let image = format!("fp-mail-worker-test-{}", Uuid::new_v4());
    let mut fixture = Fixture {
        image,
        started: false,
    };
    docker(&[
        "build",
        "-q",
        "-f",
        context.join("Dockerfile.mail").to_str().unwrap(),
        "-t",
        &fixture.image,
        context.to_str().unwrap(),
    ]);
    let mount = format!("type=bind,source={0},target={0}", dir.path().display());
    docker(&[
        "run",
        "--rm",
        "-d",
        "--name",
        CONTAINER,
        "--mount",
        &mount,
        &fixture.image,
    ]);
    fixture.started = true;
    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        if Command::new("docker")
            .args(["exec", CONTAINER, "postfix", "status"])
            .output()
            .is_ok_and(|o| o.status.success())
            && Command::new("docker")
                .args(["exec", CONTAINER, "doveadm", "reload"])
                .output()
                .is_ok_and(|o| o.status.success())
        {
            break;
        }
        assert!(Instant::now() < deadline, "mail fixture did not start");
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    let bin = dir.path().join("bin");
    std::fs::create_dir(&bin).unwrap();
    for tool in ["postmap", "doveadm", "postfix"] {
        executable(
            &bin.join(tool),
            &format!("#!/bin/sh\nexec docker exec {CONTAINER} {tool} \"$@\"\n"),
        );
    }
    let original_path = std::env::var_os("PATH").unwrap_or_default();
    let mut paths = vec![bin];
    paths.extend(std::env::split_paths(&original_path));
    std::env::set_var("PATH", std::env::join_paths(paths).unwrap());
    let db_url = format!("sqlite://{}?mode=rwc", dir.path().join("mail.db").display());
    let pool = SqlitePoolOptions::new().connect(&db_url).await.unwrap();
    let domains = dir.path().join("domains");
    let mailboxes = dir.path().join("mailboxes");
    let aliases = dir.path().join("aliases");
    let worker = MailWorker::new(
        pool.clone(),
        domains.clone(),
        mailboxes.clone(),
        aliases.clone(),
    );
    worker.init_db().await.unwrap();
    let account = MailboxAccount::new(
        Uuid::new_v4(),
        EmailAddress::new("admin@test.local").unwrap(),
        PasswordHash::new("$argon2id$v=19$m=4096,t=3,p=1$c29zZXNhbHQ$P/eF6lVf0i7U9yE8B3A=")
            .unwrap(),
        MailQuota::new(1024).unwrap(),
    );
    worker.sync_accounts(&[account]).await.unwrap();
    worker
        .sync_aliases(&[("catchall@test.local", "admin@test.local")])
        .await
        .unwrap();
    for (map, key) in [
        (&domains, "test.local"),
        (&mailboxes, "admin@test.local"),
        (&aliases, "catchall@test.local"),
    ] {
        assert!(!docker(&[
            "exec",
            CONTAINER,
            "postmap",
            "-q",
            key,
            map.to_str().unwrap()
        ])
        .is_empty());
    }
    let user: (String, String, i64) = sqlx::query_as("SELECT username,domain,quota FROM users")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(user, ("admin".into(), "test.local".into(), 1024));
    let alias: (String, String) = sqlx::query_as("SELECT source,destination FROM aliases")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        alias,
        ("catchall@test.local".into(), "admin@test.local".into())
    );
    let bad = MailWorker::new(
        pool.clone(),
        domains,
        mailboxes,
        dir.path().join("missing/aliases"),
    );
    assert!(bad
        .sync_aliases(&[("other@test.local", "admin@test.local")])
        .await
        .is_err());
    let unchanged: (String,) = sqlx::query_as("SELECT source FROM aliases")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(unchanged.0, "catchall@test.local");
    std::env::set_var("PATH", original_path);
}

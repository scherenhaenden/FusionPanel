//! Real PostgreSQL queue contract. Requires the isolated TLS fixture.
#![forbid(unsafe_code)]

use fusionpanel_jobs::{JobState, JobStore, JobStoreError, PostgresJobStore};
use serde_json::json;
use std::collections::HashSet;
use std::sync::{Arc, Barrier};
use std::thread;

#[test]
#[ignore = "requires the isolated Sprint 46 TLS PostgreSQL fixture"]
fn postgres_jobs_migration_claims_fences_and_logs() {
    let dsn = std::env::var("FP_S46_JOBS_PG_DSN").expect("fixture DSN required");
    let ca =
        std::fs::read(std::env::var("FP_S46_JOBS_PG_CA").expect("fixture CA required")).unwrap();
    let wrong = std::fs::read(std::env::var("FP_S46_JOBS_PG_WRONG_CA").expect("wrong CA required"))
        .unwrap();
    assert!(PostgresJobStore::connect_with_ca(&dsn, &[wrong]).is_err());
    let pg = PostgresJobStore::connect_with_ca(&dsn, std::slice::from_ref(&ca)).unwrap();
    assert!(matches!(pg.list(), Err(JobStoreError::BackendInactive)));

    struct SourceFile(std::path::PathBuf);
    impl Drop for SourceFile {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let source_file = SourceFile(
        std::env::temp_dir().join(format!("fp-s46-jobs-{}.sqlite", uuid::Uuid::new_v4())),
    );
    let mut sqlite = JobStore::new(&source_file.0).unwrap();
    // An already-open connection must also observe the persistent fence.
    let other_source = rusqlite::Connection::open(&source_file.0).unwrap();
    let (id, created) = sqlite
        .create_targeted_idempotent(
            "agent_operation",
            &json!({"x":1}),
            "original-key",
            &json!({"x":1}),
            "node-a",
        )
        .unwrap();
    assert!(created);
    let original = sqlite.claim("node-a").unwrap().unwrap();
    sqlite
        .append_log(&id, "node-a", "stdout", "before migration")
        .unwrap();
    pg.migrate_quiesced_sqlite(&mut sqlite).unwrap();
    pg.verify_fenced_source(&sqlite).unwrap();
    let unrelated = JobStore::in_memory().unwrap();
    assert!(pg.verify_fenced_source(&unrelated).is_err());
    assert!(sqlite.create("work", &json!({})).is_err());
    assert!(sqlite.append_log(&id, "node-a", "stdout", "late").is_err());
    assert!(other_source
        .execute("UPDATE jobs SET state='failed'", [])
        .is_err());
    drop(other_source);
    let reopened_source = rusqlite::Connection::open(&source_file.0).unwrap();
    for sql in [
        "INSERT INTO jobs SELECT 'new-id',kind,payload,state,worker_id,target_node,error_text,NULL,NULL,created_at,updated_at,claim_epoch,reconciled FROM jobs LIMIT 1",
        "UPDATE jobs SET state='failed'",
        "DELETE FROM jobs",
        "INSERT INTO job_logs SELECT job_id,999,stream,text,created_at FROM job_logs LIMIT 1",
        "UPDATE job_logs SET text='changed'",
        "DELETE FROM job_logs",
    ] {
        let error = reopened_source.execute(sql, []).unwrap_err().to_string();
        assert!(error.contains("job queue migrated to PostgreSQL"), "{sql}: {error}");
    }
    drop(reopened_source);
    assert!(matches!(
        pg.migrate_quiesced_sqlite(&mut sqlite),
        Err(JobStoreError::MigrationConflict)
    ));
    assert_eq!(pg.get(&id).unwrap().claim_epoch, original.claim_epoch);
    assert_eq!(pg.get_target_node(&id).unwrap().as_deref(), Some("node-a"));
    assert_eq!(pg.list_logs(&id).unwrap()[0].text, "before migration");
    assert_eq!(
        pg.create_targeted_idempotent(
            "agent_operation",
            &json!({"x":1}),
            "original-key",
            &json!({"x":1}),
            "node-a"
        )
        .unwrap(),
        (id.clone(), false)
    );
    assert!(matches!(
        pg.create_targeted_idempotent(
            "agent_operation",
            &json!({"x":1}),
            "original-key",
            &json!({"x":1}),
            "node-b"
        ),
        Err(JobStoreError::IdempotencyConflict)
    ));
    assert!(matches!(
        pg.append_log_fenced(&id, "node-b", original.claim_epoch, "stdout", "bad"),
        Err(JobStoreError::WrongWorker)
    ));
    assert!(matches!(
        pg.append_log_fenced(
            &id,
            "node-a",
            original.claim_epoch,
            "stdout",
            &"é".repeat(2049)
        ),
        Err(JobStoreError::LogTextTooLong { .. })
    ));
    pg.transition_for_worker_fenced(
        &id,
        "node-a",
        original.claim_epoch,
        JobState::Succeeded,
        None,
    )
    .unwrap();
    assert!(matches!(
        pg.reconcile_and_retry(&id, false, true),
        Err(JobStoreError::ReconciliationRequired)
    ));
    pg.reconcile_and_retry(&id, true, true).unwrap();
    let retry = pg.claim("node-a").unwrap().unwrap();
    assert!(retry.claim_epoch > original.claim_epoch);
    assert!(matches!(
        pg.transition_for_worker_fenced(
            &id,
            "node-a",
            original.claim_epoch,
            JobState::Failed,
            None
        ),
        Err(JobStoreError::StaleClaimEpoch { .. })
    ));
    assert!(matches!(
        pg.append_log_fenced(&id, "node-a", original.claim_epoch, "stdout", "stale"),
        Err(JobStoreError::StaleClaimEpoch { .. })
    ));
    pg.append_log_fenced(
        &id,
        "node-a",
        retry.claim_epoch,
        "system",
        "after migration",
    )
    .unwrap();
    let logs = pg.list_logs(&id).unwrap();
    assert_eq!(
        logs.iter().map(|l| l.sequence).collect::<Vec<_>>(),
        vec![1, 2]
    );
    pg.transition_for_worker_fenced(&id, "node-a", retry.claim_epoch, JobState::Succeeded, None)
        .unwrap();

    for n in 0..40 {
        pg.create("work", &json!({"n":n})).unwrap();
    }
    let barrier = Arc::new(Barrier::new(4));
    let threads: Vec<_> = (0..4)
        .map(|n| {
            let dsn = dsn.clone();
            let ca = ca.clone();
            let barrier = Arc::clone(&barrier);
            thread::spawn(move || {
                let client = PostgresJobStore::connect_with_ca(&dsn, &[ca]).unwrap();
                let worker = format!("worker-{n}");
                barrier.wait();
                let (same_id, inserted) = client
                    .create_idempotent(
                        "work",
                        &json!({"same":true}),
                        "concurrent-key",
                        &json!({"same":true}),
                    )
                    .unwrap();
                let mut ids = Vec::new();
                while let Some(job) = client.claim(&worker).unwrap() {
                    client
                        .append_log_fenced(&job.id, &worker, job.claim_epoch, "stdout", "done")
                        .unwrap();
                    client
                        .transition_for_worker_fenced(
                            &job.id,
                            &worker,
                            job.claim_epoch,
                            JobState::Succeeded,
                            None,
                        )
                        .unwrap();
                    ids.push(job.id);
                }
                (same_id, inserted, ids)
            })
        })
        .collect();
    let results: Vec<_> = threads.into_iter().map(|t| t.join().unwrap()).collect();
    assert!(results.iter().all(|r| r.0 == results[0].0));
    assert_eq!(results.iter().filter(|r| r.1).count(), 1);
    let ids: Vec<_> = results.iter().flat_map(|r| r.2.iter().cloned()).collect();
    assert_eq!(ids.len(), 41);
    assert_eq!(ids.iter().collect::<HashSet<_>>().len(), 41);
    // A lower scan ID can complete after a higher one. Wrapping the cursor
    // must recover it, and non-agent operations must stay excluded.
    let first = pg.create("agent_operation", &json!({"order": 1})).unwrap();
    let second = pg.create("agent_operation", &json!({"order": 2})).unwrap();
    let a = pg.claim("scan-worker").unwrap().unwrap();
    let b = pg.claim("scan-worker").unwrap().unwrap();
    assert_eq!(a.id, first);
    assert_eq!(b.id, second);
    pg.transition_for_worker_fenced(
        &b.id,
        "scan-worker",
        b.claim_epoch,
        JobState::Succeeded,
        None,
    )
    .unwrap();
    let page = pg.succeeded_after(0, 100).unwrap();
    let cursor = page.iter().find(|(_, job)| job.id == second).unwrap().0;
    assert!(!page.iter().any(|(_, job)| job.id == first));
    pg.transition_for_worker_fenced(
        &a.id,
        "scan-worker",
        a.claim_epoch,
        JobState::Succeeded,
        None,
    )
    .unwrap();
    assert!(pg.succeeded_after(cursor, 100).unwrap().is_empty());
    assert!(pg
        .succeeded_after(0, 100)
        .unwrap()
        .iter()
        .any(|(_, job)| job.id == first));
    drop(pg);
    let reopened = PostgresJobStore::connect_with_ca(&dsn, &[ca]).unwrap();
    assert_eq!(reopened.get(&id).unwrap().state, JobState::Succeeded);
    assert_eq!(reopened.list_logs(&id).unwrap().len(), 2);
    reopened.verify_fenced_source(&sqlite).unwrap();
    let tamper = rusqlite::Connection::open(&source_file.0).unwrap();
    tamper
        .execute_batch("DROP TRIGGER fp_jobs_fence_update")
        .unwrap();
    assert!(matches!(
        reopened.verify_fenced_source(&sqlite),
        Err(JobStoreError::MigrationConflict)
    ));
}

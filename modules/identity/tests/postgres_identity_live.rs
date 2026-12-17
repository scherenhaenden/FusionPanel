//! Real TLS PostgreSQL identity contract. Run only with the isolated fixture.
#![forbid(unsafe_code)]
use chrono::Utc;
use identity::{
    PostgresIdentityStore, Role, RoleBinding, Scope, Session, SqliteIdentityStore, TenantId, User,
};
use std::sync::{Arc, Barrier};
use std::thread;

#[test]
#[ignore = "requires isolated TLS PostgreSQL fixture"]
fn postgres_identity_contract() {
    let dsn = std::env::var("FP_S46_IDENTITY_PG_DSN").unwrap();
    let ca = std::fs::read(std::env::var("FP_S46_IDENTITY_PG_CA").unwrap()).unwrap();
    let wrong = std::fs::read(std::env::var("FP_S46_IDENTITY_PG_WRONG_CA").unwrap()).unwrap();
    assert!(PostgresIdentityStore::connect_with_ca(&dsn, &[wrong]).is_err());
    let store = PostgresIdentityStore::connect_with_ca(&dsn, std::slice::from_ref(&ca)).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("identity.sqlite");
    let source = SqliteIdentityStore::open(&path).unwrap();
    let raw = rusqlite::Connection::open(&path).unwrap();
    let a = TenantId::new_v4();
    let b = TenantId::new_v4();
    let user = User::new(
        "shared".into(),
        "shared@example.test".into(),
        "synthetic-hash".into(),
    )
    .unwrap();
    let other = User::new(
        "other".into(),
        "other@example.test".into(),
        "synthetic-hash".into(),
    )
    .unwrap();
    source.create_user(&user).unwrap();
    source.create_user(&other).unwrap();
    let role = Role::tenant_admin();
    for (id, tenant) in [(user.id(), a), (user.id(), b), (other.id(), b)] {
        source
            .save_role_binding(&RoleBinding {
                user_id: id,
                role: role.clone(),
                scope: Scope::Tenant { tenant_id: tenant },
            })
            .unwrap();
    }
    let sa = Session::new(user.id(), a, 3600, 1800).unwrap();
    let sb = Session::new(user.id(), b, 3600, 1800).unwrap();
    source.save_session(&sa).unwrap();
    source.save_session(&sb).unwrap();

    assert!(store.get_user(user.id()).is_err());
    assert!(store.verify_fenced_source(&source).is_err());
    raw.execute("UPDATE role_bindings SET role_json='invalid'", [])
        .unwrap();
    assert!(store.migrate_quiesced_sqlite(&source).is_err());
    raw.execute(
        "UPDATE role_bindings SET role_json=?1",
        [serde_json::to_string(&role).unwrap()],
    )
    .unwrap();
    assert!(source.get_user(user.id()).unwrap().is_some());
    store.migrate_quiesced_sqlite(&source).unwrap();
    store.verify_fenced_source(&source).unwrap();
    assert!(store
        .verify_fenced_source(&SqliteIdentityStore::in_memory().unwrap())
        .is_err());
    assert!(store.get_user(user.id()).is_err());
    store.verify_fenced_source(&source).unwrap();
    assert!(store.migrate_quiesced_sqlite(&source).is_err());
    for sql in [
        "UPDATE users SET email='changed@example.test'",
        "UPDATE sessions SET revoked=1",
        "DELETE FROM role_bindings",
        "INSERT INTO revocations VALUES('tenant','test','2026-01-01T00:00:00Z','test')",
    ] {
        assert!(raw.execute(sql, []).is_err(), "{sql}");
    }
    assert_eq!(
        store.get_user_by_username("shared").unwrap().unwrap().id(),
        user.id()
    );
    assert!(store.create_user(&user).is_err());
    assert_eq!(store.get_user_role_bindings(user.id()).unwrap().len(), 2);
    assert_eq!(store.list_users_for_tenant(a).unwrap().len(), 1);
    assert_eq!(store.list_users_for_tenant(b).unwrap().len(), 2);
    assert_eq!(store.list_tenant_sessions(a).unwrap().len(), 1);
    store.authenticate_session(sa.id(), Utc::now()).unwrap();
    store.update_session_touch(sb.id(), Utc::now()).unwrap();
    store.revoke_session(sa.id(), "test").unwrap();
    assert!(store.authenticate_session(sa.id(), Utc::now()).is_err());
    assert!(store.save_session(&sa).is_err());
    assert!(store.authenticate_session(sb.id(), Utc::now()).is_ok());

    // Independent clients observe a bulk revocation immediately.
    let other_client =
        PostgresIdentityStore::connect_with_ca(&dsn, std::slice::from_ref(&ca)).unwrap();
    other_client.verify_fenced_source(&source).unwrap();
    let store = Arc::new(store);
    let barrier = Arc::new(Barrier::new(2));
    let thread_store = Arc::clone(&store);
    let thread_barrier = Arc::clone(&barrier);
    let worker = thread::spawn(move || {
        thread_barrier.wait();
        thread_store
            .record_revocation("tenant", &b.to_string(), "test")
            .unwrap();
    });
    barrier.wait();
    worker.join().unwrap();
    assert!(other_client.is_revoked(&sb).unwrap());
    assert!(other_client
        .authenticate_session(sb.id(), Utc::now())
        .is_err());
    assert!(store.delete_user_for_tenant(a, user.id()).unwrap());
    assert!(store.get_user(user.id()).unwrap().is_some());
    assert!(store.delete_user_for_tenant(b, user.id()).unwrap());
    assert!(store.get_user(user.id()).unwrap().is_none());
    assert!(store.get_session(sb.id()).unwrap().is_none());
    assert!(store.get_user(other.id()).unwrap().is_some());
    drop(store);
    let reopened = PostgresIdentityStore::connect_with_ca(&dsn, &[ca]).unwrap();
    assert!(reopened.get_user(other.id()).is_err());
    reopened.verify_fenced_source(&source).unwrap();
    assert!(reopened.get_user(user.id()).unwrap().is_none());
}

#![forbid(unsafe_code)]

use chrono::{Duration, Utc};
use identity::{IdentityError, Session, SqliteIdentityStore, TenantId, User};

fn fixture() -> (SqliteIdentityStore, User, Session) {
    let store = SqliteIdentityStore::in_memory().unwrap();
    let user = User::new(
        "session-test".into(),
        "session@example.test".into(),
        "test-hash".into(),
    )
    .unwrap();
    store.create_user(&user).unwrap();
    let session = Session::new(user.id(), TenantId::new_v4(), 3600, 1800).unwrap();
    store.save_session(&session).unwrap();
    (store, user, session)
}

#[test]
fn validates_and_rejects_all_revocation_scopes() {
    for scope in ["session", "user", "tenant"] {
        let (store, _, session) = fixture();
        assert!(store.authenticate_session(session.id(), Utc::now()).is_ok());
        let target = match scope {
            "session" => session.id().to_string(),
            "user" => session.user_id().to_string(),
            _ => session.tenant_id().to_string(),
        };
        store.record_revocation(scope, &target, "test").unwrap();
        assert!(matches!(
            store.authenticate_session(session.id(), Utc::now()),
            Err(IdentityError::SessionRevoked { .. })
        ));
    }
}

#[test]
fn expired_and_individually_revoked_sessions_are_rejected() {
    let (store, _, session) = fixture();
    assert!(matches!(
        store.authenticate_session(session.id(), Utc::now() + Duration::hours(2)),
        Err(IdentityError::SessionExpired)
    ));
    store.revoke_session(session.id(), "logout").unwrap();
    assert!(matches!(
        store.authenticate_session(session.id(), Utc::now()),
        Err(IdentityError::SessionRevoked { .. })
    ));
}

#[test]
fn missing_or_suspended_users_cannot_authenticate() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("identity.sqlite");
    let store = SqliteIdentityStore::open(&path).unwrap();
    let user = User::new(
        "session-test".into(),
        "session@example.test".into(),
        "test-hash".into(),
    )
    .unwrap();
    store.create_user(&user).unwrap();
    let session = Session::new(user.id(), TenantId::new_v4(), 3600, 1800).unwrap();
    store.save_session(&session).unwrap();
    let connection = rusqlite::Connection::open(path).unwrap();
    connection
        .execute("UPDATE users SET status = 'suspended'", [])
        .unwrap();
    assert!(store
        .authenticate_session(session.id(), Utc::now())
        .is_err());
    connection.execute("DELETE FROM users", []).unwrap();
    assert!(store
        .authenticate_session(session.id(), Utc::now())
        .is_err());
}

#[test]
fn storage_errors_fail_closed() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("identity.sqlite");
    let store = SqliteIdentityStore::open(&path).unwrap();
    let user = User::new(
        "session-test".into(),
        "session@example.test".into(),
        "test-hash".into(),
    )
    .unwrap();
    store.create_user(&user).unwrap();
    let session = Session::new(user.id(), TenantId::new_v4(), 3600, 1800).unwrap();
    store.save_session(&session).unwrap();
    let connection = rusqlite::Connection::open(path).unwrap();
    connection.execute("DROP TABLE revocations", []).unwrap();
    assert!(matches!(
        store.authenticate_session(session.id(), Utc::now()),
        Err(IdentityError::Storage { .. })
    ));
}

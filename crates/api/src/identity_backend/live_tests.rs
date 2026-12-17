//! Real HTTP authentication against an isolated TLS PostgreSQL instance.
#![forbid(unsafe_code)]

use super::{configured, configured_with};
use crate::{alerts, app, jobs_backend::ApiJobs, metrics, AppState};
use fusionpanel_control_store::ControlStore;
use identity::{
    PasswordManager, PostgresIdentityStore, Role, RoleBinding, Scope, SqliteIdentityStore,
    TenantId, User,
};
use std::{path::PathBuf, sync::Arc};
use tokio::{net::TcpListener, sync::Mutex};

fn state(store: Arc<Mutex<dyn identity::IdentityBackend>>) -> AppState {
    AppState {
        admin_token: Arc::new("isolated-test-admin".into()),
        identity_store: store,
        control_store: Arc::new(Mutex::new(ControlStore::new_in_memory().unwrap())),
        jobs_store: Arc::new(Mutex::new(ApiJobs::in_memory().unwrap())),
        metrics_store: metrics::shared_store(),
        alerts_store: alerts::test_store(),
        frontend_dir: None,
        billing_backend: crate::billing_backend::BillingBackend::Sqlite,
    }
}

async fn serve(state: AppState) -> (String, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let task = tokio::spawn(async move { axum::serve(listener, app(state)).await.unwrap() });
    (format!("http://{addr}"), task)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires isolated TLS PostgreSQL fixture and identity environment"]
async fn postgres_identity_api_auth() {
    let directory = tempfile::tempdir().unwrap();
    let path: PathBuf = directory.path().join("identity.sqlite");
    let prepare_path = path.clone();
    let (store, user, tenant) = tokio::task::spawn_blocking(move || {
        let source = SqliteIdentityStore::open(&prepare_path).unwrap();
        let user = User::new(
            "api-user".into(),
            "api@example.test".into(),
            PasswordManager::hash_password("test-password-123").unwrap(),
        )
        .unwrap();
        let tenant = TenantId::new_v4();
        source.create_user(&user).unwrap();
        source
            .save_role_binding(&RoleBinding {
                user_id: user.id(),
                role: Role::tenant_admin(),
                scope: Scope::Tenant { tenant_id: tenant },
            })
            .unwrap();
        // Configuration must reject an unfenced source, even with valid TLS.
        assert!(configured(&prepare_path).is_err());
        let dsn = std::env::var("FUSIONPANEL_IDENTITY_POSTGRES_DSN").unwrap();
        let ca = std::fs::read(std::env::var_os("FUSIONPANEL_IDENTITY_POSTGRES_CA_DER").unwrap())
            .unwrap();
        let pg = PostgresIdentityStore::connect_with_ca(&dsn, &[ca]).unwrap();
        pg.migrate_quiesced_sqlite(&source).unwrap();
        // Removing the PostgreSQL settings must not silently reopen SQLite.
        assert!(configured_with(&prepare_path, None, None).is_err());
        let store = configured(&prepare_path).unwrap();
        (store, user.id(), tenant)
    })
    .await
    .unwrap();
    let client = reqwest::Client::new();
    let (base, server) = serve(state(store)).await;
    let bad = client
        .post(format!("{base}/v1/auth/login"))
        .json(&serde_json::json!({"username":"api-user", "password":"wrong"}))
        .send()
        .await
        .unwrap();
    assert_eq!(bad.status(), reqwest::StatusCode::UNAUTHORIZED);
    let login = client
        .post(format!("{base}/v1/auth/login"))
        .json(&serde_json::json!({"username":"api-user", "password":"test-password-123"}))
        .send()
        .await
        .unwrap();
    assert_eq!(login.status(), reqwest::StatusCode::OK);
    let cookie = login.headers()[reqwest::header::SET_COOKIE]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    let me = client
        .get(format!("{base}/v1/auth/me"))
        .header(reqwest::header::COOKIE, &cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(me.status(), reqwest::StatusCode::OK);
    let body: serde_json::Value = me.json().await.unwrap();
    assert_eq!(body["user_id"], user.to_string());
    assert_eq!(body["tenant_id"], tenant.to_string());
    assert!(!body["roles"].as_array().unwrap().is_empty());
    server.abort();
    let _ = server.await;
    // Reopen against the same source and destination and check the session persists.
    let reopen_path = path.clone();
    let reopened = tokio::task::spawn_blocking(move || configured(&reopen_path))
        .await
        .unwrap()
        .unwrap();
    let (base, server) = serve(state(reopened)).await;
    let me = client
        .get(format!("{base}/v1/auth/me"))
        .header(reqwest::header::COOKIE, &cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(me.status(), reqwest::StatusCode::OK);
    let logout = client
        .post(format!("{base}/v1/auth/logout"))
        .header(reqwest::header::COOKIE, &cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(logout.status(), reqwest::StatusCode::OK);
    let revoked = client
        .get(format!("{base}/v1/auth/me"))
        .header(reqwest::header::COOKIE, &cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(revoked.status(), reqwest::StatusCode::UNAUTHORIZED);
    server.abort();
    let _ = server.await;
}

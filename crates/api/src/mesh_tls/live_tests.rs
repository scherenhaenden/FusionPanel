//! Test-only server for the hosted mTLS restart exercise.
use super::*;
use std::path::PathBuf;

#[tokio::test]
#[ignore = "requires an isolated fixture directory and orchestrator"]
async fn serve_fixture() {
    let dir = PathBuf::from(std::env::var_os("FP_S46_MTLS_DIR").expect("fixture directory"));
    let read = |name| std::fs::read(dir.join(name)).unwrap();
    let config = load_bytes(
        &read("ca.pem"),
        &read("server.pem"),
        &read("server.key"),
        &read("enrollments.json"),
    )
    .unwrap();
    let db = dir.join("api.sqlite");
    let mut store = fusionpanel_control_store::ControlStore::new(&db).unwrap();
    let node = Uuid::from_u128(42);
    if !store.node_exists(node).unwrap() {
        store
            .register_node(
                node,
                "fixture-node",
                &crate::node_jobs::hash_token("fixture-node-token"),
                "1970-01-01T00:00:00Z",
            )
            .unwrap();
    }
    let state = crate::AppState {
        admin_token: Arc::new("fixture-admin-token".into()),
        identity_store: Arc::new(tokio::sync::Mutex::new(
            identity::SqliteIdentityStore::open(&db).unwrap(),
        )),
        control_store: Arc::new(tokio::sync::Mutex::new(store)),
        jobs_store: Arc::new(tokio::sync::Mutex::new(
            crate::jobs_backend::ApiJobs::new(&db).unwrap(),
        )),
        metrics_store: crate::metrics::shared_store(),
        alerts_store: crate::alerts::test_store(),
        frontend_dir: None,
        billing_backend: crate::billing_backend::BillingBackend::Sqlite,
    };
    let address = std::fs::read_to_string(dir.join("address")).unwrap();
    let listener = TcpListener::bind(address.trim()).await.unwrap();
    std::fs::write(dir.join("ready"), b"ready").unwrap();
    serve_configured(listener, crate::app(state), std::future::pending(), config)
        .await
        .unwrap();
}

/// Starts the operator API and the real mesh against the same isolated store.
#[tokio::test]
#[ignore = "requires the two-identity qualification fixture"]
async fn serve_two_identity_fixture() {
    let dir = PathBuf::from(std::env::var_os("FP_S46_IDENTITIES_DIR").expect("fixture directory"));
    let db = dir.join("api.sqlite");
    let store = fusionpanel_control_store::ControlStore::new(&db).unwrap();
    let state = crate::AppState {
        admin_token: Arc::new("fixture-admin-token".into()),
        identity_store: Arc::new(tokio::sync::Mutex::new(
            identity::SqliteIdentityStore::open(&db).unwrap(),
        )),
        control_store: Arc::new(tokio::sync::Mutex::new(store)),
        jobs_store: Arc::new(tokio::sync::Mutex::new(
            crate::jobs_backend::ApiJobs::new(&db).unwrap(),
        )),
        metrics_store: crate::metrics::shared_store(),
        alerts_store: crate::alerts::test_store(),
        frontend_dir: None,
        billing_backend: crate::billing_backend::BillingBackend::Sqlite,
    };
    let operator_address = std::fs::read_to_string(dir.join("operator-address")).unwrap();
    let operator = TcpListener::bind(operator_address.trim()).await.unwrap();
    let app = crate::app(state);
    let operator_app = app.clone();
    tokio::spawn(async move { axum::serve(operator, operator_app).await.unwrap() });
    std::fs::write(dir.join("operator-ready"), b"ready").unwrap();
    // The operator registers the nodes before the mesh inventory is loaded.
    while !dir.join("enrollments-ready").exists() {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let read = |name| std::fs::read(dir.join(name)).unwrap();
    let config = load_bytes(
        &read("ca.pem"),
        &read("server.pem"),
        &read("server.key"),
        &read("enrollments.json"),
    )
    .unwrap();
    let mesh_address = std::fs::read_to_string(dir.join("address")).unwrap();
    let listener = TcpListener::bind(mesh_address.trim()).await.unwrap();
    std::fs::write(dir.join("mesh-ready"), b"ready").unwrap();
    serve_configured(listener, app, std::future::pending(), config)
        .await
        .unwrap();
}

/// Start the production router, PostgreSQL maintenance and mTLS listener in
/// separate processes. Certificate bytes come only from the isolated fixture.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires the isolated PostgreSQL failover fixture"]
async fn serve_failover_fixture() {
    let dir = PathBuf::from(std::env::var_os("FP_S46_FAILOVER_DIR").unwrap());
    let replica = std::env::var("FP_S46_FAILOVER_REPLICA").unwrap();
    assert!(matches!(replica.as_str(), "a" | "b"));
    let db = dir.join("api.sqlite");
    let (state, resources) = tokio::task::spawn_blocking(move || {
        let mut store = fusionpanel_control_store::ControlStore::new(&db).unwrap();
        crate::node_jobs::configure_nodes(&mut store).unwrap();
        let resources = crate::resource_api::PostgresResources::from_env()
            .unwrap()
            .unwrap();
        let state = crate::AppState {
            admin_token: Arc::new("fixture-admin-token".into()),
            identity_store: crate::identity_backend::configured(&db).unwrap(),
            control_store: Arc::new(tokio::sync::Mutex::new(store)),
            jobs_store: Arc::new(tokio::sync::Mutex::new(
                crate::jobs_backend::ApiJobs::new(&db).unwrap(),
            )),
            metrics_store: crate::metrics::shared_store(),
            alerts_store: crate::alerts::test_store(),
            frontend_dir: None,
            billing_backend: crate::billing_backend::BillingBackend::Sqlite,
        };
        (state, resources)
    })
    .await
    .unwrap();
    resources.spawn_maintenance();
    let app = crate::app(state).layer(axum::Extension(resources));
    let read = |name| std::fs::read(dir.join(name)).unwrap();
    let config = load_bytes(
        &read("ca.pem"),
        &read("server.pem"),
        &read("server.key"),
        &read("enrollments.json"),
    )
    .unwrap();
    let address = |kind| std::fs::read_to_string(dir.join(format!("{replica}-{kind}"))).unwrap();
    let operator = TcpListener::bind(address("operator").trim()).await.unwrap();
    let mesh = TcpListener::bind(address("mesh").trim()).await.unwrap();
    let operator_app = app.clone();
    tokio::spawn(async move { axum::serve(operator, operator_app).await.unwrap() });
    std::fs::write(dir.join(format!("{replica}-ready")), b"ready").unwrap();
    serve_configured(mesh, app, std::future::pending(), config)
        .await
        .unwrap();
}

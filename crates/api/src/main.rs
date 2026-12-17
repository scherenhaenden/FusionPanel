#![forbid(unsafe_code)]

mod active_active;
mod admin;
mod admin_ext;
mod agent_sandbox;
mod aiops;
mod airgap_sync;
mod alerts;
mod audit_mfa;
mod backup_ext;
mod backups;
mod baremetal;
mod billing;
mod billing_backend;
mod billing_v2;
mod brokers;
mod build_runtime;
mod capacity_market;
mod carbon_aware;
mod cellular;
mod chaos_pentest;
mod cicd_ext;
mod cloudpanel_ext;
mod compliance_auto;
mod compliance_ext;
mod confidential_tee;
mod containers;
mod containers_adv_ext;
mod contracts_ext;
mod cron;
mod cron_backend;
mod databases;
mod databases_backend;
mod deep_observability;
mod deployments;
mod dev_portal;
mod distributed_gpu;
mod dns;
mod ebpf_guard;
mod edge_functions;
mod federation;
mod files;
mod finops;
mod ga_ext;
mod ga_v3;
mod ga_v4;
mod gameday_redteam;
mod geo_dns;
mod gitops;
mod gpu_inference;
mod ha_db_clusters;
mod ha_mig_ext;
mod host_security_api;
mod host_services_api;
mod iac_parity;
mod identity_backend;
mod jobs_backend;
mod kubernetes;
mod limits_ext;
mod live_migration;
mod livepatch;
mod mail;
mod mesh_50k;
mod mesh_tls;
mod metrics;
mod migrations;
mod mobility_ext;
mod net_db_ext;
mod node_jobs;
mod object_storage;
mod oci_registry;
mod otel_ext;
mod php_ext;
mod plugins;
mod policy_engine;
mod pq_crypto;
mod realtime;
mod resource_api;
mod siem_forensics;
mod slsa_l4;
mod sovereign_edge;
mod telemetry;
mod vector_store;
mod webhook_runtime;
mod websites;
mod websites_backend;
mod wordpress;
mod wp_fleet_ext;
mod zero_trust;

use axum::{
    body::Body,
    extract::State,
    http::{
        header::{AUTHORIZATION, CONTENT_TYPE, COOKIE},
        StatusCode, Uri,
    },
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use fusionpanel_control_store::ControlStore;
#[cfg(test)]
use identity::SqliteIdentityStore;
use identity::{IdentityBackend, SessionId};
use integration_identity::{auth_routes, AuthState};
use serde::Serialize;
use std::{
    env,
    path::{Component, Path, PathBuf},
    sync::Arc,
};
use subtle::ConstantTimeEq;
use tokio::net::TcpListener;
use tokio::signal;
use tokio::sync::Mutex;
use tower_cookies::CookieManagerLayer;

#[derive(Clone)]
struct AppState {
    billing_backend: billing_backend::BillingBackend,
    admin_token: Arc<String>,
    identity_store: Arc<Mutex<dyn IdentityBackend>>,
    control_store: Arc<Mutex<ControlStore>>,
    jobs_store: Arc<Mutex<crate::jobs_backend::ApiJobs>>,
    metrics_store: metrics::SharedMetricsStore,
    alerts_store: Arc<Mutex<observability::alert_store::AlertStore>>,
    frontend_dir: Option<PathBuf>,
}

#[derive(Serialize)]
struct HealthResponse {
    status: &'static str,
    service: &'static str,
    version: &'static str,
}

#[derive(Serialize)]
struct CapabilitiesResponse {
    capabilities: Vec<&'static str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    unavailable: Vec<&'static str>,
}

#[derive(Debug, Serialize)]
struct ErrorResponse {
    error: ErrorDetail,
}

#[derive(Debug, Serialize)]
struct ErrorDetail {
    code: &'static str,
    message: &'static str,
}

impl IntoResponse for ErrorResponse {
    fn into_response(self) -> Response {
        let status = match self.error.code {
            "unauthorized" => StatusCode::UNAUTHORIZED,
            "not_found" => StatusCode::NOT_FOUND,
            "bad_request" => StatusCode::BAD_REQUEST,
            "conflict" => StatusCode::CONFLICT,
            "forbidden" => StatusCode::FORBIDDEN,
            "rate_limited" => StatusCode::TOO_MANY_REQUESTS,
            "service_unavailable" => StatusCode::SERVICE_UNAVAILABLE,
            _ => StatusCode::INTERNAL_SERVER_ERROR,
        };
        let mut resp = (status, Json(self)).into_response();
        if status == StatusCode::TOO_MANY_REQUESTS {
            resp.headers_mut().insert(
                axum::http::header::RETRY_AFTER,
                axum::http::HeaderValue::from_static("60"),
            );
        }
        resp
    }
}

async fn health_handler() -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok",
        service: "fusionpanel-api",
        version: option_env!("FUSIONPANEL_BUILD_VERSION").unwrap_or("development"),
    })
}

fn extract_session_from_cookies(headers: &axum::http::HeaderMap) -> Option<String> {
    let cookie_header = headers.get(COOKIE)?.to_str().ok()?;
    for cookie in cookie_header.split(';') {
        let cookie = cookie.trim();
        if let Some(val) = cookie
            .strip_prefix("SESSION_ID=")
            .or_else(|| cookie.strip_prefix("session_id="))
        {
            if !val.is_empty() {
                return Some(val.to_string());
            }
        }
    }
    None
}

async fn validate_session_id<B: IdentityBackend + ?Sized>(
    store: &Arc<Mutex<B>>,
    session_id: &str,
) -> bool {
    let Ok(sid) = session_id.parse::<SessionId>() else {
        return false;
    };
    store
        .lock()
        .await
        .authenticate_session(sid, chrono::Utc::now())
        .is_ok()
}

async fn capabilities_handler(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
) -> Result<Json<CapabilitiesResponse>, ErrorResponse> {
    let auth_header = headers.get(AUTHORIZATION).and_then(|h| h.to_str().ok());

    let mut authorized = false;
    let mut bearer_session: Option<&str> = None;

    if let Some(auth_str) = auth_header {
        if let Some(token) = auth_str.strip_prefix("Bearer ") {
            let provided = token.as_bytes();
            let expected = state.admin_token.as_bytes();
            if provided.len() == expected.len() && bool::from(provided.ct_eq(expected)) {
                authorized = true;
            } else if !token.is_empty() {
                bearer_session = Some(token);
            }
        }
    }

    if !authorized {
        if let Some(session_id) = bearer_session {
            authorized = validate_session_id(&state.identity_store, session_id).await;
        } else if let Some(session_id) = extract_session_from_cookies(&headers) {
            authorized = validate_session_id(&state.identity_store, &session_id).await;
        }
    }

    if authorized {
        Ok(Json(CapabilitiesResponse {
            capabilities: vec![
                "control-plane.health.read",
                "control-plane.capabilities.read",
            ],
            unavailable: vec![],
        }))
    } else {
        Err(ErrorResponse {
            error: ErrorDetail {
                code: "unauthorized",
                message: "Authentication required",
            },
        })
    }
}

fn content_type_for_path(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "application/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

async fn try_serve_static(frontend_dir: &Path, uri_path: &str) -> Option<Response> {
    let base = tokio::fs::canonicalize(frontend_dir).await.ok()?;
    let rel = uri_path.trim_start_matches('/');

    let mut clean_rel = PathBuf::new();
    for comp in Path::new(rel).components() {
        match comp {
            Component::Normal(part) => clean_rel.push(part),
            Component::CurDir => {}
            _ => return None,
        }
    }

    let candidate = if rel.is_empty() {
        base.join("index.html")
    } else {
        base.join(&clean_rel)
    };

    let file_path = match tokio::fs::canonicalize(&candidate).await {
        Ok(p) if p.starts_with(&base) && p.is_file() => p,
        _ => {
            let index = base.join("index.html");
            if index.is_file() {
                index
            } else {
                return None;
            }
        }
    };

    let bytes = tokio::fs::read(&file_path).await.ok()?;
    let mime = content_type_for_path(&file_path);

    Response::builder()
        .status(StatusCode::OK)
        .header(CONTENT_TYPE, mime)
        .body(Body::from(bytes))
        .ok()
}

async fn fallback_handler(State(state): State<AppState>, uri: Uri) -> Response {
    let path = uri.path();
    let is_api_path =
        path == "/v1" || path.starts_with("/v1/") || path == "/api" || path.starts_with("/api/");

    if !is_api_path {
        if let Some(frontend_dir) = &state.frontend_dir {
            if let Some(resp) = try_serve_static(frontend_dir, path).await {
                return resp;
            }
        }
    }

    ErrorResponse {
        error: ErrorDetail {
            code: "not_found",
            message: "Not found",
        },
    }
    .into_response()
}

fn app(state: AppState) -> Router {
    let auth_router = auth_routes(AuthState {
        store: state.identity_store.clone(),
    });

    Router::new()
        .route("/v1/health", get(health_handler))
        .route("/api/v1/health", get(health_handler))
        .route("/v1/capabilities", get(capabilities_handler))
        .route("/api/v1/capabilities", get(capabilities_handler))
        .merge(node_jobs::routes())
        .merge(host_services_api::routes())
        .merge(resource_api::routes())
        .merge(kubernetes::routes())
        .merge(websites::routes())
        .merge(databases::routes())
        .merge(backups::routes())
        .merge(dns::routes())
        .merge(geo_dns::routes())
        .merge(mail::routes())
        .merge(files::routes())
        .merge(metrics::routes())
        .merge(cron::routes())
        .merge(containers::routes())
        .merge(containers_adv_ext::routes())
        .merge(deployments::routes())
        .merge(wordpress::routes())
        .merge(wp_fleet_ext::routes())
        .merge(migrations::routes())
        .merge(admin::routes())
        .merge(audit_mfa::routes())
        .merge(alerts::routes())
        .merge(backup_ext::routes())
        .merge(ha_mig_ext::routes())
        .merge(cloudpanel_ext::routes())
        .merge(mobility_ext::routes())
        .merge(net_db_ext::routes())
        .merge(admin_ext::routes())
        .merge(billing::routes())
        .merge(php_ext::routes())
        .merge(plugins::routes())
        .merge(cicd_ext::routes())
        .merge(build_runtime::routes())
        .merge(webhook_runtime::routes())
        .merge(limits_ext::routes())
        .merge(host_security_api::routes())
        .merge(compliance_ext::routes())
        .merge(contracts_ext::routes())
        .merge(ga_ext::routes())
        .merge(ga_v3::routes())
        .merge(gameday_redteam::routes())
        .merge(telemetry::routes())
        .merge(realtime::routes())
        .merge(otel_ext::routes())
        .merge(zero_trust::routes())
        .merge(object_storage::routes())
        .merge(compliance_auto::routes())
        .merge(baremetal::routes())
        .merge(ha_db_clusters::routes())
        .merge(brokers::routes())
        .merge(edge_functions::routes())
        .merge(oci_registry::routes())
        .merge(gitops::routes())
        .merge(airgap_sync::routes())
        .merge(gpu_inference::routes())
        .merge(distributed_gpu::routes())
        .merge(finops::routes())
        .merge(capacity_market::routes())
        .merge(aiops::routes())
        .merge(dev_portal::routes())
        .merge(federation::routes())
        .merge(cellular::routes())
        .merge(livepatch::routes())
        .merge(live_migration::routes())
        .merge(siem_forensics::routes())
        .merge(sovereign_edge::routes())
        .merge(chaos_pentest::routes())
        .merge(pq_crypto::routes())
        .merge(confidential_tee::routes())
        .merge(ebpf_guard::routes())
        .merge(vector_store::routes())
        .merge(agent_sandbox::routes())
        .merge(carbon_aware::routes())
        .merge(iac_parity::routes())
        .merge(policy_engine::routes())
        .merge(deep_observability::routes())
        .merge(billing_v2::routes())
        .merge(mesh_50k::routes())
        .merge(slsa_l4::routes())
        .merge(active_active::routes())
        .merge(ga_v4::routes())
        .fallback(fallback_handler)
        .with_state(state)
        .merge(auth_router)
        .layer(CookieManagerLayer::new())
}

fn resolve_frontend_dir() -> Option<PathBuf> {
    if let Ok(dir) = env::var("FUSIONPANEL_FRONTEND_DIR") {
        let p = PathBuf::from(dir);
        if p.join("index.html").is_file() {
            return Some(p);
        }
    }
    let default = PathBuf::from("./frontend/dist");
    if default.join("index.html").is_file() {
        return Some(default);
    }
    None
}

// Select the billing authority before opening any legacy stores. A fenced
// SQLite database can never be used as the billing authority again.
fn billing_backend_for_startup(
    db_path: &Path,
) -> Result<billing_backend::BillingBackend, Box<dyn std::error::Error + Send + Sync>> {
    use billing_backend::BillingBackend;
    let fenced = if db_path.try_exists()? {
        billing_backend::legacy_is_fenced(db_path)?
    } else {
        false
    };
    match env::var("FUSIONPANEL_BILLING_BACKEND").as_deref() {
        Err(env::VarError::NotPresent) | Ok("sqlite") if !fenced => Ok(BillingBackend::Sqlite),
        Ok("postgres") if fenced => {
            let connection = env::var("FUSIONPANEL_BILLING_POSTGRES_URL")?;
            let ca = match env::var("FUSIONPANEL_BILLING_CA_FILE") {
                Ok(path) => Some(std::fs::read(path)?),
                Err(env::VarError::NotPresent) => None,
                Err(e) => return Err(e.into()),
            };
            Ok(BillingBackend::postgres(&connection, ca.as_deref(), 4)?)
        }
        _ => {
            Err(std::io::Error::other("invalid billing authority or missing cutover fence").into())
        }
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let admin_token = match env::var("FUSIONPANEL_ADMIN_TOKEN") {
        Ok(token) if !token.is_empty() => token,
        _ => {
            eprintln!("FUSIONPANEL_ADMIN_TOKEN is required and must not be empty");
            std::process::exit(1);
        }
    };

    let listen_addr =
        env::var("FUSIONPANEL_LISTEN").unwrap_or_else(|_| "127.0.0.1:8080".to_string());

    let db_path =
        env::var("FUSIONPANEL_DATABASE_URL").unwrap_or_else(|_| "./fusionpanel.db".to_string());

    let billing_db_path = PathBuf::from(&db_path);
    let billing_backend =
        tokio::task::spawn_blocking(move || billing_backend_for_startup(&billing_db_path))
            .await
            .map_err(|_| std::io::Error::other("billing startup task failed"))?
            .map_err(|_| {
                std::io::Error::other("billing configuration or cutover validation failed")
            })?;

    // Ensure core control-store schema migrations are applied on the shared SQLite file
    let control_store = ControlStore::new(Path::new(&db_path))?;
    let control_store = tokio::task::spawn_blocking(move || {
        let mut store = control_store;
        node_jobs::configure_nodes(&mut store)?;
        cron_backend::configure(&mut store)?;
        databases_backend::configure(&mut store)?;
        websites_backend::configure(&mut store)?;
        Ok::<_, &'static str>(store)
    })
    .await
    .map_err(|_| "node backend initialization failed")??;
    let job_path = PathBuf::from(&db_path);
    let jobs_store =
        tokio::task::spawn_blocking(move || jobs_backend::ApiJobs::configured(&job_path))
            .await
            .map_err(|_| "job backend initialization failed")??;
    let webhook_key = webhook_encryption_key()?;
    let alerts_store =
        observability::alert_store::AlertStore::new(Path::new(&db_path), webhook_key.as_deref())?;
    let identity_path = PathBuf::from(&db_path);
    let identity_store =
        tokio::task::spawn_blocking(move || identity_backend::configured(&identity_path))
            .await
            .map_err(|_| "identity backend initialization failed")??;
    let frontend_dir = resolve_frontend_dir();

    let state = AppState {
        billing_backend,
        admin_token: Arc::new(admin_token),
        identity_store,
        control_store: Arc::new(Mutex::new(control_store)),
        jobs_store: Arc::new(Mutex::new(jobs_store)),
        metrics_store: metrics::shared_store(),
        alerts_store: Arc::new(Mutex::new(alerts_store)),
        frontend_dir,
    };

    backups::spawn_backup_scheduler(state.clone());
    alerts::spawn_uptime_monitor(state.clone());
    billing::spawn_reconciliation(state.clone());
    let backend = tokio::task::spawn_blocking(resource_api::PostgresResources::from_env)
        .await
        .map_err(|_| "resource backend initialization failed")??;
    plugins::spawn_dispatcher(state.clone(), backend.clone());
    let app = app(state);
    let app = if let Some(backend) = backend {
        backend.spawn_maintenance();
        app.layer(axum::Extension(backend))
    } else {
        app
    };

    let listener = TcpListener::bind(&listen_addr).await?;
    println!("Listening on {} (db={})", listen_addr, db_path);

    if !listener.local_addr()?.ip().is_loopback()
        && env::var("FUSIONPANEL_ALLOW_INSECURE_HTTP").as_deref() != Ok("1")
    {
        return Err("non-loopback HTTP requires explicit FUSIONPANEL_ALLOW_INSECURE_HTTP=1".into());
    }
    if let Some(address) = env::var_os("FUSIONPANEL_MESH_LISTEN") {
        let address: std::net::SocketAddr = address
            .to_str()
            .ok_or("invalid mesh listen address")?
            .parse()?;
        if address.ip().is_unspecified() {
            return Err("mesh listener requires a specific address".into());
        }
        let mesh_listener = TcpListener::bind(address).await?;
        let mesh = mesh_tls::serve(mesh_listener, app.clone(), std::future::pending());
        tokio::select! {
            result = axum::serve(listener, app).with_graceful_shutdown(shutdown_signal()) => result?,
            result = mesh => result?,
        }
    } else {
        axum::serve(listener, app)
            .with_graceful_shutdown(shutdown_signal())
            .await?;
    }

    Ok(())
}

fn webhook_encryption_key() -> Result<Option<Vec<u8>>, std::io::Error> {
    let value = match env::var("FUSIONPANEL_WEBHOOK_ENCRYPTION_KEY") {
        Ok(value) => value,
        Err(env::VarError::NotPresent) => return Ok(None),
        Err(_) => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "FUSIONPANEL_WEBHOOK_ENCRYPTION_KEY is invalid",
            ));
        }
    };
    let key = hex::decode(value.trim()).map_err(|_| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "FUSIONPANEL_WEBHOOK_ENCRYPTION_KEY must be 64 hexadecimal characters",
        )
    })?;
    if key.len() != 32 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "FUSIONPANEL_WEBHOOK_ENCRYPTION_KEY must decode to 32 bytes",
        ));
    }
    Ok(Some(key))
}

async fn shutdown_signal() {
    let ctrl_c = async {
        signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        signal::unix::signal(signal::unix::SignalKind::terminate())
            .expect("failed to install signal handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::Body,
        http::{Request, StatusCode},
    };
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    fn test_app() -> Router {
        let store = SqliteIdentityStore::in_memory().unwrap();
        app(AppState {
            billing_backend: billing_backend::BillingBackend::Sqlite,
            admin_token: Arc::new("test-secret-token".to_string()),
            identity_store: Arc::new(Mutex::new(store)),
            control_store: Arc::new(Mutex::new(ControlStore::new_in_memory().unwrap())),
            jobs_store: Arc::new(Mutex::new(
                crate::jobs_backend::ApiJobs::in_memory().unwrap(),
            )),
            frontend_dir: None,
            metrics_store: crate::metrics::shared_store(),
            alerts_store: crate::alerts::test_store(),
        })
    }

    #[tokio::test]
    async fn revoked_sessions_are_rejected_by_both_authorization_paths() {
        let store = SqliteIdentityStore::in_memory().unwrap();
        let user = identity::User::new(
            "revocation-test".into(),
            "revocation@example.test".into(),
            "test-hash".into(),
        )
        .unwrap();
        store.create_user(&user).unwrap();
        let session =
            identity::Session::new(user.id(), identity::TenantId::new_v4(), 3600, 1800).unwrap();
        store.save_session(&session).unwrap();
        let token = session.id().to_string();
        let state = AppState {
            admin_token: Arc::new("test-secret-token".to_string()),
            identity_store: Arc::new(Mutex::new(store)),
            control_store: Arc::new(Mutex::new(ControlStore::new_in_memory().unwrap())),
            jobs_store: Arc::new(Mutex::new(
                crate::jobs_backend::ApiJobs::in_memory().unwrap(),
            )),
            frontend_dir: None,
            metrics_store: crate::metrics::shared_store(),
            alerts_store: crate::alerts::test_store(),
            billing_backend: crate::billing_backend::BillingBackend::Sqlite,
        };
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(AUTHORIZATION, format!("Bearer {token}").parse().unwrap());
        assert!(validate_session_id(&state.identity_store, &token).await);
        assert!(websites::website_authorization_context(&state, &headers)
            .await
            .is_ok());
        state
            .identity_store
            .lock()
            .await
            .record_revocation("user", &user.id().to_string(), "test")
            .unwrap();
        assert!(!validate_session_id(&state.identity_store, &token).await);
        assert!(websites::website_authorization_context(&state, &headers)
            .await
            .is_err());
    }

    #[tokio::test]
    async fn test_health() {
        let app = test_app();

        let response = app
            .oneshot(
                Request::builder()
                    .uri("/v1/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);

        let body = response.into_body().collect().await.unwrap().to_bytes();
        let body_str = String::from_utf8(body.to_vec()).unwrap();
        assert_eq!(
            body_str,
            format!(
                r#"{{"status":"ok","service":"fusionpanel-api","version":"{}"}}"#,
                option_env!("FUSIONPANEL_BUILD_VERSION").unwrap_or("development")
            )
        );
    }

    #[tokio::test]
    async fn test_capabilities_no_auth() {
        let app = test_app();

        let response = app
            .oneshot(
                Request::builder()
                    .uri("/v1/capabilities")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

        let body = response.into_body().collect().await.unwrap().to_bytes();
        let body_str = String::from_utf8(body.to_vec()).unwrap();
        assert_eq!(
            body_str,
            r#"{"error":{"code":"unauthorized","message":"Authentication required"}}"#
        );
    }

    #[tokio::test]
    async fn test_capabilities_valid_auth() {
        let app = test_app();

        let response = app
            .oneshot(
                Request::builder()
                    .uri("/v1/capabilities")
                    .header("Authorization", "Bearer test-secret-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);

        let body = response.into_body().collect().await.unwrap().to_bytes();
        let body_str = String::from_utf8(body.to_vec()).unwrap();
        assert_eq!(
            body_str,
            r#"{"capabilities":["control-plane.health.read","control-plane.capabilities.read"]}"#
        );
    }

    #[tokio::test]
    async fn test_capabilities_invalid_auth() {
        let app = test_app();

        let response = app
            .oneshot(
                Request::builder()
                    .uri("/v1/capabilities")
                    .header("Authorization", "Bearer wrong-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn test_not_found() {
        let app = test_app();

        let response = app
            .oneshot(
                Request::builder()
                    .uri("/v1/unknown")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::NOT_FOUND);

        let body = response.into_body().collect().await.unwrap().to_bytes();
        let body_str = String::from_utf8(body.to_vec()).unwrap();
        assert_eq!(
            body_str,
            r#"{"error":{"code":"not_found","message":"Not found"}}"#
        );
    }

    #[tokio::test]
    async fn test_cookie_session_and_persistence_flow() {
        let temp_dir = tempfile::tempdir().unwrap();
        let db_path = temp_dir.path().join("fusionpanel.db");
        let db_str = db_path.to_str().unwrap();

        let _control = ControlStore::new(&db_path).unwrap();
        {
            let store = SqliteIdentityStore::open(db_str).unwrap();
            let password_hash =
                identity::PasswordManager::hash_password("secret-pass-123").unwrap();
            let user = identity::User::new(
                "admin".to_string(),
                "admin@example.com".to_string(),
                password_hash,
            )
            .unwrap();
            store.create_user(&user).unwrap();
            let tenant_id = "00000000-0000-0000-0000-000000000001"
                .parse::<identity::TenantId>()
                .unwrap();
            store
                .save_role_binding(&identity::RoleBinding {
                    user_id: user.id(),
                    role: identity::Role::super_admin(),
                    scope: identity::Scope::Global,
                })
                .unwrap();
            store
                .save_role_binding(&identity::RoleBinding {
                    user_id: user.id(),
                    role: identity::Role::tenant_admin(),
                    scope: identity::Scope::Tenant { tenant_id },
                })
                .unwrap();
        }

        let make_app = || {
            let store = SqliteIdentityStore::open(db_str).unwrap();
            app(AppState {
                billing_backend: billing_backend::BillingBackend::Sqlite,
                admin_token: Arc::new("test-secret-token".to_string()),
                identity_store: Arc::new(Mutex::new(store)),
                control_store: Arc::new(Mutex::new(ControlStore::new(&db_path).unwrap())),
                jobs_store: Arc::new(Mutex::new(
                    crate::jobs_backend::ApiJobs::new(&db_path).unwrap(),
                )),
                frontend_dir: None,
                metrics_store: crate::metrics::shared_store(),
                alerts_store: crate::alerts::test_store(),
            })
        };

        let app1 = make_app();
        let login_body = serde_json::json!({
            "username": "admin",
            "password": "secret-pass-123"
        });
        let login_resp = app1
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/auth/login")
                    .header("Content-Type", "application/json")
                    .body(Body::from(login_body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(login_resp.status(), StatusCode::OK);

        let set_cookie = login_resp
            .headers()
            .get("set-cookie")
            .unwrap()
            .to_str()
            .unwrap();
        let cookie_pair = set_cookie.split(';').next().unwrap().to_string();

        // Check /v1/auth/me and /v1/capabilities with session cookie
        let me_resp = app1
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/v1/auth/me")
                    .header("Cookie", &cookie_pair)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(me_resp.status(), StatusCode::OK);

        let cap_resp = app1
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/v1/capabilities")
                    .header("Cookie", &cookie_pair)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(cap_resp.status(), StatusCode::OK);

        let nodes_resp = app1
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/v1/nodes")
                    .header("Cookie", &cookie_pair)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(nodes_resp.status(), StatusCode::OK);

        let jobs_resp = app1
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/v1/jobs")
                    .header("Cookie", &cookie_pair)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(jobs_resp.status(), StatusCode::OK);

        // Simulate API restart: reopen store from same SQLite DB
        let app2 = make_app();
        let cap_after_restart = app2
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/v1/capabilities")
                    .header("Cookie", &cookie_pair)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(cap_after_restart.status(), StatusCode::OK);

        // Logout revokes session in SQLite
        let logout_resp = app2
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/auth/logout")
                    .header("Cookie", &cookie_pair)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(logout_resp.status(), StatusCode::OK);

        let cap_after_logout = app2
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/v1/capabilities")
                    .header("Cookie", &cookie_pair)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(cap_after_logout.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn test_static_frontend_and_spa_fallback() {
        let temp_dir = tempfile::tempdir().unwrap();
        let dist = temp_dir.path().join("dist");
        std::fs::create_dir_all(dist.join("assets")).unwrap();
        std::fs::write(
            dist.join("index.html"),
            "<html><body>FusionPanel</body></html>",
        )
        .unwrap();
        std::fs::write(dist.join("assets/app.js"), "console.log('ok');").unwrap();

        let store = SqliteIdentityStore::in_memory().unwrap();
        let router = app(AppState {
            billing_backend: billing_backend::BillingBackend::Sqlite,
            admin_token: Arc::new("test-secret-token".to_string()),
            identity_store: Arc::new(Mutex::new(store)),
            control_store: Arc::new(Mutex::new(ControlStore::new_in_memory().unwrap())),
            jobs_store: Arc::new(Mutex::new(
                crate::jobs_backend::ApiJobs::in_memory().unwrap(),
            )),
            frontend_dir: Some(dist),
            metrics_store: crate::metrics::shared_store(),
            alerts_store: crate::alerts::test_store(),
        });

        let root_resp = router
            .clone()
            .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(root_resp.status(), StatusCode::OK);
        assert_eq!(
            root_resp.headers().get(CONTENT_TYPE).unwrap(),
            "text/html; charset=utf-8"
        );

        let asset_resp = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/assets/app.js")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(asset_resp.status(), StatusCode::OK);
        assert_eq!(
            asset_resp.headers().get(CONTENT_TYPE).unwrap(),
            "application/javascript; charset=utf-8"
        );

        let spa_resp = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/dashboard")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(spa_resp.status(), StatusCode::OK);
        let spa_body = spa_resp.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(
            String::from_utf8(spa_body.to_vec()).unwrap(),
            "<html><body>FusionPanel</body></html>"
        );

        let api_404 = router
            .oneshot(
                Request::builder()
                    .uri("/v1/nonexistent")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(api_404.status(), StatusCode::NOT_FOUND);
    }
}

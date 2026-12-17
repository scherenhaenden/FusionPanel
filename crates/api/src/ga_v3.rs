#![forbid(unsafe_code)]

use super::{
    node_jobs,
    websites::{require_website_permission, website_authorization_context},
    AppState, ErrorDetail, ErrorResponse,
};
use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    routing::{get, post},
    Json, Router,
};
use chrono::Utc;
use fusionpanel_control_store::StoreError;
use identity::Permission;
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecordBenchmarkRequest {
    nodes_simulated: u64,
    sites_simulated: u64,
    p99_latency_ms: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecordDrDrillRequest {
    continents: Vec<String>,
    rto_seconds: u64,
    rpo_seconds: u64,
    #[serde(default)]
    data_loss_detected: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SignoffRequest {
    #[serde(default = "default_v3_version")]
    version: String,
    signed_by: String,
    pentest_remediated: bool,
}

fn default_v3_version() -> String {
    "v3.0.0".to_string()
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/ga-v3/benchmarks", post(record_benchmark))
        .route("/v1/ga-v3/dr-drills", post(record_dr_drill))
        .route("/v1/ga-v3/signoff", post(record_signoff))
        .route("/v1/ga-v3/status", get(get_status))
}

fn bad_request(message: &'static str) -> ErrorResponse {
    ErrorResponse {
        error: ErrorDetail {
            code: "bad_request",
            message,
        },
    }
}

fn conflict(message: &'static str) -> ErrorResponse {
    ErrorResponse {
        error: ErrorDetail {
            code: "conflict",
            message,
        },
    }
}

fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::Parse(_) => bad_request("Invalid GA v3.0.0 qualification request"),
        StoreError::GaGateBlocked(_) => {
            conflict("GA v3.0.0 sign-off blocked: 100k-site benchmark, multi-continent DR drill, and pen-test remediation must all pass")
        }
        _ => node_jobs::internal_error(),
    }
}

async fn record_benchmark(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<RecordBenchmarkRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let benchmark = state
        .control_store
        .lock()
        .await
        .record_v3_scale_benchmark(
            tenant,
            body.nodes_simulated,
            body.sites_simulated,
            body.p99_latency_ms,
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "benchmark": benchmark }))))
}

async fn record_dr_drill(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<RecordDrDrillRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let dr_drill = state
        .control_store
        .lock()
        .await
        .record_v3_continent_dr_drill(
            tenant,
            body.continents,
            body.rto_seconds,
            body.rpo_seconds,
            body.data_loss_detected,
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "dr_drill": dr_drill }))))
}

async fn record_signoff(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<SignoffRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let signoff = state
        .control_store
        .lock()
        .await
        .signoff_v3_ga_release(
            tenant,
            &body.version,
            &body.signed_by,
            body.pentest_remediated,
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "signoff": signoff }))))
}

async fn get_status(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let status = state
        .control_store
        .lock()
        .await
        .get_v3_ga_status(tenant)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "status": status })))
}

#[cfg(test)]
mod tests {
    use crate::app;
    use crate::jobs_backend::ApiJobs as JobStore;
    use crate::AppState;
    use axum::{
        body::Body,
        http::{header, Request, StatusCode},
    };
    use fusionpanel_control_store::ControlStore;
    use identity::{Role, RoleBinding, Scope, Session, SqliteIdentityStore, TenantId, User};
    use serde_json::{json, Value};
    use std::sync::Arc;
    use tokio::sync::Mutex;
    use tower::ServiceExt;
    use uuid::Uuid;

    fn test_state() -> AppState {
        AppState {
            billing_backend: crate::billing_backend::BillingBackend::Sqlite,
            admin_token: Arc::new("test-admin-token".to_string()),
            identity_store: Arc::new(Mutex::new(SqliteIdentityStore::in_memory().unwrap())),
            control_store: Arc::new(Mutex::new(ControlStore::new_in_memory().unwrap())),
            jobs_store: Arc::new(Mutex::new(JobStore::in_memory().unwrap())),
            frontend_dir: None,
            metrics_store: crate::metrics::shared_store(),
            alerts_store: crate::alerts::test_store(),
        }
    }

    async fn create_session(state: &AppState, tenant_id: Uuid, role: Role) -> String {
        let user = User::new(
            format!("ga-v3-test-{}", Uuid::new_v4()),
            format!("{}@example.test", Uuid::new_v4()),
            "synthetic-password-hash".to_string(),
        )
        .unwrap();
        let tid = TenantId::from(tenant_id);
        let session = Session::new(user.id(), tid, 3600, 1800).unwrap();
        let token = session.id().to_string();
        let store = state.identity_store.lock().await;
        store.create_user(&user).unwrap();
        store
            .save_role_binding(&RoleBinding {
                user_id: user.id(),
                role,
                scope: Scope::Tenant { tenant_id: tid },
            })
            .unwrap();
        store.save_session(&session).unwrap();
        token
    }

    #[tokio::test]
    async fn ga_v3_routes_enforce_100k_scale_and_dr_gates_before_signoff() {
        let state = test_state();
        let tenant_id = Uuid::new_v4();
        let session_id = create_session(&state, tenant_id, Role::tenant_admin()).await;
        let router = app(state);

        // Signoff before passing gates -> 409 Conflict
        let blocked_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/ga-v3/signoff")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "version": "v3.0.0",
                            "signed_by": "release-eng@fusionpanel.io",
                            "pentest_remediated": true
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(blocked_res.status(), StatusCode::CONFLICT);

        // Record 100k-site scale benchmark
        let bench_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/ga-v3/benchmarks")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "nodes_simulated": 10000,
                            "sites_simulated": 100000,
                            "p99_latency_ms": 180
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bench_res.status(), StatusCode::CREATED);

        // Record multi-continent DR drill
        let drill_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/ga-v3/dr-drills")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "continents": ["na", "eu", "apac"],
                            "rto_seconds": 90,
                            "rpo_seconds": 10,
                            "data_loss_detected": false
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(drill_res.status(), StatusCode::CREATED);

        // Signoff now succeeds -> 201 Created
        let signoff_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/ga-v3/signoff")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "version": "v3.0.0",
                            "signed_by": "release-eng@fusionpanel.io",
                            "pentest_remediated": true
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(signoff_res.status(), StatusCode::CREATED);

        // Status reflects green v3.0.0 GA gate
        let status_res = router
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/v1/ga-v3/status")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(status_res.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(status_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let json_body: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json_body["status"]["scale_benchmark_passed"], true);
        assert_eq!(json_body["status"]["dr_drill_passed"], true);
        assert_eq!(json_body["status"]["signed_off"], true);
        assert_eq!(json_body["status"]["target_version"], "v3.0.0");
    }
}

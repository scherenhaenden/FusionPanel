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
use fusionpanel_control_store::{
    CarbonScheduleRequestSpec, NewGridCarbonTelemetrySpec, StoreError,
};
use identity::Permission;
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecordGridCarbonTelemetryRequest {
    region: String,
    gco2_per_kwh: u32,
    renewable_pct: u32,
    #[serde(default)]
    green_window_available_at: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ScheduleCarbonAwareWorkloadRequest {
    workload_name: String,
    max_gco2_per_kwh: u32,
    #[serde(default)]
    deferrable: bool,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/v1/carbon/telemetry",
            get(list_telemetry).post(record_telemetry),
        )
        .route("/v1/carbon/schedule", post(schedule_workload))
}

fn bad_request(message: &'static str) -> ErrorResponse {
    ErrorResponse {
        error: ErrorDetail {
            code: "bad_request",
            message,
        },
    }
}

fn not_found() -> ErrorResponse {
    ErrorResponse {
        error: ErrorDetail {
            code: "not_found",
            message: "Carbon telemetry or placement resource not found",
        },
    }
}

fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::Parse(_) => bad_request("Invalid carbon-aware placement request"),
        StoreError::NotFound(_) => not_found(),
        _ => node_jobs::internal_error(),
    }
}

async fn list_telemetry(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let telemetry = state
        .control_store
        .lock()
        .await
        .list_grid_carbon_telemetry(tenant)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "telemetry": telemetry })))
}

async fn record_telemetry(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<RecordGridCarbonTelemetryRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let entry = state
        .control_store
        .lock()
        .await
        .record_grid_carbon_telemetry(
            NewGridCarbonTelemetrySpec {
                tenant_id: tenant,
                region: body.region,
                gco2_per_kwh: body.gco2_per_kwh,
                renewable_pct: body.renewable_pct,
                green_window_available_at: body.green_window_available_at,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "telemetry": entry }))))
}

async fn schedule_workload(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ScheduleCarbonAwareWorkloadRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let decision = state
        .control_store
        .lock()
        .await
        .schedule_carbon_aware_workload(
            CarbonScheduleRequestSpec {
                tenant_id: tenant,
                workload_name: body.workload_name,
                max_gco2_per_kwh: body.max_gco2_per_kwh,
                deferrable: body.deferrable,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "decision": decision }))))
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
            format!("carbon-test-{}", Uuid::new_v4()),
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
    async fn carbon_routes_record_telemetry_and_schedule_workload() {
        let state = test_state();
        let tenant_id = Uuid::new_v4();
        let session_id = create_session(&state, tenant_id, Role::tenant_admin()).await;
        let router = app(state);

        let rec1 = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/carbon/telemetry")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "region": "us-east-1",
                            "gco2_per_kwh": 320,
                            "renewable_pct": 30,
                            "green_window_available_at": "2026-12-18T03:00:00Z"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(rec1.status(), StatusCode::CREATED);

        let rec2 = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/carbon/telemetry")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "region": "eu-north-1",
                            "gco2_per_kwh": 24,
                            "renewable_pct": 97
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(rec2.status(), StatusCode::CREATED);

        let list_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/v1/carbon/telemetry")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(list_res.status(), StatusCode::OK);
        let l_bytes = axum::body::to_bytes(list_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let l_json: Value = serde_json::from_slice(&l_bytes).unwrap();
        assert_eq!(l_json["telemetry"].as_array().unwrap().len(), 2);
        assert_eq!(l_json["telemetry"][0]["region"], "eu-north-1");

        let sched_res = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/carbon/schedule")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "workload_name": "analytics-batch",
                            "max_gco2_per_kwh": 80,
                            "deferrable": true
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(sched_res.status(), StatusCode::CREATED);
        let s_bytes = axum::body::to_bytes(sched_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let s_json: Value = serde_json::from_slice(&s_bytes).unwrap();
        assert_eq!(s_json["decision"]["selected_region"], "eu-north-1");
        assert_eq!(s_json["decision"]["deferred"], false);
    }
}

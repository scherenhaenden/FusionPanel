#![forbid(unsafe_code)]

use super::{
    node_jobs,
    websites::{require_website_permission, website_authorization_context},
    AppState, ErrorDetail, ErrorResponse,
};
use axum::{
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    routing::post,
    Json, Router,
};
use chrono::Utc;
use fusionpanel_control_store::{NewContinuousProfileSpec, NewSloBurnPolicySpec, StoreError};
use identity::Permission;
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecordProfileRequest {
    service_name: String,
    trace_id: String,
    span_id: String,
    #[serde(default = "default_profile_type")]
    profile_type: String,
    stack_frames: String,
    cpu_ns: u64,
}

fn default_profile_type() -> String {
    "cpu".to_string()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListProfilesQuery {
    trace_id: Option<String>,
    service_name: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SloBurnRequest {
    service_name: String,
    #[serde(default = "default_objective_pct")]
    objective_pct: f64,
    #[serde(default = "default_fast_burn")]
    fast_burn_threshold: f64,
    #[serde(default = "default_slow_burn")]
    slow_burn_threshold: f64,
    #[serde(default = "default_window_minutes")]
    window_minutes: u32,
    observed_error_rate_pct: Option<f64>,
}

fn default_objective_pct() -> f64 {
    99.9
}

fn default_fast_burn() -> f64 {
    14.4
}

fn default_slow_burn() -> f64 {
    6.0
}

fn default_window_minutes() -> u32 {
    60
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/v1/observability/profiles",
            post(record_profile).get(list_profiles),
        )
        .route("/v1/observability/slo-burn", post(upsert_and_evaluate_slo))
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
            message: "SLO burn policy not found",
        },
    }
}

fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::Parse(_) => bad_request("Invalid deep observability request"),
        StoreError::NotFound(_) => not_found(),
        _ => node_jobs::internal_error(),
    }
}

async fn record_profile(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<RecordProfileRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let profile = state
        .control_store
        .lock()
        .await
        .record_continuous_profile(
            NewContinuousProfileSpec {
                tenant_id: tenant,
                service_name: body.service_name,
                trace_id: body.trace_id,
                span_id: body.span_id,
                profile_type: body.profile_type,
                stack_frames: body.stack_frames,
                cpu_ns: body.cpu_ns,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "profile": profile }))))
}

async fn list_profiles(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ListProfilesQuery>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let profiles = state
        .control_store
        .lock()
        .await
        .list_continuous_profiles(
            tenant,
            query.trace_id.as_deref(),
            query.service_name.as_deref(),
        )
        .map_err(map_store_error)?;
    Ok(Json(json!({ "profiles": profiles })))
}

async fn upsert_and_evaluate_slo(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<SloBurnRequest>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let store = state.control_store.lock().await;
    let policy = store
        .upsert_slo_burn_policy(
            NewSloBurnPolicySpec {
                tenant_id: tenant,
                service_name: body.service_name.clone(),
                objective_pct: body.objective_pct,
                fast_burn_threshold: body.fast_burn_threshold,
                slow_burn_threshold: body.slow_burn_threshold,
                window_minutes: body.window_minutes,
            },
            &now,
        )
        .map_err(map_store_error)?;

    if let Some(observed_error_rate_pct) = body.observed_error_rate_pct {
        let evaluation = store
            .evaluate_slo_burn(tenant, &policy.service_name, observed_error_rate_pct)
            .map_err(map_store_error)?;
        Ok(Json(json!({ "policy": policy, "evaluation": evaluation })))
    } else {
        Ok(Json(json!({ "policy": policy })))
    }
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
            format!("obs-test-{}", Uuid::new_v4()),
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
    async fn observability_routes_correlate_profiles_and_fire_fast_burn_alert() {
        let state = test_state();
        let tenant_id = Uuid::new_v4();
        let session_id = create_session(&state, tenant_id, Role::tenant_admin()).await;
        let router = app(state);

        let prof_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/observability/profiles")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "service_name": "edge-api",
                            "trace_id": "4bf92f3577b34da6a3ce929d0e0e4736",
                            "span_id": "00f067aa0ba902b7",
                            "profile_type": "cpu",
                            "stack_frames": "main;router;auth_verify",
                            "cpu_ns": 32_000_000
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(prof_res.status(), StatusCode::CREATED);

        let slo_res = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/observability/slo-burn")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "service_name": "edge-api",
                            "objective_pct": 99.9,
                            "fast_burn_threshold": 14.4,
                            "slow_burn_threshold": 6.0,
                            "window_minutes": 60,
                            "observed_error_rate_pct": 1.8
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(slo_res.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(slo_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let body: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["evaluation"]["fast_burn_alert"], true);
        assert_eq!(body["evaluation"]["slow_burn_alert"], true);
        assert_eq!(
            body["evaluation"]["correlated_profiles"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
    }
}

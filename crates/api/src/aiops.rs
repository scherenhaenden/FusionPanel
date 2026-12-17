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
    NewAiopsAnomalySpec, NewCapacityForecastSpec, SelfHealingRequest, StoreError,
};
use identity::Permission;
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecordAnomalyRequest {
    target_id: String,
    metric_name: String,
    baseline_mean: f64,
    baseline_stddev: f64,
    observed_value: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ForecastCapacityRequest {
    target_id: String,
    resource_kind: String,
    current_utilization_pct: f64,
    growth_rate_pct_per_hour: f64,
    #[serde(default = "default_threshold_pct")]
    threshold_pct: f64,
}

fn default_threshold_pct() -> f64 {
    95.0
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SelfHealRequest {
    target_id: String,
    playbook: String,
    #[serde(default = "default_cooldown_seconds")]
    cooldown_seconds: i64,
}

fn default_cooldown_seconds() -> i64 {
    300
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/v1/aiops/anomalies",
            get(list_anomalies).post(record_anomaly),
        )
        .route("/v1/aiops/forecasts", post(forecast_capacity))
        .route("/v1/aiops/self-heal", post(execute_self_heal))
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
            message: "AIOps resource not found",
        },
    }
}

fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::Parse(_) => bad_request("Invalid AIOps request"),
        StoreError::NotFound(_) => not_found(),
        _ => node_jobs::internal_error(),
    }
}

async fn list_anomalies(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let anomalies = state
        .control_store
        .lock()
        .await
        .list_aiops_anomalies(tenant)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "anomalies": anomalies })))
}

async fn record_anomaly(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<RecordAnomalyRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let anomaly = state
        .control_store
        .lock()
        .await
        .record_aiops_anomaly(
            NewAiopsAnomalySpec {
                tenant_id: tenant,
                target_id: body.target_id,
                metric_name: body.metric_name,
                baseline_mean: body.baseline_mean,
                baseline_stddev: body.baseline_stddev,
                observed_value: body.observed_value,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "anomaly": anomaly }))))
}

async fn forecast_capacity(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ForecastCapacityRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let forecast = state
        .control_store
        .lock()
        .await
        .forecast_capacity_exhaustion(
            NewCapacityForecastSpec {
                tenant_id: tenant,
                target_id: body.target_id,
                resource_kind: body.resource_kind,
                current_utilization_pct: body.current_utilization_pct,
                growth_rate_pct_per_hour: body.growth_rate_pct_per_hour,
                threshold_pct: body.threshold_pct,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "forecast": forecast }))))
}

async fn execute_self_heal(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<SelfHealRequest>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let execution = state
        .control_store
        .lock()
        .await
        .execute_self_healing_playbook(
            SelfHealingRequest {
                tenant_id: tenant,
                target_id: body.target_id,
                playbook: body.playbook,
                cooldown_seconds: body.cooldown_seconds,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok(Json(json!({ "execution": execution })))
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
            format!("aiops-test-{}", Uuid::new_v4()),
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
    async fn aiops_routes_score_anomalies_forecast_capacity_and_guardrail_self_heal() {
        let state = test_state();
        let tenant_id = Uuid::new_v4();
        let session_id = create_session(&state, tenant_id, Role::tenant_admin()).await;
        let router = app(state);

        let anom_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/aiops/anomalies")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "target_id": "node-edge-1",
                            "metric_name": "cpu_pct",
                            "baseline_mean": 30.0,
                            "baseline_stddev": 5.0,
                            "observed_value": 65.0
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(anom_res.status(), StatusCode::CREATED);
        let a_bytes = axum::body::to_bytes(anom_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let a_json: Value = serde_json::from_slice(&a_bytes).unwrap();
        assert_eq!(a_json["anomaly"]["is_anomalous"], true);
        assert_eq!(a_json["anomaly"]["severity"], "critical");

        let list_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/v1/aiops/anomalies")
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
        assert_eq!(l_json["anomalies"].as_array().unwrap().len(), 1);

        let forecast_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/aiops/forecasts")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "target_id": "node-edge-1",
                            "resource_kind": "disk",
                            "current_utilization_pct": 85.0,
                            "growth_rate_pct_per_hour": 2.5,
                            "threshold_pct": 95.0
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(forecast_res.status(), StatusCode::CREATED);
        let f_bytes = axum::body::to_bytes(forecast_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let f_json: Value = serde_json::from_slice(&f_bytes).unwrap();
        assert_eq!(f_json["forecast"]["exhaustion_imminent"], true);
        assert_eq!(f_json["forecast"]["hours_to_exhaustion"], 4.0);

        let heal_1 = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/aiops/self-heal")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "target_id": "node-edge-1",
                            "playbook": "prune_tmp_logs",
                            "cooldown_seconds": 300
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(heal_1.status(), StatusCode::OK);
        let h1_bytes = axum::body::to_bytes(heal_1.into_body(), 1024 * 64)
            .await
            .unwrap();
        let h1_json: Value = serde_json::from_slice(&h1_bytes).unwrap();
        assert_eq!(h1_json["execution"]["executed"], true);

        let heal_2 = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/aiops/self-heal")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "target_id": "node-edge-1",
                            "playbook": "prune_tmp_logs",
                            "cooldown_seconds": 300
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(heal_2.status(), StatusCode::OK);
        let h2_bytes = axum::body::to_bytes(heal_2.into_body(), 1024 * 64)
            .await
            .unwrap();
        let h2_json: Value = serde_json::from_slice(&h2_bytes).unwrap();
        assert_eq!(h2_json["execution"]["executed"], false);
    }
}

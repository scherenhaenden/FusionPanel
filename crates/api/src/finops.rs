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
    NewFinOpsCostSpec, NewSpotPlacementSpec, RightsizingInput, StoreError,
};
use identity::Permission;
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecordFinOpsCostRequest {
    project_name: String,
    resource_kind: String,
    resource_id: String,
    provider: String,
    cost_cents: i64,
    #[serde(default = "default_currency")]
    currency: String,
    period_start: String,
    period_end: String,
}

fn default_currency() -> String {
    "USD".to_string()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RegisterSpotPlacementRequest {
    workload_name: String,
    primary_provider: String,
    primary_region: String,
    on_demand_cents_per_hour: i64,
    spot_provider: String,
    spot_region: String,
    spot_cents_per_hour: i64,
    #[serde(default = "default_min_savings_pct")]
    min_savings_pct: u32,
}

fn default_min_savings_pct() -> u32 {
    20
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GenerateRightsizingRequest {
    workload_name: String,
    current_instance_type: String,
    #[serde(default)]
    recommended_instance_type: String,
    cpu_utilization_pct: u32,
    memory_utilization_pct: u32,
    current_monthly_cents: i64,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/finops/costs", get(list_costs).post(record_cost))
        .route("/v1/finops/spot-placements", post(register_spot_placement))
        .route(
            "/v1/finops/rightsizing",
            get(list_rightsizing).post(generate_rightsizing),
        )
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
            message: "FinOps resource not found",
        },
    }
}

fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::Parse(_) => bad_request("Invalid FinOps request"),
        StoreError::NotFound(_) => not_found(),
        _ => node_jobs::internal_error(),
    }
}

async fn list_costs(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let costs = state
        .control_store
        .lock()
        .await
        .list_finops_costs(tenant)
        .map_err(map_store_error)?;
    let total_cents: i64 = costs.iter().map(|c| c.cost_cents).sum();
    Ok(Json(json!({ "costs": costs, "total_cents": total_cents })))
}

async fn record_cost(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<RecordFinOpsCostRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let entry = state
        .control_store
        .lock()
        .await
        .record_finops_cost(
            NewFinOpsCostSpec {
                tenant_id: tenant,
                project_name: body.project_name,
                resource_kind: body.resource_kind,
                resource_id: body.resource_id,
                provider: body.provider,
                cost_cents: body.cost_cents,
                currency: body.currency,
                period_start: body.period_start,
                period_end: body.period_end,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "entry": entry }))))
}

async fn register_spot_placement(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<RegisterSpotPlacementRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let placement = state
        .control_store
        .lock()
        .await
        .register_spot_placement(
            NewSpotPlacementSpec {
                tenant_id: tenant,
                workload_name: body.workload_name,
                primary_provider: body.primary_provider,
                primary_region: body.primary_region,
                on_demand_cents_per_hour: body.on_demand_cents_per_hour,
                spot_provider: body.spot_provider,
                spot_region: body.spot_region,
                spot_cents_per_hour: body.spot_cents_per_hour,
                min_savings_pct: body.min_savings_pct,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "placement": placement }))))
}

async fn list_rightsizing(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let advice = state
        .control_store
        .lock()
        .await
        .list_rightsizing_advice(tenant)
        .map_err(map_store_error)?;
    let total_monthly_savings_cents: i64 = advice
        .iter()
        .map(|item| item.estimated_monthly_savings_cents)
        .sum();
    Ok(Json(json!({
        "advice": advice,
        "total_monthly_savings_cents": total_monthly_savings_cents
    })))
}

async fn generate_rightsizing(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<GenerateRightsizingRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let advice = state
        .control_store
        .lock()
        .await
        .generate_rightsizing_advice(
            RightsizingInput {
                tenant_id: tenant,
                workload_name: body.workload_name,
                current_instance_type: body.current_instance_type,
                recommended_instance_type: body.recommended_instance_type,
                cpu_utilization_pct: body.cpu_utilization_pct,
                memory_utilization_pct: body.memory_utilization_pct,
                current_monthly_cents: body.current_monthly_cents,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "advice": advice }))))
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
            format!("finops-test-{}", Uuid::new_v4()),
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
    async fn finops_routes_record_costs_trigger_spot_arbitrage_and_advise_rightsizing() {
        let state = test_state();
        let tenant_id = Uuid::new_v4();
        let session_id = create_session(&state, tenant_id, Role::tenant_admin()).await;
        let router = app(state);

        let cost_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/finops/costs")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "project_name": "ai-inference",
                            "resource_kind": "gpu",
                            "resource_id": "a100-node-1",
                            "provider": "gcp",
                            "cost_cents": 35_000,
                            "currency": "USD",
                            "period_start": "2026-12-01T00:00:00Z",
                            "period_end": "2026-12-17T00:00:00Z"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(cost_res.status(), StatusCode::CREATED);

        let list_costs_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/v1/finops/costs")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(list_costs_res.status(), StatusCode::OK);
        let lc_bytes = axum::body::to_bytes(list_costs_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let lc_json: Value = serde_json::from_slice(&lc_bytes).unwrap();
        assert_eq!(lc_json["total_cents"], 35_000);

        let spot_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/finops/spot-placements")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "workload_name": "worker-pool",
                            "primary_provider": "aws",
                            "primary_region": "us-east-1",
                            "on_demand_cents_per_hour": 200,
                            "spot_provider": "hetzner",
                            "spot_region": "fsn1",
                            "spot_cents_per_hour": 60,
                            "min_savings_pct": 40
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(spot_res.status(), StatusCode::CREATED);
        let sp_bytes = axum::body::to_bytes(spot_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let sp_json: Value = serde_json::from_slice(&sp_bytes).unwrap();
        assert_eq!(sp_json["placement"]["arbitrage_triggered"], true);
        assert_eq!(sp_json["placement"]["arbitrage_savings_pct"], 70);

        let rs_post_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/finops/rightsizing")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "workload_name": "idle-dev",
                            "current_instance_type": "c6i.xlarge",
                            "cpu_utilization_pct": 2,
                            "memory_utilization_pct": 5,
                            "current_monthly_cents": 18_000
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(rs_post_res.status(), StatusCode::CREATED);

        let rs_get_res = router
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/v1/finops/rightsizing")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(rs_get_res.status(), StatusCode::OK);
        let rs_bytes = axum::body::to_bytes(rs_get_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let rs_json: Value = serde_json::from_slice(&rs_bytes).unwrap();
        assert_eq!(rs_json["total_monthly_savings_cents"], 18_000);
        assert_eq!(
            rs_json["advice"][0]["recommendation_kind"],
            "terminate_idle"
        );
    }
}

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
use fusionpanel_control_store::{NewContinentalSuperCellSpec, Run50kBenchmarkSpec, StoreError};
use identity::Permission;
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RegisterSuperCellRequest {
    name: String,
    continent: String,
    region_cells: u32,
    node_capacity: u64,
    site_capacity: u64,
    #[serde(default = "default_gossip_fanout")]
    gossip_fanout: u32,
}

fn default_gossip_fanout() -> u32 {
    8
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Run50kBenchmarkRequest {
    nodes_simulated: u64,
    sites_simulated: u64,
    gossip_rounds: u32,
    convergence_ms: u64,
    p99_sync_latency_ms: u64,
    converged: bool,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/v1/super-cells",
            get(list_super_cells).post(register_super_cell),
        )
        .route("/v1/super-cells/benchmark-50k", post(run_benchmark_50k))
}

fn bad_request(message: &'static str) -> ErrorResponse {
    ErrorResponse {
        error: ErrorDetail {
            code: "bad_request",
            message,
        },
    }
}

fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::Parse(_) => bad_request("Invalid 50k-node mesh super-cell request"),
        _ => node_jobs::internal_error(),
    }
}

async fn list_super_cells(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let super_cells = state
        .control_store
        .lock()
        .await
        .list_continental_super_cells(tenant)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "super_cells": super_cells })))
}

async fn register_super_cell(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<RegisterSuperCellRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let super_cell = state
        .control_store
        .lock()
        .await
        .register_continental_super_cell(
            NewContinentalSuperCellSpec {
                tenant_id: tenant,
                name: body.name,
                continent: body.continent,
                region_cells: body.region_cells,
                node_capacity: body.node_capacity,
                site_capacity: body.site_capacity,
                gossip_fanout: body.gossip_fanout,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "super_cell": super_cell })),
    ))
}

async fn run_benchmark_50k(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Run50kBenchmarkRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let benchmark = state
        .control_store
        .lock()
        .await
        .run_50k_node_500k_site_benchmark(
            Run50kBenchmarkSpec {
                tenant_id: tenant,
                nodes_simulated: body.nodes_simulated,
                sites_simulated: body.sites_simulated,
                gossip_rounds: body.gossip_rounds,
                convergence_ms: body.convergence_ms,
                p99_sync_latency_ms: body.p99_sync_latency_ms,
                converged: body.converged,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "benchmark": benchmark }))))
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
            format!("mesh50k-test-{}", Uuid::new_v4()),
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
    async fn super_cell_routes_register_list_and_run_50k_benchmark() {
        let state = test_state();
        let tenant_id = Uuid::new_v4();
        let session_id = create_session(&state, tenant_id, Role::tenant_admin()).await;
        let router = app(state);

        let create_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/super-cells")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "name": "eu-west-super",
                            "continent": "eu",
                            "region_cells": 20,
                            "node_capacity": 60000,
                            "site_capacity": 600000,
                            "gossip_fanout": 10
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(create_res.status(), StatusCode::CREATED);

        let list_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/v1/super-cells")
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
        assert_eq!(l_json["super_cells"].as_array().unwrap().len(), 1);

        let bench_res = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/super-cells/benchmark-50k")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "nodes_simulated": 50000,
                            "sites_simulated": 500000,
                            "gossip_rounds": 6,
                            "convergence_ms": 1400,
                            "p99_sync_latency_ms": 180,
                            "converged": true
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bench_res.status(), StatusCode::CREATED);
        let b_bytes = axum::body::to_bytes(bench_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let b_json: Value = serde_json::from_slice(&b_bytes).unwrap();
        assert_eq!(b_json["benchmark"]["passed"], true);
        assert_eq!(b_json["benchmark"]["super_cell_count"], 1);
    }
}

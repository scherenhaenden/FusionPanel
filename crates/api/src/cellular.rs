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
use fusionpanel_control_store::{NewControlPlaneCellSpec, StoreError};
use identity::Permission;
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RegisterCellRequest {
    cell_name: String,
    region: String,
    endpoint_url: String,
    max_node_capacity: u32,
    #[serde(default = "default_blast_radius")]
    blast_radius_pct: u32,
}

fn default_blast_radius() -> u32 {
    10
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpsertDirectoryEntryRequest {
    resource_key: String,
    preferred_region: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Simulate10kRequest {
    #[serde(default = "default_total_nodes")]
    total_nodes: u32,
    #[serde(default = "default_max_nodes_per_cell")]
    max_nodes_per_cell: u32,
}

fn default_total_nodes() -> u32 {
    10_000
}

fn default_max_nodes_per_cell() -> u32 {
    1_000
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/cells", get(list_cells).post(register_cell))
        .route("/v1/cells/directory", post(upsert_directory_entry))
        .route("/v1/cells/simulate-10k", post(simulate_10k))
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
            message: "Control plane cell not found",
        },
    }
}

fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::Parse(_) => bad_request("Invalid cellular control plane request"),
        StoreError::NotFound(_) => not_found(),
        _ => node_jobs::internal_error(),
    }
}

async fn list_cells(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let cells = state
        .control_store
        .lock()
        .await
        .list_control_plane_cells(tenant)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "cells": cells })))
}

async fn register_cell(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<RegisterCellRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let cell = state
        .control_store
        .lock()
        .await
        .register_control_plane_cell(
            NewControlPlaneCellSpec {
                tenant_id: tenant,
                cell_name: body.cell_name,
                region: body.region,
                endpoint_url: body.endpoint_url,
                max_node_capacity: body.max_node_capacity,
                blast_radius_pct: body.blast_radius_pct,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "cell": cell }))))
}

async fn upsert_directory_entry(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<UpsertDirectoryEntryRequest>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let entry = state
        .control_store
        .lock()
        .await
        .upsert_cell_directory_entry(tenant, &body.resource_key, &body.preferred_region, &now)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "entry": entry })))
}

async fn simulate_10k(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Simulate10kRequest>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let simulation = state
        .control_store
        .lock()
        .await
        .run_10k_node_cell_simulation(tenant, body.total_nodes, body.max_nodes_per_cell, &now)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "simulation": simulation })))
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
            format!("cell-test-{}", Uuid::new_v4()),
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
    async fn cellular_routes_register_route_and_simulate_10k_nodes() {
        let state = test_state();
        let tenant_id = Uuid::new_v4();
        let session_id = create_session(&state, tenant_id, Role::tenant_admin()).await;
        let router = app(state);

        let reg_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/cells")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "cell_name": "eu-central-1a",
                            "region": "eu-central",
                            "endpoint_url": "https://cell-eu.internal:8443",
                            "max_node_capacity": 1000,
                            "blast_radius_pct": 10
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(reg_res.status(), StatusCode::CREATED);

        let list_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/v1/cells")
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
        assert_eq!(l_json["cells"].as_array().unwrap().len(), 1);

        let dir_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/cells/directory")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "resource_key": "node/eu-001",
                            "preferred_region": "eu-central"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(dir_res.status(), StatusCode::OK);
        let d_bytes = axum::body::to_bytes(dir_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let d_json: Value = serde_json::from_slice(&d_bytes).unwrap();
        assert_eq!(d_json["entry"]["assigned_region"], "eu-central");

        let sim_res = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/cells/simulate-10k")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "total_nodes": 10000,
                            "max_nodes_per_cell": 1000
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(sim_res.status(), StatusCode::OK);
        let s_bytes = axum::body::to_bytes(sim_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let s_json: Value = serde_json::from_slice(&s_bytes).unwrap();
        assert_eq!(s_json["simulation"]["total_nodes"], 10000);
        assert_eq!(s_json["simulation"]["cell_count"], 10);
        assert_eq!(s_json["simulation"]["all_cells_within_capacity"], true);
        assert_eq!(s_json["simulation"]["all_cells_within_blast_radius"], true);
    }
}

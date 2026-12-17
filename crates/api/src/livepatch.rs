#![forbid(unsafe_code)]

use super::{
    node_jobs,
    websites::{require_website_permission, website_authorization_context},
    AppState, ErrorDetail, ErrorResponse,
};
use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
    Json, Router,
};
use chrono::Utc;
use fusionpanel_control_store::{NewKernelLivepatchSpec, StartNodeDrainSpec, StoreError};
use identity::Permission;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ApplyLivepatchRequest {
    node_name: String,
    kernel_version: String,
    patch_id: String,
    #[serde(default)]
    cve_ids: Vec<String>,
    #[serde(default)]
    reboot_required: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StartDrainRequest {
    node_name: String,
    reason: String,
    #[serde(default)]
    workloads_evacuated: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CompleteDrainRequest {
    health_gate_passed: bool,
    health_summary: String,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/v1/fleet/livepatches",
            get(list_livepatches).post(apply_livepatch),
        )
        .route("/v1/fleet/drains", post(start_drain))
        .route("/v1/fleet/drains/{id}/complete", post(complete_drain))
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
            message: "Fleet drain operation not found",
        },
    }
}

fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::Parse(_) => bad_request("Invalid fleet livepatch or drain request"),
        StoreError::NotFound(_) => not_found(),
        _ => node_jobs::internal_error(),
    }
}

async fn list_livepatches(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let livepatches = state
        .control_store
        .lock()
        .await
        .list_kernel_livepatches(tenant)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "livepatches": livepatches })))
}

async fn apply_livepatch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ApplyLivepatchRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let livepatch = state
        .control_store
        .lock()
        .await
        .apply_kernel_livepatch(
            NewKernelLivepatchSpec {
                tenant_id: tenant,
                node_name: body.node_name,
                kernel_version: body.kernel_version,
                patch_id: body.patch_id,
                cve_ids: body.cve_ids,
                reboot_required: body.reboot_required,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "livepatch": livepatch }))))
}

async fn start_drain(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<StartDrainRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let drain = state
        .control_store
        .lock()
        .await
        .start_node_drain(
            StartNodeDrainSpec {
                tenant_id: tenant,
                node_name: body.node_name,
                reason: body.reason,
                workloads_evacuated: body.workloads_evacuated,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "drain": drain }))))
}

async fn complete_drain(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<CompleteDrainRequest>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let drain = state
        .control_store
        .lock()
        .await
        .complete_node_drain_with_health_gate(
            tenant,
            id,
            body.health_gate_passed,
            &body.health_summary,
            &now,
        )
        .map_err(map_store_error)?;
    Ok(Json(json!({ "drain": drain })))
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
            format!("livepatch-test-{}", Uuid::new_v4()),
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
    async fn fleet_livepatch_and_health_gated_drain_routes() {
        let state = test_state();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();
        let session_a = create_session(&state, tenant_a, Role::tenant_admin()).await;
        let session_b = create_session(&state, tenant_b, Role::tenant_admin()).await;
        let router = app(state);

        // Apply kernel livepatch
        let patch_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/fleet/livepatches")
                    .header(header::AUTHORIZATION, format!("Bearer {session_a}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "node_name": "node-eu-01",
                            "kernel_version": "6.8.0-45-generic",
                            "patch_id": "kpatch-2026-12",
                            "cve_ids": ["CVE-2026-1042"],
                            "reboot_required": false
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(patch_res.status(), StatusCode::CREATED);

        // List livepatches for tenant A
        let list_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/v1/fleet/livepatches")
                    .header(header::AUTHORIZATION, format!("Bearer {session_a}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(list_res.status(), StatusCode::OK);
        let list_bytes = axum::body::to_bytes(list_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let list_json: Value = serde_json::from_slice(&list_bytes).unwrap();
        assert_eq!(list_json["livepatches"].as_array().unwrap().len(), 1);
        assert_eq!(list_json["livepatches"][0]["reboot_required"], false);

        // Start zero-reboot rolling drain
        let drain_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/fleet/drains")
                    .header(header::AUTHORIZATION, format!("Bearer {session_a}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "node_name": "node-eu-01",
                            "reason": "rolling-maintenance",
                            "workloads_evacuated": 12
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(drain_res.status(), StatusCode::CREATED);
        let d_bytes = axum::body::to_bytes(drain_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let d_json: Value = serde_json::from_slice(&d_bytes).unwrap();
        let drain_id = d_json["drain"]["id"].as_str().unwrap();

        // Tenant B cannot complete Tenant A's drain
        let cross_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/fleet/drains/{drain_id}/complete"))
                    .header(header::AUTHORIZATION, format!("Bearer {session_b}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "health_gate_passed": true,
                            "health_summary": "probes ok"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(cross_res.status(), StatusCode::NOT_FOUND);

        // Post-drain health gate failure blocks undrain
        let fail_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/fleet/drains/{drain_id}/complete"))
                    .header(header::AUTHORIZATION, format!("Bearer {session_a}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "health_gate_passed": false,
                            "health_summary": "node readiness probe failed"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(fail_res.status(), StatusCode::OK);
        let f_bytes = axum::body::to_bytes(fail_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let f_json: Value = serde_json::from_slice(&f_bytes).unwrap();
        assert_eq!(f_json["drain"]["status"], "blocked_unhealthy");
        assert_eq!(f_json["drain"]["undrained"], false);

        // Passing health gate completes drain and undrains node
        let ok_res = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/fleet/drains/{drain_id}/complete"))
                    .header(header::AUTHORIZATION, format!("Bearer {session_a}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "health_gate_passed": true,
                            "health_summary": "all probes green"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ok_res.status(), StatusCode::OK);
        let ok_bytes = axum::body::to_bytes(ok_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let ok_json: Value = serde_json::from_slice(&ok_bytes).unwrap();
        assert_eq!(ok_json["drain"]["status"], "completed");
        assert_eq!(ok_json["drain"]["undrained"], true);
    }
}

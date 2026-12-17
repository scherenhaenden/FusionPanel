#![forbid(unsafe_code)]

use super::{
    node_jobs,
    websites::{require_website_permission, website_authorization_context},
    AppState, ErrorDetail, ErrorResponse,
};
use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post, put},
    Json, Router,
};
use chrono::Utc;
use fusionpanel_control_store::{IsolateRuntime, NewEdgeFunctionSpec, StoreError};
use identity::Permission;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateKvNamespaceRequest {
    name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PutKvEntryRequest {
    value: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeployEdgeFunctionRequest {
    name: String,
    runtime: IsolateRuntime,
    module_sha256: String,
    #[serde(default)]
    http_route: Option<String>,
    #[serde(default)]
    cron_schedule: Option<String>,
    #[serde(default)]
    kv_namespace_id: Option<Uuid>,
    #[serde(default = "default_mem_mb")]
    memory_limit_mb: u32,
}

fn default_mem_mb() -> u32 {
    64
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InvokeEdgeFunctionRequest {
    cold_start_ms: u32,
    duration_ms: u32,
    #[serde(default = "default_status_code")]
    status_code: u16,
}

fn default_status_code() -> u16 {
    200
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/edge/kv", post(create_kv_namespace))
        .route(
            "/v1/edge/kv/{namespace_id}/{key}",
            put(put_kv_entry).get(get_kv_entry),
        )
        .route(
            "/v1/edge/functions",
            get(list_functions).post(deploy_function),
        )
        .route("/v1/edge/functions/{id}/invoke", post(invoke_function))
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
            message: "Edge function or KV resource not found",
        },
    }
}

fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::Parse(_) => bad_request("Invalid edge function or KV request"),
        StoreError::NotFound(_) => not_found(),
        _ => node_jobs::internal_error(),
    }
}

async fn create_kv_namespace(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<CreateKvNamespaceRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let ns = state
        .control_store
        .lock()
        .await
        .create_edge_kv_namespace(tenant, &body.name, &now)
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "namespace": ns }))))
}

async fn put_kv_entry(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((namespace_id, key)): Path<(Uuid, String)>,
    Json(body): Json<PutKvEntryRequest>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let entry = state
        .control_store
        .lock()
        .await
        .put_edge_kv_entry(tenant, namespace_id, &key, &body.value, &now)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "entry": entry })))
}

async fn get_kv_entry(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((namespace_id, key)): Path<(Uuid, String)>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let entry = state
        .control_store
        .lock()
        .await
        .get_edge_kv_entry(tenant, namespace_id, &key)
        .map_err(map_store_error)?
        .ok_or_else(not_found)?;
    Ok(Json(json!({ "entry": entry })))
}

async fn list_functions(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let functions = state
        .control_store
        .lock()
        .await
        .list_edge_functions(tenant)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "functions": functions })))
}

async fn deploy_function(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<DeployEdgeFunctionRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let func = state
        .control_store
        .lock()
        .await
        .deploy_edge_function(
            NewEdgeFunctionSpec {
                tenant_id: tenant,
                name: body.name,
                runtime: body.runtime,
                module_sha256: body.module_sha256,
                http_route: body.http_route,
                cron_schedule: body.cron_schedule,
                kv_namespace_id: body.kv_namespace_id,
                memory_limit_mb: body.memory_limit_mb,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "function": func }))))
}

async fn invoke_function(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<InvokeEdgeFunctionRequest>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let (invocation, function) = state
        .control_store
        .lock()
        .await
        .record_edge_invocation(
            tenant,
            id,
            body.cold_start_ms,
            body.duration_ms,
            body.status_code,
            &now,
        )
        .map_err(map_store_error)?;
    Ok(Json(
        json!({ "invocation": invocation, "function": function }),
    ))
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
            format!("edge-test-{}", Uuid::new_v4()),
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
    async fn edge_function_routes_deploy_and_meter_wasm_invocations() {
        let state = test_state();
        let tenant_id = Uuid::new_v4();
        let session_id = create_session(&state, tenant_id, Role::tenant_admin()).await;
        let router = app(state);

        let fn_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/edge/functions")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "name": "wasm-router",
                            "runtime": "wasm",
                            "module_sha256": "d".repeat(64),
                            "http_route": "/api/edge/ping",
                            "memory_limit_mb": 32
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(fn_res.status(), StatusCode::CREATED);
        let f_bytes = axum::body::to_bytes(fn_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let f_json: Value = serde_json::from_slice(&f_bytes).unwrap();
        let fn_id = f_json["function"]["id"].as_str().unwrap();

        let inv_res = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/edge/functions/{fn_id}/invoke"))
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "cold_start_ms": 3,
                            "duration_ms": 1,
                            "status_code": 200
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(inv_res.status(), StatusCode::OK);
        let i_bytes = axum::body::to_bytes(inv_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let i_json: Value = serde_json::from_slice(&i_bytes).unwrap();
        assert_eq!(i_json["function"]["invocation_count"], 1);
        assert_eq!(i_json["invocation"]["cold_start_ms"], 3);
    }
}

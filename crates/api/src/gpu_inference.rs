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
use fusionpanel_control_store::{
    GpuPartitionMode, InferenceEngine, NewGpuSliceSpec, NewInferenceEndpointSpec, StoreError,
};
use identity::Permission;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AllocateGpuSliceRequest {
    node_id: String,
    gpu_model: String,
    partition_mode: GpuPartitionMode,
    #[serde(default)]
    mig_profile: Option<String>,
    vram_gb: u32,
    compute_units: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeployInferenceEndpointRequest {
    slice_id: Uuid,
    name: String,
    engine: InferenceEngine,
    model_id: String,
    #[serde(default)]
    openai_compat_path: Option<String>,
    #[serde(default = "default_max_context_tokens")]
    max_context_tokens: u32,
}

fn default_max_context_tokens() -> u32 {
    32_768
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MeterInferenceTokensRequest {
    request_id: String,
    prompt_tokens: u64,
    completion_tokens: u64,
    #[serde(default)]
    latency_ms: u32,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/ai/gpu-slices", get(list_slices).post(allocate_slice))
        .route(
            "/v1/ai/endpoints",
            get(list_endpoints).post(deploy_endpoint),
        )
        .route("/v1/ai/endpoints/{id}/meter", post(meter_tokens))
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
            message: "AI GPU slice or inference endpoint not found",
        },
    }
}

fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::Parse(_) => bad_request("Invalid AI/GPU inference request"),
        StoreError::NotFound(_) => not_found(),
        _ => node_jobs::internal_error(),
    }
}

async fn list_slices(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let slices = state
        .control_store
        .lock()
        .await
        .list_gpu_slices(tenant)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "slices": slices })))
}

async fn allocate_slice(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<AllocateGpuSliceRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let slice = state
        .control_store
        .lock()
        .await
        .allocate_gpu_slice(
            NewGpuSliceSpec {
                tenant_id: tenant,
                node_id: body.node_id,
                gpu_model: body.gpu_model,
                partition_mode: body.partition_mode,
                mig_profile: body.mig_profile,
                vram_gb: body.vram_gb,
                compute_units: body.compute_units,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "slice": slice }))))
}

async fn list_endpoints(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let endpoints = state
        .control_store
        .lock()
        .await
        .list_inference_endpoints(tenant)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "endpoints": endpoints })))
}

async fn deploy_endpoint(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<DeployInferenceEndpointRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let endpoint = state
        .control_store
        .lock()
        .await
        .deploy_inference_endpoint(
            NewInferenceEndpointSpec {
                tenant_id: tenant,
                slice_id: body.slice_id,
                name: body.name,
                engine: body.engine,
                model_id: body.model_id,
                openai_compat_path: body.openai_compat_path,
                max_context_tokens: body.max_context_tokens,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "endpoint": endpoint }))))
}

async fn meter_tokens(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<MeterInferenceTokensRequest>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let (usage, endpoint) = state
        .control_store
        .lock()
        .await
        .meter_inference_tokens(
            tenant,
            id,
            &body.request_id,
            body.prompt_tokens,
            body.completion_tokens,
            body.latency_ms,
            &now,
        )
        .map_err(map_store_error)?;
    Ok(Json(json!({ "usage": usage, "endpoint": endpoint })))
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
            format!("ai-gpu-test-{}", Uuid::new_v4()),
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
    async fn ai_gpu_routes_allocate_mig_deploy_vllm_and_meter_tokens() {
        let state = test_state();
        let tenant_id = Uuid::new_v4();
        let session_id = create_session(&state, tenant_id, Role::tenant_admin()).await;
        let router = app(state);

        let slice_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/ai/gpu-slices")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "node_id": "gpu-h100-01",
                            "gpu_model": "NVIDIA H100",
                            "partition_mode": "mig",
                            "mig_profile": "3g.40gb",
                            "vram_gb": 40,
                            "compute_units": 42
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(slice_res.status(), StatusCode::CREATED);
        let s_bytes = axum::body::to_bytes(slice_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let s_json: Value = serde_json::from_slice(&s_bytes).unwrap();
        let slice_id = s_json["slice"]["id"].as_str().unwrap();

        let ep_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/ai/endpoints")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "slice_id": slice_id,
                            "name": "qwen-vllm",
                            "engine": "vllm",
                            "model_id": "Qwen/Qwen2.5-14B-Instruct",
                            "max_context_tokens": 32768
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ep_res.status(), StatusCode::CREATED);
        let e_bytes = axum::body::to_bytes(ep_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let e_json: Value = serde_json::from_slice(&e_bytes).unwrap();
        let endpoint_id = e_json["endpoint"]["id"].as_str().unwrap();
        assert_eq!(
            e_json["endpoint"]["openai_compat_path"],
            "/v1/chat/completions"
        );

        let meter_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/ai/endpoints/{endpoint_id}/meter"))
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "request_id": "chatcmpl-001",
                            "prompt_tokens": 250,
                            "completion_tokens": 110,
                            "latency_ms": 145
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(meter_res.status(), StatusCode::OK);
        let m_bytes = axum::body::to_bytes(meter_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let m_json: Value = serde_json::from_slice(&m_bytes).unwrap();
        assert_eq!(m_json["usage"]["total_tokens"], 360);
        assert_eq!(m_json["endpoint"]["prompt_tokens_total"], 250);
        assert_eq!(m_json["endpoint"]["completion_tokens_total"], 110);
        assert_eq!(m_json["endpoint"]["total_tokens"], 360);

        let list_res = router
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/v1/ai/endpoints")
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
        assert_eq!(l_json["endpoints"].as_array().unwrap().len(), 1);
    }
}

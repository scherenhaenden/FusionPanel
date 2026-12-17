#![forbid(unsafe_code)]

//! Sprint 34 API: Multi-service Docker Compose stack lifecycle (CTR-02),
//! NVIDIA/GPU device passthrough & VRAM reporting (CTR-07), and
//! HTTP-proxy-triggered idle container sleep/wake (CTR-12).

use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use chrono::Utc;
use fusionpanel_control_store::{
    ContainerSleepPolicySpec, CreateComposeStackSpec, RegisterHostGpuSpec, StoreError,
};
use identity::Permission;
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use super::{
    node_jobs,
    websites::{require_website_permission, website_authorization_context},
    AppState,
};

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        // CTR-02: Docker Compose Stack Lifecycle
        .route(
            "/v1/containers/compose/stacks",
            get(list_compose_stacks).post(create_compose_stack),
        )
        .route(
            "/v1/containers/compose/stacks/{id}",
            get(get_compose_stack).delete(delete_compose_stack),
        )
        .route(
            "/v1/containers/compose/stacks/{id}/deploy",
            post(deploy_compose_stack),
        )
        .route(
            "/v1/containers/compose/stacks/{id}/stop",
            post(stop_compose_stack),
        )
        .route(
            "/v1/containers/compose/stacks/{id}/remove",
            post(remove_compose_runtime),
        )
        .route(
            "/v1/containers/compose/stacks/{id}/purge",
            post(purge_compose_volumes),
        )
        // CTR-07: Host GPU Inventory & Passthrough
        .route(
            "/v1/containers/gpus",
            get(list_host_gpus).post(register_host_gpu),
        )
        .route("/v1/containers/gpu-allocations", get(list_gpu_allocations))
        .route(
            "/v1/containers/{id}/gpu-passthrough",
            get(get_container_gpu_passthrough)
                .post(attach_container_gpu_passthrough)
                .delete(detach_container_gpu_passthrough),
        )
        .route(
            "/v1/containers/compose/stacks/{id}/gpu-passthrough",
            post(attach_stack_gpu_passthrough).delete(detach_stack_gpu_passthrough),
        )
        // CTR-12: Idle Container Sleep/Wake
        .route("/v1/containers/sleep-policies", get(list_sleep_policies))
        .route(
            "/v1/containers/{id}/sleep-policy",
            get(get_container_sleep_policy).put(upsert_container_sleep_policy),
        )
        .route(
            "/v1/containers/{id}/sleep-check",
            post(check_container_sleep),
        )
        .route("/v1/containers/{id}/wake", post(wake_container))
}

// Keep handler errors small until Axum converts them into HTTP responses.
enum ContainerError {
    Json(StatusCode, &'static str, String),
    Core(super::ErrorResponse),
}

impl From<super::ErrorResponse> for ContainerError {
    fn from(error: super::ErrorResponse) -> Self {
        Self::Core(error)
    }
}

impl IntoResponse for ContainerError {
    fn into_response(self) -> Response {
        match self {
            Self::Json(status, code, message) => (
                status,
                Json(json!({"error":{"code":code,"message":message}})),
            )
                .into_response(),
            Self::Core(error) => error.into_response(),
        }
    }
}

fn json_error(
    status: StatusCode,
    code: &'static str,
    message: impl Into<String>,
) -> ContainerError {
    ContainerError::Json(status, code, message.into())
}

fn map_store_error(err: StoreError) -> ContainerError {
    match err {
        StoreError::Parse(msg) => json_error(StatusCode::BAD_REQUEST, "bad_request", msg),
        StoreError::ContainerNotFound(_) | StoreError::NotFound(_) => {
            json_error(StatusCode::NOT_FOUND, "not_found", "Resource not found")
        }
        StoreError::IdempotencyConflict | StoreError::ContainerOperationInProgress => json_error(
            StatusCode::CONFLICT,
            "conflict",
            "Compose operation conflicts with an existing request",
        ),
        StoreError::ContainerConflict(msg) => json_error(StatusCode::CONFLICT, "conflict", msg),
        _ => node_jobs::internal_error().into(),
    }
}

fn parse_uuid(raw: &str, label: &str) -> Result<Uuid, ContainerError> {
    Uuid::parse_str(raw).map_err(|_| {
        json_error(
            StatusCode::BAD_REQUEST,
            "bad_request",
            format!("Invalid {label}"),
        )
    })
}

// ---------------------------------------------------------------------------
// CTR-02: Docker Compose Stack Lifecycle
// ---------------------------------------------------------------------------

async fn list_compose_stacks(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ContainerError> {
    let context = website_authorization_context(&state, &headers)
        .await
        .map_err(ContainerError::from)?;
    require_website_permission(&context, Permission::SiteRead, None)
        .map_err(ContainerError::from)?;
    let tenant_id = context.tenant_id.to_uuid();

    let store = state.control_store.lock().await;
    let stacks = store
        .list_compose_stacks_for_tenant(tenant_id)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "stacks": stacks })))
}

async fn create_compose_stack(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<CreateComposeStackSpec>,
) -> Result<(StatusCode, Json<Value>), ContainerError> {
    let context = website_authorization_context(&state, &headers)
        .await
        .map_err(ContainerError::from)?;
    require_website_permission(&context, Permission::SiteCreate, None)
        .map_err(ContainerError::from)?;
    let tenant_id = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();

    let mut store = state.control_store.lock().await;
    let stack = store
        .create_compose_stack(tenant_id, body, &now)
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "stack": stack }))))
}

async fn get_compose_stack(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<Json<Value>, ContainerError> {
    let context = website_authorization_context(&state, &headers)
        .await
        .map_err(ContainerError::from)?;
    require_website_permission(&context, Permission::SiteRead, None)
        .map_err(ContainerError::from)?;
    let stack_id = parse_uuid(&id_str, "stack id")?;
    let tenant_id = context.tenant_id.to_uuid();

    let store = state.control_store.lock().await;
    let stack = store
        .get_compose_stack_for_tenant(stack_id, tenant_id)
        .map_err(map_store_error)?
        .ok_or_else(|| {
            json_error(
                StatusCode::NOT_FOUND,
                "not_found",
                "Compose stack not found",
            )
        })?;
    Ok(Json(json!({ "stack": stack })))
}

async fn queue_compose_operation(
    state: &AppState,
    tenant: Uuid,
    stack_id: Uuid,
    action: fusionpanel_agent_protocol::compose_v1::ComposeAction,
    headers: &HeaderMap,
) -> Result<Json<Value>, ContainerError> {
    use fusionpanel_agent_protocol::{
        compose_v1::{parse_compose_subset, ComposeAction, ComposePayload},
        Operation, Request,
    };
    let stack = state
        .control_store
        .lock()
        .await
        .get_compose_stack_for_tenant(stack_id, tenant)
        .map_err(map_store_error)?
        .ok_or_else(|| {
            json_error(
                StatusCode::NOT_FOUND,
                "not_found",
                "Compose stack not found",
            )
        })?;
    let node = stack.node_id.ok_or_else(|| {
        json_error(
            StatusCode::NOT_IMPLEMENTED,
            "compose_runtime_unavailable",
            "Assign a node to the Compose stack before execution",
        )
    })?;
    if stack.allow_host_network {
        return Err(json_error(
            StatusCode::BAD_REQUEST,
            "unsupported_compose",
            "Host networking is unsupported",
        ));
    }
    let services = parse_compose_subset(&stack.compose_yaml)
        .map_err(|e| json_error(StatusCode::BAD_REQUEST, "unsupported_compose", e))?;
    let key = headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .filter(|s| !s.is_empty() && s.len() <= 100 && s.bytes().all(|b| b.is_ascii_graphic()))
        .ok_or_else(|| {
            json_error(
                StatusCode::BAD_REQUEST,
                "bad_request",
                "A valid Idempotency-Key is required",
            )
        })?;
    let scoped_key = format!("compose:{tenant}:{key}");
    let action_name = match action {
        ComposeAction::Deploy => "deploy",
        ComposeAction::Stop => "stop",
        ComposeAction::Remove => "remove",
        ComposeAction::Purge => "purge",
    };
    let reservation = state
        .control_store
        .lock()
        .await
        .reserve_compose_operation(tenant, stack_id, node, action_name, &scoped_key)
        .map_err(map_store_error)?;
    let request = Request {
        version: 1,
        request_id: reservation.request_id,
        operation: Operation::ComposeApply(ComposePayload {
            tenant_id: tenant,
            node_id: node,
            stack_id,
            action,
            services,
        }),
    };
    request.validate().map_err(|_| {
        json_error(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "Invalid Compose request",
        )
    })?;
    let payload = serde_json::to_value(request).map_err(|_| node_jobs::internal_error())?;
    let (job_id, _) = state
        .jobs_store
        .lock()
        .await
        .create_targeted_idempotent(
            "agent_operation",
            &payload,
            &scoped_key,
            &payload,
            &node.to_string(),
        )
        .map_err(node_jobs::map_job_error)?;
    let job = state
        .jobs_store
        .lock()
        .await
        .get(&job_id)
        .map_err(node_jobs::map_job_error)?;
    Ok(Json(
        json!({"job": node_jobs::sanitize_job_for_operator(job), "stack_id": stack_id}),
    ))
}

async fn deploy_compose_stack(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<(StatusCode, Json<Value>), ContainerError> {
    let context = website_authorization_context(&state, &headers)
        .await
        .map_err(ContainerError::from)?;
    require_website_permission(&context, Permission::SiteUpdate, None)
        .map_err(ContainerError::from)?;
    let stack_id = parse_uuid(&id_str, "stack id")?;
    let result = queue_compose_operation(
        &state,
        context.tenant_id.to_uuid(),
        stack_id,
        fusionpanel_agent_protocol::compose_v1::ComposeAction::Deploy,
        &headers,
    )
    .await?;
    Ok((StatusCode::ACCEPTED, result))
}

async fn stop_compose_stack(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<(StatusCode, Json<Value>), ContainerError> {
    let context = website_authorization_context(&state, &headers)
        .await
        .map_err(ContainerError::from)?;
    require_website_permission(&context, Permission::SiteUpdate, None)
        .map_err(ContainerError::from)?;
    let stack_id = parse_uuid(&id_str, "stack id")?;
    let result = queue_compose_operation(
        &state,
        context.tenant_id.to_uuid(),
        stack_id,
        fusionpanel_agent_protocol::compose_v1::ComposeAction::Stop,
        &headers,
    )
    .await?;
    Ok((StatusCode::ACCEPTED, result))
}

async fn remove_compose_runtime(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<(StatusCode, Json<Value>), ContainerError> {
    let context = website_authorization_context(&state, &headers)
        .await
        .map_err(ContainerError::from)?;
    require_website_permission(&context, Permission::SiteDelete, None)
        .map_err(ContainerError::from)?;
    let stack_id = parse_uuid(&id_str, "stack id")?;
    let result = queue_compose_operation(
        &state,
        context.tenant_id.to_uuid(),
        stack_id,
        fusionpanel_agent_protocol::compose_v1::ComposeAction::Remove,
        &headers,
    )
    .await?;
    Ok((StatusCode::ACCEPTED, result))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PurgeComposeRequest {
    confirm_stack_id: Uuid,
}

async fn purge_compose_volumes(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
    Json(body): Json<PurgeComposeRequest>,
) -> Result<(StatusCode, Json<Value>), ContainerError> {
    let context = website_authorization_context(&state, &headers)
        .await
        .map_err(ContainerError::from)?;
    require_website_permission(&context, Permission::SiteDelete, None)
        .map_err(ContainerError::from)?;
    let stack_id = parse_uuid(&id_str, "stack id")?;
    if body.confirm_stack_id != stack_id {
        return Err(json_error(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "Confirm the exact stack ID to purge its data",
        ));
    }
    let result = queue_compose_operation(
        &state,
        context.tenant_id.to_uuid(),
        stack_id,
        fusionpanel_agent_protocol::compose_v1::ComposeAction::Purge,
        &headers,
    )
    .await?;
    Ok((StatusCode::ACCEPTED, result))
}

pub(super) async fn record_compose_completion(
    state: &AppState,
    job: &fusionpanel_jobs::Job,
) -> Result<(), super::ErrorResponse> {
    use fusionpanel_agent_protocol::{Operation, Request};
    let Ok(request) = serde_json::from_value::<Request>(job.payload.clone()) else {
        return Ok(());
    };
    if !matches!(request.operation, Operation::ComposeApply(_)) {
        return Ok(());
    }
    let node = job
        .worker_id
        .as_deref()
        .and_then(|s| Uuid::parse_str(s).ok());
    state
        .control_store
        .lock()
        .await
        .complete_compose_operation(
            request.request_id,
            node,
            job.state == fusionpanel_jobs::JobState::Succeeded,
            &Utc::now().to_rfc3339(),
        )
        .map_err(|_| node_jobs::internal_error())?;
    Ok(())
}

async fn delete_compose_stack(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<StatusCode, ContainerError> {
    let context = website_authorization_context(&state, &headers)
        .await
        .map_err(ContainerError::from)?;
    require_website_permission(&context, Permission::SiteDelete, None)
        .map_err(ContainerError::from)?;
    let stack_id = parse_uuid(&id_str, "stack id")?;
    let tenant_id = context.tenant_id.to_uuid();

    let mut store = state.control_store.lock().await;
    if !store
        .compose_can_delete(tenant_id, stack_id)
        .map_err(map_store_error)?
    {
        return Err(json_error(
            StatusCode::CONFLICT,
            "conflict",
            "Remove the Compose runtime before deleting its definition",
        ));
    }
    let stack = store
        .get_compose_stack_for_tenant(stack_id, tenant_id)
        .map_err(map_store_error)?
        .ok_or_else(|| {
            json_error(
                StatusCode::NOT_FOUND,
                "not_found",
                "Compose stack not found",
            )
        })?;
    if stack.state == "removed" {
        let has_volumes =
            fusionpanel_agent_protocol::compose_v1::parse_compose_subset(&stack.compose_yaml)
                .map(|services| services.values().any(|s| !s.mounts.is_empty()))
                .unwrap_or(true);
        if has_volumes {
            return Err(json_error(
                StatusCode::CONFLICT,
                "conflict",
                "Purge retained Compose volumes before deleting the definition",
            ));
        }
    }
    store
        .delete_compose_stack(stack_id, tenant_id)
        .map_err(map_store_error)?;
    Ok(StatusCode::NO_CONTENT)
}

// ---------------------------------------------------------------------------
// CTR-07: NVIDIA/GPU Device Passthrough & VRAM Reporting
// ---------------------------------------------------------------------------

async fn list_host_gpus(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ContainerError> {
    let context = website_authorization_context(&state, &headers)
        .await
        .map_err(ContainerError::from)?;
    require_website_permission(&context, Permission::SiteRead, None)
        .map_err(ContainerError::from)?;

    let store = state.control_store.lock().await;
    let gpus = store.list_host_gpus().map_err(map_store_error)?;
    let total_vram_mb: u64 = gpus.iter().map(|g| g.vram_mb).sum();
    let used_vram_mb: u64 = gpus.iter().map(|g| g.vram_used_mb).sum();
    let free_vram_mb = total_vram_mb.saturating_sub(used_vram_mb);

    Ok(Json(json!({
        "gpus": gpus,
        "summary": {
            "gpu_count": gpus.len(),
            "total_vram_mb": total_vram_mb,
            "used_vram_mb": used_vram_mb,
            "free_vram_mb": free_vram_mb,
        }
    })))
}

async fn register_host_gpu(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<RegisterHostGpuSpec>,
) -> Result<(StatusCode, Json<Value>), ContainerError> {
    let context = website_authorization_context(&state, &headers)
        .await
        .map_err(ContainerError::from)?;
    require_website_permission(&context, Permission::SiteCreate, None)
        .map_err(ContainerError::from)?;
    let now = Utc::now().to_rfc3339();

    let mut store = state.control_store.lock().await;
    let gpu = store
        .register_host_gpu(body, &now)
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "gpu": gpu }))))
}

async fn list_gpu_allocations(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ContainerError> {
    let context = website_authorization_context(&state, &headers)
        .await
        .map_err(ContainerError::from)?;
    require_website_permission(&context, Permission::SiteRead, None)
        .map_err(ContainerError::from)?;
    let tenant_id = context.tenant_id.to_uuid();

    let store = state.control_store.lock().await;
    let allocations = store
        .list_gpu_allocations(tenant_id)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "allocations": allocations })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AttachGpuPassthroughRequest {
    gpu_indices: Vec<u32>,
    vram_limit_mb: u64,
}

async fn get_container_gpu_passthrough(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<Json<Value>, ContainerError> {
    let context = website_authorization_context(&state, &headers)
        .await
        .map_err(ContainerError::from)?;
    require_website_permission(&context, Permission::SiteRead, None)
        .map_err(ContainerError::from)?;
    let container_id = parse_uuid(&id_str, "container id")?;
    let tenant_id = context.tenant_id.to_uuid();

    let store = state.control_store.lock().await;
    store
        .get_container_for_tenant(container_id, tenant_id)
        .map_err(map_store_error)?;
    let allocation = store
        .get_gpu_passthrough(tenant_id, container_id)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "allocation": allocation })))
}

async fn attach_container_gpu_passthrough(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
    Json(body): Json<AttachGpuPassthroughRequest>,
) -> Result<Json<Value>, ContainerError> {
    let context = website_authorization_context(&state, &headers)
        .await
        .map_err(ContainerError::from)?;
    require_website_permission(&context, Permission::SiteUpdate, None)
        .map_err(ContainerError::from)?;
    let container_id = parse_uuid(&id_str, "container id")?;
    let tenant_id = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();

    let mut store = state.control_store.lock().await;
    store
        .get_container_for_tenant(container_id, tenant_id)
        .map_err(map_store_error)?;
    let allocation = store
        .attach_gpu_passthrough(
            tenant_id,
            container_id,
            "container",
            body.gpu_indices,
            body.vram_limit_mb,
            &now,
        )
        .map_err(map_store_error)?;
    Ok(Json(json!({ "allocation": allocation })))
}

async fn detach_container_gpu_passthrough(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<Json<Value>, ContainerError> {
    let context = website_authorization_context(&state, &headers)
        .await
        .map_err(ContainerError::from)?;
    require_website_permission(&context, Permission::SiteUpdate, None)
        .map_err(ContainerError::from)?;
    let container_id = parse_uuid(&id_str, "container id")?;
    let tenant_id = context.tenant_id.to_uuid();

    let mut store = state.control_store.lock().await;
    let detached = store
        .detach_gpu_passthrough(tenant_id, container_id)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "detached": detached })))
}

async fn attach_stack_gpu_passthrough(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
    Json(body): Json<AttachGpuPassthroughRequest>,
) -> Result<Json<Value>, ContainerError> {
    let context = website_authorization_context(&state, &headers)
        .await
        .map_err(ContainerError::from)?;
    require_website_permission(&context, Permission::SiteUpdate, None)
        .map_err(ContainerError::from)?;
    let stack_id = parse_uuid(&id_str, "stack id")?;
    let tenant_id = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();

    let mut store = state.control_store.lock().await;
    store
        .get_compose_stack_for_tenant(stack_id, tenant_id)
        .map_err(map_store_error)?
        .ok_or_else(|| {
            json_error(
                StatusCode::NOT_FOUND,
                "not_found",
                "Compose stack not found",
            )
        })?;
    let allocation = store
        .attach_gpu_passthrough(
            tenant_id,
            stack_id,
            "compose_stack",
            body.gpu_indices,
            body.vram_limit_mb,
            &now,
        )
        .map_err(map_store_error)?;
    Ok(Json(json!({ "allocation": allocation })))
}

async fn detach_stack_gpu_passthrough(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<Json<Value>, ContainerError> {
    let context = website_authorization_context(&state, &headers)
        .await
        .map_err(ContainerError::from)?;
    require_website_permission(&context, Permission::SiteUpdate, None)
        .map_err(ContainerError::from)?;
    let stack_id = parse_uuid(&id_str, "stack id")?;
    let tenant_id = context.tenant_id.to_uuid();

    let mut store = state.control_store.lock().await;
    let detached = store
        .detach_gpu_passthrough(tenant_id, stack_id)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "detached": detached })))
}

// ---------------------------------------------------------------------------
// CTR-12: HTTP-Proxy-Triggered Idle Container Sleep/Wake
// ---------------------------------------------------------------------------

async fn list_sleep_policies(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ContainerError> {
    let context = website_authorization_context(&state, &headers)
        .await
        .map_err(ContainerError::from)?;
    require_website_permission(&context, Permission::SiteRead, None)
        .map_err(ContainerError::from)?;
    let tenant_id = context.tenant_id.to_uuid();

    let store = state.control_store.lock().await;
    let policies = store
        .list_container_sleep_policies(tenant_id)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "policies": policies })))
}

async fn get_container_sleep_policy(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<Json<Value>, ContainerError> {
    let context = website_authorization_context(&state, &headers)
        .await
        .map_err(ContainerError::from)?;
    require_website_permission(&context, Permission::SiteRead, None)
        .map_err(ContainerError::from)?;
    let container_id = parse_uuid(&id_str, "container id")?;
    let tenant_id = context.tenant_id.to_uuid();

    let store = state.control_store.lock().await;
    store
        .get_container_for_tenant(container_id, tenant_id)
        .map_err(map_store_error)?;
    let policy = store
        .get_container_sleep_policy(tenant_id, container_id)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "policy": policy })))
}

async fn upsert_container_sleep_policy(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
    Json(body): Json<ContainerSleepPolicySpec>,
) -> Result<Json<Value>, ContainerError> {
    let context = website_authorization_context(&state, &headers)
        .await
        .map_err(ContainerError::from)?;
    require_website_permission(&context, Permission::SiteUpdate, None)
        .map_err(ContainerError::from)?;
    let container_id = parse_uuid(&id_str, "container id")?;
    let tenant_id = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();

    let mut store = state.control_store.lock().await;
    store
        .get_container_for_tenant(container_id, tenant_id)
        .map_err(map_store_error)?;
    let policy = store
        .upsert_container_sleep_policy(tenant_id, container_id, body, &now)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "policy": policy })))
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct SleepCheckRequest {
    #[serde(default)]
    inactive_secs: Option<u64>,
}

async fn check_container_sleep(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
    body: Option<Json<SleepCheckRequest>>,
) -> Result<Json<Value>, ContainerError> {
    let context = website_authorization_context(&state, &headers)
        .await
        .map_err(ContainerError::from)?;
    require_website_permission(&context, Permission::SiteUpdate, None)
        .map_err(ContainerError::from)?;
    let container_id = parse_uuid(&id_str, "container id")?;
    let tenant_id = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let inactive_secs = body.and_then(|b| b.0.inactive_secs);

    let mut store = state.control_store.lock().await;
    let outcome = store
        .check_container_inactivity(tenant_id, container_id, inactive_secs, &now)
        .map_err(map_store_error)?;
    Ok(Json(json!(outcome)))
}

async fn wake_container(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<Json<Value>, ContainerError> {
    let context = website_authorization_context(&state, &headers)
        .await
        .map_err(ContainerError::from)?;
    require_website_permission(&context, Permission::SiteUpdate, None)
        .map_err(ContainerError::from)?;
    let container_id = parse_uuid(&id_str, "container id")?;
    let tenant_id = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();

    let mut store = state.control_store.lock().await;
    let outcome = store
        .wake_container(tenant_id, container_id, &now)
        .map_err(map_store_error)?;
    Ok(Json(json!(outcome)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app;
    use axum::{
        body::Body,
        http::{header, Request, StatusCode},
    };
    use fusionpanel_control_store::ControlStore;
    use http_body_util::BodyExt;
    use identity::{Role, RoleBinding, Scope, Session, SqliteIdentityStore, TenantId, User};
    use std::sync::Arc;
    use tokio::sync::Mutex;
    use tower::ServiceExt;

    fn test_state() -> AppState {
        let identity_store = SqliteIdentityStore::in_memory().unwrap();
        let control_store = ControlStore::new_in_memory().unwrap();
        let jobs_store = crate::jobs_backend::ApiJobs::in_memory().unwrap();
        let alerts_store = observability::alert_store::AlertStore::in_memory(None).unwrap();
        AppState {
            billing_backend: crate::billing_backend::BillingBackend::Sqlite,
            admin_token: Arc::new("test-admin-token".to_string()),
            identity_store: Arc::new(Mutex::new(identity_store)),
            control_store: Arc::new(Mutex::new(control_store)),
            jobs_store: Arc::new(Mutex::new(jobs_store)),
            metrics_store: crate::metrics::shared_store(),
            alerts_store: Arc::new(Mutex::new(alerts_store)),
            frontend_dir: None,
        }
    }

    async fn create_session(state: &AppState, tenant_id: Uuid, role: Role) -> String {
        let user = User::new(
            format!("adv-test-{}", Uuid::new_v4()),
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

    async fn call_json(
        router: &Router,
        method: &str,
        uri: &str,
        session: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut builder = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::COOKIE, format!("SESSION_ID={session}"))
            .header("Idempotency-Key", format!("idem-{}", Uuid::new_v4()));
        let req_body = if let Some(b) = body {
            builder = builder.header(header::CONTENT_TYPE, "application/json");
            Body::from(b.to_string())
        } else {
            Body::empty()
        };
        let resp = router
            .clone()
            .oneshot(builder.body(req_body).unwrap())
            .await
            .unwrap();
        let status = resp.status();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        let parsed = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    #[tokio::test]
    async fn e2e_compose_stack_lifecycle_and_unsafe_yaml_rejection() {
        let state = test_state();
        let tenant = Uuid::new_v4();
        let admin = create_session(&state, tenant, Role::tenant_admin()).await;
        let router = app(state);

        // 1. Reject privileged: true
        let (s, _) = call_json(
            &router,
            "POST",
            "/v1/containers/compose/stacks",
            &admin,
            Some(json!({
                "name": "bad-priv",
                "compose_yaml": "services:\n  app:\n    image: nginx:1.27\n    privileged: true\n"
            })),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);

        // 2. Reject host '/' bind mount
        let (s, _) = call_json(
            &router,
            "POST",
            "/v1/containers/compose/stacks",
            &admin,
            Some(json!({
                "name": "bad-mount",
                "compose_yaml": "services:\n  app:\n    image: nginx:1.27\n    volumes:\n      - /:/host\n"
            })),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);

        // 3. Reject network_mode: host unless explicitly allowed
        let (s, _) = call_json(
            &router,
            "POST",
            "/v1/containers/compose/stacks",
            &admin,
            Some(json!({
                "name": "bad-net",
                "compose_yaml": "services:\n  app:\n    image: nginx:1.27\n    network_mode: host\n"
            })),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);

        // 4. Store a definition without claiming a runtime deployment
        let valid_yaml = "services:\n  web:\n    image: nginx:1.27\n    ports:\n      - \"8080:80\"\n    volumes:\n      - web_data:/usr/share/nginx/html\n  db:\n    image: postgres:16\n    volumes:\n      - pg_data:/var/lib/postgresql/data\nvolumes:\n  web_data:\n  pg_data:\n";
        let (s, created) = call_json(
            &router,
            "POST",
            "/v1/containers/compose/stacks",
            &admin,
            Some(json!({
                "name": "blog_stack",
                "compose_yaml": valid_yaml
            })),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        let stack_id = created["stack"]["id"].as_str().unwrap().to_string();
        assert_eq!(created["stack"]["isolated_network"], "fp-net-blog-stack");
        assert_eq!(created["stack"]["services"].as_array().unwrap().len(), 2);
        assert_eq!(created["stack"]["state"], "created");

        let (s, deployed) = call_json(
            &router,
            "POST",
            &format!("/v1/containers/compose/stacks/{stack_id}/deploy"),
            &admin,
            None,
        )
        .await;
        assert_eq!(s, StatusCode::NOT_IMPLEMENTED);
        assert_eq!(deployed["error"]["code"], "compose_runtime_unavailable");

        let (s, stopped) = call_json(
            &router,
            "POST",
            &format!("/v1/containers/compose/stacks/{stack_id}/stop"),
            &admin,
            None,
        )
        .await;
        assert_eq!(s, StatusCode::NOT_IMPLEMENTED);
        assert_eq!(stopped["error"]["code"], "compose_runtime_unavailable");
        let (s, unchanged) = call_json(
            &router,
            "GET",
            &format!("/v1/containers/compose/stacks/{stack_id}"),
            &admin,
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(unchanged["stack"]["state"], "created");

        let (s, _) = call_json(
            &router,
            "DELETE",
            &format!("/v1/containers/compose/stacks/{stack_id}"),
            &admin,
            None,
        )
        .await;
        assert_eq!(s, StatusCode::NO_CONTENT);
    }

    #[tokio::test]
    async fn e2e_gpu_passthrough_and_vram_limit_enforcement() {
        let state = test_state();
        let tenant = Uuid::new_v4();
        let admin = create_session(&state, tenant, Role::tenant_admin()).await;
        let router = app(state);

        // Register GPU 0 with 16384 MB VRAM
        let (s, gpu_res) = call_json(
            &router,
            "POST",
            "/v1/containers/gpus",
            &admin,
            Some(json!({
                "device_index": 0,
                "vendor": "nvidia",
                "model": "NVIDIA A10G",
                "vram_mb": 16384,
                "vram_used_mb": 0,
                "driver_version": "550.54.14",
                "healthy": true
            })),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        assert_eq!(gpu_res["gpu"]["vram_mb"], 16384);

        // Create two containers via POST /v1/containers
        let image = format!("ghcr.io/fusionpanel/ml:1.0@sha256:{}", "c".repeat(64));
        let (s, c1_res) = call_json(
            &router,
            "POST",
            "/v1/containers",
            &admin,
            Some(json!({ "name": "ml-worker-1", "image": image })),
        )
        .await;
        assert_eq!(s, StatusCode::ACCEPTED);
        let c1_id = c1_res["container"]["id"].as_str().unwrap().to_string();

        let (s, c2_res) = call_json(
            &router,
            "POST",
            "/v1/containers",
            &admin,
            Some(json!({ "name": "ml-worker-2", "image": image })),
        )
        .await;
        assert_eq!(s, StatusCode::ACCEPTED);
        let c2_id = c2_res["container"]["id"].as_str().unwrap().to_string();

        // Attach 12288 MB to c1 -> OK
        let (s, alloc1) = call_json(
            &router,
            "POST",
            &format!("/v1/containers/{c1_id}/gpu-passthrough"),
            &admin,
            Some(json!({ "gpu_indices": [0], "vram_limit_mb": 12288 })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(alloc1["allocation"]["vram_limit_mb"], 12288);

        // Attach 8192 MB to c2 -> 409 Conflict (only 4096 MB free)
        let (s, _) = call_json(
            &router,
            "POST",
            &format!("/v1/containers/{c2_id}/gpu-passthrough"),
            &admin,
            Some(json!({ "gpu_indices": [0], "vram_limit_mb": 8192 })),
        )
        .await;
        assert_eq!(s, StatusCode::CONFLICT);

        // Verify VRAM reporting reflects 12288 used / 4096 free
        let (s, inv) = call_json(&router, "GET", "/v1/containers/gpus", &admin, None).await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(inv["summary"]["used_vram_mb"], 12288);
        assert_eq!(inv["summary"]["free_vram_mb"], 4096);
    }

    #[tokio::test]
    async fn e2e_idle_sleep_and_http_wake() {
        let state = test_state();
        let tenant = Uuid::new_v4();
        let admin = create_session(&state, tenant, Role::tenant_admin()).await;
        let router = app(state);

        let image = format!("ghcr.io/fusionpanel/web:1.0@sha256:{}", "d".repeat(64));
        let (s, c_res) = call_json(
            &router,
            "POST",
            "/v1/containers",
            &admin,
            Some(json!({ "name": "idle-app", "image": image })),
        )
        .await;
        assert_eq!(s, StatusCode::ACCEPTED);
        let cid = c_res["container"]["id"].as_str().unwrap().to_string();

        // Configure sleep policy
        let (s, pol) = call_json(
            &router,
            "PUT",
            &format!("/v1/containers/{cid}/sleep-policy"),
            &admin,
            Some(json!({
                "idle_timeout_secs": 120,
                "wake_timeout_ms": 500,
                "enabled": true
            })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(pol["policy"]["sleep_state"], "running");

        // Trigger inactivity check above timeout -> sleeping
        let (s, chk) = call_json(
            &router,
            "POST",
            &format!("/v1/containers/{cid}/sleep-check"),
            &admin,
            Some(json!({ "inactive_secs": 180 })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(chk["slept"], true);
        assert_eq!(chk["state"], "sleeping");

        // Sub-second HTTP wake
        let (s, wake) = call_json(
            &router,
            "POST",
            &format!("/v1/containers/{cid}/wake"),
            &admin,
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(wake["previous_state"], "sleeping");
        assert_eq!(wake["state"], "running");
        assert!(wake["woke_in_ms"].as_u64().unwrap() < 1000);
    }
}

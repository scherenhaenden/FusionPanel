#![forbid(unsafe_code)]
//! Authenticated, node-targeted execution of inventory-managed build operations.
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
use fusionpanel_agent_protocol::{BuildHostAction, BuildHostPayload, Operation, Request};
use fusionpanel_control_store::{OwnershipMode, StoreError};
use fusionpanel_jobs::{Job, JobState};
use identity::Permission;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/cicd/targets/{id}/execute", post(execute))
        .route("/v1/cicd/targets/{id}/executions/{job_id}", get(status))
}
fn error(code: &'static str, message: &'static str) -> ErrorResponse {
    ErrorResponse {
        error: ErrorDetail { code, message },
    }
}
fn id(s: &str) -> Result<Uuid, ErrorResponse> {
    Uuid::parse_str(s)
        .ok()
        .filter(|v| !v.is_nil())
        .ok_or_else(|| error("bad_request", "Invalid identifier"))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Execute {
    node_id: Uuid,
    action: BuildHostAction,
}
async fn execute(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(raw): Path<String>,
    Json(body): Json<Execute>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteDeploy, None)?;
    let tenant = context.tenant_id.to_uuid();
    let project = id(&raw)?;
    if matches!(
        body.action,
        BuildHostAction::BuildPreview { .. } | BuildHostAction::PreviewDown { .. }
    ) {
        return Err(error(
            "bad_request",
            "Preview operations are managed through signed webhooks",
        ));
    }
    let mut payload = BuildHostPayload {
        tenant_id: tenant,
        project_id: project,
        node_id: body.node_id,
        build_system: None,
        traceparent: None,
        action: body.action,
    };
    payload
        .validate()
        .map_err(|_| error("bad_request", "Invalid build operation"))?;
    let key = headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .filter(|s| !s.trim().is_empty() && s.len() <= 255)
        .ok_or_else(|| error("bad_request", "Idempotency key required"))?;
    {
        let store = state.control_store.lock().await;
        let target = store
            .get_cicd_git_target(tenant, project)
            .map_err(|_| node_jobs::internal_error())?
            .ok_or_else(|| error("not_found", "Git target not found"))?;
        payload.build_system = Some(target.build_system);
        if store
            .get_node_tenant(payload.node_id)
            .map_err(|_| node_jobs::internal_error())?
            != Some(Some(tenant))
        {
            return Err(error("not_found", "Node not found"));
        }
        if !store
            .list_nodes()
            .map_err(|_| node_jobs::internal_error())?
            .iter()
            .any(|n| n.node_id == payload.node_id && n.eligible && !n.revoked)
        {
            return Err(error("conflict", "Node is not eligible"));
        }
    }
    let fingerprint = json!({"operation":"build.host","payload":payload});
    let request = Request {
        version: 1,
        request_id: Uuid::new_v4(),
        operation: Operation::BuildHost(payload.clone()),
    };
    let encoded = serde_json::to_value(request).map_err(|_| node_jobs::internal_error())?;
    let key = hex::encode(Sha256::digest(format!("{tenant}:{key}").as_bytes()));
    let (job, created) = state
        .jobs_store
        .lock()
        .await
        .create_targeted_idempotent(
            "agent_operation",
            &encoded,
            &key,
            &fingerprint,
            &payload.node_id.to_string(),
        )
        .map_err(node_jobs::map_job_error)?;
    Ok((
        if created {
            StatusCode::ACCEPTED
        } else {
            StatusCode::OK
        },
        Json(json!({"job_id":job,"execution_mode":"host"})),
    ))
}
fn job_payload(job: &Job) -> Option<BuildHostPayload> {
    if job.kind != "agent_operation" {
        return None;
    }
    let req: Request = serde_json::from_value(job.payload.clone()).ok()?;
    req.validate().ok()?;
    match req.operation {
        Operation::BuildHost(p) => Some(p),
        _ => None,
    }
}
async fn status(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((raw, job_id)): Path<(String, String)>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let tenant = context.tenant_id.to_uuid();
    let project = id(&raw)?;
    let job_uuid = id(&job_id)?;
    let job = state
        .jobs_store
        .lock()
        .await
        .get(&job_id)
        .map_err(node_jobs::map_job_error)?;
    let payload = job_payload(&job)
        .filter(|p| p.tenant_id == tenant && p.project_id == project)
        .ok_or_else(|| error("not_found", "Execution not found"))?;
    let store = state.control_store.lock().await;
    let result = match store.get_tenant_resource(tenant, job_uuid) {
        Ok(r) => r.desired_state.get("result").cloned(),
        Err(StoreError::NotFound(_)) => None,
        Err(_) => return Err(node_jobs::internal_error()),
    };
    Ok(Json(
        json!({"job_id":job.id,"state":job.state,"action":payload.action,"result":result}),
    ))
}

/// Store the verified node's result so tenant-facing status survives restarts.
/// Completion retries are idempotent.
pub(super) async fn record_completion(
    state: &AppState,
    job: &Job,
    result: Option<&Value>,
) -> Result<(), ErrorResponse> {
    let Some(payload) = job_payload(job) else {
        return Ok(());
    };
    if job.state != JobState::Succeeded {
        return Ok(());
    }
    let result = result.ok_or_else(|| error("bad_request", "Missing host result"))?;
    if serde_json::to_vec(result).map_or(true, |v| v.len() > 16384) {
        return Err(error("bad_request", "Host result too large"));
    }
    if matches!(
        payload.action,
        BuildHostAction::Build { .. } | BuildHostAction::BuildPreview { .. }
    ) {
        let valid = result
            .get("image_id")
            .and_then(Value::as_str)
            .is_some_and(|s| {
                s.starts_with("sha256:")
                    && s.len() == 71
                    && s[7..].bytes().all(|b| b.is_ascii_hexdigit())
            });
        if !valid {
            return Err(error("bad_request", "Invalid build result"));
        }
    }
    if matches!(payload.action, BuildHostAction::BuildPreview { .. })
        && result["preview_running"] != true
    {
        return Err(error("bad_request", "Preview is not running"));
    }
    if matches!(payload.action, BuildHostAction::PreviewDown { .. })
        && result["preview_removed"] != true
    {
        return Err(error("bad_request", "Preview removal not confirmed"));
    }
    let resource = id(&job.id)?;
    let mut store = state.control_store.lock().await;
    let value = json!({"kind":"host_execution","project_id":payload.project_id,"result":result});
    match store.get_tenant_resource(payload.tenant_id, resource) {
        Ok(existing) if existing.desired_state == value => Ok(()),
        Ok(_) => Err(error("conflict", "Execution result differs")),
        Err(StoreError::NotFound(_)) => store
            .create_resource(
                payload.tenant_id,
                resource,
                OwnershipMode::PlatformManaged,
                value,
            )
            .map_err(|_| node_jobs::internal_error()),
        Err(_) => Err(node_jobs::internal_error()),
    }
}

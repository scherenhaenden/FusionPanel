#![forbid(unsafe_code)]
use crate::{node_jobs, AppState, ErrorResponse};
use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::post,
    Json, Router,
};
use fusionpanel_agent_protocol::host_v3::{HostServiceRequest, ServiceOperation};
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ApplyRequest {
    operation: ServiceOperation,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new().route("/v1/host/nodes/{node_id}/services/apply", post(apply))
}

async fn apply(
    State(state): State<AppState>,
    Path(node_id): Path<Uuid>,
    headers: HeaderMap,
    Json(body): Json<ApplyRequest>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    node_jobs::require_global_observability_admin(&state, &headers).await?;
    let key = headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .filter(|s| !s.trim().is_empty() && s.len() <= 255)
        .ok_or_else(node_jobs::bad_request)?;
    let request = HostServiceRequest {
        version: 3,
        request_id: Uuid::new_v4(),
        node_id,
        operation: body.operation,
    };
    request.validate().map_err(|_| node_jobs::bad_request())?;
    {
        let store = state.control_store.lock().await;
        let nodes = store
            .list_nodes()
            .map_err(|_| node_jobs::internal_error())?;
        if !nodes
            .iter()
            .any(|n| n.node_id == node_id && !n.revoked && n.eligible)
        {
            return Err(node_jobs::bad_request());
        }
    }
    let fingerprint = json!({"node_id": node_id, "operation": &request.operation, "version": 3});
    let payload = serde_json::to_value(request).map_err(|_| node_jobs::internal_error())?;
    let (job_id, created) = state
        .jobs_store
        .lock()
        .await
        .create_targeted_idempotent(
            "agent_operation",
            &payload,
            key,
            &fingerprint,
            &node_id.to_string(),
        )
        .map_err(node_jobs::map_job_error)?;
    Ok((
        if created {
            StatusCode::ACCEPTED
        } else {
            StatusCode::OK
        },
        Json(json!({"job_id": job_id, "created": created})),
    ))
}

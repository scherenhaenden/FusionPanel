#![forbid(unsafe_code)]

use crate::{node_jobs, AppState, ErrorResponse};
use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::post,
    Json, Router,
};
use fusionpanel_agent_protocol::host_v2::{
    HostOperation, HostRequest, HostSecuritySpec, SecurityRequest,
};
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ApplySecurityRequest {
    config: HostSecuritySpec,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new().route(
        "/v1/host/nodes/{node_id}/security/apply",
        post(apply_security),
    )
}

fn valid_origin(origin: &str) -> bool {
    let Some(host) = origin.strip_prefix("https://") else {
        return false;
    };
    host.len() <= 253
        && host.contains('.')
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

fn validate_config(config: &HostSecuritySpec) -> Result<(), ErrorResponse> {
    let valid = match config {
        HostSecuritySpec::ModSecurity { .. } => true,
        HostSecuritySpec::Fail2ban {
            max_retry,
            ban_seconds,
        } => (1..=100).contains(max_retry) && (60..=604800).contains(ban_seconds),
        HostSecuritySpec::SitesSlice {
            memory_max_mib,
            cpu_weight,
        } => (64..=1_048_576).contains(memory_max_mib) && (1..=10000).contains(cpu_weight),
        HostSecuritySpec::AppArmorSite { site_id } => !site_id.is_nil(),
        HostSecuritySpec::ContentSecurityPolicy { image_origins } => {
            image_origins.len() <= 32 && image_origins.iter().all(|o| valid_origin(o))
        }
    };
    if valid {
        Ok(())
    } else {
        Err(node_jobs::bad_request())
    }
}

async fn apply_security(
    State(state): State<AppState>,
    Path(node_id): Path<Uuid>,
    headers: HeaderMap,
    Json(body): Json<ApplySecurityRequest>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    node_jobs::require_global_observability_admin(&state, &headers).await?;
    if node_id.is_nil() {
        return Err(node_jobs::bad_request());
    }
    validate_config(&body.config)?;
    let key = headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .filter(|s| !s.trim().is_empty() && s.len() <= 255)
        .ok_or_else(node_jobs::bad_request)?;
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
    let request = HostRequest {
        version: 2,
        request_id: Uuid::new_v4(),
        operation: HostOperation::Security(SecurityRequest {
            node_id,
            config: body.config,
        }),
    };
    request.validate().map_err(|_| node_jobs::bad_request())?;
    let fingerprint = json!({"operation": "host.security.apply", "node_id": node_id,
        "config": match &request.operation {
            HostOperation::Security(s) => &s.config,
            _ => return Err(node_jobs::internal_error()),
        }
    });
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

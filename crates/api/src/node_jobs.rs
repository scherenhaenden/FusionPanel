#![forbid(unsafe_code)]

use axum::{
    body::Bytes,
    extract::{Path, State},
    http::{header::AUTHORIZATION, HeaderMap, StatusCode},
    routing::{get, post},
    Json, Router,
};
use chrono::Utc;
use fusionpanel_agent_protocol::{Operation, Request};
use fusionpanel_domain::NodeId;
use fusionpanel_jobs::{Job, JobState};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use uuid::Uuid;

use super::{validate_session_id, AppState, ErrorDetail, ErrorResponse};

const NODE_ONLINE_WINDOW_SECONDS: i64 = 90;

fn default_node_scope() -> String {
    "general".to_string()
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RegisterNodeRequest {
    name: String,
    #[serde(default = "default_node_scope")]
    scope: String,
    #[serde(default)]
    tenant_id: Option<Uuid>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AssignNodeTenantRequest {
    tenant_id: Uuid,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SetNodeEligibilityRequest {
    eligible: bool,
    #[serde(default)]
    scope: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
struct RegisterNodeResponse {
    node_id: String,
    token: String,
}

#[derive(Debug, Serialize)]
struct NodeView {
    node_id: String,
    name: String,
    state: &'static str,
    revoked: bool,
    eligible: bool,
    scope: String,
    created_at: String,
    last_heartbeat: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct EnqueueJobRequest {
    operation: String,
    payload: Value,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ClaimRequest {
    node_id: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AppendLogRequest {
    node_id: String,
    stream: String,
    text: String,
    #[serde(default)]
    claim_epoch: Option<u64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CompleteJobRequest {
    node_id: String,
    state: JobState,
    #[serde(default)]
    error_text: Option<String>,
    #[serde(default)]
    result: Option<Value>,
    #[serde(default)]
    claim_epoch: Option<u64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ReconcileJobRequest {
    reconciled: bool,
    #[serde(default)]
    retry: bool,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/nodes", get(list_nodes))
        .route("/v1/nodes/register", post(register_node))
        .route("/v1/nodes/{id}/heartbeat", post(heartbeat_node))
        .route(
            "/v1/nodes/{id}/signed-heartbeat",
            post(signed_heartbeat_node),
        )
        .route("/v1/nodes/{id}/tenant", post(assign_node_tenant))
        .route("/v1/nodes/{id}/revoke", post(revoke_node))
        .route("/v1/nodes/{id}/eligibility", post(set_node_eligibility))
        .route("/v1/nodes/{id}/tenant", post(assign_node_tenant))
        .route("/v1/jobs", get(list_jobs).post(enqueue_job))
        .route("/v1/jobs/claim", post(claim_job))
        .route("/v1/jobs/{id}", get(get_job))
        .route("/v1/jobs/{id}/logs", get(get_job_logs).post(append_job_log))
        .route("/v1/jobs/{id}/complete", post(complete_job))
        .route("/v1/jobs/{id}/reconcile", post(reconcile_job))
}

async fn register_node(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<RegisterNodeRequest>,
) -> Result<(StatusCode, Json<RegisterNodeResponse>), ErrorResponse> {
    if !authorized_admin(&state, &headers) {
        return Err(unauthorized());
    }
    let name = request.name.trim();
    if name.is_empty() || name.len() > 128 || name.chars().any(char::is_control) {
        return Err(bad_request());
    }

    let scope = request.scope.trim();
    if scope.is_empty()
        || scope.len() > 32
        || !scope
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(bad_request());
    }
    if let Some(tenant) = request.tenant_id {
        let exists = state
            .control_store
            .lock()
            .await
            .node_tenant_exists(tenant)
            .map_err(|_| internal_error())?;
        if !exists {
            return Err(bad_request());
        }
    }
    let proposed_node_id = NodeId::new().to_string();
    let proposed_id = Uuid::parse_str(&proposed_node_id).map_err(|_| internal_error())?;
    // Two UUIDs provide a high-entropy bearer token without requiring a token
    // to be stored in plaintext in SQLite.
    let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let token_hash = hash_token(&token);
    let now = Utc::now().to_rfc3339();
    let node_id = state
        .control_store
        .lock()
        .await
        .register_node_for_tenant(
            proposed_id,
            name,
            &token_hash,
            scope,
            &now,
            request.tenant_id,
        )
        .map_err(|err| match err {
            fusionpanel_control_store::StoreError::WebsiteConflict => ErrorResponse {
                error: ErrorDetail {
                    code: "conflict",
                    message: "Node credential is revoked and cannot be re-enrolled",
                },
            },
            _ => internal_error(),
        })?;

    Ok((
        StatusCode::CREATED,
        Json(RegisterNodeResponse {
            node_id: node_id.to_string(),
            token,
        }),
    ))
}

async fn heartbeat_node(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<StatusCode, ErrorResponse> {
    let node_id = parse_uuid(&id)?;
    let token = bearer_token(&headers).ok_or_else(unauthorized)?;
    authenticate_node(&state, node_id, token).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Signed heartbeats use the node token as an HMAC key. The token must also
/// match the current non-revoked credential. Other routes retain their existing
/// bearer authentication contract.
async fn signed_heartbeat_node(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<StatusCode, ErrorResponse> {
    if !body.is_empty() {
        return Err(bad_request());
    }
    let node_id = parse_uuid(&id)?;
    let token = bearer_token(&headers).ok_or_else(unauthorized)?;
    let header = |name| headers.get(name).and_then(|value| value.to_str().ok());
    let timestamp_text = header("x-node-timestamp").ok_or_else(unauthorized)?;
    let timestamp: i64 = timestamp_text.parse().map_err(|_| unauthorized())?;
    let nonce_text = header("x-node-nonce").ok_or_else(unauthorized)?;
    let nonce = Uuid::parse_str(nonce_text).map_err(|_| unauthorized())?;
    let signature = header("x-node-signature").ok_or_else(unauthorized)?;
    let now = Utc::now();
    if timestamp.to_string() != timestamp_text
        || nonce.to_string() != nonce_text
        || nonce.get_version_num() != 4
        || now.timestamp().abs_diff(timestamp) > 60
    {
        return Err(unauthorized());
    }
    let presented = hash_token(token);
    let mut store = state.control_store.lock().await;
    let stored = store
        .node_token_hash(node_id)
        .map_err(|_| internal_error())?
        .ok_or_else(unauthorized)?;
    if !bool::from(presented.as_bytes().ct_eq(stored.as_bytes()))
        || !fusionpanel_agent_protocol::node_auth::verify_heartbeat(
            token, node_id, timestamp, nonce, signature,
        )
    {
        return Err(unauthorized());
    }
    let accepted = store
        .accept_signed_heartbeat(
            node_id,
            &presented,
            nonce,
            now.timestamp(),
            &now.to_rfc3339(),
        )
        .map_err(|_| internal_error())?;
    if !accepted {
        return Err(unauthorized());
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn list_nodes(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let tenant = if authorized_admin(&state, &headers) {
        None
    } else {
        let context = super::websites::website_authorization_context(&state, &headers).await?;
        super::websites::require_website_permission(
            &context,
            identity::Permission::TenantRead,
            None,
        )?;
        Some(context.tenant_id.to_uuid())
    };
    let now = Utc::now();
    let store = state.control_store.lock().await;
    let visible = match tenant {
        Some(tenant) => store.list_nodes_for_tenant(tenant),
        None => store.list_nodes(),
    }
    .map_err(|_| internal_error())?;
    let nodes = visible
        .into_iter()
        .map(|node| {
            let last_heartbeat = chrono::DateTime::parse_from_rfc3339(&node.last_heartbeat)
                .map(|time| time.with_timezone(&Utc));
            let online = last_heartbeat
                .map(|time| {
                    let age = (now - time).num_seconds();
                    (0..=NODE_ONLINE_WINDOW_SECONDS).contains(&age)
                })
                .unwrap_or(false);
            NodeView {
                node_id: node.node_id.to_string(),
                name: node.name,
                state: if node.revoked {
                    "revoked"
                } else if online {
                    "online"
                } else {
                    "offline"
                },
                revoked: node.revoked,
                eligible: node.eligible,
                scope: node.scope,
                created_at: node.created_at,
                last_heartbeat: node.last_heartbeat,
            }
        })
        .collect::<Vec<_>>();
    Ok(Json(json!({ "nodes": nodes })))
}

async fn assign_node_tenant(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(body): Json<AssignNodeTenantRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    if !authorized_admin(&state, &headers) {
        return Err(unauthorized());
    }
    let node = parse_uuid(&id)?;
    if body.tenant_id.is_nil() {
        return Err(bad_request());
    }
    let store = state.control_store.lock().await;
    if !store
        .tenant_exists(body.tenant_id)
        .map_err(|_| internal_error())?
    {
        return Err(ErrorResponse {
            error: ErrorDetail {
                code: "not_found",
                message: "Tenant not found",
            },
        });
    }
    if !store
        .assign_unowned_node_tenant(node, body.tenant_id)
        .map_err(|_| internal_error())?
    {
        return Err(ErrorResponse {
            error: ErrorDetail {
                code: "conflict",
                message: "Node is unavailable or already assigned",
            },
        });
    }
    Ok(Json(json!({"node_id": node, "tenant_id": body.tenant_id})))
}

async fn revoke_node(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let node_id = parse_uuid(&id)?;
    authorize_node_update(&state, &headers, node_id).await?;
    let revoked = state
        .control_store
        .lock()
        .await
        .revoke_node(node_id, &Utc::now().to_rfc3339())
        .map_err(|_| internal_error())?;
    if !revoked {
        return Err(ErrorResponse {
            error: ErrorDetail {
                code: "not_found",
                message: "Node not found",
            },
        });
    }
    Ok(Json(
        json!({ "node_id": node_id.to_string(), "revoked": true }),
    ))
}

async fn set_node_eligibility(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(body): Json<SetNodeEligibilityRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let node_id = parse_uuid(&id)?;
    authorize_node_update(&state, &headers, node_id).await?;
    let updated = state
        .control_store
        .lock()
        .await
        .set_node_eligibility(node_id, body.eligible, body.scope.as_deref())
        .map_err(|_| internal_error())?;
    if !updated {
        return Err(ErrorResponse {
            error: ErrorDetail {
                code: "not_found",
                message: "Node not found",
            },
        });
    }
    Ok(Json(json!({
        "node_id": node_id.to_string(),
        "eligible": body.eligible,
        "scope": body.scope,
    })))
}

async fn enqueue_job(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<EnqueueJobRequest>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    require_global_observability_admin(&state, &headers).await?;
    if body.operation == "build.host" {
        return Err(bad_request());
    }
    if matches!(
        body.operation.as_str(),
        "site.apply" | "site.delete" | "tls.apply" | "tls.delete"
    ) {
        return Err(ErrorResponse {
            error: ErrorDetail {
                code: "bad_request",
                message: "Use the Websites API for website operations",
            },
        });
    }
    if matches!(
        body.operation.as_str(),
        "database.apply" | "database.delete" | "database.user.create"
    ) {
        return Err(ErrorResponse {
            error: ErrorDetail {
                code: "bad_request",
                message: "Use the Databases API for database operations",
            },
        });
    }
    if matches!(body.operation.as_str(), "backup.create" | "backup.restore") {
        return Err(ErrorResponse {
            error: ErrorDetail {
                code: "bad_request",
                message: "Use the Backups API for backup operations",
            },
        });
    }
    if matches!(
        body.operation.as_str(),
        "dns.zone.apply" | "dns.zone.apply_bound" | "dns.zone.delete" | "dns.probe"
    ) {
        return Err(ErrorResponse {
            error: ErrorDetail {
                code: "bad_request",
                message: "Use the DNS API for DNS operations",
            },
        });
    }
    if matches!(
        body.operation.as_str(),
        "cron.apply" | "cron.delete" | "cron.run_now"
    ) {
        return Err(ErrorResponse {
            error: ErrorDetail {
                code: "bad_request",
                message: "Use the Cron API for cron operations",
            },
        });
    }
    if matches!(
        body.operation.as_str(),
        "compose.apply"
            | "container.apply"
            | "container.start"
            | "container.stop"
            | "container.restart"
            | "container.delete"
    ) {
        return Err(ErrorResponse {
            error: ErrorDetail {
                code: "bad_request",
                message: "Use the Containers API for container operations",
            },
        });
    }
    if matches!(
        body.operation.as_str(),
        "mail.domain.apply" | "mail.domain.delete" | "mail.dkim.apply"
    ) {
        return Err(ErrorResponse {
            error: ErrorDetail {
                code: "bad_request",
                message: "Use the Mail API for mail operations",
            },
        });
    }
    let key = headers
        .get("idempotency-key")
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.trim().is_empty() && value.len() <= 255)
        .ok_or_else(bad_request)?;

    let fingerprint = json!({
        "operation": body.operation,
        "payload": body.payload,
    });
    let operation: Operation =
        serde_json::from_value(fingerprint.clone()).map_err(|_| bad_request())?;
    let request = Request {
        version: 1,
        request_id: Uuid::new_v4(),
        operation,
    };
    request.validate().map_err(|_| bad_request())?;
    let payload = serde_json::to_value(request).map_err(|_| internal_error())?;
    let (id, created) = state
        .jobs_store
        .lock()
        .await
        .create_idempotent("agent_operation", &payload, key, &fingerprint)
        .map_err(map_job_error)?;
    let job = state
        .jobs_store
        .lock()
        .await
        .get(&id)
        .map_err(map_job_error)?;
    let status = if created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((status, Json(json!({ "job": job }))))
}

// Jobs without an explicit tenant are system-wide. Only system administrators
// may read those records. Tenant readers see their own scoped jobs.
async fn job_read_scope(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<Option<Uuid>, ErrorResponse> {
    if require_global_observability_admin(state, headers)
        .await
        .is_ok()
    {
        return Ok(None);
    }
    let context = super::websites::website_authorization_context(state, headers).await?;
    super::websites::require_website_permission(&context, identity::Permission::SiteRead, None)?;
    Ok(Some(context.tenant_id.to_uuid()))
}

fn job_visible_to(job: &Job, tenant: Option<Uuid>) -> bool {
    let Some(tenant) = tenant else {
        return true;
    };
    job.kind == "agent_operation"
        && job
            .payload
            .get("payload")
            .and_then(|v| v.get("tenant_id"))
            .and_then(Value::as_str)
            .and_then(|s| Uuid::parse_str(s).ok())
            .is_some_and(|id| !id.is_nil() && id == tenant)
}

fn job_not_found() -> ErrorResponse {
    ErrorResponse {
        error: ErrorDetail {
            code: "not_found",
            message: "Job not found",
        },
    }
}

async fn list_jobs(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let scope = job_read_scope(&state, &headers).await?;
    let jobs: Vec<Job> = state
        .jobs_store
        .lock()
        .await
        .list()
        .map_err(map_job_error)?
        .into_iter()
        .filter(|job| job_visible_to(job, scope))
        .map(sanitize_job_for_operator)
        .collect();
    Ok(Json(json!({ "jobs": jobs })))
}

async fn get_job(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let scope = job_read_scope(&state, &headers).await?;
    let job = state
        .jobs_store
        .lock()
        .await
        .get(&id)
        .map_err(map_job_error)?;
    if !job_visible_to(&job, scope) {
        return Err(job_not_found());
    }
    Ok(Json(json!({ "job": sanitize_job_for_operator(job) })))
}

pub(super) fn sanitize_job_for_operator(mut job: Job) -> Job {
    if let Some(payload_obj) = job
        .payload
        .get_mut("payload")
        .and_then(Value::as_object_mut)
    {
        if payload_obj.contains_key("password") {
            payload_obj.insert(
                "password".to_string(),
                Value::String("[REDACTED]".to_string()),
            );
        }
        if let Some(source) = payload_obj.get_mut("source").and_then(Value::as_object_mut) {
            if source.contains_key("private_key_pem") {
                source.insert(
                    "private_key_pem".to_string(),
                    Value::String("[REDACTED]".to_string()),
                );
            }
        }
        if let Some(dest) = payload_obj
            .get_mut("destination")
            .and_then(Value::as_object_mut)
        {
            if dest.contains_key("secret_key") {
                dest.insert(
                    "secret_key".to_string(),
                    Value::String("[REDACTED]".to_string()),
                );
            }
        }
        if let Some(mailboxes) = payload_obj
            .get_mut("mailboxes")
            .and_then(Value::as_array_mut)
        {
            for mailbox in mailboxes {
                if let Some(mb_obj) = mailbox.as_object_mut() {
                    if mb_obj.contains_key("password_hash") {
                        mb_obj.insert(
                            "password_hash".to_string(),
                            Value::String("[REDACTED]".to_string()),
                        );
                    }
                    if mb_obj.contains_key("password") {
                        mb_obj.insert(
                            "password".to_string(),
                            Value::String("[REDACTED]".to_string()),
                        );
                    }
                }
            }
        }
        if payload_obj.contains_key("private_key_pem") {
            payload_obj.insert(
                "private_key_pem".to_string(),
                Value::String("[REDACTED]".to_string()),
            );
        }
        if payload_obj.contains_key("new_secret") {
            payload_obj.insert(
                "new_secret".to_string(),
                Value::String("[REDACTED]".to_string()),
            );
        }
    }
    job
}

async fn get_job_logs(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let scope = job_read_scope(&state, &headers).await?;
    let store = state.jobs_store.lock().await;
    let job = store.get(&id).map_err(map_job_error)?;
    if !job_visible_to(&job, scope) {
        return Err(job_not_found());
    }
    let logs = store.list_logs(&id).map_err(map_job_error)?;
    Ok(Json(json!({ "logs": logs })))
}

async fn claim_job(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<ClaimRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let node_id = parse_uuid(&request.node_id)?;
    let token = bearer_token(&headers).ok_or_else(unauthorized)?;
    authenticate_node(&state, node_id, token).await?;
    let is_eligible = state
        .control_store
        .lock()
        .await
        .list_nodes()
        .map_err(|_| internal_error())?
        .into_iter()
        .find(|n| n.node_id == node_id)
        .map(|n| n.eligible && !n.revoked)
        .unwrap_or(false);
    if !is_eligible {
        return Ok(Json(json!({ "job": Value::Null })));
    }
    let job = state
        .jobs_store
        .lock()
        .await
        .claim(&node_id.to_string())
        .map_err(map_job_error)?;
    Ok(Json(json!({ "job": job })))
}

async fn append_job_log(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(request): Json<AppendLogRequest>,
) -> Result<StatusCode, ErrorResponse> {
    let node_id = parse_uuid(&request.node_id)?;
    let token = bearer_token(&headers).ok_or_else(unauthorized)?;
    authenticate_node(&state, node_id, token).await?;
    let text = redact_known_secrets(&request.text, &[token, state.admin_token.as_str()]);
    state
        .jobs_store
        .lock()
        .await
        .append_log_fenced(
            &id,
            &node_id.to_string(),
            request.claim_epoch,
            &request.stream,
            &text,
        )
        .map_err(map_job_error)?;
    Ok(StatusCode::CREATED)
}

async fn complete_job(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(request): Json<CompleteJobRequest>,
) -> Result<StatusCode, ErrorResponse> {
    let node_id = parse_uuid(&request.node_id)?;
    let token = bearer_token(&headers).ok_or_else(unauthorized)?;
    authenticate_node(&state, node_id, token).await?;
    if !matches!(
        request.state,
        JobState::Succeeded | JobState::Failed | JobState::Cancelled
    ) {
        return Err(bad_request());
    }
    let error_text = request
        .error_text
        .map(|text| redact_known_secrets(&text, &[token, state.admin_token.as_str()]));
    let node_id = node_id.to_string();
    {
        let mut jobs = state.jobs_store.lock().await;
        let current = jobs.get(&id).map_err(map_job_error)?;
        let is_same_terminal_retry = current.state == request.state
            && current.worker_id.as_deref() == Some(node_id.as_str())
            && matches!(
                current.state,
                JobState::Succeeded | JobState::Failed | JobState::Cancelled
            );
        if !is_same_terminal_retry {
            jobs.transition_for_worker_fenced(
                &id,
                &node_id,
                request.claim_epoch,
                request.state,
                error_text,
            )
            .map_err(map_job_error)?;
        }
    }
    let completed = state
        .jobs_store
        .lock()
        .await
        .get(&id)
        .map_err(map_job_error)?;
    super::build_runtime::record_completion(&state, &completed, request.result.as_ref()).await?;
    super::webhook_runtime::record_completion(&state, &completed, request.result.as_ref()).await?;
    super::websites::record_completion(&state, &completed).await?;
    super::databases::record_completion(&state, &completed).await?;
    super::backups::record_completion(&state, &completed).await?;
    super::dns::record_completion(&state, &completed).await?;
    super::cron::record_completion(&state, &completed).await?;
    super::containers::record_completion(&state, &completed).await?;
    super::containers_adv_ext::record_compose_completion(&state, &completed).await?;
    super::deployments::record_completion(&state, &completed, request.result.as_ref()).await?;
    super::mail::record_completion(&state, &completed, request.result.as_ref()).await?;
    super::wordpress::record_completion(&state, &completed, request.result.as_ref()).await?;
    super::migrations::record_completion(&state, &completed, request.result.as_ref()).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn reconcile_job(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(body): Json<ReconcileJobRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    require_global_observability_admin(&state, &headers).await?;
    let job = state
        .jobs_store
        .lock()
        .await
        .reconcile_and_retry(&id, body.reconciled, body.retry)
        .map_err(map_job_error)?;
    Ok(Json(json!({ "job": sanitize_job_for_operator(job) })))
}

async fn authorize_node_update(
    state: &AppState,
    headers: &HeaderMap,
    id: Uuid,
) -> Result<(), ErrorResponse> {
    if authorized_admin(state, headers) {
        return Ok(());
    }
    let context = super::websites::website_authorization_context(state, headers).await?;
    super::websites::require_website_permission(
        &context,
        identity::Permission::TenantUpdate,
        None,
    )?;
    let owner = state
        .control_store
        .lock()
        .await
        .get_node_tenant(id)
        .map_err(|_| internal_error())?;
    if owner != Some(Some(context.tenant_id.to_uuid())) {
        return Err(ErrorResponse {
            error: ErrorDetail {
                code: "not_found",
                message: "Node not found",
            },
        });
    }
    Ok(())
}

pub(super) async fn authenticate_node(
    state: &AppState,
    node_id: Uuid,
    token: &str,
) -> Result<(), ErrorResponse> {
    let presented = hash_token(token);
    let stored = state
        .control_store
        .lock()
        .await
        .node_token_hash(node_id)
        .map_err(|_| internal_error())?
        .ok_or_else(unauthorized)?;
    if bool::from(presented.as_bytes().ct_eq(stored.as_bytes())) {
        let touched = state
            .control_store
            .lock()
            .await
            .touch_node_authenticated(node_id, &presented, &Utc::now().to_rfc3339())
            .map_err(|_| internal_error())?;
        if !touched {
            return Err(unauthorized());
        }
        Ok(())
    } else {
        Err(unauthorized())
    }
}

pub(super) async fn authorized_operator(state: &AppState, headers: &HeaderMap) -> bool {
    if authorized_admin(state, headers) {
        return true;
    }
    let bearer_session = bearer_token(headers);
    let session_id = bearer_session
        .map(str::to_owned)
        .or_else(|| super::extract_session_from_cookies(headers));
    match session_id {
        Some(session_id) => validate_session_id(&state.identity_store, &session_id).await,
        None => false,
    }
}

// Node telemetry and observability records are global and have no tenant ownership.
// Limit access to principals with system-wide administrative authority.
pub(super) async fn require_global_observability_admin(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(), ErrorResponse> {
    if authorized_admin(state, headers) {
        return Ok(());
    }
    let context = super::websites::website_authorization_context(state, headers).await?;
    let scopes_allow = context.token_scopes.as_ref().is_none_or(|scopes| {
        scopes
            .iter()
            .any(|scope| scope == "*" || scope == "system:admin")
    });
    let authorized = context.user_id.is_some_and(|user_id| {
        identity::AccessControl::evaluate_principal(
            user_id,
            &context.role_bindings,
            identity::Permission::SystemAdmin,
            &identity::Scope::Global,
        )
        .is_ok()
    });
    if scopes_allow && authorized {
        Ok(())
    } else {
        Err(ErrorResponse {
            error: ErrorDetail {
                code: "forbidden",
                message: "Global access requires system administration permission",
            },
        })
    }
}

pub(super) fn authorized_admin(state: &AppState, headers: &HeaderMap) -> bool {
    let Some(token) = bearer_token(headers) else {
        return false;
    };
    token.len() == state.admin_token.len()
        && bool::from(token.as_bytes().ct_eq(state.admin_token.as_bytes()))
}

pub(super) fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(AUTHORIZATION)
        .and_then(|header| header.to_str().ok())
        .and_then(|header| header.strip_prefix("Bearer "))
        .filter(|token| !token.is_empty())
}

pub(super) fn hash_token(token: &str) -> String {
    format!("{:x}", Sha256::digest(token.as_bytes()))
}

fn parse_uuid(value: &str) -> Result<Uuid, ErrorResponse> {
    Uuid::parse_str(value).map_err(|_| bad_request())
}

fn redact_known_secrets(value: &str, secrets: &[&str]) -> String {
    let mut out = secrets
        .iter()
        .filter(|secret| !secret.is_empty())
        .fold(value.to_string(), |text, secret| {
            text.replace(secret, "[REDACTED]")
        });
    // Redact PEM private key blocks if present in logs or error text.
    while let Some(start) = out.find("-----BEGIN ") {
        if let Some(hdr_end) = out[start..].find("PRIVATE KEY-----") {
            let search_from = start + hdr_end;
            if let Some(end_rel) = out[search_from..].find("-----END ") {
                let end_pos = search_from + end_rel;
                if let Some(tail) = out[end_pos..].find("-----") {
                    let close_pos = end_pos + tail + 5;
                    out.replace_range(start..close_pos, "[REDACTED_PRIVATE_KEY]");
                    continue;
                }
            }
        }
        break;
    }
    // Redact Argon2id PHC hashes if present.
    while let Some(idx) = out.find("$argon2") {
        let end = out[idx..]
            .find(|c: char| c.is_whitespace() || c == '"' || c == '\'')
            .map(|offset| idx + offset)
            .unwrap_or(out.len());
        out.replace_range(idx..end, "[REDACTED_HASH]");
    }
    out
}

pub(super) fn map_job_error(error: fusionpanel_jobs::JobStoreError) -> ErrorResponse {
    match error {
        fusionpanel_jobs::JobStoreError::NotFound(_) => ErrorResponse {
            error: ErrorDetail {
                code: "not_found",
                message: "Not found",
            },
        },
        fusionpanel_jobs::JobStoreError::IdempotencyConflict
        | fusionpanel_jobs::JobStoreError::InvalidTransition { .. }
        | fusionpanel_jobs::JobStoreError::StaleClaimEpoch { .. }
        | fusionpanel_jobs::JobStoreError::ReconciliationRequired => ErrorResponse {
            error: ErrorDetail {
                code: "conflict",
                message: "Job request conflicts with existing state",
            },
        },
        fusionpanel_jobs::JobStoreError::WrongWorker => unauthorized(),
        fusionpanel_jobs::JobStoreError::InvalidLogStream
        | fusionpanel_jobs::JobStoreError::ErrorTextTooLong { .. }
        | fusionpanel_jobs::JobStoreError::LogTextTooLong { .. }
        | fusionpanel_jobs::JobStoreError::LogLimitExceeded { .. } => bad_request(),
        _ => internal_error(),
    }
}

pub(super) fn unauthorized() -> ErrorResponse {
    ErrorResponse {
        error: ErrorDetail {
            code: "unauthorized",
            message: "Authentication required",
        },
    }
}

pub(super) fn bad_request() -> ErrorResponse {
    ErrorResponse {
        error: ErrorDetail {
            code: "bad_request",
            message: "Invalid request",
        },
    }
}

pub(super) fn internal_error() -> ErrorResponse {
    ErrorResponse {
        error: ErrorDetail {
            code: "internal_error",
            message: "Internal server error",
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, http::Request};
    use http_body_util::BodyExt;
    use std::sync::Arc;
    use tokio::sync::Mutex;
    use tower::ServiceExt;

    fn test_state() -> AppState {
        AppState {
            billing_backend: crate::billing_backend::BillingBackend::Sqlite,
            admin_token: Arc::new("test-admin-token".to_string()),
            identity_store: Arc::new(Mutex::new(
                identity::SqliteIdentityStore::in_memory().unwrap(),
            )),
            control_store: Arc::new(Mutex::new(
                fusionpanel_control_store::ControlStore::new_in_memory().unwrap(),
            )),
            jobs_store: Arc::new(Mutex::new(
                crate::jobs_backend::ApiJobs::in_memory().unwrap(),
            )),
            frontend_dir: None,
            metrics_store: crate::metrics::shared_store(),
            alerts_store: crate::alerts::test_store(),
        }
    }

    #[tokio::test]
    async fn global_job_access_is_scoped() {
        use identity::{Role, RoleBinding, Scope, Session, TenantId, User};
        let state = test_state();
        let tenant = Uuid::new_v4();
        let other = Uuid::new_v4();
        let user = User::new(
            format!("jobs-{}", Uuid::new_v4()),
            format!("{}@example.test", Uuid::new_v4()),
            "fixture-hash".into(),
        )
        .unwrap();
        let tid = TenantId::from(tenant);
        let session = Session::new(user.id(), tid, 3600, 1800).unwrap();
        let token = session.id().to_string();
        {
            let store = state.identity_store.lock().await;
            store.create_user(&user).unwrap();
            store
                .save_role_binding(&RoleBinding {
                    user_id: user.id(),
                    role: Role::tenant_admin(),
                    scope: Scope::Tenant { tenant_id: tid },
                })
                .unwrap();
            store.save_session(&session).unwrap();
        }
        let (own, foreign, global) = {
            let store = state.jobs_store.lock().await;
            let own = store
                .create("agent_operation", &json!({"payload":{"tenant_id":tenant}}))
                .unwrap();
            let foreign = store
                .create("agent_operation", &json!({"payload":{"tenant_id":other}}))
                .unwrap();
            let global = store
                .create("agent_operation", &json!({"payload":{}}))
                .unwrap();
            (own, foreign, global)
        };
        let router = super::super::app(state);
        let request = |method: &str, path: String, bearer: &str, body: &str| {
            Request::builder()
                .method(method)
                .uri(path)
                .header(AUTHORIZATION, format!("Bearer {bearer}"))
                .header("content-type", "application/json")
                .body(Body::from(body.to_owned()))
                .unwrap()
        };
        let response = router
            .clone()
            .oneshot(request("GET", "/v1/jobs".into(), &token, ""))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body: Value =
            serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes())
                .unwrap();
        assert_eq!(body["jobs"].as_array().unwrap().len(), 1);
        assert_eq!(body["jobs"][0]["id"], own);
        for id in [foreign, global] {
            for suffix in ["", "/logs"] {
                let response = router
                    .clone()
                    .oneshot(request("GET", format!("/v1/jobs/{id}{suffix}"), &token, ""))
                    .await
                    .unwrap();
                assert_eq!(response.status(), StatusCode::NOT_FOUND);
            }
        }
        let response = router
            .clone()
            .oneshot(request(
                "POST",
                "/v1/jobs".into(),
                &token,
                r#"{"operation":"system.info","payload":{}}"#,
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        let response = router
            .oneshot(request("GET", "/v1/jobs".into(), "test-admin-token", ""))
            .await
            .unwrap();
        let body: Value =
            serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes())
                .unwrap();
        assert_eq!(body["jobs"].as_array().unwrap().len(), 3);
    }

    #[tokio::test]
    async fn node_register_heartbeat_and_list_never_exposes_token() {
        let state = test_state();
        let router = super::super::app(state.clone());
        let response = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/nodes/register")
                    .header(AUTHORIZATION, "Bearer test-admin-token")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"name":"local-node"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);
        let registration: RegisterNodeResponse =
            serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes())
                .unwrap();
        assert!(!registration.token.is_empty());

        let heartbeat = super::super::app(state.clone());
        let response = heartbeat
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/nodes/{}/heartbeat", registration.node_id))
                    .header(AUTHORIZATION, format!("Bearer {}", registration.token))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NO_CONTENT);

        let list = super::super::app(state.clone())
            .oneshot(
                Request::builder()
                    .uri("/v1/nodes")
                    .header(AUTHORIZATION, "Bearer test-admin-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(list.status(), StatusCode::OK);
        let list_body = list.into_body().collect().await.unwrap().to_bytes();
        let list_json: Value = serde_json::from_slice(&list_body).unwrap();
        assert_eq!(list_json["nodes"][0]["name"], "local-node");
        assert!(serde_json::to_string(&list_json)
            .unwrap()
            .find(&registration.token)
            .is_none());

        // Restarting an agent registers by its configured name; keep the node
        // identity stable while rotating its one-time bearer token.
        let reregistered = super::super::app(state.clone())
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/nodes/register")
                    .header(AUTHORIZATION, "Bearer test-admin-token")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"name":"local-node"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(reregistered.status(), StatusCode::CREATED);
        let reregistered: RegisterNodeResponse =
            serde_json::from_slice(&reregistered.into_body().collect().await.unwrap().to_bytes())
                .unwrap();
        assert_eq!(reregistered.node_id, registration.node_id);
        assert_ne!(reregistered.token, registration.token);

        let unauthorized_heartbeat = super::super::app(state)
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/nodes/{}/heartbeat", registration.node_id))
                    .header(AUTHORIZATION, "Bearer wrong-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unauthorized_heartbeat.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn jobs_require_auth_and_idempotency_key() {
        let router = super::super::app(test_state());
        let unauthenticated = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/v1/jobs")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unauthenticated.status(), StatusCode::UNAUTHORIZED);
        let request = Request::builder()
            .method("POST")
            .uri("/v1/jobs")
            .header(AUTHORIZATION, "Bearer test-admin-token")
            .header("content-type", "application/json")
            .body(Body::from(r#"{"operation":"system.info","payload":{}}"#))
            .unwrap();
        let response = router.oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn generic_job_enqueue_rejects_website_lifecycle_operations() {
        let router = super::super::app(test_state());
        for (key, body) in [
            (
                "generic-site-apply",
                r#"{"operation":"site.apply","payload":{"site_id":"d4c61b93-8a7a-492a-b252-3fc286eb5634","domain":"example.com","spec":{"kind":"static","document_root":"/srv/fusionpanel/sites/example.com"}}}"#,
            ),
            (
                "generic-site-delete",
                r#"{"operation":"site.delete","payload":{"site_id":"d4c61b93-8a7a-492a-b252-3fc286eb5634","domain":"example.com"}}"#,
            ),
        ] {
            let response = router
                .clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri("/v1/jobs")
                        .header(AUTHORIZATION, "Bearer test-admin-token")
                        .header("idempotency-key", key)
                        .header("content-type", "application/json")
                        .body(Body::from(body))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{key}");
            let error: Value =
                serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes())
                    .unwrap();
            assert_eq!(
                error["error"]["message"], "Use the Websites API for website operations",
                "{key}"
            );
        }

        let system_info = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/jobs")
                    .header(AUTHORIZATION, "Bearer test-admin-token")
                    .header("idempotency-key", "generic-system-info")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"operation":"system.info","payload":{}}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(system_info.status(), StatusCode::CREATED);
    }

    #[tokio::test]
    async fn jobs_enqueue_idempotently_claim_log_and_complete() {
        let state = test_state();
        let router = super::super::app(state.clone());
        let registration = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/nodes/register")
                    .header(AUTHORIZATION, "Bearer test-admin-token")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"name":"worker"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        let node: RegisterNodeResponse =
            serde_json::from_slice(&registration.into_body().collect().await.unwrap().to_bytes())
                .unwrap();

        let enqueue = || {
            Request::builder()
                .method("POST")
                .uri("/v1/jobs")
                .header(AUTHORIZATION, "Bearer test-admin-token")
                .header("idempotency-key", "request-1")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"operation":"system.info","payload":{}}"#))
                .unwrap()
        };
        let first = router.clone().oneshot(enqueue()).await.unwrap();
        assert_eq!(first.status(), StatusCode::CREATED);
        let first_json: Value =
            serde_json::from_slice(&first.into_body().collect().await.unwrap().to_bytes()).unwrap();
        let second = router.clone().oneshot(enqueue()).await.unwrap();
        assert_eq!(second.status(), StatusCode::OK);
        let second_json: Value =
            serde_json::from_slice(&second.into_body().collect().await.unwrap().to_bytes())
                .unwrap();
        assert_eq!(first_json["job"]["id"], second_json["job"]["id"]);
        let job_id = first_json["job"]["id"].as_str().unwrap();

        let claim = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/jobs/claim")
                    .header(AUTHORIZATION, format!("Bearer {}", node.token))
                    .header("content-type", "application/json")
                    .body(Body::from(format!(r#"{{"node_id":"{}"}}"#, node.node_id)))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(claim.status(), StatusCode::OK);
        let claim_json: Value =
            serde_json::from_slice(&claim.into_body().collect().await.unwrap().to_bytes()).unwrap();
        assert_eq!(claim_json["job"]["id"], job_id);
        assert_eq!(claim_json["job"]["state"], "running");

        let log_response = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/jobs/{job_id}/logs"))
                    .header(AUTHORIZATION, format!("Bearer {}", node.token))
                    .header("content-type", "application/json")
                    .body(Body::from(format!(
                        r#"{{"node_id":"{}","stream":"stdout","text":"{}"}}"#,
                        node.node_id, node.token
                    )))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(log_response.status(), StatusCode::CREATED);

        let complete = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/jobs/{job_id}/complete"))
                    .header(AUTHORIZATION, format!("Bearer {}", node.token))
                    .header("content-type", "application/json")
                    .body(Body::from(format!(
                        r#"{{"node_id":"{}","state":"succeeded"}}"#,
                        node.node_id
                    )))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(complete.status(), StatusCode::NO_CONTENT);

        let logs = router
            .oneshot(
                Request::builder()
                    .uri(format!("/v1/jobs/{job_id}/logs"))
                    .header(AUTHORIZATION, "Bearer test-admin-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let logs_json: Value =
            serde_json::from_slice(&logs.into_body().collect().await.unwrap().to_bytes()).unwrap();
        assert_eq!(logs_json["logs"][0]["text"], "[REDACTED]");
    }

    #[tokio::test]
    async fn node_revocation_refuses_reconnect_and_eligibility_updates() {
        let router = crate::app(test_state());

        let reg = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/nodes/register")
                    .header(AUTHORIZATION, "Bearer test-admin-token")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"name":"node-s17","scope":"web"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(reg.status(), StatusCode::CREATED);
        let reg_json: RegisterNodeResponse =
            serde_json::from_slice(&reg.into_body().collect().await.unwrap().to_bytes()).unwrap();

        // Update eligibility
        let elig = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/nodes/{}/eligibility", reg_json.node_id))
                    .header(AUTHORIZATION, "Bearer test-admin-token")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"eligible":false,"scope":"data"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(elig.status(), StatusCode::OK);

        // Revoke node credential
        let rev = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/nodes/{}/revoke", reg_json.node_id))
                    .header(AUTHORIZATION, "Bearer test-admin-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(rev.status(), StatusCode::OK);

        // Revoked node is refused on heartbeat & job claim
        let hb = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/nodes/{}/heartbeat", reg_json.node_id))
                    .header(AUTHORIZATION, format!("Bearer {}", reg_json.token))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(hb.status(), StatusCode::UNAUTHORIZED);

        // Re-registration with same name is also refused once revoked
        let re_reg = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/nodes/register")
                    .header(AUTHORIZATION, "Bearer test-admin-token")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"name":"node-s17","scope":"web"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(re_reg.status(), StatusCode::CONFLICT);
    }

    #[tokio::test]
    async fn job_reconciliation_fences_stale_epoch_and_blocks_ineligible_node() {
        let router = crate::app(test_state());

        let reg = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/nodes/register")
                    .header(AUTHORIZATION, "Bearer test-admin-token")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"name":"node-elig","scope":"general"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        let node: RegisterNodeResponse =
            serde_json::from_slice(&reg.into_body().collect().await.unwrap().to_bytes()).unwrap();

        let enq = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/jobs")
                    .header(AUTHORIZATION, "Bearer test-admin-token")
                    .header("Idempotency-Key", "s17-reconcile-1")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"operation":"system.info","payload":{}}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        let enq_json: Value =
            serde_json::from_slice(&enq.into_body().collect().await.unwrap().to_bytes()).unwrap();
        let job_id = enq_json["job"]["id"].as_str().unwrap().to_string();

        // Mark node ineligible -> claim returns null
        router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/nodes/{}/eligibility", node.node_id))
                    .header(AUTHORIZATION, "Bearer test-admin-token")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"eligible":false}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        let claim_blocked = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/jobs/claim")
                    .header(AUTHORIZATION, format!("Bearer {}", node.token))
                    .header("content-type", "application/json")
                    .body(Body::from(format!(r#"{{"node_id":"{}"}}"#, node.node_id)))
                    .unwrap(),
            )
            .await
            .unwrap();
        let cb_json: Value = serde_json::from_slice(
            &claim_blocked
                .into_body()
                .collect()
                .await
                .unwrap()
                .to_bytes(),
        )
        .unwrap();
        assert!(cb_json["job"].is_null());

        // Re-enable node -> claim succeeds with claim_epoch = 1
        router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/nodes/{}/eligibility", node.node_id))
                    .header(AUTHORIZATION, "Bearer test-admin-token")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"eligible":true}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        let claim_ok = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/jobs/claim")
                    .header(AUTHORIZATION, format!("Bearer {}", node.token))
                    .header("content-type", "application/json")
                    .body(Body::from(format!(r#"{{"node_id":"{}"}}"#, node.node_id)))
                    .unwrap(),
            )
            .await
            .unwrap();
        let co_json: Value =
            serde_json::from_slice(&claim_ok.into_body().collect().await.unwrap().to_bytes())
                .unwrap();
        assert_eq!(co_json["job"]["claim_epoch"], 1);

        // Stale epoch 99 completion is fenced out (409)
        let stale_comp = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/jobs/{job_id}/complete"))
                    .header(AUTHORIZATION, format!("Bearer {}", node.token))
                    .header("content-type", "application/json")
                    .body(Body::from(format!(
                        r#"{{"node_id":"{}","state":"succeeded","claim_epoch":99}}"#,
                        node.node_id
                    )))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(stale_comp.status(), StatusCode::CONFLICT);

        // Reconcile and re-queue succeeds
        let rec = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/jobs/{job_id}/reconcile"))
                    .header(AUTHORIZATION, "Bearer test-admin-token")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"reconciled":true,"retry":true}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(rec.status(), StatusCode::OK);
        let rec_json: Value =
            serde_json::from_slice(&rec.into_body().collect().await.unwrap().to_bytes()).unwrap();
        assert_eq!(rec_json["job"]["state"], "queued");
        assert_eq!(rec_json["job"]["reconciled"], true);
    }
}

/// Configure on a blocking worker before accepting requests. A fenced SQLite
/// registry cannot be used as a fallback.
pub(super) fn configure_nodes(
    store: &mut fusionpanel_control_store::ControlStore,
) -> Result<(), &'static str> {
    let enabled = std::env::var_os("FUSIONPANEL_POSTGRES_NODES");
    if enabled.is_none() {
        if store
            .nodes_fenced()
            .map_err(|_| "cannot inspect node fence")?
        {
            return Err("node registry is fenced; PostgreSQL nodes must be configured");
        }
        return Ok(());
    }
    if enabled.as_deref() != Some(std::ffi::OsStr::new("1")) {
        return Err("FUSIONPANEL_POSTGRES_NODES must be 1 when set");
    }
    let dsn = std::env::var("FUSIONPANEL_POSTGRES_DSN").map_err(|_| "PostgreSQL DSN required")?;
    let source = std::env::var("FUSIONPANEL_POSTGRES_SOURCE_ID")
        .ok()
        .and_then(|s| Uuid::parse_str(&s).ok())
        .filter(|id| !id.is_nil())
        .ok_or("PostgreSQL source ID required")?;
    let ca = match std::env::var_os("FUSIONPANEL_POSTGRES_CA_DER") {
        Some(path) => {
            let metadata = std::fs::metadata(&path).map_err(|_| "cannot read PostgreSQL CA")?;
            if !metadata.is_file() || metadata.len() > 1024 * 1024 {
                return Err("invalid PostgreSQL CA");
            }
            vec![std::fs::read(path).map_err(|_| "cannot read PostgreSQL CA")?]
        }
        None => Vec::new(),
    };
    let pg = fusionpanel_control_store::PostgresControlStore::connect_with_ca(&dsn, source, &ca)
        .map_err(|_| "cannot connect to PostgreSQL node backend")?;
    store
        .enable_postgres_nodes(pg)
        .map_err(|_| "node backend fence verification failed")
}

#[cfg(test)]
mod postgres_node_tests {
    use super::*;
    use axum::{body::Body, http::Request};
    use fusionpanel_control_store::{
        ControlStore, OwnershipMode, PostgresControlStore, SqliteReplication,
    };
    use http_body_util::BodyExt;
    use std::sync::Arc;
    use tokio::sync::Mutex;
    use tower::ServiceExt;

    async fn request(
        app: &Router,
        method: &str,
        path: &str,
        token: &str,
        body: Value,
    ) -> (StatusCode, Value) {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(path)
                    .header(AUTHORIZATION, format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, body)
    }

    async fn session(state: &AppState, tenant: Uuid) -> String {
        let user = identity::User::new(
            format!("node-test-{}", Uuid::new_v4()),
            format!("{}@example.test", Uuid::new_v4()),
            "synthetic-password-hash".to_string(),
        )
        .unwrap();
        let tenant_id = identity::TenantId::from(tenant);
        let session = identity::Session::new(user.id(), tenant_id, 3600, 1800).unwrap();
        let token = session.id().to_string();
        let store = state.identity_store.lock().await;
        store.create_user(&user).unwrap();
        store
            .save_role_binding(&identity::RoleBinding {
                user_id: user.id(),
                role: identity::Role::tenant_admin(),
                scope: identity::Scope::Tenant { tenant_id },
            })
            .unwrap();
        store.save_session(&session).unwrap();
        token
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore = "requires isolated TLS PostgreSQL fixture"]
    async fn postgres_nodes_api_tenant_fence_and_revocation() {
        let dsn = std::env::var("FP_S46_NODES_PG_DSN").expect("fixture DSN required");
        let ca = std::fs::read(std::env::var("FP_S46_NODES_PG_CA").expect("fixture CA required"))
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("control.sqlite");
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let control = tokio::task::spawn_blocking(move || {
            let mut store = ControlStore::new(&path).unwrap();
            for tenant in [a, b] {
                store
                    .create_resource(
                        tenant,
                        Uuid::new_v4(),
                        OwnershipMode::PlatformManaged,
                        json!({}),
                    )
                    .unwrap();
            }
            let old = store
                .register_node_for_tenant(
                    Uuid::new_v4(),
                    "existing",
                    &hash_token("old-token"),
                    "general",
                    "2026-01-01T00:00:00Z",
                    Some(a),
                )
                .unwrap();
            let mut replication = SqliteReplication::open(&path).unwrap();
            let mut pg = PostgresControlStore::connect_with_ca(
                &dsn,
                replication.source_id(),
                std::slice::from_ref(&ca),
            )
            .unwrap();
            let inactive = PostgresControlStore::connect_with_ca(
                &dsn,
                replication.source_id(),
                std::slice::from_ref(&ca),
            )
            .unwrap();
            assert!(store.enable_postgres_nodes(inactive).is_err());
            replication.activate_nodes(&mut pg).unwrap();
            store.enable_postgres_nodes(pg).unwrap();
            assert_eq!(store.get_node_tenant(old).unwrap(), Some(Some(a)));
            store
        })
        .await
        .unwrap();
        let state = AppState {
            admin_token: Arc::new("test-admin-token".to_string()),
            identity_store: Arc::new(Mutex::new(
                identity::SqliteIdentityStore::in_memory().unwrap(),
            )),
            control_store: Arc::new(Mutex::new(control)),
            jobs_store: Arc::new(Mutex::new(
                crate::jobs_backend::ApiJobs::in_memory().unwrap(),
            )),
            frontend_dir: None,
            metrics_store: crate::metrics::shared_store(),
            alerts_store: crate::alerts::test_store(),
            billing_backend: crate::billing_backend::BillingBackend::Sqlite,
        };
        let session_a = session(&state, a).await;
        let session_b = session(&state, b).await;
        let app = super::super::app(state.clone());
        let (status, registered) = request(
            &app,
            "POST",
            "/v1/nodes/register",
            "test-admin-token",
            json!({"name":"tenant-b","tenant_id":b}),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        let id = registered["node_id"].as_str().unwrap();
        let token = registered["token"].as_str().unwrap();
        let heartbeat = format!("/v1/nodes/{id}/heartbeat");
        assert_eq!(
            request(&app, "POST", &heartbeat, token, Value::Null)
                .await
                .0,
            StatusCode::NO_CONTENT
        );
        let (_, list_a) = request(&app, "GET", "/v1/nodes", &session_a, Value::Null).await;
        let (_, list_b) = request(&app, "GET", "/v1/nodes", &session_b, Value::Null).await;
        assert!(!list_a.to_string().contains(id));
        assert!(list_b.to_string().contains(id));
        assert!(!list_b.to_string().contains(token));
        let revoke = format!("/v1/nodes/{id}/revoke");
        assert_eq!(
            request(&app, "POST", &revoke, &session_a, Value::Null)
                .await
                .0,
            StatusCode::NOT_FOUND
        );
        assert!(request(&app, "POST", &revoke, &session_b, Value::Null)
            .await
            .0
            .is_success());
        assert_eq!(
            request(&app, "POST", &heartbeat, token, Value::Null)
                .await
                .0,
            StatusCode::UNAUTHORIZED
        );
        let store = state.control_store.lock().await;
        assert_eq!(
            store.get_node_tenant(Uuid::parse_str(id).unwrap()).unwrap(),
            Some(Some(b))
        );
        drop(store);
        drop(app);
        drop(state);
        drop(dir);
    }
}

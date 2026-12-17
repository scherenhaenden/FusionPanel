#![forbid(unsafe_code)]
//! Signed webhook execution through an explicitly bound, eligible node.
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
use chrono::{Duration, Utc};
use fusionpanel_agent_protocol::{BuildHostAction, BuildHostPayload, Operation, Request};
use fusionpanel_control_store::{
    CicdGitTargetRecord, OwnershipMode, SimulatedBuildOutcome, StoreError, WebhookBuildIntent,
};
use fusionpanel_jobs::{Job, JobState};
use identity::Permission;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/cicd/targets/{id}/webhook-binding", post(bind))
        .route("/v1/cicd/eligible-nodes", get(eligible_nodes))
}
fn error(code: &'static str, message: &'static str) -> ErrorResponse {
    ErrorResponse {
        error: ErrorDetail { code, message },
    }
}
fn parse_id(raw: &str) -> Result<Uuid, ErrorResponse> {
    Uuid::parse_str(raw)
        .ok()
        .filter(|v| !v.is_nil())
        .ok_or_else(|| error("bad_request", "Invalid identifier"))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Binding {
    node_id: Uuid,
}

fn eligible(
    store: &fusionpanel_control_store::ControlStore,
    tenant: Uuid,
    node: Uuid,
) -> Result<(), ErrorResponse> {
    if node.is_nil()
        || store
            .get_node_tenant(node)
            .map_err(|_| node_jobs::internal_error())?
            != Some(Some(tenant))
    {
        return Err(error("not_found", "Node not found"));
    }
    if !store
        .list_nodes()
        .map_err(|_| node_jobs::internal_error())?
        .iter()
        .any(|n| n.node_id == node && n.eligible && !n.revoked)
    {
        return Err(error("conflict", "Node is not eligible"));
    }
    Ok(())
}
/// Lists only nodes which the caller may bind for this tenant. Global and
/// unassigned nodes are deliberately excluded, even for administrators.
async fn eligible_nodes(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteDeploy, None)?;
    let tenant = context.tenant_id.to_uuid();
    let store = state.control_store.lock().await;
    let mut nodes = Vec::new();
    for node in store
        .list_nodes()
        .map_err(|_| node_jobs::internal_error())?
    {
        if node.eligible
            && !node.revoked
            && store
                .get_node_tenant(node.node_id)
                .map_err(|_| node_jobs::internal_error())?
                == Some(Some(tenant))
        {
            nodes.push(json!({"node_id": node.node_id, "name": node.name}));
        }
    }
    Ok(Json(json!({"nodes": nodes})))
}

async fn bind(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(raw): Path<String>,
    Json(body): Json<Binding>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteDeploy, None)?;
    let tenant = context.tenant_id.to_uuid();
    let target = parse_id(&raw)?;
    let mut store = state.control_store.lock().await;
    if store
        .get_cicd_git_target(tenant, target)
        .map_err(|_| node_jobs::internal_error())?
        .is_none()
    {
        return Err(error("not_found", "Git target not found"));
    }
    eligible(&store, tenant, body.node_id)?;
    let binding = json!({"kind":"webhook_binding","node_id":body.node_id});
    match store.get_tenant_resource(tenant, target) {
        Ok(existing) if existing.desired_state == binding => {}
        Ok(existing) if existing.desired_state["kind"] == "webhook_binding" => {
            store
                .update_desired_state(target, existing.revision, binding)
                .map_err(|_| node_jobs::internal_error())?;
        }
        Ok(_) => return Err(error("conflict", "Resource identity already in use")),
        Err(StoreError::NotFound(_)) => store
            .create_resource(tenant, target, OwnershipMode::PlatformManaged, binding)
            .map_err(|_| node_jobs::internal_error())?,
        Err(_) => return Err(node_jobs::internal_error()),
    }
    Ok(Json(json!({"target_id":target,"node_id":body.node_id})))
}

fn validate_revision(s: &str) -> bool {
    matches!(s.len(), 40 | 64) && s.bytes().all(|b| b.is_ascii_hexdigit())
}
fn intent_id(intent: &WebhookBuildIntent, tenant: Uuid) -> Result<(Uuid, String), ErrorResponse> {
    let bytes = serde_json::to_vec(&(tenant, intent)).map_err(|_| node_jobs::internal_error())?;
    let digest = Sha256::digest(bytes);
    let id = Uuid::from_bytes(
        digest[..16]
            .try_into()
            .map_err(|_| node_jobs::internal_error())?,
    );
    Ok((id, hex::encode(digest)))
}
pub(super) async fn enqueue(
    state: &AppState,
    target: &CicdGitTargetRecord,
    commit: String,
    branch: String,
    pr: Option<u32>,
    preview: bool,
    traceparent: Option<String>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    enqueue_with_source(
        state,
        target,
        commit,
        branch,
        pr,
        preview,
        false,
        traceparent,
    )
    .await
}

pub(super) async fn enqueue_manual(
    state: &AppState,
    target: &CicdGitTargetRecord,
    commit: String,
    branch: String,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    enqueue_with_source(state, target, commit, branch, None, false, true, None).await
}

#[allow(clippy::too_many_arguments)]
async fn enqueue_with_source(
    state: &AppState,
    target: &CicdGitTargetRecord,
    commit: String,
    branch: String,
    pr: Option<u32>,
    preview: bool,
    manual: bool,
    traceparent: Option<String>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    if !manual && !target.auto_deploy {
        return Err(error("conflict", "Automatic deployment is disabled"));
    }
    if !validate_revision(&commit)
        || branch.is_empty()
        || branch.len() > 255
        || !branch
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b))
        || pr == Some(0)
    {
        return Err(error("bad_request", "Invalid webhook revision or branch"));
    }
    let tenant = target.tenant_id;
    let (intent, request_id, key, traceparent) = {
        let mut store = state.control_store.lock().await;
        let binding = store
            .get_tenant_resource(tenant, target.id)
            .map_err(|e| match e {
                StoreError::NotFound(_) => {
                    error("conflict", "Webhook execution is not bound to a node")
                }
                _ => node_jobs::internal_error(),
            })?;
        let node = binding
            .desired_state
            .get("node_id")
            .and_then(Value::as_str)
            .and_then(|s| Uuid::parse_str(s).ok())
            .filter(|_| binding.desired_state["kind"] == "webhook_binding")
            .ok_or_else(|| error("conflict", "Invalid webhook binding"))?;
        eligible(&store, tenant, node)?;
        let intent = WebhookBuildIntent {
            target_id: target.id,
            node_id: node,
            commit_sha: commit,
            branch,
            pr_number: pr,
            preview,
            manual,
        };
        let (request_id, key) = intent_id(&intent, tenant)?;
        let value = json!({"kind":"webhook_intent","intent":intent,"traceparent":traceparent});
        let traceparent = match store.get_tenant_resource(tenant, request_id) {
            Ok(existing)
                if existing.desired_state["kind"] == "webhook_intent"
                    && existing.desired_state["intent"] == value["intent"] =>
            {
                // Retries retain the first dispatch context and therefore the
                // same idempotent job payload, even with a different caller trace.
                existing.desired_state["traceparent"]
                    .as_str()
                    .map(str::to_owned)
            }
            Ok(_) => return Err(error("conflict", "Webhook request identity conflict")),
            Err(StoreError::NotFound(_)) => {
                store
                    .create_resource(tenant, request_id, OwnershipMode::PlatformManaged, value)
                    .map_err(|_| node_jobs::internal_error())?;
                traceparent
            }
            Err(_) => return Err(node_jobs::internal_error()),
        };
        (intent, request_id, key, traceparent)
    };
    let action = if intent.preview {
        BuildHostAction::BuildPreview {
            revision: intent.commit_sha.clone(),
            preview_id: request_id,
        }
    } else {
        BuildHostAction::Build {
            revision: intent.commit_sha.clone(),
        }
    };
    let payload = BuildHostPayload {
        tenant_id: tenant,
        project_id: target.id,
        node_id: intent.node_id,
        build_system: Some(target.build_system.clone()),
        traceparent,
        action,
    };
    let request = Request {
        version: 1,
        request_id,
        operation: Operation::BuildHost(payload),
    };
    request
        .validate()
        .map_err(|_| error("bad_request", "Invalid build request"))?;
    let encoded = serde_json::to_value(request).map_err(|_| node_jobs::internal_error())?;
    let (job, created) = state
        .jobs_store
        .lock()
        .await
        .create_targeted_idempotent(
            "agent_operation",
            &encoded,
            &key,
            &encoded,
            &intent.node_id.to_string(),
        )
        .map_err(node_jobs::map_job_error)?;
    Ok((
        if created {
            StatusCode::ACCEPTED
        } else {
            StatusCode::OK
        },
        Json(json!({"accepted":true,"job_id":job,"request_id":request_id,"execution_mode":"host"})),
    ))
}

/// Queue removal for a live webhook preview. Legacy metadata-only previews
/// are handled by the existing API path.
pub(super) async fn enqueue_cleanup(
    state: &AppState,
    tenant: Uuid,
    preview: Uuid,
) -> Result<Option<Value>, ErrorResponse> {
    let intent = {
        let store = state.control_store.lock().await;
        let resource = match store.get_tenant_resource(tenant, preview) {
            Ok(r) if r.desired_state["kind"] == "webhook_intent" => r,
            Ok(_) | Err(StoreError::NotFound(_)) => return Ok(None),
            Err(_) => return Err(node_jobs::internal_error()),
        };
        let intent: WebhookBuildIntent =
            serde_json::from_value(resource.desired_state["intent"].clone())
                .map_err(|_| error("conflict", "Invalid webhook intent"))?;
        let previews = store
            .list_cicd_previews(tenant)
            .map_err(|_| node_jobs::internal_error())?;
        let record = previews
            .iter()
            .find(|p| p.id == preview && p.target_id == intent.target_id)
            .ok_or_else(|| error("not_found", "Preview not found"))?;
        if record.status == "cleaned_up" {
            return Ok(Some(json!({"status":"cleaned_up"})));
        }
        if record.status != "active" {
            return Err(error("conflict", "Preview is not active"));
        }
        eligible(&store, tenant, intent.node_id)?;
        intent
    };
    let request = Request {
        version: 1,
        request_id: preview,
        operation: Operation::BuildHost(BuildHostPayload {
            tenant_id: tenant,
            project_id: intent.target_id,
            node_id: intent.node_id,
            build_system: None,
            traceparent: None,
            action: BuildHostAction::PreviewDown {
                preview_id: preview,
            },
        }),
    };
    request
        .validate()
        .map_err(|_| error("bad_request", "Invalid preview cleanup"))?;
    let encoded = serde_json::to_value(request).map_err(|_| node_jobs::internal_error())?;
    let key = format!("webhook-preview-down:{tenant}:{preview}");
    let (job, _) = state
        .jobs_store
        .lock()
        .await
        .create_targeted_idempotent(
            "agent_operation",
            &encoded,
            &key,
            &encoded,
            &intent.node_id.to_string(),
        )
        .map_err(node_jobs::map_job_error)?;
    Ok(Some(json!({"status":"cleanup_pending","job_id":job})))
}

fn valid_image(value: &Value) -> Option<&str> {
    value.get("image_id").and_then(Value::as_str).filter(|s| {
        s.starts_with("sha256:") && s.len() == 71 && s[7..].bytes().all(|b| b.is_ascii_hexdigit())
    })
}
pub(super) async fn record_completion(
    state: &AppState,
    job: &Job,
    result: Option<&Value>,
) -> Result<(), ErrorResponse> {
    if job.kind != "agent_operation" || !matches!(job.state, JobState::Succeeded | JobState::Failed)
    {
        return Ok(());
    }
    let Ok(request) = serde_json::from_value::<Request>(job.payload.clone()) else {
        return Ok(());
    };
    let Operation::BuildHost(payload) = request.operation else {
        return Ok(());
    };
    let store = state.control_store.lock().await;
    let resource = match store.get_tenant_resource(payload.tenant_id, request.request_id) {
        Ok(r) if r.desired_state["kind"] == "webhook_intent" => r,
        Ok(_) | Err(StoreError::NotFound(_)) => return Ok(()),
        Err(_) => return Err(node_jobs::internal_error()),
    };
    let intent: WebhookBuildIntent =
        serde_json::from_value(resource.desired_state["intent"].clone())
            .map_err(|_| error("conflict", "Invalid webhook intent"))?;
    if let BuildHostAction::PreviewDown { preview_id } = &payload.action {
        if *preview_id != request.request_id
            || payload.project_id != intent.target_id
            || payload.node_id != intent.node_id
            || !intent.preview
        {
            return Err(error("conflict", "Preview cleanup does not match intent"));
        }
        if job.state == JobState::Succeeded {
            if result
                .and_then(|v| v.get("preview_removed"))
                .and_then(Value::as_bool)
                != Some(true)
            {
                return Err(error("bad_request", "Preview removal not confirmed"));
            }
            store
                .update_cicd_preview_status(
                    payload.tenant_id,
                    *preview_id,
                    "cleaned_up",
                    &Utc::now().to_rfc3339(),
                )
                .map_err(|_| node_jobs::internal_error())?
                .ok_or_else(|| error("not_found", "Preview not found"))?;
        }
        return Ok(());
    }
    let matches_action = match &payload.action {
        BuildHostAction::BuildPreview {
            revision,
            preview_id,
        } => intent.preview && *revision == intent.commit_sha && *preview_id == request.request_id,
        BuildHostAction::Build { revision } => !intent.preview && *revision == intent.commit_sha,
        _ => false,
    };
    if payload.project_id != intent.target_id
        || payload.node_id != intent.node_id
        || !matches_action
    {
        return Err(error("conflict", "Webhook job does not match intent"));
    }
    let image = if job.state == JobState::Succeeded {
        let value = result.ok_or_else(|| error("bad_request", "Missing build result"))?;
        if intent.preview && value["preview_running"] != true {
            return Err(error("bad_request", "Preview is not running"));
        }
        Some(
            valid_image(value)
                .ok_or_else(|| error("bad_request", "Invalid image ID"))?
                .to_owned(),
        )
    } else {
        None
    };
    let outcome = SimulatedBuildOutcome {
        status: if image.is_some() {
            "succeeded"
        } else {
            "failed"
        }
        .into(),
        exit_code: if image.is_some() { 0 } else { 1 },
        image_digest: image,
        build_logs: if job.state == JobState::Succeeded {
            "Host build completed; see job logs."
        } else {
            "Host build failed; see job logs."
        }
        .into(),
        diagnostics: None,
        duration_ms: 0,
    };
    let now = Utc::now();
    store
        .complete_webhook_build(
            payload.tenant_id,
            request.request_id,
            &intent,
            &outcome,
            &now.to_rfc3339(),
            &(now + Duration::hours(24)).to_rfc3339(),
        )
        .map_err(|_| node_jobs::internal_error())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn eligible_nodes_are_tenant_scoped_and_global_listing_requires_admin() {
        use axum::{
            body::Body,
            http::{Request, StatusCode},
        };
        use http_body_util::BodyExt;
        use std::sync::Arc;
        use tokio::sync::Mutex;
        use tower::ServiceExt;

        let state = AppState {
            admin_token: Arc::new("test-admin-token".into()),
            identity_store: Arc::new(Mutex::new(
                identity::SqliteIdentityStore::in_memory().unwrap(),
            )),
            control_store: Arc::new(Mutex::new(
                fusionpanel_control_store::ControlStore::new_in_memory().unwrap(),
            )),
            jobs_store: Arc::new(Mutex::new(crate::jobs_backend::ApiJobs::Sqlite(
                fusionpanel_jobs::JobStore::in_memory().unwrap(),
            ))),
            frontend_dir: None,
            metrics_store: crate::metrics::shared_store(),
            alerts_store: crate::alerts::test_store(),
            billing_backend: crate::billing_backend::BillingBackend::Sqlite,
        };
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();
        let node_a = Uuid::new_v4();
        let node_b = Uuid::new_v4();
        let disabled = Uuid::new_v4();
        let unassigned = Uuid::new_v4();
        {
            let mut store = state.control_store.lock().await;
            for tenant in [tenant_a, tenant_b] {
                store
                    .create_resource(
                        tenant,
                        tenant,
                        fusionpanel_control_store::OwnershipMode::PlatformManaged,
                        json!({"name":"test tenant"}),
                    )
                    .unwrap();
            }
            for (id, name, tenant, eligible) in [
                (node_a, "a", Some(tenant_a), true),
                (node_b, "b", Some(tenant_b), true),
                (disabled, "disabled", Some(tenant_a), false),
                (unassigned, "unassigned", None, true),
            ] {
                store
                    .register_node(id, name, "synthetic-hash", "2026-01-01T00:00:00Z")
                    .unwrap();
                if let Some(tenant) = tenant {
                    assert!(store.assign_unowned_node_tenant(id, tenant).unwrap());
                }
                assert!(store.set_node_eligibility(id, eligible, None).unwrap());
            }
        }
        let user = identity::User::new(
            format!("node-test-{}", Uuid::new_v4()),
            format!("{}@example.test", Uuid::new_v4()),
            "synthetic-hash".into(),
        )
        .unwrap();
        let tenant = identity::TenantId::from(tenant_a);
        let session = identity::Session::new(user.id(), tenant, 3600, 1800).unwrap();
        let token = session.id().to_string();
        {
            let store = state.identity_store.lock().await;
            store.create_user(&user).unwrap();
            store
                .save_role_binding(&identity::RoleBinding {
                    user_id: user.id(),
                    role: identity::Role::super_admin(),
                    scope: identity::Scope::Tenant { tenant_id: tenant },
                })
                .unwrap();
            store.save_session(&session).unwrap();
        }
        let app = super::super::app(state);
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/v1/cicd/eligible-nodes")
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body: Value =
            serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes())
                .unwrap();
        assert_eq!(body, json!({"nodes":[{"node_id":node_a,"name":"a"}]}));
        let tenant_nodes = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/v1/nodes")
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(tenant_nodes.status(), StatusCode::OK);
        let tenant_nodes_body: Value =
            serde_json::from_slice(&tenant_nodes.into_body().collect().await.unwrap().to_bytes())
                .unwrap();
        let listed_ids: Vec<String> = tenant_nodes_body["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n["node_id"].as_str().unwrap().to_string())
            .collect();
        assert!(listed_ids.contains(&node_a.to_string()));
        assert!(!listed_ids.contains(&node_b.to_string()));
        assert!(!listed_ids.contains(&unassigned.to_string()));
        let anonymous = app
            .oneshot(
                Request::builder()
                    .uri("/v1/cicd/eligible-nodes")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
    }

    #[test]
    fn revisions_and_results_are_strict() {
        assert!(validate_revision(&"a".repeat(40)));
        assert!(!validate_revision("--help"));
        assert!(!validate_revision("abc1234"));
        assert!(valid_image(&json!({"image_id":"sha256:abc"})).is_none());
        assert!(valid_image(&json!({"image_id":format!("sha256:{}", "a".repeat(64))})).is_some());
    }
    #[test]
    fn intent_identity_is_stable_and_scoped() {
        let intent = WebhookBuildIntent {
            target_id: Uuid::new_v4(),
            node_id: Uuid::new_v4(),
            commit_sha: "a".repeat(40),
            branch: "main".into(),
            pr_number: Some(1),
            preview: true,
            manual: false,
        };
        let tenant = Uuid::new_v4();
        assert_eq!(
            intent_id(&intent, tenant).unwrap(),
            intent_id(&intent, tenant).unwrap()
        );
        assert_ne!(
            intent_id(&intent, tenant).unwrap(),
            intent_id(&intent, Uuid::new_v4()).unwrap()
        );
    }
}

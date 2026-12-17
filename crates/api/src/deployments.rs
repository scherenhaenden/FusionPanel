#![forbid(unsafe_code)]

use super::{
    node_jobs,
    websites::{require_website_permission, website_authorization_context},
    AppState, ErrorDetail, ErrorResponse,
};
use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::get,
    Json, Router,
};
use chrono::Utc;
use fusionpanel_agent_protocol::{
    valid_pinned_image_ref, ContainerResourceLimits, DeploymentOperationResult,
    DeploymentPromotePayload, DeploymentRollbackPayload, Operation, Request,
};
use fusionpanel_control_store::{NewDeploymentProjectSpec, PromoteDeploymentSpec, StoreError};
use fusionpanel_jobs::{Job, JobState};
use identity::Permission;
use serde::Deserialize;
use serde_json::json;
use std::collections::BTreeMap;
use uuid::Uuid;

fn default_container_resources() -> ContainerResourceLimits {
    ContainerResourceLimits {
        cpu_millicores: 500,
        memory_bytes: 256 * 1024 * 1024,
        pids_limit: Some(256),
    }
}

fn default_health_path() -> String {
    "/".to_string()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateDeploymentProjectRequest {
    name: String,
    #[serde(default)]
    node_id: Option<Uuid>,
    #[serde(default)]
    site_id: Option<Uuid>,
    #[serde(default)]
    domain: Option<String>,
    container_port: u16,
    #[serde(default = "default_health_path")]
    health_path: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PromoteDeploymentRequest {
    image_digest: String,
    #[serde(default)]
    source_ref: Option<String>,
    #[serde(default)]
    source_commit: Option<String>,
    #[serde(default = "default_container_resources")]
    resources: ContainerResourceLimits,
    #[serde(default)]
    env: BTreeMap<String, String>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RollbackDeploymentRequest {
    #[serde(default)]
    target_revision_id: Option<Uuid>,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/deployments", get(list_projects).post(create_project))
        .route(
            "/api/v1/deployments",
            get(list_projects).post(create_project),
        )
        .route("/v1/deployments/{id}", get(get_project))
        .route("/api/v1/deployments/{id}", get(get_project))
        .route(
            "/v1/deployments/{id}/promote",
            axum::routing::post(promote_deployment),
        )
        .route(
            "/api/v1/deployments/{id}/promote",
            axum::routing::post(promote_deployment),
        )
        .route(
            "/v1/deployments/{id}/rollback",
            axum::routing::post(rollback_deployment),
        )
        .route(
            "/api/v1/deployments/{id}/rollback",
            axum::routing::post(rollback_deployment),
        )
}

async fn list_projects(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let projects = state
        .control_store
        .lock()
        .await
        .list_deployment_projects_for_tenant(context.tenant_id.to_uuid())
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "projects": projects })))
}

async fn get_project(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let project_id = parse_uuid(&id)?;
    let tenant_id = context.tenant_id.to_uuid();
    let store = state.control_store.lock().await;
    let project = store
        .get_deployment_project_for_tenant(project_id, tenant_id)
        .map_err(|_| node_jobs::internal_error())?
        .ok_or_else(not_found)?;
    let revisions = store
        .list_deployment_revisions_for_project(project_id, tenant_id)
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "project": project, "revisions": revisions })))
}

async fn create_project(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<CreateDeploymentProjectRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant_id = context.tenant_id.to_uuid();

    let name = body.name.trim().to_string();
    if !valid_project_name(&name) {
        return Err(bad_request(
            "Deployment project name must be 1..63 lowercase alphanumeric or hyphen characters",
        ));
    }
    if body.container_port == 0 {
        return Err(bad_request("container_port must be in 1..=65535"));
    }
    let health_path = body.health_path.trim().to_string();
    if !health_path.starts_with('/') || health_path.len() > 128 || health_path.contains(' ') {
        return Err(bad_request(
            "health_path must start with '/' and contain no spaces",
        ));
    }

    let node_id = {
        let store = state.control_store.lock().await;
        if let Some(id) = body.node_id {
            if !store
                .node_exists(id)
                .map_err(|_| node_jobs::internal_error())?
            {
                return Err(bad_request("Selected node was not found"));
            }
            id
        } else {
            store
                .list_nodes()
                .map_err(|_| node_jobs::internal_error())?
                .into_iter()
                .next()
                .map(|n| n.node_id)
                .ok_or_else(|| bad_request("No registered node is available"))?
        }
    };

    let domain = if let Some(site_id) = body.site_id {
        let store = state.control_store.lock().await;
        let site = store
            .get_website_for_tenant(site_id, tenant_id)
            .map_err(map_store_error)?;
        Some(site.domain)
    } else {
        body.domain
            .map(|d| d.trim().to_lowercase())
            .filter(|d| !d.is_empty())
    };

    let spec = NewDeploymentProjectSpec {
        project_id: Uuid::new_v4(),
        tenant_id,
        node_id,
        name,
        site_id: body.site_id,
        domain,
        container_port: body.container_port,
        health_path,
    };

    let project = state
        .control_store
        .lock()
        .await
        .create_deployment_project(&spec, &Utc::now().to_rfc3339())
        .map_err(map_store_error)?;

    Ok((StatusCode::CREATED, Json(json!({ "project": project }))))
}

async fn promote_deployment(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<PromoteDeploymentRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let key = idempotency_key(&headers)?;
    let project_id = parse_uuid(&id)?;
    let tenant_id = context.tenant_id.to_uuid();

    let image_digest = body.image_digest.trim().to_string();
    if !valid_pinned_image_ref(&image_digest) {
        return Err(bad_request(
            "image_digest must be a pinned OCI digest reference (<image>@sha256:<64-hex>)",
        ));
    }
    if body.resources.cpu_millicores == 0 || body.resources.memory_bytes == 0 {
        return Err(bad_request("CPU and memory limits must be positive"));
    }

    let fingerprint = format!(
        "promote:{project_id}:{image_digest}:{}:{}",
        body.source_ref.as_deref().unwrap_or(""),
        body.source_commit.as_deref().unwrap_or("")
    );

    let now = Utc::now().to_rfc3339();
    let revision_id = Uuid::new_v4();
    let job_id = Uuid::new_v4();
    let spec = PromoteDeploymentSpec {
        revision_id,
        image_digest: image_digest.clone(),
        source_ref: body.source_ref.clone(),
        source_commit: body.source_commit.clone(),
        env: body.env.clone(),
        cpu_millicores: body.resources.cpu_millicores,
        memory_bytes: body.resources.memory_bytes,
    };

    let (reservation, prev_container_name, prev_rev_num) = {
        let mut store = state.control_store.lock().await;
        let existing_proj = store
            .get_deployment_project_for_tenant(project_id, tenant_id)
            .map_err(map_store_error)?
            .ok_or_else(not_found)?;
        let prev_rev_num = existing_proj.active_revision_number;
        let prev_container = if let Some(active_id) = existing_proj.active_revision_id {
            store
                .list_deployment_revisions_for_project(project_id, tenant_id)
                .map_err(map_store_error)?
                .into_iter()
                .find(|r| r.id == active_id)
                .map(|r| r.container_name)
        } else {
            None
        };
        let scoped_key = format!("deploy-promote:{tenant_id}:{key}");
        let res = store
            .reserve_deployment_promote(
                &scoped_key,
                &fingerprint,
                project_id,
                tenant_id,
                &spec,
                job_id,
                &now,
            )
            .map_err(map_store_error)?;
        (res, prev_container, prev_rev_num)
    };

    let final_job_id = if !reservation.replayed {
        let payload = DeploymentPromotePayload {
            project_id,
            tenant_id,
            node_id: reservation.project.node_id,
            revision_id: reservation.revision.id,
            revision_number: reservation.revision.revision_number,
            project_name: reservation.project.name.clone(),
            container_name: reservation.revision.container_name.clone(),
            image_digest,
            container_port: reservation.project.container_port,
            health_path: reservation.project.health_path.clone(),
            resources: body.resources,
            env: body.env,
            site_id: reservation.project.site_id,
            site_domain: reservation.project.domain.clone(),
            previous_revision_number: prev_rev_num,
            previous_container_name: prev_container_name,
        };
        let scoped_key = format!("deploy-promote:{tenant_id}:{key}");
        let enqueued = enqueue_job(
            &state,
            &scoped_key,
            reservation.job_id,
            Operation::DeploymentPromote(payload),
        )
        .await?;
        if enqueued != reservation.job_id {
            state
                .control_store
                .lock()
                .await
                .update_deployment_pending_job_id(project_id, reservation.job_id, enqueued)
                .map_err(map_store_error)?;
        }
        enqueued
    } else {
        reservation.job_id
    };

    Ok((
        StatusCode::ACCEPTED,
        Json(json!({
            "project": reservation.project,
            "revision": reservation.revision,
            "job_id": final_job_id,
            "replayed": reservation.replayed,
        })),
    ))
}

async fn rollback_deployment(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Option<Json<RollbackDeploymentRequest>>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let key = idempotency_key(&headers)?;
    let project_id = parse_uuid(&id)?;
    let tenant_id = context.tenant_id.to_uuid();
    let req = body.map(|b| b.0).unwrap_or_default();

    let fingerprint = format!(
        "rollback:{project_id}:{}",
        req.target_revision_id
            .map(|u| u.to_string())
            .unwrap_or_else(|| "previous".to_string())
    );

    let now = Utc::now().to_rfc3339();
    let job_id = Uuid::new_v4();

    let (reservation, current_rev_num) = {
        let mut store = state.control_store.lock().await;
        let existing_proj = store
            .get_deployment_project_for_tenant(project_id, tenant_id)
            .map_err(map_store_error)?
            .ok_or_else(not_found)?;
        let current_rev_num = existing_proj.active_revision_number;
        let scoped_key = format!("deploy-rollback:{tenant_id}:{key}");
        let res = store
            .reserve_deployment_rollback(
                &scoped_key,
                &fingerprint,
                project_id,
                tenant_id,
                req.target_revision_id,
                job_id,
                &now,
            )
            .map_err(map_store_error)?;
        (res, current_rev_num)
    };

    let final_job_id = if !reservation.replayed {
        let payload = DeploymentRollbackPayload {
            project_id,
            tenant_id,
            node_id: reservation.project.node_id,
            target_revision_id: reservation.revision.id,
            target_revision_number: reservation.revision.revision_number,
            current_revision_number: current_rev_num,
            project_name: reservation.project.name.clone(),
            container_name: reservation.revision.container_name.clone(),
            image_digest: reservation.revision.image_digest.clone(),
            container_port: reservation.project.container_port,
            health_path: reservation.project.health_path.clone(),
            resources: ContainerResourceLimits {
                cpu_millicores: reservation.revision.cpu_millicores,
                memory_bytes: reservation.revision.memory_bytes,
                pids_limit: Some(256),
            },
            env: reservation.revision.env.clone(),
            site_id: reservation.project.site_id,
            site_domain: reservation.project.domain.clone(),
        };
        let scoped_key = format!("deploy-rollback:{tenant_id}:{key}");
        let enqueued = enqueue_job(
            &state,
            &scoped_key,
            reservation.job_id,
            Operation::DeploymentRollback(payload),
        )
        .await?;
        if enqueued != reservation.job_id {
            state
                .control_store
                .lock()
                .await
                .update_deployment_pending_job_id(project_id, reservation.job_id, enqueued)
                .map_err(map_store_error)?;
        }
        enqueued
    } else {
        reservation.job_id
    };

    Ok((
        StatusCode::ACCEPTED,
        Json(json!({
            "project": reservation.project,
            "revision": reservation.revision,
            "job_id": final_job_id,
            "replayed": reservation.replayed,
        })),
    ))
}

async fn enqueue_job(
    state: &AppState,
    scoped_key: &str,
    request_id: Uuid,
    operation: Operation,
) -> Result<Uuid, ErrorResponse> {
    let req = Request {
        version: 1,
        request_id,
        operation,
    };
    req.validate()
        .map_err(|_| bad_request("Invalid deployment operation payload"))?;
    let payload_value = serde_json::to_value(&req).map_err(|_| node_jobs::internal_error())?;
    let job_key = format!("deployment-job:{scoped_key}");
    let (job_id, _) = state
        .jobs_store
        .lock()
        .await
        .create_idempotent("agent_operation", &payload_value, &job_key, &payload_value)
        .map_err(node_jobs::map_job_error)?;
    Uuid::parse_str(&job_id).map_err(|_| node_jobs::internal_error())
}

pub(super) async fn record_completion(
    state: &AppState,
    job: &Job,
    raw_result: Option<&serde_json::Value>,
) -> Result<(), ErrorResponse> {
    let Ok(job_uuid) = Uuid::parse_str(&job.id) else {
        return Ok(());
    };
    let parsed = raw_result
        .and_then(|v| serde_json::from_value::<DeploymentOperationResult>(v.clone()).ok());
    let active_host_port = parsed.as_ref().map(|r| r.active_host_port);
    let uncertain = parsed.as_ref().map(|r| r.uncertain).unwrap_or(false);
    let succeeded = matches!(job.state, JobState::Succeeded);
    let error_text = if succeeded {
        None
    } else {
        job.error_text
            .as_deref()
            .or(Some("Deployment operation failed"))
    };

    let now = Utc::now().to_rfc3339();
    let mut store = state.control_store.lock().await;
    store
        .record_deployment_completion(
            job_uuid,
            succeeded,
            active_host_port,
            uncertain,
            error_text,
            &now,
        )
        .map_err(|_| node_jobs::internal_error())?;
    let release_status = if uncertain || (succeeded && parsed.is_none()) {
        "release_uncertain"
    } else if succeeded {
        "deployed"
    } else {
        "release_failed"
    };
    store
        .finish_cicd_release(job_uuid, release_status, &now)
        .map_err(|_| node_jobs::internal_error())?;
    Ok(())
}

fn valid_project_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 63
        && name
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-'))
        && !name.starts_with('-')
        && !name.ends_with('-')
}

fn parse_uuid(raw: &str) -> Result<Uuid, ErrorResponse> {
    Uuid::parse_str(raw).map_err(|_| bad_request("Invalid UUID parameter"))
}

fn idempotency_key(headers: &HeaderMap) -> Result<String, ErrorResponse> {
    headers
        .get("Idempotency-Key")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|v| !v.is_empty() && v.len() <= 128)
        .map(ToOwned::to_owned)
        .ok_or_else(|| bad_request("Idempotency-Key header is required"))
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
            message: "Deployment project or revision not found",
        },
    }
}

pub(super) fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::NotFound(_) => not_found(),
        StoreError::IdempotencyConflict
        | StoreError::Conflict { .. }
        | StoreError::ContainerOperationInProgress => ErrorResponse {
            error: ErrorDetail {
                code: "conflict",
                message: "Deployment operation conflict or already in progress",
            },
        },
        StoreError::Parse(_) => bad_request("Invalid deployment state or request"),
        _ => node_jobs::internal_error(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app;
    use crate::jobs_backend::ApiJobs as JobStore;
    use axum::body::Body;
    use axum::http::Request as HttpRequest;
    use fusionpanel_control_store::ControlStore;
    use http_body_util::BodyExt;
    use identity::{Role, RoleBinding, Scope, Session, SqliteIdentityStore, TenantId, User};
    use serde_json::Value;
    use std::sync::Arc;
    use tokio::sync::Mutex;
    use tower::ServiceExt;

    fn setup_app() -> (Router, AppState, String, String) {
        let id_store = SqliteIdentityStore::in_memory().unwrap();
        let ctrl_store = ControlStore::new_in_memory().unwrap();
        let jobs_store = JobStore::in_memory().unwrap();

        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();

        let mut sessions = Vec::new();
        for (t, name) in [(tenant_a, "admin-a"), (tenant_b, "admin-b")] {
            let u = User::new(
                name.to_string(),
                format!("{name}@example.test"),
                "synthetic-password-hash".to_string(),
            )
            .unwrap();
            let tid = TenantId::from(t);
            let session = Session::new(u.id(), tid, 3600, 1800).unwrap();
            id_store.create_user(&u).unwrap();
            id_store
                .save_role_binding(&RoleBinding {
                    user_id: u.id(),
                    role: Role::tenant_admin(),
                    scope: Scope::Tenant { tenant_id: tid },
                })
                .unwrap();
            id_store.save_session(&session).unwrap();
            sessions.push(session.id().to_string());
        }

        let state = AppState {
            billing_backend: crate::billing_backend::BillingBackend::Sqlite,
            admin_token: Arc::new("test-admin-token".to_string()),
            identity_store: Arc::new(Mutex::new(id_store)),
            control_store: Arc::new(Mutex::new(ctrl_store)),
            jobs_store: Arc::new(Mutex::new(jobs_store)),
            metrics_store: crate::metrics::shared_store(),
            alerts_store: crate::alerts::test_store(),
            frontend_dir: None,
        };
        let router = app(state.clone());
        (router, state, sessions.remove(0), sessions.remove(0))
    }

    async fn req_json(
        app: &Router,
        method: &str,
        uri: &str,
        session_tok: &str,
        idem: Option<&str>,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut builder = HttpRequest::builder()
            .method(method)
            .uri(uri)
            .header("Authorization", format!("Bearer {session_tok}"))
            .header("Content-Type", "application/json");
        if let Some(k) = idem {
            builder = builder.header("Idempotency-Key", k);
        }
        let req = builder
            .body(Body::from(body.map(|b| b.to_string()).unwrap_or_default()))
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        let val = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, val)
    }

    #[tokio::test]
    async fn deployment_contract_validates_digests_replays_foreign_tenant_and_out_of_order_completion(
    ) {
        let (app, state, tok_a, tok_b) = setup_app();
        let node_id = Uuid::new_v4();
        let node_tok = "node-tok-hash";
        state
            .control_store
            .lock()
            .await
            .register_node(
                node_id,
                "dep-node",
                &node_jobs::hash_token(node_tok),
                "2026-01-01T00:00:00Z",
            )
            .unwrap();

        let (st, created) = req_json(
            &app,
            "POST",
            "/v1/deployments",
            &tok_a,
            None,
            Some(json!({ "name": "api-svc", "node_id": node_id, "container_port": 8080 })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        let project_id = created["project"]["id"].as_str().unwrap().to_string();

        // Foreign tenant cannot fetch or promote
        let (st_foreign, _) = req_json(
            &app,
            "GET",
            &format!("/v1/deployments/{project_id}"),
            &tok_b,
            None,
            None,
        )
        .await;
        assert_eq!(st_foreign, StatusCode::NOT_FOUND);

        // Mutable tag rejected
        let (st_bad, _) = req_json(
            &app,
            "POST",
            &format!("/v1/deployments/{project_id}/promote"),
            &tok_a,
            Some("k-bad"),
            Some(json!({ "image_digest": "nginx:latest" })),
        )
        .await;
        assert_eq!(st_bad, StatusCode::BAD_REQUEST);

        let digest_a = format!("ghcr.io/fusionpanel/app@sha256:{}", "a".repeat(64));
        let (st_p1, p1) = req_json(
            &app,
            "POST",
            &format!("/v1/deployments/{project_id}/promote"),
            &tok_a,
            Some("k-p1"),
            Some(json!({ "image_digest": digest_a, "source_ref": "v1.0.0" })),
        )
        .await;
        assert_eq!(st_p1, StatusCode::ACCEPTED);
        assert_eq!(p1["replayed"], false);
        let job1_id = Uuid::parse_str(p1["job_id"].as_str().unwrap()).unwrap();

        // Replay with same key succeeds idempotently; conflicting key returns 409
        let (st_rep, rep) = req_json(
            &app,
            "POST",
            &format!("/v1/deployments/{project_id}/promote"),
            &tok_a,
            Some("k-p1"),
            Some(json!({ "image_digest": digest_a, "source_ref": "v1.0.0" })),
        )
        .await;
        assert_eq!(st_rep, StatusCode::ACCEPTED);
        assert_eq!(rep["replayed"], true);
        assert_eq!(rep["job_id"], p1["job_id"]);

        let digest_b = format!("ghcr.io/fusionpanel/app@sha256:{}", "b".repeat(64));
        let (st_conf, _) = req_json(
            &app,
            "POST",
            &format!("/v1/deployments/{project_id}/promote"),
            &tok_a,
            Some("k-p1"),
            Some(json!({ "image_digest": digest_b })),
        )
        .await;
        assert_eq!(st_conf, StatusCode::CONFLICT);

        // Out-of-order / stale job completion is ignored
        let stale_ignored = state
            .control_store
            .lock()
            .await
            .record_deployment_completion(
                Uuid::new_v4(),
                true,
                Some(30001),
                false,
                None,
                "2026-01-01T00:01:00Z",
            )
            .unwrap();
        assert!(!stale_ignored);

        // Complete job 1
        let applied = state
            .control_store
            .lock()
            .await
            .record_deployment_completion(
                job1_id,
                true,
                Some(30001),
                false,
                None,
                "2026-01-01T00:01:00Z",
            )
            .unwrap();
        assert!(applied);

        // Promote B and fail it -> rev 1 remains active
        let (st_p2, p2) = req_json(
            &app,
            "POST",
            &format!("/v1/deployments/{project_id}/promote"),
            &tok_a,
            Some("k-p2"),
            Some(json!({ "image_digest": digest_b })),
        )
        .await;
        assert_eq!(st_p2, StatusCode::ACCEPTED);
        let job2_id = Uuid::parse_str(p2["job_id"].as_str().unwrap()).unwrap();
        state
            .control_store
            .lock()
            .await
            .record_deployment_completion(
                job2_id,
                false,
                None,
                false,
                Some("health check failed"),
                "2026-01-01T00:02:00Z",
            )
            .unwrap();

        let (_, det) = req_json(
            &app,
            "GET",
            &format!("/v1/deployments/{project_id}"),
            &tok_a,
            None,
            None,
        )
        .await;
        assert_eq!(det["project"]["active_revision_number"], 1);
        assert_eq!(det["project"]["state"], "ready");
    }
}

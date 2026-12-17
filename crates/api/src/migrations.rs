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
use fusionpanel_agent_protocol::{
    MigrationCutoverPayload, MigrationOperationResult, MigrationRollbackPayload,
    MigrationStagePayload, Operation, Request,
};
use fusionpanel_control_store::{NewMigrationPlanSpec, StoreError};
use fusionpanel_jobs::{Job, JobState};
use identity::Permission;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateMigrationPlanRequest {
    #[serde(default)]
    node_id: Option<Uuid>,
    source_profile: String,
    domain: String,
    database_name: String,
    expected_sha256: String,
    #[serde(default)]
    preflight: serde_json::Value,
    #[serde(default)]
    unsupported_count: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PlanRevisionRequest {
    expected_revision: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StageMigrationRequest {
    expected_revision: u64,
    source_archive_path: String,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/migrations", get(list_plans).post(create_plan))
        .route("/api/v1/migrations", get(list_plans).post(create_plan))
        .route("/v1/migrations/{id}/approve", post(approve_plan))
        .route("/api/v1/migrations/{id}/approve", post(approve_plan))
        .route("/v1/migrations/{id}/stage", post(stage_plan))
        .route("/api/v1/migrations/{id}/stage", post(stage_plan))
        .route("/v1/migrations/{id}/cutover", post(cutover_plan))
        .route("/api/v1/migrations/{id}/cutover", post(cutover_plan))
        .route("/v1/migrations/{id}/rollback", post(rollback_plan))
        .route("/api/v1/migrations/{id}/rollback", post(rollback_plan))
}

async fn list_plans(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let plans = state
        .control_store
        .lock()
        .await
        .list_migration_plans(context.tenant_id.to_uuid())
        .map_err(map_store_error)?;
    Ok(Json(json!({ "plans": plans })))
}

async fn create_plan(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<CreateMigrationPlanRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    if body.expected_sha256.len() != 64
        || !body.expected_sha256.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(bad_request("expected_sha256 must be 64 hex characters"));
    }
    let node_id = match body.node_id {
        Some(id) => id,
        None => state
            .control_store
            .lock()
            .await
            .list_nodes()
            .map_err(map_store_error)?
            .into_iter()
            .next()
            .map(|n| n.node_id)
            .ok_or_else(|| bad_request("No registered node available"))?,
    };
    let plan = state
        .control_store
        .lock()
        .await
        .create_migration_plan(
            NewMigrationPlanSpec {
                tenant_id: context.tenant_id.to_uuid(),
                node_id,
                source_profile: body.source_profile.trim().to_string(),
                domain: body.domain.trim().to_ascii_lowercase(),
                database_name: body.database_name.trim().to_string(),
                expected_sha256: body.expected_sha256,
                preflight: body.preflight,
                unsupported_count: body.unsupported_count,
            },
            &Utc::now().to_rfc3339(),
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "plan": plan }))))
}

async fn approve_plan(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<PlanRevisionRequest>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let plan_id = Uuid::parse_str(&id).map_err(|_| bad_request("Invalid plan UUID"))?;
    let plan = state
        .control_store
        .lock()
        .await
        .approve_migration_plan(
            plan_id,
            context.tenant_id.to_uuid(),
            body.expected_revision,
            &Utc::now().to_rfc3339(),
        )
        .map_err(map_store_error)?;
    Ok(Json(json!({ "plan": plan })))
}

async fn stage_plan(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<StageMigrationRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let plan_id = Uuid::parse_str(&id).map_err(|_| bad_request("Invalid plan UUID"))?;
    let tenant_id = context.tenant_id.to_uuid();

    let existing = state
        .control_store
        .lock()
        .await
        .get_migration_plan(plan_id, tenant_id)
        .map_err(map_store_error)?
        .ok_or_else(not_found)?;
    if !existing.approved {
        return Err(conflict(
            "Migration plan requires explicit approval before staging",
        ));
    }

    let payload = MigrationStagePayload {
        plan_id,
        domain: existing.domain.clone(),
        source_archive_path: body.source_archive_path,
        expected_sha256: existing.expected_sha256.clone(),
        target_document_root: format!("/srv/fusionpanel/sites/{}/migrated", existing.domain),
        target_database_name: existing.database_name.clone(),
    };
    let req = Request {
        version: 1,
        request_id: Uuid::new_v4(),
        operation: Operation::MigrationStage(payload),
    };
    req.validate()
        .map_err(|_| bad_request("Invalid migration stage payload"))?;
    let req_val = serde_json::to_value(&req).map_err(|_| node_jobs::internal_error())?;
    let job_id_str = state
        .jobs_store
        .lock()
        .await
        .create("agent_operation", &req_val)
        .map_err(node_jobs::map_job_error)?;
    let job_id = Uuid::parse_str(&job_id_str).map_err(|_| node_jobs::internal_error())?;

    let plan = state
        .control_store
        .lock()
        .await
        .transition_migration_plan(
            plan_id,
            tenant_id,
            Some(body.expected_revision),
            true,
            "staging",
            "staging_queued",
            Some(job_id),
            None,
            &Utc::now().to_rfc3339(),
        )
        .map_err(map_store_error)?;

    Ok((
        StatusCode::ACCEPTED,
        Json(json!({ "plan": plan, "job_id": job_id })),
    ))
}

async fn cutover_plan(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<PlanRevisionRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let plan_id = Uuid::parse_str(&id).map_err(|_| bad_request("Invalid plan UUID"))?;
    let tenant_id = context.tenant_id.to_uuid();

    let existing = state
        .control_store
        .lock()
        .await
        .get_migration_plan(plan_id, tenant_id)
        .map_err(map_store_error)?
        .ok_or_else(not_found)?;
    if existing.state != "staged" {
        return Err(conflict("Migration plan must be staged before cutover"));
    }

    let req = Request {
        version: 1,
        request_id: Uuid::new_v4(),
        operation: Operation::MigrationCutover(MigrationCutoverPayload {
            plan_id,
            domain: existing.domain.clone(),
            target_document_root: format!("/srv/fusionpanel/sites/{}/migrated", existing.domain),
            previous_document_root: format!("/srv/fusionpanel/sites/{}/source", existing.domain),
        }),
    };
    let req_val = serde_json::to_value(&req).map_err(|_| node_jobs::internal_error())?;
    let job_id_str = state
        .jobs_store
        .lock()
        .await
        .create("agent_operation", &req_val)
        .map_err(node_jobs::map_job_error)?;
    let job_id = Uuid::parse_str(&job_id_str).map_err(|_| node_jobs::internal_error())?;

    let plan = state
        .control_store
        .lock()
        .await
        .transition_migration_plan(
            plan_id,
            tenant_id,
            Some(body.expected_revision),
            true,
            "cutting_over",
            "cutover_queued",
            Some(job_id),
            None,
            &Utc::now().to_rfc3339(),
        )
        .map_err(map_store_error)?;

    Ok((
        StatusCode::ACCEPTED,
        Json(json!({ "plan": plan, "job_id": job_id })),
    ))
}

async fn rollback_plan(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<PlanRevisionRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let plan_id = Uuid::parse_str(&id).map_err(|_| bad_request("Invalid plan UUID"))?;
    let tenant_id = context.tenant_id.to_uuid();

    let existing = state
        .control_store
        .lock()
        .await
        .get_migration_plan(plan_id, tenant_id)
        .map_err(map_store_error)?
        .ok_or_else(not_found)?;

    let req = Request {
        version: 1,
        request_id: Uuid::new_v4(),
        operation: Operation::MigrationRollback(MigrationRollbackPayload {
            plan_id,
            domain: existing.domain.clone(),
            previous_document_root: format!("/srv/fusionpanel/sites/{}/source", existing.domain),
        }),
    };
    let req_val = serde_json::to_value(&req).map_err(|_| node_jobs::internal_error())?;
    let job_id_str = state
        .jobs_store
        .lock()
        .await
        .create("agent_operation", &req_val)
        .map_err(node_jobs::map_job_error)?;
    let job_id = Uuid::parse_str(&job_id_str).map_err(|_| node_jobs::internal_error())?;

    let plan = state
        .control_store
        .lock()
        .await
        .transition_migration_plan(
            plan_id,
            tenant_id,
            Some(body.expected_revision),
            false,
            "rolled_back",
            "rollback_requested",
            Some(job_id),
            Some("rolled back by operator"),
            &Utc::now().to_rfc3339(),
        )
        .map_err(map_store_error)?;

    Ok((
        StatusCode::ACCEPTED,
        Json(json!({ "plan": plan, "job_id": job_id })),
    ))
}

pub(super) async fn record_completion(
    state: &AppState,
    job: &Job,
    raw_result: Option<&serde_json::Value>,
) -> Result<(), ErrorResponse> {
    let Ok(job_uuid) = Uuid::parse_str(&job.id) else {
        return Ok(());
    };
    let parsed =
        raw_result.and_then(|v| serde_json::from_value::<MigrationOperationResult>(v.clone()).ok());
    let succeeded = matches!(job.state, JobState::Succeeded);
    let checkpoint = parsed.as_ref().map(|r| r.checkpoint.as_str());
    let rolled_back = parsed.as_ref().map(|r| r.rolled_back).unwrap_or(false);
    let error_text = if succeeded {
        None
    } else {
        job.error_text.as_deref().or(Some("Migration step failed"))
    };
    state
        .control_store
        .lock()
        .await
        .complete_migration_job(
            job_uuid,
            succeeded,
            checkpoint,
            rolled_back,
            error_text,
            &Utc::now().to_rfc3339(),
        )
        .map_err(|_| node_jobs::internal_error())?;
    Ok(())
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
            message: "Migration plan not found",
        },
    }
}

fn conflict(message: &'static str) -> ErrorResponse {
    ErrorResponse {
        error: ErrorDetail {
            code: "conflict",
            message,
        },
    }
}

fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::NotFound(_) => not_found(),
        StoreError::Conflict { .. } => conflict("Migration plan revision conflict"),
        StoreError::WebsiteConflict => conflict("Migration plan requires explicit approval"),
        _ => node_jobs::internal_error(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jobs_backend::ApiJobs as JobStore;
    use axum::{body::Body, http::Request as HttpRequest};
    use fusionpanel_control_store::ControlStore;
    use http_body_util::BodyExt;
    use identity::{Role, RoleBinding, Scope, Session, SqliteIdentityStore, TenantId, User};
    use std::sync::Arc;
    use tokio::sync::Mutex;
    use tower::ServiceExt;

    #[tokio::test]
    async fn migration_routes_enforce_approval_boundary_and_stale_revision() {
        let state = AppState {
            billing_backend: crate::billing_backend::BillingBackend::Sqlite,
            admin_token: Arc::new("test-admin-token".to_string()),
            identity_store: Arc::new(Mutex::new(SqliteIdentityStore::in_memory().unwrap())),
            control_store: Arc::new(Mutex::new(ControlStore::new_in_memory().unwrap())),
            jobs_store: Arc::new(Mutex::new(JobStore::in_memory().unwrap())),
            frontend_dir: None,
            metrics_store: crate::metrics::shared_store(),
            alerts_store: crate::alerts::test_store(),
        };
        let tenant_id = Uuid::new_v4();
        let node_id = Uuid::new_v4();
        state
            .control_store
            .lock()
            .await
            .register_node(node_id, "mig-node", "hash-mig", "2026-12-05T00:00:00Z")
            .unwrap();
        let user = User::new(
            "mig-admin".to_string(),
            "mig@example.test".to_string(),
            "hash".to_string(),
        )
        .unwrap();
        let tid = TenantId::from(tenant_id);
        let sess = Session::new(user.id(), tid, 3600, 1800).unwrap();
        let token = sess.id().to_string();
        {
            let id_store = state.identity_store.lock().await;
            id_store.create_user(&user).unwrap();
            id_store
                .save_role_binding(&RoleBinding {
                    user_id: user.id(),
                    role: Role::tenant_admin(),
                    scope: Scope::Tenant { tenant_id: tid },
                })
                .unwrap();
            id_store.save_session(&sess).unwrap();
        }

        let router = crate::app(state);
        let create = router
            .clone()
            .oneshot(
                HttpRequest::builder()
                    .method("POST")
                    .uri("/v1/migrations")
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "node_id": node_id,
                            "source_profile": "cloudpanel_2_x",
                            "domain": "mig.example.test",
                            "database_name": "migdb",
                            "expected_sha256": "a".repeat(64),
                            "preflight": {"can_proceed": true},
                            "unsupported_count": 1
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(create.status(), StatusCode::CREATED);
        let created_json: serde_json::Value =
            serde_json::from_slice(&create.into_body().collect().await.unwrap().to_bytes())
                .unwrap();
        let plan_id = created_json["plan"]["plan_id"]
            .as_str()
            .unwrap()
            .to_string();

        // Staging unapproved plan must conflict (409)
        let unapproved = router
            .clone()
            .oneshot(
                HttpRequest::builder()
                    .method("POST")
                    .uri(format!("/v1/migrations/{plan_id}/stage"))
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"expected_revision":1,"source_archive_path":"/tmp/export.tar.gz"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unapproved.status(), StatusCode::CONFLICT);

        // Approve -> rev 2, then stage with rev 2 -> 202
        let approve = router
            .clone()
            .oneshot(
                HttpRequest::builder()
                    .method("POST")
                    .uri(format!("/v1/migrations/{plan_id}/approve"))
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"expected_revision":1}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(approve.status(), StatusCode::OK);

        let stage = router
            .oneshot(
                HttpRequest::builder()
                    .method("POST")
                    .uri(format!("/v1/migrations/{plan_id}/stage"))
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"expected_revision":2,"source_archive_path":"/tmp/export.tar.gz"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(stage.status(), StatusCode::ACCEPTED);
    }
}

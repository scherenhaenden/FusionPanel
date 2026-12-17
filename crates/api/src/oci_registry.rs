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
use fusionpanel_control_store::{NewOciArtifactSpec, NewOciRepositorySpec, StoreError};
use identity::Permission;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateRepoRequest {
    name: String,
    #[serde(default)]
    pull_through_upstream: Option<String>,
    #[serde(default = "default_true")]
    require_cosign: bool,
    #[serde(default = "default_true")]
    block_critical_cves: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PushArtifactRequest {
    tag: String,
    digest_sha256: String,
    cosign_signed: bool,
    #[serde(default)]
    cosign_key_id: Option<String>,
    #[serde(default)]
    critical_cves: u32,
    #[serde(default)]
    high_cves: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AdmissionCheckRequest {
    digest_sha256: String,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/registry/repos", get(list_repos).post(create_repo))
        .route("/v1/registry/repos/{id}/artifacts", post(push_artifact))
        .route(
            "/v1/registry/repos/{id}/admission-check",
            post(admission_check),
        )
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
            message: "OCI repository or artifact not found",
        },
    }
}

fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::Parse(_) => bad_request("Invalid OCI registry request"),
        StoreError::NotFound(_) => not_found(),
        _ => node_jobs::internal_error(),
    }
}

async fn list_repos(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let repos = state
        .control_store
        .lock()
        .await
        .list_oci_repositories(tenant)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "repositories": repos })))
}

async fn create_repo(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<CreateRepoRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let repo = state
        .control_store
        .lock()
        .await
        .create_oci_repository(
            NewOciRepositorySpec {
                tenant_id: tenant,
                name: body.name,
                pull_through_upstream: body.pull_through_upstream,
                require_cosign: body.require_cosign,
                block_critical_cves: body.block_critical_cves,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "repository": repo }))))
}

async fn push_artifact(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<PushArtifactRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let artifact = state
        .control_store
        .lock()
        .await
        .push_and_sign_oci_artifact(
            NewOciArtifactSpec {
                tenant_id: tenant,
                repository_id: id,
                tag: body.tag,
                digest_sha256: body.digest_sha256,
                cosign_signed: body.cosign_signed,
                cosign_key_id: body.cosign_key_id,
                critical_cves: body.critical_cves,
                high_cves: body.high_cves,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "artifact": artifact }))))
}

async fn admission_check(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<AdmissionCheckRequest>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let decision = state
        .control_store
        .lock()
        .await
        .evaluate_oci_admission(tenant, id, &body.digest_sha256)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "decision": decision })))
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
            format!("oci-test-{}", Uuid::new_v4()),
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
    async fn oci_registry_routes_enforce_cosign_and_cve_policy() {
        let state = test_state();
        let tenant_id = Uuid::new_v4();
        let session_id = create_session(&state, tenant_id, Role::tenant_admin()).await;
        let router = app(state);

        let repo_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/registry/repos")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "name": "platform/worker",
                            "pull_through_upstream": "ghcr.io",
                            "require_cosign": true,
                            "block_critical_cves": true
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(repo_res.status(), StatusCode::CREATED);
        let r_bytes = axum::body::to_bytes(repo_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let r_json: Value = serde_json::from_slice(&r_bytes).unwrap();
        let repo_id = r_json["repository"]["id"].as_str().unwrap();

        let digest = format!("sha256:{}", "e".repeat(64));
        let push_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/registry/repos/{repo_id}/artifacts"))
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "tag": "v2.5.0",
                            "digest_sha256": digest,
                            "cosign_signed": true,
                            "cosign_key_id": "cosign-1",
                            "critical_cves": 0,
                            "high_cves": 0
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(push_res.status(), StatusCode::CREATED);

        let check_res = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/registry/repos/{repo_id}/admission-check"))
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(json!({ "digest_sha256": digest }).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(check_res.status(), StatusCode::OK);
        let c_bytes = axum::body::to_bytes(check_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let c_json: Value = serde_json::from_slice(&c_bytes).unwrap();
        assert_eq!(c_json["decision"]["allowed"], true);
    }
}

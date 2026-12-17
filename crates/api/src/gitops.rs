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
use fusionpanel_control_store::{NewGitOpsAppSpec, StoreError};
use identity::Permission;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateGitOpsAppRequest {
    name: String,
    repo_url: String,
    target_revision: String,
    #[serde(default = "default_true")]
    auto_heal: bool,
    #[serde(default)]
    canary_weight_pct: u32,
    #[serde(default = "default_max_5xx")]
    max_5xx_rate_pct: u32,
}

fn default_true() -> bool {
    true
}
fn default_max_5xx() -> u32 {
    2
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReconcileGitOpsRequest {
    observed_revision: String,
    observed_5xx_rate_pct: u32,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/gitops/apps", get(list_apps).post(create_app))
        .route("/v1/gitops/apps/{id}/reconcile", post(reconcile_app))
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
            message: "GitOps application not found",
        },
    }
}

fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::Parse(_) => bad_request("Invalid GitOps request"),
        StoreError::NotFound(_) => not_found(),
        _ => node_jobs::internal_error(),
    }
}

async fn list_apps(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let apps = state
        .control_store
        .lock()
        .await
        .list_gitops_apps(tenant)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "apps": apps })))
}

async fn create_app(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<CreateGitOpsAppRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let app = state
        .control_store
        .lock()
        .await
        .create_gitops_app(
            NewGitOpsAppSpec {
                tenant_id: tenant,
                name: body.name,
                repo_url: body.repo_url,
                target_revision: body.target_revision,
                auto_heal: body.auto_heal,
                canary_weight_pct: body.canary_weight_pct,
                max_5xx_rate_pct: body.max_5xx_rate_pct,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "app": app }))))
}

async fn reconcile_app(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<ReconcileGitOpsRequest>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let (run, app) = state
        .control_store
        .lock()
        .await
        .reconcile_gitops_app(
            tenant,
            id,
            &body.observed_revision,
            body.observed_5xx_rate_pct,
            &now,
        )
        .map_err(map_store_error)?;
    Ok(Json(json!({ "run": run, "app": app })))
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
            format!("gitops-test-{}", Uuid::new_v4()),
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
    async fn gitops_routes_auto_heal_and_rollback_canary_on_5xx_spike() {
        let state = test_state();
        let tenant_id = Uuid::new_v4();
        let session_id = create_session(&state, tenant_id, Role::tenant_admin()).await;
        let router = app(state);

        let create_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/gitops/apps")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "name": "web-canary",
                            "repo_url": "https://git.example.net/web",
                            "target_revision": "v2.6.0",
                            "auto_heal": true,
                            "canary_weight_pct": 25,
                            "max_5xx_rate_pct": 2
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(create_res.status(), StatusCode::CREATED);
        let c_bytes = axum::body::to_bytes(create_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let c_json: Value = serde_json::from_slice(&c_bytes).unwrap();
        let app_id = c_json["app"]["id"].as_str().unwrap();

        let rec_res = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/gitops/apps/{app_id}/reconcile"))
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "observed_revision": "v2.5.8",
                            "observed_5xx_rate_pct": 6
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(rec_res.status(), StatusCode::OK);
        let r_bytes = axum::body::to_bytes(rec_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let r_json: Value = serde_json::from_slice(&r_bytes).unwrap();
        assert_eq!(r_json["run"]["auto_healed"], true);
        assert_eq!(r_json["run"]["canary_rolled_back"], true);
        assert_eq!(r_json["app"]["canary_weight_pct"], 0);
    }
}

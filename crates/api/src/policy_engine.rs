#![forbid(unsafe_code)]

use super::{
    node_jobs,
    websites::{require_website_permission, website_authorization_context},
    AppState, ErrorDetail, ErrorResponse,
};
use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    routing::{get, post},
    Json, Router,
};
use chrono::Utc;
use fusionpanel_control_store::{
    NewAdmissionPolicySpec, PolicyEnforcement, PolicyLanguage, StoreError,
};
use identity::Permission;
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpsertAdmissionPolicyRequest {
    name: String,
    language: PolicyLanguage,
    enforcement: PolicyEnforcement,
    target_surface: String,
    expression: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EvaluateAdmissionPolicyRequest {
    policy_id: Uuid,
    surface: String,
    #[serde(default)]
    input: Value,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/v1/policy/admission",
            get(list_policies).post(upsert_policy),
        )
        .route("/v1/policy/evaluate", post(evaluate_policy))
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
            message: "Admission policy not found",
        },
    }
}

fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::Parse(_) => bad_request("Invalid admission policy request"),
        StoreError::NotFound(_) => not_found(),
        _ => node_jobs::internal_error(),
    }
}

async fn list_policies(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let policies = state
        .control_store
        .lock()
        .await
        .list_admission_policies(tenant)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "policies": policies })))
}

async fn upsert_policy(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<UpsertAdmissionPolicyRequest>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let policy = state
        .control_store
        .lock()
        .await
        .upsert_admission_policy(
            NewAdmissionPolicySpec {
                tenant_id: tenant,
                name: body.name,
                language: body.language,
                enforcement: body.enforcement,
                target_surface: body.target_surface,
                expression: body.expression,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "policy": policy }))))
}

async fn evaluate_policy(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<EvaluateAdmissionPolicyRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let evaluation = state
        .control_store
        .lock()
        .await
        .evaluate_admission_policy(tenant, body.policy_id, &body.surface, &body.input, &now)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "evaluation": evaluation })))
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
            format!("policy-test-{}", Uuid::new_v4()),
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
    async fn policy_admission_routes_support_dry_run_and_enforce() {
        let state = test_state();
        let tenant_id = Uuid::new_v4();
        let session_id = create_session(&state, tenant_id, Role::tenant_admin()).await;
        let router = app(state);

        let create_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/policy/admission")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "name": "gitops-no-latest-tag",
                            "language": "cel",
                            "enforcement": "enforce",
                            "target_surface": "gitops",
                            "expression": "input.tag != \"latest\""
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
        let policy_id = c_json["policy"]["id"].as_str().unwrap();

        let list_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/v1/policy/admission")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(list_res.status(), StatusCode::OK);

        let eval_res = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/policy/evaluate")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "policy_id": policy_id,
                            "surface": "gitops",
                            "input": { "tag": "latest" }
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(eval_res.status(), StatusCode::OK);
        let e_bytes = axum::body::to_bytes(eval_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let e_json: Value = serde_json::from_slice(&e_bytes).unwrap();
        assert_eq!(e_json["evaluation"]["violated"], true);
        assert_eq!(e_json["evaluation"]["allowed"], false);
    }
}

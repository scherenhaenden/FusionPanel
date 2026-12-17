#![forbid(unsafe_code)]

use super::{
    node_jobs,
    websites::{require_website_permission, website_authorization_context},
    AppState, ErrorDetail, ErrorResponse,
};
use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    routing::get,
    Json, Router,
};
use chrono::Utc;
use fusionpanel_control_store::{
    ComplianceFramework, ControlEvalStatus, NewComplianceControlEvalSpec, StoreError,
};
use identity::Permission;
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecordControlEvalRequest {
    framework: ComplianceFramework,
    control_code: String,
    title: String,
    status: ControlEvalStatus,
    evidence_summary: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GenerateBundleRequest {
    framework: ComplianceFramework,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/v1/compliance-auto/controls",
            get(list_controls).post(record_control_eval),
        )
        .route(
            "/v1/compliance-auto/bundles",
            get(list_bundles).post(generate_bundle),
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

fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::Parse(_) => bad_request("Invalid compliance evaluation or bundle request"),
        _ => node_jobs::internal_error(),
    }
}

async fn list_controls(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let controls = state
        .control_store
        .lock()
        .await
        .list_compliance_control_evals(tenant, None)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "controls": controls })))
}

async fn record_control_eval(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<RecordControlEvalRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let evaluation = state
        .control_store
        .lock()
        .await
        .record_compliance_control_eval(
            NewComplianceControlEvalSpec {
                tenant_id: tenant,
                framework: body.framework,
                control_code: body.control_code,
                title: body.title,
                status: body.status,
                evidence_summary: body.evidence_summary,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::OK, Json(json!({ "control": evaluation }))))
}

async fn list_bundles(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let bundles = state
        .control_store
        .lock()
        .await
        .list_compliance_evidence_bundles(tenant)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "bundles": bundles })))
}

async fn generate_bundle(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<GenerateBundleRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let bundle = state
        .control_store
        .lock()
        .await
        .generate_compliance_evidence_bundle(tenant, body.framework, &now)
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "bundle": bundle }))))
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
            format!("comp-test-{}", Uuid::new_v4()),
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
    async fn compliance_auto_routes_evaluate_controls_and_sign_bundle() {
        let state = test_state();
        let tenant_id = Uuid::new_v4();
        let session_id = create_session(&state, tenant_id, Role::tenant_admin()).await;
        let router = app(state);

        let eval_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/compliance-auto/controls")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "framework": "iso27001",
                            "control_code": "A.8.24",
                            "title": "Use of cryptography",
                            "status": "pass",
                            "evidence_summary": "mTLS enforced across mesh"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(eval_res.status(), StatusCode::OK);

        let bundle_res = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/compliance-auto/bundles")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(json!({ "framework": "iso27001" }).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bundle_res.status(), StatusCode::CREATED);
        let bytes = axum::body::to_bytes(bundle_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let body: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["bundle"]["passing_count"], 1);
        assert_eq!(body["bundle"]["bundle_sha256"].as_str().unwrap().len(), 64);
    }
}

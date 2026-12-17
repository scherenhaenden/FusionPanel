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
use fusionpanel_control_store::{IacEngine, NewIacResourceSpec, StoreError};
use identity::Permission;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ApplyIacResourceRequest {
    engine: String,
    resource_kind: String,
    resource_name: String,
    api_version: String,
    desired_spec_hash: String,
    #[serde(default)]
    auto_reconcile: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DetectIacDriftRequest {
    observed_spec_hash: String,
    #[serde(default)]
    apply_fix: bool,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/v1/iac/resources",
            get(list_resources).post(apply_resource),
        )
        .route("/v1/iac/resources/{id}/drift", post(detect_drift))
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
            message: "IaC resource not found",
        },
    }
}

fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::Parse(_) => bad_request("Invalid IaC resource request"),
        StoreError::NotFound(_) => not_found(),
        _ => node_jobs::internal_error(),
    }
}

async fn list_resources(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let resources = state
        .control_store
        .lock()
        .await
        .list_iac_resources(tenant)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "resources": resources })))
}

async fn apply_resource(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ApplyIacResourceRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let engine = IacEngine::parse(&body.engine).map_err(map_store_error)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let resource = state
        .control_store
        .lock()
        .await
        .apply_iac_resource_v3(
            NewIacResourceSpec {
                tenant_id: tenant,
                engine,
                resource_kind: body.resource_kind,
                resource_name: body.resource_name,
                api_version: body.api_version,
                desired_spec_hash: body.desired_spec_hash,
                auto_reconcile: body.auto_reconcile,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "resource": resource }))))
}

async fn detect_drift(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<DetectIacDriftRequest>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let (drift, resource) = state
        .control_store
        .lock()
        .await
        .detect_iac_drift(tenant, id, &body.observed_spec_hash, body.apply_fix, &now)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "drift": drift, "resource": resource })))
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
            format!("iac-test-{}", Uuid::new_v4()),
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
    async fn iac_routes_apply_list_and_reconcile_drift() {
        let state = test_state();
        let tenant_id = Uuid::new_v4();
        let session_id = create_session(&state, tenant_id, Role::tenant_admin()).await;
        let router = app(state);

        let create_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/iac/resources")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "engine": "open_tofu",
                            "resource_kind": "fusionpanel_site",
                            "resource_name": "edge-prod",
                            "api_version": "v3.1",
                            "desired_spec_hash": "sha256:v3-desired",
                            "auto_reconcile": false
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
        let res_id = c_json["resource"]["id"].as_str().unwrap();
        assert_eq!(c_json["resource"]["parity_v3_covered"], true);

        let list_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/v1/iac/resources")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(list_res.status(), StatusCode::OK);
        let l_bytes = axum::body::to_bytes(list_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let l_json: Value = serde_json::from_slice(&l_bytes).unwrap();
        assert_eq!(l_json["resources"].as_array().unwrap().len(), 1);

        let drift_res = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/iac/resources/{res_id}/drift"))
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "observed_spec_hash": "sha256:drifted",
                            "apply_fix": true
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(drift_res.status(), StatusCode::OK);
        let d_bytes = axum::body::to_bytes(drift_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let d_json: Value = serde_json::from_slice(&d_bytes).unwrap();
        assert_eq!(d_json["drift"]["drift_detected"], true);
        assert_eq!(d_json["drift"]["applied"], true);
        assert_eq!(d_json["resource"]["live_spec_hash"], "sha256:v3-desired");
        assert_eq!(d_json["resource"]["generation"], 2);
    }
}

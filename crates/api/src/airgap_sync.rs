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
use fusionpanel_control_store::{NewAirgapBundleSpec, StoreError};
use identity::Permission;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExportAirgapBundleRequest {
    bundle_name: String,
    source_cluster: String,
    target_cluster: String,
    payload_json: String,
    signing_key_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ImportAirgapBundleRequest {
    observed_payload_sha256: String,
    observed_signature_sha256: String,
    imported_by_node: String,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/airgap/bundles", get(list_bundles).post(export_bundle))
        .route("/v1/airgap/bundles/{id}/import", post(import_bundle))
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
            message: "Air-gapped bundle not found",
        },
    }
}

fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::Parse(_) => bad_request("Invalid air-gapped bundle request"),
        StoreError::NotFound(_) => not_found(),
        _ => node_jobs::internal_error(),
    }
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
        .list_airgap_bundles(tenant)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "bundles": bundles })))
}

async fn export_bundle(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ExportAirgapBundleRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let bundle = state
        .control_store
        .lock()
        .await
        .export_airgap_bundle(
            NewAirgapBundleSpec {
                tenant_id: tenant,
                bundle_name: body.bundle_name,
                source_cluster: body.source_cluster,
                target_cluster: body.target_cluster,
                payload_json: body.payload_json,
                signing_key_id: body.signing_key_id,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "bundle": bundle }))))
}

async fn import_bundle(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<ImportAirgapBundleRequest>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let (receipt, bundle) = state
        .control_store
        .lock()
        .await
        .import_airgap_bundle(
            tenant,
            id,
            &body.observed_payload_sha256,
            &body.observed_signature_sha256,
            &body.imported_by_node,
            &now,
        )
        .map_err(map_store_error)?;
    Ok(Json(json!({ "receipt": receipt, "bundle": bundle })))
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
            format!("airgap-test-{}", Uuid::new_v4()),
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
    async fn airgap_routes_export_list_and_import_signed_bundle() {
        let state = test_state();
        let tenant_id = Uuid::new_v4();
        let session_id = create_session(&state, tenant_id, Role::tenant_admin()).await;
        let router = app(state);

        let create_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/airgap/bundles")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "bundle_name": "sovereign-site-bundle",
                            "source_cluster": "hub-eu-1",
                            "target_cluster": "bunker-ch-1",
                            "payload_json": "{\"domain\":\"sovereign.example.test\"}",
                            "signing_key_id": "hsm-key-01"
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
        let bundle_id = c_json["bundle"]["id"].as_str().unwrap();
        let payload_sha256 = c_json["bundle"]["payload_sha256"].as_str().unwrap();
        let signature_sha256 = c_json["bundle"]["signature_sha256"].as_str().unwrap();

        let list_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/v1/airgap/bundles")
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
        assert_eq!(l_json["bundles"].as_array().unwrap().len(), 1);

        let import_res = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/airgap/bundles/{bundle_id}/import"))
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "observed_payload_sha256": payload_sha256,
                            "observed_signature_sha256": signature_sha256,
                            "imported_by_node": "bunker-node-01"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(import_res.status(), StatusCode::OK);
        let i_bytes = axum::body::to_bytes(import_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let i_json: Value = serde_json::from_slice(&i_bytes).unwrap();
        assert_eq!(i_json["receipt"]["status"], "applied");
        assert_eq!(i_json["bundle"]["imported"], true);
    }
}

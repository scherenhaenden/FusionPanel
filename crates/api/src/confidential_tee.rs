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
use fusionpanel_control_store::{NewConfidentialEnclaveSpec, StoreError, TeeArchitecture};
use identity::Permission;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RegisterEnclaveRequest {
    name: String,
    architecture: TeeArchitecture,
    expected_measurement: String,
    sealed_secret_ref: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AttestEnclaveRequest {
    observed_measurement: String,
    quote_signature_valid: bool,
    tcb_version: String,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/v1/confidential/enclaves",
            get(list_enclaves).post(register_enclave),
        )
        .route(
            "/v1/confidential/enclaves/{id}/attest",
            post(attest_enclave),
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
            message: "Confidential TEE enclave not found",
        },
    }
}

fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::Parse(_) => bad_request("Invalid confidential TEE enclave request"),
        StoreError::NotFound(_) => not_found(),
        _ => node_jobs::internal_error(),
    }
}

async fn list_enclaves(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let enclaves = state
        .control_store
        .lock()
        .await
        .list_tee_enclaves(tenant)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "enclaves": enclaves })))
}

async fn register_enclave(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<RegisterEnclaveRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let enclave = state
        .control_store
        .lock()
        .await
        .register_tee_enclave(
            NewConfidentialEnclaveSpec {
                tenant_id: tenant,
                name: body.name,
                architecture: body.architecture,
                expected_measurement: body.expected_measurement,
                sealed_secret_ref: body.sealed_secret_ref,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "enclave": enclave }))))
}

async fn attest_enclave(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<AttestEnclaveRequest>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let (report, enclave) = state
        .control_store
        .lock()
        .await
        .verify_tee_attestation(
            tenant,
            id,
            &body.observed_measurement,
            body.quote_signature_valid,
            &body.tcb_version,
            &now,
        )
        .map_err(map_store_error)?;
    Ok(Json(json!({ "report": report, "enclave": enclave })))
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
            format!("tee-test-{}", Uuid::new_v4()),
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
    async fn confidential_tee_routes_register_list_and_attest_enclave() {
        let state = test_state();
        let tenant_id = Uuid::new_v4();
        let session_id = create_session(&state, tenant_id, Role::tenant_admin()).await;
        let router = app(state);

        let create_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/confidential/enclaves")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "name": "tdx-ledger-enclave",
                            "architecture": "intel_tdx",
                            "expected_measurement": "mrtd-abcdef123456",
                            "sealed_secret_ref": "kms://vault/ledger-key"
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
        let enclave_id = c_json["enclave"]["id"].as_str().unwrap();

        let list_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/v1/confidential/enclaves")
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
        assert_eq!(l_json["enclaves"].as_array().unwrap().len(), 1);

        let attest_res = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/confidential/enclaves/{enclave_id}/attest"))
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "observed_measurement": "mrtd-abcdef123456",
                            "quote_signature_valid": true,
                            "tcb_version": "2026.09"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(attest_res.status(), StatusCode::OK);
        let a_bytes = axum::body::to_bytes(attest_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let a_json: Value = serde_json::from_slice(&a_bytes).unwrap();
        assert_eq!(a_json["report"]["verified"], true);
        assert_eq!(a_json["report"]["secret_unsealed"], true);
        assert_eq!(a_json["enclave"]["attested"], true);
    }
}

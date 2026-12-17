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
use chrono::{Duration, Utc};
use fusionpanel_control_store::{NewBastionSessionSpec, NewSpiffeIdentitySpec, StoreError};
use identity::Permission;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RegisterSpiffeRequest {
    spiffe_id: String,
    trust_domain: String,
    #[serde(default = "default_true")]
    mtls_enforced: bool,
    cert_serial: String,
    #[serde(default = "default_cert_ttl_hours")]
    ttl_hours: i64,
}

fn default_true() -> bool {
    true
}

fn default_cert_ttl_hours() -> i64 {
    24
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpsertHardwarePolicyRequest {
    require_fido2_for_root: bool,
    require_pkcs11_hsm: bool,
    #[serde(default)]
    allowed_aaguids: Vec<String>,
    #[serde(default = "default_max_ttl")]
    max_session_ttl_seconds: u32,
}

fn default_max_ttl() -> u32 {
    900
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IssueBastionRequest {
    operator_id: String,
    target_node_id: Uuid,
    reason: String,
    ttl_seconds: u32,
    hardware_verified: bool,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/v1/zero-trust/identities",
            get(list_identities).post(register_identity),
        )
        .route(
            "/v1/zero-trust/identities/{id}/revoke",
            post(revoke_identity),
        )
        .route(
            "/v1/zero-trust/hardware-policy",
            get(get_hardware_policy).put(upsert_hardware_policy),
        )
        .route(
            "/v1/zero-trust/bastion/sessions",
            get(list_bastion_sessions).post(issue_bastion_session),
        )
        .route(
            "/v1/zero-trust/bastion/sessions/{id}/revoke",
            post(revoke_bastion_session),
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
            message: "Zero-Trust resource not found",
        },
    }
}

fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::Parse(_) => bad_request("Zero-Trust policy validation failed"),
        StoreError::NotFound(_) => not_found(),
        _ => node_jobs::internal_error(),
    }
}

async fn list_identities(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let identities = state
        .control_store
        .lock()
        .await
        .list_spiffe_identities(tenant)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "identities": identities })))
}

async fn register_identity(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<RegisterSpiffeRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    if body.ttl_hours <= 0 || body.ttl_hours > 8760 {
        return Err(bad_request("ttl_hours must be between 1 and 8760"));
    }
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now();
    let expires_at = (now + Duration::hours(body.ttl_hours)).to_rfc3339();
    let identity = state
        .control_store
        .lock()
        .await
        .register_spiffe_identity(
            NewSpiffeIdentitySpec {
                tenant_id: tenant,
                spiffe_id: body.spiffe_id,
                trust_domain: body.trust_domain,
                mtls_enforced: body.mtls_enforced,
                cert_serial: body.cert_serial,
                expires_at,
            },
            &now.to_rfc3339(),
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "identity": identity }))))
}

async fn revoke_identity(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let identity = state
        .control_store
        .lock()
        .await
        .revoke_spiffe_identity(tenant, id)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "identity": identity })))
}

async fn get_hardware_policy(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let policy = state
        .control_store
        .lock()
        .await
        .get_hardware_auth_policy(tenant)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "policy": policy })))
}

async fn upsert_hardware_policy(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<UpsertHardwarePolicyRequest>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let policy = state
        .control_store
        .lock()
        .await
        .upsert_hardware_auth_policy(
            tenant,
            body.require_fido2_for_root,
            body.require_pkcs11_hsm,
            body.allowed_aaguids,
            body.max_session_ttl_seconds,
            &now,
        )
        .map_err(map_store_error)?;
    Ok(Json(json!({ "policy": policy })))
}

async fn list_bastion_sessions(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let sessions = state
        .control_store
        .lock()
        .await
        .list_bastion_sessions(tenant)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "sessions": sessions })))
}

async fn issue_bastion_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<IssueBastionRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now();
    let expires_at = (now + Duration::seconds(i64::from(body.ttl_seconds))).to_rfc3339();
    let session = state
        .control_store
        .lock()
        .await
        .issue_bastion_session(
            NewBastionSessionSpec {
                tenant_id: tenant,
                operator_id: body.operator_id,
                target_node_id: body.target_node_id,
                reason: body.reason,
                ttl_seconds: body.ttl_seconds,
                hardware_verified: body.hardware_verified,
                expires_at,
            },
            &now.to_rfc3339(),
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "session": session }))))
}

async fn revoke_bastion_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let session = state
        .control_store
        .lock()
        .await
        .revoke_bastion_session(tenant, id)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "session": session })))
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
            format!("zt-test-{}", Uuid::new_v4()),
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
    async fn zero_trust_routes_enforce_fido2_and_bastion_ttl() {
        let state = test_state();
        let tenant_id = Uuid::new_v4();
        let session_id = create_session(&state, tenant_id, Role::tenant_admin()).await;
        let router = app(state);

        // Configure FIDO2 policy
        let put_policy = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri("/v1/zero-trust/hardware-policy")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "require_fido2_for_root": true,
                            "require_pkcs11_hsm": false,
                            "allowed_aaguids": ["yubikey-5"],
                            "max_session_ttl_seconds": 600
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(put_policy.status(), StatusCode::OK);

        // Bastion without hardware verification -> 400
        let node_id = Uuid::new_v4();
        let denied = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/zero-trust/bastion/sessions")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "operator_id": "op-1",
                            "target_node_id": node_id,
                            "reason": "debug",
                            "ttl_seconds": 300,
                            "hardware_verified": false
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(denied.status(), StatusCode::BAD_REQUEST);

        // Bastion with hardware verification -> 201
        let allowed = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/zero-trust/bastion/sessions")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "operator_id": "op-1",
                            "target_node_id": node_id,
                            "reason": "debug",
                            "ttl_seconds": 300,
                            "hardware_verified": true
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(allowed.status(), StatusCode::CREATED);
        let bytes = axum::body::to_bytes(allowed.into_body(), 1024 * 64)
            .await
            .unwrap();
        let body: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["session"]["hardware_verified"], true);
    }
}

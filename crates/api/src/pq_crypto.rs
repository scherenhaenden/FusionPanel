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
use fusionpanel_control_store::{PqKemAlgorithm, StoreError};
use identity::Permission;
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpsertPqTlsPolicyRequest {
    kem_algorithm: PqKemAlgorithm,
    #[serde(default = "default_true")]
    require_hybrid_pq: bool,
    #[serde(default)]
    allow_classical_fallback: bool,
    #[serde(default = "default_tls_version")]
    min_tls_version: String,
}

fn default_true() -> bool {
    true
}

fn default_tls_version() -> String {
    "1.3".to_string()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RotatePqSpiffeCertRequest {
    spiffe_id: String,
    kem_algorithm: PqKemAlgorithm,
    previous_serial: String,
    new_serial: String,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/v1/pq/tls-policy",
            get(get_tls_policy).put(upsert_tls_policy),
        )
        .route(
            "/v1/pq/spiffe-rotations",
            get(list_spiffe_rotations).post(rotate_spiffe_cert),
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
            message: "Post-quantum TLS policy not found",
        },
    }
}

fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::Parse(_) => bad_request("Invalid post-quantum cryptography request"),
        StoreError::NotFound(_) => not_found(),
        _ => node_jobs::internal_error(),
    }
}

async fn get_tls_policy(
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
        .get_pq_tls_policy(tenant)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "policy": policy })))
}

async fn upsert_tls_policy(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<UpsertPqTlsPolicyRequest>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let policy = state
        .control_store
        .lock()
        .await
        .upsert_pq_tls_policy(
            tenant,
            body.kem_algorithm,
            body.require_hybrid_pq,
            body.allow_classical_fallback,
            &body.min_tls_version,
            &now,
        )
        .map_err(map_store_error)?;
    Ok(Json(json!({ "policy": policy })))
}

async fn list_spiffe_rotations(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let rotations = state
        .control_store
        .lock()
        .await
        .list_pq_cert_rotations(tenant)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "rotations": rotations })))
}

async fn rotate_spiffe_cert(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<RotatePqSpiffeCertRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let rotation = state
        .control_store
        .lock()
        .await
        .rotate_pq_spiffe_cert(
            tenant,
            &body.spiffe_id,
            body.kem_algorithm,
            &body.previous_serial,
            &body.new_serial,
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "rotation": rotation }))))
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
            format!("pq-test-{}", Uuid::new_v4()),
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
    async fn pq_crypto_routes_manage_hybrid_tls_policy_and_spiffe_rotations() {
        let state = test_state();
        let tenant_id = Uuid::new_v4();
        let session_id = create_session(&state, tenant_id, Role::tenant_admin()).await;
        let router = app(state);

        let put_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri("/v1/pq/tls-policy")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "kem_algorithm": "ml_kem1024_x25519",
                            "require_hybrid_pq": true,
                            "allow_classical_fallback": false,
                            "min_tls_version": "1.3"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(put_res.status(), StatusCode::OK);
        let p_bytes = axum::body::to_bytes(put_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let p_json: Value = serde_json::from_slice(&p_bytes).unwrap();
        assert_eq!(p_json["policy"]["kem_algorithm"], "ml_kem1024_x25519");
        assert_eq!(p_json["policy"]["require_hybrid_pq"], true);

        let get_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/v1/pq/tls-policy")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(get_res.status(), StatusCode::OK);

        let rot_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/pq/spiffe-rotations")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "spiffe_id": "spiffe://mesh.example.net/ns/prod/sa/gateway",
                            "kem_algorithm": "ml_kem1024_x25519",
                            "previous_serial": "1001",
                            "new_serial": "1002"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(rot_res.status(), StatusCode::CREATED);
        let r_bytes = axum::body::to_bytes(rot_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let r_json: Value = serde_json::from_slice(&r_bytes).unwrap();
        assert_eq!(r_json["rotation"]["hybrid_enforced"], true);

        let list_res = router
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/v1/pq/spiffe-rotations")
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
        assert_eq!(l_json["rotations"].as_array().unwrap().len(), 1);
    }
}

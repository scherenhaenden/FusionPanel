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
use fusionpanel_control_store::{NewImmutableOsProfileSpec, OsProvisionFormat, StoreError};
use identity::Permission;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateProfileRequest {
    name: String,
    image_uri: String,
    sha256: String,
    provision_format: OsProvisionFormat,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GenerateCloudInitRequest {
    profile_id: Uuid,
    hostname: String,
    mac_address: String,
    control_plane_url: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CompleteEnrollRequest {
    node_id: Uuid,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/v1/baremetal/profiles",
            get(list_profiles).post(create_profile),
        )
        .route(
            "/v1/baremetal/profiles/{id}/rollback",
            post(rollback_profile),
        )
        .route("/v1/baremetal/cloud-init", post(generate_cloud_init))
        .route("/v1/baremetal/enroll/{id}/complete", post(complete_enroll))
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
            message: "Bare-metal profile or enrollment not found",
        },
    }
}

fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::Parse(_) => bad_request("Invalid bare-metal profile or cloud-init request"),
        StoreError::NotFound(_) => not_found(),
        _ => node_jobs::internal_error(),
    }
}

async fn list_profiles(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let profiles = state
        .control_store
        .lock()
        .await
        .list_immutable_os_profiles(tenant)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "profiles": profiles })))
}

async fn create_profile(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<CreateProfileRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let profile = state
        .control_store
        .lock()
        .await
        .create_immutable_os_profile(
            NewImmutableOsProfileSpec {
                tenant_id: tenant,
                name: body.name,
                image_uri: body.image_uri,
                sha256: body.sha256,
                provision_format: body.provision_format,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "profile": profile }))))
}

async fn rollback_profile(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let profile = state
        .control_store
        .lock()
        .await
        .rollback_immutable_os_profile_slot(tenant, id, &now)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "profile": profile })))
}

async fn generate_cloud_init(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<GenerateCloudInitRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let enroll = state
        .control_store
        .lock()
        .await
        .generate_baremetal_enroll(
            tenant,
            body.profile_id,
            &body.hostname,
            &body.mac_address,
            &body.control_plane_url,
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "enrollment": enroll }))))
}

async fn complete_enroll(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<CompleteEnrollRequest>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let enroll = state
        .control_store
        .lock()
        .await
        .complete_baremetal_auto_enroll(tenant, id, body.node_id, &now)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "enrollment": enroll })))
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
            format!("bm-test-{}", Uuid::new_v4()),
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
    async fn baremetal_routes_provision_cloud_init_and_auto_enroll() {
        let state = test_state();
        let tenant_id = Uuid::new_v4();
        let session_id = create_session(&state, tenant_id, Role::tenant_admin()).await;
        let router = app(state);

        let prof_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/baremetal/profiles")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "name": "debian-immutable",
                            "image_uri": "oci://registry.example.net/os/debian:2.3",
                            "sha256": "b".repeat(64),
                            "provision_format": "cloud_init"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(prof_res.status(), StatusCode::CREATED);
        let prof_bytes = axum::body::to_bytes(prof_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let prof_json: Value = serde_json::from_slice(&prof_bytes).unwrap();
        let profile_id = prof_json["profile"]["id"].as_str().unwrap();

        let enroll_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/baremetal/cloud-init")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "profile_id": profile_id,
                            "hostname": "node-bm-01",
                            "mac_address": "00:11:22:33:44:55",
                            "control_plane_url": "https://cp.example.net"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(enroll_res.status(), StatusCode::CREATED);
        let enroll_bytes = axum::body::to_bytes(enroll_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let enroll_json: Value = serde_json::from_slice(&enroll_bytes).unwrap();
        let enroll_id = enroll_json["enrollment"]["id"].as_str().unwrap();

        let node_id = Uuid::new_v4();
        let complete_res = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/baremetal/enroll/{enroll_id}/complete"))
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(json!({ "node_id": node_id }).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(complete_res.status(), StatusCode::OK);
        let comp_bytes = axum::body::to_bytes(complete_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let comp_json: Value = serde_json::from_slice(&comp_bytes).unwrap();
        assert_eq!(comp_json["enrollment"]["enrolled"], true);
    }
}

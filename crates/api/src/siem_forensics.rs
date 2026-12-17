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
    NewForensicsSnapshotSpec, NewSiemConnectorSpec, SiemPlatform, StoreError,
};
use identity::Permission;
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigureSiemConnectorRequest {
    name: String,
    platform: SiemPlatform,
    endpoint_url: String,
    #[serde(default = "default_ocsf_version")]
    ocsf_version: String,
    auth_token: String,
}

fn default_ocsf_version() -> String {
    "1.1.0".to_string()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LockForensicsSnapshotRequest {
    workload_id: String,
    incident_ref: String,
    memory_payload: String,
    disk_payload: String,
    legal_hold_until: String,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/v1/siem/connectors",
            get(list_connectors).post(configure_connector),
        )
        .route(
            "/v1/forensics/snapshots",
            get(list_snapshots).post(lock_snapshot),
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
            message: "SIEM or forensics resource not found",
        },
    }
}

fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::Parse(_) => bad_request("Invalid SIEM or forensics request"),
        StoreError::NotFound(_) => not_found(),
        _ => node_jobs::internal_error(),
    }
}

async fn list_connectors(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let connectors = state
        .control_store
        .lock()
        .await
        .list_siem_connectors(tenant)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "connectors": connectors })))
}

async fn configure_connector(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ConfigureSiemConnectorRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let connector = state
        .control_store
        .lock()
        .await
        .configure_siem_connector(
            NewSiemConnectorSpec {
                tenant_id: tenant,
                name: body.name,
                platform: body.platform,
                endpoint_url: body.endpoint_url,
                ocsf_version: body.ocsf_version,
                auth_token: body.auth_token,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "connector": connector }))))
}

async fn list_snapshots(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let snapshots = state
        .control_store
        .lock()
        .await
        .list_forensics_snapshots(tenant)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "snapshots": snapshots })))
}

async fn lock_snapshot(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<LockForensicsSnapshotRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let snapshot = state
        .control_store
        .lock()
        .await
        .lock_forensics_snapshot(
            NewForensicsSnapshotSpec {
                tenant_id: tenant,
                workload_id: body.workload_id,
                incident_ref: body.incident_ref,
                memory_payload: body.memory_payload.into_bytes(),
                disk_payload: body.disk_payload.into_bytes(),
                legal_hold_until: body.legal_hold_until,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "snapshot": snapshot }))))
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
            format!("siem-test-{}", Uuid::new_v4()),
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
    async fn siem_connectors_and_forensics_snapshots_roundtrip() {
        let state = test_state();
        let tenant_id = Uuid::new_v4();
        let session_id = create_session(&state, tenant_id, Role::tenant_admin()).await;
        let router = app(state);

        let create_conn_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/siem/connectors")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "name": "sentinel-soc",
                            "platform": "sentinel",
                            "endpoint_url": "https://sentinel.example.net/api/logs",
                            "ocsf_version": "1.1.0",
                            "auth_token": "sentinel-workspace-key-abcd"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(create_conn_res.status(), StatusCode::CREATED);
        let c_bytes = axum::body::to_bytes(create_conn_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let c_json: Value = serde_json::from_slice(&c_bytes).unwrap();
        assert_eq!(c_json["connector"]["platform"], "sentinel");
        assert_eq!(c_json["connector"]["token_redacted"], "***abcd");
        assert_eq!(
            c_json["connector"]["token_sha256"].as_str().unwrap().len(),
            64
        );

        let list_conn_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/v1/siem/connectors")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(list_conn_res.status(), StatusCode::OK);

        let lock_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/forensics/snapshots")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "workload_id": "wl-api-01",
                            "incident_ref": "INC-2026-6809",
                            "memory_payload": "core-dump-payload",
                            "disk_payload": "rootfs-snapshot-payload",
                            "legal_hold_until": "2027-12-31T23:59:59Z"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(lock_res.status(), StatusCode::CREATED);
        let s_bytes = axum::body::to_bytes(lock_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let s_json: Value = serde_json::from_slice(&s_bytes).unwrap();
        assert_eq!(s_json["snapshot"]["immutable_locked"], true);
        assert_eq!(
            s_json["snapshot"]["memory_sha256"].as_str().unwrap().len(),
            64
        );
        assert_eq!(
            s_json["snapshot"]["disk_sha256"].as_str().unwrap().len(),
            64
        );

        let list_snap_res = router
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/v1/forensics/snapshots")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(list_snap_res.status(), StatusCode::OK);
    }
}

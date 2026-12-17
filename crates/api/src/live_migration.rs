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
use fusionpanel_control_store::{NewLiveVolumeMigrationSpec, ReplicationMirrorDriver, StoreError};
use identity::Permission;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StartLiveVolumeMigrationRequest {
    workload_name: String,
    volume_name: String,
    source_region: String,
    target_region: String,
    driver: ReplicationMirrorDriver,
    volume_size_gb: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CutoverLiveVolumeMigrationRequest {
    mirror_in_sync: bool,
    #[serde(default)]
    mirror_lag_bytes: u64,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/v1/migrations/live-volumes",
            get(list_migrations).post(start_migration),
        )
        .route(
            "/v1/migrations/live-volumes/{id}/cutover",
            post(cutover_migration),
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
            message: "Live volume migration not found",
        },
    }
}

fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::Parse(_) => bad_request("Invalid live volume migration request"),
        StoreError::NotFound(_) => not_found(),
        _ => node_jobs::internal_error(),
    }
}

async fn list_migrations(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let migrations = state
        .control_store
        .lock()
        .await
        .list_live_migrations(tenant)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "migrations": migrations })))
}

async fn start_migration(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<StartLiveVolumeMigrationRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let migration = state
        .control_store
        .lock()
        .await
        .start_live_volume_migration(
            NewLiveVolumeMigrationSpec {
                tenant_id: tenant,
                workload_name: body.workload_name,
                volume_name: body.volume_name,
                source_region: body.source_region,
                target_region: body.target_region,
                driver: body.driver,
                volume_size_gb: body.volume_size_gb,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "migration": migration }))))
}

async fn cutover_migration(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<CutoverLiveVolumeMigrationRequest>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let migration = state
        .control_store
        .lock()
        .await
        .cutover_live_volume_migration(tenant, id, body.mirror_in_sync, body.mirror_lag_bytes, &now)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "migration": migration })))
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
            format!("live-mig-test-{}", Uuid::new_v4()),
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
    async fn live_migration_routes_require_mirror_sync_for_zero_downtime_cutover() {
        let state = test_state();
        let tenant_id = Uuid::new_v4();
        let session_id = create_session(&state, tenant_id, Role::tenant_admin()).await;
        let router = app(state);

        let create_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/migrations/live-volumes")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "workload_name": "app-db",
                            "volume_name": "vol-app-db",
                            "source_region": "eu-central-1",
                            "target_region": "eu-west-1",
                            "driver": "ceph_rbd_mirror",
                            "volume_size_gb": 120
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
        let migration_id = c_json["migration"]["id"].as_str().unwrap();

        // Cutover rejected when mirror is not in sync
        let blocked_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/v1/migrations/live-volumes/{migration_id}/cutover"
                    ))
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "mirror_in_sync": false,
                            "mirror_lag_bytes": 1024
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(blocked_res.status(), StatusCode::BAD_REQUEST);

        // Cutover succeeds when mirror is in sync with zero lag
        let ok_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/v1/migrations/live-volumes/{migration_id}/cutover"
                    ))
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "mirror_in_sync": true,
                            "mirror_lag_bytes": 0
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ok_res.status(), StatusCode::OK);
        let ok_bytes = axum::body::to_bytes(ok_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let ok_json: Value = serde_json::from_slice(&ok_bytes).unwrap();
        assert_eq!(ok_json["migration"]["status"], "cutover_complete");
        assert_eq!(ok_json["migration"]["downtime_ms"], 0);

        // List returns the migration
        let list_res = router
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/v1/migrations/live-volumes")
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
        assert_eq!(l_json["migrations"].as_array().unwrap().len(), 1);
    }
}

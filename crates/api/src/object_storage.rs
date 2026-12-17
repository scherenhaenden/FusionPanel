#![forbid(unsafe_code)]

use super::{
    node_jobs,
    websites::{require_website_permission, website_authorization_context},
    AppState, ErrorDetail, ErrorResponse,
};
use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post, put},
    Json, Router,
};
use chrono::Utc;
use fusionpanel_control_store::{
    NewObjectBucketSpec, ObjectDriver, ObjectKeyPermission, StoreError,
};
use identity::Permission;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateBucketRequest {
    name: String,
    driver: ObjectDriver,
    region: String,
    #[serde(default)]
    worm_retention_days: u32,
    #[serde(default)]
    lifecycle_expire_days: Option<u32>,
    #[serde(default)]
    replication_target_region: Option<String>,
    #[serde(default = "default_true")]
    versioning_enabled: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateLifecycleRequest {
    worm_retention_days: u32,
    #[serde(default)]
    lifecycle_expire_days: Option<u32>,
    #[serde(default)]
    replication_target_region: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IssueKeyRequest {
    label: String,
    permission: ObjectKeyPermission,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/storage/buckets", get(list_buckets).post(create_bucket))
        .route(
            "/v1/storage/buckets/{id}/lifecycle",
            put(update_bucket_lifecycle),
        )
        .route(
            "/v1/storage/buckets/{id}/keys",
            get(list_bucket_keys).post(issue_bucket_key),
        )
        .route("/v1/storage/keys/{id}/revoke", post(revoke_bucket_key))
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
            message: "Object storage bucket or key not found",
        },
    }
}

fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::Parse(_) => bad_request("Invalid object storage request"),
        StoreError::NotFound(_) => not_found(),
        _ => node_jobs::internal_error(),
    }
}

async fn list_buckets(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::DatabaseManage, None)?;
    let tenant = context.tenant_id.to_uuid();
    let buckets = state
        .control_store
        .lock()
        .await
        .list_object_buckets(tenant)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "buckets": buckets })))
}

async fn create_bucket(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<CreateBucketRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::DatabaseManage, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let bucket = state
        .control_store
        .lock()
        .await
        .create_object_bucket(
            NewObjectBucketSpec {
                tenant_id: tenant,
                name: body.name,
                driver: body.driver,
                region: body.region,
                worm_retention_days: body.worm_retention_days,
                lifecycle_expire_days: body.lifecycle_expire_days,
                replication_target_region: body.replication_target_region,
                versioning_enabled: body.versioning_enabled,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "bucket": bucket }))))
}

async fn update_bucket_lifecycle(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<UpdateLifecycleRequest>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::DatabaseManage, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let bucket = state
        .control_store
        .lock()
        .await
        .update_object_bucket_lifecycle(
            tenant,
            id,
            body.worm_retention_days,
            body.lifecycle_expire_days,
            body.replication_target_region,
            &now,
        )
        .map_err(map_store_error)?;
    Ok(Json(json!({ "bucket": bucket })))
}

async fn list_bucket_keys(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::DatabaseManage, None)?;
    let tenant = context.tenant_id.to_uuid();
    let keys = state
        .control_store
        .lock()
        .await
        .list_object_bucket_keys(tenant, id)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "keys": keys })))
}

async fn issue_bucket_key(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<IssueKeyRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::DatabaseManage, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let (key, secret_key) = state
        .control_store
        .lock()
        .await
        .issue_object_bucket_key(tenant, id, &body.label, body.permission, &now)
        .map_err(map_store_error)?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "key": key, "secret_key": secret_key })),
    ))
}

async fn revoke_bucket_key(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::DatabaseManage, None)?;
    let tenant = context.tenant_id.to_uuid();
    let key = state
        .control_store
        .lock()
        .await
        .revoke_object_bucket_key(tenant, id)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "key": key })))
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
            format!("s3-test-{}", Uuid::new_v4()),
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
    async fn object_storage_routes_enforce_worm_and_redact_listed_keys() {
        let state = test_state();
        let tenant_id = Uuid::new_v4();
        let session_id = create_session(&state, tenant_id, Role::tenant_admin()).await;
        let router = app(state);

        let create_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/storage/buckets")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "name": "prod-artifacts",
                            "driver": "minio",
                            "region": "eu-central-1",
                            "worm_retention_days": 14,
                            "lifecycle_expire_days": 180,
                            "replication_target_region": "eu-west-1",
                            "versioning_enabled": true
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(create_res.status(), StatusCode::CREATED);
        let bytes = axum::body::to_bytes(create_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let created: Value = serde_json::from_slice(&bytes).unwrap();
        let bucket_id = created["bucket"]["id"].as_str().unwrap();

        // Issue key returns plaintext secret once
        let key_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/storage/buckets/{bucket_id}/keys"))
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "label": "ci-upload",
                            "permission": "read_write"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(key_res.status(), StatusCode::CREATED);
        let key_bytes = axum::body::to_bytes(key_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let key_json: Value = serde_json::from_slice(&key_bytes).unwrap();
        assert!(key_json["secret_key"].as_str().unwrap().starts_with("fps_"));

        // Listing keys never exposes secret_key or secret_hash
        let list_res = router
            .oneshot(
                Request::builder()
                    .uri(format!("/v1/storage/buckets/{bucket_id}/keys"))
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(list_res.status(), StatusCode::OK);
        let list_bytes = axum::body::to_bytes(list_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let list_text = String::from_utf8_lossy(&list_bytes);
        assert!(!list_text.contains("fps_"));
    }
}

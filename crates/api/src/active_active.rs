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
use fusionpanel_control_store::{NewActiveRegionPeerSpec, StoreError};
use identity::Permission;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RegisterRegionPeerRequest {
    region_code: String,
    endpoint_url: String,
    #[serde(default = "default_term")]
    raft_term: u64,
    #[serde(default)]
    is_leader: bool,
}

fn default_term() -> u64 {
    1
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CommitConsensusWriteRequest {
    region_id: Uuid,
    resource_key: String,
    payload_hash: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FenceRegionRequest {
    reason: String,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/v1/consensus/regions",
            get(list_regions).post(register_region),
        )
        .route("/v1/consensus/writes", post(commit_write))
        .route("/v1/consensus/regions/{id}/fence", post(fence_region))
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
            message: "Consensus region peer not found",
        },
    }
}

fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::Parse(_) => bad_request("Invalid or fenced consensus request"),
        StoreError::NotFound(_) => not_found(),
        _ => node_jobs::internal_error(),
    }
}

async fn list_regions(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let regions = state
        .control_store
        .lock()
        .await
        .list_active_region_peers(tenant)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "regions": regions })))
}

async fn register_region(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<RegisterRegionPeerRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let region = state
        .control_store
        .lock()
        .await
        .register_active_region_peer(
            NewActiveRegionPeerSpec {
                tenant_id: tenant,
                region_code: body.region_code,
                endpoint_url: body.endpoint_url,
                raft_term: body.raft_term,
                is_leader: body.is_leader,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "region": region }))))
}

async fn commit_write(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<CommitConsensusWriteRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let write = state
        .control_store
        .lock()
        .await
        .commit_active_active_write(
            tenant,
            body.region_id,
            &body.resource_key,
            &body.payload_hash,
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "write": write }))))
}

async fn fence_region(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<FenceRegionRequest>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let region = state
        .control_store
        .lock()
        .await
        .fence_split_brain_region(tenant, id, &body.reason, &now)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "region": region })))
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
            format!("consensus-test-{}", Uuid::new_v4()),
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
    async fn consensus_routes_commit_quorum_writes_and_fence_split_brain() {
        let state = test_state();
        let tenant_id = Uuid::new_v4();
        let session_id = create_session(&state, tenant_id, Role::tenant_admin()).await;
        let router = app(state);

        let mut peer_ids = Vec::new();
        for (region, is_leader) in [
            ("us-east-1", true),
            ("eu-central-1", false),
            ("ap-south-1", false),
        ] {
            let res = router
                .clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri("/v1/consensus/regions")
                        .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                        .header(header::CONTENT_TYPE, "application/json")
                        .body(Body::from(
                            json!({
                                "region_code": region,
                                "endpoint_url": format!("https://{region}.cp.example.net"),
                                "raft_term": 2,
                                "is_leader": is_leader
                            })
                            .to_string(),
                        ))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::CREATED);
            let bytes = axum::body::to_bytes(res.into_body(), 1024 * 64)
                .await
                .unwrap();
            let v: Value = serde_json::from_slice(&bytes).unwrap();
            peer_ids.push(v["region"]["id"].as_str().unwrap().to_string());
        }

        let list_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/v1/consensus/regions")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(list_res.status(), StatusCode::OK);

        let write_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/consensus/writes")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "region_id": peer_ids[0],
                            "resource_key": "sites/prod-1",
                            "payload_hash": "sha256:112233"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(write_res.status(), StatusCode::CREATED);

        let fence_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/consensus/regions/{}/fence", peer_ids[0]))
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({ "reason": "split-brain-term-skew" }).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(fence_res.status(), StatusCode::OK);

        let fenced_write_res = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/consensus/writes")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "region_id": peer_ids[0],
                            "resource_key": "sites/prod-2",
                            "payload_hash": "sha256:445566"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(fenced_write_res.status(), StatusCode::BAD_REQUEST);
    }
}

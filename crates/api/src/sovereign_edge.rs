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
use fusionpanel_control_store::{NewSovereignEdgePopSpec, StoreError};
use identity::Permission;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RegisterSovereignPopRequest {
    pop_code: String,
    region: String,
    cache_capacity_mb: u64,
    #[serde(default = "default_autonomous_ttl")]
    autonomous_ttl_seconds: u64,
}

fn default_autonomous_ttl() -> u64 {
    86_400
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PartitionSovereignPopRequest {
    cached_entries: u64,
    pending_mutations: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ResyncSovereignPopRequest {
    target_revision: u64,
    #[serde(default)]
    conflict_count: u64,
    deterministic_digest: String,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/sovereign-edge/pops", get(list_pops).post(register_pop))
        .route(
            "/v1/sovereign-edge/pops/{id}/partition",
            post(partition_pop),
        )
        .route("/v1/sovereign-edge/pops/{id}/resync", post(resync_pop))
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
            message: "Sovereign edge POP not found",
        },
    }
}

fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::Parse(_) => bad_request("Invalid sovereign edge request"),
        StoreError::NotFound(_) => not_found(),
        _ => node_jobs::internal_error(),
    }
}

async fn list_pops(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let pops = state
        .control_store
        .lock()
        .await
        .list_sovereign_pops(tenant)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "pops": pops })))
}

async fn register_pop(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<RegisterSovereignPopRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let pop = state
        .control_store
        .lock()
        .await
        .register_sovereign_pop(
            NewSovereignEdgePopSpec {
                tenant_id: tenant,
                pop_code: body.pop_code,
                region: body.region,
                cache_capacity_mb: body.cache_capacity_mb,
                autonomous_ttl_seconds: body.autonomous_ttl_seconds,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "pop": pop }))))
}

async fn partition_pop(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<PartitionSovereignPopRequest>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let pop = state
        .control_store
        .lock()
        .await
        .mark_pop_partitioned(
            tenant,
            id,
            body.cached_entries,
            body.pending_mutations,
            &now,
        )
        .map_err(map_store_error)?;
    Ok(Json(json!({ "pop": pop })))
}

async fn resync_pop(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<ResyncSovereignPopRequest>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let (resync, pop) = state
        .control_store
        .lock()
        .await
        .resync_partitioned_pop(
            tenant,
            id,
            body.target_revision,
            body.conflict_count,
            &body.deterministic_digest,
            &now,
        )
        .map_err(map_store_error)?;
    Ok(Json(json!({ "resync": resync, "pop": pop })))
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
            format!("sovereign-edge-test-{}", Uuid::new_v4()),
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
    async fn sovereign_edge_routes_partition_and_deterministically_resync_pop() {
        let state = test_state();
        let tenant_id = Uuid::new_v4();
        let session_id = create_session(&state, tenant_id, Role::tenant_admin()).await;
        let router = app(state);

        let create_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/sovereign-edge/pops")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "pop_code": "fra-edge-01",
                            "region": "eu-central",
                            "cache_capacity_mb": 16384,
                            "autonomous_ttl_seconds": 86400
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
        let pop_id = c_json["pop"]["id"].as_str().unwrap();

        let part_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/sovereign-edge/pops/{pop_id}/partition"))
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "cached_entries": 4200,
                            "pending_mutations": 37
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(part_res.status(), StatusCode::OK);
        let p_bytes = axum::body::to_bytes(part_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let p_json: Value = serde_json::from_slice(&p_bytes).unwrap();
        assert_eq!(p_json["pop"]["state"], "partitioned_autonomous");

        let resync_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/sovereign-edge/pops/{pop_id}/resync"))
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "target_revision": 42,
                            "conflict_count": 1,
                            "deterministic_digest": "sha256:wan-resync-v33"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resync_res.status(), StatusCode::OK);
        let r_bytes = axum::body::to_bytes(resync_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let r_json: Value = serde_json::from_slice(&r_bytes).unwrap();
        assert_eq!(r_json["resync"]["replayed_mutations"], 37);
        assert_eq!(r_json["resync"]["conflict_count"], 1);
        assert_eq!(r_json["pop"]["state"], "connected");
        assert_eq!(r_json["pop"]["pending_mutations"], 0);
        assert_eq!(r_json["pop"]["last_synced_revision"], 42);

        let list_res = router
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/v1/sovereign-edge/pops")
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
        assert_eq!(l_json["pops"].as_array().unwrap().len(), 1);
    }
}

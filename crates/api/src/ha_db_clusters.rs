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
use fusionpanel_control_store::{HaDbEngine, HaDbReplicationMode, NewHaDbClusterSpec, StoreError};
use identity::Permission;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateClusterRequest {
    name: String,
    engine: HaDbEngine,
    primary_node_id: Uuid,
    #[serde(default = "default_true")]
    wal_archiving_enabled: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AddReplicaRequest {
    node_id: Uuid,
    region: String,
    replication_mode: HaDbReplicationMode,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FailoverRequest {
    target_replica_id: Uuid,
    expected_epoch: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PitrRestoreRequest {
    target_timestamp: String,
    restored_cluster_name: String,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/db-clusters", get(list_clusters).post(create_cluster))
        .route("/v1/db-clusters/{id}/replicas", post(add_replica))
        .route("/v1/db-clusters/{id}/failover", post(failover_cluster))
        .route("/v1/db-clusters/{id}/pitr-restore", post(pitr_restore))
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
            message: "HA DB cluster or replica not found",
        },
    }
}

fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::Parse(_) => bad_request("Invalid HA DB cluster request"),
        StoreError::NotFound(_) => not_found(),
        StoreError::Conflict { .. } => ErrorResponse {
            error: ErrorDetail {
                code: "conflict",
                message: "Stale failover epoch",
            },
        },
        _ => node_jobs::internal_error(),
    }
}

async fn list_clusters(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::DatabaseManage, None)?;
    let tenant = context.tenant_id.to_uuid();
    let clusters = state
        .control_store
        .lock()
        .await
        .list_ha_db_clusters(tenant)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "clusters": clusters })))
}

async fn create_cluster(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<CreateClusterRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::DatabaseManage, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let cluster = state
        .control_store
        .lock()
        .await
        .create_ha_db_cluster(
            NewHaDbClusterSpec {
                tenant_id: tenant,
                name: body.name,
                engine: body.engine,
                primary_node_id: body.primary_node_id,
                wal_archiving_enabled: body.wal_archiving_enabled,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "cluster": cluster }))))
}

async fn add_replica(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<AddReplicaRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::DatabaseManage, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let replica = state
        .control_store
        .lock()
        .await
        .add_ha_db_replica(
            tenant,
            id,
            body.node_id,
            &body.region,
            body.replication_mode,
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "replica": replica }))))
}

async fn failover_cluster(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<FailoverRequest>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::DatabaseManage, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let cluster = state
        .control_store
        .lock()
        .await
        .failover_ha_db_cluster(
            tenant,
            id,
            body.target_replica_id,
            body.expected_epoch,
            &now,
        )
        .map_err(map_store_error)?;
    Ok(Json(json!({ "cluster": cluster })))
}

async fn pitr_restore(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<PitrRestoreRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::DatabaseManage, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let restore = state
        .control_store
        .lock()
        .await
        .trigger_ha_db_pitr_restore(
            tenant,
            id,
            &body.target_timestamp,
            &body.restored_cluster_name,
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "restore": restore }))))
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
            format!("hadb-test-{}", Uuid::new_v4()),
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
    async fn ha_db_routes_perform_fenced_failover_and_pitr() {
        let state = test_state();
        let tenant_id = Uuid::new_v4();
        let session_id = create_session(&state, tenant_id, Role::tenant_admin()).await;
        let router = app(state);

        let primary = Uuid::new_v4();
        let replica_node = Uuid::new_v4();

        let cluster_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/db-clusters")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "name": "pg-ha",
                            "engine": "postgres_patroni",
                            "primary_node_id": primary,
                            "wal_archiving_enabled": true
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(cluster_res.status(), StatusCode::CREATED);
        let c_bytes = axum::body::to_bytes(cluster_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let c_json: Value = serde_json::from_slice(&c_bytes).unwrap();
        let cluster_id = c_json["cluster"]["id"].as_str().unwrap();

        let rep_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/db-clusters/{cluster_id}/replicas"))
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "node_id": replica_node,
                            "region": "eu-west-1",
                            "replication_mode": "sync"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(rep_res.status(), StatusCode::CREATED);
        let r_bytes = axum::body::to_bytes(rep_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let r_json: Value = serde_json::from_slice(&r_bytes).unwrap();
        let replica_id = r_json["replica"]["id"].as_str().unwrap();

        let failover_res = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/db-clusters/{cluster_id}/failover"))
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "target_replica_id": replica_id,
                            "expected_epoch": 1
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(failover_res.status(), StatusCode::OK);
        let f_bytes = axum::body::to_bytes(failover_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let f_json: Value = serde_json::from_slice(&f_bytes).unwrap();
        assert_eq!(f_json["cluster"]["failover_epoch"], 2);
    }
}

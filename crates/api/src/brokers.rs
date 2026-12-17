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
use fusionpanel_control_store::{BrokerEngine, NewManagedBrokerSpec, StoreError};
use identity::Permission;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateBrokerRequest {
    name: String,
    engine: BrokerEngine,
    #[serde(default = "default_quorum")]
    sentinel_quorum: u32,
    #[serde(default = "default_true")]
    tls_enforced: bool,
    max_memory_mb: u32,
    #[serde(default = "default_eviction_pct")]
    eviction_alert_pct: u32,
}

fn default_quorum() -> u32 {
    3
}
fn default_true() -> bool {
    true
}
fn default_eviction_pct() -> u32 {
    85
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateAclRequest {
    username: String,
    permissions: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecordTelemetryRequest {
    memory_used_pct: u32,
    queue_depth: u64,
    evictions_per_sec: u32,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/brokers", get(list_brokers).post(create_broker))
        .route("/v1/brokers/{id}/acls", post(create_acl))
        .route("/v1/brokers/{id}/telemetry", post(record_telemetry))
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
            message: "Managed broker not found",
        },
    }
}

fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::Parse(_) => bad_request("Invalid managed broker request"),
        StoreError::NotFound(_) => not_found(),
        _ => node_jobs::internal_error(),
    }
}

async fn list_brokers(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::DatabaseManage, None)?;
    let tenant = context.tenant_id.to_uuid();
    let brokers = state
        .control_store
        .lock()
        .await
        .list_managed_brokers(tenant)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "brokers": brokers })))
}

async fn create_broker(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<CreateBrokerRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::DatabaseManage, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let broker = state
        .control_store
        .lock()
        .await
        .create_managed_broker(
            NewManagedBrokerSpec {
                tenant_id: tenant,
                name: body.name,
                engine: body.engine,
                sentinel_quorum: body.sentinel_quorum,
                tls_enforced: body.tls_enforced,
                max_memory_mb: body.max_memory_mb,
                eviction_alert_pct: body.eviction_alert_pct,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "broker": broker }))))
}

async fn create_acl(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<CreateAclRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::DatabaseManage, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let (acl, token) = state
        .control_store
        .lock()
        .await
        .create_broker_acl(tenant, id, &body.username, &body.permissions, &now)
        .map_err(map_store_error)?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "acl": acl, "token": token })),
    ))
}

async fn record_telemetry(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<RecordTelemetryRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::DatabaseManage, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let sample = state
        .control_store
        .lock()
        .await
        .record_broker_telemetry(
            tenant,
            id,
            body.memory_used_pct,
            body.queue_depth,
            body.evictions_per_sec,
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "sample": sample }))))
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
            format!("broker-test-{}", Uuid::new_v4()),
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
    async fn broker_routes_issue_acls_and_trigger_eviction_alerts() {
        let state = test_state();
        let tenant_id = Uuid::new_v4();
        let session_id = create_session(&state, tenant_id, Role::tenant_admin()).await;
        let router = app(state);

        let create_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/brokers")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "name": "nats-events",
                            "engine": "nats_jetstream",
                            "sentinel_quorum": 3,
                            "tls_enforced": true,
                            "max_memory_mb": 2048,
                            "eviction_alert_pct": 80
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(create_res.status(), StatusCode::CREATED);
        let b_bytes = axum::body::to_bytes(create_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let b_json: Value = serde_json::from_slice(&b_bytes).unwrap();
        let broker_id = b_json["broker"]["id"].as_str().unwrap();

        let tel_res = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/brokers/{broker_id}/telemetry"))
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "memory_used_pct": 92,
                            "queue_depth": 4000,
                            "evictions_per_sec": 3
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(tel_res.status(), StatusCode::CREATED);
        let t_bytes = axum::body::to_bytes(tel_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let t_json: Value = serde_json::from_slice(&t_bytes).unwrap();
        assert_eq!(t_json["sample"]["eviction_alert_triggered"], true);
    }
}

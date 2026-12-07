#![forbid(unsafe_code)]

//! Sprint 25 telemetry API: long-term metric history, per-site/per-container
//! resource breakdown, TCP/ping checks, incidents, notification connectors,
//! diagnostics bundle and the public status page.

use axum::{
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
    Json, Router,
};
use chrono::Utc;
use fusionpanel_control_store::ResourceSample;
use identity::Permission;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use uuid::Uuid;

use super::{
    node_jobs,
    websites::{require_website_permission, website_authorization_context},
    AppState, ErrorDetail, ErrorResponse,
};

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/telemetry/history", get(metric_history))
        .route("/v1/telemetry/resources", get(resource_breakdown))
        .route(
            "/v1/telemetry/resources/{kind}/{id}",
            get(resource_history),
        )
        .route(
            "/v1/nodes/{id}/resources",
            post(ingest_resource_sample).layer(DefaultBodyLimit::max(4096)),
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

fn not_found(message: &'static str) -> ErrorResponse {
    ErrorResponse {
        error: ErrorDetail {
            code: "not_found",
            message,
        },
    }
}

fn parse_kind(kind: &str) -> Result<&'static str, ErrorResponse> {
    match kind {
        "site" => Ok("site"),
        "container" => Ok("container"),
        _ => Err(bad_request("kind must be 'site' or 'container'")),
    }
}

fn bounded_u64(
    q: &HashMap<String, String>,
    key: &str,
    default: u64,
    min: u64,
    max: u64,
) -> Result<u64, ErrorResponse> {
    match q.get(key) {
        None => Ok(default),
        Some(raw) => {
            let v: u64 = raw
                .parse()
                .map_err(|_| bad_request("Invalid numeric query parameter"))?;
            if v < min || v > max {
                return Err(bad_request("Query parameter out of range"));
            }
            Ok(v)
        }
    }
}

async fn metric_history(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ErrorResponse> {
    node_jobs::require_global_observability_admin(&state, &headers).await?;
    let node_id = Uuid::parse_str(q.get("node_id").map(String::as_str).unwrap_or(""))
        .map_err(|_| bad_request("node_id is required"))?;
    let minutes = bounded_u64(&q, "minutes", 60, 1, 7 * 24 * 60)?;
    let bucket = bounded_u64(&q, "bucket_secs", 60, 10, 86_400)?;
    let since = Utc::now().timestamp() - (minutes as i64) * 60;
    let points = state
        .control_store
        .lock()
        .await
        .metric_history(node_id, since, bucket as i64, 2000)
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "node_id": node_id, "points": points })))
}

/// Persists a sample into long-term history. Called by metric ingestion.
pub(super) async fn persist_metric_sample(
    state: &AppState,
    node_id: Uuid,
    cpu: f64,
    mem_used_kb: u64,
    mem_avail_kb: u64,
    disk_io: u64,
) {
    let _ = state.control_store.lock().await.record_metric_history(
        node_id,
        cpu,
        mem_used_kb,
        mem_avail_kb,
        disk_io,
        Utc::now().timestamp(),
    );
}

async fn resource_breakdown(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let kind = parse_kind(q.get("kind").map(String::as_str).unwrap_or("container"))?;
    let samples = state
        .control_store
        .lock()
        .await
        .resource_breakdown(context.tenant_id.to_uuid(), kind)
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "kind": kind, "resources": samples })))
}

async fn resource_history(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((kind, id)): Path<(String, String)>,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let kind = parse_kind(&kind)?;
    let scope_id = Uuid::parse_str(&id).map_err(|_| bad_request("Invalid id"))?;
    let minutes = bounded_u64(&q, "minutes", 60, 1, 48 * 60)?;
    let since = Utc::now().timestamp() - (minutes as i64) * 60;
    let samples = state
        .control_store
        .lock()
        .await
        .resource_history(
            context.tenant_id.to_uuid(),
            kind,
            &scope_id.to_string(),
            since,
            2000,
        )
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "kind": kind, "id": scope_id, "samples": samples })))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ResourceIngestRequest {
    tenant_id: Uuid,
    scope_kind: String,
    scope_id: Uuid,
    cpu_millicores: u64,
    memory_bytes: u64,
    #[serde(default)]
    net_rx_bytes: u64,
    #[serde(default)]
    net_tx_bytes: u64,
}

async fn ingest_resource_sample(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(req): Json<ResourceIngestRequest>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let node_id = Uuid::parse_str(&id).map_err(|_| bad_request("Invalid node id"))?;
    let token = node_jobs::bearer_token(&headers).ok_or_else(node_jobs::unauthorized)?;
    node_jobs::authenticate_node(&state, node_id, token).await?;
    let kind = parse_kind(&req.scope_kind)?;
    if req.cpu_millicores > 1_000_000 || req.memory_bytes > (1u64 << 50) {
        return Err(bad_request("Resource sample out of range"));
    }
    {
        // A node may only report scopes owned by the claimed tenant, and a
        // container must be assigned to the reporting node.
        let store = state.control_store.lock().await;
        let owned = match kind {
            "container" => store
                .get_container_for_tenant(req.scope_id, req.tenant_id)
                .map_err(|_| node_jobs::internal_error())?
                .is_some_and(|c| c.node_id.is_none_or(|n| n == node_id)),
            _ => store
                .get_website_for_tenant(req.scope_id, req.tenant_id)
                .is_ok(),
        };
        if !owned {
            return Err(not_found("Scope not found for tenant"));
        }
    }
    let now = Utc::now();
    let sample = ResourceSample {
        scope_kind: kind.to_string(),
        scope_id: req.scope_id.to_string(),
        cpu_millicores: req.cpu_millicores,
        memory_bytes: req.memory_bytes,
        net_rx_bytes: req.net_rx_bytes,
        net_tx_bytes: req.net_tx_bytes,
        recorded_at: now.to_rfc3339(),
    };
    state
        .control_store
        .lock()
        .await
        .record_resource_sample(req.tenant_id, &sample, now.timestamp())
        .map_err(|_| node_jobs::internal_error())?;
    Ok((StatusCode::CREATED, Json(json!({ "sample": sample }))))
}

#[cfg(test)]
mod tests {
    use crate::{app, AppState};
    use axum::{
        body::Body,
        http::{header, Request as HttpRequest, StatusCode},
    };
    use fusionpanel_control_store::ControlStore;
    use fusionpanel_jobs::JobStore;
    use http_body_util::BodyExt;
    use identity::{Role, RoleBinding, Scope, Session, SqliteIdentityStore, TenantId, User};
    use serde_json::Value;
    use std::sync::Arc;
    use tokio::sync::Mutex;
    use tower::ServiceExt;
    use uuid::Uuid;

    pub(crate) fn test_state() -> AppState {
        AppState {
            admin_token: Arc::new("test-admin-token".to_string()),
            identity_store: Arc::new(Mutex::new(SqliteIdentityStore::in_memory().unwrap())),
            control_store: Arc::new(Mutex::new(ControlStore::new_in_memory().unwrap())),
            jobs_store: Arc::new(Mutex::new(JobStore::in_memory().unwrap())),
            frontend_dir: None,
            metrics_store: crate::metrics::shared_store(),
            alerts_store: crate::alerts::test_store(),
        }
    }

    pub(crate) async fn session(state: &AppState, tenant: Uuid, role: Role) -> String {
        let user = User::new(
            format!("tel-{}", Uuid::new_v4()),
            format!("{}@example.test", Uuid::new_v4()),
            "synthetic-password-hash".to_string(),
        )
        .unwrap();
        let tid = TenantId::from(tenant);
        let s = Session::new(user.id(), tid, 3600, 1800).unwrap();
        let token = s.id().to_string();
        let store = state.identity_store.lock().await;
        store.create_user(&user).unwrap();
        store
            .save_role_binding(&RoleBinding {
                user_id: user.id(),
                role,
                scope: Scope::Tenant { tenant_id: tid },
            })
            .unwrap();
        store.save_session(&s).unwrap();
        token
    }

    pub(crate) async fn call(
        router: &axum::Router,
        method: &str,
        uri: &str,
        auth: Option<&str>,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut b = HttpRequest::builder().method(method).uri(uri);
        if let Some(a) = auth {
            b = b.header(header::AUTHORIZATION, format!("Bearer {a}"));
        }
        let req = if let Some(v) = body {
            b.header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(v.to_string()))
                .unwrap()
        } else {
            b.body(Body::empty()).unwrap()
        };
        let resp = router.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        let value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, value)
    }

    #[tokio::test]
    async fn history_requires_global_admin_and_resources_are_tenant_isolated() {
        let state = test_state();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();
        let admin_a = session(&state, tenant_a, Role::tenant_admin()).await;
        let admin_b = session(&state, tenant_b, Role::tenant_admin()).await;
        let router = app(state.clone());

        // Tenant admins are not global observability admins.
        let node = Uuid::new_v4();
        let (s, _) = call(
            &router,
            "GET",
            &format!("/v1/telemetry/history?node_id={node}"),
            Some(&admin_a),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::FORBIDDEN);

        // Global admin reads history persisted by the store.
        state
            .control_store
            .lock()
            .await
            .record_metric_history(node, 42.0, 10, 90, 5, chrono::Utc::now().timestamp())
            .unwrap();
        let (s, v) = call(
            &router,
            "GET",
            &format!("/v1/telemetry/history?node_id={node}&minutes=5&bucket_secs=60"),
            Some("test-admin-token"),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(v["points"].as_array().unwrap().len(), 1);

        // Out-of-range parameters are rejected.
        let (s, _) = call(
            &router,
            "GET",
            &format!("/v1/telemetry/history?node_id={node}&minutes=999999"),
            Some("test-admin-token"),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);

        // Resource samples written for tenant A are invisible to tenant B.
        let sample = fusionpanel_control_store::ResourceSample {
            scope_kind: "container".into(),
            scope_id: Uuid::new_v4().to_string(),
            cpu_millicores: 250,
            memory_bytes: 1024,
            net_rx_bytes: 1,
            net_tx_bytes: 2,
            recorded_at: chrono::Utc::now().to_rfc3339(),
        };
        state
            .control_store
            .lock()
            .await
            .record_resource_sample(tenant_a, &sample, chrono::Utc::now().timestamp())
            .unwrap();
        let (s, v) = call(
            &router,
            "GET",
            "/v1/telemetry/resources?kind=container",
            Some(&admin_a),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(v["resources"].as_array().unwrap().len(), 1);
        let (s, v) = call(
            &router,
            "GET",
            "/v1/telemetry/resources?kind=container",
            Some(&admin_b),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert!(v["resources"].as_array().unwrap().is_empty());
        let (s, _) = call(
            &router,
            "GET",
            "/v1/telemetry/resources?kind=bogus",
            Some(&admin_a),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
    }
}

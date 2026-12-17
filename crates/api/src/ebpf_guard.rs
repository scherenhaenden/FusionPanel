#![forbid(unsafe_code)]

use super::{
    node_jobs,
    websites::{require_website_permission, website_authorization_context},
    AppState, ErrorDetail, ErrorResponse,
};
use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    routing::{get, post},
    Json, Router,
};
use chrono::Utc;
use fusionpanel_control_store::{
    EbpfPolicyMode, EbpfSyscallEventSpec, NewEbpfRuntimePolicySpec, StoreError,
};
use identity::Permission;
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpsertEbpfPolicyRequest {
    workload_id: String,
    mode: EbpfPolicyMode,
    #[serde(default)]
    blocked_syscalls: Vec<String>,
    #[serde(default)]
    allowed_spiffe_ids: Vec<String>,
    #[serde(default)]
    l7_allowed_methods: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecordEbpfEventRequest {
    workload_id: String,
    syscall_name: String,
    #[serde(default)]
    peer_spiffe_id: Option<String>,
    #[serde(default)]
    l7_method: Option<String>,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/ebpf/policies", get(list_policies).post(upsert_policy))
        .route("/v1/ebpf/events", post(record_event))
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
            message: "eBPF runtime policy not found",
        },
    }
}

fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::Parse(_) => bad_request("Invalid eBPF guardrail request"),
        StoreError::NotFound(_) => not_found(),
        _ => node_jobs::internal_error(),
    }
}

async fn list_policies(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let policies = state
        .control_store
        .lock()
        .await
        .list_ebpf_policies(tenant)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "policies": policies })))
}

async fn upsert_policy(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<UpsertEbpfPolicyRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let policy = state
        .control_store
        .lock()
        .await
        .upsert_ebpf_policy(
            NewEbpfRuntimePolicySpec {
                tenant_id: tenant,
                workload_id: body.workload_id,
                mode: body.mode,
                blocked_syscalls: body.blocked_syscalls,
                allowed_spiffe_ids: body.allowed_spiffe_ids,
                l7_allowed_methods: body.l7_allowed_methods,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "policy": policy }))))
}

async fn record_event(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<RecordEbpfEventRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let event = state
        .control_store
        .lock()
        .await
        .record_ebpf_syscall_event(
            EbpfSyscallEventSpec {
                tenant_id: tenant,
                workload_id: body.workload_id,
                syscall_name: body.syscall_name,
                peer_spiffe_id: body.peer_spiffe_id,
                l7_method: body.l7_method,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "event": event }))))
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
            format!("ebpf-test-{}", Uuid::new_v4()),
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
    async fn ebpf_routes_upsert_list_and_enforce_lsm_syscall_blocking() {
        let state = test_state();
        let tenant_id = Uuid::new_v4();
        let session_id = create_session(&state, tenant_id, Role::tenant_admin()).await;
        let router = app(state);

        let upsert_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/ebpf/policies")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "workload_id": "checkout-svc",
                            "mode": "enforce",
                            "blocked_syscalls": ["ptrace", "mount"],
                            "allowed_spiffe_ids": ["spiffe://cluster.local/ns/prod/sa/ingress"],
                            "l7_allowed_methods": ["GET", "POST"]
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(upsert_res.status(), StatusCode::CREATED);

        let list_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/v1/ebpf/policies")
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
        assert_eq!(l_json["policies"].as_array().unwrap().len(), 1);
        assert_eq!(l_json["policies"][0]["workload_id"], "checkout-svc");

        let ev_res = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/ebpf/events")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "workload_id": "checkout-svc",
                            "syscall_name": "ptrace",
                            "peer_spiffe_id": "spiffe://cluster.local/ns/prod/sa/ingress",
                            "l7_method": "GET"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ev_res.status(), StatusCode::CREATED);
        let e_bytes = axum::body::to_bytes(ev_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let e_json: Value = serde_json::from_slice(&e_bytes).unwrap();
        assert_eq!(e_json["event"]["blocked"], true);
        assert_eq!(e_json["event"]["reason"], "lsm_syscall_denied");
    }
}

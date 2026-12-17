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
use fusionpanel_control_store::{
    McpToolCallSpec, NewAgentSandboxSpec, SandboxIsolation, StoreError,
};
use identity::Permission;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateAgentSandboxRequest {
    name: String,
    isolation: SandboxIsolation,
    #[serde(default)]
    allowed_egress_hosts: Vec<String>,
    token_budget_limit: u64,
    #[serde(default = "default_true")]
    require_human_approval: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExecuteMcpToolRequest {
    tool_name: String,
    target_host: String,
    estimated_tokens: u64,
    #[serde(default)]
    human_approved: bool,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/ai/sandboxes", get(list_sandboxes).post(create_sandbox))
        .route("/v1/ai/sandboxes/{id}/execute-tool", post(execute_tool))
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
            message: "Agent sandbox not found",
        },
    }
}

fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::Parse(_) => bad_request("Invalid agent sandbox request"),
        StoreError::NotFound(_) => not_found(),
        _ => node_jobs::internal_error(),
    }
}

async fn list_sandboxes(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let sandboxes = state
        .control_store
        .lock()
        .await
        .list_agent_sandboxes(tenant)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "sandboxes": sandboxes })))
}

async fn create_sandbox(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<CreateAgentSandboxRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let sandbox = state
        .control_store
        .lock()
        .await
        .create_agent_sandbox(
            NewAgentSandboxSpec {
                tenant_id: tenant,
                name: body.name,
                isolation: body.isolation,
                allowed_egress_hosts: body.allowed_egress_hosts,
                token_budget_limit: body.token_budget_limit,
                require_human_approval: body.require_human_approval,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "sandbox": sandbox }))))
}

async fn execute_tool(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<ExecuteMcpToolRequest>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let (execution, sandbox) = state
        .control_store
        .lock()
        .await
        .execute_mcp_tool_call(
            tenant,
            id,
            McpToolCallSpec {
                tool_name: body.tool_name,
                target_host: body.target_host,
                estimated_tokens: body.estimated_tokens,
                human_approved: body.human_approved,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok(Json(json!({ "execution": execution, "sandbox": sandbox })))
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
            format!("agent-sandbox-test-{}", Uuid::new_v4()),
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
    async fn agent_sandbox_routes_enforce_egress_approval_and_budget() {
        let state = test_state();
        let tenant_id = Uuid::new_v4();
        let session_id = create_session(&state, tenant_id, Role::tenant_admin()).await;
        let router = app(state);

        let create_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/ai/sandboxes")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "name": "mcp-ops-agent",
                            "isolation": "micro_vm",
                            "allowed_egress_hosts": ["mcp.internal.net"],
                            "token_budget_limit": 500,
                            "require_human_approval": true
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
        let sandbox_id = c_json["sandbox"]["id"].as_str().unwrap();

        let list_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/v1/ai/sandboxes")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(list_res.status(), StatusCode::OK);

        // Blocked by egress allowlist
        let egress_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/ai/sandboxes/{sandbox_id}/execute-tool"))
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "tool_name": "fetch_url",
                            "target_host": "untrusted.example.com",
                            "estimated_tokens": 100,
                            "human_approved": true
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(egress_res.status(), StatusCode::OK);
        let e_bytes = axum::body::to_bytes(egress_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let e_json: Value = serde_json::from_slice(&e_bytes).unwrap();
        assert_eq!(e_json["execution"]["allowed"], false);

        // Allowed call
        let ok_res = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/ai/sandboxes/{sandbox_id}/execute-tool"))
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "tool_name": "run_diagnostics",
                            "target_host": "mcp.internal.net",
                            "estimated_tokens": 250,
                            "human_approved": true
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ok_res.status(), StatusCode::OK);
        let o_bytes = axum::body::to_bytes(ok_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let o_json: Value = serde_json::from_slice(&o_bytes).unwrap();
        assert_eq!(o_json["execution"]["allowed"], true);
        assert_eq!(o_json["sandbox"]["tokens_used"], 250);
    }
}

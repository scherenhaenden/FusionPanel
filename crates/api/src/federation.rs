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
    NewConsolidatedOrgInvoiceSpec, NewCrossOrgResourceLinkSpec, NewOrgRbacDelegationSpec,
    StoreError,
};
use identity::Permission;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GrantDelegationRequest {
    child_org_id: Uuid,
    role: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateCrossOrgLinkRequest {
    target_org_id: Uuid,
    resource_kind: String,
    resource_id: String,
    access_mode: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IssueConsolidatedInvoiceRequest {
    billing_period: String,
    child_org_ids: Vec<Uuid>,
    total_amount_cents: u64,
    #[serde(default = "default_currency")]
    currency: String,
}

fn default_currency() -> String {
    "USD".to_string()
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/v1/federation/delegations",
            get(list_delegations).post(grant_delegation),
        )
        .route(
            "/v1/federation/delegations/{id}/revoke",
            post(revoke_delegation),
        )
        .route("/v1/federation/links", post(create_link))
        .route("/v1/federation/invoices", post(issue_invoice))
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
            message: "Federation resource not found",
        },
    }
}

fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::Parse(_) => bad_request("Invalid federation request"),
        StoreError::NotFound(_) => not_found(),
        _ => node_jobs::internal_error(),
    }
}

async fn list_delegations(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let org_id = context.tenant_id.to_uuid();
    let delegations = state
        .control_store
        .lock()
        .await
        .list_org_delegations(org_id)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "delegations": delegations })))
}

async fn grant_delegation(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<GrantDelegationRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let parent_org_id = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let delegation = state
        .control_store
        .lock()
        .await
        .grant_org_delegation(
            NewOrgRbacDelegationSpec {
                parent_org_id,
                child_org_id: body.child_org_id,
                role: body.role,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "delegation": delegation })),
    ))
}

async fn revoke_delegation(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let parent_org_id = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let delegation = state
        .control_store
        .lock()
        .await
        .revoke_org_delegation(parent_org_id, id, &now)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "delegation": delegation })))
}

async fn create_link(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<CreateCrossOrgLinkRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let owner_org_id = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let link = state
        .control_store
        .lock()
        .await
        .create_cross_org_link(
            NewCrossOrgResourceLinkSpec {
                owner_org_id,
                target_org_id: body.target_org_id,
                resource_kind: body.resource_kind,
                resource_id: body.resource_id,
                access_mode: body.access_mode,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "link": link }))))
}

async fn issue_invoice(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<IssueConsolidatedInvoiceRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let parent_org_id = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let invoice = state
        .control_store
        .lock()
        .await
        .issue_consolidated_invoice(
            NewConsolidatedOrgInvoiceSpec {
                parent_org_id,
                billing_period: body.billing_period,
                child_org_ids: body.child_org_ids,
                total_amount_cents: body.total_amount_cents,
                currency: body.currency,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "invoice": invoice }))))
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
            format!("federation-test-{}", Uuid::new_v4()),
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
    async fn federation_routes_manage_delegations_links_and_invoices() {
        let state = test_state();
        let parent_org = Uuid::new_v4();
        let child_org = Uuid::new_v4();
        let session_id = create_session(&state, parent_org, Role::tenant_admin()).await;
        let router = app(state);

        // 1. Grant RBAC delegation
        let grant_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/federation/delegations")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "child_org_id": child_org,
                            "role": "org_admin"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(grant_res.status(), StatusCode::CREATED);
        let g_bytes = axum::body::to_bytes(grant_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let g_json: Value = serde_json::from_slice(&g_bytes).unwrap();
        let delegation_id = g_json["delegation"]["id"].as_str().unwrap();
        assert_eq!(g_json["delegation"]["active"], true);

        // 2. List delegations
        let list_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/v1/federation/delegations")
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
        assert_eq!(l_json["delegations"].as_array().unwrap().len(), 1);

        // 3. Create cross-org link (shared VPC)
        let link_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/federation/links")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "target_org_id": child_org,
                            "resource_kind": "vpc",
                            "resource_id": "vpc-core-01",
                            "access_mode": "peering"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(link_res.status(), StatusCode::CREATED);

        // 4. Issue consolidated invoice
        let inv_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/federation/invoices")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "billing_period": "2026-12",
                            "child_org_ids": [child_org],
                            "total_amount_cents": 250000,
                            "currency": "USD"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(inv_res.status(), StatusCode::CREATED);
        let i_bytes = axum::body::to_bytes(inv_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let i_json: Value = serde_json::from_slice(&i_bytes).unwrap();
        assert_eq!(i_json["invoice"]["status"], "issued");
        assert_eq!(i_json["invoice"]["total_amount_cents"], 250000);

        // 5. Revoke delegation
        let rev_res = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/federation/delegations/{delegation_id}/revoke"))
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(rev_res.status(), StatusCode::OK);
        let r_bytes = axum::body::to_bytes(rev_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let r_json: Value = serde_json::from_slice(&r_bytes).unwrap();
        assert_eq!(r_json["delegation"]["active"], false);
    }
}

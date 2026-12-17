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
    NewBillingCommitmentSpec, NewUsageRatingSpec, StoreError, UsageMetricKind,
};
use identity::Permission;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateCommitmentRequest {
    plan_name: String,
    committed_cents: i64,
    #[serde(default)]
    tier_discount_pct: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RateUsageRequest {
    commitment_id: Option<Uuid>,
    metric_kind: UsageMetricKind,
    quantity: u64,
    unit_price_cents: Option<i64>,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/billing-v2/commitments", post(create_commitment))
        .route("/v1/billing-v2/rate", get(list_invoices).post(rate_usage))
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
            message: "Billing commitment not found",
        },
    }
}

fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::Parse(_) => bad_request("Invalid billing v2 request"),
        StoreError::NotFound(_) => not_found(),
        _ => node_jobs::internal_error(),
    }
}

async fn create_commitment(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<CreateCommitmentRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let commitment = state
        .control_store
        .lock()
        .await
        .create_billing_commitment(
            NewBillingCommitmentSpec {
                tenant_id: tenant,
                plan_name: body.plan_name,
                committed_cents: body.committed_cents,
                tier_discount_pct: body.tier_discount_pct,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "commitment": commitment })),
    ))
}

async fn rate_usage(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<RateUsageRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let unit_price_cents = body
        .unit_price_cents
        .unwrap_or_else(|| body.metric_kind.default_unit_price_cents());
    let invoice = state
        .control_store
        .lock()
        .await
        .rate_usage_and_invoice(
            NewUsageRatingSpec {
                tenant_id: tenant,
                commitment_id: body.commitment_id,
                metric_kind: body.metric_kind,
                quantity: body.quantity,
                unit_price_cents,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "invoice": invoice }))))
}

async fn list_invoices(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let invoices = state
        .control_store
        .lock()
        .await
        .list_billing_v2_invoices(tenant)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "invoices": invoices })))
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
            format!("billing-v2-test-{}", Uuid::new_v4()),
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
    async fn billing_v2_routes_create_commitment_rate_usage_and_list_invoices() {
        let state = test_state();
        let tenant_id = Uuid::new_v4();
        let session_id = create_session(&state, tenant_id, Role::tenant_admin()).await;
        let router = app(state);

        let create_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/billing-v2/commitments")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "plan_name": "enterprise-v2",
                            "committed_cents": 20_000,
                            "tier_discount_pct": 10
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
        let commitment_id = c_json["commitment"]["id"].as_str().unwrap();

        let rate_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/billing-v2/rate")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "commitment_id": commitment_id,
                            "metric_kind": "inference_tokens",
                            "quantity": 10_000,
                            "unit_price_cents": 1
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(rate_res.status(), StatusCode::CREATED);
        let r_bytes = axum::body::to_bytes(rate_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let r_json: Value = serde_json::from_slice(&r_bytes).unwrap();
        assert_eq!(r_json["invoice"]["applied_discount_pct"], 20);
        assert_eq!(r_json["invoice"]["net_cents"], 8_000);
        assert_eq!(r_json["invoice"]["commitment_drawn_cents"], 8_000);
        assert_eq!(r_json["invoice"]["payable_cents"], 0);

        let list_res = router
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/v1/billing-v2/rate")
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
        assert_eq!(l_json["invoices"].as_array().unwrap().len(), 1);
    }
}

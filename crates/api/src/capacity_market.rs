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
use fusionpanel_control_store::{NewCapacityListingSpec, StoreError};
use identity::Permission;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PublishCapacityListingRequest {
    node_id: String,
    gpu_model: String,
    total_units: u32,
    price_cents_per_unit_hour: i64,
    region: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MatchCapacityBidRequest {
    requested_units: u32,
    max_price_cents_per_unit_hour: i64,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/v1/marketplace/capacity",
            get(list_listings).post(publish_listing),
        )
        .route("/v1/marketplace/capacity/{id}/bid", post(submit_bid))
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
            message: "Capacity listing not found",
        },
    }
}

fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::Parse(_) => bad_request("Invalid capacity marketplace request"),
        StoreError::NotFound(_) => not_found(),
        _ => node_jobs::internal_error(),
    }
}

async fn list_listings(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let listings = state
        .control_store
        .lock()
        .await
        .list_capacity_listings(tenant)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "listings": listings })))
}

async fn publish_listing(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<PublishCapacityListingRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let listing = state
        .control_store
        .lock()
        .await
        .publish_idle_capacity(
            NewCapacityListingSpec {
                tenant_id: tenant,
                node_id: body.node_id,
                gpu_model: body.gpu_model,
                total_units: body.total_units,
                price_cents_per_unit_hour: body.price_cents_per_unit_hour,
                region: body.region,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "listing": listing }))))
}

async fn submit_bid(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<MatchCapacityBidRequest>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let (bid, listing) = state
        .control_store
        .lock()
        .await
        .match_capacity_bid(
            tenant,
            id,
            body.requested_units,
            body.max_price_cents_per_unit_hour,
            &now,
        )
        .map_err(map_store_error)?;
    Ok(Json(json!({ "bid": bid, "listing": listing })))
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
            format!("capmarket-test-{}", Uuid::new_v4()),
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
    async fn capacity_market_routes_publish_list_and_match_bid() {
        let state = test_state();
        let tenant_id = Uuid::new_v4();
        let session_id = create_session(&state, tenant_id, Role::tenant_admin()).await;
        let router = app(state);

        let create_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/marketplace/capacity")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "node_id": "gpu-node-80",
                            "gpu_model": "H100-80GB",
                            "total_units": 8,
                            "price_cents_per_unit_hour": 240,
                            "region": "eu-central-1"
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
        let listing_id = c_json["listing"]["id"].as_str().unwrap();

        let list_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/v1/marketplace/capacity")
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
        assert_eq!(l_json["listings"].as_array().unwrap().len(), 1);

        let bid_res = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/marketplace/capacity/{listing_id}/bid"))
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "requested_units": 3,
                            "max_price_cents_per_unit_hour": 300
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bid_res.status(), StatusCode::OK);
        let b_bytes = axum::body::to_bytes(bid_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let b_json: Value = serde_json::from_slice(&b_bytes).unwrap();
        assert_eq!(b_json["bid"]["status"], "matched");
        assert_eq!(b_json["bid"]["total_cost_cents_per_hour"], 720);
        assert_eq!(b_json["listing"]["available_units"], 5);
    }
}

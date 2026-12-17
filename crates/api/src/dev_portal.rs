#![forbid(unsafe_code)]

use super::{
    node_jobs,
    websites::{require_website_permission, website_authorization_context},
    AppState, ErrorDetail, ErrorResponse,
};
use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    routing::{get, post, put},
    Json, Router,
};
use chrono::Utc;
use fusionpanel_control_store::{
    NewPortalMarketplaceItemSpec, NewPushSubscriptionSpec, StoreError, UpsertPwaManifestSpec,
};
use identity::Permission;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PublishPortalItemRequest {
    slug: String,
    title: String,
    category: String,
    version: String,
    manifest_url: String,
    #[serde(default = "default_true")]
    published: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpsertPwaManifestRequest {
    domain: String,
    app_name: String,
    short_name: String,
    theme_color: String,
    background_color: String,
    #[serde(default = "default_true")]
    offline_cache_enabled: bool,
    #[serde(default = "default_scope")]
    service_worker_scope: String,
}

fn default_scope() -> String {
    "/".to_string()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RegisterPushSubscriptionRequest {
    #[serde(default)]
    user_id: Option<Uuid>,
    endpoint: String,
    p256dh_key: String,
    auth_secret: String,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/v1/portal/marketplace",
            get(list_marketplace_items).post(publish_marketplace_item),
        )
        .route("/v1/portal/pwa-manifest", put(upsert_pwa_manifest))
        .route(
            "/v1/portal/push-subscriptions",
            post(register_push_subscription),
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

fn not_found() -> ErrorResponse {
    ErrorResponse {
        error: ErrorDetail {
            code: "not_found",
            message: "Developer portal resource not found",
        },
    }
}

fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::Parse(_) => bad_request("Invalid developer portal request"),
        StoreError::NotFound(_) => not_found(),
        _ => node_jobs::internal_error(),
    }
}

async fn list_marketplace_items(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let items = state
        .control_store
        .lock()
        .await
        .list_portal_items(tenant)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "items": items })))
}

async fn publish_marketplace_item(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<PublishPortalItemRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let item = state
        .control_store
        .lock()
        .await
        .publish_portal_item(
            NewPortalMarketplaceItemSpec {
                tenant_id: tenant,
                slug: body.slug,
                title: body.title,
                category: body.category,
                version: body.version,
                manifest_url: body.manifest_url,
                published: body.published,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "item": item }))))
}

async fn upsert_pwa_manifest(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<UpsertPwaManifestRequest>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let manifest = state
        .control_store
        .lock()
        .await
        .upsert_pwa_manifest(
            UpsertPwaManifestSpec {
                tenant_id: tenant,
                domain: body.domain,
                app_name: body.app_name,
                short_name: body.short_name,
                theme_color: body.theme_color,
                background_color: body.background_color,
                offline_cache_enabled: body.offline_cache_enabled,
                service_worker_scope: body.service_worker_scope,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok(Json(json!({ "manifest": manifest })))
}

async fn register_push_subscription(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<RegisterPushSubscriptionRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let user_id = body.user_id.unwrap_or(tenant);
    let now = Utc::now().to_rfc3339();
    let subscription = state
        .control_store
        .lock()
        .await
        .register_push_subscription(
            NewPushSubscriptionSpec {
                tenant_id: tenant,
                user_id,
                endpoint: body.endpoint,
                p256dh_key: body.p256dh_key,
                auth_secret: body.auth_secret,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "subscription": subscription })),
    ))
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
            format!("dev-portal-test-{}", Uuid::new_v4()),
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
    async fn dev_portal_marketplace_pwa_and_push_routes() {
        let state = test_state();
        let tenant_id = Uuid::new_v4();
        let session_id = create_session(&state, tenant_id, Role::tenant_admin()).await;
        let router = app(state);

        // 1. Publish marketplace item
        let pub_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/portal/marketplace")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "slug": "nextjs-starter",
                            "title": "Next.js Edge Starter",
                            "category": "template",
                            "version": "1.0.0",
                            "manifest_url": "https://portal.example.net/items/nextjs.json",
                            "published": true
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(pub_res.status(), StatusCode::CREATED);

        // 2. List marketplace items
        let list_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/v1/portal/marketplace")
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
        assert_eq!(l_json["items"].as_array().unwrap().len(), 1);
        assert_eq!(l_json["items"][0]["slug"], "nextjs-starter");

        // 3. Upsert PWA manifest
        let pwa_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri("/v1/portal/pwa-manifest")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "domain": "dev.example.net",
                            "app_name": "Dev Portal",
                            "short_name": "DevPortal",
                            "theme_color": "#0f172a",
                            "background_color": "#ffffff",
                            "offline_cache_enabled": true,
                            "service_worker_scope": "/"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(pwa_res.status(), StatusCode::OK);
        let p_bytes = axum::body::to_bytes(pwa_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let p_json: Value = serde_json::from_slice(&p_bytes).unwrap();
        assert_eq!(p_json["manifest"]["domain"], "dev.example.net");
        assert_eq!(p_json["manifest"]["offline_cache_enabled"], true);

        // 4. Register push subscription
        let push_res = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/portal/push-subscriptions")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "endpoint": "https://push.example.net/v1/sub/999",
                            "p256dh_key": "BOr...key",
                            "auth_secret": "auth...sec"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(push_res.status(), StatusCode::CREATED);
        let s_bytes = axum::body::to_bytes(push_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let s_json: Value = serde_json::from_slice(&s_bytes).unwrap();
        assert_eq!(s_json["subscription"]["active"], true);
    }
}

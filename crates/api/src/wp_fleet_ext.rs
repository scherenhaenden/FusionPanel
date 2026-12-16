#![forbid(unsafe_code)]

//! Sprint 35 API: WordPress Fleet Operations, Safe Auto-Updates with Plugin
//! Failure Isolation, One-Click Staging & Selective Push, URL-Rewriting Restore,
//! WPScan CVE Advisories, Core Checksum Repair, Redis Object Cache, Hardening,
//! and Multi-Site Fleet View.

use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post, put},
    Json, Router,
};
use chrono::Utc;
use fusionpanel_control_store::{StoreError, UpsertWpExtensionSpec, WpExtensionKind};
use identity::Permission;
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use super::{
    node_jobs,
    websites::{require_website_permission, website_authorization_context},
    AppState, ErrorDetail, ErrorResponse,
};

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/wordpress/fleet", get(get_fleet_summary))
        .route("/api/v1/wordpress/fleet", get(get_fleet_summary))
        .route(
            "/v1/wordpress/{id}/extensions",
            get(list_extensions).post(upsert_extension),
        )
        .route(
            "/api/v1/wordpress/{id}/extensions",
            get(list_extensions).post(upsert_extension),
        )
        .route(
            "/v1/wordpress/{id}/extensions/{ext_id}/toggle",
            post(toggle_extension),
        )
        .route(
            "/api/v1/wordpress/{id}/extensions/{ext_id}/toggle",
            post(toggle_extension),
        )
        .route("/v1/wordpress/{id}/auto-update", post(run_auto_update))
        .route("/api/v1/wordpress/{id}/auto-update", post(run_auto_update))
        .route(
            "/v1/wordpress/{id}/staging",
            get(list_staging_clones).post(create_staging_clone),
        )
        .route(
            "/api/v1/wordpress/{id}/staging",
            get(list_staging_clones).post(create_staging_clone),
        )
        .route(
            "/v1/wordpress/{id}/staging/{clone_id}/push",
            post(push_staging_to_prod),
        )
        .route(
            "/api/v1/wordpress/{id}/staging/{clone_id}/push",
            post(push_staging_to_prod),
        )
        .route("/v1/wordpress/{id}/url-rewrite", post(url_rewrite_restore))
        .route(
            "/api/v1/wordpress/{id}/url-rewrite",
            post(url_rewrite_restore),
        )
        .route(
            "/v1/wordpress/{id}/cve-scan",
            get(list_cve_scans).post(run_cve_scan),
        )
        .route(
            "/api/v1/wordpress/{id}/cve-scan",
            get(list_cve_scans).post(run_cve_scan),
        )
        .route(
            "/v1/wordpress/{id}/checksum-repair",
            post(verify_and_repair_checksums),
        )
        .route(
            "/api/v1/wordpress/{id}/checksum-repair",
            post(verify_and_repair_checksums),
        )
        .route("/v1/wordpress/{id}/config", get(get_instance_config))
        .route("/api/v1/wordpress/{id}/config", get(get_instance_config))
        .route("/v1/wordpress/{id}/redis-cache", put(toggle_redis_cache))
        .route(
            "/api/v1/wordpress/{id}/redis-cache",
            put(toggle_redis_cache),
        )
        .route("/v1/wordpress/{id}/hardening", put(apply_hardening))
        .route("/api/v1/wordpress/{id}/hardening", put(apply_hardening))
}

fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::NotFound(_) | StoreError::WebsiteNotFound(_) => ErrorResponse {
            error: ErrorDetail {
                code: "not_found",
                message: "WordPress resource not found",
            },
        },
        StoreError::WebsiteConflict => ErrorResponse {
            error: ErrorDetail {
                code: "conflict",
                message: "WordPress domain conflict",
            },
        },
        StoreError::Parse(_) => ErrorResponse {
            error: ErrorDetail {
                code: "bad_request",
                message: "Invalid WordPress operation request",
            },
        },
        _ => node_jobs::internal_error(),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpsertExtensionRequest {
    kind: WpExtensionKind,
    slug: String,
    name: String,
    version: String,
    latest_version: String,
    #[serde(default = "default_true")]
    active: bool,
    #[serde(default)]
    auto_update: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ToggleExtensionRequest {
    #[serde(default)]
    active: Option<bool>,
    #[serde(default)]
    auto_update: Option<bool>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct AutoUpdateRequest {
    #[serde(default)]
    inject_fatal_slug: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct CreateStagingRequest {
    #[serde(default)]
    staging_domain: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PushStagingRequest {
    #[serde(default)]
    push_files: bool,
    #[serde(default)]
    push_db: bool,
    #[serde(default)]
    push_plugins: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UrlRewriteRequest {
    old_url: String,
    new_url: String,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct ChecksumRepairRequest {
    #[serde(default)]
    mismatched_files: Vec<String>,
    #[serde(default = "default_true")]
    repair: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RedisCacheRequest {
    enabled: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HardeningRequest {
    disable_xmlrpc: bool,
    disallow_file_edit: bool,
    force_ssl_admin: bool,
    table_prefix_randomized: bool,
}

async fn get_fleet_summary(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let tenant_id = context.tenant_id.to_uuid().to_string();
    let summary = state
        .control_store
        .lock()
        .await
        .get_wp_fleet_summary(&tenant_id)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "fleet": summary })))
}

async fn list_extensions(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let tenant_id = context.tenant_id.to_uuid().to_string();
    let extensions = state
        .control_store
        .lock()
        .await
        .list_wp_extensions(&tenant_id, id)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "extensions": extensions })))
}

async fn upsert_extension(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(req): Json<UpsertExtensionRequest>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant_id = context.tenant_id.to_uuid().to_string();
    let now = Utc::now().to_rfc3339();
    let extension = state
        .control_store
        .lock()
        .await
        .upsert_wp_extension(
            &tenant_id,
            id,
            UpsertWpExtensionSpec {
                kind: req.kind,
                slug: req.slug,
                name: req.name,
                version: req.version,
                latest_version: req.latest_version,
                active: req.active,
                auto_update: req.auto_update,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "extension": extension }))))
}

async fn toggle_extension(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, ext_id)): Path<(Uuid, Uuid)>,
    Json(req): Json<ToggleExtensionRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant_id = context.tenant_id.to_uuid().to_string();
    let now = Utc::now().to_rfc3339();
    let extension = state
        .control_store
        .lock()
        .await
        .toggle_wp_extension(&tenant_id, id, ext_id, req.active, req.auto_update, &now)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "extension": extension })))
}

async fn run_auto_update(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    body: Option<Json<AutoUpdateRequest>>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant_id = context.tenant_id.to_uuid().to_string();
    let now = Utc::now().to_rfc3339();
    let inject_fatal_slug = body.and_then(|b| b.0.inject_fatal_slug);
    let (run, extensions) = state
        .control_store
        .lock()
        .await
        .run_wp_safe_auto_update(&tenant_id, id, inject_fatal_slug.as_deref(), &now)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "run": run, "extensions": extensions })))
}

async fn list_staging_clones(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let tenant_id = context.tenant_id.to_uuid().to_string();
    let clones = state
        .control_store
        .lock()
        .await
        .list_wp_staging_clones(&tenant_id, id)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "clones": clones })))
}

async fn create_staging_clone(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    body: Option<Json<CreateStagingRequest>>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant_id = context.tenant_id.to_uuid().to_string();
    let now = Utc::now().to_rfc3339();
    let staging_domain = body.and_then(|b| b.0.staging_domain);
    let clone = state
        .control_store
        .lock()
        .await
        .create_wp_staging_clone(&tenant_id, id, staging_domain.as_deref(), &now)
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "clone": clone }))))
}

async fn push_staging_to_prod(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, clone_id)): Path<(Uuid, Uuid)>,
    Json(req): Json<PushStagingRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant_id = context.tenant_id.to_uuid().to_string();
    let now = Utc::now().to_rfc3339();
    let clone = state
        .control_store
        .lock()
        .await
        .push_wp_staging_to_prod(
            &tenant_id,
            id,
            clone_id,
            req.push_files,
            req.push_db,
            req.push_plugins,
            &now,
        )
        .map_err(map_store_error)?;
    Ok(Json(json!({ "clone": clone })))
}

async fn url_rewrite_restore(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(req): Json<UrlRewriteRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant_id = context.tenant_id.to_uuid().to_string();
    let now = Utc::now().to_rfc3339();
    let (rewrite, instance) = state
        .control_store
        .lock()
        .await
        .url_rewrite_restore(&tenant_id, id, &req.old_url, &req.new_url, &now)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "rewrite": rewrite, "instance": instance })))
}

async fn list_cve_scans(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let tenant_id = context.tenant_id.to_uuid().to_string();
    let scans = state
        .control_store
        .lock()
        .await
        .list_wp_cve_scans(&tenant_id, id)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "scans": scans })))
}

async fn run_cve_scan(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant_id = context.tenant_id.to_uuid().to_string();
    let now = Utc::now().to_rfc3339();
    let scan = state
        .control_store
        .lock()
        .await
        .run_wp_cve_scan(&tenant_id, id, &now)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "scan": scan })))
}

async fn verify_and_repair_checksums(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    body: Option<Json<ChecksumRepairRequest>>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant_id = context.tenant_id.to_uuid().to_string();
    let now = Utc::now().to_rfc3339();
    let req = body.map(|b| b.0).unwrap_or_default();
    let repair = state
        .control_store
        .lock()
        .await
        .verify_and_repair_wp_checksums(&tenant_id, id, req.mismatched_files, req.repair, &now)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "repair": repair })))
}

async fn get_instance_config(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let tenant_id = context.tenant_id.to_uuid().to_string();
    let config = state
        .control_store
        .lock()
        .await
        .get_wp_instance_config(&tenant_id, id)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "config": config })))
}

async fn toggle_redis_cache(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(req): Json<RedisCacheRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant_id = context.tenant_id.to_uuid().to_string();
    let now = Utc::now().to_rfc3339();
    let config = state
        .control_store
        .lock()
        .await
        .toggle_wp_redis_cache(&tenant_id, id, req.enabled, &now)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "config": config })))
}

async fn apply_hardening(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(req): Json<HardeningRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant_id = context.tenant_id.to_uuid().to_string();
    let now = Utc::now().to_rfc3339();
    let config = state
        .control_store
        .lock()
        .await
        .apply_wp_hardening(
            &tenant_id,
            id,
            req.disable_xmlrpc,
            req.disallow_file_edit,
            req.force_ssl_admin,
            req.table_prefix_randomized,
            &now,
        )
        .map_err(map_store_error)?;
    Ok(Json(json!({ "config": config })))
}

#[cfg(test)]
mod tests {
    use crate::app;
    use crate::telemetry::tests::{call, session, test_state};
    use axum::body::Body;
    use axum::http::{header, Request as HttpRequest, StatusCode};
    use fusionpanel_control_store::NewWordPressInstallSpec;
    use http_body_util::BodyExt;
    use identity::Role;
    use serde_json::{json, Value};
    use tower::ServiceExt;
    use uuid::Uuid;

    async fn create_active_wp(state: &crate::AppState, tenant_id: Uuid, domain: &str) -> Uuid {
        let instance_id = Uuid::new_v4();
        let job_id = Uuid::new_v4();
        let store = state.control_store.lock().await;
        // Use reserve_wordpress_install + complete_wordpress_operation
        drop(store);
        let mut store = state.control_store.lock().await;
        store
            .reserve_wordpress_install(
                &format!("wp-s35-{instance_id}"),
                &format!("fp-{instance_id}"),
                NewWordPressInstallSpec {
                    instance_id,
                    tenant_id: tenant_id.to_string(),
                    node_id: Uuid::new_v4(),
                    site_id: Uuid::new_v4(),
                    database_id: Uuid::new_v4(),
                    domain: domain.to_string(),
                    title: "Sprint 35 Site".to_string(),
                    admin_user: "wpadmin".to_string(),
                    admin_email: "admin@example.test".to_string(),
                    runtime_version: "6.6.2".to_string(),
                    container_image: "php:8.2-fpm-alpine".to_string(),
                    container_name: format!("wp-{instance_id}"),
                    host_port: 18080,
                    request_id: Uuid::new_v4(),
                    job_id,
                },
                "2026-12-10T00:00:00Z",
            )
            .unwrap();
        store
            .complete_wordpress_job(
                job_id,
                true,
                None,
                None,
                None,
                Some(&format!("https://{domain}/wp-admin/")),
                false,
                None,
                "2026-12-10T00:00:01Z",
            )
            .unwrap();
        instance_id
    }

    async fn put_json(
        router: &axum::Router,
        uri: &str,
        auth: &str,
        body: Value,
    ) -> (StatusCode, Value) {
        let req = HttpRequest::builder()
            .method("PUT")
            .uri(uri)
            .header(header::AUTHORIZATION, format!("Bearer {auth}"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let resp = router.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        let val = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, val)
    }

    #[tokio::test]
    async fn e2e_wp_staging_push_plugin_isolation_checksum_url_rewrite_cve_redis_hardening_fleet() {
        let state = test_state();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();
        let admin_a = session(&state, tenant_a, Role::tenant_admin()).await;
        let admin_b = session(&state, tenant_b, Role::tenant_admin()).await;
        let router = app(state.clone());

        let wp_id = create_active_wp(&state, tenant_a, "shop.example.test").await;

        // 1. Plugin/Theme lifecycle & Safe Auto-Update with Failure Isolation
        let (s, ext1) = call(
            &router,
            "POST",
            &format!("/v1/wordpress/{wp_id}/extensions"),
            Some(&admin_a),
            Some(json!({
                "kind": "plugin",
                "slug": "woocommerce",
                "name": "WooCommerce",
                "version": "9.1.0",
                "latest_version": "9.3.0",
                "active": true,
                "auto_update": true
            })),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        assert_eq!(ext1["extension"]["slug"], "woocommerce");

        let (s, ext2) = call(
            &router,
            "POST",
            &format!("/v1/wordpress/{wp_id}/extensions"),
            Some(&admin_a),
            Some(json!({
                "kind": "plugin",
                "slug": "broken-addon",
                "name": "Broken Addon",
                "version": "1.0.0",
                "latest_version": "1.2.0",
                "active": true,
                "auto_update": true
            })),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        assert_eq!(ext2["extension"]["isolated_on_failure"], false);

        // Run auto-update with injected fatal error on broken-addon -> isolates & rolls back
        let (s, iso_res) = call(
            &router,
            "POST",
            &format!("/v1/wordpress/{wp_id}/auto-update"),
            Some(&admin_a),
            Some(json!({ "inject_fatal_slug": "broken-addon" })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(iso_res["run"]["rolled_back"], true);
        assert_eq!(iso_res["run"]["status"], "rolled_back_isolated");
        assert_eq!(iso_res["run"]["health_check_status"], 500);
        assert_eq!(iso_res["run"]["isolated_slugs"][0], "broken-addon");

        let exts = iso_res["extensions"].as_array().unwrap();
        let broken = exts.iter().find(|e| e["slug"] == "broken-addon").unwrap();
        assert_eq!(broken["active"], false);
        assert_eq!(broken["isolated_on_failure"], true);
        assert_eq!(broken["version"], "1.0.0"); // rolled back

        // Run clean auto-update -> woocommerce updates to 9.3.0
        let (s, upd_res) = call(
            &router,
            "POST",
            &format!("/v1/wordpress/{wp_id}/auto-update"),
            Some(&admin_a),
            Some(json!({})),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(upd_res["run"]["rolled_back"], false);
        assert_eq!(upd_res["run"]["health_check_status"], 200);
        assert_eq!(upd_res["run"]["updated_slugs"][0], "woocommerce");

        // 2. One-click Staging & Selective Production Push
        let (s, clone_res) = call(
            &router,
            "POST",
            &format!("/v1/wordpress/{wp_id}/staging"),
            Some(&admin_a),
            Some(json!({})),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        let clone_id = clone_res["clone"]["id"].as_str().unwrap();
        assert_eq!(
            clone_res["clone"]["staging_domain"],
            "staging.shop.example.test"
        );

        let (s, push_res) = call(
            &router,
            "POST",
            &format!("/v1/wordpress/{wp_id}/staging/{clone_id}/push"),
            Some(&admin_a),
            Some(json!({ "push_files": true, "push_db": false, "push_plugins": true })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(push_res["clone"]["status"], "pushed");
        assert_eq!(push_res["clone"]["last_push_files"], true);
        assert_eq!(push_res["clone"]["last_push_db"], false);
        assert_eq!(push_res["clone"]["last_push_plugins"], true);

        // 3. WPScan CVE Advisory Check
        let (s, cve_res) = call(
            &router,
            "POST",
            &format!("/v1/wordpress/{wp_id}/cve-scan"),
            Some(&admin_a),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert!(cve_res["scan"]["findings"].as_array().unwrap().len() >= 2);
        assert_eq!(cve_res["scan"]["risk_level"], "medium");

        // 4. Core Checksum Verification & Repair
        let (s, repair_res) = call(
            &router,
            "POST",
            &format!("/v1/wordpress/{wp_id}/checksum-repair"),
            Some(&admin_a),
            Some(json!({
                "mismatched_files": ["wp-includes/version.php", "wp-login.php"],
                "repair": true
            })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(repair_res["repair"]["status"], "repaired");
        assert_eq!(repair_res["repair"]["verified"], true);
        assert_eq!(
            repair_res["repair"]["repaired_files"]
                .as_array()
                .unwrap()
                .len(),
            2
        );

        // 5. URL-Rewriting Restore to a new domain
        let (s, rewrite_res) = call(
            &router,
            "POST",
            &format!("/v1/wordpress/{wp_id}/url-rewrite"),
            Some(&admin_a),
            Some(json!({
                "old_url": "https://shop.example.test",
                "new_url": "https://newshop.example.test"
            })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert!(rewrite_res["rewrite"]["replaced_count"].as_u64().unwrap() > 0);
        assert_eq!(rewrite_res["instance"]["domain"], "newshop.example.test");

        // 6. Redis Object Cache & WP Hardening
        let (s, redis_res) = put_json(
            &router,
            &format!("/v1/wordpress/{wp_id}/redis-cache"),
            &admin_a,
            json!({ "enabled": true }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(redis_res["config"]["redis_enabled"], true);
        assert!(redis_res["config"]["redis_hit_rate_pct"].as_f64().unwrap() > 90.0);

        let (s, hard_res) = put_json(
            &router,
            &format!("/v1/wordpress/{wp_id}/hardening"),
            &admin_a,
            json!({
                "disable_xmlrpc": true,
                "disallow_file_edit": true,
                "force_ssl_admin": true,
                "table_prefix_randomized": true
            }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(hard_res["config"]["disable_xmlrpc"], true);
        assert_eq!(hard_res["config"]["table_prefix_randomized"], true);
        assert_ne!(hard_res["config"]["table_prefix"], "wp_");

        // 7. Multi-Site Fleet View + Tenant Isolation
        let (s, fleet_a) = call(&router, "GET", "/v1/wordpress/fleet", Some(&admin_a), None).await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(fleet_a["fleet"]["total_sites"], 1);
        assert_eq!(fleet_a["fleet"]["redis_enabled_count"], 1);
        assert_eq!(fleet_a["fleet"]["hardened_sites_count"], 1);
        assert_eq!(fleet_a["fleet"]["isolated_extensions_count"], 1);
        assert_eq!(fleet_a["fleet"]["staging_clones_count"], 1);
        assert_eq!(
            fleet_a["fleet"]["sites"][0]["domain"],
            "newshop.example.test"
        );

        // Tenant B sees empty fleet and cannot access Tenant A's WP instance
        let (s, fleet_b) = call(&router, "GET", "/v1/wordpress/fleet", Some(&admin_b), None).await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(fleet_b["fleet"]["total_sites"], 0);

        let (s, _) = call(
            &router,
            "GET",
            &format!("/v1/wordpress/{wp_id}/extensions"),
            Some(&admin_b),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::NOT_FOUND);
    }
}

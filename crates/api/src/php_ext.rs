#![forbid(unsafe_code)]

//! Sprint 30 API: Multi-version PHP & extensions, isolated per-site PHP-FPM
//! pools, FPM profiler diagnostics, and protected phpMyAdmin sessions.

use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post, put},
    Json, Router,
};
use chrono::{Duration, Utc};
use fusionpanel_control_store::{
    ip_matches_cidr, is_supported_php_version, render_php_fpm_pool_config, site_socket_path,
    tenant_pool_user, valid_cidr, validate_php_extensions, validate_php_fpm_pool_spec,
    DatabaseEngine, PhpFpmPoolRecord, PhpFpmPoolSpec,
};
use identity::Permission;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::net::IpAddr;
use subtle::ConstantTimeEq;
use uuid::Uuid;

use super::{
    node_jobs,
    websites::{require_website_permission, website_authorization_context},
    AppState, ErrorDetail, ErrorResponse,
};

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/php/versions", get(list_php_versions))
        .route(
            "/v1/php/versions/{version}/extensions",
            put(update_php_extensions),
        )
        .route(
            "/v1/websites/{id}/php-pool",
            get(get_site_php_pool)
                .put(upsert_site_php_pool)
                .delete(delete_site_php_pool),
        )
        .route(
            "/v1/websites/{id}/php-pool/render",
            post(render_site_php_pool),
        )
        .route(
            "/v1/websites/{id}/php-pool/profiler",
            get(get_site_fpm_profiler),
        )
        .route(
            "/v1/databases/phpmyadmin/sessions",
            get(list_phpmyadmin_sessions),
        )
        .route(
            "/v1/databases/{id}/phpmyadmin/sessions",
            post(create_phpmyadmin_session),
        )
        .route(
            "/v1/databases/phpmyadmin/sessions/{session_id}/launch",
            post(launch_phpmyadmin_session),
        )
        .route(
            "/v1/databases/phpmyadmin/sessions/{session_id}/revoke",
            post(revoke_phpmyadmin_session),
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

fn forbidden(message: &'static str) -> ErrorResponse {
    ErrorResponse {
        error: ErrorDetail {
            code: "forbidden",
            message,
        },
    }
}

fn sha256_hex(raw: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(raw.as_bytes());
    format!("{:x}", hasher.finalize())
}

fn ensure_site_owned(
    store: &fusionpanel_control_store::ControlStore,
    site_id: Uuid,
    tenant_id: Uuid,
) -> Result<(), ErrorResponse> {
    match store.get_website_for_tenant(site_id, tenant_id) {
        Ok(_) => Ok(()),
        Err(fusionpanel_control_store::StoreError::WebsiteNotFound(_)) => {
            Err(not_found("Website not found"))
        }
        Err(_) => Err(node_jobs::internal_error()),
    }
}

async fn list_php_versions(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let tenant_id = context.tenant_id.to_uuid();
    let versions = state
        .control_store
        .lock()
        .await
        .list_php_versions_for_tenant(tenant_id)
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "versions": versions })))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdatePhpExtensionsRequest {
    extensions: Vec<String>,
}

async fn update_php_extensions(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(version): Path<String>,
    Json(req): Json<UpdatePhpExtensionsRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteUpdate, None)?;
    if !is_supported_php_version(&version) {
        return Err(bad_request("Unsupported PHP version"));
    }
    let normalized = validate_php_extensions(&req.extensions).map_err(bad_request)?;
    let tenant_id = context.tenant_id.to_uuid();
    let info = state
        .control_store
        .lock()
        .await
        .set_php_extensions_for_tenant(tenant_id, &version, &normalized, &Utc::now().to_rfc3339())
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "version": info })))
}

async fn get_site_php_pool(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let site_id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid site id"))?;
    let tenant_id = context.tenant_id.to_uuid();
    let store = state.control_store.lock().await;
    ensure_site_owned(&store, site_id, tenant_id)?;
    let pool = store
        .get_php_fpm_pool_for_site(tenant_id, site_id)
        .map_err(|_| node_jobs::internal_error())?;
    let rendered = pool.as_ref().map(render_php_fpm_pool_config);
    Ok(Json(json!({ "pool": pool, "rendered": rendered })))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct UpsertPhpPoolRequest {
    php_version: String,
    pm_mode: String,
    pm_max_children: u32,
    pm_start_servers: u32,
    pm_min_spare_servers: u32,
    pm_max_spare_servers: u32,
    memory_limit_mb: u32,
    max_execution_time_secs: u32,
    upload_max_filesize_mb: u32,
    #[serde(default)]
    ini_overrides: BTreeMap<String, String>,
}

impl From<UpsertPhpPoolRequest> for PhpFpmPoolSpec {
    fn from(r: UpsertPhpPoolRequest) -> Self {
        Self {
            php_version: r.php_version,
            pm_mode: r.pm_mode,
            pm_max_children: r.pm_max_children,
            pm_start_servers: r.pm_start_servers,
            pm_min_spare_servers: r.pm_min_spare_servers,
            pm_max_spare_servers: r.pm_max_spare_servers,
            memory_limit_mb: r.memory_limit_mb,
            max_execution_time_secs: r.max_execution_time_secs,
            upload_max_filesize_mb: r.upload_max_filesize_mb,
            ini_overrides: r.ini_overrides,
        }
    }
}

async fn upsert_site_php_pool(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
    Json(req): Json<UpsertPhpPoolRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteUpdate, None)?;
    let site_id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid site id"))?;
    let spec: PhpFpmPoolSpec = req.into();
    validate_php_fpm_pool_spec(&spec).map_err(bad_request)?;

    let tenant_id = context.tenant_id.to_uuid();
    let store = state.control_store.lock().await;
    ensure_site_owned(&store, site_id, tenant_id)?;
    let pool = store
        .upsert_php_fpm_pool(tenant_id, site_id, &spec, &Utc::now().to_rfc3339())
        .map_err(|_| node_jobs::internal_error())?;
    let rendered = render_php_fpm_pool_config(&pool);
    Ok(Json(json!({ "pool": pool, "rendered": rendered })))
}

async fn delete_site_php_pool(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteUpdate, None)?;
    let site_id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid site id"))?;
    let tenant_id = context.tenant_id.to_uuid();
    let store = state.control_store.lock().await;
    ensure_site_owned(&store, site_id, tenant_id)?;
    let deleted = store
        .delete_php_fpm_pool(tenant_id, site_id)
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "deleted": deleted })))
}

async fn render_site_php_pool(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
    Json(req): Json<UpsertPhpPoolRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let site_id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid site id"))?;
    let spec: PhpFpmPoolSpec = req.into();
    validate_php_fpm_pool_spec(&spec).map_err(bad_request)?;

    let tenant_id = context.tenant_id.to_uuid();
    let store = state.control_store.lock().await;
    ensure_site_owned(&store, site_id, tenant_id)?;
    let now = Utc::now().to_rfc3339();
    let user = tenant_pool_user(tenant_id);
    let preview = PhpFpmPoolRecord {
        id: Uuid::nil(),
        tenant_id,
        site_id,
        php_version: spec.php_version,
        pm_mode: spec.pm_mode,
        pm_max_children: spec.pm_max_children,
        pm_start_servers: spec.pm_start_servers,
        pm_min_spare_servers: spec.pm_min_spare_servers,
        pm_max_spare_servers: spec.pm_max_spare_servers,
        memory_limit_mb: spec.memory_limit_mb,
        max_execution_time_secs: spec.max_execution_time_secs,
        upload_max_filesize_mb: spec.upload_max_filesize_mb,
        socket_path: site_socket_path(site_id),
        pool_user: user.clone(),
        pool_group: user,
        ini_overrides: spec.ini_overrides,
        state: "preview".to_string(),
        created_at: now.clone(),
        updated_at: now,
    };
    let rendered = render_php_fpm_pool_config(&preview);
    Ok(Json(json!({ "rendered": rendered })))
}

async fn get_site_fpm_profiler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let site_id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid site id"))?;
    let tenant_id = context.tenant_id.to_uuid();
    let store = state.control_store.lock().await;
    ensure_site_owned(&store, site_id, tenant_id)?;
    let pool = store
        .get_php_fpm_pool_for_site(tenant_id, site_id)
        .map_err(|_| node_jobs::internal_error())?
        .ok_or_else(|| not_found("PHP-FPM pool not provisioned for this site"))?;
    let profiler = store.build_fpm_profiler_snapshot(&pool, &Utc::now().to_rfc3339());
    Ok(Json(json!({ "profiler": profiler })))
}

async fn list_phpmyadmin_sessions(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::DatabaseManage, None)?;
    let tenant_id = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let store = state.control_store.lock().await;
    let sessions = store
        .list_phpmyadmin_sessions(tenant_id, &now)
        .map_err(|_| node_jobs::internal_error())?;
    let audit_logs = store
        .list_phpmyadmin_audit_logs(tenant_id)
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({
        "sessions": sessions,
        "audit_logs": audit_logs,
    })))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CreatePhpMyAdminSessionRequest {
    allowed_cidr: String,
    #[serde(default = "default_ttl_minutes")]
    ttl_minutes: u32,
}

fn default_ttl_minutes() -> u32 {
    30
}

async fn create_phpmyadmin_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
    Json(req): Json<CreatePhpMyAdminSessionRequest>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::DatabaseManage, None)?;
    let database_id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid database id"))?;
    let cidr = req.allowed_cidr.trim();
    if !valid_cidr(cidr) {
        return Err(bad_request("Invalid allowed_cidr"));
    }
    if req.ttl_minutes == 0 || req.ttl_minutes > 240 {
        return Err(bad_request("ttl_minutes must be between 1 and 240"));
    }

    let tenant_id = context.tenant_id.to_uuid();
    let store = state.control_store.lock().await;
    let db = store
        .get_database_for_tenant(database_id, tenant_id)
        .map_err(|_| node_jobs::internal_error())?
        .ok_or_else(|| not_found("Database not found"))?;
    if db.engine != DatabaseEngine::Mariadb {
        return Err(bad_request(
            "phpMyAdmin sessions are only supported for MariaDB/MySQL databases",
        ));
    }

    let raw_token = format!("pma_{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let token_hash = sha256_hex(&raw_token);
    let token_hint = format!(
        "{}...{}",
        &raw_token[..8],
        &raw_token[raw_token.len() - 4..]
    );
    let now = Utc::now();
    let expires_at = (now + Duration::minutes(i64::from(req.ttl_minutes))).to_rfc3339();
    let session = store
        .create_phpmyadmin_session(
            tenant_id,
            db.id,
            &db.name,
            cidr,
            req.ttl_minutes,
            &token_hash,
            &token_hint,
            &expires_at,
            &now.to_rfc3339(),
        )
        .map_err(|_| node_jobs::internal_error())?;

    Ok((
        StatusCode::CREATED,
        Json(json!({
            "session": session,
            "launch_token": raw_token,
        })),
    ))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LaunchPhpMyAdminSessionRequest {
    launch_token: String,
    source_ip: String,
}

async fn launch_phpmyadmin_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(session_id_str): Path<String>,
    Json(req): Json<LaunchPhpMyAdminSessionRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::DatabaseManage, None)?;
    let session_id =
        Uuid::parse_str(&session_id_str).map_err(|_| bad_request("Invalid session id"))?;
    let source_ip: IpAddr = req
        .source_ip
        .trim()
        .parse()
        .map_err(|_| bad_request("Invalid source_ip"))?;

    let tenant_id = context.tenant_id.to_uuid();
    let now_rfc = Utc::now().to_rfc3339();
    let store = state.control_store.lock().await;
    let session = store
        .get_phpmyadmin_session(tenant_id, session_id, &now_rfc)
        .map_err(|_| node_jobs::internal_error())?
        .ok_or_else(|| not_found("phpMyAdmin session not found"))?;

    if session.status == "expired" {
        let _ = store.record_phpmyadmin_audit(
            tenant_id,
            session.id,
            session.database_id,
            "launch_denied_expired",
            Some(&source_ip.to_string()),
            "Launch denied: session expired",
            &now_rfc,
        );
        return Err(forbidden("phpMyAdmin session has expired"));
    }
    if session.status != "active" {
        let _ = store.record_phpmyadmin_audit(
            tenant_id,
            session.id,
            session.database_id,
            "launch_denied_inactive",
            Some(&source_ip.to_string()),
            &format!("Launch denied: session status is {}", session.status),
            &now_rfc,
        );
        return Err(forbidden("phpMyAdmin session is no longer active"));
    }

    if !ip_matches_cidr(source_ip, &session.allowed_cidr) {
        let _ = store.record_phpmyadmin_audit(
            tenant_id,
            session.id,
            session.database_id,
            "launch_denied_ip",
            Some(&source_ip.to_string()),
            &format!(
                "Launch denied: {source_ip} outside {}",
                session.allowed_cidr
            ),
            &now_rfc,
        );
        return Err(forbidden("Source IP is not in allowed_cidr"));
    }

    let expected_hash = store
        .get_phpmyadmin_session_token_hash(tenant_id, session_id)
        .map_err(|_| node_jobs::internal_error())?
        .ok_or_else(|| not_found("phpMyAdmin session not found"))?;
    let provided_hash = sha256_hex(req.launch_token.trim());
    if !bool::from(provided_hash.as_bytes().ct_eq(expected_hash.as_bytes())) {
        let _ = store.record_phpmyadmin_audit(
            tenant_id,
            session.id,
            session.database_id,
            "launch_denied_token",
            Some(&source_ip.to_string()),
            "Launch denied: invalid launch token",
            &now_rfc,
        );
        return Err(forbidden("Invalid phpMyAdmin launch token"));
    }

    store
        .consume_phpmyadmin_session(tenant_id, session_id, &now_rfc)
        .map_err(|_| node_jobs::internal_error())?;
    store
        .record_phpmyadmin_audit(
            tenant_id,
            session.id,
            session.database_id,
            "launched",
            Some(&source_ip.to_string()),
            &format!(
                "Launched single-use phpMyAdmin session for {}",
                session.database_name
            ),
            &now_rfc,
        )
        .map_err(|_| node_jobs::internal_error())?;

    let updated = store
        .get_phpmyadmin_session(tenant_id, session_id, &now_rfc)
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({
        "launched": true,
        "database_name": session.database_name,
        "session": updated,
    })))
}

async fn revoke_phpmyadmin_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(session_id_str): Path<String>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::DatabaseManage, None)?;
    let session_id =
        Uuid::parse_str(&session_id_str).map_err(|_| bad_request("Invalid session id"))?;
    let tenant_id = context.tenant_id.to_uuid();
    let now_rfc = Utc::now().to_rfc3339();
    let session = state
        .control_store
        .lock()
        .await
        .revoke_phpmyadmin_session(tenant_id, session_id, &now_rfc)
        .map_err(|_| node_jobs::internal_error())?
        .ok_or_else(|| not_found("phpMyAdmin session not found"))?;
    Ok(Json(json!({ "session": session })))
}

#[cfg(test)]
mod tests {
    use crate::app;
    use crate::telemetry::tests::{call, session, test_state};
    use axum::body::Body;
    use axum::http::{header, Request as HttpRequest, StatusCode};
    use http_body_util::BodyExt;
    use identity::Role;
    use serde_json::{json, Value};
    use tower::ServiceExt;
    use uuid::Uuid;

    async fn post_idem(
        router: &axum::Router,
        uri: &str,
        auth: &str,
        key: &str,
        body: Value,
    ) -> (StatusCode, Value) {
        let req = HttpRequest::builder()
            .method("POST")
            .uri(uri)
            .header(header::AUTHORIZATION, format!("Bearer {auth}"))
            .header("idempotency-key", key)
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
    async fn e2e_php_versions_pools_profiler_and_tenant_isolation() {
        let state = test_state();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();
        let admin_a = session(&state, tenant_a, Role::tenant_admin()).await;
        let admin_b = session(&state, tenant_b, Role::tenant_admin()).await;
        let router = app(state.clone());

        // 1. PHP versions & extensions
        let (s, vers) = call(&router, "GET", "/v1/php/versions", Some(&admin_a), None).await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(vers["versions"].as_array().unwrap().len(), 4);

        let (s, upd) = call(
            &router,
            "PUT",
            "/v1/php/versions/8.3/extensions",
            Some(&admin_a),
            Some(json!({ "extensions": ["opcache", "pdo_mysql", "redis", "intl"] })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(upd["version"]["version"], "8.3");
        assert!(upd["version"]["enabled_extensions"]
            .as_array()
            .unwrap()
            .contains(&json!("redis")));

        // Unsupported extension rejected
        let (s, _) = call(
            &router,
            "PUT",
            "/v1/php/versions/8.3/extensions",
            Some(&admin_a),
            Some(json!({ "extensions": ["opcache", "evil_ext"] })),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);

        // 2. Create a website for Tenant A
        let (s, site_res) = post_idem(
            &router,
            "/v1/websites",
            &admin_a,
            "s30-site-1",
            json!({
                "kind": "static",
                "domain": "php-app.example.test",
                "document_root": "/srv/fusionpanel/sites/php-app.example.test"
            }),
        )
        .await;
        assert_eq!(s, StatusCode::ACCEPTED);
        let site_id = site_res["site"]["id"].as_str().unwrap();

        // 3. Reject unsafe INI directives / path traversal
        let (s, _) = call(
            &router,
            "PUT",
            &format!("/v1/websites/{site_id}/php-pool"),
            Some(&admin_a),
            Some(json!({
                "php_version": "8.3",
                "pm_mode": "dynamic",
                "pm_max_children": 10,
                "pm_start_servers": 2,
                "pm_min_spare_servers": 1,
                "pm_max_spare_servers": 4,
                "memory_limit_mb": 256,
                "max_execution_time_secs": 30,
                "upload_max_filesize_mb": 32,
                "ini_overrides": { "auto_prepend_file": "/etc/passwd" }
            })),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);

        let (s, _) = call(
            &router,
            "PUT",
            &format!("/v1/websites/{site_id}/php-pool"),
            Some(&admin_a),
            Some(json!({
                "php_version": "8.3",
                "pm_mode": "dynamic",
                "pm_max_children": 10,
                "pm_start_servers": 2,
                "pm_min_spare_servers": 1,
                "pm_max_spare_servers": 4,
                "memory_limit_mb": 256,
                "max_execution_time_secs": 30,
                "upload_max_filesize_mb": 32,
                "ini_overrides": { "date.timezone": "../../etc/passwd" }
            })),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);

        // 4. Provision isolated PHP-FPM pool & verify rendered config + Nginx snippet
        let (s, pool_res) = call(
            &router,
            "PUT",
            &format!("/v1/websites/{site_id}/php-pool"),
            Some(&admin_a),
            Some(json!({
                "php_version": "8.3",
                "pm_mode": "dynamic",
                "pm_max_children": 12,
                "pm_start_servers": 2,
                "pm_min_spare_servers": 1,
                "pm_max_spare_servers": 4,
                "memory_limit_mb": 256,
                "max_execution_time_secs": 60,
                "upload_max_filesize_mb": 64,
                "ini_overrides": { "date.timezone": "UTC" }
            })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let expected_sock = format!("/run/php/fp-{site_id}.sock");
        assert_eq!(pool_res["pool"]["socket_path"], expected_sock);
        assert!(pool_res["rendered"]["fpm_pool_conf"]
            .as_str()
            .unwrap()
            .contains(&format!("listen = {expected_sock}")));
        assert!(pool_res["rendered"]["nginx_fastcgi_snippet"]
            .as_str()
            .unwrap()
            .contains(&format!("fastcgi_pass unix:{expected_sock};")));

        // 5. FPM Profiler diagnostics
        let (s, prof_res) = call(
            &router,
            "GET",
            &format!("/v1/websites/{site_id}/php-pool/profiler"),
            Some(&admin_a),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(prof_res["profiler"]["php_version"], "8.3");
        assert!(!prof_res["profiler"]["slow_log_entries"]
            .as_array()
            .unwrap()
            .is_empty());

        // 6. Tenant isolation: Tenant B cannot access or modify Tenant A's pool or profiler
        let (s, _) = call(
            &router,
            "GET",
            &format!("/v1/websites/{site_id}/php-pool"),
            Some(&admin_b),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::NOT_FOUND);

        let (s, _) = call(
            &router,
            "GET",
            &format!("/v1/websites/{site_id}/php-pool/profiler"),
            Some(&admin_b),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::NOT_FOUND);

        // 7. Delete pool
        let (s, del_res) = call(
            &router,
            "DELETE",
            &format!("/v1/websites/{site_id}/php-pool"),
            Some(&admin_a),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(del_res["deleted"], true);
    }

    #[tokio::test]
    async fn e2e_protected_phpmyadmin_sessions_ip_expiry_revocation() {
        let state = test_state();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();
        let admin_a = session(&state, tenant_a, Role::tenant_admin()).await;
        let admin_b = session(&state, tenant_b, Role::tenant_admin()).await;
        let router = app(state.clone());

        // Create a MariaDB and a PostgreSQL database
        let (s, maria_res) = post_idem(
            &router,
            "/v1/databases",
            &admin_a,
            "s30-maria-1",
            json!({ "name": "wp_maria", "engine": "mariadb" }),
        )
        .await;
        assert_eq!(s, StatusCode::ACCEPTED);
        let maria_id = maria_res["database"]["id"].as_str().unwrap();

        let (s, pg_res) = post_idem(
            &router,
            "/v1/databases",
            &admin_a,
            "s30-pg-1",
            json!({ "name": "app_pg", "engine": "postgresql" }),
        )
        .await;
        assert_eq!(s, StatusCode::ACCEPTED);
        let pg_id = pg_res["database"]["id"].as_str().unwrap();

        // PostgreSQL rejected for phpMyAdmin
        let (s, _) = call(
            &router,
            "POST",
            &format!("/v1/databases/{pg_id}/phpmyadmin/sessions"),
            Some(&admin_a),
            Some(json!({ "allowed_cidr": "203.0.113.0/24", "ttl_minutes": 15 })),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);

        // Create phpMyAdmin session for MariaDB
        let (s, sess_res) = call(
            &router,
            "POST",
            &format!("/v1/databases/{maria_id}/phpmyadmin/sessions"),
            Some(&admin_a),
            Some(json!({ "allowed_cidr": "203.0.113.0/24", "ttl_minutes": 15 })),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        let session_id = sess_res["session"]["id"].as_str().unwrap().to_string();
        let launch_token = sess_res["launch_token"].as_str().unwrap().to_string();
        assert_eq!(sess_res["session"]["launch_token_redacted"], true);

        // Listing sessions redacts launch_token
        let (s, list_res) = call(
            &router,
            "GET",
            "/v1/databases/phpmyadmin/sessions",
            Some(&admin_a),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert!(list_res["sessions"][0].get("launch_token").is_none());

        // IP outside CIDR is denied
        let (s, _) = call(
            &router,
            "POST",
            &format!("/v1/databases/phpmyadmin/sessions/{session_id}/launch"),
            Some(&admin_a),
            Some(json!({ "launch_token": launch_token, "source_ip": "198.51.100.5" })),
        )
        .await;
        assert_eq!(s, StatusCode::FORBIDDEN);

        // Tenant B cannot launch or revoke Tenant A's session
        let (s, _) = call(
            &router,
            "POST",
            &format!("/v1/databases/phpmyadmin/sessions/{session_id}/launch"),
            Some(&admin_b),
            Some(json!({ "launch_token": launch_token, "source_ip": "203.0.113.10" })),
        )
        .await;
        assert_eq!(s, StatusCode::NOT_FOUND);

        // Valid IP + valid token succeeds (single-use)
        let (s, launch_res) = call(
            &router,
            "POST",
            &format!("/v1/databases/phpmyadmin/sessions/{session_id}/launch"),
            Some(&admin_a),
            Some(json!({ "launch_token": launch_token, "source_ip": "203.0.113.10" })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(launch_res["launched"], true);
        assert_eq!(launch_res["session"]["status"], "consumed");

        // Second launch with same token is rejected
        let (s, _) = call(
            &router,
            "POST",
            &format!("/v1/databases/phpmyadmin/sessions/{session_id}/launch"),
            Some(&admin_a),
            Some(json!({ "launch_token": launch_token, "source_ip": "203.0.113.10" })),
        )
        .await;
        assert_eq!(s, StatusCode::FORBIDDEN);

        // Create another session and revoke it
        let (s, sess2_res) = call(
            &router,
            "POST",
            &format!("/v1/databases/{maria_id}/phpmyadmin/sessions"),
            Some(&admin_a),
            Some(json!({ "allowed_cidr": "10.0.0.0/8", "ttl_minutes": 10 })),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        let sess2_id = sess2_res["session"]["id"].as_str().unwrap();
        let sess2_tok = sess2_res["launch_token"].as_str().unwrap();

        let (s, rev_res) = call(
            &router,
            "POST",
            &format!("/v1/databases/phpmyadmin/sessions/{sess2_id}/revoke"),
            Some(&admin_a),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(rev_res["session"]["status"], "revoked");

        // Revoked session cannot be launched
        let (s, _) = call(
            &router,
            "POST",
            &format!("/v1/databases/phpmyadmin/sessions/{sess2_id}/launch"),
            Some(&admin_a),
            Some(json!({ "launch_token": sess2_tok, "source_ip": "10.0.0.5" })),
        )
        .await;
        assert_eq!(s, StatusCode::FORBIDDEN);

        // Audit log recorded events
        let (s, list_res) = call(
            &router,
            "GET",
            "/v1/databases/phpmyadmin/sessions",
            Some(&admin_a),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert!(list_res["audit_logs"].as_array().unwrap().len() >= 4);

        // Automatic expiry check: create an already-expired session in store and verify launch is denied
        let exp_token = "pma_expired_test_token";
        let exp_hash = super::sha256_hex(exp_token);
        let exp_sess = state
            .control_store
            .lock()
            .await
            .create_phpmyadmin_session(
                tenant_a,
                Uuid::parse_str(maria_id).unwrap(),
                "wp_maria",
                "203.0.113.0/24",
                5,
                &exp_hash,
                "pma_expi...oken",
                "2020-01-01T00:00:00+00:00",
                "2020-01-01T00:00:00+00:00",
            )
            .unwrap();
        assert_eq!(exp_sess.status, "expired");

        let (s, _) = call(
            &router,
            "POST",
            &format!("/v1/databases/phpmyadmin/sessions/{}/launch", exp_sess.id),
            Some(&admin_a),
            Some(json!({ "launch_token": exp_token, "source_ip": "203.0.113.10" })),
        )
        .await;
        assert_eq!(s, StatusCode::FORBIDDEN);
    }
}

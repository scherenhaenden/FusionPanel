#![forbid(unsafe_code)]

//! Sprint 32 API: Filesystem disk quota enforcement (HOST-13), bandwidth shaping
//! (HOST-14), per-user OS/systemd/AppArmor isolation (SEC-10), and edge image
//! optimization & content-negotiation preview (HOST-16).

use axum::{
    extract::{Path, Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use chrono::Utc;
use fusionpanel_agent_protocol::host_v2::{
    BandwidthRequest, HostOperation, HostRequest, QuotaRequest,
};
use fusionpanel_control_store::{
    compute_bandwidth_state, is_valid_apparmor_profile, is_valid_safe_abs_path,
    is_valid_systemd_slice, is_valid_unix_identifier, render_bandwidth_config,
    render_disk_quota_config, render_edge_optimization_config, render_isolation_config,
    BandwidthLimitSpec, DiskQuotaSpec, EdgeOptimizationSpec, StoreError, TenantIsolationSpec,
    SUPPORTED_BANDWIDTH_DRIVERS, SUPPORTED_QUOTA_DRIVERS,
};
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
        // HOST-13: Filesystem Disk Quota Enforcement
        .route(
            "/v1/websites/{id}/disk-quota",
            get(get_site_disk_quota)
                .put(upsert_site_disk_quota)
                .delete(delete_site_disk_quota),
        )
        .route(
            "/v1/websites/{id}/disk-quota/write-check",
            post(check_site_disk_write),
        )
        // HOST-14: Bandwidth Shaping
        .route(
            "/v1/websites/{id}/bandwidth-limit",
            get(get_site_bandwidth_limit)
                .put(upsert_site_bandwidth_limit)
                .delete(delete_site_bandwidth_limit),
        )
        .route(
            "/v1/websites/{id}/bandwidth-limit/check",
            post(check_site_bandwidth_cap),
        )
        // HOST-16: Edge Image Optimization & Content Negotiation Preview
        .route(
            "/v1/websites/{id}/edge-optimization",
            get(get_site_edge_optimization).put(upsert_site_edge_optimization),
        )
        .route(
            "/v1/websites/{id}/edge-optimization/preview",
            get(preview_site_edge_optimization),
        )
        // SEC-10: Per-User OS / Systemd / AppArmor Isolation
        .route(
            "/v1/security/isolation/profile",
            get(get_isolation_profile).put(upsert_isolation_profile),
        )
        .route(
            "/v1/security/isolation/verify-access",
            post(verify_isolation_access),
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

fn ensure_site_owned(
    store: &fusionpanel_control_store::ControlStore,
    site_id: Uuid,
    tenant_id: Uuid,
) -> Result<(), ErrorResponse> {
    match store.get_website_for_tenant(site_id, tenant_id) {
        Ok(_) => Ok(()),
        Err(StoreError::WebsiteNotFound(_)) => Err(not_found("Website not found")),
        Err(_) => Err(node_jobs::internal_error()),
    }
}

/// Live application is opt-in. The system administrator selects a registered node;
/// the agent independently checks its local tenant/site inventory. Without a node
/// this endpoint retains the legacy metadata-only behavior.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct HostApplyQuery {
    node_id: Option<Uuid>,
}

async fn enqueue_host_operation(
    state: &AppState,
    headers: &HeaderMap,
    node_id: Uuid,
    operation: HostOperation,
    fingerprint: Value,
) -> Result<String, ErrorResponse> {
    if !node_jobs::authorized_admin(state, headers) {
        return Err(node_jobs::unauthorized());
    }
    let key = fingerprint["key"]
        .as_str()
        .ok_or_else(|| bad_request("Missing scoped key"))?;
    let nodes = state
        .control_store
        .lock()
        .await
        .list_nodes()
        .map_err(|_| node_jobs::internal_error())?;
    if node_id.is_nil()
        || !nodes
            .iter()
            .any(|n| n.node_id == node_id && n.eligible && !n.revoked)
    {
        return Err(bad_request("Target node is not registered and eligible"));
    }
    let request = HostRequest {
        version: 2,
        request_id: Uuid::new_v4(),
        operation,
    };
    request
        .validate()
        .map_err(|_| bad_request("Invalid host operation"))?;
    let payload = serde_json::to_value(request).map_err(|_| node_jobs::internal_error())?;
    let fingerprint = json!({ "node_id": node_id, "operation": fingerprint });
    // The fingerprint excludes the generated request ID so retries reuse the job.
    let scoped_key = format!("host:{key}");
    let (id, _) = state
        .jobs_store
        .lock()
        .await
        .create_targeted_idempotent(
            "agent_operation",
            &payload,
            &scoped_key,
            &fingerprint,
            &node_id.to_string(),
        )
        .map_err(node_jobs::map_job_error)?;
    Ok(id)
}

fn scoped_host_key(
    headers: &HeaderMap,
    tenant: Uuid,
    site: Uuid,
    operation: &str,
) -> Result<String, ErrorResponse> {
    let key = headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .filter(|s| !s.trim().is_empty() && s.len() <= 60)
        .ok_or_else(|| bad_request("A valid Idempotency-Key is required for live application"))?;
    Ok(format!("{tenant}:{site}:{operation}:{key}"))
}

fn quota_operation(
    tenant_id: Uuid,
    site_id: Uuid,
    spec: &DiskQuotaSpec,
) -> Result<HostOperation, ErrorResponse> {
    // The agent uses its trusted mount and quota-tools. Loop images and custom
    // grace periods require separate drivers and are not represented in v2.
    if !matches!(spec.driver.as_str(), "quota" | "xfs_quota")
        || spec.mount_point != "/srv/fusionpanel/sites"
        || spec.grace_period_days != 7
    {
        return Err(bad_request(
            "Live quota requires quota-tools, the inventory mount and default grace period",
        ));
    }
    let soft = spec
        .soft_mb
        .checked_mul(1024)
        .ok_or_else(|| bad_request("Quota limit overflow"))?;
    let hard = spec
        .hard_mb
        .checked_mul(1024)
        .ok_or_else(|| bad_request("Quota limit overflow"))?;
    Ok(HostOperation::Quota(QuotaRequest {
        tenant_id,
        site_id,
        block_soft_kib: soft,
        block_hard_kib: hard,
        inode_soft: spec.inodes_limit,
        inode_hard: spec.inodes_limit,
    }))
}

fn bandwidth_operation(
    tenant_id: Uuid,
    site_id: Uuid,
    spec: &BandwidthLimitSpec,
) -> Result<HostOperation, ErrorResponse> {
    // Both tc and Nginx receive the same rate. Monthly caps remain control-plane
    // metadata until a metering/suspension driver is available.
    let rate = spec
        .rate_limit_kbps
        .checked_mul(1000)
        .ok_or_else(|| bad_request("Bandwidth rate overflow"))?;
    let burst = spec
        .burst_kb
        .checked_mul(1024)
        .ok_or_else(|| bad_request("Bandwidth burst overflow"))?;
    let nginx_rate = u32::try_from(rate / 8).map_err(|_| bad_request("Nginx rate overflow"))?;
    Ok(HostOperation::Bandwidth(BandwidthRequest {
        tenant_id,
        site_id,
        rate_bps: rate,
        burst_bytes: burst,
        nginx_bytes_per_second: nginx_rate,
    }))
}

// ---------------------------------------------------------------------------
// HOST-13: Filesystem Disk Quota Enforcement
// ---------------------------------------------------------------------------

async fn get_site_disk_quota(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let site_id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid website id"))?;
    let tenant_id = context.tenant_id.to_uuid();

    let store = state.control_store.lock().await;
    ensure_site_owned(&store, site_id, tenant_id)?;
    let quota = store
        .get_site_disk_quota(tenant_id, site_id)
        .map_err(|_| node_jobs::internal_error())?;
    let rendered = quota.as_ref().map(render_disk_quota_config);

    Ok(Json(json!({
        "quota": quota,
        "rendered": rendered,
    })))
}

async fn upsert_site_disk_quota(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
    Query(query): Query<HostApplyQuery>,
    Json(spec): Json<DiskQuotaSpec>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    let site_id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid website id"))?;
    require_website_permission(&context, Permission::SiteUpdate, Some(site_id))?;
    let tenant_id = context.tenant_id.to_uuid();

    if spec.hard_mb > (i64::MAX as u64) / 1024
        || spec.inodes_limit > i64::MAX as u64
        || spec.used_mb.is_some_and(|v| v > i64::MAX as u64)
        || spec.used_inodes.is_some_and(|v| v > i64::MAX as u64)
    {
        return Err(bad_request("Quota values exceed supported range"));
    }
    if !SUPPORTED_QUOTA_DRIVERS.contains(&spec.driver.as_str()) {
        return Err(bad_request("Unsupported quota driver"));
    }
    if spec.soft_mb == 0 || spec.hard_mb < spec.soft_mb || spec.inodes_limit == 0 {
        return Err(bad_request(
            "soft_mb must be > 0, hard_mb >= soft_mb, and inodes_limit > 0",
        ));
    }
    if !is_valid_safe_abs_path(&spec.mount_point) {
        return Err(bad_request("Invalid mount_point path"));
    }

    let job_id = if let Some(node_id) = query.node_id {
        {
            let store = state.control_store.lock().await;
            ensure_site_owned(&store, site_id, tenant_id)?;
        }
        let operation = quota_operation(tenant_id, site_id, &spec)?;
        let key = scoped_host_key(&headers, tenant_id, site_id, "quota")?;
        Some(
            enqueue_host_operation(
                &state,
                &headers,
                node_id,
                operation,
                json!({"kind":"quota", "spec":spec, "key":key}),
            )
            .await?,
        )
    } else {
        None
    };
    let now = Utc::now().to_rfc3339();
    let store = state.control_store.lock().await;
    ensure_site_owned(&store, site_id, tenant_id)?;
    let quota = store
        .upsert_site_disk_quota(tenant_id, site_id, &spec, &now)
        .map_err(|_| node_jobs::internal_error())?;
    let rendered = render_disk_quota_config(&quota);

    Ok(Json(json!({
        "quota": quota,
        "rendered": rendered,
        "job_id": job_id,
        "application_state": if job_id.is_some() { "pending" } else { "metadata_only" },
    })))
}

async fn delete_site_disk_quota(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteUpdate, None)?;
    let site_id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid website id"))?;
    let tenant_id = context.tenant_id.to_uuid();

    let store = state.control_store.lock().await;
    ensure_site_owned(&store, site_id, tenant_id)?;
    let deleted = store
        .delete_site_disk_quota(tenant_id, site_id)
        .map_err(|_| node_jobs::internal_error())?;
    if !deleted {
        return Err(not_found("Disk quota not found"));
    }
    Ok(Json(json!({ "deleted": true })))
}

#[derive(Debug, Deserialize)]
struct DiskWriteCheckRequest {
    write_mb: u64,
    #[serde(default)]
    inodes_delta: u64,
    #[serde(default)]
    commit: bool,
}

async fn check_site_disk_write(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
    Json(req): Json<DiskWriteCheckRequest>,
) -> Result<Response, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteUpdate, None)?;
    let site_id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid website id"))?;
    let tenant_id = context.tenant_id.to_uuid();

    let now = Utc::now().to_rfc3339();
    let store = state.control_store.lock().await;
    ensure_site_owned(&store, site_id, tenant_id)?;
    let quota = store
        .get_site_disk_quota(tenant_id, site_id)
        .map_err(|_| node_jobs::internal_error())?
        .ok_or_else(|| not_found("Disk quota not configured for website"))?;

    let projected_mb = quota.used_mb.saturating_add(req.write_mb);
    let projected_inodes = quota.used_inodes.saturating_add(req.inodes_delta);
    let hard_exceeded = projected_mb > quota.hard_mb || projected_inodes > quota.inodes_limit;
    let soft_exceeded = projected_mb > quota.soft_mb;

    if hard_exceeded {
        return Ok((
            StatusCode::INSUFFICIENT_STORAGE,
            Json(json!({
                "error": {
                    "code": "edquot",
                    "message": "EDQUOT: Disk quota hard limit exceeded",
                },
                "allowed": false,
                "errno": "EDQUOT",
                "http_status": 507,
                "soft_exceeded": true,
                "hard_exceeded": true,
                "projected_mb": projected_mb,
                "hard_mb": quota.hard_mb,
                "remaining_mb": quota.hard_mb.saturating_sub(quota.used_mb),
                "quota": quota,
            })),
        )
            .into_response());
    }

    let updated_quota = if req.commit {
        store
            .update_site_disk_usage(tenant_id, site_id, projected_mb, projected_inodes, &now)
            .map_err(|_| node_jobs::internal_error())?
            .unwrap_or(quota)
    } else {
        quota
    };

    Ok((
        StatusCode::OK,
        Json(json!({
            "allowed": true,
            "errno": null,
            "soft_exceeded": soft_exceeded,
            "hard_exceeded": false,
            "projected_mb": projected_mb,
            "remaining_mb": updated_quota.hard_mb.saturating_sub(updated_quota.used_mb),
            "quota": updated_quota,
        })),
    )
        .into_response())
}

// ---------------------------------------------------------------------------
// HOST-14: Bandwidth Shaping
// ---------------------------------------------------------------------------

async fn get_site_bandwidth_limit(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let site_id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid website id"))?;
    let tenant_id = context.tenant_id.to_uuid();

    let store = state.control_store.lock().await;
    ensure_site_owned(&store, site_id, tenant_id)?;
    let limit = store
        .get_site_bandwidth_limit(tenant_id, site_id)
        .map_err(|_| node_jobs::internal_error())?;
    let rendered = limit.as_ref().map(render_bandwidth_config);

    Ok(Json(json!({
        "limit": limit,
        "rendered": rendered,
    })))
}

async fn upsert_site_bandwidth_limit(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
    Query(query): Query<HostApplyQuery>,
    Json(spec): Json<BandwidthLimitSpec>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    let site_id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid website id"))?;
    require_website_permission(&context, Permission::SiteUpdate, Some(site_id))?;
    let tenant_id = context.tenant_id.to_uuid();

    if spec.rate_limit_kbps > i64::MAX as u64
        || spec.burst_kb > i64::MAX as u64
        || spec.monthly_cap_gb > i64::MAX as u64
        || spec
            .used_monthly_gb
            .is_some_and(|v| !v.is_finite() || v < 0.0)
    {
        return Err(bad_request("Bandwidth values exceed supported range"));
    }
    if !SUPPORTED_BANDWIDTH_DRIVERS.contains(&spec.driver.as_str()) {
        return Err(bad_request("Unsupported bandwidth driver"));
    }
    if spec.rate_limit_kbps == 0 || spec.burst_kb == 0 || spec.monthly_cap_gb == 0 {
        return Err(bad_request(
            "rate_limit_kbps, burst_kb, and monthly_cap_gb must be > 0",
        ));
    }

    let job_id = if let Some(node_id) = query.node_id {
        {
            let store = state.control_store.lock().await;
            ensure_site_owned(&store, site_id, tenant_id)?;
        }
        let operation = bandwidth_operation(tenant_id, site_id, &spec)?;
        let key = scoped_host_key(&headers, tenant_id, site_id, "bandwidth")?;
        Some(
            enqueue_host_operation(
                &state,
                &headers,
                node_id,
                operation,
                json!({"kind":"bandwidth", "spec":spec, "key":key}),
            )
            .await?,
        )
    } else {
        None
    };
    let now = Utc::now().to_rfc3339();
    let store = state.control_store.lock().await;
    ensure_site_owned(&store, site_id, tenant_id)?;
    let limit = store
        .upsert_site_bandwidth_limit(tenant_id, site_id, &spec, &now)
        .map_err(|_| node_jobs::internal_error())?;
    let rendered = render_bandwidth_config(&limit);

    Ok(Json(json!({
        "limit": limit,
        "rendered": rendered,
        "job_id": job_id,
        "application_state": if job_id.is_some() { "pending" } else { "metadata_only" },
        "limitations": ["monthly cap enforcement remains control-plane metadata"],
    })))
}

async fn delete_site_bandwidth_limit(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteUpdate, None)?;
    let site_id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid website id"))?;
    let tenant_id = context.tenant_id.to_uuid();

    let store = state.control_store.lock().await;
    ensure_site_owned(&store, site_id, tenant_id)?;
    let deleted = store
        .delete_site_bandwidth_limit(tenant_id, site_id)
        .map_err(|_| node_jobs::internal_error())?;
    if !deleted {
        return Err(not_found("Bandwidth limit not found"));
    }
    Ok(Json(json!({ "deleted": true })))
}

#[derive(Debug, Deserialize)]
struct BandwidthCheckRequest {
    transfer_gb: f64,
    #[serde(default)]
    commit: bool,
}

async fn check_site_bandwidth_cap(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
    Json(req): Json<BandwidthCheckRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteUpdate, None)?;
    let site_id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid website id"))?;
    let tenant_id = context.tenant_id.to_uuid();

    if req.transfer_gb < 0.0 || !req.transfer_gb.is_finite() {
        return Err(bad_request(
            "transfer_gb must be a finite non-negative number",
        ));
    }

    let now = Utc::now().to_rfc3339();
    let store = state.control_store.lock().await;
    ensure_site_owned(&store, site_id, tenant_id)?;
    let mut limit = store
        .get_site_bandwidth_limit(tenant_id, site_id)
        .map_err(|_| node_jobs::internal_error())?
        .ok_or_else(|| not_found("Bandwidth limit not configured for website"))?;

    let projected_gb = limit.used_monthly_gb + req.transfer_gb;
    let cap_exceeded = projected_gb > limit.monthly_cap_gb as f64;
    let allowed = !(cap_exceeded && limit.enforce_cap);

    if req.commit && allowed {
        limit = store
            .update_site_bandwidth_usage(tenant_id, site_id, projected_gb, &now)
            .map_err(|_| node_jobs::internal_error())?
            .unwrap_or(limit);
    } else if cap_exceeded {
        limit.state =
            compute_bandwidth_state(projected_gb, limit.monthly_cap_gb, limit.enforce_cap)
                .to_string();
    }

    let rendered = render_bandwidth_config(&limit);
    let remaining_gb = (limit.monthly_cap_gb as f64 - limit.used_monthly_gb).max(0.0);

    Ok(Json(json!({
        "allowed": allowed,
        "cap_exceeded": cap_exceeded,
        "action": if !allowed { "block" } else if cap_exceeded { "throttle" } else { "allow" },
        "projected_gb": projected_gb,
        "remaining_gb": remaining_gb,
        "limit": limit,
        "rendered": rendered,
    })))
}

// ---------------------------------------------------------------------------
// HOST-16: Edge Image Optimization & Content Negotiation Preview
// ---------------------------------------------------------------------------

async fn get_site_edge_optimization(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let site_id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid website id"))?;
    let tenant_id = context.tenant_id.to_uuid();

    let store = state.control_store.lock().await;
    ensure_site_owned(&store, site_id, tenant_id)?;
    let policy = store
        .get_site_edge_optimization_policy(tenant_id, site_id)
        .map_err(|_| node_jobs::internal_error())?;
    let rendered = policy.as_ref().map(render_edge_optimization_config);

    Ok(Json(json!({
        "policy": policy,
        "rendered": rendered,
    })))
}

async fn upsert_site_edge_optimization(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
    Json(spec): Json<EdgeOptimizationSpec>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteUpdate, None)?;
    let site_id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid website id"))?;
    let tenant_id = context.tenant_id.to_uuid();

    if spec.quality == 0 || spec.quality > 100 {
        return Err(bad_request("quality must be between 1 and 100"));
    }
    if spec.max_width_px < 64 || spec.max_width_px > 8192 {
        return Err(bad_request("max_width_px must be between 64 and 8192"));
    }

    let now = Utc::now().to_rfc3339();
    let store = state.control_store.lock().await;
    ensure_site_owned(&store, site_id, tenant_id)?;
    let policy = store
        .upsert_site_edge_optimization_policy(tenant_id, site_id, &spec, &now)
        .map_err(|_| node_jobs::internal_error())?;
    let rendered = render_edge_optimization_config(&policy);

    Ok(Json(json!({
        "policy": policy,
        "rendered": rendered,
    })))
}

async fn preview_site_edge_optimization(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<Response, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let site_id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid website id"))?;
    let tenant_id = context.tenant_id.to_uuid();

    let store = state.control_store.lock().await;
    ensure_site_owned(&store, site_id, tenant_id)?;
    let policy = store
        .get_site_edge_optimization_policy(tenant_id, site_id)
        .map_err(|_| node_jobs::internal_error())?
        .unwrap_or_else(|| fusionpanel_control_store::EdgeOptimizationRecord {
            id: Uuid::nil(),
            tenant_id,
            site_id,
            webp_enabled: true,
            avif_enabled: true,
            brotli_enabled: true,
            quality: 82,
            max_width_px: 1920,
            state: "default".to_string(),
            created_at: Utc::now().to_rfc3339(),
            updated_at: Utc::now().to_rfc3339(),
        });

    let accept_raw = headers
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    let accept_encoding_raw = headers
        .get(header::ACCEPT_ENCODING)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();

    let (negotiated_format, content_type, savings_pct) =
        if policy.avif_enabled && accept_raw.contains("image/avif") {
            ("avif", "image/avif", 52)
        } else if policy.webp_enabled && accept_raw.contains("image/webp") {
            ("webp", "image/webp", 34)
        } else {
            ("original", "image/jpeg", 0)
        };

    let content_encoding = if policy.brotli_enabled
        && accept_encoding_raw
            .split(',')
            .any(|part| part.trim().starts_with("br"))
    {
        "br"
    } else {
        "identity"
    };

    let mut resp = Json(json!({
        "site_id": site_id,
        "negotiated_format": negotiated_format,
        "content_type": content_type,
        "content_encoding": content_encoding,
        "vary": "Accept, Accept-Encoding",
        "quality": policy.quality,
        "max_width_px": policy.max_width_px,
        "estimated_savings_pct": savings_pct,
        "accept_header": accept_raw,
        "accept_encoding_header": accept_encoding_raw,
    }))
    .into_response();
    resp.headers_mut().insert(
        header::VARY,
        HeaderValue::from_static("Accept, Accept-Encoding"),
    );
    Ok(resp)
}

// ---------------------------------------------------------------------------
// SEC-10: Per-User OS / Systemd / AppArmor Isolation
// ---------------------------------------------------------------------------

async fn get_isolation_profile(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantRead, None)?;
    let tenant_id = context.tenant_id.to_uuid();

    let store = state.control_store.lock().await;
    let profile = store
        .get_tenant_isolation_profile(tenant_id)
        .map_err(|_| node_jobs::internal_error())?;
    let rendered = profile.as_ref().map(render_isolation_config);

    Ok(Json(json!({
        "profile": profile,
        "rendered": rendered,
    })))
}

async fn upsert_isolation_profile(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(spec): Json<TenantIsolationSpec>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant_id = context.tenant_id.to_uuid();

    if !is_valid_unix_identifier(&spec.unix_user) || !is_valid_unix_identifier(&spec.unix_group) {
        return Err(bad_request(
            "Invalid unix_user or unix_group (privileged or unsafe identifier rejected)",
        ));
    }
    if !is_valid_systemd_slice(&spec.systemd_slice) {
        return Err(bad_request("Invalid systemd_slice (must end with .slice)"));
    }
    if !is_valid_apparmor_profile(&spec.apparmor_profile) {
        return Err(bad_request("Invalid apparmor_profile"));
    }
    if !is_valid_safe_abs_path(&spec.chroot_jail) {
        return Err(bad_request("Invalid chroot_jail path"));
    }
    if spec.cpu_quota_pct == 0 || spec.memory_max_mb < 64 || spec.tasks_max < 8 {
        return Err(bad_request("Invalid cgroup resource limits"));
    }

    let now = Utc::now().to_rfc3339();
    let store = state.control_store.lock().await;
    let profile = store
        .upsert_tenant_isolation_profile(tenant_id, &spec, &now)
        .map_err(|_| node_jobs::internal_error())?;
    let rendered = render_isolation_config(&profile);

    Ok(Json(json!({
        "profile": profile,
        "rendered": rendered,
    })))
}

#[derive(Debug, Deserialize)]
struct VerifyIsolationAccessRequest {
    target_path: String,
    #[serde(default)]
    target_tenant_id: Option<Uuid>,
}

async fn verify_isolation_access(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<VerifyIsolationAccessRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantRead, None)?;
    let tenant_id = context.tenant_id.to_uuid();

    let store = state.control_store.lock().await;
    let profile = store
        .get_tenant_isolation_profile(tenant_id)
        .map_err(|_| node_jobs::internal_error())?
        .ok_or_else(|| not_found("Tenant isolation profile not configured"))?;

    let jail = profile.chroot_jail.trim_end_matches('/');
    let path_valid = is_valid_safe_abs_path(&req.target_path);
    let inside_jail =
        path_valid && (req.target_path == jail || req.target_path.starts_with(&format!("{jail}/")));
    let cross_tenant_target = req.target_tenant_id.is_some_and(|other| other != tenant_id);

    let (allowed, reason) = if !path_valid {
        (false, "Path rejected: traversal or invalid characters")
    } else if cross_tenant_target {
        (false, "AppArmor & chroot_jail denied cross-tenant access")
    } else if !inside_jail {
        (
            false,
            "AppArmor & chroot_jail denied access outside tenant jail",
        )
    } else {
        (true, "Access permitted within tenant chroot_jail")
    };

    Ok(Json(json!({
        "allowed": allowed,
        "decision": if allowed { "allow" } else { "deny" },
        "reason": reason,
        "unix_user": profile.unix_user,
        "apparmor_profile": profile.apparmor_profile,
        "chroot_jail": profile.chroot_jail,
        "target_path": req.target_path,
    })))
}

#[cfg(test)]
mod tests {
    use crate::{
        app,
        telemetry::tests::{session, test_state},
    };
    use axum::{
        body::Body,
        http::{header, Request as HttpRequest, StatusCode},
    };
    use http_body_util::BodyExt;
    use identity::Role;
    use serde_json::{json, Value};
    use tower::ServiceExt;
    use uuid::Uuid;

    async fn call(
        router: &axum::Router,
        method: &str,
        uri: &str,
        auth: Option<&str>,
        body: Option<Value>,
        extra_headers: &[(&str, &str)],
    ) -> (StatusCode, Value, axum::http::HeaderMap) {
        let mut builder = HttpRequest::builder().method(method).uri(uri);
        if let Some(tok) = auth {
            builder = builder.header(header::AUTHORIZATION, format!("Bearer {tok}"));
        }
        for (k, v) in extra_headers {
            builder = builder.header(*k, *v);
        }
        let req = if let Some(b) = body {
            builder
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(b.to_string()))
                .unwrap()
        } else {
            builder.body(Body::empty()).unwrap()
        };
        let resp = router.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let resp_headers = resp.headers().clone();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        let val = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, val, resp_headers)
    }

    async fn post_idem(
        router: &axum::Router,
        uri: &str,
        auth: &str,
        key: &str,
        body: Value,
    ) -> (StatusCode, Value) {
        let (status, val, _) = call(
            router,
            "POST",
            uri,
            Some(auth),
            Some(body),
            &[("idempotency-key", key)],
        )
        .await;
        (status, val)
    }

    #[tokio::test]
    async fn e2e_disk_quota_edquot_bandwidth_isolation_and_edge_optimization() {
        let state = test_state();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();
        let admin_a = session(&state, tenant_a, Role::tenant_admin()).await;
        let admin_b = session(&state, tenant_b, Role::tenant_admin()).await;
        let router = app(state.clone());

        // Create a website for Tenant A
        let (s, site_res) = post_idem(
            &router,
            "/v1/websites",
            &admin_a,
            "s32-site-1",
            json!({
                "kind": "static",
                "domain": "limits-app.example.test",
                "document_root": "/srv/fusionpanel/sites/limits-app.example.test"
            }),
        )
        .await;
        assert_eq!(s, StatusCode::ACCEPTED);
        let site_id = site_res["site"]["id"].as_str().unwrap();

        // 1. HOST-13: Disk Quota & EDQUOT enforcement
        let (s, q_res, _) = call(
            &router,
            "PUT",
            &format!("/v1/websites/{site_id}/disk-quota"),
            Some(&admin_a),
            Some(json!({
                "soft_mb": 500,
                "hard_mb": 1000,
                "inodes_limit": 50000,
                "driver": "xfs_quota",
                "used_mb": 800,
                "used_inodes": 1000
            })),
            &[],
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(q_res["quota"]["state"], "soft_exceeded");
        assert!(q_res["rendered"]["command_snippet"]
            .as_str()
            .unwrap()
            .contains("xfs_quota"));

        // Write within hard_mb succeeds
        let (s, ok_write, _) = call(
            &router,
            "POST",
            &format!("/v1/websites/{site_id}/disk-quota/write-check"),
            Some(&admin_a),
            Some(json!({ "write_mb": 150, "inodes_delta": 10, "commit": true })),
            &[],
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(ok_write["allowed"], true);
        assert_eq!(ok_write["quota"]["used_mb"], 950);

        // Write exceeding hard_mb returns 507 + EDQUOT
        let (s, edquot_res, _) = call(
            &router,
            "POST",
            &format!("/v1/websites/{site_id}/disk-quota/write-check"),
            Some(&admin_a),
            Some(json!({ "write_mb": 100, "inodes_delta": 1 })),
            &[],
        )
        .await;
        assert_eq!(s, StatusCode::INSUFFICIENT_STORAGE);
        assert_eq!(edquot_res["allowed"], false);
        assert_eq!(edquot_res["errno"], "EDQUOT");

        // Tenant B cannot read Tenant A's disk quota
        let (s, _, _) = call(
            &router,
            "GET",
            &format!("/v1/websites/{site_id}/disk-quota"),
            Some(&admin_b),
            None,
            &[],
        )
        .await;
        assert_eq!(s, StatusCode::NOT_FOUND);

        // 2. HOST-14: Bandwidth shaping & monthly cap check
        let (s, bw_res, _) = call(
            &router,
            "PUT",
            &format!("/v1/websites/{site_id}/bandwidth-limit"),
            Some(&admin_a),
            Some(json!({
                "rate_limit_kbps": 2048,
                "burst_kb": 512,
                "monthly_cap_gb": 100,
                "driver": "nginx_limit_rate",
                "enforce_cap": true,
                "used_monthly_gb": 95.0
            })),
            &[],
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert!(bw_res["rendered"]["nginx_snippet"]
            .as_str()
            .unwrap()
            .contains("limit_rate 2048k;"));
        assert!(bw_res["rendered"]["tc_htb_script"]
            .as_str()
            .unwrap()
            .contains("tc class replace"));

        // Monthly cap exceeded check
        let (s, bw_check, _) = call(
            &router,
            "POST",
            &format!("/v1/websites/{site_id}/bandwidth-limit/check"),
            Some(&admin_a),
            Some(json!({ "transfer_gb": 10.0 })),
            &[],
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(bw_check["allowed"], false);
        assert_eq!(bw_check["cap_exceeded"], true);
        assert_eq!(bw_check["action"], "block");

        // 3. SEC-10: Per-User OS / Systemd / AppArmor Isolation
        // Reject privileged root user
        let (s, _, _) = call(
            &router,
            "PUT",
            "/v1/security/isolation/profile",
            Some(&admin_a),
            Some(json!({
                "unix_user": "root",
                "unix_group": "root",
                "systemd_slice": "tenant-a.slice",
                "apparmor_profile": "fp-tenant-a",
                "chroot_jail": "/srv/fusionpanel/tenants/a"
            })),
            &[],
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);

        let (s, iso_res, _) = call(
            &router,
            "PUT",
            "/v1/security/isolation/profile",
            Some(&admin_a),
            Some(json!({
                "unix_user": "fp_tenanta",
                "unix_group": "fp_tenanta",
                "systemd_slice": "fp-tenant-a.slice",
                "apparmor_profile": "fp-tenant-a",
                "chroot_jail": "/srv/fusionpanel/tenants/tenant-a",
                "no_new_privileges": true,
                "private_tmp": true
            })),
            &[],
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert!(iso_res["rendered"]["systemd_slice_unit"]
            .as_str()
            .unwrap()
            .contains("NoNewPrivileges=yes"));
        assert!(iso_res["rendered"]["apparmor_profile_text"]
            .as_str()
            .unwrap()
            .contains("profile fp-tenant-a"));

        // Own jail path allowed
        let (s, allow_res, _) = call(
            &router,
            "POST",
            "/v1/security/isolation/verify-access",
            Some(&admin_a),
            Some(json!({
                "target_path": "/srv/fusionpanel/tenants/tenant-a/public_html/index.html"
            })),
            &[],
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(allow_res["allowed"], true);

        // Cross-tenant path denied
        let (s, deny_res, _) = call(
            &router,
            "POST",
            "/v1/security/isolation/verify-access",
            Some(&admin_a),
            Some(json!({
                "target_path": "/srv/fusionpanel/tenants/tenant-b/secrets.env",
                "target_tenant_id": tenant_b
            })),
            &[],
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(deny_res["allowed"], false);
        assert_eq!(deny_res["decision"], "deny");

        // 4. HOST-16: Edge Image Optimization & Content Negotiation Preview
        let (s, edge_res, _) = call(
            &router,
            "PUT",
            &format!("/v1/websites/{site_id}/edge-optimization"),
            Some(&admin_a),
            Some(json!({
                "webp_enabled": true,
                "avif_enabled": true,
                "brotli_enabled": true,
                "quality": 80,
                "max_width_px": 1600
            })),
            &[],
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert!(edge_res["rendered"]["nginx_snippet"]
            .as_str()
            .unwrap()
            .contains("brotli on;"));

        let (s, prev_avif, prev_headers) = call(
            &router,
            "GET",
            &format!("/v1/websites/{site_id}/edge-optimization/preview"),
            Some(&admin_a),
            None,
            &[
                ("accept", "image/avif,image/webp,image/*"),
                ("accept-encoding", "gzip, deflate, br"),
            ],
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(prev_avif["negotiated_format"], "avif");
        assert_eq!(prev_avif["content_type"], "image/avif");
        assert_eq!(prev_avif["content_encoding"], "br");
        assert_eq!(
            prev_headers.get("vary").and_then(|v| v.to_str().ok()),
            Some("Accept, Accept-Encoding")
        );

        let (s, prev_webp, _) = call(
            &router,
            "GET",
            &format!("/v1/websites/{site_id}/edge-optimization/preview"),
            Some(&admin_a),
            None,
            &[("accept", "image/webp,image/png")],
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(prev_webp["negotiated_format"], "webp");
        assert_eq!(prev_webp["content_encoding"], "identity");
    }
    #[tokio::test]
    async fn live_host_jobs_are_targeted_and_idempotent() {
        let state = test_state();
        let node = Uuid::new_v4();
        let other = Uuid::new_v4();
        let now = chrono::Utc::now().to_rfc3339();
        state
            .control_store
            .lock()
            .await
            .register_node_with_scope(node, "host-node", "test-hash", "general", &now)
            .unwrap();
        let tenant = Uuid::new_v4();
        let site = Uuid::new_v4();
        let operation = || {
            super::HostOperation::Quota(fusionpanel_agent_protocol::host_v2::QuotaRequest {
                tenant_id: tenant,
                site_id: site,
                block_soft_kib: 10,
                block_hard_kib: 20,
                inode_soft: 1,
                inode_hard: 2,
            })
        };
        let mut headers = axum::http::HeaderMap::new();
        assert!(super::enqueue_host_operation(
            &state,
            &headers,
            node,
            operation(),
            json!({"key":"a"})
        )
        .await
        .is_err());
        headers.insert(
            axum::http::header::AUTHORIZATION,
            axum::http::HeaderValue::from_static("Bearer test-admin-token"),
        );
        let first =
            super::enqueue_host_operation(&state, &headers, node, operation(), json!({"key":"a"}))
                .await
                .ok()
                .unwrap();
        let retry =
            super::enqueue_host_operation(&state, &headers, node, operation(), json!({"key":"a"}))
                .await
                .ok()
                .unwrap();
        assert_eq!(first, retry);
        let mut jobs = state.jobs_store.lock().await;
        assert!(jobs.claim(&other.to_string()).unwrap().is_none());
        let job = jobs.claim(&node.to_string()).unwrap().unwrap();
        assert_eq!(job.id, first);
        assert_eq!(job.payload["version"], 2);
    }
}

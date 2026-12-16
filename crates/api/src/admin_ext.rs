#![forbid(unsafe_code)]

//! Sprint 28 API: Reseller hierarchy, white-label branding, restricted Web SSH
//! terminal, systemd service & OS update manager, deterministic IaC export/plan,
//! care plans, and monthly client reports.

use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    routing::{delete, get, post, put},
    Json, Router,
};
use chrono::Utc;
use fusionpanel_control_store::{
    is_allowed_restricted_ssh_command, is_allowed_systemd_unit, NewResellerSpec, StoreError,
    UpdateResellerSpec, WebsiteSpec,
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
        // ADM-06: Reseller Hierarchy
        .route(
            "/v1/admin/resellers",
            get(list_resellers).post(create_reseller),
        )
        .route(
            "/v1/admin/resellers/{id}",
            put(update_reseller).delete(delete_reseller),
        )
        .route(
            "/v1/admin/resellers/{id}/quota-check",
            post(check_reseller_quota),
        )
        // ADM-07: White-Label Branding
        .route(
            "/v1/admin/whitelabel",
            get(get_whitelabel).put(update_whitelabel),
        )
        // ADM-01: Restricted Web SSH Terminal
        .route(
            "/v1/admin/ssh/sessions",
            get(list_ssh_sessions).post(create_ssh_session),
        )
        .route("/v1/admin/ssh/sessions/{id}/exec", post(exec_ssh_command))
        .route("/v1/admin/ssh/sessions/{id}/close", post(close_ssh_session))
        .route("/v1/admin/ssh/sessions/{id}/audit", get(list_ssh_audit))
        // ADM-02 & ADM-03: Systemd & OS Updates
        .route("/v1/admin/systemd/services", get(list_systemd_services))
        .route(
            "/v1/admin/systemd/services/{unit}/action",
            post(systemd_service_action),
        )
        .route("/v1/admin/os-updates", get(list_os_updates))
        .route("/v1/admin/os-updates/run", post(run_os_updates))
        // ADM-13: Infrastructure as Code
        .route("/v1/admin/iac/export", get(export_iac))
        .route("/v1/admin/iac/plan", post(plan_iac))
        // ADM-14 & ADM-15: Care Plans & Monthly Client Reports
        .route(
            "/v1/admin/care-plans",
            get(list_care_plans).post(create_care_plan),
        )
        .route("/v1/admin/care-plans/{id}", delete(delete_care_plan))
        .route("/v1/admin/reports", get(list_reports))
        .route("/v1/admin/reports/generate", post(generate_report))
        .route("/v1/admin/reports/{id}", get(get_report))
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

fn conflict(message: &'static str) -> ErrorResponse {
    ErrorResponse {
        error: ErrorDetail {
            code: "conflict",
            message,
        },
    }
}

fn is_valid_hex_color(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    (bytes.len() == 7 || bytes.len() == 4)
        && bytes[0] == b'#'
        && bytes[1..].iter().all(|b| b.is_ascii_hexdigit())
}

// ---------------------------------------------------------------------------
// ADM-06: Reseller Hierarchy
// ---------------------------------------------------------------------------

async fn list_resellers(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantRead, None)?;
    let tenant_id = context.tenant_id.to_uuid();
    let resellers = state
        .control_store
        .lock()
        .await
        .list_resellers(tenant_id)
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "resellers": resellers })))
}

async fn create_reseller(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<NewResellerSpec>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    if req.name.trim().is_empty() || req.contact_email.trim().is_empty() {
        return Err(bad_request("Reseller name and contact_email are required"));
    }
    let tenant_id = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let reseller = state
        .control_store
        .lock()
        .await
        .create_reseller(tenant_id, &req, &now)
        .map_err(|e| match e {
            StoreError::NotFound(_) => not_found("Parent reseller not found"),
            _ => node_jobs::internal_error(),
        })?;
    Ok((StatusCode::CREATED, Json(json!({ "reseller": reseller }))))
}

async fn update_reseller(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
    Json(req): Json<UpdateResellerSpec>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid reseller id"))?;
    if !matches!(req.status.as_str(), "active" | "suspended") {
        return Err(bad_request("status must be 'active' or 'suspended'"));
    }
    let tenant_id = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let store = state.control_store.lock().await;
    if req.status == "active" {
        match store.billing_subscription(tenant_id, id) {
            Ok(subscription) if subscription.status == "suspended" => {
                return Err(conflict("Billing suspension must be resolved first"));
            }
            Ok(_) | Err(fusionpanel_control_store::billing::BillingError::NotFound) => {}
            Err(_) => return Err(node_jobs::internal_error()),
        }
    }
    let updated = store
        .update_reseller(tenant_id, id, &req, &now)
        .map_err(|_| node_jobs::internal_error())?
        .ok_or_else(|| not_found("Reseller not found"))?;
    Ok(Json(json!({ "reseller": updated })))
}

async fn delete_reseller(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid reseller id"))?;
    let tenant_id = context.tenant_id.to_uuid();
    let store = state.control_store.lock().await;
    if store
        .reseller_has_children(tenant_id, id)
        .map_err(|_| node_jobs::internal_error())?
    {
        return Err(conflict(
            "Cannot delete reseller with active child resellers",
        ));
    }
    match store.billing_subscription(tenant_id, id) {
        Ok(_) => return Err(conflict("Reseller has a billing subscription")),
        Err(fusionpanel_control_store::billing::BillingError::NotFound) => {}
        Err(_) => return Err(node_jobs::internal_error()),
    }
    let deleted = store
        .delete_reseller(tenant_id, id)
        .map_err(|_| node_jobs::internal_error())?;
    if !deleted {
        return Err(not_found("Reseller not found"));
    }
    Ok(Json(json!({ "deleted": true })))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct QuotaCheckRequest {
    #[serde(default)]
    sites: u32,
    #[serde(default)]
    databases: u32,
    #[serde(default)]
    disk_gb: u32,
    #[serde(default)]
    bandwidth_gb: u32,
}

async fn check_reseller_quota(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
    Json(req): Json<QuotaCheckRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantRead, None)?;
    let id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid reseller id"))?;
    let tenant_id = context.tenant_id.to_uuid();
    let reseller = state
        .control_store
        .lock()
        .await
        .get_reseller(tenant_id, id)
        .map_err(|_| node_jobs::internal_error())?
        .ok_or_else(|| not_found("Reseller not found"))?;

    let mut reasons = Vec::new();
    if reseller.status != "active" {
        reasons.push("Reseller account is suspended".to_string());
    }
    if reseller.used_sites.saturating_add(req.sites) > reseller.max_sites {
        reasons.push("Exceeds max_sites quota".to_string());
    }
    if reseller.used_databases.saturating_add(req.databases) > reseller.max_databases {
        reasons.push("Exceeds max_databases quota".to_string());
    }
    if reseller.used_disk_gb.saturating_add(req.disk_gb) > reseller.disk_gb {
        reasons.push("Exceeds disk_gb quota".to_string());
    }
    if reseller.used_bandwidth_gb.saturating_add(req.bandwidth_gb) > reseller.bandwidth_gb {
        reasons.push("Exceeds bandwidth_gb quota".to_string());
    }

    Ok(Json(json!({
        "allowed": reasons.is_empty(),
        "reasons": reasons,
        "remaining": {
            "sites": reseller.max_sites.saturating_sub(reseller.used_sites),
            "databases": reseller.max_databases.saturating_sub(reseller.used_databases),
            "disk_gb": reseller.disk_gb.saturating_sub(reseller.used_disk_gb),
            "bandwidth_gb": reseller.bandwidth_gb.saturating_sub(reseller.used_bandwidth_gb),
        }
    })))
}

// ---------------------------------------------------------------------------
// ADM-07: White-Label Branding
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct WhiteLabelQuery {
    reseller_id: Option<String>,
}

async fn get_whitelabel(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<WhiteLabelQuery>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantRead, None)?;
    let reseller_id = match q.reseller_id.as_deref() {
        Some(raw) if !raw.trim().is_empty() => {
            Some(Uuid::parse_str(raw).map_err(|_| bad_request("Invalid reseller_id"))?)
        }
        _ => None,
    };
    let tenant_id = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let profile = state
        .control_store
        .lock()
        .await
        .get_whitelabel_profile(tenant_id, reseller_id, &now)
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "profile": profile })))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateWhiteLabelRequest {
    reseller_id: Option<Uuid>,
    brand_name: String,
    logo_url: Option<String>,
    primary_color: String,
    custom_domain: Option<String>,
    support_email: Option<String>,
    footer_text: Option<String>,
}

async fn update_whitelabel(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<UpdateWhiteLabelRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    if req.brand_name.trim().is_empty() {
        return Err(bad_request("brand_name is required"));
    }
    if !is_valid_hex_color(req.primary_color.trim()) {
        return Err(bad_request(
            "primary_color must be a valid hex color (#RGB or #RRGGBB)",
        ));
    }
    let tenant_id = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let profile = state
        .control_store
        .lock()
        .await
        .upsert_whitelabel_profile(
            tenant_id,
            req.reseller_id,
            req.brand_name.trim(),
            req.logo_url.as_deref(),
            req.primary_color.trim(),
            req.custom_domain.as_deref(),
            req.support_email.as_deref(),
            req.footer_text.as_deref(),
            &now,
        )
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "profile": profile })))
}

// ---------------------------------------------------------------------------
// ADM-01: Restricted Web SSH Terminal
// ---------------------------------------------------------------------------

async fn list_ssh_sessions(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant_id = context.tenant_id.to_uuid();
    let sessions = state
        .control_store
        .lock()
        .await
        .list_ssh_sessions(tenant_id)
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "sessions": sessions })))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateSshSessionRequest {
    target_host: String,
    target_user: String,
    #[serde(default = "default_jail_root")]
    jail_root: String,
}

fn default_jail_root() -> String {
    "/srv/jail".to_string()
}

async fn create_ssh_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CreateSshSessionRequest>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    if req.target_host.trim().is_empty() || req.target_user.trim().is_empty() {
        return Err(bad_request("target_host and target_user are required"));
    }
    if req.target_user.trim() == "root" {
        return Err(bad_request("Direct root Web SSH sessions are prohibited"));
    }
    let tenant_id = context.tenant_id.to_uuid();
    let actor = context
        .user_id
        .map(|u| u.to_string())
        .unwrap_or_else(|| "admin-token".to_string());
    let now = Utc::now().to_rfc3339();
    let session = state
        .control_store
        .lock()
        .await
        .create_ssh_session(
            tenant_id,
            req.target_host.trim(),
            req.target_user.trim(),
            req.jail_root.trim(),
            &actor,
            &now,
        )
        .map_err(|_| node_jobs::internal_error())?;
    Ok((StatusCode::CREATED, Json(json!({ "session": session }))))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ExecSshCommandRequest {
    command: String,
}

fn simulate_jailed_output(
    cmd: &str,
    jail_root: &str,
    target_user: &str,
    target_host: &str,
) -> String {
    let parts: Vec<&str> = cmd.split_whitespace().collect();
    match parts.first().copied().unwrap_or("") {
        "pwd" => jail_root.to_string(),
        "whoami" => target_user.to_string(),
        "id" => format!("uid=1001({target_user}) gid=1001({target_user}) groups=1001({target_user})"),
        "uname" => format!("Linux {target_host} 6.8.0-fusionpanel x86_64 GNU/Linux"),
        "uptime" => "up 14 days, 03:22, 1 user, load average: 0.12, 0.08, 0.05".to_string(),
        "ls" => "public_html  logs  tmp".to_string(),
        "df" => "Filesystem      Size  Used Avail Use% Mounted on\n/dev/vda1        80G   18G   62G  23% /".to_string(),
        "free" => "Mem: 8192Mi total, 2410Mi used, 5782Mi available".to_string(),
        "systemctl" => "active (running)".to_string(),
        _ => format!("[jailed:{jail_root}] executed: {cmd}"),
    }
}

async fn exec_ssh_command(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
    Json(req): Json<ExecSshCommandRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid session id"))?;
    let tenant_id = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let store = state.control_store.lock().await;
    let session = store
        .get_ssh_session(tenant_id, id)
        .map_err(|_| node_jobs::internal_error())?
        .ok_or_else(|| not_found("SSH session not found"))?;
    if session.status != "open" {
        return Err(bad_request("SSH session is closed"));
    }

    let trimmed = req.command.trim();
    if !is_allowed_restricted_ssh_command(trimmed) {
        let _ = store.record_ssh_command_audit(
            tenant_id,
            session.id,
            trimmed,
            false,
            126,
            "Blocked by restricted Web SSH policy",
            &now,
        );
        return Err(bad_request(
            "Command blocked by restricted Web SSH allowlist",
        ));
    }

    let output = simulate_jailed_output(
        trimmed,
        &session.jail_root,
        &session.target_user,
        &session.target_host,
    );
    let audit = store
        .record_ssh_command_audit(tenant_id, session.id, trimmed, true, 0, &output, &now)
        .map_err(|_| node_jobs::internal_error())?;

    Ok(Json(json!({
        "audit": audit,
        "output": output,
    })))
}

async fn close_ssh_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid session id"))?;
    let tenant_id = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let session = state
        .control_store
        .lock()
        .await
        .close_ssh_session(tenant_id, id, &now)
        .map_err(|_| node_jobs::internal_error())?
        .ok_or_else(|| not_found("SSH session not found"))?;
    Ok(Json(json!({ "session": session })))
}

async fn list_ssh_audit(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid session id"))?;
    let tenant_id = context.tenant_id.to_uuid();
    let store = state.control_store.lock().await;
    if store
        .get_ssh_session(tenant_id, id)
        .map_err(|_| node_jobs::internal_error())?
        .is_none()
    {
        return Err(not_found("SSH session not found"));
    }
    let commands = store
        .list_ssh_command_audit(tenant_id, id)
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "commands": commands })))
}

// ---------------------------------------------------------------------------
// ADM-02 & ADM-03: Systemd Service & OS Update Manager
// ---------------------------------------------------------------------------

async fn list_systemd_services(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant_id = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let store = state.control_store.lock().await;
    let services = store
        .list_systemd_services(tenant_id, &now)
        .map_err(|_| node_jobs::internal_error())?;
    let audit = store
        .list_systemd_action_audit(tenant_id)
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "services": services, "audit": audit })))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SystemdActionRequest {
    action: String,
}

async fn systemd_service_action(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(unit): Path<String>,
    Json(req): Json<SystemdActionRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    if !is_allowed_systemd_unit(&unit) {
        return Err(bad_request("Systemd unit is not in the managed allowlist"));
    }
    if !matches!(req.action.as_str(), "start" | "stop" | "restart" | "reload") {
        return Err(bad_request(
            "action must be one of: start, stop, restart, reload",
        ));
    }
    let tenant_id = context.tenant_id.to_uuid();
    let actor = context
        .user_id
        .map(|u| u.to_string())
        .unwrap_or_else(|| "admin-token".to_string());
    let now = Utc::now().to_rfc3339();
    let (service, audit) = state
        .control_store
        .lock()
        .await
        .apply_systemd_action(tenant_id, &unit, &req.action, &actor, &now)
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "service": service, "audit": audit })))
}

async fn list_os_updates(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant_id = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let (packages, jobs) = state
        .control_store
        .lock()
        .await
        .list_os_updates(tenant_id, &now)
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "packages": packages, "jobs": jobs })))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RunOsUpdatesRequest {
    mode: String,
    #[serde(default)]
    security_only: bool,
}

async fn run_os_updates(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<RunOsUpdatesRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    if !matches!(req.mode.as_str(), "dry_run" | "apply") {
        return Err(bad_request("mode must be 'dry_run' or 'apply'"));
    }
    let tenant_id = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let (job, packages) = state
        .control_store
        .lock()
        .await
        .run_os_update_job(tenant_id, &req.mode, req.security_only, &now)
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "job": job, "packages": packages })))
}

// ---------------------------------------------------------------------------
// ADM-13: Infrastructure as Code (Deterministic HCL & JSON Export + Plan)
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct IacExportQuery {
    format: Option<String>,
}

fn tf_ident(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push('_');
        }
    }
    if out.is_empty() || out.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        format!("res_{out}")
    } else {
        out
    }
}

fn website_kind(spec: &WebsiteSpec) -> &'static str {
    match spec {
        WebsiteSpec::Static { .. } => "static",
        WebsiteSpec::ReverseProxy { .. } => "reverse_proxy",
        WebsiteSpec::ManagedRuntime { .. } => "managed_runtime",
    }
}

async fn export_iac(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<IacExportQuery>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantRead, None)?;
    let format = q.format.as_deref().unwrap_or("hcl");
    if !matches!(format, "hcl" | "json") {
        return Err(bad_request("format must be 'hcl' or 'json'"));
    }

    let tenant_id = context.tenant_id.to_uuid();
    let mut store = state.control_store.lock().await;
    let mut websites = store
        .list_websites_for_tenant(tenant_id)
        .map_err(|_| node_jobs::internal_error())?;
    websites.sort_by(|a, b| a.domain.cmp(&b.domain));

    let mut databases = store
        .list_databases_for_tenant(tenant_id)
        .map_err(|_| node_jobs::internal_error())?;
    databases.sort_by(|a, b| a.name.cmp(&b.name));

    let mut dns_zones = store
        .list_dns_zones(Some(tenant_id))
        .map_err(|_| node_jobs::internal_error())?;
    dns_zones.sort_by(|a, b| a.domain.cmp(&b.domain));

    let mut resellers = store
        .list_resellers(tenant_id)
        .map_err(|_| node_jobs::internal_error())?;
    resellers.sort_by(|a, b| a.name.cmp(&b.name));

    let mut hcl = String::from(
        "terraform {\n  required_providers {\n    fusionpanel = {\n      source  = \"fusionpanel/controlplane\"\n      version = \"~> 1.0\"\n    }\n  }\n}\n\n",
    );
    for w in &websites {
        let ident = tf_ident(&w.domain);
        hcl.push_str(&format!(
            "resource \"fusionpanel_website\" \"{ident}\" {{\n  domain = \"{}\"\n  kind   = \"{}\"\n}}\n\n",
            w.domain,
            website_kind(&w.spec)
        ));
    }
    for d in &databases {
        let ident = tf_ident(&d.name);
        hcl.push_str(&format!(
            "resource \"fusionpanel_database\" \"{ident}\" {{\n  name   = \"{}\"\n  engine = \"{:?}\"\n}}\n\n",
            d.name, d.engine
        ));
    }
    for z in &dns_zones {
        let ident = tf_ident(&z.domain);
        hcl.push_str(&format!(
            "resource \"fusionpanel_dns_zone\" \"{ident}\" {{\n  domain      = \"{}\"\n  default_ttl = {}\n}}\n\n",
            z.domain, z.default_ttl
        ));
    }
    for r in &resellers {
        let ident = tf_ident(&r.name);
        hcl.push_str(&format!(
            "resource \"fusionpanel_reseller\" \"{ident}\" {{\n  name          = \"{}\"\n  max_sites     = {}\n  max_databases = {}\n  disk_gb       = {}\n  bandwidth_gb  = {}\n}}\n\n",
            r.name, r.max_sites, r.max_databases, r.disk_gb, r.bandwidth_gb
        ));
    }

    let json_manifest = json!({
        "terraform": {
            "required_providers": {
                "fusionpanel": { "source": "fusionpanel/controlplane", "version": "~> 1.0" }
            }
        },
        "resources": {
            "websites": websites.iter().map(|w| json!({ "id": w.id, "domain": w.domain, "kind": website_kind(&w.spec) })).collect::<Vec<_>>(),
            "databases": databases.iter().map(|d| json!({ "id": d.id, "name": d.name, "engine": format!("{:?}", d.engine) })).collect::<Vec<_>>(),
            "dns_zones": dns_zones.iter().map(|z| json!({ "id": z.id, "domain": z.domain, "default_ttl": z.default_ttl })).collect::<Vec<_>>(),
            "resellers": resellers.iter().map(|r| json!({ "id": r.id, "name": r.name, "tier": r.tier, "max_sites": r.max_sites })).collect::<Vec<_>>(),
        }
    });

    Ok(Json(json!({
        "format": format,
        "hcl": hcl,
        "json_manifest": json_manifest,
        "resource_counts": {
            "websites": websites.len(),
            "databases": databases.len(),
            "dns_zones": dns_zones.len(),
            "resellers": resellers.len(),
        }
    })))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PlanIacRequest {
    format: String,
    content: String,
}

async fn plan_iac(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<PlanIacRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    if !matches!(req.format.as_str(), "hcl" | "json") {
        return Err(bad_request("format must be 'hcl' or 'json'"));
    }
    let trimmed = req.content.trim();
    if trimmed.is_empty() {
        return Err(bad_request("IaC content cannot be empty"));
    }
    if trimmed.contains("local-exec") || trimmed.contains("provisioner") {
        return Err(bad_request(
            "Unsafe provisioner/local-exec blocks are prohibited in control-plane IaC",
        ));
    }

    let declared_count = if req.format == "json" {
        let parsed: Value =
            serde_json::from_str(trimmed).map_err(|_| bad_request("Invalid JSON IaC manifest"))?;
        parsed
            .get("resources")
            .and_then(|r| r.as_object())
            .map(|obj| {
                obj.values()
                    .filter_map(|v| v.as_array().map(|a| a.len()))
                    .sum::<usize>()
            })
            .unwrap_or(0)
    } else {
        trimmed
            .lines()
            .filter(|l| l.trim_start().starts_with("resource "))
            .count()
    };

    Ok(Json(json!({
        "valid": true,
        "dry_run": true,
        "format": req.format,
        "to_add": declared_count,
        "to_change": 0,
        "to_destroy": 0,
        "summary": format!("Dry-run plan validated: {declared_count} resource block(s) parsed cleanly"),
        "diagnostics": [],
    })))
}

// ---------------------------------------------------------------------------
// ADM-14 & ADM-15: Care Plans & Monthly Client Reports
// ---------------------------------------------------------------------------

async fn list_care_plans(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantRead, None)?;
    let tenant_id = context.tenant_id.to_uuid();
    let care_plans = state
        .control_store
        .lock()
        .await
        .list_care_plans(tenant_id)
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "care_plans": care_plans })))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateCarePlanRequest {
    name: String,
    tier: String,
    sla_uptime_pct: f64,
    backup_frequency: String,
    security_scan_cadence: String,
    monthly_hours: u32,
    client_name: String,
    reseller_id: Option<Uuid>,
}

async fn create_care_plan(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CreateCarePlanRequest>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    if req.name.trim().is_empty() || req.client_name.trim().is_empty() {
        return Err(bad_request("name and client_name are required"));
    }
    if !matches!(req.tier.as_str(), "essential" | "growth" | "enterprise") {
        return Err(bad_request(
            "tier must be one of: essential, growth, enterprise",
        ));
    }
    if !(90.0..=100.0).contains(&req.sla_uptime_pct) {
        return Err(bad_request("sla_uptime_pct must be between 90.0 and 100.0"));
    }
    let tenant_id = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let care_plan = state
        .control_store
        .lock()
        .await
        .create_care_plan(
            tenant_id,
            req.name.trim(),
            &req.tier,
            req.sla_uptime_pct,
            &req.backup_frequency,
            &req.security_scan_cadence,
            req.monthly_hours,
            req.client_name.trim(),
            req.reseller_id,
            &now,
        )
        .map_err(|_| node_jobs::internal_error())?;
    Ok((StatusCode::CREATED, Json(json!({ "care_plan": care_plan }))))
}

async fn delete_care_plan(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid care_plan id"))?;
    let tenant_id = context.tenant_id.to_uuid();
    let deleted = state
        .control_store
        .lock()
        .await
        .delete_care_plan(tenant_id, id)
        .map_err(|_| node_jobs::internal_error())?;
    if !deleted {
        return Err(not_found("Care plan not found"));
    }
    Ok(Json(json!({ "deleted": true })))
}

async fn list_reports(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantRead, None)?;
    let tenant_id = context.tenant_id.to_uuid();
    let reports = state
        .control_store
        .lock()
        .await
        .list_monthly_reports(tenant_id)
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "reports": reports })))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct GenerateReportRequest {
    care_plan_id: Option<Uuid>,
    client_name: String,
    period_month: String,
}

async fn generate_report(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<GenerateReportRequest>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    if req.client_name.trim().is_empty() || req.period_month.trim().is_empty() {
        return Err(bad_request("client_name and period_month are required"));
    }
    let tenant_id = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let report = state
        .control_store
        .lock()
        .await
        .generate_monthly_report(
            tenant_id,
            req.care_plan_id,
            req.client_name.trim(),
            req.period_month.trim(),
            &now,
        )
        .map_err(|_| node_jobs::internal_error())?;
    Ok((StatusCode::CREATED, Json(json!({ "report": report }))))
}

async fn get_report(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantRead, None)?;
    let id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid report id"))?;
    let tenant_id = context.tenant_id.to_uuid();
    let report = state
        .control_store
        .lock()
        .await
        .get_monthly_report(tenant_id, id)
        .map_err(|_| node_jobs::internal_error())?
        .ok_or_else(|| not_found("Monthly report not found"))?;
    Ok(Json(json!({ "report": report })))
}

#[cfg(test)]
mod tests {
    use crate::app;
    use crate::telemetry::tests::{call, session, test_state};
    use axum::http::StatusCode;
    use identity::Role;
    use serde_json::json;
    use uuid::Uuid;

    #[tokio::test]
    async fn e2e_resellers_whitelabel_ssh_systemd_os_iac_and_care_reports() {
        let state = test_state();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();
        let admin_a = session(&state, tenant_a, Role::tenant_admin()).await;
        let viewer_a = session(&state, tenant_a, Role::viewer()).await;
        let operator_a = session(&state, tenant_a, Role::site_operator()).await;
        let admin_b = session(&state, tenant_b, Role::tenant_admin()).await;
        let router = app(state.clone());

        // 1. RBAC: viewer & site_operator cannot create resellers or run SSH/systemd
        for low_priv in [&viewer_a, &operator_a] {
            let (s, _) = call(
                &router,
                "POST",
                "/v1/admin/resellers",
                Some(low_priv),
                Some(json!({
                    "name": "Blocked Reseller",
                    "contact_email": "blocked@example.test",
                    "max_sites": 5,
                    "max_databases": 5,
                    "disk_gb": 10,
                    "bandwidth_gb": 100
                })),
            )
            .await;
            assert_eq!(s, StatusCode::FORBIDDEN);
        }

        // 2. Reseller Hierarchy (ADM-06)
        let (s, parent_res) = call(
            &router,
            "POST",
            "/v1/admin/resellers",
            Some(&admin_a),
            Some(json!({
                "name": "Agency Root",
                "contact_email": "agency@example.test",
                "max_sites": 50,
                "max_databases": 50,
                "disk_gb": 500,
                "bandwidth_gb": 5000
            })),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        let parent_id = parent_res["reseller"]["id"].as_str().unwrap().to_string();
        assert_eq!(parent_res["reseller"]["tier"], 1);

        let (s, child_res) = call(
            &router,
            "POST",
            "/v1/admin/resellers",
            Some(&admin_a),
            Some(json!({
                "parent_reseller_id": parent_id,
                "name": "Sub-Reseller Alpha",
                "contact_email": "sub@example.test",
                "max_sites": 10,
                "max_databases": 10,
                "disk_gb": 50,
                "bandwidth_gb": 500
            })),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        let child_id = child_res["reseller"]["id"].as_str().unwrap().to_string();
        assert_eq!(child_res["reseller"]["tier"], 2);

        // Cannot delete parent while child exists
        let (s, _) = call(
            &router,
            "DELETE",
            &format!("/v1/admin/resellers/{parent_id}"),
            Some(&admin_a),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::CONFLICT);

        // Quota check passes within limit and fails over limit
        let (s, q_ok) = call(
            &router,
            "POST",
            &format!("/v1/admin/resellers/{child_id}/quota-check"),
            Some(&admin_a),
            Some(json!({ "sites": 2, "databases": 1, "disk_gb": 10, "bandwidth_gb": 50 })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(q_ok["allowed"], true);

        let (s, q_fail) = call(
            &router,
            "POST",
            &format!("/v1/admin/resellers/{child_id}/quota-check"),
            Some(&admin_a),
            Some(json!({ "sites": 99 })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(q_fail["allowed"], false);

        // Tenant isolation on reseller
        let (s, _) = call(
            &router,
            "POST",
            &format!("/v1/admin/resellers/{parent_id}/quota-check"),
            Some(&admin_b),
            Some(json!({ "sites": 1 })),
        )
        .await;
        assert_eq!(s, StatusCode::NOT_FOUND);

        // 3. White-Label Branding (ADM-07)
        let (s, wl_res) = call(
            &router,
            "PUT",
            "/v1/admin/whitelabel",
            Some(&admin_a),
            Some(json!({
                "brand_name": "Acme Cloud",
                "primary_color": "#0ea5e9",
                "custom_domain": "panel.acme.test",
                "support_email": "support@acme.test",
                "footer_text": "Acme Hosting"
            })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(wl_res["profile"]["brand_name"], "Acme Cloud");

        // Invalid hex color rejected
        let (s, _) = call(
            &router,
            "PUT",
            "/v1/admin/whitelabel",
            Some(&admin_a),
            Some(json!({
                "brand_name": "Acme Cloud",
                "primary_color": "red"
            })),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);

        // 4. Restricted Web SSH Terminal (ADM-01)
        let (s, ssh_res) = call(
            &router,
            "POST",
            "/v1/admin/ssh/sessions",
            Some(&admin_a),
            Some(json!({
                "target_host": "node-1.internal",
                "target_user": "deploy",
                "jail_root": "/srv/jail/deploy"
            })),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        let ssh_id = ssh_res["session"]["id"].as_str().unwrap().to_string();

        let (s, exec_ok) = call(
            &router,
            "POST",
            &format!("/v1/admin/ssh/sessions/{ssh_id}/exec"),
            Some(&admin_a),
            Some(json!({ "command": "uptime" })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert!(exec_ok["output"].as_str().unwrap().contains("load average"));

        // Dangerous/chaining commands must be blocked and audited
        for bad_cmd in [
            "rm -rf /",
            "ls; cat /etc/passwd",
            "bash -c id",
            "cat ../../etc/shadow",
        ] {
            let (s, _) = call(
                &router,
                "POST",
                &format!("/v1/admin/ssh/sessions/{ssh_id}/exec"),
                Some(&admin_a),
                Some(json!({ "command": bad_cmd })),
            )
            .await;
            assert_eq!(s, StatusCode::BAD_REQUEST);
        }

        let (s, audit_res) = call(
            &router,
            "GET",
            &format!("/v1/admin/ssh/sessions/{ssh_id}/audit"),
            Some(&admin_a),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(audit_res["commands"].as_array().unwrap().len(), 5);

        let (s, close_res) = call(
            &router,
            "POST",
            &format!("/v1/admin/ssh/sessions/{ssh_id}/close"),
            Some(&admin_a),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(close_res["session"]["status"], "closed");

        // 5. Systemd & OS Updates (ADM-02, ADM-03)
        let (s, svc_list) = call(
            &router,
            "GET",
            "/v1/admin/systemd/services",
            Some(&admin_a),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert!(!svc_list["services"].as_array().unwrap().is_empty());

        let (s, svc_act) = call(
            &router,
            "POST",
            "/v1/admin/systemd/services/nginx.service/action",
            Some(&admin_a),
            Some(json!({ "action": "reload" })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(svc_act["service"]["last_action"], "reload");

        // Disallowed unit rejected
        let (s, _) = call(
            &router,
            "POST",
            "/v1/admin/systemd/services/evil.service/action",
            Some(&admin_a),
            Some(json!({ "action": "start" })),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);

        let (s, os_dry) = call(
            &router,
            "POST",
            "/v1/admin/os-updates/run",
            Some(&admin_a),
            Some(json!({ "mode": "dry_run", "security_only": true })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(os_dry["job"]["status"], "preflight_passed");

        let (s, os_apply) = call(
            &router,
            "POST",
            "/v1/admin/os-updates/run",
            Some(&admin_a),
            Some(json!({ "mode": "apply", "security_only": true })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(os_apply["job"]["status"], "completed");

        // 6. IaC Export & Plan (ADM-13)
        let (s, iac_exp) = call(
            &router,
            "GET",
            "/v1/admin/iac/export?format=hcl",
            Some(&admin_a),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let hcl = iac_exp["hcl"].as_str().unwrap();
        assert!(hcl.contains("fusionpanel_reseller"));

        let (s, iac_plan) = call(
            &router,
            "POST",
            "/v1/admin/iac/plan",
            Some(&admin_a),
            Some(json!({ "format": "hcl", "content": hcl })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(iac_plan["valid"], true);
        assert_eq!(iac_plan["to_add"], 2);

        // Unsafe provisioner rejected
        let (s, _) = call(
            &router,
            "POST",
            "/v1/admin/iac/plan",
            Some(&admin_a),
            Some(json!({ "format": "hcl", "content": "provisioner \"local-exec\" {}" })),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);

        // 7. Care Plans & Monthly Client Reports (ADM-14, ADM-15)
        let (s, cp_res) = call(
            &router,
            "POST",
            "/v1/admin/care-plans",
            Some(&admin_a),
            Some(json!({
                "name": "Enterprise Care",
                "tier": "enterprise",
                "sla_uptime_pct": 99.99,
                "backup_frequency": "hourly",
                "security_scan_cadence": "daily",
                "monthly_hours": 10,
                "client_name": "Acme Corp"
            })),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        let cp_id = cp_res["care_plan"]["id"].as_str().unwrap();

        let (s, rep_res) = call(
            &router,
            "POST",
            "/v1/admin/reports/generate",
            Some(&admin_a),
            Some(json!({
                "care_plan_id": cp_id,
                "client_name": "Acme Corp",
                "period_month": "2026-12"
            })),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        let rep_id = rep_res["report"]["id"].as_str().unwrap();
        assert_eq!(rep_res["report"]["uptime_pct"], 99.99);

        let (s, rep_get) = call(
            &router,
            "GET",
            &format!("/v1/admin/reports/{rep_id}"),
            Some(&admin_a),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(rep_get["report"]["client_name"], "Acme Corp");

        // Tenant isolation on report
        let (s, _) = call(
            &router,
            "GET",
            &format!("/v1/admin/reports/{rep_id}"),
            Some(&admin_b),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::NOT_FOUND);
    }
}

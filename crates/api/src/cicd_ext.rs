#![forbid(unsafe_code)]

//! Sprint 31 API: Git-native CI/CD targets & signed webhooks,
//! Nixpacks/Buildpacks multi-language builds & failure diagnostics,
//! ephemeral preview environments, staging/production promotions,
//! scheduled deployment windows, two-person approval gates, and
//! GitHub Actions OIDC trust bindings & artifact digests.

use axum::{
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    routing::{delete, get, post},
    Json, Router,
};
use chrono::{DateTime, Duration, Utc};
use fusionpanel_agent_protocol::{
    ContainerResourceLimits, DeploymentPromotePayload, Operation, Request,
};
use fusionpanel_control_store::{
    is_supported_build_language, is_supported_build_system, simulate_build_execution,
    NewCicdGitTargetSpec, StoreError,
};
use identity::Permission;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use subtle::ConstantTimeEq;
use uuid::Uuid;

use super::{
    deployments, node_jobs,
    websites::{
        require_website_permission, website_authorization_context, WebsiteAuthorizationContext,
    },
    AppState, ErrorDetail, ErrorResponse,
};

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        // DEP-01 & DEP-02: Git targets & signed webhooks
        .route("/v1/cicd/targets", get(list_targets).post(create_target))
        .route("/v1/cicd/targets/{id}", delete(delete_target))
        .route("/v1/cicd/webhooks/{id}", post(receive_webhook))
        // DEP-03 & DEP-11: Builds & failure diagnostics
        .route("/v1/cicd/builds", get(list_builds))
        .route("/v1/cicd/targets/{id}/builds", post(trigger_build))
        .route("/v1/cicd/builds/{id}", get(get_build))
        // DEP-05: Ephemeral preview environments
        .route("/v1/cicd/previews", get(list_previews).post(create_preview))
        .route("/v1/cicd/previews/cleanup", post(cleanup_expired_previews))
        .route("/v1/cicd/previews/{id}", delete(cleanup_preview))
        // DEP-08: Scheduled deployment windows
        .route("/v1/cicd/windows", get(list_windows).post(create_window))
        .route("/v1/cicd/windows/{id}", delete(delete_window))
        // DEP-06 & DEP-09: Promotions & two-person approval gates
        .route(
            "/v1/cicd/promotions",
            get(list_promotions).post(request_promotion),
        )
        .route("/v1/cicd/promotions/{id}/approve", post(approve_promotion))
        .route(
            "/v1/cicd/promotions/{id}/release",
            post(release_approved_promotion),
        )
        .route("/v1/cicd/promotions/{id}/reject", post(reject_promotion))
        // DEP-12: GitHub Actions OIDC bindings & artifact digests
        .route(
            "/v1/cicd/oidc/bindings",
            get(list_oidc_bindings).post(create_oidc_binding),
        )
        .route("/v1/cicd/oidc/bindings/{id}", delete(delete_oidc_binding))
        .route(
            "/v1/cicd/oidc/artifacts",
            get(list_oidc_artifacts).post(register_oidc_artifact),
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

fn unauthorized(message: &'static str) -> ErrorResponse {
    ErrorResponse {
        error: ErrorDetail {
            code: "unauthorized",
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

fn conflict(message: &'static str) -> ErrorResponse {
    ErrorResponse {
        error: ErrorDetail {
            code: "conflict",
            message,
        },
    }
}

fn map_store_err(_err: StoreError) -> ErrorResponse {
    node_jobs::internal_error()
}

fn parse_uuid(raw: &str) -> Result<Uuid, ErrorResponse> {
    Uuid::parse_str(raw.trim()).map_err(|_| bad_request("Invalid UUID"))
}

fn resolve_operator(
    context: &WebsiteAuthorizationContext,
    headers: &HeaderMap,
    body_operator: Option<&str>,
) -> String {
    if let Some(uid) = &context.user_id {
        return uid.to_string();
    }
    if let Some(op) = body_operator.map(str::trim).filter(|s| !s.is_empty()) {
        return op.to_string();
    }
    if let Some(hdr) = headers
        .get("x-operator-id")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return hdr.to_string();
    }
    "admin".to_string()
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut k_pad = [0u8; 64];
    if key.len() > 64 {
        let mut hasher = Sha256::new();
        hasher.update(key);
        let digest = hasher.finalize();
        k_pad[..32].copy_from_slice(&digest);
    } else {
        k_pad[..key.len()].copy_from_slice(key);
    }

    let mut i_key_pad = [0x36u8; 64];
    let mut o_key_pad = [0x5cu8; 64];
    for i in 0..64 {
        i_key_pad[i] ^= k_pad[i];
        o_key_pad[i] ^= k_pad[i];
    }

    let mut inner = Sha256::new();
    inner.update(i_key_pad);
    inner.update(data);
    let inner_hash = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(o_key_pad);
    outer.update(inner_hash);
    let result = outer.finalize();
    let mut out = [0u8; 32];
    out.copy_from_slice(&result);
    out
}

fn verify_github_signature(secret: &str, body: &[u8], header_val: &str) -> bool {
    let Some(hex_sig) = header_val.strip_prefix("sha256=") else {
        return false;
    };
    let Ok(provided) = hex::decode(hex_sig.trim()) else {
        return false;
    };
    if provided.len() != 32 {
        return false;
    }
    let expected = hmac_sha256(secret.as_bytes(), body);
    bool::from(expected.ct_eq(&provided))
}

fn valid_sha256_digest(digest: &str) -> bool {
    let Some(hex_part) = digest.strip_prefix("sha256:") else {
        return false;
    };
    hex_part.len() == 64 && hex_part.bytes().all(|b| b.is_ascii_hexdigit())
}

// ---------------------------------------------------------------------------
// DEP-01 & DEP-02: Git Targets & Signed Webhook Receivers
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateGitTargetRequest {
    #[serde(default)]
    project_id: Option<Uuid>,
    name: String,
    repo_url: String,
    #[serde(default = "default_main_branch")]
    branch: String,
    #[serde(default = "default_provider")]
    provider: String,
    #[serde(default = "default_build_system")]
    build_system: String,
    #[serde(default = "default_language")]
    language: String,
    domain: String,
    webhook_secret: String,
    #[serde(default = "default_true")]
    auto_deploy: bool,
}

fn default_main_branch() -> String {
    "main".to_string()
}

fn default_provider() -> String {
    "github".to_string()
}

fn default_build_system() -> String {
    "nixpacks".to_string()
}

fn default_language() -> String {
    "nodejs".to_string()
}

fn default_true() -> bool {
    true
}

async fn list_targets(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let targets = state
        .control_store
        .lock()
        .await
        .list_cicd_git_targets(context.tenant_id.to_uuid())
        .map_err(map_store_err)?;
    Ok(Json(json!({ "targets": targets })))
}

async fn create_target(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CreateGitTargetRequest>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;

    let name = req.name.trim().to_string();
    let repo_url = req.repo_url.trim().to_string();
    let branch = req.branch.trim().to_string();
    let provider = req.provider.trim().to_lowercase();
    let build_system = req.build_system.trim().to_lowercase();
    let language = req.language.trim().to_lowercase();
    let domain = req.domain.trim().to_lowercase();
    let webhook_secret = req.webhook_secret.trim().to_string();

    if name.is_empty() || repo_url.is_empty() || branch.is_empty() || domain.is_empty() {
        return Err(bad_request(
            "name, repo_url, branch, and domain are required",
        ));
    }
    if !(repo_url.starts_with("https://")
        || repo_url.starts_with("http://")
        || repo_url.starts_with("git@"))
    {
        return Err(bad_request(
            "repo_url must start with https://, http://, or git@",
        ));
    }
    if !matches!(
        provider.as_str(),
        "github" | "gitlab" | "gitea" | "git_push"
    ) {
        return Err(bad_request(
            "provider must be one of github, gitlab, gitea, git_push",
        ));
    }
    if !is_supported_build_system(&build_system) {
        return Err(bad_request(
            "build_system must be nixpacks, buildpacks or podman-dockerfile",
        ));
    }
    if !is_supported_build_language(&language) {
        return Err(bad_request(
            "language must be one of nodejs, python, rust, go, static",
        ));
    }
    if webhook_secret.len() < 8 {
        return Err(bad_request("webhook_secret must be at least 8 characters"));
    }

    let spec = NewCicdGitTargetSpec {
        project_id: req.project_id,
        name,
        repo_url,
        branch,
        provider,
        build_system,
        language,
        domain,
        webhook_secret,
        auto_deploy: req.auto_deploy,
    };
    let now = Utc::now().to_rfc3339();
    let target = state
        .control_store
        .lock()
        .await
        .create_cicd_git_target(context.tenant_id.to_uuid(), &spec, &now)
        .map_err(map_store_err)?;
    Ok((StatusCode::CREATED, Json(json!({ "target": target }))))
}

async fn delete_target(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteDelete, None)?;
    let target_id = parse_uuid(&id)?;
    let deleted = state
        .control_store
        .lock()
        .await
        .delete_cicd_git_target(context.tenant_id.to_uuid(), target_id)
        .map_err(map_store_err)?;
    if !deleted {
        return Err(not_found("Git target not found"));
    }
    Ok(Json(json!({ "deleted": true })))
}

#[derive(Deserialize)]
struct WebhookPayload {
    #[serde(default)]
    commit_sha: Option<String>,
    #[serde(default)]
    after: Option<String>,
    #[serde(default)]
    branch: Option<String>,
    #[serde(default)]
    r#ref: Option<String>,
    #[serde(default)]
    pr_number: Option<u32>,
    #[serde(default)]
    create_preview: bool,
}

async fn receive_webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let target_id = parse_uuid(&id)?;
    let sig_header = headers
        .get("x-hub-signature-256")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| unauthorized("Missing X-Hub-Signature-256 header"))?;

    let (target, secret) = {
        let store = state.control_store.lock().await;
        store
            .get_cicd_git_target_with_secret(target_id)
            .map_err(map_store_err)?
            .ok_or_else(|| not_found("Git target not found"))?
    };

    if !verify_github_signature(&secret, &body, sig_header) {
        return Err(unauthorized("Invalid X-Hub-Signature-256 signature"));
    }

    let payload: WebhookPayload =
        serde_json::from_slice(&body).map_err(|_| bad_request("Invalid webhook JSON payload"))?;
    let commit_sha = payload
        .commit_sha
        .or(payload.after)
        .map(|s| s.trim().to_string())
        .filter(|s| s.len() >= 7)
        .ok_or_else(|| bad_request("commit_sha (or after) must be at least 7 characters"))?;
    let branch = payload
        .branch
        .or_else(|| {
            payload
                .r#ref
                .map(|r| r.trim_start_matches("refs/heads/").to_string())
        })
        .unwrap_or_else(|| target.branch.clone());

    let traceparent = match headers.get("traceparent") {
        Some(value) => {
            let raw = value
                .to_str()
                .map_err(|_| bad_request("Invalid W3C traceparent"))?;
            let (trace, span, flags) = fusionpanel_control_store::parse_traceparent(raw)
                .ok_or_else(|| bad_request("Invalid W3C traceparent"))?;
            Some(fusionpanel_control_store::format_traceparent(
                &trace, &span, &flags,
            ))
        }
        None => None,
    };
    let preview = payload.pr_number.is_some() || payload.create_preview;
    super::webhook_runtime::enqueue(
        &state,
        &target,
        commit_sha,
        branch,
        payload.pr_number,
        preview,
        traceparent,
    )
    .await
}

// ---------------------------------------------------------------------------
// DEP-03 & DEP-11: Multi-Language Builds & Failure Diagnostics
// ---------------------------------------------------------------------------

#[derive(Deserialize, Default)]
struct ListBuildsQuery {
    #[serde(default)]
    target_id: Option<String>,
}

async fn list_builds(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ListBuildsQuery>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let target_id = query.target_id.as_deref().map(parse_uuid).transpose()?;
    let builds = state
        .control_store
        .lock()
        .await
        .list_cicd_builds(context.tenant_id.to_uuid(), target_id)
        .map_err(map_store_err)?;
    Ok(Json(json!({ "builds": builds })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TriggerBuildRequest {
    commit_sha: String,
    #[serde(default)]
    branch: Option<String>,
    #[serde(default)]
    build_system: Option<String>,
    #[serde(default)]
    language: Option<String>,
    #[serde(default)]
    fail_phase: Option<String>,
}

async fn trigger_build(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(req): Json<TriggerBuildRequest>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let target_id = parse_uuid(&id)?;
    let tenant_id = context.tenant_id.to_uuid();

    let commit_sha = req.commit_sha.trim().to_string();
    if commit_sha.len() < 7 {
        return Err(bad_request("commit_sha must be at least 7 characters"));
    }

    let target = state
        .control_store
        .lock()
        .await
        .get_cicd_git_target(tenant_id, target_id)
        .map_err(map_store_err)?
        .ok_or_else(|| not_found("Git target not found"))?;

    let build_system = req
        .build_system
        .map(|s| s.trim().to_lowercase())
        .unwrap_or_else(|| target.build_system.clone());
    let language = req
        .language
        .map(|s| s.trim().to_lowercase())
        .unwrap_or_else(|| target.language.clone());
    let branch = req
        .branch
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| target.branch.clone());

    if !is_supported_build_system(&build_system) {
        return Err(bad_request(
            "build_system must be nixpacks, buildpacks or podman-dockerfile",
        ));
    }
    if !is_supported_build_language(&language) {
        return Err(bad_request(
            "language must be one of nodejs, python, rust, go, static",
        ));
    }

    if target.build_system == "podman-dockerfile" || build_system == "podman-dockerfile" {
        require_website_permission(&context, Permission::SiteDeploy, None)?;
        if target.build_system != build_system
            || language != target.language
            || req.fail_phase.is_some()
        {
            return Err(bad_request(
                "Host builds must use the configured target without simulated failures",
            ));
        }
        return super::webhook_runtime::enqueue_manual(&state, &target, commit_sha, branch).await;
    }
    let store = state.control_store.lock().await;
    let outcome = simulate_build_execution(
        &target.name,
        &build_system,
        &language,
        &commit_sha,
        req.fail_phase.as_deref(),
    );
    let now = Utc::now().to_rfc3339();
    let build = store
        .record_cicd_build(
            tenant_id,
            target.id,
            &commit_sha,
            &branch,
            &build_system,
            &language,
            "manual_push",
            &outcome,
            &now,
        )
        .map_err(map_store_err)?;

    Ok((
        StatusCode::CREATED,
        Json(json!({ "build": build, "execution_mode": "simulation" })),
    ))
}

async fn get_build(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let build_id = parse_uuid(&id)?;
    let build = state
        .control_store
        .lock()
        .await
        .get_cicd_build(context.tenant_id.to_uuid(), build_id)
        .map_err(map_store_err)?
        .ok_or_else(|| not_found("Build not found"))?;
    Ok(Json(json!({ "build": build })))
}

// ---------------------------------------------------------------------------
// DEP-05: Ephemeral Preview Environments
// ---------------------------------------------------------------------------

async fn list_previews(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let previews = state
        .control_store
        .lock()
        .await
        .list_cicd_previews(context.tenant_id.to_uuid())
        .map_err(map_store_err)?;
    Ok(Json(json!({ "previews": previews })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreatePreviewRequest {
    target_id: Uuid,
    build_id: Uuid,
    #[serde(default)]
    pr_number: Option<u32>,
    #[serde(default = "default_ttl_hours")]
    ttl_hours: u32,
}

fn default_ttl_hours() -> u32 {
    24
}

async fn create_preview(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CreatePreviewRequest>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    if req.ttl_hours == 0 || req.ttl_hours > 168 {
        return Err(bad_request("ttl_hours must be between 1 and 168"));
    }

    let tenant_id = context.tenant_id.to_uuid();
    let store = state.control_store.lock().await;
    let target = store
        .get_cicd_git_target(tenant_id, req.target_id)
        .map_err(map_store_err)?
        .ok_or_else(|| not_found("Git target not found"))?;
    let build = store
        .get_cicd_build(tenant_id, req.build_id)
        .map_err(map_store_err)?
        .ok_or_else(|| not_found("Build not found"))?;
    if build.status != "succeeded" {
        return Err(conflict("Cannot create preview from a failed build"));
    }

    let now = Utc::now();
    let expires_at = (now + Duration::hours(i64::from(req.ttl_hours))).to_rfc3339();
    let preview = store
        .create_cicd_preview(
            tenant_id,
            target.id,
            build.id,
            &build.commit_sha,
            &target.domain,
            req.pr_number,
            req.ttl_hours,
            &expires_at,
            &now.to_rfc3339(),
        )
        .map_err(map_store_err)?;
    Ok((StatusCode::CREATED, Json(json!({ "preview": preview }))))
}

async fn cleanup_preview(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteDelete, None)?;
    let preview_id = parse_uuid(&id)?;
    if let Some(result) =
        super::webhook_runtime::enqueue_cleanup(&state, context.tenant_id.to_uuid(), preview_id)
            .await?
    {
        return Ok(Json(result));
    }
    let now = Utc::now().to_rfc3339();
    let preview = state
        .control_store
        .lock()
        .await
        .update_cicd_preview_status(context.tenant_id.to_uuid(), preview_id, "cleaned_up", &now)
        .map_err(map_store_err)?
        .ok_or_else(|| not_found("Preview environment not found"))?;
    Ok(Json(json!({ "preview": preview })))
}

async fn cleanup_expired_previews(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteDelete, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now();
    let previews = state
        .control_store
        .lock()
        .await
        .list_cicd_previews(tenant)
        .map_err(map_store_err)?;
    let mut pending = 0;
    for preview in previews.iter().filter(|p| p.status == "active") {
        if DateTime::parse_from_rfc3339(&preview.expires_at).is_ok_and(|expires| expires <= now)
            && super::webhook_runtime::enqueue_cleanup(&state, tenant, preview.id)
                .await?
                .is_some()
        {
            pending += 1;
        }
    }
    let cleaned_up = state
        .control_store
        .lock()
        .await
        .cleanup_expired_cicd_previews(tenant, &now.to_rfc3339())
        .map_err(map_store_err)?;
    Ok(Json(
        json!({ "cleaned_up": cleaned_up, "cleanup_pending": pending }),
    ))
}

// ---------------------------------------------------------------------------
// DEP-08: Scheduled Deployment Windows
// ---------------------------------------------------------------------------

async fn list_windows(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let windows = state
        .control_store
        .lock()
        .await
        .list_cicd_deploy_windows(context.tenant_id.to_uuid())
        .map_err(map_store_err)?;
    Ok(Json(json!({ "windows": windows })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateDeployWindowRequest {
    #[serde(default)]
    target_id: Option<Uuid>,
    name: String,
    environment: String,
    window_start: String,
    window_end: String,
    #[serde(default = "default_true")]
    enabled: bool,
}

async fn create_window(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CreateDeployWindowRequest>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;

    let name = req.name.trim().to_string();
    let env = req.environment.trim().to_lowercase();
    if name.is_empty() {
        return Err(bad_request("Window name is required"));
    }
    if !matches!(env.as_str(), "staging" | "production") {
        return Err(bad_request("environment must be staging or production"));
    }
    let start_dt = DateTime::parse_from_rfc3339(req.window_start.trim())
        .map_err(|_| bad_request("window_start must be a valid RFC3339 timestamp"))?;
    let end_dt = DateTime::parse_from_rfc3339(req.window_end.trim())
        .map_err(|_| bad_request("window_end must be a valid RFC3339 timestamp"))?;
    if start_dt >= end_dt {
        return Err(bad_request("window_start must be before window_end"));
    }

    let now = Utc::now().to_rfc3339();
    let window = state
        .control_store
        .lock()
        .await
        .create_cicd_deploy_window(
            context.tenant_id.to_uuid(),
            req.target_id,
            &name,
            &env,
            &start_dt.to_rfc3339(),
            &end_dt.to_rfc3339(),
            req.enabled,
            &now,
        )
        .map_err(map_store_err)?;
    Ok((StatusCode::CREATED, Json(json!({ "window": window }))))
}

async fn delete_window(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteDelete, None)?;
    let window_id = parse_uuid(&id)?;
    let deleted = state
        .control_store
        .lock()
        .await
        .delete_cicd_deploy_window(context.tenant_id.to_uuid(), window_id)
        .map_err(map_store_err)?;
    if !deleted {
        return Err(not_found("Deployment window not found"));
    }
    Ok(Json(json!({ "deleted": true })))
}

// ---------------------------------------------------------------------------
// DEP-06 & DEP-09: Promotions & Two-Person Production Approval Gates
// ---------------------------------------------------------------------------

async fn list_promotions(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let promotions = state
        .control_store
        .lock()
        .await
        .list_cicd_promotions(context.tenant_id.to_uuid())
        .map_err(map_store_err)?;
    Ok(Json(json!({ "promotions": promotions })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RequestPromotionBody {
    target_id: Uuid,
    build_id: Uuid,
    #[serde(default)]
    preview_id: Option<Uuid>,
    target_environment: String,
    #[serde(default)]
    window_id: Option<Uuid>,
    #[serde(default)]
    requested_by: Option<String>,
}

fn is_within_window(now: DateTime<Utc>, start_str: &str, end_str: &str) -> bool {
    let Ok(start) = DateTime::parse_from_rfc3339(start_str) else {
        return false;
    };
    let Ok(end) = DateTime::parse_from_rfc3339(end_str) else {
        return false;
    };
    now >= start.with_timezone(&Utc) && now <= end.with_timezone(&Utc)
}

async fn request_promotion(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<RequestPromotionBody>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;

    let env = req.target_environment.trim().to_lowercase();
    if env == "production"
        && (context.is_admin_token || context.token_scopes.is_some() || context.user_id.is_none())
    {
        return Err(forbidden(
            "Production requests require an authenticated user session",
        ));
    }
    if !matches!(env.as_str(), "staging" | "production") {
        return Err(bad_request(
            "target_environment must be staging or production",
        ));
    }
    let tenant_id = context.tenant_id.to_uuid();
    let requested_by = resolve_operator(&context, &headers, req.requested_by.as_deref());
    let now_dt = Utc::now();
    let now_str = now_dt.to_rfc3339();

    let store = state.control_store.lock().await;
    let _target = store
        .get_cicd_git_target(tenant_id, req.target_id)
        .map_err(map_store_err)?
        .ok_or_else(|| not_found("Git target not found"))?;
    let build = store
        .get_cicd_build(tenant_id, req.build_id)
        .map_err(map_store_err)?
        .ok_or_else(|| not_found("Build not found"))?;
    if build.target_id != req.target_id {
        return Err(conflict("Build does not belong to this Git target"));
    }
    if build.status != "succeeded" {
        return Err(conflict("Cannot promote a failed build"));
    }

    let mut scheduled_for = None;
    let mut initial_status = if env == "production" {
        "pending_approval"
    } else {
        "deployed"
    };

    if let Some(wid) = req.window_id {
        let window = store
            .get_cicd_deploy_window(tenant_id, wid)
            .map_err(map_store_err)?
            .ok_or_else(|| not_found("Deployment window not found"))?;
        if env == "staging"
            && window.enabled
            && !is_within_window(now_dt, &window.window_start, &window.window_end)
        {
            initial_status = "scheduled";
            scheduled_for = Some(window.window_start);
        }
    }

    let promotion = store
        .create_cicd_promotion(
            tenant_id,
            req.target_id,
            req.build_id,
            req.preview_id,
            &env,
            &requested_by,
            initial_status,
            req.window_id,
            scheduled_for.as_deref(),
            &now_str,
        )
        .map_err(map_store_err)?;

    if env == "production" {
        store
            .record_cicd_production_requester(tenant_id, promotion.id, &requested_by)
            .map_err(map_store_err)?;
    }

    if let Some(pid) = req.preview_id {
        let _ = store.update_cicd_preview_status(tenant_id, pid, "promoted", &now_str);
    }

    Ok((StatusCode::CREATED, Json(json!({ "promotion": promotion }))))
}

/// A trusted external builder signs this exact release binding. The legacy
/// simulated build digest is never used as a release artifact.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AttestedReleaseRequest {
    image_digest: String,
    attestation: String,
}

fn release_attestation_bytes(
    tenant: Uuid,
    target: Uuid,
    build: Uuid,
    project: Uuid,
    commit: &str,
    image: &str,
) -> Vec<u8> {
    serde_json::to_vec(&(
        "fusionpanel.release.v1",
        tenant,
        target,
        build,
        project,
        commit,
        image,
    ))
    .expect("serialization of release identifiers")
}

fn verify_release_attestation(key: &[u8], message: &[u8], signature: &str) -> bool {
    let Some(hex_sig) = signature.strip_prefix("sha256=") else {
        return false;
    };
    let Ok(provided) = hex::decode(hex_sig) else {
        return false;
    };
    if key.len() != 32 || provided.len() != 32 {
        return false;
    }
    bool::from(hmac_sha256(key, message).ct_eq(&provided))
}

fn release_key() -> Option<Vec<u8>> {
    let encoded = std::env::var("FUSIONPANEL_RELEASE_ATTESTATION_KEY").ok()?;
    let key = hex::decode(encoded).ok()?;
    (key.len() == 32).then_some(key)
}

async fn release_approved_promotion(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(req): Json<AttestedReleaseRequest>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    if context.is_admin_token || context.token_scopes.is_some() {
        return Err(forbidden(
            "Release approval requires an authenticated user session",
        ));
    }
    let approver = context
        .user_id
        .ok_or_else(|| forbidden("User session required"))?
        .to_string();
    let tenant = context.tenant_id.to_uuid();
    let promotion_id = parse_uuid(&id)?;
    let image = req.image_digest.trim();
    if !fusionpanel_agent_protocol::valid_pinned_image_ref(image) {
        return Err(bad_request("A pinned OCI image reference is required"));
    }
    let key = release_key().ok_or_else(|| forbidden("Release attestation is not configured"))?;

    let (reservation, target, build) = {
        let mut store = state.control_store.lock().await;
        let promotion = store
            .get_cicd_promotion(tenant, promotion_id)
            .map_err(map_store_err)?
            .ok_or_else(|| not_found("Promotion not found"))?;
        if promotion.target_environment != "production" || promotion.window_id.is_some() {
            return Err(conflict(
                "Only unscheduled production promotions are supported",
            ));
        }
        if promotion.requested_by == approver {
            return Err(conflict("Requester cannot approve their own release"));
        }
        if !store
            .is_cicd_production_requester(tenant, promotion_id, &promotion.requested_by)
            .map_err(map_store_err)?
        {
            return Err(conflict(
                "Production request lacks authenticated requester provenance",
            ));
        }
        let target = store
            .get_cicd_git_target(tenant, promotion.target_id)
            .map_err(map_store_err)?
            .ok_or_else(|| not_found("Git target not found"))?;
        let project_id = target
            .project_id
            .ok_or_else(|| conflict("Git target has no deployment project"))?;
        let project = store
            .get_deployment_project_for_tenant(project_id, tenant)
            .map_err(map_store_err)?
            .ok_or_else(|| not_found("Deployment project not found"))?;
        match store
            .get_node_tenant(project.node_id)
            .map_err(map_store_err)?
        {
            Some(None) => {}
            Some(Some(owner)) if owner == tenant => {}
            _ => return Err(forbidden("Deployment node is outside this tenant")),
        }
        let build = store
            .get_cicd_build(tenant, promotion.build_id)
            .map_err(map_store_err)?
            .ok_or_else(|| not_found("Build not found"))?;
        if build.target_id != target.id
            || build.branch != target.branch
            || build.trigger_source != "webhook"
            || build.status != "succeeded"
            || !matches!(build.commit_sha.len(), 40 | 64)
            || !build.commit_sha.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(conflict(
                "Release requires a matching signed webhook build and full commit",
            ));
        }
        let message = release_attestation_bytes(
            tenant,
            target.id,
            build.id,
            project_id,
            &build.commit_sha,
            image,
        );
        if !verify_release_attestation(&key, &message, &req.attestation) {
            return Err(forbidden("Invalid release attestation"));
        }
        let link = store
            .get_cicd_release_link(tenant, promotion_id)
            .map_err(map_store_err)?;
        if let Some((_, old_image, old_approver)) = &link {
            if old_image != image || old_approver != &approver {
                return Err(conflict(
                    "Release approval already bound to another request",
                ));
            }
        } else if promotion.status != "pending_approval" {
            return Err(conflict("Promotion is not pending approval"));
        }
        let spec = fusionpanel_control_store::PromoteDeploymentSpec {
            revision_id: Uuid::new_v4(),
            image_digest: image.to_string(),
            source_ref: Some(build.branch.clone()),
            source_commit: Some(build.commit_sha.clone()),
            env: BTreeMap::new(),
            cpu_millicores: 500,
            memory_bytes: 64 * 1024 * 1024,
        };
        let scoped_key = format!("cicd-release:{tenant}:{promotion_id}");
        let fingerprint = format!("{scoped_key}:{project_id}:{image}:{approver}");
        let now = Utc::now().to_rfc3339();
        let reservation = store
            .reserve_deployment_promote(
                &scoped_key,
                &fingerprint,
                project_id,
                tenant,
                &spec,
                Uuid::new_v4(),
                &now,
            )
            .map_err(deployments::map_store_error)?;
        if let Some((job, _, _)) = link {
            if job != reservation.job_id.to_string() {
                return Err(conflict("Release job binding mismatch"));
            }
        } else {
            store
                .bind_cicd_release(
                    tenant,
                    promotion_id,
                    reservation.job_id,
                    image,
                    &approver,
                    &now,
                )
                .map_err(deployments::map_store_error)?;
        }
        (reservation, target, build)
    };

    let project = &reservation.project;
    let payload = DeploymentPromotePayload {
        project_id: project.id,
        tenant_id: tenant,
        node_id: project.node_id,
        revision_id: reservation.revision.id,
        revision_number: reservation.revision.revision_number,
        project_name: project.name.clone(),
        container_name: reservation.revision.container_name.clone(),
        image_digest: image.to_string(),
        container_port: project.container_port,
        health_path: project.health_path.clone(),
        resources: ContainerResourceLimits {
            cpu_millicores: 500,
            memory_bytes: 64 * 1024 * 1024,
            pids_limit: Some(128),
        },
        env: BTreeMap::new(),
        site_id: project.site_id,
        site_domain: project.domain.clone(),
        previous_revision_number: project.active_revision_number,
        previous_container_name: None,
    };
    let request = Request {
        version: 1,
        request_id: reservation.job_id,
        operation: Operation::DeploymentPromote(payload),
    };
    request
        .validate()
        .map_err(|_| bad_request("Invalid release operation"))?;
    let value = serde_json::to_value(request).map_err(|_| node_jobs::internal_error())?;
    let job_key = format!("cicd-release:{tenant}:{promotion_id}");
    let fingerprint = json!({"promotion": promotion_id, "target": target.id, "build": build.id,
                             "image": image, "approver": approver});
    let (job, _) = state
        .jobs_store
        .lock()
        .await
        .create_targeted_idempotent_with_id(
            "agent_operation",
            &value,
            &job_key,
            &fingerprint,
            &project.node_id.to_string(),
            &reservation.job_id.to_string(),
        )
        .map_err(node_jobs::map_job_error)?;
    if job != reservation.job_id.to_string() {
        return Err(node_jobs::internal_error());
    }
    Ok((
        StatusCode::ACCEPTED,
        Json(json!({"promotion_id": promotion_id, "job_id": job,
        "revision_id": reservation.revision.id, "replayed": reservation.replayed})),
    ))
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct ApprovePromotionBody {
    #[serde(default)]
    approver: Option<String>,
}

async fn approve_promotion(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Option<Json<ApprovePromotionBody>>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let promotion_id = parse_uuid(&id)?;
    let tenant_id = context.tenant_id.to_uuid();
    let body_approver = body.and_then(|b| b.0.approver);
    let approver = resolve_operator(&context, &headers, body_approver.as_deref());

    let store = state.control_store.lock().await;
    let existing = store
        .get_cicd_promotion(tenant_id, promotion_id)
        .map_err(map_store_err)?
        .ok_or_else(|| not_found("Promotion not found"))?;

    if existing.status != "pending_approval" {
        return Err(conflict("Promotion is not pending approval"));
    }

    if approver == existing.requested_by {
        return Err(conflict(
            "Requester cannot self-approve production promotion; a distinct second operator is required",
        ));
    }

    let now_dt = Utc::now();
    let mut final_status = "deployed";
    if let Some(wid) = existing.window_id {
        if let Some(window) = store
            .get_cicd_deploy_window(tenant_id, wid)
            .map_err(map_store_err)?
        {
            if window.enabled && !is_within_window(now_dt, &window.window_start, &window.window_end)
            {
                final_status = "scheduled";
            }
        }
    }

    let updated = store
        .approve_cicd_promotion(
            tenant_id,
            promotion_id,
            &approver,
            final_status,
            &now_dt.to_rfc3339(),
        )
        .map_err(map_store_err)?
        .ok_or_else(|| not_found("Promotion not found"))?;

    Ok(Json(json!({ "promotion": updated })))
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RejectPromotionBody {
    #[serde(default)]
    reviewer: Option<String>,
    #[serde(default)]
    reason: Option<String>,
}

async fn reject_promotion(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Option<Json<RejectPromotionBody>>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let promotion_id = parse_uuid(&id)?;
    let tenant_id = context.tenant_id.to_uuid();
    let (reviewer_opt, reason) = match body {
        Some(Json(b)) => (b.reviewer, b.reason),
        None => (None, None),
    };
    let reviewer = resolve_operator(&context, &headers, reviewer_opt.as_deref());

    let store = state.control_store.lock().await;
    let existing = store
        .get_cicd_promotion(tenant_id, promotion_id)
        .map_err(map_store_err)?
        .ok_or_else(|| not_found("Promotion not found"))?;
    if existing.status != "pending_approval" {
        return Err(conflict("Promotion is not pending approval"));
    }

    let updated = store
        .reject_cicd_promotion(
            tenant_id,
            promotion_id,
            &reviewer,
            reason.as_deref(),
            &Utc::now().to_rfc3339(),
        )
        .map_err(map_store_err)?
        .ok_or_else(|| not_found("Promotion not found"))?;

    Ok(Json(json!({ "promotion": updated })))
}

// ---------------------------------------------------------------------------
// DEP-12: GitHub Actions OIDC Trust Bindings & Artifact Digests
// ---------------------------------------------------------------------------

async fn list_oidc_bindings(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let bindings = state
        .control_store
        .lock()
        .await
        .list_cicd_oidc_bindings(context.tenant_id.to_uuid())
        .map_err(map_store_err)?;
    Ok(Json(json!({ "bindings": bindings })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateOidcBindingRequest {
    #[serde(default)]
    target_id: Option<Uuid>,
    repo: String,
    branch: String,
    oidc_subject: String,
    #[serde(default = "default_gh_issuer")]
    issuer: String,
}

fn default_gh_issuer() -> String {
    "https://token.actions.githubusercontent.com".to_string()
}

async fn create_oidc_binding(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CreateOidcBindingRequest>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;

    let repo = req.repo.trim().to_string();
    let branch = req.branch.trim().to_string();
    let oidc_subject = req.oidc_subject.trim().to_string();
    let issuer = req.issuer.trim().to_string();
    if repo.is_empty() || !repo.contains('/') || branch.is_empty() || oidc_subject.is_empty() {
        return Err(bad_request(
            "repo (owner/name), branch, and oidc_subject are required",
        ));
    }

    let now = Utc::now().to_rfc3339();
    let binding = state
        .control_store
        .lock()
        .await
        .create_cicd_oidc_binding(
            context.tenant_id.to_uuid(),
            req.target_id,
            &repo,
            &branch,
            &oidc_subject,
            &issuer,
            &now,
        )
        .map_err(map_store_err)?;
    Ok((StatusCode::CREATED, Json(json!({ "binding": binding }))))
}

async fn delete_oidc_binding(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteDelete, None)?;
    let binding_id = parse_uuid(&id)?;
    let deleted = state
        .control_store
        .lock()
        .await
        .delete_cicd_oidc_binding(context.tenant_id.to_uuid(), binding_id)
        .map_err(map_store_err)?;
    if !deleted {
        return Err(not_found("OIDC trust binding not found"));
    }
    Ok(Json(json!({ "deleted": true })))
}

async fn list_oidc_artifacts(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let artifacts = state
        .control_store
        .lock()
        .await
        .list_cicd_oidc_artifacts(context.tenant_id.to_uuid())
        .map_err(map_store_err)?;
    Ok(Json(json!({ "artifacts": artifacts })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RegisterOidcArtifactRequest {
    repo: String,
    branch: String,
    oidc_subject: String,
    artifact_name: String,
    digest: String,
    workflow_run_id: String,
}

async fn register_oidc_artifact(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<RegisterOidcArtifactRequest>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;

    let repo = req.repo.trim().to_string();
    let branch = req.branch.trim().to_string();
    let oidc_subject = req.oidc_subject.trim().to_string();
    let artifact_name = req.artifact_name.trim().to_string();
    let digest = req.digest.trim().to_lowercase();
    let workflow_run_id = req.workflow_run_id.trim().to_string();

    if artifact_name.is_empty() || workflow_run_id.is_empty() {
        return Err(bad_request(
            "artifact_name and workflow_run_id are required",
        ));
    }
    if !valid_sha256_digest(&digest) {
        return Err(bad_request(
            "digest must be formatted as sha256:<64-hex-chars>",
        ));
    }

    let tenant_id = context.tenant_id.to_uuid();
    let store = state.control_store.lock().await;
    let binding = store
        .find_matching_oidc_binding(tenant_id, &repo, &branch, &oidc_subject)
        .map_err(map_store_err)?
        .ok_or_else(|| {
            forbidden("No matching enabled OIDC trust binding for repo/branch/oidc_subject")
        })?;

    let now = Utc::now().to_rfc3339();
    let artifact = store
        .record_cicd_oidc_artifact(
            tenant_id,
            binding.id,
            binding.target_id,
            &repo,
            &branch,
            &oidc_subject,
            &artifact_name,
            &digest,
            &workflow_run_id,
            true,
            &now,
        )
        .map_err(map_store_err)?;
    Ok((StatusCode::CREATED, Json(json!({ "artifact": artifact }))))
}

// ---------------------------------------------------------------------------
// Sprint 31 E2E Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app;
    use crate::telemetry::tests::{session, test_state};
    use axum::{body::Body, http::Request};
    use http_body_util::BodyExt;
    use identity::Role;
    use tower::ServiceExt;

    async fn setup() -> (Router, AppState, Uuid, String) {
        let state = test_state();
        let tenant_id = Uuid::new_v4();
        let token = session(&state, tenant_id, Role::tenant_admin()).await;
        let router = app(state.clone());
        (router, state, tenant_id, token)
    }

    async fn json_body(resp: axum::response::Response) -> Value {
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        serde_json::from_slice(&bytes).unwrap()
    }

    fn sign_body(secret: &str, body: &[u8]) -> String {
        let mac = hmac_sha256(secret.as_bytes(), body);
        format!("sha256={}", hex::encode(mac))
    }

    #[tokio::test]
    async fn e2e_git_webhook_signature_and_preview() {
        let (router, _state, _tenant_id, token) = setup().await;

        // 1. Register Git target with secret (secret redacted in response)
        let create_resp = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/cicd/targets")
                    .header("Authorization", format!("Bearer {token}"))
                    .header("Content-Type", "application/json")
                    .body(Body::from(
                        json!({
                            "name": "web-app",
                            "repo_url": "https://github.com/acme/web-app.git",
                            "branch": "main",
                            "provider": "github",
                            "build_system": "nixpacks",
                            "language": "nodejs",
                            "domain": "acme.local",
                            "webhook_secret": "super-secret-webhook-key-99"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(create_resp.status(), StatusCode::CREATED);
        let created = json_body(create_resp).await;
        let target_id = created["target"]["id"].as_str().unwrap().to_string();
        assert!(created["target"].get("webhook_secret").is_none());
        assert_eq!(created["target"]["webhook_secret_redacted"], "****y-99");

        // 2. Reject invalid HMAC signature with 401
        let wh_payload = json!({
            "commit_sha": "0123456789abcdef0123456789abcdef01234567",
            "branch": "feat/login",
            "pr_number": 42
        })
        .to_string();
        let bad_sig_resp = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/cicd/webhooks/{target_id}"))
                    .header("X-Hub-Signature-256", "sha256=0000000000000000")
                    .header("Content-Type", "application/json")
                    .body(Body::from(wh_payload.clone()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_sig_resp.status(), StatusCode::UNAUTHORIZED);

        // A signed webhook must not fabricate a successful build without a bound node.
        let valid_sig = sign_body("super-secret-webhook-key-99", wh_payload.as_bytes());
        let response = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/cicd/webhooks/{target_id}"))
                    .header("X-Hub-Signature-256", valid_sig)
                    .header("Content-Type", "application/json")
                    .body(Body::from(wh_payload))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CONFLICT);
    }

    #[tokio::test]
    async fn e2e_multilang_build_and_failure_diagnostics() {
        let (router, _state, _tenant_id, token) = setup().await;

        let create_resp = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/cicd/targets")
                    .header("Authorization", format!("Bearer {token}"))
                    .header("Content-Type", "application/json")
                    .body(Body::from(
                        json!({
                            "name": "rust-api",
                            "repo_url": "https://github.com/acme/rust-api.git",
                            "branch": "main",
                            "provider": "github",
                            "build_system": "buildpacks",
                            "language": "rust",
                            "domain": "api.acme.local",
                            "webhook_secret": "rust-secret-1234"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        let target_id = json_body(create_resp).await["target"]["id"]
            .as_str()
            .unwrap()
            .to_string();

        // Trigger failing compile build
        let fail_resp = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/cicd/targets/{target_id}/builds"))
                    .header("Authorization", format!("Bearer {token}"))
                    .header("Content-Type", "application/json")
                    .body(Body::from(
                        json!({
                            "commit_sha": "deadbeef1234",
                            "build_system": "nixpacks",
                            "language": "rust",
                            "fail_phase": "compile"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(fail_resp.status(), StatusCode::CREATED);
        let fail_json = json_body(fail_resp).await;
        assert_eq!(fail_json["build"]["status"], "failed");
        assert_eq!(fail_json["build"]["exit_code"], 101);
        assert_eq!(fail_json["build"]["diagnostics"]["phase"], "compile");
        assert_eq!(
            fail_json["build"]["diagnostics"]["error_code"],
            "ERR_COMPILE_FAILED"
        );
        assert!(!fail_json["build"]["diagnostics"]["remediation"]
            .as_str()
            .unwrap()
            .is_empty());

        // Trigger successful Python buildpacks build
        let ok_resp = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/cicd/targets/{target_id}/builds"))
                    .header("Authorization", format!("Bearer {token}"))
                    .header("Content-Type", "application/json")
                    .body(Body::from(
                        json!({
                            "commit_sha": "feedface9999",
                            "build_system": "buildpacks",
                            "language": "python"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ok_resp.status(), StatusCode::CREATED);
        let ok_json = json_body(ok_resp).await;
        assert_eq!(ok_json["build"]["status"], "succeeded");
        assert_eq!(ok_json["build"]["exit_code"], 0);
        assert!(ok_json["build"]["image_digest"]
            .as_str()
            .unwrap()
            .contains("@sha256:"));
    }

    #[tokio::test]
    async fn e2e_two_person_approval_and_deploy_window() {
        let (router, state, tenant_id, alice_token) = setup().await;
        let bob_token = session(&state, tenant_id, Role::tenant_admin()).await;

        // Create target + successful build
        let t_resp = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/cicd/targets")
                    .header("Authorization", format!("Bearer {alice_token}"))
                    .header("Content-Type", "application/json")
                    .body(Body::from(
                        json!({
                            "name": "billing-svc",
                            "repo_url": "https://github.com/acme/billing.git",
                            "branch": "main",
                            "provider": "github",
                            "build_system": "nixpacks",
                            "language": "go",
                            "domain": "billing.acme.local",
                            "webhook_secret": "billing-secret-88"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        let target_id = json_body(t_resp).await["target"]["id"]
            .as_str()
            .unwrap()
            .to_string();

        let b_resp = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/cicd/targets/{target_id}/builds"))
                    .header("Authorization", format!("Bearer {alice_token}"))
                    .header("Content-Type", "application/json")
                    .body(Body::from(
                        json!({ "commit_sha": "cafe1234567" }).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        let build_id = json_body(b_resp).await["build"]["id"]
            .as_str()
            .unwrap()
            .to_string();

        // Create active deploy window covering now
        let win_start = (Utc::now() - Duration::hours(1)).to_rfc3339();
        let win_end = (Utc::now() + Duration::hours(2)).to_rfc3339();
        let w_resp = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/cicd/windows")
                    .header("Authorization", format!("Bearer {alice_token}"))
                    .header("Content-Type", "application/json")
                    .body(Body::from(
                        json!({
                            "target_id": target_id,
                            "name": "Prod Release Window",
                            "environment": "production",
                            "window_start": win_start,
                            "window_end": win_end
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(w_resp.status(), StatusCode::CREATED);
        let window_id = json_body(w_resp).await["window"]["id"]
            .as_str()
            .unwrap()
            .to_string();

        // Request production promotion as alice
        let p_resp = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/cicd/promotions")
                    .header("Authorization", format!("Bearer {alice_token}"))
                    .header("Content-Type", "application/json")
                    .body(Body::from(
                        json!({
                            "target_id": target_id,
                            "build_id": build_id,
                            "target_environment": "production",
                            "window_id": window_id,
                            "requested_by": "alice"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(p_resp.status(), StatusCode::CREATED);
        let promo_json = json_body(p_resp).await;
        assert_eq!(promo_json["promotion"]["status"], "pending_approval");
        let promo_id = promo_json["promotion"]["id"].as_str().unwrap().to_string();

        // Self-approval by alice must be rejected with 409 Conflict
        let self_app = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/cicd/promotions/{promo_id}/approve"))
                    .header("Authorization", format!("Bearer {alice_token}"))
                    .header("Content-Type", "application/json")
                    .body(Body::from(json!({}).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(self_app.status(), StatusCode::CONFLICT);

        // Distinct second operator bob approves -> deployed
        let bob_app = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/cicd/promotions/{promo_id}/approve"))
                    .header("Authorization", format!("Bearer {bob_token}"))
                    .header("Content-Type", "application/json")
                    .body(Body::from(json!({}).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bob_app.status(), StatusCode::OK);
        let bob_json = json_body(bob_app).await;
        assert_eq!(bob_json["promotion"]["status"], "deployed");
        assert!(bob_json["promotion"]["approved_by"].is_string());
        assert_ne!(
            bob_json["promotion"]["approved_by"],
            bob_json["promotion"]["requested_by"]
        );
    }

    #[tokio::test]
    async fn e2e_oidc_trust_binding_and_artifact_verification() {
        let (router, _state, _tenant_id, token) = setup().await;

        // Unbound artifact registration must fail with 403
        let digest = format!("sha256:{}", "a".repeat(64));
        let unbound = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/cicd/oidc/artifacts")
                    .header("Authorization", format!("Bearer {token}"))
                    .header("Content-Type", "application/json")
                    .body(Body::from(
                        json!({
                            "repo": "acme/web-app",
                            "branch": "main",
                            "oidc_subject": "repo:acme/web-app:ref:refs/heads/main",
                            "artifact_name": "web-app-bundle.tar.gz",
                            "digest": digest,
                            "workflow_run_id": "run-1001"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unbound.status(), StatusCode::FORBIDDEN);

        // Create OIDC trust binding
        let bind_resp = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/cicd/oidc/bindings")
                    .header("Authorization", format!("Bearer {token}"))
                    .header("Content-Type", "application/json")
                    .body(Body::from(
                        json!({
                            "repo": "acme/web-app",
                            "branch": "main",
                            "oidc_subject": "repo:acme/web-app:ref:refs/heads/main"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bind_resp.status(), StatusCode::CREATED);

        // Now artifact registration succeeds and is verified
        let bound_resp = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/cicd/oidc/artifacts")
                    .header("Authorization", format!("Bearer {token}"))
                    .header("Content-Type", "application/json")
                    .body(Body::from(
                        json!({
                            "repo": "acme/web-app",
                            "branch": "main",
                            "oidc_subject": "repo:acme/web-app:ref:refs/heads/main",
                            "artifact_name": "web-app-bundle.tar.gz",
                            "digest": digest,
                            "workflow_run_id": "run-1001"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bound_resp.status(), StatusCode::CREATED);
        let art_json = json_body(bound_resp).await;
        assert_eq!(art_json["artifact"]["verified"], true);
    }
}

#[cfg(test)]
#[path = "cicd_release_tests.rs"]
mod release_tests;

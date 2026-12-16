#![forbid(unsafe_code)]

//! Sprint 36 API: Cryptographic hash-chained audit log & WORM/syslog export
//! (SEC-13), per-site Content Security Policy builder & violation reporting
//! (SEC-16), SLSA/Cosign release provenance verification (SEC-17), and
//! automated AGPL-3.0 source & license compliance bundle (NODE-15).

use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use chrono::{Duration, Utc};
use fusionpanel_control_store::{
    is_valid_sha256_hex, render_csp_header, validate_csp_directive, AgplDependencyNotice,
    AuditExportConfigSpec, GenerateAgplBundleSpec, RegisterReleaseProvenanceSpec,
    SiteCspPolicySpec, SiteCspReportSpec, StoreError, SUPPORTED_SYSLOG_FORMATS,
};
use identity::Permission;
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use super::{
    websites::{require_website_permission, website_authorization_context},
    AppState, ErrorDetail, ErrorResponse,
};

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        // SEC-13: Hash-Chained Audit Log & WORM/Syslog Export
        .route(
            "/v1/security/audit-chain",
            get(list_audit_chain).post(append_audit_chain),
        )
        .route("/v1/security/audit-chain/verify", post(verify_audit_chain))
        .route(
            "/v1/security/audit-chain/export-config",
            get(get_audit_export_config).put(upsert_audit_export_config),
        )
        .route("/v1/security/audit-chain/export", post(export_audit_chain))
        // SEC-16: Per-Site Content Security Policy Builder & Violation Reporting
        .route(
            "/v1/websites/{id}/csp",
            get(get_site_csp)
                .put(upsert_site_csp)
                .delete(delete_site_csp),
        )
        .route(
            "/v1/websites/{id}/csp/report",
            get(list_site_csp_reports).post(ingest_site_csp_report),
        )
        // SEC-17: SLSA / Cosign Release Provenance Verification
        .route(
            "/v1/security/provenance",
            get(list_release_provenances).post(register_release_provenance),
        )
        .route(
            "/v1/security/provenance/preflight",
            post(preflight_release_provenance),
        )
        // NODE-15: Automated AGPL-3.0 Source & License Compliance Bundle
        .route("/v1/compliance/agpl-bundle", get(list_agpl_bundles))
        .route(
            "/v1/compliance/agpl-bundle/generate",
            post(generate_agpl_bundle),
        )
        .route("/v1/compliance/agpl-bundle/{id}", get(get_agpl_bundle))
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

fn internal_error(message: &'static str) -> ErrorResponse {
    ErrorResponse {
        error: ErrorDetail {
            code: "internal_error",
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
        Err(_) => Err(internal_error("Failed to load website")),
    }
}

// ---------------------------------------------------------------------------
// SEC-13 Handlers
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct LimitQuery {
    limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AppendAuditChainRequest {
    actor: String,
    action: String,
    resource: String,
    #[serde(default)]
    detail: Option<String>,
}

async fn list_audit_chain(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<LimitQuery>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantRead, None)?;
    let store = state.control_store.lock().await;
    let entries = store
        .list_audit_hash_chain(context.tenant_id.to_uuid(), query.limit.unwrap_or(50))
        .map_err(|_| internal_error("Failed to list audit hash chain"))?;
    Ok(Json(json!({ "entries": entries })))
}

async fn append_audit_chain(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<AppendAuditChainRequest>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    if req.actor.trim().is_empty() || req.action.trim().is_empty() || req.resource.trim().is_empty()
    {
        return Err(bad_request("actor, action, and resource are required"));
    }
    let now = Utc::now().to_rfc3339();
    let mut store = state.control_store.lock().await;
    let entry = store
        .append_audit_hash_chain(
            context.tenant_id.to_uuid(),
            req.actor.trim(),
            req.action.trim(),
            req.resource.trim(),
            req.detail.as_deref(),
            &now,
        )
        .map_err(|_| internal_error("Failed to append audit hash chain entry"))?;
    Ok((StatusCode::CREATED, Json(json!({ "entry": entry }))))
}

async fn verify_audit_chain(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantRead, None)?;
    let store = state.control_store.lock().await;
    let result = store
        .verify_audit_hash_chain(context.tenant_id.to_uuid())
        .map_err(|_| internal_error("Failed to verify audit hash chain"))?;
    Ok(Json(json!(result)))
}

async fn get_audit_export_config(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantRead, None)?;
    let store = state.control_store.lock().await;
    let config = store
        .get_audit_export_config(context.tenant_id.to_uuid())
        .map_err(|_| internal_error("Failed to load audit export config"))?;
    Ok(Json(json!({ "config": config })))
}

async fn upsert_audit_export_config(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(spec): Json<AuditExportConfigSpec>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    if !SUPPORTED_SYSLOG_FORMATS.contains(&spec.syslog_format.trim()) {
        return Err(bad_request(
            "Unsupported syslog_format (expected rfc5424, cef, or json)",
        ));
    }
    if spec.worm_retention_days == 0 {
        return Err(bad_request("worm_retention_days must be >= 1"));
    }
    let now = Utc::now().to_rfc3339();
    let store = state.control_store.lock().await;
    let config = store
        .upsert_audit_export_config(context.tenant_id.to_uuid(), &spec, &now)
        .map_err(|_| internal_error("Failed to save audit export config"))?;
    Ok(Json(json!({ "config": config })))
}

async fn export_audit_chain(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let mut store = state.control_store.lock().await;
    let batch = store
        .export_audit_hash_chain(context.tenant_id.to_uuid())
        .map_err(|_| internal_error("Failed to export audit hash chain"))?;
    Ok(Json(json!(batch)))
}

// ---------------------------------------------------------------------------
// SEC-16 Handlers
// ---------------------------------------------------------------------------

async fn get_site_csp(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(site_id): Path<Uuid>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let store = state.control_store.lock().await;
    ensure_site_owned(&store, site_id, context.tenant_id.to_uuid())?;
    let policy = store
        .get_site_csp_policy(context.tenant_id.to_uuid(), site_id)
        .map_err(|_| internal_error("Failed to load site CSP policy"))?;
    let rendered = policy.as_ref().map(render_csp_header);
    Ok(Json(json!({ "policy": policy, "rendered": rendered })))
}

async fn upsert_site_csp(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(site_id): Path<Uuid>,
    Json(spec): Json<SiteCspPolicySpec>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteUpdate, None)?;

    for directive in [
        &spec.default_src,
        &spec.script_src,
        &spec.style_src,
        &spec.img_src,
        &spec.connect_src,
    ] {
        if let Err(msg) = validate_csp_directive(directive) {
            return Err(bad_request(msg));
        }
    }
    if !spec.report_uri.trim().is_empty() {
        if let Err(msg) = validate_csp_directive(&spec.report_uri) {
            return Err(bad_request(msg));
        }
    }

    let now = Utc::now().to_rfc3339();
    let store = state.control_store.lock().await;
    ensure_site_owned(&store, site_id, context.tenant_id.to_uuid())?;
    let policy = store
        .upsert_site_csp_policy(context.tenant_id.to_uuid(), site_id, &spec, &now)
        .map_err(|_| internal_error("Failed to save site CSP policy"))?;
    let rendered = render_csp_header(&policy);
    Ok(Json(json!({ "policy": policy, "rendered": rendered })))
}

async fn delete_site_csp(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(site_id): Path<Uuid>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteUpdate, None)?;
    let store = state.control_store.lock().await;
    ensure_site_owned(&store, site_id, context.tenant_id.to_uuid())?;
    let deleted = store
        .delete_site_csp_policy(context.tenant_id.to_uuid(), site_id)
        .map_err(|_| internal_error("Failed to delete site CSP policy"))?;
    Ok(Json(json!({ "deleted": deleted })))
}

#[derive(Deserialize)]
struct CspReportWrapper {
    #[serde(rename = "csp-report")]
    csp_report: Option<BrowserCspReport>,
    document_uri: Option<String>,
    violated_directive: Option<String>,
    effective_directive: Option<String>,
    blocked_uri: Option<String>,
    source_file: Option<String>,
    line_number: Option<i64>,
}

#[derive(Deserialize)]
struct BrowserCspReport {
    #[serde(rename = "document-uri")]
    document_uri: Option<String>,
    #[serde(rename = "violated-directive")]
    violated_directive: Option<String>,
    #[serde(rename = "effective-directive")]
    effective_directive: Option<String>,
    #[serde(rename = "blocked-uri")]
    blocked_uri: Option<String>,
    #[serde(rename = "source-file")]
    source_file: Option<String>,
    #[serde(rename = "line-number")]
    line_number: Option<i64>,
}

async fn ingest_site_csp_report(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(site_id): Path<Uuid>,
    Json(body): Json<CspReportWrapper>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteUpdate, None)?;

    let spec = if let Some(inner) = body.csp_report {
        SiteCspReportSpec {
            document_uri: inner.document_uri.unwrap_or_default(),
            violated_directive: inner.violated_directive.unwrap_or_default(),
            effective_directive: inner.effective_directive.unwrap_or_default(),
            blocked_uri: inner.blocked_uri.unwrap_or_default(),
            source_file: inner.source_file.unwrap_or_default(),
            line_number: inner.line_number,
        }
    } else {
        SiteCspReportSpec {
            document_uri: body.document_uri.unwrap_or_default(),
            violated_directive: body.violated_directive.unwrap_or_default(),
            effective_directive: body.effective_directive.unwrap_or_default(),
            blocked_uri: body.blocked_uri.unwrap_or_default(),
            source_file: body.source_file.unwrap_or_default(),
            line_number: body.line_number,
        }
    };

    if spec.document_uri.trim().is_empty() || spec.violated_directive.trim().is_empty() {
        return Err(bad_request(
            "document_uri and violated_directive are required",
        ));
    }

    let now = Utc::now().to_rfc3339();
    let store = state.control_store.lock().await;
    ensure_site_owned(&store, site_id, context.tenant_id.to_uuid())?;
    let disposition = match store
        .get_site_csp_policy(context.tenant_id.to_uuid(), site_id)
        .map_err(|_| internal_error("Failed to load site CSP policy"))?
    {
        Some(p) if p.report_only => "report",
        _ => "enforce",
    };

    let report = store
        .record_site_csp_report(
            context.tenant_id.to_uuid(),
            site_id,
            &spec,
            disposition,
            &now,
        )
        .map_err(|_| internal_error("Failed to record CSP violation report"))?;
    Ok((StatusCode::CREATED, Json(json!({ "report": report }))))
}

async fn list_site_csp_reports(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(site_id): Path<Uuid>,
    Query(query): Query<LimitQuery>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let store = state.control_store.lock().await;
    ensure_site_owned(&store, site_id, context.tenant_id.to_uuid())?;
    let reports = store
        .list_site_csp_reports(
            context.tenant_id.to_uuid(),
            site_id,
            query.limit.unwrap_or(50),
        )
        .map_err(|_| internal_error("Failed to list CSP violation reports"))?;
    Ok(Json(json!({ "reports": reports })))
}

// ---------------------------------------------------------------------------
// SEC-17 Handlers
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PreflightProvenanceRequest {
    version: String,
    artifact_sha256: String,
    #[serde(default = "default_min_slsa")]
    min_slsa_level: u8,
}

fn default_min_slsa() -> u8 {
    2
}

async fn list_release_provenances(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantRead, None)?;
    let store = state.control_store.lock().await;
    let provenances = store
        .list_release_provenances(context.tenant_id.to_uuid())
        .map_err(|_| internal_error("Failed to list release provenances"))?;
    Ok(Json(json!({ "provenances": provenances })))
}

async fn register_release_provenance(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(spec): Json<RegisterReleaseProvenanceSpec>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    if spec.version.trim().is_empty() || spec.builder_id.trim().is_empty() {
        return Err(bad_request("version and builder_id are required"));
    }
    if !is_valid_sha256_hex(spec.artifact_sha256.trim()) {
        return Err(bad_request(
            "artifact_sha256 must be a 64-character hex SHA-256 digest",
        ));
    }
    if spec.slsa_level == 0 || spec.slsa_level > 4 {
        return Err(bad_request("slsa_level must be between 1 and 4"));
    }

    let now = Utc::now().to_rfc3339();
    let store = state.control_store.lock().await;
    let provenance = store
        .register_release_provenance(context.tenant_id.to_uuid(), &spec, &now)
        .map_err(|_| internal_error("Failed to register release provenance"))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "provenance": provenance })),
    ))
}

async fn preflight_release_provenance(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<PreflightProvenanceRequest>,
) -> Result<Response, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    if req.version.trim().is_empty() || !is_valid_sha256_hex(req.artifact_sha256.trim()) {
        return Err(bad_request(
            "version and valid 64-char hex artifact_sha256 are required",
        ));
    }

    let store = state.control_store.lock().await;
    let outcome = store
        .check_release_provenance_preflight(
            context.tenant_id.to_uuid(),
            &req.version,
            &req.artifact_sha256,
            req.min_slsa_level,
        )
        .map_err(|_| internal_error("Failed to verify release provenance"))?;

    let status = match outcome.status_code {
        200 => StatusCode::OK,
        403 => StatusCode::FORBIDDEN,
        _ => StatusCode::UNPROCESSABLE_ENTITY,
    };
    Ok((status, Json(json!(outcome))).into_response())
}

// ---------------------------------------------------------------------------
// NODE-15 Handlers
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct GenerateAgplRequest {
    release_version: Option<String>,
    source_tarball_url: Option<String>,
    source_tarball_sha256: Option<String>,
    #[serde(default)]
    dependencies: Vec<AgplDependencyNotice>,
}

async fn list_agpl_bundles(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantRead, None)?;
    let store = state.control_store.lock().await;
    let bundles = store
        .list_agpl_compliance_bundles(context.tenant_id.to_uuid())
        .map_err(|_| internal_error("Failed to list AGPL compliance bundles"))?;
    Ok(Json(json!({ "bundles": bundles })))
}

async fn generate_agpl_bundle(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Option<Json<GenerateAgplRequest>>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;

    let req = body.map(|b| b.0).unwrap_or(GenerateAgplRequest {
        release_version: None,
        source_tarball_url: None,
        source_tarball_sha256: None,
        dependencies: Vec::new(),
    });
    let spec = GenerateAgplBundleSpec {
        release_version: req
            .release_version
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "1.0.0-sprint36".to_string()),
        source_tarball_url: req
            .source_tarball_url
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| {
                "https://downloads.fusionpanel.local/source/fusionpanel-source.tar.gz".to_string()
            }),
        source_tarball_sha256: req.source_tarball_sha256,
        dependencies: req.dependencies,
    };

    let now_dt = Utc::now();
    let now = now_dt.to_rfc3339();
    let offer_valid_until = (now_dt + Duration::days(365 * 3))
        .format("%Y-%m-%d")
        .to_string();

    let store = state.control_store.lock().await;
    let bundle = store
        .generate_agpl_compliance_bundle(
            context.tenant_id.to_uuid(),
            &spec,
            &now,
            &offer_valid_until,
        )
        .map_err(|_| internal_error("Failed to generate AGPL compliance bundle"))?;
    Ok((StatusCode::CREATED, Json(json!({ "bundle": bundle }))))
}

async fn get_agpl_bundle(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(bundle_id): Path<Uuid>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantRead, None)?;
    let store = state.control_store.lock().await;
    let bundle = store
        .get_agpl_compliance_bundle(context.tenant_id.to_uuid(), bundle_id)
        .map_err(|e| match e {
            StoreError::NotFound(_) => not_found("AGPL compliance bundle not found"),
            _ => internal_error("Failed to load AGPL compliance bundle"),
        })?
        .ok_or_else(|| not_found("AGPL compliance bundle not found"))?;
    Ok(Json(json!({ "bundle": bundle })))
}

// ---------------------------------------------------------------------------
// E2E Tests
// ---------------------------------------------------------------------------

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
    ) -> (StatusCode, Value) {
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
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        let val = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, val)
    }

    #[tokio::test]
    async fn e2e_audit_hash_chain_tamper_detection_and_worm_export() {
        let state = test_state();
        let tenant_a = Uuid::new_v4();
        let admin_a = session(&state, tenant_a, Role::tenant_admin()).await;
        let router = app(state.clone());

        // Append two audit entries
        let (s, e1) = call(
            &router,
            "POST",
            "/v1/security/audit-chain",
            Some(&admin_a),
            Some(json!({
                "actor": "secops@example.test",
                "action": "firewall.rule.add",
                "resource": "port:443",
                "detail": "allow HTTPS"
            })),
            &[],
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        let seq1 = e1["entry"]["seq"].as_i64().unwrap();

        let (s, e2) = call(
            &router,
            "POST",
            "/v1/security/audit-chain",
            Some(&admin_a),
            Some(json!({
                "actor": "secops@example.test",
                "action": "mfa.enforce",
                "resource": "tenant:global"
            })),
            &[],
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        assert_eq!(
            e2["entry"]["prev_hash"].as_str(),
            e1["entry"]["entry_hash"].as_str()
        );

        // Configure WORM/Syslog export and verify syslog auth token is redacted
        let (s, cfg) = call(
            &router,
            "PUT",
            "/v1/security/audit-chain/export-config",
            Some(&admin_a),
            Some(json!({
                "worm_bucket": "s3://fp-audit-worm/prod",
                "worm_retention_days": 730,
                "syslog_endpoint": "tls://siem.example.test:6514",
                "syslog_format": "rfc5424",
                "syslog_auth_token": "super-secret-syslog-token-999",
                "enabled": true
            })),
            &[],
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(cfg["config"]["syslog_auth_token_configured"], true);
        assert_eq!(
            cfg["config"]["syslog_auth_token_redacted"],
            "***redacted***"
        );
        assert!(!cfg.to_string().contains("super-secret-syslog-token-999"));

        // Export batch
        let (s, exported) = call(
            &router,
            "POST",
            "/v1/security/audit-chain/export",
            Some(&admin_a),
            None,
            &[],
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(exported["exported_count"], 2);
        assert_eq!(exported["syslog_auth_token_redacted"], "***redacted***");

        // Verify valid chain
        let (s, ver_ok) = call(
            &router,
            "POST",
            "/v1/security/audit-chain/verify",
            Some(&admin_a),
            None,
            &[],
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(ver_ok["valid"], true);
        assert_eq!(ver_ok["checked_count"], 2);
        assert!(ver_ok["tampered_seq"].is_null());

        // Tamper with seq1 directly in store and verify tamper detection
        {
            let store = state.control_store.lock().await;
            store
                .corrupt_audit_chain_action_for_test(tenant_a, seq1, "firewall.rule.bypass")
                .unwrap();
        }
        let (s, ver_bad) = call(
            &router,
            "POST",
            "/v1/security/audit-chain/verify",
            Some(&admin_a),
            None,
            &[],
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(ver_bad["valid"], false);
        assert_eq!(ver_bad["tampered_seq"], seq1);
    }

    #[tokio::test]
    async fn e2e_site_csp_builder_and_violation_reporting() {
        let state = test_state();
        let tenant_a = Uuid::new_v4();
        let admin_a = session(&state, tenant_a, Role::tenant_admin()).await;
        let router = app(state.clone());

        let (s, site_res) = call(
            &router,
            "POST",
            "/v1/websites",
            Some(&admin_a),
            Some(json!({
                "kind": "static",
                "domain": "csp-app.example.test",
                "document_root": "/srv/fusionpanel/sites/csp-app.example.test"
            })),
            &[("idempotency-key", "s36-csp-site-1")],
        )
        .await;
        assert_eq!(s, StatusCode::ACCEPTED);
        let site_id = site_res["site"]["id"].as_str().unwrap();

        // Reject header injection in CSP directive
        let (s, _) = call(
            &router,
            "PUT",
            &format!("/v1/websites/{site_id}/csp"),
            Some(&admin_a),
            Some(json!({
                "default_src": "'self'; evil-directive",
                "script_src": "'self'",
                "style_src": "'self'",
                "img_src": "'self'",
                "connect_src": "'self'",
                "report_only": false
            })),
            &[],
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);

        // Save valid CSP policy
        let (s, csp_res) = call(
            &router,
            "PUT",
            &format!("/v1/websites/{site_id}/csp"),
            Some(&admin_a),
            Some(json!({
                "default_src": "'self'",
                "script_src": "'self' https://cdn.example.test",
                "style_src": "'self' 'unsafe-inline'",
                "img_src": "'self' data:",
                "connect_src": "'self' https://api.example.test",
                "report_only": true,
                "report_uri": "/v1/websites/csp/report"
            })),
            &[],
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(
            csp_res["rendered"]["header_name"],
            "Content-Security-Policy-Report-Only"
        );
        assert!(csp_res["rendered"]["header_value"]
            .as_str()
            .unwrap()
            .contains("script-src 'self' https://cdn.example.test"));

        // Ingest browser-style CSP violation report
        let (s, rep_res) = call(
            &router,
            "POST",
            &format!("/v1/websites/{site_id}/csp/report"),
            Some(&admin_a),
            Some(json!({
                "csp-report": {
                    "document-uri": "https://csp-app.example.test/dashboard",
                    "violated-directive": "script-src",
                    "effective-directive": "script-src",
                    "blocked-uri": "https://evil.example.test/injected.js",
                    "source-file": "https://csp-app.example.test/dashboard",
                    "line-number": 42
                }
            })),
            &[],
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        assert_eq!(rep_res["report"]["disposition"], "report");

        let (s, list_res) = call(
            &router,
            "GET",
            &format!("/v1/websites/{site_id}/csp/report"),
            Some(&admin_a),
            None,
            &[],
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(list_res["reports"].as_array().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn e2e_slsa_provenance_and_agpl_compliance_bundle() {
        let state = test_state();
        let tenant_a = Uuid::new_v4();
        let admin_a = session(&state, tenant_a, Role::tenant_admin()).await;
        let router = app(state.clone());

        let valid_sha = "a".repeat(64);
        let wrong_sha = "b".repeat(64);

        // Preflight on unknown version -> 403
        let (s, pre_missing) = call(
            &router,
            "POST",
            "/v1/security/provenance/preflight",
            Some(&admin_a),
            Some(json!({ "version": "2.0.0", "artifact_sha256": valid_sha })),
            &[],
        )
        .await;
        assert_eq!(s, StatusCode::FORBIDDEN);
        assert_eq!(pre_missing["allowed"], false);

        // Register unsigned provenance -> preflight rejects with 403
        let (s, _) = call(
            &router,
            "POST",
            "/v1/security/provenance",
            Some(&admin_a),
            Some(json!({
                "version": "2.0.0-unsigned",
                "artifact_sha256": valid_sha,
                "slsa_level": 3,
                "cosign_signature": "",
                "builder_id": "https://github.com/slsa-framework/slsa-github-generator"
            })),
            &[],
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);

        let (s, pre_unsigned) = call(
            &router,
            "POST",
            "/v1/security/provenance/preflight",
            Some(&admin_a),
            Some(json!({ "version": "2.0.0-unsigned", "artifact_sha256": valid_sha })),
            &[],
        )
        .await;
        assert_eq!(s, StatusCode::FORBIDDEN);
        assert_eq!(pre_unsigned["reason"], "unsigned_release");

        // Register signed SLSA-3 provenance
        let (s, prov_res) = call(
            &router,
            "POST",
            "/v1/security/provenance",
            Some(&admin_a),
            Some(json!({
                "version": "2.0.0",
                "artifact_sha256": valid_sha,
                "slsa_level": 3,
                "cosign_signature": "MEUCIQDx9sigbase64==",
                "builder_id": "https://github.com/slsa-framework/slsa-github-generator"
            })),
            &[],
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        assert_eq!(prov_res["provenance"]["verified"], true);

        // Mismatched digest -> 422
        let (s, pre_mismatch) = call(
            &router,
            "POST",
            "/v1/security/provenance/preflight",
            Some(&admin_a),
            Some(json!({ "version": "2.0.0", "artifact_sha256": wrong_sha })),
            &[],
        )
        .await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(pre_mismatch["reason"], "digest_mismatch");

        // Matching digest -> 200
        let (s, pre_ok) = call(
            &router,
            "POST",
            "/v1/security/provenance/preflight",
            Some(&admin_a),
            Some(json!({ "version": "2.0.0", "artifact_sha256": valid_sha })),
            &[],
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(pre_ok["allowed"], true);

        // NODE-15: Generate & inspect AGPL-3.0 compliance bundle
        let (s, bundle_res) = call(
            &router,
            "POST",
            "/v1/compliance/agpl-bundle/generate",
            Some(&admin_a),
            Some(json!({
                "release_version": "2.0.0",
                "source_tarball_url": "https://downloads.fusionpanel.local/fusionpanel-2.0.0.tar.gz"
            })),
            &[],
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        let bundle = &bundle_res["bundle"];
        assert_eq!(bundle["license_spdx"], "AGPL-3.0-only");
        assert_eq!(bundle["compliant"], true);
        assert!(bundle["dependency_notice_count"].as_u64().unwrap() >= 3);
        assert!(!bundle["offer_valid_until"].as_str().unwrap().is_empty());

        let bundle_id = bundle["id"].as_str().unwrap();
        let (s, get_res) = call(
            &router,
            "GET",
            &format!("/v1/compliance/agpl-bundle/{bundle_id}"),
            Some(&admin_a),
            None,
            &[],
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(get_res["bundle"]["id"], bundle_id);
    }
}

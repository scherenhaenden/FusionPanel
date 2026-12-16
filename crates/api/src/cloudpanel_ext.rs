#![forbid(unsafe_code)]

//! Sprint 37 API: Read-only CloudPanel SQLite/JSON discovery (MIG-02),
//! full CloudPanel importer with secret redaction & conflict detection (MIG-01),
//! deterministic migration dry-run diffing (MIG-08),
//! and orchestrated low-downtime cutover with automated rollback (MIG-12).

use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
    Json, Router,
};
use chrono::Utc;
use fusionpanel_control_store::{
    discover_cloudpanel_from_json, discover_cloudpanel_from_sqlite, CloudPanelCutoverSpec,
    CloudPanelDiscoveryResult, NewMigrationPlanSpec, StoreError,
};
use identity::Permission;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::Path as FsPath;
use uuid::Uuid;

use super::{
    node_jobs,
    websites::{require_website_permission, website_authorization_context},
    AppState, ErrorDetail, ErrorResponse,
};

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/migrations/cloudpanel/imports", get(list_imports))
        .route("/v1/migrations/cloudpanel/discover", post(discover_source))
        .route("/v1/migrations/cloudpanel/dry-run", post(dry_run_source))
        .route("/v1/migrations/cloudpanel/import", post(import_source))
        .route(
            "/v1/migrations/cloudpanel/imports/{id}/dry-run",
            post(dry_run_import),
        )
        .route(
            "/v1/migrations/cloudpanel/imports/{id}/cutover",
            post(execute_cutover),
        )
        .route(
            "/v1/migrations/cloudpanel/imports/{id}/cutovers",
            get(list_cutovers),
        )
}

fn sha256_hex(raw: &str) -> String {
    let mut h = Sha256::new();
    h.update(raw.as_bytes());
    format!("{:x}", h.finalize())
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

fn map_store_err(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::NotFound(_) | StoreError::ContainerNotFound(_) => {
            not_found("CloudPanel import not found")
        }
        StoreError::Conflict { .. } => conflict("Operation conflicts with existing resource"),
        StoreError::Parse(_) => bad_request("Invalid CloudPanel source or payload"),
        _ => node_jobs::internal_error(),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CloudPanelSourceRequest {
    #[serde(default)]
    sqlite_path: Option<String>,
    #[serde(default)]
    export_json: Option<String>,
    #[serde(default)]
    fail_on_conflict: Option<bool>,
    #[serde(default)]
    node_id: Option<Uuid>,
}

fn run_discovery(
    req: &CloudPanelSourceRequest,
) -> Result<(CloudPanelDiscoveryResult, String), ErrorResponse> {
    if let Some(path_str) = req
        .sqlite_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let discovery =
            discover_cloudpanel_from_sqlite(FsPath::new(path_str)).map_err(map_store_err)?;
        let digest_input =
            serde_json::to_string(&discovery).unwrap_or_else(|_| path_str.to_string());
        return Ok((discovery, sha256_hex(&digest_input)));
    }
    if let Some(raw_json) = req
        .export_json
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let discovery = discover_cloudpanel_from_json(raw_json).map_err(map_store_err)?;
        return Ok((discovery, sha256_hex(raw_json)));
    }
    Err(bad_request("Provide either sqlite_path or export_json"))
}

async fn list_imports(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let imports = state
        .control_store
        .lock()
        .await
        .list_cloudpanel_imports(context.tenant_id.to_uuid())
        .map_err(map_store_err)?;
    Ok(Json(json!({ "imports": imports })))
}

async fn discover_source(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CloudPanelSourceRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let (discovery, _) = run_discovery(&req)?;
    Ok(Json(json!({ "discovery": discovery })))
}

async fn dry_run_source(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CloudPanelSourceRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let (discovery, _) = run_discovery(&req)?;
    let tenant_id = context.tenant_id.to_uuid();
    let diff = state
        .control_store
        .lock()
        .await
        .compute_cloudpanel_dry_run_diff(tenant_id, &discovery)
        .map_err(map_store_err)?;
    Ok(Json(json!({
        "discovery": discovery,
        "diff": diff,
    })))
}

async fn import_source(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CloudPanelSourceRequest>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;

    let (discovery, source_sha256) = run_discovery(&req)?;
    let tenant_id = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let mut store = state.control_store.lock().await;

    let diff = store
        .compute_cloudpanel_dry_run_diff(tenant_id, &discovery)
        .map_err(map_store_err)?;
    if req.fail_on_conflict.unwrap_or(false) && !diff.conflicts.is_empty() {
        return Err(conflict(
            "CloudPanel import conflicts with existing FusionPanel resources",
        ));
    }

    let node_id = match req.node_id {
        Some(id) => id,
        None => store
            .list_nodes()
            .map_err(map_store_err)?
            .into_iter()
            .next()
            .map(|n| n.node_id)
            .unwrap_or_else(Uuid::nil),
    };

    let primary_domain = discovery
        .sites
        .first()
        .map(|s| s.domain.clone())
        .unwrap_or_else(|| "cloudpanel-import.invalid".to_string());
    let primary_db = discovery
        .databases
        .first()
        .map(|d| d.name.clone())
        .unwrap_or_else(|| "default_db".to_string());

    let plan = store
        .create_migration_plan(
            NewMigrationPlanSpec {
                tenant_id,
                node_id,
                source_profile: "cloudpanel_2_x".to_string(),
                domain: primary_domain,
                database_name: primary_db,
                expected_sha256: source_sha256,
                preflight: json!({
                    "source_type": discovery.source_type,
                    "sites_count": discovery.sites.len(),
                    "databases_count": discovery.databases.len(),
                    "certificates_count": discovery.certificates.len(),
                    "cron_jobs_count": discovery.cron_jobs.len(),
                    "redacted_secrets_count": discovery.redacted_secrets_count,
                    "diff_hash": diff.diff_hash,
                    "conflicts": diff.conflicts,
                }),
                unsupported_count: u64::try_from(discovery.warnings.len()).unwrap_or(0),
            },
            &now,
        )
        .map_err(map_store_err)?;

    let import_id = Uuid::new_v4();
    let import_record = store
        .save_cloudpanel_import(
            import_id,
            plan.plan_id,
            tenant_id,
            &discovery,
            &diff.conflicts,
            Some(&diff.diff_hash),
            &now,
        )
        .map_err(map_store_err)?;

    Ok((
        StatusCode::CREATED,
        Json(json!({
            "plan": plan,
            "import": import_record,
            "diff": diff,
        })),
    ))
}

async fn dry_run_import(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(import_id): Path<Uuid>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let tenant_id = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let store = state.control_store.lock().await;
    let import_record = store
        .get_cloudpanel_import(import_id, tenant_id)
        .map_err(map_store_err)?
        .ok_or_else(|| not_found("CloudPanel import not found"))?;

    let discovery = CloudPanelDiscoveryResult {
        source_type: import_record.source_type.clone(),
        source_label: import_record.source_label.clone(),
        read_only: true,
        sites: import_record.sites.clone(),
        databases: import_record.databases.clone(),
        certificates: import_record.certificates.clone(),
        cron_jobs: import_record.cron_jobs.clone(),
        warnings: import_record.warnings.clone(),
        redacted_secrets_count: import_record.redacted_secrets_count,
    };
    let diff = store
        .compute_cloudpanel_dry_run_diff(tenant_id, &discovery)
        .map_err(map_store_err)?;
    let updated = store
        .update_cloudpanel_import_diff(import_id, tenant_id, &diff.diff_hash, &now)
        .map_err(map_store_err)?;

    Ok(Json(json!({
        "import": updated,
        "diff": diff,
    })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CutoverRequest {
    #[serde(default = "default_true")]
    pre_sync_ok: bool,
    health_ok: bool,
    #[serde(default)]
    health_probe_url: Option<String>,
    #[serde(default)]
    health_status_code: Option<u16>,
    #[serde(default = "default_ttl")]
    dns_ttl_secs: u32,
    #[serde(default)]
    rollback_reason: Option<String>,
}

fn default_true() -> bool {
    true
}

fn default_ttl() -> u32 {
    60
}

async fn execute_cutover(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(import_id): Path<Uuid>,
    Json(req): Json<CutoverRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant_id = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let store = state.control_store.lock().await;
    let (updated_import, cutover) = store
        .execute_cloudpanel_cutover(
            import_id,
            tenant_id,
            CloudPanelCutoverSpec {
                pre_sync_ok: req.pre_sync_ok,
                health_ok: req.health_ok,
                health_probe_url: req.health_probe_url,
                health_status_code: req.health_status_code,
                dns_ttl_secs: req.dns_ttl_secs,
                rollback_reason: req.rollback_reason,
            },
            &now,
        )
        .map_err(map_store_err)?;

    Ok(Json(json!({
        "import": updated_import,
        "cutover": cutover,
    })))
}

async fn list_cutovers(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(import_id): Path<Uuid>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let tenant_id = context.tenant_id.to_uuid();
    let store = state.control_store.lock().await;
    if store
        .get_cloudpanel_import(import_id, tenant_id)
        .map_err(map_store_err)?
        .is_none()
    {
        return Err(not_found("CloudPanel import not found"));
    }
    let cutovers = store
        .list_cloudpanel_cutovers(import_id, tenant_id)
        .map_err(map_store_err)?;
    Ok(Json(json!({ "cutovers": cutovers })))
}

#[cfg(test)]
mod tests {
    use crate::app;
    use crate::telemetry::tests::{call, session, test_state};
    use axum::http::StatusCode;
    use fusionpanel_control_store::write_cloudpanel_sqlite_fixture;
    use identity::Role;
    use serde_json::json;
    use tempfile::NamedTempFile;
    use uuid::Uuid;

    fn build_synthetic_cloudpanel_sqlite() -> NamedTempFile {
        let tmp = NamedTempFile::new().unwrap();
        write_cloudpanel_sqlite_fixture(
            tmp.path(),
            "CREATE TABLE site (
                id INTEGER PRIMARY KEY,
                domain_name TEXT NOT NULL,
                type TEXT NOT NULL,
                root_directory TEXT NOT NULL,
                php_version TEXT,
                node_port INTEGER,
                user TEXT NOT NULL
            );
            CREATE TABLE database (
                id INTEGER PRIMARY KEY,
                site_id INTEGER,
                name TEXT NOT NULL,
                user_name TEXT NOT NULL,
                host TEXT NOT NULL,
                engine TEXT NOT NULL,
                password TEXT
            );
            CREATE TABLE certificate (
                id INTEGER PRIMARY KEY,
                site_id INTEGER,
                domain_name TEXT NOT NULL,
                type TEXT NOT NULL,
                expires_at TEXT,
                private_key TEXT
            );
            CREATE TABLE cron_job (
                id INTEGER PRIMARY KEY,
                site_id INTEGER,
                user TEXT NOT NULL,
                minute TEXT NOT NULL,
                hour TEXT NOT NULL,
                day TEXT NOT NULL,
                month TEXT NOT NULL,
                weekday TEXT NOT NULL,
                command TEXT NOT NULL,
                enabled INTEGER NOT NULL
            );

            INSERT INTO site (id, domain_name, type, root_directory, php_version, node_port, user) VALUES
                (1, 'shop.cloudpanel.test', 'php', '/home/clp/htdocs/shop.cloudpanel.test/public', '8.3', NULL, 'shopuser'),
                (2, 'api.cloudpanel.test', 'nodejs', '/home/clp/htdocs/api.cloudpanel.test', NULL, 3000, 'apiuser'),
                (3, 'docs.cloudpanel.test', 'static', '/home/clp/htdocs/docs.cloudpanel.test', NULL, NULL, 'docsuser');

            INSERT INTO database (id, site_id, name, user_name, host, engine, password) VALUES
                (1, 1, 'shop_prod', 'shop_user', 'localhost', 'mysql', 'super-secret-db-pass');

            INSERT INTO certificate (id, site_id, domain_name, type, expires_at, private_key) VALUES
                (1, 1, 'shop.cloudpanel.test', 'letsencrypt', '2027-03-01T00:00:00Z', '-----BEGIN PRIVATE KEY-----SECRET-----END PRIVATE KEY-----');

            INSERT INTO cron_job (id, site_id, user, minute, hour, day, month, weekday, command, enabled) VALUES
                (1, 1, 'shopuser', '*/5', '*', '*', '*', '*', '/usr/bin/php /home/clp/htdocs/shop.cloudpanel.test/artisan schedule:run', 1);",
        )
        .unwrap();
        tmp
    }

    #[tokio::test]
    async fn e2e_cloudpanel_readonly_sqlite_discovery_dry_run_import_and_cutover_rollback() {
        let state = test_state();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();
        let admin_a = session(&state, tenant_a, Role::tenant_admin()).await;
        let admin_b = session(&state, tenant_b, Role::tenant_admin()).await;
        let router = app(state.clone());

        let sqlite_fixture = build_synthetic_cloudpanel_sqlite();
        let sqlite_path = sqlite_fixture.path().to_string_lossy().to_string();

        // 1. Read-only SQLite discovery
        let (s, disc_res) = call(
            &router,
            "POST",
            "/v1/migrations/cloudpanel/discover",
            Some(&admin_a),
            Some(json!({ "sqlite_path": sqlite_path })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(disc_res["discovery"]["read_only"], true);
        assert_eq!(disc_res["discovery"]["sites"].as_array().unwrap().len(), 3);
        assert_eq!(
            disc_res["discovery"]["databases"].as_array().unwrap().len(),
            1
        );
        assert_eq!(
            disc_res["discovery"]["certificates"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            disc_res["discovery"]["cron_jobs"].as_array().unwrap().len(),
            1
        );
        assert_eq!(disc_res["discovery"]["redacted_secrets_count"], 2);
        let serialized_disc = disc_res.to_string();
        assert!(!serialized_disc.contains("super-secret-db-pass"));
        assert!(!serialized_disc.contains("BEGIN PRIVATE KEY"));

        // 2. Deterministic dry-run diffing
        let (s, diff_1) = call(
            &router,
            "POST",
            "/v1/migrations/cloudpanel/dry-run",
            Some(&admin_a),
            Some(json!({ "sqlite_path": sqlite_path })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let (s, diff_2) = call(
            &router,
            "POST",
            "/v1/migrations/cloudpanel/dry-run",
            Some(&admin_a),
            Some(json!({ "sqlite_path": sqlite_path })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(diff_1["diff"]["diff_hash"], diff_2["diff"]["diff_hash"]);
        assert_eq!(
            diff_1["diff"]["sites_to_create"].as_array().unwrap().len(),
            3
        );
        assert_eq!(
            diff_1["diff"]["databases_to_create"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            diff_1["diff"]["crons_to_create"].as_array().unwrap().len(),
            1
        );
        assert!(diff_1["diff"]["estimated_downtime_secs"].as_u64().unwrap() > 0);

        // 3. Full CloudPanel import into FusionPanel migration plan
        let (s, imp_res) = call(
            &router,
            "POST",
            "/v1/migrations/cloudpanel/import",
            Some(&admin_a),
            Some(json!({ "sqlite_path": sqlite_path })),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        let import_id = imp_res["import"]["import_id"].as_str().unwrap().to_string();
        assert_eq!(imp_res["plan"]["source_profile"], "cloudpanel_2_x");
        assert_eq!(imp_res["import"]["redacted_secrets_count"], 2);

        // Conflict detection on duplicate import with fail_on_conflict
        let (s, _) = call(
            &router,
            "POST",
            "/v1/migrations/cloudpanel/import",
            Some(&admin_a),
            Some(json!({
                "sqlite_path": sqlite_path,
                "fail_on_conflict": true
            })),
        )
        .await;
        assert_eq!(s, StatusCode::CONFLICT);

        // Tenant B cannot access Tenant A's import
        let (s, _) = call(
            &router,
            "POST",
            &format!("/v1/migrations/cloudpanel/imports/{import_id}/dry-run"),
            Some(&admin_b),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::NOT_FOUND);

        // 4. Orchestrated low-downtime cutover (healthy probe -> cutover_completed)
        let (s, cutover_ok) = call(
            &router,
            "POST",
            &format!("/v1/migrations/cloudpanel/imports/{import_id}/cutover"),
            Some(&admin_a),
            Some(json!({
                "pre_sync_ok": true,
                "health_ok": true,
                "health_probe_url": "https://shop.cloudpanel.test/healthz",
                "health_status_code": 200,
                "dns_ttl_secs": 60
            })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(cutover_ok["cutover"]["rolled_back"], false);
        assert_eq!(cutover_ok["cutover"]["final_state"], "cutover_completed");
        assert_eq!(cutover_ok["import"]["state"], "cutover_completed");

        // 5. Failed post-cutover health probe triggers automated rollback & records reason
        let (s, cutover_fail) = call(
            &router,
            "POST",
            &format!("/v1/migrations/cloudpanel/imports/{import_id}/cutover"),
            Some(&admin_a),
            Some(json!({
                "pre_sync_ok": true,
                "health_ok": false,
                "health_probe_url": "https://shop.cloudpanel.test/healthz",
                "health_status_code": 502,
                "dns_ttl_secs": 60,
                "rollback_reason": "Upstream 502 Bad Gateway after DNS switch"
            })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(cutover_fail["cutover"]["rolled_back"], true);
        assert_eq!(cutover_fail["cutover"]["final_state"], "rolled_back");
        assert_eq!(
            cutover_fail["cutover"]["rollback_reason"],
            "Upstream 502 Bad Gateway after DNS switch"
        );
        assert_eq!(cutover_fail["import"]["state"], "rolled_back");
        let steps = cutover_fail["cutover"]["steps"].as_array().unwrap();
        assert!(steps
            .iter()
            .any(|st| st["step"] == "automated_rollback" && st["ok"] == true));
    }
}

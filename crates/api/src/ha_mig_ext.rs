#![forbid(unsafe_code)]

//! Sprint 29 API: Multi-panel migration importers (HestiaCP, cPanel, Plesk),
//! transport modes & preflight/dry-run with secret redaction, DNS/mail mappings,
//! downtime control & whole-server rollback, HA control plane & failover,
//! and horizontal container autoscaling.

use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
    Json, Router,
};
use chrono::Utc;
use fusionpanel_control_store::{
    parse_panel_manifest, ImportedDnsRecord, MigrationMailDnsMapping, NewMigrationPlanSpec,
    RedactedTransportConfig, StoreError,
};
use identity::Permission;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;

fn sha256_hex(raw: &str) -> String {
    let mut h = Sha256::new();
    h.update(raw.as_bytes());
    format!("{:x}", h.finalize())
}

use super::{
    node_jobs,
    websites::{require_website_permission, website_authorization_context},
    AppState, ErrorDetail, ErrorResponse,
};

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/migrations/manifests", get(list_manifests))
        .route("/v1/migrations/import", post(import_manifest))
        .route("/v1/migrations/{id}/transport", post(configure_transport))
        .route("/v1/migrations/{id}/preflight", post(run_preflight))
        .route(
            "/v1/migrations/{id}/mappings",
            get(get_mappings).put(update_mappings),
        )
        .route("/v1/migrations/{id}/cutover-control", post(cutover_control))
        .route(
            "/v1/migrations/{id}/restore-point",
            post(create_restore_point),
        )
        .route("/v1/migrations/{id}/whole-rollback", post(whole_rollback))
        .route("/v1/ha/peers", get(list_ha_peers).post(upsert_ha_peer))
        .route("/v1/ha/peers/{id}/heartbeat", post(heartbeat_ha_peer))
        .route("/v1/ha/failover", post(trigger_ha_failover))
        .route(
            "/v1/containers/{id}/autoscale",
            get(get_autoscale_policy).put(upsert_autoscale_policy),
        )
        .route(
            "/v1/containers/{id}/autoscale/evaluate",
            post(evaluate_autoscale),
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
            not_found("Resource not found")
        }
        StoreError::Conflict { .. } => conflict("Operation conflicts with current state"),
        StoreError::Parse(_) => bad_request("Invalid input"),
        _ => node_jobs::internal_error(),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ImportManifestRequest {
    source_panel: String,
    manifest: String,
    #[serde(default)]
    transport_mode: Option<String>,
    #[serde(default)]
    fail_on_conflict: Option<bool>,
    #[serde(default)]
    node_id: Option<Uuid>,
}

async fn list_manifests(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let manifests = state
        .control_store
        .lock()
        .await
        .list_migration_manifests(context.tenant_id.to_uuid())
        .map_err(map_store_err)?;
    Ok(Json(json!({ "manifests": manifests })))
}

async fn import_manifest(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<ImportManifestRequest>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;

    let parsed = parse_panel_manifest(&req.source_panel, &req.manifest)
        .map_err(|_| bad_request("Invalid or unparseable panel manifest"))?;

    let mode = req
        .transport_mode
        .as_deref()
        .unwrap_or("ssh_pull")
        .trim()
        .to_ascii_lowercase();
    if !matches!(
        mode.as_str(),
        "ssh_pull" | "exporter_bundle" | "same_server"
    ) {
        return Err(bad_request(
            "transport_mode must be one of: ssh_pull, exporter_bundle, same_server",
        ));
    }

    let tenant_id = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let mut store = state.control_store.lock().await;

    let conflicts = store
        .detect_domain_conflicts(tenant_id, &parsed.domains)
        .map_err(map_store_err)?;
    if req.fail_on_conflict.unwrap_or(false) && !conflicts.is_empty() {
        return Err(conflict("Imported domain conflicts with existing resource"));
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

    let primary_domain = parsed.domains[0].domain.clone();
    let primary_db = parsed
        .databases
        .first()
        .cloned()
        .unwrap_or_else(|| "default_db".to_string());
    let plan = store
        .create_migration_plan(
            NewMigrationPlanSpec {
                tenant_id,
                node_id,
                source_profile: parsed.source_panel.clone(),
                domain: primary_domain,
                database_name: primary_db,
                expected_sha256: sha256_hex(&req.manifest),
                preflight: json!({
                    "source_panel": parsed.source_panel,
                    "domains_count": parsed.domains.len(),
                    "databases_count": parsed.databases.len(),
                    "mail_accounts_count": parsed.mail_accounts.len(),
                    "dns_records_count": parsed.dns_records.len(),
                    "conflicts": conflicts,
                }),
                unsupported_count: u64::try_from(parsed.warnings.len()).unwrap_or(0),
            },
            &now,
        )
        .map_err(map_store_err)?;

    let transport = RedactedTransportConfig {
        mode,
        ..Default::default()
    };
    let manifest_record = store
        .save_migration_manifest(
            plan.plan_id,
            tenant_id,
            &parsed,
            &conflicts,
            &transport,
            &now,
        )
        .map_err(map_store_err)?;

    Ok((
        StatusCode::CREATED,
        Json(json!({ "plan": plan, "manifest": manifest_record })),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigureTransportRequest {
    mode: String,
    #[serde(default)]
    source_host: Option<String>,
    #[serde(default)]
    source_port: Option<u16>,
    #[serde(default)]
    ssh_username: Option<String>,
    #[serde(default)]
    ssh_private_key: Option<String>,
    #[serde(default)]
    ssh_password: Option<String>,
    #[serde(default)]
    exporter_url: Option<String>,
    #[serde(default)]
    exporter_token: Option<String>,
    #[serde(default)]
    local_source_path: Option<String>,
}

async fn configure_transport(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
    Json(req): Json<ConfigureTransportRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let plan_id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid plan UUID"))?;

    let mode = req.mode.trim().to_ascii_lowercase();
    match mode.as_str() {
        "ssh_pull" => {
            if req
                .source_host
                .as_deref()
                .map(str::trim)
                .unwrap_or("")
                .is_empty()
            {
                return Err(bad_request("source_host is required for ssh_pull mode"));
            }
        }
        "exporter_bundle" => {
            let url = req.exporter_url.as_deref().map(str::trim).unwrap_or("");
            if !(url.starts_with("http://") || url.starts_with("https://")) {
                return Err(bad_request(
                    "exporter_url must start with http:// or https:// for exporter_bundle mode",
                ));
            }
        }
        "same_server" => {
            let path = req
                .local_source_path
                .as_deref()
                .map(str::trim)
                .unwrap_or("");
            if !path.starts_with('/') || path.contains("..") {
                return Err(bad_request(
                    "local_source_path must be an absolute path without '..' for same_server mode",
                ));
            }
        }
        _ => {
            return Err(bad_request(
                "mode must be one of: ssh_pull, exporter_bundle, same_server",
            ));
        }
    }

    let redacted = RedactedTransportConfig {
        mode,
        source_host: req.source_host.map(|s| s.trim().to_string()),
        source_port: req.source_port.or(Some(22)),
        ssh_username: req.ssh_username.map(|s| s.trim().to_string()),
        has_ssh_key: req
            .ssh_private_key
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty()),
        has_ssh_password: req
            .ssh_password
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty()),
        exporter_url: req.exporter_url.map(|s| s.trim().to_string()),
        has_exporter_token: req
            .exporter_token
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty()),
        local_source_path: req.local_source_path.map(|s| s.trim().to_string()),
    };

    let manifest = state
        .control_store
        .lock()
        .await
        .update_manifest_transport(
            plan_id,
            context.tenant_id.to_uuid(),
            &redacted,
            &Utc::now().to_rfc3339(),
        )
        .map_err(map_store_err)?;

    Ok(Json(json!({ "manifest": manifest })))
}

async fn run_preflight(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let plan_id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid plan UUID"))?;
    let tenant_id = context.tenant_id.to_uuid();
    let store = state.control_store.lock().await;
    let current = store
        .get_migration_manifest(plan_id, tenant_id)
        .map_err(map_store_err)?
        .ok_or_else(|| not_found("Migration manifest not found"))?;

    let transport_ok = match current.transport.mode.as_str() {
        "ssh_pull" => current
            .transport
            .source_host
            .as_deref()
            .is_some_and(|h| !h.is_empty()),
        "exporter_bundle" => current
            .transport
            .exporter_url
            .as_deref()
            .is_some_and(|u| !u.is_empty()),
        "same_server" => current
            .transport
            .local_source_path
            .as_deref()
            .is_some_and(|p| p.starts_with('/')),
        _ => false,
    };

    let checks = vec![
        json!({
            "name": "transport_configuration",
            "ok": transport_ok,
            "detail": format!("mode={}", current.transport.mode),
        }),
        json!({
            "name": "domain_conflict_check",
            "ok": current.conflicts.is_empty(),
            "detail": if current.conflicts.is_empty() {
                "No domain conflicts detected".to_string()
            } else {
                current.conflicts.join("; ")
            },
        }),
        json!({
            "name": "manifest_integrity",
            "ok": !current.domains.is_empty(),
            "detail": format!("{} domain(s), {} db(s), {} mail(s)", current.domains.len(), current.databases.len(), current.mail_accounts.len()),
        }),
    ];

    let mut dry_run_diff = Vec::new();
    for d in &current.domains {
        dry_run_diff.push(json!({
            "kind": "website",
            "target": d.domain,
            "action": if current.conflicts.iter().any(|c| c.contains(&d.domain)) { "conflict" } else { "create" },
            "detail": d.docroot,
        }));
    }
    for db in &current.databases {
        dry_run_diff.push(json!({
            "kind": "database",
            "target": db,
            "action": "create",
            "detail": "schema + data import",
        }));
    }
    for m in &current.mail_accounts {
        dry_run_diff.push(json!({
            "kind": "mailbox",
            "target": m,
            "action": "create",
            "detail": "IMAP/SMTP mailbox",
        }));
    }

    let ok = transport_ok && current.conflicts.is_empty();
    let updated = if ok {
        store
            .mark_manifest_preflight_ok(plan_id, tenant_id, &Utc::now().to_rfc3339())
            .map_err(map_store_err)?
    } else {
        current
    };

    Ok(Json(json!({
        "ok": ok,
        "mode": updated.transport.mode,
        "checks": checks,
        "dry_run_diff": dry_run_diff,
        "manifest": updated,
    })))
}

async fn get_mappings(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let plan_id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid plan UUID"))?;
    let manifest = state
        .control_store
        .lock()
        .await
        .get_migration_manifest(plan_id, context.tenant_id.to_uuid())
        .map_err(map_store_err)?
        .ok_or_else(|| not_found("Migration manifest not found"))?;
    Ok(Json(json!({ "mapping": manifest.mail_dns_mapping })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateMappingsRequest {
    #[serde(default)]
    dkim_selector: Option<String>,
    #[serde(default)]
    dkim_public_key: Option<String>,
    #[serde(default = "default_true")]
    preserve_passwords: bool,
    #[serde(default)]
    mapped_mailboxes: Vec<String>,
    #[serde(default)]
    mapped_dns_records: Vec<ImportedDnsRecord>,
}

fn default_true() -> bool {
    true
}

async fn update_mappings(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
    Json(req): Json<UpdateMappingsRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let plan_id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid plan UUID"))?;
    let mapping = MigrationMailDnsMapping {
        dkim_selector: req.dkim_selector,
        dkim_public_key: req.dkim_public_key,
        preserve_passwords: req.preserve_passwords,
        mapped_mailboxes: req.mapped_mailboxes,
        mapped_dns_records: req.mapped_dns_records,
    };
    let manifest = state
        .control_store
        .lock()
        .await
        .update_manifest_mail_dns_mapping(
            plan_id,
            context.tenant_id.to_uuid(),
            &mapping,
            &Utc::now().to_rfc3339(),
        )
        .map_err(map_store_err)?;
    Ok(Json(
        json!({ "mapping": manifest.mail_dns_mapping, "manifest": manifest }),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CutoverControlRequest {
    action: String,
    #[serde(default)]
    target_ttl_secs: Option<u32>,
    #[serde(default)]
    maintenance_window_start: Option<String>,
    #[serde(default)]
    maintenance_window_end: Option<String>,
}

async fn cutover_control(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
    Json(req): Json<CutoverControlRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let plan_id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid plan UUID"))?;
    let manifest = state
        .control_store
        .lock()
        .await
        .update_manifest_cutover_control(
            plan_id,
            context.tenant_id.to_uuid(),
            req.action.trim(),
            req.target_ttl_secs,
            req.maintenance_window_start.as_deref(),
            req.maintenance_window_end.as_deref(),
            &Utc::now().to_rfc3339(),
        )
        .map_err(map_store_err)?;
    Ok(Json(json!({ "manifest": manifest })))
}

async fn create_restore_point(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let plan_id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid plan UUID"))?;
    let manifest = state
        .control_store
        .lock()
        .await
        .capture_whole_server_restore_point(
            plan_id,
            context.tenant_id.to_uuid(),
            &Utc::now().to_rfc3339(),
        )
        .map_err(map_store_err)?;
    Ok(Json(json!({
        "restore_point_id": manifest.restore_point_id,
        "manifest": manifest,
    })))
}

async fn whole_rollback(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let plan_id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid plan UUID"))?;
    let manifest = state
        .control_store
        .lock()
        .await
        .execute_whole_server_rollback(
            plan_id,
            context.tenant_id.to_uuid(),
            &Utc::now().to_rfc3339(),
        )
        .map_err(map_store_err)?;
    Ok(Json(json!({
        "rolled_back": true,
        "manifest": manifest,
    })))
}

async fn list_ha_peers(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let store = state.control_store.lock().await;
    let peers = store.list_ha_peers().map_err(map_store_err)?;
    let events = store.list_ha_failover_events().map_err(map_store_err)?;
    let total = peers.len();
    let healthy = peers.iter().filter(|p| p.healthy && !p.fenced).count();
    let quorum_needed = (total / 2) + 1;
    let quorum_met = total >= 2 && healthy >= quorum_needed;
    let leader_peer_id = peers
        .iter()
        .find(|p| p.role == "leader" && !p.fenced)
        .map(|p| p.peer_id);
    Ok(Json(json!({
        "peers": peers,
        "events": events,
        "quorum": {
            "total_peers": total,
            "healthy_peers": healthy,
            "quorum_needed": quorum_needed,
            "quorum_met": quorum_met,
            "leader_peer_id": leader_peer_id,
        }
    })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpsertHaPeerRequest {
    name: String,
    endpoint: String,
    #[serde(default = "default_follower")]
    role: String,
    #[serde(default = "default_priority")]
    priority: u32,
}

fn default_follower() -> String {
    "follower".to_string()
}

fn default_priority() -> u32 {
    100
}

async fn upsert_ha_peer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<UpsertHaPeerRequest>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let name = req.name.trim();
    let endpoint = req.endpoint.trim();
    let role = req.role.trim().to_ascii_lowercase();
    if name.is_empty() || endpoint.is_empty() {
        return Err(bad_request("name and endpoint are required"));
    }
    if !matches!(role.as_str(), "leader" | "follower") {
        return Err(bad_request("role must be leader or follower"));
    }
    let peer = state
        .control_store
        .lock()
        .await
        .upsert_ha_peer(
            name,
            endpoint,
            &role,
            req.priority,
            &Utc::now().to_rfc3339(),
        )
        .map_err(map_store_err)?;
    Ok((StatusCode::CREATED, Json(json!({ "peer": peer }))))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HeartbeatPeerRequest {
    #[serde(default = "default_true")]
    healthy: bool,
}

async fn heartbeat_ha_peer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
    Json(req): Json<HeartbeatPeerRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let peer_id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid peer UUID"))?;
    let peer = state
        .control_store
        .lock()
        .await
        .heartbeat_ha_peer(peer_id, req.healthy, &Utc::now().to_rfc3339())
        .map_err(map_store_err)?;
    Ok(Json(json!({ "peer": peer })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HaFailoverRequest {
    target_peer_id: Uuid,
    #[serde(default)]
    rehearsal: bool,
    #[serde(default = "default_true")]
    fence_previous_leader: bool,
    #[serde(default)]
    reason: Option<String>,
}

async fn trigger_ha_failover(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<HaFailoverRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let reason = req
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Operator-initiated HA failover");
    let store = state.control_store.lock().await;
    let event = store
        .perform_ha_failover(
            req.target_peer_id,
            req.rehearsal,
            req.fence_previous_leader,
            reason,
            &Utc::now().to_rfc3339(),
        )
        .map_err(|err| match err {
            StoreError::Conflict { .. } => {
                conflict("Split-brain guard: cluster quorum not met or target peer unhealthy")
            }
            other => map_store_err(other),
        })?;
    let peers = store.list_ha_peers().map_err(map_store_err)?;
    Ok(Json(json!({ "event": event, "peers": peers })))
}

async fn get_autoscale_policy(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let container_id =
        Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid container UUID"))?;
    let tenant_id = context.tenant_id.to_uuid();
    let store = state.control_store.lock().await;
    let _ = store
        .get_container_for_tenant(container_id, tenant_id)
        .map_err(map_store_err)?
        .ok_or_else(|| not_found("Container not found"))?;
    let policy = store
        .get_container_autoscale_policy(container_id, tenant_id)
        .map_err(map_store_err)?;
    let events = store
        .list_container_autoscale_events(container_id, tenant_id)
        .map_err(map_store_err)?;
    Ok(Json(json!({ "policy": policy, "events": events })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpsertAutoscalePolicyRequest {
    min_replicas: u32,
    max_replicas: u32,
    target_cpu_pct: u32,
    target_mem_pct: u32,
    #[serde(default = "default_cooldown")]
    cooldown_secs: u32,
    #[serde(default = "default_true")]
    enabled: bool,
}

fn default_cooldown() -> u32 {
    60
}

async fn upsert_autoscale_policy(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
    Json(req): Json<UpsertAutoscalePolicyRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let container_id =
        Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid container UUID"))?;
    if req.min_replicas == 0 || req.min_replicas > req.max_replicas || req.max_replicas > 100 {
        return Err(bad_request(
            "min_replicas must be >= 1 and <= max_replicas <= 100",
        ));
    }
    if req.target_cpu_pct == 0
        || req.target_cpu_pct > 100
        || req.target_mem_pct == 0
        || req.target_mem_pct > 100
    {
        return Err(bad_request(
            "target_cpu_pct and target_mem_pct must be between 1 and 100",
        ));
    }
    let tenant_id = context.tenant_id.to_uuid();
    let store = state.control_store.lock().await;
    let _ = store
        .get_container_for_tenant(container_id, tenant_id)
        .map_err(map_store_err)?
        .ok_or_else(|| not_found("Container not found"))?;
    let policy = store
        .upsert_container_autoscale_policy(
            container_id,
            tenant_id,
            req.min_replicas,
            req.max_replicas,
            req.target_cpu_pct,
            req.target_mem_pct,
            req.cooldown_secs,
            req.enabled,
            &Utc::now().to_rfc3339(),
        )
        .map_err(map_store_err)?;
    Ok(Json(json!({ "policy": policy })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EvaluateAutoscaleRequest {
    cpu_pct: f64,
    mem_pct: f64,
}

async fn evaluate_autoscale(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
    Json(req): Json<EvaluateAutoscaleRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let container_id =
        Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid container UUID"))?;
    if !(0.0..=1000.0).contains(&req.cpu_pct) || !(0.0..=1000.0).contains(&req.mem_pct) {
        return Err(bad_request("cpu_pct and mem_pct must be >= 0"));
    }
    let tenant_id = context.tenant_id.to_uuid();
    let store = state.control_store.lock().await;
    let _ = store
        .get_container_for_tenant(container_id, tenant_id)
        .map_err(map_store_err)?
        .ok_or_else(|| not_found("Container not found"))?;
    let (policy, event) = store
        .evaluate_container_autoscale(
            container_id,
            tenant_id,
            req.cpu_pct,
            req.mem_pct,
            &Utc::now().to_rfc3339(),
        )
        .map_err(map_store_err)?;
    Ok(Json(json!({ "policy": policy, "event": event })))
}

#[cfg(test)]
mod tests {
    use crate::app;
    use crate::telemetry::tests::{call, session, test_state};
    use axum::body::Body;
    use axum::http::{header::CONTENT_TYPE, Request, StatusCode};
    use http_body_util::BodyExt;
    use identity::Role;
    use serde_json::{json, Value};
    use tower::ServiceExt;
    use uuid::Uuid;

    async fn post_idem(
        router: &axum::Router,
        uri: &str,
        token: &str,
        key: &str,
        body: Value,
    ) -> (StatusCode, Value) {
        let req = Request::builder()
            .method("POST")
            .uri(uri)
            .header("Authorization", format!("Bearer {token}"))
            .header("Idempotency-Key", key)
            .header(CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let resp = router.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        let val = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, val)
    }

    #[tokio::test]
    async fn e2e_multipanel_import_transport_cutover_and_whole_rollback() {
        let state = test_state();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();
        let admin_a = session(&state, tenant_a, Role::tenant_admin()).await;
        let admin_b = session(&state, tenant_b, Role::tenant_admin()).await;
        let router = app(state.clone());

        // 1. Import HestiaCP manifest
        let (s, h_res) = call(
            &router,
            "POST",
            "/v1/migrations/import",
            Some(&admin_a),
            Some(json!({
                "source_panel": "hestiacp",
                "manifest": "DOMAIN='hestia.example.test'\nDOCROOT='/home/admin/web/hestia.example.test/public_html'\nDB='admin_wp'\nMAIL='info@hestia.example.test'\nDNS='@ A 203.0.113.10 300'",
                "transport_mode": "ssh_pull"
            })),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        let plan_id = h_res["plan"]["plan_id"].as_str().unwrap();
        assert_eq!(
            h_res["manifest"]["domains"][0]["domain"],
            "hestia.example.test"
        );
        assert_eq!(h_res["manifest"]["databases"][0], "admin_wp");

        // 2. Import cPanel cpmove & Plesk XML manifests
        let (s, c_res) = call(
            &router,
            "POST",
            "/v1/migrations/import",
            Some(&admin_a),
            Some(json!({
                "source_panel": "cpanel",
                "manifest": "DOMAIN=cpanel.example.test\nDOCUMENTROOT=/home/cp/public_html\nMYSQLDB=cp_app\nEMAIL=admin@cpanel.example.test\nDNS=cpanel.example.test. IN A 203.0.113.20",
                "transport_mode": "exporter_bundle"
            })),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        assert_eq!(c_res["manifest"]["source_panel"], "cpanel");

        let (s, p_res) = call(
            &router,
            "POST",
            "/v1/migrations/import",
            Some(&admin_a),
            Some(json!({
                "source_panel": "plesk",
                "manifest": "<plesk><domain><name>plesk.example.test</name><www_root>/var/www/vhosts/plesk.example.test/httpdocs</www_root></domain><database><name>plesk_db</name></database><mailname><name>postmaster</name></mailname><record><type>A</type><host>@</host><value>203.0.113.30</value></record></plesk>",
                "transport_mode": "same_server"
            })),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        assert_eq!(
            p_res["manifest"]["mail_accounts"][0],
            "postmaster@plesk.example.test"
        );

        // Conflict detection on duplicate domain
        let (s, _) = call(
            &router,
            "POST",
            "/v1/migrations/import",
            Some(&admin_a),
            Some(json!({
                "source_panel": "hestiacp",
                "manifest": "DOMAIN='hestia.example.test'",
                "fail_on_conflict": true
            })),
        )
        .await;
        assert_eq!(s, StatusCode::CONFLICT);

        // 3. Configure SSH transport with secret redaction + preflight dry-run
        let (s, tr_res) = call(
            &router,
            "POST",
            &format!("/v1/migrations/{plan_id}/transport"),
            Some(&admin_a),
            Some(json!({
                "mode": "ssh_pull",
                "source_host": "old-panel.example.test",
                "ssh_username": "root",
                "ssh_private_key": "-----BEGIN OPENSSH PRIVATE KEY-----\nSECRET"
            })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(tr_res["manifest"]["transport"]["has_ssh_key"], true);
        assert!(tr_res["manifest"]["transport"]
            .get("ssh_private_key")
            .is_none());

        let (s, pf_res) = call(
            &router,
            "POST",
            &format!("/v1/migrations/{plan_id}/preflight"),
            Some(&admin_a),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(pf_res["ok"], true);
        assert!(!pf_res["dry_run_diff"].as_array().unwrap().is_empty());

        // 4. Downtime control: TTL lower, incremental pre-sync, atomic cutover, whole rollback
        let (s, ttl_res) = call(
            &router,
            "POST",
            &format!("/v1/migrations/{plan_id}/cutover-control"),
            Some(&admin_a),
            Some(json!({ "action": "lower_ttl", "target_ttl_secs": 60 })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(ttl_res["manifest"]["ttl_lowered"], true);
        assert_eq!(ttl_res["manifest"]["target_ttl_secs"], 60);

        let (s, pre_res) = call(
            &router,
            "POST",
            &format!("/v1/migrations/{plan_id}/cutover-control"),
            Some(&admin_a),
            Some(json!({ "action": "presync" })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(pre_res["manifest"]["presync_count"], 1);

        let (s, cut_res) = call(
            &router,
            "POST",
            &format!("/v1/migrations/{plan_id}/cutover-control"),
            Some(&admin_a),
            Some(json!({ "action": "atomic_cutover" })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(cut_res["manifest"]["cutover_state"], "cutover_complete");
        assert!(cut_res["manifest"]["restore_point_id"].is_string());

        let (s, rb_res) = call(
            &router,
            "POST",
            &format!("/v1/migrations/{plan_id}/whole-rollback"),
            Some(&admin_a),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(rb_res["rolled_back"], true);
        assert_eq!(rb_res["manifest"]["cutover_state"], "rolled_back");

        // Foreign tenant cannot access Tenant A's migration manifest
        let (s, _) = call(
            &router,
            "GET",
            &format!("/v1/migrations/{plan_id}/mappings"),
            Some(&admin_b),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn e2e_ha_control_plane_quorum_and_failover() {
        let state = test_state();
        let tenant_a = Uuid::new_v4();
        let admin_a = session(&state, tenant_a, Role::tenant_admin()).await;
        let router = app(state.clone());

        // Single peer cannot failover (split-brain guard)
        let (s, p1) = call(
            &router,
            "POST",
            "/v1/ha/peers",
            Some(&admin_a),
            Some(json!({
                "name": "cp-1",
                "endpoint": "https://cp-1.internal:8443",
                "role": "leader",
                "priority": 10
            })),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        let p1_id = p1["peer"]["peer_id"].as_str().unwrap();

        let (s, _) = call(
            &router,
            "POST",
            "/v1/ha/failover",
            Some(&admin_a),
            Some(json!({ "target_peer_id": p1_id, "rehearsal": true })),
        )
        .await;
        assert_eq!(s, StatusCode::CONFLICT);

        // Add two more peers for quorum=2/3
        let (s, p2) = call(
            &router,
            "POST",
            "/v1/ha/peers",
            Some(&admin_a),
            Some(json!({
                "name": "cp-2",
                "endpoint": "https://cp-2.internal:8443",
                "role": "follower",
                "priority": 20
            })),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        let p2_id = p2["peer"]["peer_id"].as_str().unwrap();

        let (s, _) = call(
            &router,
            "POST",
            "/v1/ha/peers",
            Some(&admin_a),
            Some(json!({
                "name": "cp-3",
                "endpoint": "https://cp-3.internal:8443",
                "role": "follower",
                "priority": 30
            })),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);

        // Failover rehearsal promotes cp-2 and fences cp-1
        let (s, fo) = call(
            &router,
            "POST",
            "/v1/ha/failover",
            Some(&admin_a),
            Some(json!({
                "target_peer_id": p2_id,
                "rehearsal": true,
                "fence_previous_leader": true,
                "reason": "Scheduled DR rehearsal"
            })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(fo["event"]["new_leader_id"], p2_id);
        assert_eq!(fo["event"]["fenced_previous"], true);
        assert_eq!(fo["event"]["rehearsal"], true);
    }

    #[tokio::test]
    async fn e2e_container_horizontal_autoscaling() {
        let state = test_state();
        let tenant_a = Uuid::new_v4();
        let admin_a = session(&state, tenant_a, Role::tenant_admin()).await;
        let router = app(state.clone());

        // Register a node & create a container
        let (s, node_res) = call(
            &router,
            "POST",
            "/v1/nodes/register",
            Some("test-admin-token"),
            Some(json!({ "name": "s29-ctr-node" })),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        let node_id = node_res["node_id"].as_str().unwrap();

        let (s, ctr_res) = post_idem(
            &router,
            "/v1/containers",
            &admin_a,
            "s29-ctr-1",
            json!({
                "name": "s29-autoscale-app",
                "image": "ghcr.io/example/app@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
                "node_id": node_id,
            }),
        )
        .await;
        assert_eq!(s, StatusCode::ACCEPTED);
        let cid = ctr_res["container"]["id"].as_str().unwrap();

        // Configure autoscaling policy
        let (s, pol_res) = call(
            &router,
            "PUT",
            &format!("/v1/containers/{cid}/autoscale"),
            Some(&admin_a),
            Some(json!({
                "min_replicas": 1,
                "max_replicas": 5,
                "target_cpu_pct": 50,
                "target_mem_pct": 80,
                "cooldown_secs": 30,
                "enabled": true
            })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(pol_res["policy"]["current_replicas"], 1);

        // Evaluate high CPU -> scale up
        let (s, eval_res) = call(
            &router,
            "POST",
            &format!("/v1/containers/{cid}/autoscale/evaluate"),
            Some(&admin_a),
            Some(json!({ "cpu_pct": 140.0, "mem_pct": 40.0 })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(eval_res["event"]["action"], "scale_up");
        assert_eq!(eval_res["policy"]["current_replicas"], 3);
    }
}

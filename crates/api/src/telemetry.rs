#![forbid(unsafe_code)]

//! Sprint 25 telemetry API: long-term metric history, per-site/per-container
//! resource breakdown, TCP/ping checks, incidents, notification connectors,
//! diagnostics bundle and the public status page.

use axum::{
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{HeaderMap, StatusCode},
    routing::{delete, get, post},
    Json, Router,
};
use chrono::Utc;
use fusionpanel_control_store::{ContainerOperation, NewNetworkCheck, ResourceSample};
use identity::Permission;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use uuid::Uuid;

use super::{
    alerts::{is_loopback_host, safe_target_addresses, validate_webhook_url},
    node_jobs,
    websites::{require_website_permission, website_authorization_context},
    AppState, ErrorDetail, ErrorResponse,
};

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/telemetry/history", get(metric_history))
        .route("/v1/telemetry/resources", get(resource_breakdown))
        .route("/v1/telemetry/resources/{kind}/{id}", get(resource_history))
        .route(
            "/v1/nodes/{id}/resources",
            post(ingest_resource_sample).layer(DefaultBodyLimit::max(4096)),
        )
        .route("/v1/telemetry/checks", get(list_checks).post(create_check))
        .route("/v1/telemetry/checks/{id}", delete(delete_check))
        .route("/v1/telemetry/checks/{id}/run", post(run_check_now))
        .route("/v1/telemetry/incidents", get(list_incidents))
        .route(
            "/v1/telemetry/connectors",
            get(list_connectors).post(create_connector),
        )
        .route("/v1/telemetry/connectors/{id}", delete(delete_connector))
        .route(
            "/v1/telemetry/connectors/deliveries",
            get(list_connector_deliveries),
        )
        .route("/v1/telemetry/diagnostics", get(diagnostics_bundle))
        .route(
            "/v1/telemetry/status-page",
            get(get_status_page).put(update_status_page),
        )
        .route("/v1/status/{slug}", get(public_status_page))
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

fn parse_kind(kind: &str) -> Result<&'static str, ErrorResponse> {
    match kind {
        "site" => Ok("site"),
        "container" => Ok("container"),
        _ => Err(bad_request("kind must be 'site' or 'container'")),
    }
}

fn bounded_u64(
    q: &HashMap<String, String>,
    key: &str,
    default: u64,
    min: u64,
    max: u64,
) -> Result<u64, ErrorResponse> {
    match q.get(key) {
        None => Ok(default),
        Some(raw) => {
            let v: u64 = raw
                .parse()
                .map_err(|_| bad_request("Invalid numeric query parameter"))?;
            if v < min || v > max {
                return Err(bad_request("Query parameter out of range"));
            }
            Ok(v)
        }
    }
}

async fn metric_history(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ErrorResponse> {
    node_jobs::require_global_observability_admin(&state, &headers).await?;
    let node_id = Uuid::parse_str(q.get("node_id").map(String::as_str).unwrap_or(""))
        .map_err(|_| bad_request("node_id is required"))?;
    let minutes = bounded_u64(&q, "minutes", 60, 1, 7 * 24 * 60)?;
    let bucket = bounded_u64(&q, "bucket_secs", 60, 10, 86_400)?;
    let since = Utc::now().timestamp() - (minutes as i64) * 60;
    let points = state
        .control_store
        .lock()
        .await
        .metric_history(node_id, since, bucket as i64, 2000)
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "node_id": node_id, "points": points })))
}

/// Persists a sample into long-term history. Called by metric ingestion.
pub(super) async fn persist_metric_sample(
    state: &AppState,
    node_id: Uuid,
    cpu: f64,
    mem_used_kb: u64,
    mem_avail_kb: u64,
    disk_io: u64,
) {
    let _ = state.control_store.lock().await.record_metric_history(
        node_id,
        cpu,
        mem_used_kb,
        mem_avail_kb,
        disk_io,
        Utc::now().timestamp(),
    );
}

async fn resource_breakdown(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let kind = parse_kind(q.get("kind").map(String::as_str).unwrap_or("container"))?;
    let samples = state
        .control_store
        .lock()
        .await
        .resource_breakdown(context.tenant_id.to_uuid(), kind)
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "kind": kind, "resources": samples })))
}

async fn resource_history(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((kind, id)): Path<(String, String)>,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let kind = parse_kind(&kind)?;
    let scope_id = Uuid::parse_str(&id).map_err(|_| bad_request("Invalid id"))?;
    let minutes = bounded_u64(&q, "minutes", 60, 1, 48 * 60)?;
    let since = Utc::now().timestamp() - (minutes as i64) * 60;
    let samples = state
        .control_store
        .lock()
        .await
        .resource_history(
            context.tenant_id.to_uuid(),
            kind,
            &scope_id.to_string(),
            since,
            2000,
        )
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(
        json!({ "kind": kind, "id": scope_id, "samples": samples }),
    ))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ResourceIngestRequest {
    tenant_id: Uuid,
    scope_kind: String,
    scope_id: Uuid,
    cpu_millicores: u64,
    memory_bytes: u64,
    #[serde(default)]
    net_rx_bytes: u64,
    #[serde(default)]
    net_tx_bytes: u64,
}

async fn ingest_resource_sample(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(req): Json<ResourceIngestRequest>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let node_id = Uuid::parse_str(&id).map_err(|_| bad_request("Invalid node id"))?;
    let token = node_jobs::bearer_token(&headers).ok_or_else(node_jobs::unauthorized)?;
    node_jobs::authenticate_node(&state, node_id, token).await?;
    let kind = parse_kind(&req.scope_kind)?;
    if req.cpu_millicores > 1_000_000 || req.memory_bytes > (1u64 << 50) {
        return Err(bad_request("Resource sample out of range"));
    }
    {
        // A node may only report scopes owned by the claimed tenant, and a
        // container must be assigned to the reporting node.
        let store = state.control_store.lock().await;
        let owned = match kind {
            "container" => store
                .get_container_for_tenant(req.scope_id, req.tenant_id)
                .map_err(|_| node_jobs::internal_error())?
                .is_some_and(|c| c.node_id.is_none_or(|n| n == node_id)),
            _ => store
                .get_website_for_tenant(req.scope_id, req.tenant_id)
                .is_ok(),
        };
        if !owned {
            return Err(not_found("Scope not found for tenant"));
        }
    }
    let now = Utc::now();
    let sample = ResourceSample {
        scope_kind: kind.to_string(),
        scope_id: req.scope_id.to_string(),
        cpu_millicores: req.cpu_millicores,
        memory_bytes: req.memory_bytes,
        net_rx_bytes: req.net_rx_bytes,
        net_tx_bytes: req.net_tx_bytes,
        recorded_at: now.to_rfc3339(),
    };
    state
        .control_store
        .lock()
        .await
        .record_resource_sample(req.tenant_id, &sample, now.timestamp())
        .map_err(|_| node_jobs::internal_error())?;
    Ok((StatusCode::CREATED, Json(json!({ "sample": sample }))))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateCheckRequest {
    name: String,
    kind: String,
    host: String,
    #[serde(default)]
    port: Option<u16>,
    #[serde(default = "default_interval")]
    interval_seconds: u64,
    #[serde(default = "default_timeout")]
    timeout_millis: u64,
    #[serde(default = "default_threshold")]
    failure_threshold: u32,
    #[serde(default)]
    recovery_container_id: Option<Uuid>,
    #[serde(default = "default_cooldown")]
    recovery_cooldown_secs: u64,
    #[serde(default)]
    show_on_status_page: bool,
}

fn default_interval() -> u64 {
    60
}
fn default_timeout() -> u64 {
    2000
}
fn default_threshold() -> u32 {
    2
}
fn default_cooldown() -> u64 {
    300
}

fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && !host
            .bytes()
            .any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
}

async fn list_checks(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let checks = state
        .control_store
        .lock()
        .await
        .list_network_checks(context.tenant_id.to_uuid())
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "checks": checks })))
}

async fn create_check(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CreateCheckRequest>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let name = req.name.trim();
    let host = req.host.trim();
    if name.is_empty() || name.len() > 80 || !valid_host(host) {
        return Err(bad_request("Invalid check name or host"));
    }
    if !matches!(req.kind.as_str(), "tcp" | "ping") {
        return Err(bad_request("kind must be 'tcp' or 'ping'"));
    }
    if req.kind == "tcp" && req.port.is_none_or(|p| p == 0) {
        return Err(bad_request("TCP check requires a valid port"));
    }
    if !(10..=3600).contains(&req.interval_seconds)
        || !(100..=30_000).contains(&req.timeout_millis)
        || !(1..=20).contains(&req.failure_threshold)
    {
        return Err(bad_request(
            "Check interval, timeout, or threshold out of range",
        ));
    }
    let tenant_id = context.tenant_id.to_uuid();
    if let Some(cid) = req.recovery_container_id {
        super::containers::require_recovery_node(&state, tenant_id, cid).await?;
    }
    let check = state
        .control_store
        .lock()
        .await
        .create_network_check(
            tenant_id,
            &NewNetworkCheck {
                name: name.to_string(),
                kind: req.kind,
                host: host.to_string(),
                port: req.port,
                interval_seconds: req.interval_seconds,
                timeout_millis: req.timeout_millis,
                failure_threshold: req.failure_threshold,
                recovery_container_id: req.recovery_container_id,
                recovery_cooldown_secs: req.recovery_cooldown_secs,
                show_on_status_page: req.show_on_status_page,
            },
            &Utc::now().to_rfc3339(),
        )
        .map_err(|_| node_jobs::internal_error())?;
    Ok((StatusCode::CREATED, Json(json!({ "check": check }))))
}

async fn delete_check(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<StatusCode, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteDelete, None)?;
    let id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid check id"))?;
    let deleted = state
        .control_store
        .lock()
        .await
        .delete_network_check(id, context.tenant_id.to_uuid())
        .map_err(|_| node_jobs::internal_error())?;
    if !deleted {
        return Err(not_found("Check not found"));
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn probe_network_check(
    kind: &str,
    host: &str,
    port: Option<u16>,
    timeout_millis: u64,
) -> (bool, u64, Option<&'static str>) {
    let started = Instant::now();
    let timeout = Duration::from_millis(timeout_millis);
    let target_port = match kind {
        "tcp" => port.unwrap_or(80),
        _ => port.unwrap_or(80),
    };
    let addr = format!("{host}:{target_port}");
    match tokio::time::timeout(timeout, tokio::net::TcpStream::connect(&addr)).await {
        Ok(Ok(_stream)) => (
            true,
            u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
            None,
        ),
        Ok(Err(_)) => (
            false,
            u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
            Some("connect_refused"),
        ),
        Err(_) => (
            false,
            u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
            Some("timeout"),
        ),
    }
}

async fn dispatch_connectors(
    state: &AppState,
    tenant_id: Uuid,
    incident: &fusionpanel_control_store::IncidentRecord,
    event: &str,
) {
    let connectors = {
        let store = state.control_store.lock().await;
        store.connectors_for_dispatch(tenant_id).unwrap_or_default()
    };
    for conn in connectors {
        let body = if conn.kind == "pagerduty" {
            json!({
                "routing_key": conn.secret.as_deref().unwrap_or(""),
                "event_action": if event == "down" { "trigger" } else { "resolve" },
                "dedup_key": incident.id.to_string(),
                "payload": {
                    "summary": format!("FusionPanel check '{}' is {}", incident.check_name, incident.state),
                    "severity": if event == "down" { "critical" } else { "info" },
                    "source": "fusionpanel",
                }
            })
        } else {
            json!({
                "text": format!("[FusionPanel] {} check '{}' is {} (incident {})", event.to_uppercase(), incident.check_name, incident.state, incident.id),
                "event": event,
                "incident_id": incident.id,
                "check_name": incident.check_name,
            })
        };
        let (status_str, http_status, err_code) = match validate_webhook_url(&conn.url) {
            Err(_) => ("failed", None, Some("invalid_url")),
            Ok(url) => {
                let host = url.host_str().unwrap_or_default();
                let mut builder = reqwest::Client::builder()
                    .timeout(Duration::from_secs(3))
                    .redirect(reqwest::redirect::Policy::none())
                    .no_proxy();
                if !is_loopback_host(host) && host.parse::<std::net::IpAddr>().is_err() {
                    if let Some(addrs) = safe_target_addresses(&url).await {
                        if let Some(addr) = addrs.first() {
                            builder = builder.resolve(host, *addr);
                        }
                    }
                }
                match builder.build() {
                    Err(_) => ("failed", None, Some("client_error")),
                    Ok(client) => match client.post(url).json(&body).send().await {
                        Ok(resp) if resp.status().is_success() => {
                            ("delivered", Some(resp.status().as_u16()), None)
                        }
                        Ok(resp) => ("failed", Some(resp.status().as_u16()), Some("http_error")),
                        Err(_) => ("failed", None, Some("transport_error")),
                    },
                }
            }
        };
        let _ = state.control_store.lock().await.record_connector_delivery(
            tenant_id,
            conn.id,
            incident.id,
            event,
            status_str,
            http_status,
            err_code,
            &Utc::now().to_rfc3339(),
        );
    }
}

async fn run_check_now(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteUpdate, None)?;
    let id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid check id"))?;
    let tenant_id = context.tenant_id.to_uuid();
    let check = state
        .control_store
        .lock()
        .await
        .get_network_check(id, tenant_id)
        .map_err(|_| node_jobs::internal_error())?
        .ok_or_else(|| not_found("Check not found"))?;

    let (success, latency_ms, error_code) =
        probe_network_check(&check.kind, &check.host, check.port, check.timeout_millis).await;
    let now = Utc::now();
    let now_rfc = now.to_rfc3339();
    let now_unix = now.timestamp();

    let transition = state
        .control_store
        .lock()
        .await
        .record_network_check_result(id, success, latency_ms, error_code, &now_rfc, now_unix)
        .map_err(|_| node_jobs::internal_error())?;

    let mut recovery_triggered = false;
    if let Some((tr, incident)) = transition {
        let ev = match tr {
            fusionpanel_control_store::CheckTransition::Down => "down",
            fusionpanel_control_store::CheckTransition::Recovered => "recovered",
        };
        dispatch_connectors(&state, tenant_id, &incident, ev).await;
        if ev == "down" {
            if let Some(cid) = check.recovery_container_id {
                // Older checks may reference unbound or subsequently revoked nodes.
                // Keep the incident, but never enqueue recovery on another node.
                if super::containers::require_recovery_node(&state, tenant_id, cid)
                    .await
                    .is_ok()
                {
                    let claimed = state
                        .control_store
                        .lock()
                        .await
                        .claim_recovery_slot(id, &now_rfc, now_unix)
                        .unwrap_or(false);
                    if claimed {
                        let idem = format!("auto-recover-{}-{}", id, now_unix);
                        recovery_triggered = super::containers::lifecycle_container_inner(
                            &state,
                            tenant_id,
                            cid,
                            &idem,
                            ContainerOperation::Restart,
                        )
                        .await
                        .is_ok();
                    }
                }
            }
        }
    }

    let updated = state
        .control_store
        .lock()
        .await
        .get_network_check(id, tenant_id)
        .map_err(|_| node_jobs::internal_error())?
        .ok_or_else(|| not_found("Check not found"))?;
    Ok(Json(json!({
        "check": updated,
        "success": success,
        "latency_ms": latency_ms,
        "recovery_triggered": recovery_triggered,
    })))
}

async fn list_incidents(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let incidents = state
        .control_store
        .lock()
        .await
        .list_telemetry_incidents(context.tenant_id.to_uuid(), 100)
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "incidents": incidents })))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateConnectorRequest {
    kind: String,
    name: String,
    url: String,
    #[serde(default)]
    secret: Option<String>,
}

async fn list_connectors(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let connectors = state
        .control_store
        .lock()
        .await
        .list_connectors(context.tenant_id.to_uuid())
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "connectors": connectors })))
}

async fn create_connector(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CreateConnectorRequest>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    if !matches!(req.kind.as_str(), "slack" | "pagerduty" | "webhook") {
        return Err(bad_request(
            "kind must be 'slack', 'pagerduty', or 'webhook'",
        ));
    }
    let name = req.name.trim();
    if name.is_empty() || name.len() > 80 {
        return Err(bad_request("Invalid connector name"));
    }
    let url = validate_webhook_url(req.url.trim())?;
    let secret = req
        .secret
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let connector = state
        .control_store
        .lock()
        .await
        .create_connector(
            context.tenant_id.to_uuid(),
            &req.kind,
            name,
            url.as_str(),
            secret,
            &Utc::now().to_rfc3339(),
        )
        .map_err(|_| node_jobs::internal_error())?;
    Ok((StatusCode::CREATED, Json(json!({ "connector": connector }))))
}

async fn delete_connector(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<StatusCode, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteDelete, None)?;
    let id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid connector id"))?;
    let deleted = state
        .control_store
        .lock()
        .await
        .delete_connector(id, context.tenant_id.to_uuid())
        .map_err(|_| node_jobs::internal_error())?;
    if !deleted {
        return Err(not_found("Connector not found"));
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn list_connector_deliveries(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let deliveries = state
        .control_store
        .lock()
        .await
        .list_connector_deliveries(context.tenant_id.to_uuid(), 100)
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "deliveries": deliveries })))
}

async fn diagnostics_bundle(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let tenant_id = context.tenant_id.to_uuid();
    let store = state.control_store.lock().await;
    let checks = store
        .list_network_checks(tenant_id)
        .map_err(|_| node_jobs::internal_error())?;
    let incidents = store
        .list_telemetry_incidents(tenant_id, 25)
        .map_err(|_| node_jobs::internal_error())?;
    let containers = store
        .list_containers_for_tenant(tenant_id)
        .map_err(|_| node_jobs::internal_error())?;
    let websites = store
        .list_websites_for_tenant(tenant_id)
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({
        "generated_at": Utc::now().to_rfc3339(),
        "tenant_id": tenant_id,
        "summary": {
            "websites_count": websites.len(),
            "containers_count": containers.len(),
            "checks_count": checks.len(),
            "open_incidents": incidents.iter().filter(|i| i.state == "open").count(),
        },
        "checks": checks,
        "recent_incidents": incidents,
    })))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateStatusPageRequest {
    slug: String,
    title: String,
    enabled: bool,
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 48
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

async fn get_status_page(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let page = state
        .control_store
        .lock()
        .await
        .get_status_page(context.tenant_id.to_uuid())
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "status_page": page })))
}

async fn update_status_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<UpdateStatusPageRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteUpdate, None)?;
    let slug = req.slug.trim().to_ascii_lowercase();
    let title = req.title.trim();
    if !valid_slug(&slug) || title.is_empty() || title.len() > 80 {
        return Err(bad_request("Invalid status page slug or title"));
    }
    let tenant_id = context.tenant_id.to_uuid();
    let store = state.control_store.lock().await;
    if store
        .status_slug_taken(&slug, tenant_id)
        .map_err(|_| node_jobs::internal_error())?
    {
        return Err(ErrorResponse {
            error: ErrorDetail {
                code: "conflict",
                message: "Status page slug is already taken",
            },
        });
    }
    let page = store
        .upsert_status_page(
            tenant_id,
            &slug,
            title,
            req.enabled,
            &Utc::now().to_rfc3339(),
        )
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "status_page": page })))
}

async fn public_status_page(
    State(state): State<AppState>,
    Path(slug): Path<String>,
) -> Result<Json<Value>, ErrorResponse> {
    let slug = slug.trim().to_ascii_lowercase();
    if !valid_slug(&slug) {
        return Err(not_found("Status page not found"));
    }
    let page = state
        .control_store
        .lock()
        .await
        .public_status(&slug)
        .map_err(|_| node_jobs::internal_error())?
        .ok_or_else(|| not_found("Status page not found"))?;
    Ok(Json(page))
}

#[cfg(test)]
pub(crate) mod tests {
    use crate::jobs_backend::ApiJobs as JobStore;
    use crate::{app, AppState};
    use axum::{
        body::Body,
        http::{header, Request as HttpRequest, StatusCode},
    };
    use fusionpanel_control_store::ControlStore;
    use http_body_util::BodyExt;
    use identity::{Role, RoleBinding, Scope, Session, SqliteIdentityStore, TenantId, User};
    use serde_json::Value;
    use std::sync::Arc;
    use tokio::sync::Mutex;
    use tower::ServiceExt;
    use uuid::Uuid;

    pub(crate) fn test_state() -> AppState {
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

    pub(crate) async fn session(state: &AppState, tenant: Uuid, role: Role) -> String {
        let user = User::new(
            format!("tel-{}", Uuid::new_v4()),
            format!("{}@example.test", Uuid::new_v4()),
            "synthetic-password-hash".to_string(),
        )
        .unwrap();
        let tid = TenantId::from(tenant);
        let s = Session::new(user.id(), tid, 3600, 1800).unwrap();
        let token = s.id().to_string();
        let store = state.identity_store.lock().await;
        store.create_user(&user).unwrap();
        store
            .save_role_binding(&RoleBinding {
                user_id: user.id(),
                role,
                scope: Scope::Tenant { tenant_id: tid },
            })
            .unwrap();
        store.save_session(&s).unwrap();
        token
    }

    pub(crate) async fn call(
        router: &axum::Router,
        method: &str,
        uri: &str,
        auth: Option<&str>,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut b = HttpRequest::builder().method(method).uri(uri);
        if let Some(a) = auth {
            b = b.header(header::AUTHORIZATION, format!("Bearer {a}"));
        }
        let req = if let Some(v) = body {
            b.header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(v.to_string()))
                .unwrap()
        } else {
            b.body(Body::empty()).unwrap()
        };
        let resp = router.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        let value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, value)
    }

    #[tokio::test]
    async fn history_requires_global_admin_and_resources_are_tenant_isolated() {
        let state = test_state();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();
        let admin_a = session(&state, tenant_a, Role::tenant_admin()).await;
        let admin_b = session(&state, tenant_b, Role::tenant_admin()).await;
        let router = app(state.clone());

        // Tenant admins are not global observability admins.
        let node = Uuid::new_v4();
        let (s, _) = call(
            &router,
            "GET",
            &format!("/v1/telemetry/history?node_id={node}"),
            Some(&admin_a),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::FORBIDDEN);

        // Global admin reads history persisted by the store.
        state
            .control_store
            .lock()
            .await
            .record_metric_history(node, 42.0, 10, 90, 5, chrono::Utc::now().timestamp())
            .unwrap();
        let (s, v) = call(
            &router,
            "GET",
            &format!("/v1/telemetry/history?node_id={node}&minutes=5&bucket_secs=60"),
            Some("test-admin-token"),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(v["points"].as_array().unwrap().len(), 1);

        // Out-of-range parameters are rejected.
        let (s, _) = call(
            &router,
            "GET",
            &format!("/v1/telemetry/history?node_id={node}&minutes=999999"),
            Some("test-admin-token"),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);

        // Resource samples written for tenant A are invisible to tenant B.
        let sample = fusionpanel_control_store::ResourceSample {
            scope_kind: "container".into(),
            scope_id: Uuid::new_v4().to_string(),
            cpu_millicores: 250,
            memory_bytes: 1024,
            net_rx_bytes: 1,
            net_tx_bytes: 2,
            recorded_at: chrono::Utc::now().to_rfc3339(),
        };
        state
            .control_store
            .lock()
            .await
            .record_resource_sample(tenant_a, &sample, chrono::Utc::now().timestamp())
            .unwrap();
        let (s, v) = call(
            &router,
            "GET",
            "/v1/telemetry/resources?kind=container",
            Some(&admin_a),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(v["resources"].as_array().unwrap().len(), 1);
        let (s, v) = call(
            &router,
            "GET",
            "/v1/telemetry/resources?kind=container",
            Some(&admin_b),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert!(v["resources"].as_array().unwrap().is_empty());
        let (s, _) = call(
            &router,
            "GET",
            "/v1/telemetry/resources?kind=bogus",
            Some(&admin_a),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn e2e_check_down_connector_recovery_and_status_page() {
        let state = test_state();
        let tenant = Uuid::new_v4();
        let admin = session(&state, tenant, Role::tenant_admin()).await;
        let router = app(state.clone());

        // 1. Register a node and create a running container for auto-recovery.
        let (s, node_res) = call(
            &router,
            "POST",
            "/v1/nodes/register",
            Some("test-admin-token"),
            Some(serde_json::json!({ "name": "e2e-node" })),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        let node_id = node_res["node_id"].as_str().unwrap().to_string();

        let digest = "b".repeat(64);
        let create_req = HttpRequest::builder()
            .method("POST")
            .uri("/v1/containers")
            .header(header::AUTHORIZATION, format!("Bearer {admin}"))
            .header("idempotency-key", "e2e-cont-1")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                serde_json::json!({
                    "name": "e2e-web",
                    "image": format!("ghcr.io/fusionpanel/web:1.0@sha256:{digest}"),
                    "node_id": node_id,
                    "ports": [{ "host_port": 8080, "container_port": 80, "protocol": "tcp" }],
                })
                .to_string(),
            ))
            .unwrap();
        let create_resp = router.clone().oneshot(create_req).await.unwrap();
        assert_eq!(create_resp.status(), StatusCode::ACCEPTED);
        let create_bytes = create_resp.into_body().collect().await.unwrap().to_bytes();
        let create_json: Value = serde_json::from_slice(&create_bytes).unwrap();
        let container_id =
            Uuid::parse_str(create_json["container"]["id"].as_str().unwrap()).unwrap();
        let node_uuid = Uuid::parse_str(&node_id).unwrap();
        let create_job_id = Uuid::parse_str(create_json["job"]["id"].as_str().unwrap()).unwrap();
        let create_job = state
            .jobs_store
            .lock()
            .await
            .get(&create_job_id.to_string())
            .unwrap();
        let create_req_id =
            Uuid::parse_str(create_job.payload["request_id"].as_str().unwrap()).unwrap();
        let completed = state
            .control_store
            .lock()
            .await
            .complete_container_operation(
                create_req_id,
                super::ContainerOperation::Apply,
                Some(node_uuid),
                true,
                None,
                &chrono::Utc::now().to_rfc3339(),
            )
            .unwrap();
        assert!(completed);

        // 2. Start a loopback mock Slack webhook server.
        let received: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let received_clone = received.clone();
        let hook_router = axum::Router::new().route(
            "/slack",
            axum::routing::post(move |axum::Json(payload): axum::Json<Value>| {
                let rec = received_clone.clone();
                async move {
                    rec.lock().await.push(payload);
                    StatusCode::OK
                }
            }),
        );
        let hook_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let hook_port = hook_listener.local_addr().unwrap().port();
        let hook_task = tokio::spawn(async move {
            let _ = axum::serve(hook_listener, hook_router).await;
        });

        let (s, _) = call(
            &router,
            "POST",
            "/v1/telemetry/connectors",
            Some(&admin),
            Some(serde_json::json!({
                "kind": "slack",
                "name": "E2E Slack",
                "url": format!("http://127.0.0.1:{hook_port}/slack"),
            })),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);

        // 3. Reserve an unused loopback port by binding and dropping a listener.
        let probe_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let probe_port = probe_listener.local_addr().unwrap().port();
        drop(probe_listener);

        let (s, chk_res) = call(
            &router,
            "POST",
            "/v1/telemetry/checks",
            Some(&admin),
            Some(serde_json::json!({
                "name": "E2E Web TCP",
                "kind": "tcp",
                "host": "127.0.0.1",
                "port": probe_port,
                "failure_threshold": 1,
                "recovery_container_id": container_id,
                "show_on_status_page": true,
            })),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        let check_id = chk_res["check"]["id"].as_str().unwrap();

        let (s, _) = call(
            &router,
            "PUT",
            "/v1/telemetry/status-page",
            Some(&admin),
            Some(serde_json::json!({
                "slug": "acme-e2e",
                "title": "Acme E2E Status",
                "enabled": true,
            })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);

        // 4. Run check while port is closed -> down, webhook delivered, auto-recovery triggered, status major_outage.
        let (s, run_down) = call(
            &router,
            "POST",
            &format!("/v1/telemetry/checks/{check_id}/run"),
            Some(&admin),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(run_down["success"], false);
        assert_eq!(run_down["check"]["status"], "down");
        assert_eq!(run_down["recovery_triggered"], true);
        assert_eq!(received.lock().await.len(), 1);

        let (s, deliv) = call(
            &router,
            "GET",
            "/v1/telemetry/connectors/deliveries",
            Some(&admin),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(deliv["deliveries"][0]["status"], "delivered");

        let (s, pub_down) = call(&router, "GET", "/v1/status/acme-e2e", None, None).await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(pub_down["overall"], "major_outage");
        assert_eq!(pub_down["components"][0]["status"], "down");
        assert_eq!(pub_down["incidents"][0]["state"], "open");

        // 5. Re-bind listener on the probed port -> recovery -> status operational.
        let recovered_listener = tokio::net::TcpListener::bind(("127.0.0.1", probe_port))
            .await
            .unwrap();
        let (s, run_up) = call(
            &router,
            "POST",
            &format!("/v1/telemetry/checks/{check_id}/run"),
            Some(&admin),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(run_up["success"], true);
        assert_eq!(run_up["check"]["status"], "up");
        assert_eq!(received.lock().await.len(), 2);

        let (s, pub_up) = call(&router, "GET", "/v1/status/acme-e2e", None, None).await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(pub_up["overall"], "operational");
        assert_eq!(pub_up["components"][0]["status"], "up");
        assert_eq!(pub_up["incidents"][0]["state"], "resolved");

        drop(recovered_listener);
        hook_task.abort();
    }
}

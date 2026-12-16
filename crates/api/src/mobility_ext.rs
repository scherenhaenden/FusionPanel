#![forbid(unsafe_code)]

//! Sprint 33 API: Multi-node site+DB move & copy (NODE-07), load-aware placement
//! scheduler (NODE-08), strict LIFO rollback compensation (NODE-09, HOST-15),
//! and unified atomic site+database provisioning (DB-09).

use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post, put},
    Json, Router,
};
use chrono::Utc;
use fusionpanel_agent_protocol::{Operation, Request, TransferStagePayload};
use fusionpanel_control_store::{
    is_valid_domain, AtomicProvisionSpec, DatabaseEngine, PlacementWeights, StoreError,
    WebsiteSpec, WorkloadTransferSpec,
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
        .route("/v1/nodes/placement/profiles", get(list_placement_profiles))
        .route("/v1/nodes/{id}/capacity", put(upsert_node_capacity))
        .route(
            "/v1/nodes/placement/recommend",
            post(recommend_node_placement),
        )
        .route("/v1/mobility/placements", get(list_placements))
        .route(
            "/v1/mobility/transfers",
            get(list_transfers).post(execute_transfer),
        )
        .route("/v1/mobility/staging/{site_id}", post(stage_workload))
        .route("/v1/mobility/relay/{site_id}", post(relay_workload))
        .route("/v1/mobility/cutover/{site_id}", post(cutover_workload))
        .route("/v1/mobility/atomic-provision", post(atomic_provision))
        .route("/v1/mobility/transactions", get(list_transactions))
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
        StoreError::NotFound(_) | StoreError::WebsiteNotFound(_) => not_found("Resource not found"),
        StoreError::Conflict { .. }
        | StoreError::WebsiteConflict
        | StoreError::DatabaseConflict(_) => conflict("Resource conflicts with existing state"),
        StoreError::Parse(_) => bad_request("Invalid input"),
        StoreError::UnsupportedOperation(_) => ErrorResponse {
            error: ErrorDetail {
                code: "unsupported_operation",
                message: "Workload transfer requires a verified transport and cutover adapter",
            },
        },
        _ => node_jobs::internal_error(),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpsertNodeCapacityRequest {
    cpu_cores: u32,
    cpu_used_pct: f64,
    ram_total_mb: u64,
    ram_used_mb: u64,
    disk_total_gb: u64,
    disk_used_gb: u64,
    #[serde(default)]
    site_count: u32,
    #[serde(default = "default_region")]
    region: String,
}

fn default_region() -> String {
    "default".to_string()
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RecommendPlacementRequest {
    #[serde(default)]
    cpu_weight: Option<f64>,
    #[serde(default)]
    ram_weight: Option<f64>,
    #[serde(default)]
    disk_weight: Option<f64>,
    #[serde(default)]
    site_count_weight: Option<f64>,
    #[serde(default)]
    exclude_node_id: Option<Uuid>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AtomicProvisionRequest {
    domain: String,
    #[serde(default)]
    node_id: Option<Uuid>,
    #[serde(default = "default_site_kind")]
    site_kind: String,
    #[serde(default)]
    document_root: Option<String>,
    #[serde(default)]
    upstream_url: Option<String>,
    db_engine: String,
    db_name: String,
    db_user: String,
    #[serde(default)]
    db_password: Option<String>,
    #[serde(default = "default_true")]
    issue_tls: bool,
    #[serde(default)]
    inject_failure_step: Option<String>,
}

fn default_site_kind() -> String {
    "static".to_string()
}

fn default_true() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StageWorkloadRequest {
    transfer_id: Uuid,
    target_node_id: Uuid,
    #[serde(default)]
    recover: bool,
    recovery_id: Option<Uuid>,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum RelayPhase {
    Export,
    Import,
    Recover,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RelayWorkloadRequest {
    transfer_id: Uuid,
    target_node_id: Uuid,
    phase: RelayPhase,
    export_job_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExecuteTransferRequest {
    site_id: Uuid,
    target_node_id: Uuid,
    mode: String,
    #[serde(default)]
    target_domain: Option<String>,
    #[serde(default)]
    inject_checksum_mismatch: bool,
    #[serde(default)]
    inject_failure_step: Option<String>,
}

async fn list_placement_profiles(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let store = state.control_store.lock().await;
    let candidates = store
        .recommend_node_placement(&PlacementWeights::default(), None, &Utc::now().to_rfc3339())
        .map_err(map_store_err)?;
    Ok(Json(json!({ "candidates": candidates })))
}

async fn upsert_node_capacity(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
    Json(req): Json<UpsertNodeCapacityRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let node_id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid node UUID"))?;
    if !(0.0..=100.0).contains(&req.cpu_used_pct) {
        return Err(bad_request("cpu_used_pct must be between 0 and 100"));
    }
    let store = state.control_store.lock().await;
    let profile = store
        .upsert_node_capacity_profile(
            node_id,
            req.cpu_cores,
            req.cpu_used_pct,
            req.ram_total_mb,
            req.ram_used_mb,
            req.disk_total_gb,
            req.disk_used_gb,
            req.site_count,
            &req.region,
            &Utc::now().to_rfc3339(),
        )
        .map_err(map_store_err)?;
    Ok(Json(json!({ "profile": profile })))
}

async fn recommend_node_placement(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<RecommendPlacementRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let defaults = PlacementWeights::default();
    let weights = PlacementWeights {
        cpu_weight: req.cpu_weight.unwrap_or(defaults.cpu_weight),
        ram_weight: req.ram_weight.unwrap_or(defaults.ram_weight),
        disk_weight: req.disk_weight.unwrap_or(defaults.disk_weight),
        site_count_weight: req.site_count_weight.unwrap_or(defaults.site_count_weight),
    };
    let store = state.control_store.lock().await;
    let candidates = store
        .recommend_node_placement(&weights, req.exclude_node_id, &Utc::now().to_rfc3339())
        .map_err(map_store_err)?;
    let recommended_node_id = candidates.iter().find(|c| c.recommended).map(|c| c.node_id);
    Ok(Json(json!({
        "recommended_node_id": recommended_node_id,
        "weights": weights,
        "candidates": candidates,
    })))
}

async fn list_placements(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let store = state.control_store.lock().await;
    let placements = store
        .list_workload_placements(context.tenant_id.to_uuid())
        .map_err(map_store_err)?;
    Ok(Json(json!({ "placements": placements })))
}

async fn list_transfers(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let store = state.control_store.lock().await;
    let transfers = store
        .list_workload_transfers(context.tenant_id.to_uuid())
        .map_err(map_store_err)?;
    Ok(Json(json!({ "transfers": transfers })))
}

/// Relay snapshots through operator-configured storage. The source export must
/// finish before an import or recovery can be queued on the target.
async fn relay_workload(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(site_id): Path<Uuid>,
    Json(body): Json<RelayWorkloadRequest>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteUpdate, Some(site_id))?;
    let tenant = context.tenant_id.to_uuid();
    let source = {
        let store = state.control_store.lock().await;
        store
            .get_website_for_tenant(site_id, tenant)
            .map_err(map_store_err)?;
        let placement = store
            .get_workload_placement_by_site(site_id, tenant)
            .map_err(map_store_err)?
            .ok_or_else(|| not_found("Site placement not found"))?;
        let nodes = store.list_nodes().map_err(map_store_err)?;
        for node in [placement.node_id, body.target_node_id] {
            if store.get_node_tenant(node).map_err(map_store_err)? != Some(Some(tenant))
                || !nodes
                    .iter()
                    .any(|n| n.node_id == node && n.eligible && !n.revoked)
            {
                return Err(not_found("Node not available to tenant"));
            }
        }
        placement.node_id
    };
    let payload = TransferStagePayload {
        transfer_id: body.transfer_id,
        tenant_id: tenant,
        site_id,
        source_node_id: source,
        target_node_id: body.target_node_id,
    };
    payload
        .validate()
        .map_err(|_| bad_request("Invalid transfer identity"))?;
    let (operation, phase, target) = match body.phase {
        RelayPhase::Export => {
            if body.export_job_id.is_some() {
                return Err(bad_request("Export cannot reference a job"));
            }
            (
                Operation::TransferRelayExport(payload.clone()),
                "export",
                source,
            )
        }
        RelayPhase::Import | RelayPhase::Recover => {
            let export_id = body
                .export_job_id
                .as_deref()
                .ok_or_else(|| bad_request("Export job required"))?;
            let jobs = state.jobs_store.lock().await;
            let job = jobs
                .get(&export_id.to_string())
                .map_err(node_jobs::map_job_error)?;
            let target = jobs
                .get_target_node(&job.id)
                .map_err(node_jobs::map_job_error)?;
            let request: Request =
                serde_json::from_value(job.payload).map_err(|_| conflict("Invalid export job"))?;
            if job.kind != "agent_operation"
                || job.state != fusionpanel_jobs::JobState::Succeeded
                || target.as_deref() != Some(source.to_string().as_str())
                || !matches!(request.operation, Operation::TransferRelayExport(ref p) if p == &payload)
            {
                return Err(conflict("Export job does not match the completed transfer"));
            }
            match body.phase {
                RelayPhase::Import => (
                    Operation::TransferRelayImport(payload.clone()),
                    "import",
                    body.target_node_id,
                ),
                _ => (
                    Operation::TransferRelayRecover(payload.clone()),
                    "recover",
                    body.target_node_id,
                ),
            }
        }
    };
    let request = Request {
        version: 1,
        request_id: Uuid::new_v4(),
        operation,
    };
    request
        .validate()
        .map_err(|_| bad_request("Invalid transfer identity"))?;
    let value = serde_json::to_value(request).map_err(|_| node_jobs::internal_error())?;
    let fingerprint = json!({"phase":phase,"identity":payload});
    let key = format!("relay:{tenant}:{site_id}:{}:{phase}", body.transfer_id);
    let (job_id, _) = state
        .jobs_store
        .lock()
        .await
        .create_targeted_idempotent(
            "agent_operation",
            &value,
            &key,
            &fingerprint,
            &target.to_string(),
        )
        .map_err(node_jobs::map_job_error)?;
    Ok((
        StatusCode::ACCEPTED,
        Json(json!({"transfer_id":body.transfer_id,
        "job_id":job_id,"phase":phase,"cutover":false})),
    ))
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum CutoverAction {
    Activate,
    Rollback,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CutoverRequest {
    transfer_id: Uuid,
    target_node_id: Uuid,
    import_job_id: String,
    operation_id: Uuid,
    action: CutoverAction,
}

/// Activate or roll back only the verified import on its authorized target.
/// Placement and public routing remain unchanged.
async fn cutover_workload(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(site_id): Path<Uuid>,
    Json(body): Json<CutoverRequest>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteUpdate, Some(site_id))?;
    if body.operation_id.is_nil() || Uuid::parse_str(&body.import_job_id).is_err() {
        return Err(bad_request(
            "Valid operation and import job identities required",
        ));
    }
    let tenant = context.tenant_id.to_uuid();
    let source = {
        let store = state.control_store.lock().await;
        let site = store
            .get_website_for_tenant(site_id, tenant)
            .map_err(map_store_err)?;
        if !matches!(site.spec, WebsiteSpec::Static { .. })
            || site.state != fusionpanel_control_store::WebsiteState::Active
        {
            return Err(conflict("Cutover requires an active static website"));
        }
        let placement = store
            .get_workload_placement_by_site(site_id, tenant)
            .map_err(map_store_err)?
            .ok_or_else(|| not_found("Site placement not found"))?;
        let nodes = store.list_nodes().map_err(map_store_err)?;
        for node in [placement.node_id, body.target_node_id] {
            if store.get_node_tenant(node).map_err(map_store_err)? != Some(Some(tenant))
                || !nodes
                    .iter()
                    .any(|n| n.node_id == node && n.eligible && !n.revoked)
            {
                return Err(not_found("Node not available to tenant"));
            }
        }
        placement.node_id
    };
    let payload = TransferStagePayload {
        transfer_id: body.transfer_id,
        tenant_id: tenant,
        site_id,
        source_node_id: source,
        target_node_id: body.target_node_id,
    };
    payload
        .validate()
        .map_err(|_| bad_request("Invalid transfer identity"))?;
    {
        let jobs = state.jobs_store.lock().await;
        let job = jobs
            .get(&body.import_job_id)
            .map_err(node_jobs::map_job_error)?;
        let target = jobs
            .get_target_node(&job.id)
            .map_err(node_jobs::map_job_error)?;
        let request: Request =
            serde_json::from_value(job.payload).map_err(|_| conflict("Invalid import job"))?;
        if job.kind != "agent_operation"
            || job.state != fusionpanel_jobs::JobState::Succeeded
            || target.as_deref() != Some(body.target_node_id.to_string().as_str())
            || !matches!(request.operation, Operation::TransferRelayImport(ref p) if p == &payload)
        {
            return Err(conflict("Import job does not match the completed transfer"));
        }
    }
    let (operation, action) = match body.action {
        CutoverAction::Activate => (
            Operation::TransferCutoverActivate(payload.clone()),
            "activate",
        ),
        CutoverAction::Rollback => (
            Operation::TransferCutoverRollback(payload.clone()),
            "rollback",
        ),
    };
    let request = Request {
        version: 1,
        request_id: body.operation_id,
        operation,
    };
    request
        .validate()
        .map_err(|_| bad_request("Invalid transfer identity"))?;
    let value = serde_json::to_value(request).map_err(|_| node_jobs::internal_error())?;
    let fingerprint =
        json!({"action":action,"identity":payload,"import_job_id":body.import_job_id});
    let key = format!("cutover:{tenant}:{site_id}:{}", body.operation_id);
    let (job_id, _) = state
        .jobs_store
        .lock()
        .await
        .create_targeted_idempotent(
            "agent_operation",
            &value,
            &key,
            &fingerprint,
            &body.target_node_id.to_string(),
        )
        .map_err(node_jobs::map_job_error)?;
    Ok((
        StatusCode::ACCEPTED,
        Json(json!({"job_id":job_id,"action":action,"public_cutover":false})),
    ))
}

/// Stage a content-only snapshot. This never changes placement or activates
/// routing. The target resolves both roots from its protected local inventory.
async fn stage_workload(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(site_id): Path<Uuid>,
    Json(body): Json<StageWorkloadRequest>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteUpdate, Some(site_id))?;
    let tenant_id = context.tenant_id.to_uuid();
    if (body.recover && body.recovery_id.is_none_or(|id| id.is_nil()))
        || (!body.recover && body.recovery_id.is_some())
    {
        return Err(bad_request(
            "Recovery requires a nonzero recovery_id, and staging forbids it",
        ));
    }
    let source_node_id = {
        let store = state.control_store.lock().await;
        store
            .get_website_for_tenant(site_id, tenant_id)
            .map_err(map_store_err)?;
        let placement = store
            .get_workload_placement_by_site(site_id, tenant_id)
            .map_err(map_store_err)?
            .ok_or_else(|| not_found("Site placement not found"))?;
        let nodes = store.list_nodes().map_err(map_store_err)?;
        if !nodes
            .iter()
            .any(|n| n.node_id == placement.node_id && !n.revoked)
            || !nodes
                .iter()
                .any(|n| n.node_id == body.target_node_id && n.eligible && !n.revoked)
        {
            return Err(bad_request("Source or target node is unavailable"));
        }
        placement.node_id
    };
    let payload = TransferStagePayload {
        transfer_id: body.transfer_id,
        tenant_id,
        site_id,
        source_node_id,
        target_node_id: body.target_node_id,
    };
    payload
        .validate()
        .map_err(|_| bad_request("Invalid transfer identity"))?;
    let operation = if body.recover {
        Operation::TransferRecover(payload.clone())
    } else {
        Operation::TransferStage(payload.clone())
    };
    let request = Request {
        version: 1,
        request_id: Uuid::new_v4(),
        operation,
    };
    request
        .validate()
        .map_err(|_| bad_request("Invalid transfer identity"))?;
    let value = serde_json::to_value(&request).map_err(|_| node_jobs::internal_error())?;
    // The transfer ID and action identify a single durable request. A changed
    // target conflicts rather than silently redirecting a prior operation.
    let action = if body.recover { "recover" } else { "stage" };
    let key = format!(
        "transfer:{tenant_id}:{site_id}:{}:{action}",
        body.transfer_id
    );
    let fingerprint = json!({"action": action, "payload": payload});
    let (job_id, _) = state
        .jobs_store
        .lock()
        .await
        .create_targeted_idempotent(
            "agent_operation",
            &value,
            &key,
            &fingerprint,
            &body.target_node_id.to_string(),
        )
        .map_err(node_jobs::map_job_error)?;
    Ok((
        StatusCode::ACCEPTED,
        Json(json!({
            "transfer_id": body.transfer_id, "job_id": job_id,
            "state": "queued_or_existing", "cutover": false
        })),
    ))
}

async fn execute_transfer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<ExecuteTransferRequest>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    if req.mode != "move" && req.mode != "copy" {
        return Err(bad_request("mode must be 'move' or 'copy'"));
    }
    if let Some(ref td) = req.target_domain {
        if !td.trim().is_empty() && !is_valid_domain(td) {
            return Err(bad_request("Invalid target_domain"));
        }
    }
    let mut store = state.control_store.lock().await;
    let outcome = store
        .execute_workload_transfer(
            &WorkloadTransferSpec {
                tenant_id: context.tenant_id.to_uuid(),
                site_id: req.site_id,
                target_node_id: req.target_node_id,
                mode: req.mode,
                target_domain: req.target_domain,
                inject_checksum_mismatch: req.inject_checksum_mismatch,
                inject_failure_step: req.inject_failure_step,
            },
            &Utc::now().to_rfc3339(),
        )
        .map_err(map_store_err)?;

    if outcome.rolled_back {
        return Ok((
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({
                "rolled_back": true,
                "transfer": outcome.transfer,
                "transaction": outcome.transaction,
                "error": {
                    "code": "transfer_rolled_back",
                    "message": outcome.transaction.failure_reason.as_deref().unwrap_or("Transfer rolled back")
                }
            })),
        ));
    }

    Ok((
        StatusCode::CREATED,
        Json(json!({
            "rolled_back": false,
            "transfer": outcome.transfer,
            "transaction": outcome.transaction,
        })),
    ))
}

async fn atomic_provision(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<AtomicProvisionRequest>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;

    let domain = req.domain.trim().to_ascii_lowercase();
    if !is_valid_domain(&domain) {
        return Err(bad_request("Invalid domain name"));
    }
    let db_name = req.db_name.trim().to_string();
    let db_user = req.db_user.trim().to_string();
    if db_name.is_empty() || db_user.is_empty() {
        return Err(bad_request("db_name and db_user are required"));
    }
    let db_engine = DatabaseEngine::parse(req.db_engine.trim())
        .map_err(|_| bad_request("db_engine must be 'postgresql' or 'mariadb'"))?;

    let site_spec = match req.site_kind.as_str() {
        "static" => WebsiteSpec::Static {
            document_root: req
                .document_root
                .unwrap_or_else(|| format!("/var/www/{domain}/public_html")),
        },
        "reverse_proxy" => {
            let upstream = req
                .upstream_url
                .ok_or_else(|| bad_request("upstream_url required for reverse_proxy"))?;
            WebsiteSpec::ReverseProxy {
                upstream_url: upstream,
            }
        }
        _ => return Err(bad_request("site_kind must be 'static' or 'reverse_proxy'")),
    };

    let db_password = req
        .db_password
        .filter(|p| !p.trim().is_empty())
        .unwrap_or_else(|| format!("fp_{}", &Uuid::new_v4().to_string()[..12]));

    let mut store = state.control_store.lock().await;
    let outcome = store
        .atomic_provision_site_and_db(
            &AtomicProvisionSpec {
                tenant_id: context.tenant_id.to_uuid(),
                domain,
                node_id: req.node_id,
                site_spec,
                db_engine,
                db_name,
                db_user,
                db_password,
                issue_tls: req.issue_tls,
                inject_failure_step: req.inject_failure_step,
            },
            &Utc::now().to_rfc3339(),
        )
        .map_err(map_store_err)?;

    if outcome.rolled_back {
        return Ok((
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({
                "rolled_back": true,
                "transaction": outcome.transaction,
                "error": {
                    "code": "provisioning_rolled_back",
                    "message": outcome.transaction.failure_reason.as_deref().unwrap_or("Provisioning rolled back")
                }
            })),
        ));
    }

    Ok((
        StatusCode::CREATED,
        Json(json!({
            "rolled_back": false,
            "site": outcome.site,
            "database": outcome.database,
            "database_user": outcome.database_user,
            "placement": outcome.placement,
            "env_binding": outcome.env_binding,
            "transaction": outcome.transaction,
        })),
    ))
}

async fn list_transactions(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let store = state.control_store.lock().await;
    let transactions = store
        .list_provisioning_transactions(context.tenant_id.to_uuid())
        .map_err(map_store_err)?;
    Ok(Json(json!({ "transactions": transactions })))
}

#[cfg(test)]
mod tests {
    use crate::app;
    use crate::telemetry::tests::{call, session, test_state};
    use axum::http::StatusCode;
    use identity::Role;
    use serde_json::json;
    use uuid::Uuid;

    async fn register_node(router: &axum::Router, name: &str) -> String {
        let (s, res) = call(
            router,
            "POST",
            "/v1/nodes/register",
            Some("test-admin-token"),
            Some(json!({ "name": name })),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        res["node_id"].as_str().unwrap().to_string()
    }

    #[tokio::test]
    async fn e2e_load_aware_placement_scheduler() {
        let state = test_state();
        let tenant = Uuid::new_v4();
        let admin = session(&state, tenant, Role::tenant_admin()).await;
        let router = app(state.clone());

        let n_busy = register_node(&router, "s33-busy-node").await;
        let n_free = register_node(&router, "s33-free-node").await;

        let (s, _) = call(
            &router,
            "PUT",
            &format!("/v1/nodes/{n_busy}/capacity"),
            Some(&admin),
            Some(json!({
                "cpu_cores": 8,
                "cpu_used_pct": 85.0,
                "ram_total_mb": 16384,
                "ram_used_mb": 14336,
                "disk_total_gb": 500,
                "disk_used_gb": 450,
                "site_count": 12,
                "region": "eu-west"
            })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);

        let (s, _) = call(
            &router,
            "PUT",
            &format!("/v1/nodes/{n_free}/capacity"),
            Some(&admin),
            Some(json!({
                "cpu_cores": 8,
                "cpu_used_pct": 10.0,
                "ram_total_mb": 16384,
                "ram_used_mb": 2048,
                "disk_total_gb": 500,
                "disk_used_gb": 50,
                "site_count": 1,
                "region": "eu-west"
            })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);

        let (s, rec) = call(
            &router,
            "POST",
            "/v1/nodes/placement/recommend",
            Some(&admin),
            Some(json!({
                "cpu_weight": 0.4,
                "ram_weight": 0.3,
                "disk_weight": 0.2,
                "site_count_weight": 0.1
            })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(rec["recommended_node_id"], n_free);
        assert_eq!(rec["candidates"][0]["node_id"], n_free);
        assert_eq!(rec["candidates"][0]["recommended"], true);
        assert!(rec["candidates"][0]["breakdown"]["explanation"]
            .as_str()
            .unwrap()
            .contains("Score"));
    }

    #[tokio::test]
    async fn e2e_unified_atomic_provisioning_and_strict_lifo_rollback() {
        let state = test_state();
        let tenant = Uuid::new_v4();
        let admin = session(&state, tenant, Role::tenant_admin()).await;
        let router = app(state.clone());

        let n1 = register_node(&router, "s33-prov-node").await;

        // 1. Mid-flight failure injection at issue_tls -> strict LIFO compensation
        let (s, fail_res) = call(
            &router,
            "POST",
            "/v1/mobility/atomic-provision",
            Some(&admin),
            Some(json!({
                "domain": "lifo-test.example.test",
                "node_id": n1,
                "site_kind": "static",
                "db_engine": "postgresql",
                "db_name": "lifo_db",
                "db_user": "lifo_user",
                "db_password": "pw123456",
                "issue_tls": true,
                "inject_failure_step": "issue_tls"
            })),
        )
        .await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(fail_res["rolled_back"], true);
        let trace = fail_res["transaction"]["compensation_trace"]
            .as_array()
            .unwrap();
        let steps: Vec<&str> = trace
            .iter()
            .map(|e| e["step_name"].as_str().unwrap())
            .collect();
        assert_eq!(steps, vec!["create_vhost", "create_db", "create_unix_user"]);

        // Ensure no partial site or db remains
        let (s, sites) = call(&router, "GET", "/v1/websites", Some(&admin), None).await;
        assert_eq!(s, StatusCode::OK);
        assert!(sites["websites"].as_array().unwrap().is_empty());

        // 2. Successful atomic provisioning
        let (s, ok_res) = call(
            &router,
            "POST",
            "/v1/mobility/atomic-provision",
            Some(&admin),
            Some(json!({
                "domain": "atomic.example.test",
                "site_kind": "static",
                "db_engine": "mariadb",
                "db_name": "atomic_db",
                "db_user": "atomic_user",
                "db_password": "strong-password",
                "issue_tls": true
            })),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        assert_eq!(ok_res["rolled_back"], false);
        assert_eq!(ok_res["site"]["domain"], "atomic.example.test");
        assert_eq!(ok_res["database"]["name"], "atomic_db");
        assert_eq!(ok_res["placement"]["node_id"], n1);
        assert!(ok_res["env_binding"]
            .as_str()
            .unwrap()
            .contains("DATABASE_URL=mysql://atomic_user:strong-password@127.0.0.1:3306/atomic_db"));

        // Transactions list shows both committed & rolled_back
        let (s, txs) = call(
            &router,
            "GET",
            "/v1/mobility/transactions",
            Some(&admin),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(txs["transactions"].as_array().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn workload_transfer_requires_runtime_and_preserves_placement() {
        let state = test_state();
        let tenant = Uuid::new_v4();
        let admin = session(&state, tenant, Role::tenant_admin()).await;
        let router = app(state.clone());
        let source = register_node(&router, "s49-source").await;
        let target = register_node(&router, "s49-target").await;
        let (status, provision) = call(
            &router,
            "POST",
            "/v1/mobility/atomic-provision",
            Some(&admin),
            Some(json!({
                "domain": "mobile.example.test", "node_id": source,
                "db_engine": "postgresql", "db_name": "mobile_db", "db_user": "mobile_usr"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        let site_id = provision["site"]["id"].as_str().unwrap();
        for mode in ["move", "copy"] {
            let (status, response) = call(
                &router,
                "POST",
                "/v1/mobility/transfers",
                Some(&admin),
                Some(json!({
                    "site_id": site_id, "target_node_id": target, "mode": mode,
                    "target_domain": "mobile-copy.example.test"
                })),
            )
            .await;
            assert_eq!(status, StatusCode::NOT_IMPLEMENTED);
            assert_eq!(response["error"]["code"], "unsupported_operation");
        }
        let (status, transfers) =
            call(&router, "GET", "/v1/mobility/transfers", Some(&admin), None).await;
        assert_eq!(status, StatusCode::OK);
        assert!(transfers["transfers"].as_array().unwrap().is_empty());
        let (status, placements) = call(
            &router,
            "GET",
            "/v1/mobility/placements",
            Some(&admin),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(placements["placements"].as_array().unwrap().len(), 1);
        assert_eq!(placements["placements"][0]["node_id"], source);
    }
    #[tokio::test]
    async fn relay_requires_owned_nodes_and_matching_completed_export() {
        let state = test_state();
        let tenant = Uuid::new_v4();
        let admin = session(&state, tenant, Role::tenant_admin()).await;
        let foreign = session(&state, Uuid::new_v4(), Role::tenant_admin()).await;
        let router = app(state.clone());
        let source = register_node(&router, "relay-source").await;
        let target = register_node(&router, "relay-target").await;
        {
            let store = state.control_store.lock().await;
            assert!(store
                .assign_unowned_node_tenant(source.parse().unwrap(), tenant)
                .unwrap());
            assert!(store
                .assign_unowned_node_tenant(target.parse().unwrap(), tenant)
                .unwrap());
        }
        let (status, provision) = call(
            &router,
            "POST",
            "/v1/mobility/atomic-provision",
            Some(&admin),
            Some(json!({"domain":"relay.example.test","node_id":source,
            "db_engine":"postgresql","db_name":"relay_db","db_user":"relay_usr"})),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        let site = provision["site"]["id"].as_str().unwrap();
        let path = format!("/v1/mobility/relay/{site}");
        let transfer = Uuid::new_v4();
        let export = json!({"transfer_id":transfer,"target_node_id":target,"phase":"export"});
        let (status, _) = call(&router, "POST", &path, Some(&foreign), Some(export.clone())).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let (status, first) =
            call(&router, "POST", &path, Some(&admin), Some(export.clone())).await;
        assert_eq!(status, StatusCode::ACCEPTED);
        let (status, replay) = call(&router, "POST", &path, Some(&admin), Some(export)).await;
        assert_eq!(status, StatusCode::ACCEPTED);
        assert_eq!(first["job_id"], replay["job_id"]);
        let job = first["job_id"].as_str().unwrap().to_string();
        let import = json!({"transfer_id":transfer,"target_node_id":target,"phase":"import","export_job_id":job});
        let (status, _) = call(&router, "POST", &path, Some(&admin), Some(import.clone())).await;
        assert_eq!(status, StatusCode::CONFLICT);
        {
            let mut jobs = state.jobs_store.lock().await;
            assert_eq!(
                jobs.get_target_node(&job).unwrap().as_deref(),
                Some(source.as_str())
            );
            jobs.transition(&job, fusionpanel_jobs::JobState::Running, None)
                .unwrap();
            jobs.transition(&job, fusionpanel_jobs::JobState::Succeeded, None)
                .unwrap();
        }
        let mut wrong = import.clone();
        wrong["transfer_id"] = json!(Uuid::new_v4());
        let (status, _) = call(&router, "POST", &path, Some(&admin), Some(wrong)).await;
        assert_eq!(status, StatusCode::CONFLICT);
        let (status, result) = call(&router, "POST", &path, Some(&admin), Some(import)).await;
        assert_eq!(status, StatusCode::ACCEPTED);
        assert_eq!(result["cutover"], false);
        let jobs = state.jobs_store.lock().await;
        assert_eq!(
            jobs.get_target_node(&result["job_id"].as_str().unwrap().to_string())
                .unwrap()
                .as_deref(),
            Some(target.as_str())
        );
    }

    #[tokio::test]
    async fn staging_is_tenant_scoped_targeted_and_idempotent() {
        let state = test_state();
        let tenant = Uuid::new_v4();
        let admin = session(&state, tenant, Role::tenant_admin()).await;
        let foreign = session(&state, Uuid::new_v4(), Role::tenant_admin()).await;
        let router = app(state.clone());
        let source = register_node(&router, "stage-source").await;
        let target = register_node(&router, "stage-target").await;
        let (status, provision) = call(
            &router,
            "POST",
            "/v1/mobility/atomic-provision",
            Some(&admin),
            Some(json!({"domain":"stage.example.test","node_id":source,
                "db_engine":"postgresql","db_name":"stage_db","db_user":"stage_usr"})),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        let site = provision["site"]["id"].as_str().unwrap();
        let path = format!("/v1/mobility/staging/{site}");
        let transfer = Uuid::new_v4();
        let body = json!({"transfer_id":transfer,"target_node_id":target});
        let (status, _) = call(&router, "POST", &path, Some(&foreign), Some(body.clone())).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let (status, first) = call(&router, "POST", &path, Some(&admin), Some(body.clone())).await;
        assert_eq!(status, StatusCode::ACCEPTED);
        assert_eq!(first["cutover"], false);
        let (status, replay) = call(&router, "POST", &path, Some(&admin), Some(body)).await;
        assert_eq!(status, StatusCode::ACCEPTED);
        assert_eq!(first["job_id"], replay["job_id"]);
        let job_id = first["job_id"].as_str().unwrap().to_string();
        {
            let jobs = state.jobs_store.lock().await;
            assert_eq!(
                jobs.get_target_node(&job_id).unwrap().as_deref(),
                Some(target.as_str())
            );
            let job = jobs.get(&job_id).unwrap();
            assert_eq!(job.payload["operation"], "transfer.stage");
            assert_eq!(job.payload["payload"]["tenant_id"], tenant.to_string());
            assert_eq!(job.payload["payload"]["source_node_id"], source);
        }
        let (status, _) = call(
            &router,
            "POST",
            &path,
            Some(&admin),
            Some(json!({
                "transfer_id":transfer,"target_node_id":target,"recover":true
            })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let recovery = json!({"transfer_id":transfer,"target_node_id":target,
            "recover":true,"recovery_id":Uuid::new_v4()});
        let (status, recovered) =
            call(&router, "POST", &path, Some(&admin), Some(recovery.clone())).await;
        assert_eq!(status, StatusCode::ACCEPTED);
        assert_ne!(first["job_id"], recovered["job_id"]);
        let (status, repeated) = call(&router, "POST", &path, Some(&admin), Some(recovery)).await;
        assert_eq!(status, StatusCode::ACCEPTED);
        assert_eq!(recovered["job_id"], repeated["job_id"]);
        let (status, placements) = call(
            &router,
            "GET",
            "/v1/mobility/placements",
            Some(&admin),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(placements["placements"][0]["node_id"], source);
    }
}

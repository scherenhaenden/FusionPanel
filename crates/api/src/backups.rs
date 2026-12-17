#![forbid(unsafe_code)]

use super::{
    node_jobs,
    websites::{require_website_permission, website_authorization_context},
    AppState, ErrorDetail, ErrorResponse,
};
use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
    Json, Router,
};
use chrono::{DateTime, Timelike, Utc};
use fusionpanel_agent_protocol::{
    BackupCreatePayload, BackupDestination, BackupRestorePayload, BackupTarget, DatabaseEngineKind,
    Operation, Request,
};
use fusionpanel_control_store::{
    BackupOperation, BackupOverlapPolicy, BackupScheduleRecord, BackupScheduleRunStatus,
    DatabaseEngine, DatabaseState, NewBackupScheduleSpec, StoreError, TriggerScheduleSlotResult,
    WebsiteSpec,
};
use fusionpanel_jobs::{Job, JobState};
use identity::Permission;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum CreateBackupTargetRequest {
    Site { site_id: Uuid },
    Database { database_id: Uuid },
    Bundle { site_id: Uuid, database_id: Uuid },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateBackupRequest {
    target: CreateBackupTargetRequest,
    destination: BackupDestination,
    /// Opt in to the administratively bound database node.
    #[serde(default)]
    node_bound: bool,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RestoreBackupRequest {
    #[serde(default)]
    destination: Option<BackupDestination>,
    #[serde(default)]
    target_database_name: Option<String>,
    #[serde(default)]
    target_database_id: Option<Uuid>,
    #[serde(default)]
    target_document_root: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateBackupScheduleRequest {
    name: String,
    cron_expr: String,
    #[serde(default = "default_timezone")]
    timezone: String,
    target: serde_json::Value,
    destination: BackupDestination,
    #[serde(default = "default_retention_count")]
    retention_count: u32,
    #[serde(default = "default_overlap_policy")]
    overlap_policy: BackupOverlapPolicy,
}

fn default_timezone() -> String {
    "UTC".to_string()
}

fn default_retention_count() -> u32 {
    7
}

fn default_overlap_policy() -> BackupOverlapPolicy {
    BackupOverlapPolicy::Skip
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct TriggerScheduleRequest {
    #[serde(default)]
    slot_key: Option<String>,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/backups", get(list_backups).post(create_backup))
        .route("/api/v1/backups", get(list_backups).post(create_backup))
        .route(
            "/v1/backups/schedules",
            get(list_backup_schedules).post(create_backup_schedule),
        )
        .route(
            "/api/v1/backups/schedules",
            get(list_backup_schedules).post(create_backup_schedule),
        )
        .route(
            "/v1/backups/schedules/{id}",
            get(get_backup_schedule).delete(delete_backup_schedule),
        )
        .route(
            "/api/v1/backups/schedules/{id}",
            get(get_backup_schedule).delete(delete_backup_schedule),
        )
        .route(
            "/v1/backups/schedules/{id}/trigger",
            post(trigger_backup_schedule),
        )
        .route(
            "/api/v1/backups/schedules/{id}/trigger",
            post(trigger_backup_schedule),
        )
        .route(
            "/v1/backups/schedules/{id}/cancel",
            post(cancel_backup_schedule),
        )
        .route(
            "/api/v1/backups/schedules/{id}/cancel",
            post(cancel_backup_schedule),
        )
        .route(
            "/v1/backups/schedules/{id}/runs",
            get(list_backup_schedule_runs),
        )
        .route(
            "/api/v1/backups/schedules/{id}/runs",
            get(list_backup_schedule_runs),
        )
        .route("/v1/backups/{id}", get(get_backup))
        .route("/api/v1/backups/{id}", get(get_backup))
        .route("/v1/backups/{id}/restore", post(restore_backup))
        .route("/api/v1/backups/{id}/restore", post(restore_backup))
}

async fn list_backups(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::BackupCreate, None)?;
    let backups = state
        .control_store
        .lock()
        .await
        .list_backups_for_tenant(context.tenant_id.to_uuid())
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "backups": backups })))
}

async fn get_backup(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::BackupCreate, None)?;
    let backup_id = parse_uuid(&id)?;
    let backup = state
        .control_store
        .lock()
        .await
        .get_backup_for_tenant(backup_id, context.tenant_id.to_uuid())
        .map_err(|_| node_jobs::internal_error())?
        .ok_or_else(not_found)?;
    Ok(Json(json!({ "backup": backup })))
}

async fn create_backup(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<CreateBackupRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::BackupCreate, None)?;
    let raw_key = idempotency_key(&headers)?;
    let tenant_id = context.tenant_id.to_uuid();

    body.destination
        .validate()
        .map_err(|_| bad_request("Invalid backup destination"))?;

    let target = resolve_backup_target(&state, tenant_id, body.target).await?;
    let node_id = match &target {
        BackupTarget::Database { database_id, .. } => {
            let store = state.control_store.lock().await;
            let binding = store
                .database_node_binding(*database_id, tenant_id)
                .map_err(map_store_error)?;
            match (body.node_bound, binding) {
                (true, Some(node)) => {
                    let db = store
                        .get_database_for_tenant(*database_id, tenant_id)
                        .map_err(map_store_error)?
                        .ok_or_else(not_found)?;
                    if db.state != DatabaseState::Ready {
                        return Err(bad_request("Bound database must be ready"));
                    }
                    ensure_node_available(&store, node, tenant_id)?;
                    Some(node)
                }
                (true, None) => return Err(bad_request("Database has no authorized node binding")),
                (false, Some(_)) => {
                    return Err(bad_request("Bound databases require node_bound execution"))
                }
                (false, None) => None,
            }
        }
        BackupTarget::Bundle { database_id, .. } => {
            let store = state.control_store.lock().await;
            if store
                .database_node_binding(*database_id, tenant_id)
                .map_err(map_store_error)?
                .is_some()
            {
                return Err(bad_request(
                    "Bound databases cannot use legacy bundle backups",
                ));
            }
            if body.node_bound {
                return Err(bad_request(
                    "Node-bound backup supports database targets only",
                ));
            }
            None
        }
        _ if body.node_bound => {
            return Err(bad_request(
                "Node-bound backup supports database targets only",
            ))
        }
        _ => None,
    };
    let scoped_key = node_id.map(|_| bound_key(tenant_id, raw_key));
    let key = scoped_key.as_deref().unwrap_or(raw_key);
    let backup_id = Uuid::new_v4();
    let archive_key = format!("tenant-{tenant_id}/backup-{backup_id}.tar.gz");
    let (dest_kind, dest_summary) = summarize_destination(&body.destination);
    let target_json = serde_json::to_value(&target).map_err(|_| node_jobs::internal_error())?;
    let fingerprint = format!("create:{tenant_id}:{target_json}:{dest_kind}:{dest_summary}");
    let fingerprint = match node_id {
        Some(node) => format!("{fingerprint}:node:{node}"),
        None => fingerprint,
    };
    let now = Utc::now().to_rfc3339();

    let reservation = state
        .control_store
        .lock()
        .await
        .reserve_backup_create(
            tenant_id,
            backup_id,
            &archive_key,
            target_json,
            dest_kind,
            &dest_summary,
            key,
            &fingerprint,
            &now,
        )
        .map_err(map_store_error)?;

    if let Some(node) = node_id {
        state
            .control_store
            .lock()
            .await
            .bind_backup_node(reservation.backup.id, tenant_id, node)
            .map_err(map_store_error)?;
    }
    let resolved_target: BackupTarget = serde_json::from_value(reservation.backup.target.clone())
        .map_err(|_| node_jobs::internal_error())?;
    let request = Request {
        version: 1,
        request_id: reservation.request_id,
        operation: Operation::BackupCreate(BackupCreatePayload {
            backup_id: reservation.backup.id,
            tenant_id,
            archive_key: reservation.backup.archive_key.clone(),
            target: resolved_target,
            destination: body.destination,
        }),
    };
    let job =
        enqueue_backup_job(&state, key, &request, reservation.existing_job_id, node_id).await?;
    Ok((
        StatusCode::ACCEPTED,
        Json(json!({
            "backup": reservation.backup,
            "job": node_jobs::sanitize_job_for_operator(job),
        })),
    ))
}

async fn restore_backup(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Option<Json<RestoreBackupRequest>>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::BackupRestore, None)?;
    let raw_key = idempotency_key(&headers)?;
    let backup_id = parse_uuid(&id)?;
    let tenant_id = context.tenant_id.to_uuid();
    let req = body.map(|b| b.0).unwrap_or_default();

    let existing = state
        .control_store
        .lock()
        .await
        .get_backup_for_tenant(backup_id, tenant_id)
        .map_err(|_| node_jobs::internal_error())?
        .ok_or_else(not_found)?;

    let node_id = state
        .control_store
        .lock()
        .await
        .backup_node_binding(backup_id, tenant_id)
        .map_err(map_store_error)?;
    if node_id.is_none() {
        let target: BackupTarget = serde_json::from_value(existing.target.clone())
            .map_err(|_| node_jobs::internal_error())?;
        let (source_id, source_name, engine) = match target {
            BackupTarget::Database {
                database_id,
                name,
                engine,
            } => (Some(database_id), Some(name), Some(engine)),
            BackupTarget::Bundle {
                database_id,
                database_name,
                engine,
                ..
            } => (Some(database_id), Some(database_name), Some(engine)),
            BackupTarget::Site { .. } => (None, None, None),
        };
        let store = state.control_store.lock().await;
        if let (Some(source), Some(engine)) = (source_id, engine) {
            let engine = match engine {
                DatabaseEngineKind::Postgresql => DatabaseEngine::Postgresql,
                DatabaseEngineKind::Mariadb => DatabaseEngine::Mariadb,
            };
            if store
                .database_node_binding(source, tenant_id)
                .map_err(map_store_error)?
                .is_some()
                || store
                    .is_database_name_bound(
                        req.target_database_name
                            .as_deref()
                            .or(source_name.as_deref())
                            .unwrap_or(""),
                        engine,
                    )
                    .map_err(map_store_error)?
            {
                return Err(bad_request("Bound databases require node-bound restore"));
            }
        }
    }
    let bound_target = if let Some(node) = node_id {
        if !existing
            .manifest_sha256
            .as_ref()
            .is_some_and(|sha| sha.len() == 64 && sha.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return Err(bad_request(
                "Bound restore requires a verified archive checksum",
            ));
        }
        if req.target_database_name.is_some() || req.target_document_root.is_some() {
            return Err(bad_request(
                "Node-bound restore requires target_database_id",
            ));
        }
        let target_id = req
            .target_database_id
            .ok_or_else(|| bad_request("target_database_id is required"))?;
        let source: BackupTarget = serde_json::from_value(existing.target.clone())
            .map_err(|_| node_jobs::internal_error())?;
        let BackupTarget::Database {
            engine,
            database_id: source_id,
            ..
        } = source
        else {
            return Err(bad_request(
                "Node-bound restore supports database backups only",
            ));
        };
        if target_id == source_id {
            return Err(bad_request(
                "Restore target must be an independent database",
            ));
        }
        let store = state.control_store.lock().await;
        ensure_node_available(&store, node, tenant_id)?;
        let db = store
            .get_database_for_tenant(target_id, tenant_id)
            .map_err(map_store_error)?
            .ok_or_else(|| bad_request("Restore database not found"))?;
        if db.state != DatabaseState::Ready
            || map_db_engine(db.engine) != engine
            || store
                .database_node_binding(target_id, tenant_id)
                .map_err(map_store_error)?
                != Some(node)
        {
            return Err(bad_request(
                "Restore database must be ready on the same bound node and engine",
            ));
        }
        Some((target_id, db.name))
    } else {
        if req.target_database_id.is_some() {
            return Err(bad_request("target_database_id requires node-bound backup"));
        }
        None
    };
    let scoped_key = node_id.map(|_| bound_key(tenant_id, raw_key));
    let key = scoped_key.as_deref().unwrap_or(raw_key);
    let destination = match req.destination {
        Some(dest) => dest,
        None if existing.destination_kind == "local" => BackupDestination::Local {
            base_dir: existing.destination_summary.clone(),
        },
        None => {
            return Err(bad_request(
                "Destination with S3 credentials is required to restore an S3 backup",
            ))
        }
    };
    destination
        .validate()
        .map_err(|_| bad_request("Invalid backup destination"))?;

    let (dest_kind, dest_summary) = summarize_destination(&destination);
    let fingerprint = format!("restore:{tenant_id}:{backup_id}:{dest_kind}:{dest_summary}");
    let fingerprint = match &bound_target {
        Some((target_id, _)) => format!("{fingerprint}:database:{target_id}"),
        None => fingerprint,
    };
    let now = Utc::now().to_rfc3339();

    let reservation = state
        .control_store
        .lock()
        .await
        .reserve_backup_restore(backup_id, tenant_id, key, &fingerprint, &now)
        .map_err(map_store_error)?
        .ok_or_else(not_found)?;

    let mut resolved_target: BackupTarget =
        serde_json::from_value(reservation.backup.target.clone())
            .map_err(|_| node_jobs::internal_error())?;
    if let Some((target_id, name)) = bound_target {
        if let BackupTarget::Database {
            database_id,
            name: db_name,
            ..
        } = &mut resolved_target
        {
            *database_id = target_id;
            *db_name = name;
        } else {
            return Err(node_jobs::internal_error());
        }
    }
    match &mut resolved_target {
        BackupTarget::Site { document_root, .. } => {
            if let Some(override_root) = req.target_document_root {
                *document_root = override_root;
            }
        }
        BackupTarget::Database { name, .. } => {
            if let Some(override_db) = req.target_database_name {
                *name = override_db;
            }
        }
        BackupTarget::Bundle {
            document_root,
            database_name,
            ..
        } => {
            if let Some(override_root) = req.target_document_root {
                *document_root = override_root;
            }
            if let Some(override_db) = req.target_database_name {
                *database_name = override_db;
            }
        }
    }
    let request = Request {
        version: 1,
        request_id: reservation.request_id,
        operation: Operation::BackupRestore(BackupRestorePayload {
            backup_id: reservation.backup.id,
            tenant_id,
            archive_key: reservation.backup.archive_key.clone(),
            target: resolved_target,
            destination,
            expected_sha256: reservation.backup.manifest_sha256.clone(),
        }),
    };
    let job =
        enqueue_backup_job(&state, key, &request, reservation.existing_job_id, node_id).await?;
    Ok((
        StatusCode::ACCEPTED,
        Json(json!({
            "backup": reservation.backup,
            "job": node_jobs::sanitize_job_for_operator(job),
        })),
    ))
}

async fn resolve_backup_target(
    state: &AppState,
    tenant_id: Uuid,
    target: CreateBackupTargetRequest,
) -> Result<BackupTarget, ErrorResponse> {
    let store = state.control_store.lock().await;
    match target {
        CreateBackupTargetRequest::Site { site_id } => {
            let site =
                store
                    .get_website_for_tenant(site_id, tenant_id)
                    .map_err(|err| match err {
                        StoreError::WebsiteNotFound(_) => bad_request("Referenced site not found"),
                        _ => node_jobs::internal_error(),
                    })?;
            let WebsiteSpec::Static { document_root } = site.spec else {
                return Err(bad_request(
                    "Only static websites with a document_root can be backed up",
                ));
            };
            Ok(BackupTarget::Site {
                site_id: site.id,
                domain: site.domain,
                document_root,
            })
        }
        CreateBackupTargetRequest::Database { database_id } => {
            let db = store
                .get_database_for_tenant(database_id, tenant_id)
                .map_err(|_| node_jobs::internal_error())?
                .ok_or_else(|| bad_request("Referenced database not found"))?;
            Ok(BackupTarget::Database {
                database_id: db.id,
                name: db.name,
                engine: map_db_engine(db.engine),
            })
        }
        CreateBackupTargetRequest::Bundle {
            site_id,
            database_id,
        } => {
            let site =
                store
                    .get_website_for_tenant(site_id, tenant_id)
                    .map_err(|err| match err {
                        StoreError::WebsiteNotFound(_) => bad_request("Referenced site not found"),
                        _ => node_jobs::internal_error(),
                    })?;
            let WebsiteSpec::Static { document_root } = site.spec else {
                return Err(bad_request(
                    "Only static websites with a document_root can be backed up",
                ));
            };
            let db = store
                .get_database_for_tenant(database_id, tenant_id)
                .map_err(|_| node_jobs::internal_error())?
                .ok_or_else(|| bad_request("Referenced database not found"))?;
            Ok(BackupTarget::Bundle {
                site_id: site.id,
                domain: site.domain,
                document_root,
                database_id: db.id,
                database_name: db.name,
                engine: map_db_engine(db.engine),
            })
        }
    }
}

fn map_db_engine(engine: DatabaseEngine) -> DatabaseEngineKind {
    match engine {
        DatabaseEngine::Postgresql => DatabaseEngineKind::Postgresql,
        DatabaseEngine::Mariadb => DatabaseEngineKind::Mariadb,
    }
}

fn summarize_destination(dest: &BackupDestination) -> (&'static str, String) {
    match dest {
        BackupDestination::Local { base_dir } => ("local", base_dir.clone()),
        BackupDestination::S3 {
            endpoint,
            bucket,
            prefix,
            ..
        } => {
            let summary = match prefix.as_deref() {
                Some(p) if !p.is_empty() => format!("{endpoint}/{bucket}/{p}"),
                _ => format!("{endpoint}/{bucket}"),
            };
            ("s3", summary)
        }
    }
}

async fn enqueue_backup_job(
    state: &AppState,
    idempotency_key: &str,
    request: &Request,
    existing_job_id: Option<Uuid>,
    node_id: Option<Uuid>,
) -> Result<Job, ErrorResponse> {
    if let Some(job_id) = existing_job_id {
        return state
            .jobs_store
            .lock()
            .await
            .get(&job_id.to_string())
            .map_err(node_jobs::map_job_error);
    }
    request
        .validate()
        .map_err(|_| bad_request("Invalid backup request"))?;
    let payload = serde_json::to_value(request).map_err(|_| node_jobs::internal_error())?;
    let job_key = format!("backup:{idempotency_key}");
    let (job_id, _) = {
        let mut jobs = state.jobs_store.lock().await;
        match node_id {
            Some(node) => jobs.create_targeted_idempotent(
                "agent_operation",
                &payload,
                &job_key,
                &payload,
                &node.to_string(),
            ),
            None => jobs.create_idempotent("agent_operation", &payload, &job_key, &payload),
        }
        .map_err(node_jobs::map_job_error)?
    };
    let job_uuid = Uuid::parse_str(&job_id).map_err(|_| node_jobs::internal_error())?;
    state
        .control_store
        .lock()
        .await
        .attach_backup_operation_job(idempotency_key, job_uuid)
        .map_err(|_| node_jobs::internal_error())?;
    state
        .jobs_store
        .lock()
        .await
        .get(&job_id)
        .map_err(node_jobs::map_job_error)
}

pub(super) async fn record_completion(state: &AppState, job: &Job) -> Result<(), ErrorResponse> {
    if job.kind != "agent_operation" {
        return Ok(());
    }
    let Ok(request) = serde_json::from_value::<Request>(job.payload.clone()) else {
        return Ok(());
    };
    let succeeded = job.state == JobState::Succeeded;
    let error_text = if succeeded {
        None
    } else {
        Some(
            job.error_text
                .as_deref()
                .unwrap_or("Backup operation failed"),
        )
    };
    let manifest_sha256 = if succeeded {
        let logs = state
            .jobs_store
            .lock()
            .await
            .list_logs(&job.id)
            .unwrap_or_default();
        logs.iter().rev().find_map(|entry| {
            entry
                .text
                .split_whitespace()
                .find_map(|tok| tok.strip_prefix("sha256="))
                .filter(|sha| sha.len() == 64 && sha.chars().all(|c| c.is_ascii_hexdigit()))
                .map(str::to_string)
        })
    } else {
        None
    };

    let now = Utc::now().to_rfc3339();
    let mut store = state.control_store.lock().await;
    match request.operation {
        Operation::BackupCreate(payload) => {
            store
                .complete_backup_operation(
                    BackupOperation::Create,
                    payload.backup_id,
                    request.request_id,
                    succeeded,
                    manifest_sha256.as_deref(),
                    error_text,
                    &now,
                )
                .map_err(|_| node_jobs::internal_error())?;
            if let Ok(job_id) = Uuid::parse_str(&job.id) {
                let verified = succeeded && manifest_sha256.is_some();
                let schedule_error = if verified {
                    None
                } else {
                    Some(error_text.unwrap_or("Backup did not produce a verified checksum"))
                };
                store
                    .complete_bound_backup_slot(job_id, verified, schedule_error, &now)
                    .map_err(|_| node_jobs::internal_error())?;
            }
        }
        Operation::BackupRestore(payload) => {
            store
                .complete_backup_operation(
                    BackupOperation::Restore,
                    payload.backup_id,
                    request.request_id,
                    succeeded,
                    None,
                    error_text,
                    &now,
                )
                .map_err(|_| node_jobs::internal_error())?;
        }
        _ => {}
    }
    Ok(())
}

fn bound_key(tenant_id: Uuid, key: &str) -> String {
    use sha2::{Digest, Sha256};
    format!("bound:{tenant_id}:{:x}", Sha256::digest(key.as_bytes()))
}

fn ensure_node_available(
    store: &fusionpanel_control_store::ControlStore,
    node: Uuid,
    tenant: Uuid,
) -> Result<(), ErrorResponse> {
    if store.get_node_tenant(node).map_err(map_store_error)? != Some(Some(tenant)) {
        return Err(bad_request("Bound node is unavailable"));
    }
    let nodes = store
        .list_nodes()
        .map_err(|_| node_jobs::internal_error())?;
    if nodes
        .iter()
        .any(|n| n.node_id == node && n.eligible && !n.revoked)
    {
        Ok(())
    } else {
        Err(bad_request("Bound node is unavailable"))
    }
}

fn idempotency_key(headers: &HeaderMap) -> Result<&str, ErrorResponse> {
    headers
        .get("idempotency-key")
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.trim().is_empty() && value.len() <= 255)
        .ok_or_else(|| bad_request("Idempotency-Key header is required"))
}

fn parse_uuid(value: &str) -> Result<Uuid, ErrorResponse> {
    Uuid::parse_str(value).map_err(|_| bad_request("Invalid UUID"))
}

fn bad_request(message: &'static str) -> ErrorResponse {
    ErrorResponse {
        error: ErrorDetail {
            code: "bad_request",
            message,
        },
    }
}

fn not_found() -> ErrorResponse {
    ErrorResponse {
        error: ErrorDetail {
            code: "not_found",
            message: "Backup not found",
        },
    }
}

fn map_store_error(error: StoreError) -> ErrorResponse {
    match error {
        StoreError::IdempotencyConflict => ErrorResponse {
            error: ErrorDetail {
                code: "conflict",
                message: "Idempotency-Key was reused with a different backup payload",
            },
        },
        StoreError::DatabaseConflict(_)
        | StoreError::NotFound(_)
        | StoreError::DatabaseOperationInProgress => ErrorResponse {
            error: ErrorDetail {
                code: "conflict",
                message: "Backup request conflicts with existing state",
            },
        },
        _ => node_jobs::internal_error(),
    }
}

// The executable subset is deliberately explicit. Legacy schedules remain readable.
fn next_schedule_time(expr: &str, timezone: &str, after: DateTime<Utc>) -> Option<DateTime<Utc>> {
    if timezone != "UTC" {
        return None;
    }
    let fields: Vec<&str> = expr.split_whitespace().collect();
    if fields.len() != 5 || fields[2..] != ["*", "*", "*"] {
        return None;
    }
    let minute = if fields[0] == "*" {
        (0, 1, true)
    } else if let Some(step) = fields[0].strip_prefix("*/") {
        let step = step.parse::<u32>().ok()?;
        if !(1..=59).contains(&step) || fields[1] != "*" {
            return None;
        }
        (0, step, true)
    } else {
        let minute = fields[0].parse::<u32>().ok()?;
        if minute > 59 {
            return None;
        }
        (minute, 1, false)
    };
    let hour = if fields[1] == "*" {
        None
    } else {
        let hour = fields[1].parse::<u32>().ok()?;
        if hour > 23 || minute.2 {
            return None;
        }
        Some(hour)
    };
    let mut candidate = after.with_second(0)?.with_nanosecond(0)? + chrono::Duration::minutes(1);
    for _ in 0..=1440 {
        let matches_minute = if minute.2 {
            candidate.minute().is_multiple_of(minute.1)
        } else {
            candidate.minute() == minute.0
        };
        if matches_minute && hour.is_none_or(|h| h == candidate.hour()) {
            return Some(candidate);
        }
        candidate += chrono::Duration::minutes(1);
    }
    None
}

fn schedule_local_destination(kind: &str, path: &str) -> Result<BackupDestination, ErrorResponse> {
    let roots = [
        "/var/backups/fusionpanel",
        "/srv/fusionpanel/backups",
        "/tmp/fusionpanel-backups",
    ];
    let valid_root = roots.iter().any(|root| {
        path == *root
            || path
                .strip_prefix(*root)
                .is_some_and(|rest| rest.starts_with('/'))
    });
    if kind != "local"
        || !valid_root
        || path.contains('\0')
        || std::path::Path::new(path).components().any(|c| {
            matches!(
                c,
                std::path::Component::ParentDir | std::path::Component::CurDir
            )
        })
    {
        return Err(bad_request(
            "Scheduled backups require a supported local destination",
        ));
    }
    let destination = BackupDestination::Local {
        base_dir: path.to_string(),
    };
    destination
        .validate()
        .map_err(|_| bad_request("Invalid backup destination"))?;
    Ok(destination)
}

async fn bound_schedule_target(
    state: &AppState,
    tenant: Uuid,
    value: &serde_json::Value,
) -> Result<(BackupTarget, Uuid), ErrorResponse> {
    let input: CreateBackupTargetRequest = serde_json::from_value(value.clone())
        .map_err(|_| bad_request("Scheduled backups require a database ID"))?;
    let target = resolve_backup_target(state, tenant, input).await?;
    let BackupTarget::Database { database_id, .. } = &target else {
        return Err(bad_request(
            "Scheduled backups support node-bound databases only",
        ));
    };
    let store = state.control_store.lock().await;
    let db = store
        .get_database_for_tenant(*database_id, tenant)
        .map_err(map_store_error)?
        .ok_or_else(not_found)?;
    if db.state != DatabaseState::Ready {
        return Err(bad_request("Bound database must be ready"));
    }
    let node = store
        .database_node_binding(*database_id, tenant)
        .map_err(map_store_error)?
        .ok_or_else(|| bad_request("Database has no authorized node binding"))?;
    ensure_node_available(&store, node, tenant)?;
    Ok((target, node))
}

async fn list_backup_schedules(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::BackupCreate, None)?;
    let schedules = state
        .control_store
        .lock()
        .await
        .list_backup_schedules_for_tenant(context.tenant_id.to_uuid())
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "schedules": schedules })))
}

async fn get_backup_schedule(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::BackupCreate, None)?;
    let schedule_id = Uuid::parse_str(&id).map_err(|_| bad_request("Invalid schedule UUID"))?;
    let schedule = state
        .control_store
        .lock()
        .await
        .get_backup_schedule_for_tenant(schedule_id, context.tenant_id.to_uuid())
        .map_err(|_| node_jobs::internal_error())?
        .ok_or_else(not_found)?;
    Ok(Json(json!({ "schedule": schedule })))
}

async fn create_backup_schedule(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<CreateBackupScheduleRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::BackupCreate, None)?;
    if body.name.trim().is_empty() || body.name.len() > 80 {
        return Err(bad_request("Schedule name must be 1..80 characters"));
    }
    let now = Utc::now();
    let next = next_schedule_time(&body.cron_expr, &body.timezone, now).ok_or_else(|| {
        bad_request("Unsupported schedule: use UTC with a daily, hourly, or minute interval")
    })?;
    if body.retention_count == 0 || body.retention_count > 90 {
        return Err(bad_request("retention_count must be between 1 and 90"));
    }
    if body.overlap_policy != BackupOverlapPolicy::Skip {
        return Err(bad_request(
            "Only skip overlap is supported for node-bound schedules",
        ));
    }
    let (kind, summary) = summarize_destination(&body.destination);
    schedule_local_destination(kind, &summary)?;
    let tenant = context.tenant_id.to_uuid();
    let (_, node) = bound_schedule_target(&state, tenant, &body.target).await?;
    let schedule = state
        .control_store
        .lock()
        .await
        .create_bound_backup_schedule(
            NewBackupScheduleSpec {
                schedule_id: Uuid::new_v4(),
                tenant_id: tenant,
                name: body.name.trim().to_string(),
                cron_expr: body.cron_expr.trim().to_string(),
                timezone: body.timezone,
                target: body.target,
                destination_kind: kind.to_string(),
                destination_summary: summary,
                retention_count: body.retention_count,
                overlap_policy: body.overlap_policy,
                next_run_at: Some(next.to_rfc3339()),
            },
            &now.to_rfc3339(),
            Some(node),
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "schedule": schedule }))))
}

async fn delete_backup_schedule(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<StatusCode, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::BackupCreate, None)?;
    let schedule_id = Uuid::parse_str(&id).map_err(|_| bad_request("Invalid schedule UUID"))?;
    let deleted = state
        .control_store
        .lock()
        .await
        .delete_backup_schedule_for_tenant(schedule_id, context.tenant_id.to_uuid())
        .map_err(map_store_error)?;
    if deleted {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(not_found())
    }
}

async fn trigger_backup_schedule(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Option<Json<TriggerScheduleRequest>>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::BackupCreate, None)?;
    let schedule_id = Uuid::parse_str(&id).map_err(|_| bad_request("Invalid schedule UUID"))?;
    let schedule = state
        .control_store
        .lock()
        .await
        .get_backup_schedule_for_tenant(schedule_id, context.tenant_id.to_uuid())
        .map_err(map_store_error)?
        .ok_or_else(not_found)?;
    let slot = body
        .and_then(|b| b.0.slot_key)
        .unwrap_or_else(|| Utc::now().format("%Y-%m-%dT%H:%MZ").to_string());
    if slot.is_empty()
        || slot.len() > 128
        || !slot
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b':' | b'.' | b'_' | b'+'))
    {
        return Err(bad_request("Invalid schedule slot key"));
    }
    let res = execute_bound_schedule(&state, &schedule, &format!("manual:{slot}"), None).await?;
    let status = if res.duplicate_slot || res.skipped_overlap {
        StatusCode::OK
    } else {
        StatusCode::ACCEPTED
    };
    Ok((
        status,
        Json(json!({
            "schedule": res.schedule, "run": res.run, "duplicate_slot": res.duplicate_slot,
            "skipped_overlap": res.skipped_overlap,
        })),
    ))
}

async fn execute_bound_schedule(
    state: &AppState,
    schedule: &BackupScheduleRecord,
    slot: &str,
    next: Option<&str>,
) -> Result<TriggerScheduleSlotResult, ErrorResponse> {
    let expected_node = schedule
        .bound_node_id
        .ok_or_else(|| bad_request("Legacy schedule has no executable node binding"))?;
    let destination =
        schedule_local_destination(&schedule.destination_kind, &schedule.destination_summary)?;
    let (target, node) = bound_schedule_target(state, schedule.tenant_id, &schedule.target).await?;
    if node != expected_node {
        return Err(bad_request("Database node binding changed"));
    }
    let now = Utc::now().to_rfc3339();
    let mut result = state
        .control_store
        .lock()
        .await
        .reserve_bound_backup_slot(schedule.id, schedule.tenant_id, slot, &now)
        .map_err(map_store_error)?;
    if result.skipped_overlap || result.run.status != BackupScheduleRunStatus::Running {
        return Ok(result);
    }
    if result.run.job_id.is_some() {
        return Ok(result);
    }
    let key = format!("schedule:{}:{}", schedule.tenant_id, result.run.run_id);
    let backup_id = Uuid::new_v4();
    let archive_key = format!("tenant-{}/backup-{backup_id}.tar.gz", schedule.tenant_id);
    let target_json = serde_json::to_value(&target).map_err(|_| node_jobs::internal_error())?;
    let fingerprint = format!(
        "{key}:{target_json}:{}:{node}",
        schedule.destination_summary
    );
    let reservation = state
        .control_store
        .lock()
        .await
        .reserve_backup_create(
            schedule.tenant_id,
            backup_id,
            &archive_key,
            target_json,
            "local",
            &schedule.destination_summary,
            &key,
            &fingerprint,
            &now,
        )
        .map_err(map_store_error)?;
    state
        .control_store
        .lock()
        .await
        .bind_backup_node(reservation.backup.id, schedule.tenant_id, node)
        .map_err(map_store_error)?;
    let request = Request {
        version: 1,
        request_id: reservation.request_id,
        operation: Operation::BackupCreate(BackupCreatePayload {
            backup_id: reservation.backup.id,
            tenant_id: schedule.tenant_id,
            archive_key: reservation.backup.archive_key,
            target,
            destination,
        }),
    };
    let job = enqueue_backup_job(
        state,
        &key,
        &request,
        reservation.existing_job_id,
        Some(node),
    )
    .await?;
    let job_id = Uuid::parse_str(&job.id).map_err(|_| node_jobs::internal_error())?;
    state
        .control_store
        .lock()
        .await
        .attach_bound_backup_slot(
            result.run.run_id,
            schedule.tenant_id,
            reservation.backup.id,
            job_id,
            next,
            &now,
        )
        .map_err(map_store_error)?;
    // A fast worker may finish between enqueue and attachment.
    if matches!(
        job.state,
        JobState::Succeeded | JobState::Failed | JobState::Cancelled
    ) {
        record_completion(state, &job).await?;
    } else {
        let latest = state
            .jobs_store
            .lock()
            .await
            .get(&job.id)
            .map_err(node_jobs::map_job_error)?;
        if matches!(
            latest.state,
            JobState::Succeeded | JobState::Failed | JobState::Cancelled
        ) {
            record_completion(state, &latest).await?;
        }
    }
    result.schedule = state
        .control_store
        .lock()
        .await
        .get_backup_schedule_for_tenant(schedule.id, schedule.tenant_id)
        .map_err(map_store_error)?
        .ok_or_else(not_found)?;
    result.run = state
        .control_store
        .lock()
        .await
        .list_backup_schedule_runs(schedule.id, schedule.tenant_id)
        .map_err(map_store_error)?
        .into_iter()
        .find(|r| r.run_id == result.run.run_id)
        .ok_or_else(node_jobs::internal_error)?;
    Ok(result)
}

/// Run only explicitly bound schedules. Missed intervals are coalesced into one run.
pub(super) fn spawn_backup_scheduler(state: AppState) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(30));
        loop {
            interval.tick().await;
            // Recover reservations interrupted before job attachment, then reconcile
            // jobs whose completion was persisted before the API restarted.
            let pending = state
                .control_store
                .lock()
                .await
                .pending_bound_backup_slots();
            if let Ok(pending) = pending {
                for (schedule, slot) in pending {
                    let _ = execute_bound_schedule(&state, &schedule, &slot, None).await;
                }
            }
            let active = state.control_store.lock().await.active_bound_backup_jobs();
            if let Ok(active) = active {
                for id in active {
                    let job = state.jobs_store.lock().await.get(&id.to_string());
                    if let Ok(job) = job {
                        let _ = record_completion(&state, &job).await;
                    }
                }
            }
            let now = Utc::now();
            let schedules = match state
                .control_store
                .lock()
                .await
                .due_bound_backup_schedules(&now.to_rfc3339())
            {
                Ok(schedules) => schedules,
                Err(_) => continue,
            };
            for schedule in schedules {
                let Some(due) = schedule.next_run_at.as_deref() else {
                    continue;
                };
                let Some(next) = next_schedule_time(&schedule.cron_expr, &schedule.timezone, now)
                else {
                    continue;
                };
                let next = next.to_rfc3339();
                let slot = format!("auto:{due}");
                match execute_bound_schedule(&state, &schedule, &slot, Some(&next)).await {
                    Ok(result)
                        if result.skipped_overlap
                            || result.run.status != BackupScheduleRunStatus::Running =>
                    {
                        let _ = state
                            .control_store
                            .lock()
                            .await
                            .advance_bound_backup_schedule(
                                schedule.id,
                                schedule.tenant_id,
                                due,
                                &next,
                            );
                    }
                    Ok(result) if result.duplicate_slot && result.run.job_id.is_some() => {
                        let _ = state
                            .control_store
                            .lock()
                            .await
                            .advance_bound_backup_schedule(
                                schedule.id,
                                schedule.tenant_id,
                                due,
                                &next,
                            );
                    }
                    _ => {}
                }
            }
        }
    });
}

async fn cancel_backup_schedule(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::BackupCreate, None)?;
    let schedule_id = Uuid::parse_str(&id).map_err(|_| bad_request("Invalid schedule UUID"))?;
    let existing = state
        .control_store
        .lock()
        .await
        .get_backup_schedule_for_tenant(schedule_id, context.tenant_id.to_uuid())
        .map_err(map_store_error)?
        .ok_or_else(not_found)?;
    if existing.bound_node_id.is_some() {
        return Err(bad_request(
            "Cancellation of node-bound backup jobs is not supported",
        ));
    }
    let schedule = state
        .control_store
        .lock()
        .await
        .cancel_backup_schedule_run(
            schedule_id,
            context.tenant_id.to_uuid(),
            &Utc::now().to_rfc3339(),
        )
        .map_err(|_| node_jobs::internal_error())?
        .ok_or_else(not_found)?;
    Ok(Json(json!({ "schedule": schedule })))
}

async fn list_backup_schedule_runs(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::BackupCreate, None)?;
    let schedule_id = Uuid::parse_str(&id).map_err(|_| bad_request("Invalid schedule UUID"))?;
    let runs = state
        .control_store
        .lock()
        .await
        .list_backup_schedule_runs(schedule_id, context.tenant_id.to_uuid())
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "runs": runs })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app;
    use crate::jobs_backend::ApiJobs as JobStore;
    use axum::{body::Body, http::Request as HttpRequest};
    use fusionpanel_control_store::{ControlStore, DatabaseEngine};
    use http_body_util::BodyExt;
    use identity::{Role, RoleBinding, Scope, Session, SqliteIdentityStore, TenantId, User};
    use std::sync::Arc;
    use tokio::sync::Mutex;
    use tower::ServiceExt;

    fn test_state() -> AppState {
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

    async fn create_session(state: &AppState, tenant_id: Uuid, role: Role) -> String {
        let user = User::new(
            format!("bk-test-{}", Uuid::new_v4()),
            format!("{}@example.test", Uuid::new_v4()),
            "synthetic-password-hash".to_string(),
        )
        .unwrap();
        let tid = TenantId::from(tenant_id);
        let session = Session::new(user.id(), tid, 3600, 1800).unwrap();
        let token = session.id().to_string();
        let store = state.identity_store.lock().await;
        store.create_user(&user).unwrap();
        store
            .save_role_binding(&RoleBinding {
                user_id: user.id(),
                role,
                scope: Scope::Tenant { tenant_id: tid },
            })
            .unwrap();
        store.save_session(&session).unwrap();
        token
    }

    #[test]
    fn scheduled_backup_times_and_destinations_are_bounded() {
        let now = DateTime::parse_from_rfc3339("2026-12-06T01:58:37Z")
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(
            next_schedule_time("0 2 * * *", "UTC", now)
                .unwrap()
                .to_rfc3339(),
            "2026-12-06T02:00:00+00:00"
        );
        assert_eq!(
            next_schedule_time("*/5 * * * *", "UTC", now)
                .unwrap()
                .to_rfc3339(),
            "2026-12-06T02:00:00+00:00"
        );
        assert!(next_schedule_time("0 2 * * *", "Europe/Berlin", now).is_none());
        assert!(next_schedule_time("60 * * * *", "UTC", now).is_none());
        assert!(next_schedule_time("0 2 * * 1", "UTC", now).is_none());
        assert!(schedule_local_destination("local", "/tmp/fusionpanel-backups-other").is_err());
        assert!(schedule_local_destination("local", "/tmp/fusionpanel-backups/../other").is_err());
        assert!(schedule_local_destination("s3", "/tmp/fusionpanel-backups").is_err());
        assert!(schedule_local_destination("local", "/tmp/fusionpanel-backups/test").is_ok());
    }

    #[tokio::test]
    async fn backup_routes_enforce_tenant_isolation_and_redact_s3_secrets() {
        let state = test_state();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();
        let session_a = create_session(&state, tenant_a, Role::tenant_admin()).await;
        let session_b = create_session(&state, tenant_b, Role::tenant_admin()).await;

        let db_res = state
            .control_store
            .lock()
            .await
            .reserve_database_create(
                tenant_a,
                "bk_app_db",
                DatabaseEngine::Postgresql,
                "db-k1",
                "fp-k1",
                "2026-11-17T12:00:00Z",
            )
            .unwrap();

        let router = app(state.clone());
        let create_resp = router
            .clone()
            .oneshot(
                HttpRequest::builder()
                    .method("POST")
                    .uri("/v1/backups")
                    .header("authorization", format!("Bearer {session_a}"))
                    .header("content-type", "application/json")
                    .header("idempotency-key", "bk-create-1")
                    .body(Body::from(
                        json!({
                            "target": { "kind": "database", "database_id": db_res.database.id },
                            "destination": {
                                "kind": "s3",
                                "endpoint": "http://127.0.0.1:9000",
                                "bucket": "backups",
                                "region": "us-east-1",
                                "access_key": "minioadmin",
                                "secret_key": "super-secret-s3-key",
                                "prefix": "sprint6"
                            }
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(create_resp.status(), StatusCode::ACCEPTED);
        let create_json: serde_json::Value =
            serde_json::from_slice(&create_resp.into_body().collect().await.unwrap().to_bytes())
                .unwrap();
        assert_eq!(
            create_json["job"]["payload"]["payload"]["destination"]["secret_key"],
            "[REDACTED]"
        );

        let backup_id = create_json["backup"]["id"].as_str().unwrap().to_string();
        let cross_tenant = router
            .clone()
            .oneshot(
                HttpRequest::builder()
                    .method("GET")
                    .uri(format!("/v1/backups/{backup_id}"))
                    .header("authorization", format!("Bearer {session_b}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(cross_tenant.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn backup_schedules_enforce_validation_overlap_and_tenant_scope() {
        let state = test_state();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();
        let database_id = {
            use fusionpanel_control_store::DatabaseOperation;
            let mut store = state.control_store.lock().await;
            let node = store
                .register_node(Uuid::new_v4(), "schedule-node", "hash", "now")
                .unwrap();
            assert!(store.assign_unowned_node_tenant(node, tenant_a).unwrap());
            assert!(store.set_node_eligibility(node, true, None).unwrap());
            let db = store
                .reserve_database_create(
                    tenant_a,
                    "app",
                    DatabaseEngine::Postgresql,
                    "schedule-db",
                    "schedule-db",
                    "now",
                )
                .unwrap();
            store
                .complete_database_operation(
                    DatabaseOperation::Apply,
                    db.database.id,
                    db.request_id,
                    true,
                    None,
                    "now",
                )
                .unwrap();
            store
                .bind_database_node(db.database.id, tenant_a, node)
                .unwrap();
            db.database.id
        };
        let session_a = create_session(&state, tenant_a, Role::tenant_admin()).await;
        let session_b = create_session(&state, tenant_b, Role::tenant_admin()).await;
        let router = app(state.clone());

        // Invalid retention_count = 0 must be rejected
        let bad_sched = router
            .clone()
            .oneshot(
                HttpRequest::builder()
                    .method("POST")
                    .uri("/v1/backups/schedules")
                    .header("authorization", format!("Bearer {session_a}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "name": "bad-sched",
                            "cron_expr": "0 2 * * *",
                            "timezone": "UTC",
                            "target": { "kind": "database", "database_name": "appdb" },
                            "destination": { "kind": "local", "base_dir": "/var/backups/fp" },
                            "retention_count": 0
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_sched.status(), StatusCode::BAD_REQUEST);

        // Valid schedule creation
        let create_resp = router
            .clone()
            .oneshot(
                HttpRequest::builder()
                    .method("POST")
                    .uri("/v1/backups/schedules")
                    .header("authorization", format!("Bearer {session_a}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "name": "nightly-pg",
                            "cron_expr": "0 2 * * *",
                            "timezone": "UTC",
                            "target": { "kind": "database", "database_id": database_id },
                            "destination": { "kind": "local", "base_dir": "/var/backups/fusionpanel" },
                            "retention_count": 3,
                            "overlap_policy": "skip"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(create_resp.status(), StatusCode::CREATED);
        let sched_json: serde_json::Value =
            serde_json::from_slice(&create_resp.into_body().collect().await.unwrap().to_bytes())
                .unwrap();
        let sched_id = sched_json["schedule"]["id"].as_str().unwrap().to_string();

        // Tenant B cannot trigger or view Tenant A's schedule
        let foreign_trig = router
            .clone()
            .oneshot(
                HttpRequest::builder()
                    .method("POST")
                    .uri(format!("/v1/backups/schedules/{sched_id}/trigger"))
                    .header("authorization", format!("Bearer {session_b}"))
                    .header("content-type", "application/json")
                    .body(Body::from("{}"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(foreign_trig.status(), StatusCode::NOT_FOUND);

        // Trigger slot 1 -> running, then slot 2 while running -> skipped
        let trig_1 = router
            .clone()
            .oneshot(
                HttpRequest::builder()
                    .method("POST")
                    .uri(format!("/v1/backups/schedules/{sched_id}/trigger"))
                    .header("authorization", format!("Bearer {session_a}"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"slot_key":"2026-12-06T02:00Z"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(trig_1.status(), StatusCode::ACCEPTED);

        let trig_2 = router
            .clone()
            .oneshot(
                HttpRequest::builder()
                    .method("POST")
                    .uri(format!("/v1/backups/schedules/{sched_id}/trigger"))
                    .header("authorization", format!("Bearer {session_a}"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"slot_key":"2026-12-06T02:05Z"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(trig_2.status(), StatusCode::OK);
        let trig_2_json: serde_json::Value =
            serde_json::from_slice(&trig_2.into_body().collect().await.unwrap().to_bytes())
                .unwrap();
        assert_eq!(trig_2_json["skipped_overlap"], true);

        // Cancellation cannot stop an already submitted agent operation.
        let cancel_resp = router
            .oneshot(
                HttpRequest::builder()
                    .method("POST")
                    .uri(format!("/v1/backups/schedules/{sched_id}/cancel"))
                    .header("authorization", format!("Bearer {session_a}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(cancel_resp.status(), StatusCode::BAD_REQUEST);
    }
}

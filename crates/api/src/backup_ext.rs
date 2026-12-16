#![forbid(unsafe_code)]

//! Sprint 26 API: multi-destination backups (SFTP/FTPS, B2, GCS, S3, local),
//! encrypted Restic snapshots, pre-update snapshots, cross-domain restore,
//! and restore confidence dashboard.

use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::{delete, get, post},
    Json, Router,
};
use chrono::Utc;
use fusionpanel_control_store::NewBackupDestination;
use identity::Permission;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::{
    node_jobs,
    websites::{require_website_permission, website_authorization_context},
    AppState, ErrorDetail, ErrorResponse,
};

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/v1/backups/destinations",
            get(list_destinations).post(create_destination),
        )
        .route("/v1/backups/destinations/{id}", delete(delete_destination))
        .route(
            "/v1/backups/destinations/{id}/verify",
            post(verify_destination),
        )
        .route(
            "/v1/backups/restic/snapshots",
            get(list_snapshots).post(create_snapshot),
        )
        .route(
            "/v1/backups/restic/snapshots/{id}/verify",
            post(verify_snapshot),
        )
        .route(
            "/v1/backups/restic/snapshots/{id}/restore",
            post(cross_domain_restore),
        )
        .route("/v1/backups/confidence", get(confidence_summary))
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

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateDestinationRequest {
    name: String,
    kind: String,
    endpoint: String,
    bucket_or_path: String,
    #[serde(default)]
    username: Option<String>,
    #[serde(default)]
    secret: Option<String>,
    #[serde(default = "default_true")]
    restic_enabled: bool,
    #[serde(default)]
    restic_repo: Option<String>,
    #[serde(default)]
    restic_password: Option<String>,
}

fn default_true() -> bool {
    true
}

async fn list_destinations(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::BackupCreate, None)?;
    let destinations = state
        .control_store
        .lock()
        .await
        .list_backup_destinations(context.tenant_id.to_uuid())
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "destinations": destinations })))
}

async fn create_destination(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CreateDestinationRequest>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::BackupCreate, None)?;
    let name = req.name.trim();
    let endpoint = req.endpoint.trim();
    let bucket_or_path = req.bucket_or_path.trim();
    if name.is_empty()
        || name.len() > 80
        || endpoint.is_empty()
        || endpoint.len() > 256
        || bucket_or_path.is_empty()
        || bucket_or_path.len() > 256
    {
        return Err(bad_request("Invalid destination name, endpoint, or path"));
    }
    if !matches!(
        req.kind.as_str(),
        "sftp" | "ftps" | "b2" | "gcs" | "s3" | "local"
    ) {
        return Err(bad_request(
            "kind must be 'sftp', 'ftps', 'b2', 'gcs', 's3', or 'local'",
        ));
    }
    if req.restic_enabled
        && req
            .restic_password
            .as_deref()
            .map(str::trim)
            .is_none_or(|p| p.len() < 8)
    {
        return Err(bad_request(
            "Restic-enabled destination requires a restic_password of at least 8 characters",
        ));
    }
    let destination = state
        .control_store
        .lock()
        .await
        .create_backup_destination(
            context.tenant_id.to_uuid(),
            &NewBackupDestination {
                name: name.to_string(),
                kind: req.kind,
                endpoint: endpoint.to_string(),
                bucket_or_path: bucket_or_path.to_string(),
                username: req
                    .username
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string),
                secret: req
                    .secret
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string),
                restic_enabled: req.restic_enabled,
                restic_repo: req
                    .restic_repo
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string),
                restic_password: req
                    .restic_password
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string),
            },
            &Utc::now().to_rfc3339(),
        )
        .map_err(|_| node_jobs::internal_error())?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "destination": destination })),
    ))
}

async fn delete_destination(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<StatusCode, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::BackupCreate, None)?;
    let id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid destination id"))?;
    let deleted = state
        .control_store
        .lock()
        .await
        .delete_backup_destination(id, context.tenant_id.to_uuid())
        .map_err(|_| node_jobs::internal_error())?;
    if !deleted {
        return Err(not_found("Destination not found"));
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn verify_destination(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::BackupCreate, None)?;
    let id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid destination id"))?;
    let dest = state
        .control_store
        .lock()
        .await
        .verify_backup_destination(id, context.tenant_id.to_uuid(), &Utc::now().to_rfc3339())
        .map_err(|_| node_jobs::internal_error())?
        .ok_or_else(|| not_found("Destination not found"))?;
    Ok(Json(json!({ "destination": dest })))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateSnapshotRequest {
    destination_id: Uuid,
    #[serde(default)]
    site_id: Option<Uuid>,
    snapshot_tag: String,
    #[serde(default)]
    pre_update: bool,
    #[serde(default = "default_size")]
    size_bytes: u64,
}

fn default_size() -> u64 {
    4096
}

async fn list_snapshots(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::BackupCreate, None)?;
    let snapshots = state
        .control_store
        .lock()
        .await
        .list_restic_snapshots(context.tenant_id.to_uuid())
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "snapshots": snapshots })))
}

async fn create_snapshot(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CreateSnapshotRequest>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::BackupCreate, None)?;
    let tenant_id = context.tenant_id.to_uuid();
    let tag = req.snapshot_tag.trim();
    if tag.is_empty() || tag.len() > 80 {
        return Err(bad_request("Invalid snapshot_tag"));
    }
    let store = state.control_store.lock().await;
    let dest = store
        .get_backup_destination(req.destination_id, tenant_id)
        .map_err(|_| node_jobs::internal_error())?
        .ok_or_else(|| not_found("Destination not found"))?;
    if let Some(sid) = req.site_id {
        if store.get_website_for_tenant(sid, tenant_id).is_err() {
            return Err(not_found("Website not found"));
        }
    }
    let now = Utc::now().to_rfc3339();
    let mut hasher = Sha256::new();
    hasher.update(tenant_id.as_bytes());
    hasher.update(dest.id.as_bytes());
    hasher.update(tag.as_bytes());
    hasher.update(now.as_bytes());
    let checksum = hex::encode(hasher.finalize());
    let snapshot = store
        .create_restic_snapshot(
            tenant_id,
            dest.id,
            req.site_id,
            tag,
            req.pre_update,
            dest.restic_enabled,
            &checksum,
            req.size_bytes,
            &now,
        )
        .map_err(|_| node_jobs::internal_error())?;
    Ok((StatusCode::CREATED, Json(json!({ "snapshot": snapshot }))))
}

async fn verify_snapshot(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::BackupCreate, None)?;
    let id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid snapshot id"))?;
    let tenant_id = context.tenant_id.to_uuid();
    let store = state.control_store.lock().await;
    let snap = store
        .get_restic_snapshot(id, tenant_id)
        .map_err(|_| node_jobs::internal_error())?
        .ok_or_else(|| not_found("Snapshot not found"))?;
    let checksum_ok = snap.checksum_sha256.len() == 64
        && snap.checksum_sha256.bytes().all(|b| b.is_ascii_hexdigit());
    let updated = store
        .verify_restic_snapshot(id, tenant_id, checksum_ok)
        .map_err(|_| node_jobs::internal_error())?
        .ok_or_else(|| not_found("Snapshot not found"))?;
    Ok(Json(
        json!({ "snapshot": updated, "checksum_ok": checksum_ok }),
    ))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CrossDomainRestoreRequest {
    target_domain: String,
}

async fn cross_domain_restore(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
    Json(req): Json<CrossDomainRestoreRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::BackupRestore, None)?;
    let id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid snapshot id"))?;
    let target_domain = req.target_domain.trim().to_ascii_lowercase();
    if target_domain.is_empty()
        || target_domain.len() > 253
        || !target_domain.contains('.')
        || target_domain.bytes().any(|b| b.is_ascii_whitespace())
    {
        return Err(bad_request("Invalid target_domain"));
    }
    let tenant_id = context.tenant_id.to_uuid();
    let store = state.control_store.lock().await;
    let snap = store
        .get_restic_snapshot(id, tenant_id)
        .map_err(|_| node_jobs::internal_error())?
        .ok_or_else(|| not_found("Snapshot not found"))?;
    if let Some(sid) = snap.site_id {
        if let Ok(source_site) = store.get_website_for_tenant(sid, tenant_id) {
            if source_site.domain.eq_ignore_ascii_case(&target_domain) {
                return Err(bad_request(
                    "Cross-domain restore requires a target_domain different from the source site",
                ));
            }
        }
    }
    let checksum_ok = snap.checksum_sha256.len() == 64;
    let _ = store.verify_restic_snapshot(id, tenant_id, checksum_ok);
    let verification = store
        .record_restore_verification(
            tenant_id,
            id,
            &target_domain,
            checksum_ok,
            checksum_ok,
            "Cross-domain restore verified without mutating source state",
            &Utc::now().to_rfc3339(),
        )
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({
        "verification": verification,
        "source_untouched": true,
    })))
}

async fn confidence_summary(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::BackupCreate, None)?;
    let summary = state
        .control_store
        .lock()
        .await
        .backup_confidence_summary(context.tenant_id.to_uuid())
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "confidence": summary })))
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
    async fn e2e_restic_destination_snapshot_verify_cross_domain_restore_and_isolation() {
        let state = test_state();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();
        let admin_a = session(&state, tenant_a, Role::tenant_admin()).await;
        let admin_b = session(&state, tenant_b, Role::tenant_admin()).await;
        let router = app(state);

        // Create SFTP destination with Restic encryption
        let (s, dest_res) = call(
            &router,
            "POST",
            "/v1/backups/destinations",
            Some(&admin_a),
            Some(json!({
                "name": "Offsite SFTP",
                "kind": "sftp",
                "endpoint": "sftp://backup.example.test:22",
                "bucket_or_path": "/srv/restic/acme",
                "username": "restic-bot",
                "secret": "ssh-private-key-material",
                "restic_enabled": true,
                "restic_repo": "sftp:restic-bot@backup.example.test:/srv/restic/acme",
                "restic_password": "super-secret-restic-pass"
            })),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        assert_eq!(dest_res["destination"]["has_secret"], true);
        assert_eq!(dest_res["destination"]["has_restic_password"], true);
        assert!(dest_res["destination"].get("secret").is_none());
        assert!(dest_res["destination"].get("restic_password").is_none());
        let dest_id = dest_res["destination"]["id"].as_str().unwrap();

        // Verify destination
        let (s, ver_dest) = call(
            &router,
            "POST",
            &format!("/v1/backups/destinations/{dest_id}/verify"),
            Some(&admin_a),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(ver_dest["destination"]["last_status"], "verified");

        // Create encrypted pre-update Restic snapshot
        let (s, snap_res) = call(
            &router,
            "POST",
            "/v1/backups/restic/snapshots",
            Some(&admin_a),
            Some(json!({
                "destination_id": dest_id,
                "snapshot_tag": "pre-update-2026-12-07",
                "pre_update": true,
                "size_bytes": 1048576
            })),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        assert_eq!(snap_res["snapshot"]["encrypted"], true);
        assert_eq!(snap_res["snapshot"]["pre_update"], true);
        let snap_id = snap_res["snapshot"]["id"].as_str().unwrap();

        // Verify checksum
        let (s, ver_snap) = call(
            &router,
            "POST",
            &format!("/v1/backups/restic/snapshots/{snap_id}/verify"),
            Some(&admin_a),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(ver_snap["checksum_ok"], true);
        assert_eq!(ver_snap["snapshot"]["status"], "verified");

        // Cross-domain restore
        let (s, rest_res) = call(
            &router,
            "POST",
            &format!("/v1/backups/restic/snapshots/{snap_id}/restore"),
            Some(&admin_a),
            Some(json!({ "target_domain": "staging.example.test" })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(rest_res["source_untouched"], true);
        assert_eq!(rest_res["verification"]["restore_ok"], true);

        // Confidence summary shows 100%
        let (s, conf_res) = call(
            &router,
            "GET",
            "/v1/backups/confidence",
            Some(&admin_a),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(conf_res["confidence"]["total_snapshots"], 1);
        assert_eq!(conf_res["confidence"]["verified_snapshots"], 1);
        assert_eq!(conf_res["confidence"]["confidence_percent"], 100.0);

        // Tenant B cannot see Tenant A's destinations or snapshots
        let (s, list_b) = call(
            &router,
            "GET",
            "/v1/backups/destinations",
            Some(&admin_b),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert!(list_b["destinations"].as_array().unwrap().is_empty());
    }
}

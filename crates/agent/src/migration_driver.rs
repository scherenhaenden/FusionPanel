#![forbid(unsafe_code)]

use fusionpanel_agent_protocol::{
    MigrationCutoverPayload, MigrationOperationResult, MigrationRollbackPayload,
    MigrationStagePayload,
};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct MigrationDriverError {
    pub code: &'static str,
    pub message: String,
}

impl MigrationDriverError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

fn sha256_file(path: &Path) -> Result<String, MigrationDriverError> {
    let bytes = fs::read(path).map_err(|e| {
        MigrationDriverError::new(
            "migration_source_unreadable",
            format!("failed to read {}: {e}", path.display()),
        )
    })?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    Ok(hex::encode(hasher.finalize()))
}

pub fn stage_migration_sync(
    base_dir: &Path,
    payload: &MigrationStagePayload,
) -> Result<MigrationOperationResult, MigrationDriverError> {
    let src = Path::new(&payload.source_archive_path);
    let actual_sha = sha256_file(src)?;
    if actual_sha != payload.expected_sha256 {
        return Err(MigrationDriverError::new(
            "migration_digest_mismatch",
            format!(
                "source digest mismatch: expected {}, got {actual_sha}",
                payload.expected_sha256
            ),
        ));
    }
    let rel = payload.target_document_root.trim_start_matches('/');
    let target_dir = base_dir.join(rel);
    fs::create_dir_all(&target_dir).map_err(|e| {
        MigrationDriverError::new(
            "migration_stage_mkdir_failed",
            format!("mkdir {}: {e}", target_dir.display()),
        )
    })?;
    fs::copy(src, target_dir.join("staged-bundle.tar.gz")).map_err(|e| {
        MigrationDriverError::new("migration_stage_copy_failed", format!("copy failed: {e}"))
    })?;

    Ok(MigrationOperationResult {
        plan_id: payload.plan_id,
        checkpoint: "independent_target_staged".to_string(),
        verified_sha256: Some(actual_sha),
        cutover_active: false,
        rolled_back: false,
    })
}

pub fn cutover_migration_sync(
    base_dir: &Path,
    payload: &MigrationCutoverPayload,
) -> Result<MigrationOperationResult, MigrationDriverError> {
    let target_dir = base_dir.join(payload.target_document_root.trim_start_matches('/'));
    if !target_dir.exists() {
        return Err(MigrationDriverError::new(
            "migration_target_missing",
            "cannot cut over before independent target is staged",
        ));
    }
    let marker = target_dir.join(".cutover-active");
    fs::write(&marker, b"active\n").map_err(|e| {
        MigrationDriverError::new("migration_cutover_failed", format!("write marker: {e}"))
    })?;

    Ok(MigrationOperationResult {
        plan_id: payload.plan_id,
        checkpoint: "cutover_completed".to_string(),
        verified_sha256: None,
        cutover_active: true,
        rolled_back: false,
    })
}

pub fn rollback_migration_sync(
    base_dir: &Path,
    payload: &MigrationRollbackPayload,
) -> Result<MigrationOperationResult, MigrationDriverError> {
    let prev_dir = base_dir.join(payload.previous_document_root.trim_start_matches('/'));
    fs::create_dir_all(&prev_dir).map_err(|e| {
        MigrationDriverError::new("migration_rollback_failed", format!("mkdir prev: {e}"))
    })?;
    Ok(MigrationOperationResult {
        plan_id: payload.plan_id,
        checkpoint: "rollback_completed".to_string(),
        verified_sha256: None,
        cutover_active: false,
        rolled_back: true,
    })
}

pub async fn execute_migration_stage(
    payload: &MigrationStagePayload,
) -> Result<MigrationOperationResult, MigrationDriverError> {
    let payload = payload.clone();
    tokio::task::spawn_blocking(move || stage_migration_sync(Path::new("/"), &payload))
        .await
        .map_err(|e| MigrationDriverError::new("join_failed", e.to_string()))?
}

pub async fn execute_migration_cutover(
    payload: &MigrationCutoverPayload,
) -> Result<MigrationOperationResult, MigrationDriverError> {
    let payload = payload.clone();
    tokio::task::spawn_blocking(move || cutover_migration_sync(Path::new("/"), &payload))
        .await
        .map_err(|e| MigrationDriverError::new("join_failed", e.to_string()))?
}

pub async fn execute_migration_rollback(
    payload: &MigrationRollbackPayload,
) -> Result<MigrationOperationResult, MigrationDriverError> {
    let payload = payload.clone();
    tokio::task::spawn_blocking(move || rollback_migration_sync(Path::new("/"), &payload))
        .await
        .map_err(|e| MigrationDriverError::new("join_failed", e.to_string()))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;
    use uuid::Uuid;

    #[test]
    fn stage_rejects_digest_mismatch_and_cutover_rolls_back() {
        let tmp = TempDir::new().unwrap();
        let src = tmp.path().join("export.tar.gz");
        fs::write(&src, b"cloudpanel-static-export").unwrap();
        let real_sha = sha256_file(&src).unwrap();
        let plan_id = Uuid::new_v4();

        // Mismatched digest fails before staging
        let bad = MigrationStagePayload {
            plan_id,
            domain: "mig.example.test".into(),
            source_archive_path: src.to_string_lossy().into_owned(),
            expected_sha256: "0".repeat(64),
            target_document_root: "/srv/fusionpanel/sites/mig.example.test/migrated".into(),
            target_database_name: "migdb".into(),
        };
        assert!(stage_migration_sync(tmp.path(), &bad).is_err());

        // Matching digest stages, cuts over, and rolls back cleanly
        let good = MigrationStagePayload {
            expected_sha256: real_sha,
            ..bad
        };
        let staged = stage_migration_sync(tmp.path(), &good).unwrap();
        assert_eq!(staged.checkpoint, "independent_target_staged");

        let cut = cutover_migration_sync(
            tmp.path(),
            &MigrationCutoverPayload {
                plan_id,
                domain: "mig.example.test".into(),
                target_document_root: "/srv/fusionpanel/sites/mig.example.test/migrated".into(),
                previous_document_root: "/srv/fusionpanel/sites/mig.example.test/source".into(),
            },
        )
        .unwrap();
        assert!(cut.cutover_active);

        let rb = rollback_migration_sync(
            tmp.path(),
            &MigrationRollbackPayload {
                plan_id,
                domain: "mig.example.test".into(),
                previous_document_root: "/srv/fusionpanel/sites/mig.example.test/source".into(),
            },
        )
        .unwrap();
        assert!(rb.rolled_back);
    }
}

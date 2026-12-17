#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewKernelLivepatchSpec {
    pub tenant_id: Uuid,
    pub node_name: String,
    pub kernel_version: String,
    pub patch_id: String,
    pub cve_ids: Vec<String>,
    pub reboot_required: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct KernelLivepatchRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub node_name: String,
    pub kernel_version: String,
    pub patch_id: String,
    pub cve_ids: Vec<String>,
    pub reboot_required: bool,
    pub status: String,
    pub applied_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StartNodeDrainSpec {
    pub tenant_id: Uuid,
    pub node_name: String,
    pub reason: String,
    pub workloads_evacuated: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NodeDrainOperation {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub node_name: String,
    pub reason: String,
    pub workloads_evacuated: u32,
    pub status: String,
    pub health_gate_passed: Option<bool>,
    pub undrained: bool,
    pub health_check_summary: Option<String>,
    pub started_at: String,
    pub completed_at: Option<String>,
}

fn row_to_livepatch(row: &Row<'_>) -> Result<KernelLivepatchRecord, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let cve_json: String = row.get(5)?;
    let reboot_int: i64 = row.get(6)?;
    let cve_ids: Vec<String> = serde_json::from_str(&cve_json).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(5, rusqlite::types::Type::Text, Box::new(e))
    })?;
    Ok(KernelLivepatchRecord {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        node_name: row.get(2)?,
        kernel_version: row.get(3)?,
        patch_id: row.get(4)?,
        cve_ids,
        reboot_required: reboot_int != 0,
        status: row.get(7)?,
        applied_at: row.get(8)?,
    })
}

fn row_to_drain(row: &Row<'_>) -> Result<NodeDrainOperation, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let health_gate_int: Option<i64> = row.get(6)?;
    let undrained_int: i64 = row.get(7)?;
    Ok(NodeDrainOperation {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        node_name: row.get(2)?,
        reason: row.get(3)?,
        workloads_evacuated: row.get(4)?,
        status: row.get(5)?,
        health_gate_passed: health_gate_int.map(|v| v != 0),
        undrained: undrained_int != 0,
        health_check_summary: row.get(8)?,
        started_at: row.get(9)?,
        completed_at: row.get(10)?,
    })
}

impl ControlStore {
    pub fn apply_kernel_livepatch(
        &self,
        spec: NewKernelLivepatchSpec,
        now: &str,
    ) -> Result<KernelLivepatchRecord, StoreError> {
        let node_name = spec.node_name.trim().to_ascii_lowercase();
        let kernel_version = spec.kernel_version.trim().to_string();
        let patch_id = spec.patch_id.trim().to_string();
        if node_name.is_empty() || kernel_version.is_empty() || patch_id.is_empty() {
            return Err(StoreError::Parse(
                "invalid kernel livepatch specification".to_string(),
            ));
        }

        let cve_ids: Vec<String> = spec
            .cve_ids
            .into_iter()
            .map(|c| c.trim().to_ascii_uppercase())
            .filter(|c| !c.is_empty())
            .collect();
        let cve_json =
            serde_json::to_string(&cve_ids).map_err(|e| StoreError::Parse(e.to_string()))?;

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO kernel_livepatches (
                id, tenant_id, node_name, kernel_version, patch_id, cve_ids_json,
                reboot_required, status, applied_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'applied', ?8)",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                node_name,
                kernel_version,
                patch_id,
                cve_json,
                if spec.reboot_required { 1 } else { 0 },
                now,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, node_name, kernel_version, patch_id, cve_ids_json,
                        reboot_required, status, applied_at
                 FROM kernel_livepatches WHERE id = ?1",
                params![id.to_string()],
                row_to_livepatch,
            )
            .map_err(StoreError::from)
    }

    pub fn list_kernel_livepatches(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<KernelLivepatchRecord>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, node_name, kernel_version, patch_id, cve_ids_json,
                    reboot_required, status, applied_at
             FROM kernel_livepatches WHERE tenant_id = ?1 ORDER BY applied_at ASC, node_name ASC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_livepatch)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn start_node_drain(
        &self,
        spec: StartNodeDrainSpec,
        now: &str,
    ) -> Result<NodeDrainOperation, StoreError> {
        let node_name = spec.node_name.trim().to_ascii_lowercase();
        let reason = spec.reason.trim().to_string();
        if node_name.is_empty() || reason.is_empty() {
            return Err(StoreError::Parse(
                "invalid node drain specification".to_string(),
            ));
        }

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO node_drain_operations (
                id, tenant_id, node_name, reason, workloads_evacuated, status,
                health_gate_passed, undrained, health_check_summary, started_at, completed_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, 'draining', NULL, 0, NULL, ?6, NULL)",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                node_name,
                reason,
                spec.workloads_evacuated,
                now,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, node_name, reason, workloads_evacuated, status,
                        health_gate_passed, undrained, health_check_summary, started_at, completed_at
                 FROM node_drain_operations WHERE id = ?1",
                params![id.to_string()],
                row_to_drain,
            )
            .map_err(StoreError::from)
    }

    pub fn complete_node_drain_with_health_gate(
        &self,
        tenant_id: Uuid,
        drain_id: Uuid,
        health_gate_passed: bool,
        health_summary: &str,
        now: &str,
    ) -> Result<NodeDrainOperation, StoreError> {
        let summary = health_summary.trim();
        if summary.is_empty() {
            return Err(StoreError::Parse(
                "health check summary cannot be empty".to_string(),
            ));
        }

        let existing = self
            .conn
            .query_row(
                "SELECT id, tenant_id, node_name, reason, workloads_evacuated, status,
                        health_gate_passed, undrained, health_check_summary, started_at, completed_at
                 FROM node_drain_operations WHERE tenant_id = ?1 AND id = ?2",
                params![tenant_id.to_string(), drain_id.to_string()],
                row_to_drain,
            )
            .optional()?
            .ok_or(StoreError::NotFound(drain_id))?;

        let (next_status, next_undrained, next_completed_at) = if health_gate_passed {
            ("completed", 1, Some(now))
        } else {
            ("blocked_unhealthy", 0, None)
        };

        self.conn.execute(
            "UPDATE node_drain_operations
             SET status = ?3,
                 health_gate_passed = ?4,
                 undrained = ?5,
                 health_check_summary = ?6,
                 completed_at = ?7
             WHERE tenant_id = ?1 AND id = ?2",
            params![
                tenant_id.to_string(),
                existing.id.to_string(),
                next_status,
                if health_gate_passed { 1 } else { 0 },
                next_undrained,
                summary,
                next_completed_at,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, node_name, reason, workloads_evacuated, status,
                        health_gate_passed, undrained, health_check_summary, started_at, completed_at
                 FROM node_drain_operations WHERE id = ?1",
                params![existing.id.to_string()],
                row_to_drain,
            )
            .map_err(StoreError::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn livepatch_tracking_records_zero_reboot_patches_per_tenant() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();

        let rec = store
            .apply_kernel_livepatch(
                NewKernelLivepatchSpec {
                    tenant_id: tenant_a,
                    node_name: "Node-EU-01".to_string(),
                    kernel_version: "6.8.0-45-generic".to_string(),
                    patch_id: "kpatch-2026-12".to_string(),
                    cve_ids: vec!["cve-2026-1042".to_string(), "CVE-2026-1099".to_string()],
                    reboot_required: false,
                },
                "2026-12-17T17:00:00Z",
            )
            .unwrap();

        assert_eq!(rec.node_name, "node-eu-01");
        assert!(!rec.reboot_required);
        assert_eq!(rec.status, "applied");
        assert_eq!(rec.cve_ids, vec!["CVE-2026-1042", "CVE-2026-1099"]);

        let list_a = store.list_kernel_livepatches(tenant_a).unwrap();
        assert_eq!(list_a.len(), 1);
        assert_eq!(list_a[0].id, rec.id);

        // Tenant isolation: Tenant B sees none of Tenant A's livepatches
        let list_b = store.list_kernel_livepatches(tenant_b).unwrap();
        assert!(list_b.is_empty());
    }

    #[test]
    fn rolling_node_drain_blocks_undrain_on_health_gate_failure_and_isolates_tenants() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();

        let drain = store
            .start_node_drain(
                StartNodeDrainSpec {
                    tenant_id: tenant_a,
                    node_name: "node-us-02".to_string(),
                    reason: "rolling-kernel-maintenance".to_string(),
                    workloads_evacuated: 14,
                },
                "2026-12-17T17:05:00Z",
            )
            .unwrap();
        assert_eq!(drain.status, "draining");
        assert_eq!(drain.workloads_evacuated, 14);
        assert!(!drain.undrained);
        assert_eq!(drain.health_gate_passed, None);

        // Tenant B cannot complete Tenant A's drain
        assert!(matches!(
            store.complete_node_drain_with_health_gate(
                tenant_b,
                drain.id,
                true,
                "all probes green",
                "2026-12-17T17:06:00Z",
            ),
            Err(StoreError::NotFound(_))
        ));

        // Health gate failure blocks undrain
        let blocked = store
            .complete_node_drain_with_health_gate(
                tenant_a,
                drain.id,
                false,
                "systemd-journald degraded; kubelet not ready",
                "2026-12-17T17:06:00Z",
            )
            .unwrap();
        assert_eq!(blocked.status, "blocked_unhealthy");
        assert_eq!(blocked.health_gate_passed, Some(false));
        assert!(!blocked.undrained);
        assert!(blocked.completed_at.is_none());

        // Subsequent passing health gate allows undrain and completion
        let completed = store
            .complete_node_drain_with_health_gate(
                tenant_a,
                drain.id,
                true,
                "all node health probes green",
                "2026-12-17T17:08:00Z",
            )
            .unwrap();
        assert_eq!(completed.status, "completed");
        assert_eq!(completed.health_gate_passed, Some(true));
        assert!(completed.undrained);
        assert_eq!(
            completed.completed_at.as_deref(),
            Some("2026-12-17T17:08:00Z")
        );
    }
}

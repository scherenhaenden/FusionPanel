#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum InterconnectFabric {
    Nvlink,
    InfinibandRdma,
    RoceV2,
}

impl InterconnectFabric {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Nvlink => "nvlink",
            Self::InfinibandRdma => "infiniband_rdma",
            Self::RoceV2 => "roce_v2",
        }
    }

    pub fn parse(value: &str) -> Result<Self, StoreError> {
        match value {
            "nvlink" => Ok(Self::Nvlink),
            "infiniband_rdma" => Ok(Self::InfinibandRdma),
            "roce_v2" => Ok(Self::RoceV2),
            other => Err(StoreError::Parse(format!(
                "unknown interconnect fabric '{other}'"
            ))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewDistributedTrainJobSpec {
    pub tenant_id: Uuid,
    pub name: String,
    pub nodes_required: u32,
    pub available_nodes: u32,
    pub gpus_per_node: u32,
    pub fabric: InterconnectFabric,
    pub nccl_topology: String,
    pub s3_checkpoint_uri: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DistributedTrainJob {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub nodes_required: u32,
    pub gpus_per_node: u32,
    pub total_gpus: u32,
    pub fabric: InterconnectFabric,
    pub nccl_topology: String,
    pub gang_scheduled: bool,
    pub s3_checkpoint_uri: Option<String>,
    pub checkpoint_step: u64,
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
}

fn validate_s3_uri(uri: &str) -> Result<String, StoreError> {
    let trimmed = uri.trim();
    if !trimmed.starts_with("s3://") || trimmed.len() <= 5 {
        return Err(StoreError::Parse(
            "checkpoint URI must be a non-empty s3:// path".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

fn row_to_job(row: &Row<'_>) -> Result<DistributedTrainJob, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let fabric_str: String = row.get(6)?;
    let gang_int: i64 = row.get(8)?;
    let step_i64: i64 = row.get(10)?;
    let fabric = InterconnectFabric::parse(&fabric_str).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(6, rusqlite::types::Type::Text, Box::new(e))
    })?;
    Ok(DistributedTrainJob {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        name: row.get(2)?,
        nodes_required: row.get(3)?,
        gpus_per_node: row.get(4)?,
        total_gpus: row.get(5)?,
        fabric,
        nccl_topology: row.get(7)?,
        gang_scheduled: gang_int != 0,
        s3_checkpoint_uri: row.get(9)?,
        checkpoint_step: u64::try_from(step_i64).unwrap_or(0),
        status: row.get(11)?,
        created_at: row.get(12)?,
        updated_at: row.get(13)?,
    })
}

impl ControlStore {
    pub fn submit_distributed_train_job(
        &self,
        spec: NewDistributedTrainJobSpec,
        now: &str,
    ) -> Result<DistributedTrainJob, StoreError> {
        let name = spec.name.trim().to_ascii_lowercase();
        let nccl_topology = spec.nccl_topology.trim().to_ascii_lowercase();
        if name.is_empty()
            || nccl_topology.is_empty()
            || spec.nodes_required == 0
            || spec.gpus_per_node == 0
            || spec.available_nodes < spec.nodes_required
        {
            return Err(StoreError::Parse(
                "invalid distributed training job or gang scheduling specification".to_string(),
            ));
        }

        let total_gpus = spec
            .nodes_required
            .checked_mul(spec.gpus_per_node)
            .ok_or_else(|| StoreError::Parse("GPU count overflow".to_string()))?;

        let s3_checkpoint_uri = match spec.s3_checkpoint_uri {
            Some(ref uri) => Some(validate_s3_uri(uri)?),
            None => None,
        };

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO distributed_train_jobs (
                id, tenant_id, name, nodes_required, gpus_per_node, total_gpus,
                fabric, nccl_topology, gang_scheduled, s3_checkpoint_uri,
                checkpoint_step, status, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 1, ?9, 0, 'scheduled', ?10, ?10)",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                name,
                spec.nodes_required,
                spec.gpus_per_node,
                total_gpus,
                spec.fabric.as_str(),
                nccl_topology,
                s3_checkpoint_uri,
                now,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, name, nodes_required, gpus_per_node, total_gpus,
                        fabric, nccl_topology, gang_scheduled, s3_checkpoint_uri,
                        checkpoint_step, status, created_at, updated_at
                 FROM distributed_train_jobs WHERE id = ?1",
                params![id.to_string()],
                row_to_job,
            )
            .map_err(StoreError::from)
    }

    pub fn record_train_checkpoint(
        &self,
        tenant_id: Uuid,
        job_id: Uuid,
        step: u64,
        s3_checkpoint_uri: &str,
        now: &str,
    ) -> Result<DistributedTrainJob, StoreError> {
        if step == 0 {
            return Err(StoreError::Parse(
                "checkpoint step must be greater than zero".to_string(),
            ));
        }
        let uri = validate_s3_uri(s3_checkpoint_uri)?;
        let step_i64 = i64::try_from(step)
            .map_err(|_| StoreError::Parse("checkpoint step out of range".to_string()))?;

        let existing = self
            .conn
            .query_row(
                "SELECT id, tenant_id, name, nodes_required, gpus_per_node, total_gpus,
                        fabric, nccl_topology, gang_scheduled, s3_checkpoint_uri,
                        checkpoint_step, status, created_at, updated_at
                 FROM distributed_train_jobs WHERE tenant_id = ?1 AND id = ?2",
                params![tenant_id.to_string(), job_id.to_string()],
                row_to_job,
            )
            .optional()?
            .ok_or(StoreError::NotFound(job_id))?;

        if step < existing.checkpoint_step {
            return Err(StoreError::Parse(
                "checkpoint step cannot regress".to_string(),
            ));
        }

        self.conn.execute(
            "UPDATE distributed_train_jobs
             SET s3_checkpoint_uri = ?3, checkpoint_step = ?4, status = 'checkpointed', updated_at = ?5
             WHERE tenant_id = ?1 AND id = ?2",
            params![
                tenant_id.to_string(),
                job_id.to_string(),
                uri,
                step_i64,
                now,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, name, nodes_required, gpus_per_node, total_gpus,
                        fabric, nccl_topology, gang_scheduled, s3_checkpoint_uri,
                        checkpoint_step, status, created_at, updated_at
                 FROM distributed_train_jobs WHERE id = ?1",
                params![job_id.to_string()],
                row_to_job,
            )
            .map_err(StoreError::from)
    }

    pub fn list_distributed_train_jobs(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<DistributedTrainJob>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, name, nodes_required, gpus_per_node, total_gpus,
                    fabric, nccl_topology, gang_scheduled, s3_checkpoint_uri,
                    checkpoint_step, status, created_at, updated_at
             FROM distributed_train_jobs WHERE tenant_id = ?1 ORDER BY name ASC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_job)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gang_scheduling_validates_all_or_nothing_node_availability() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant = Uuid::new_v4();

        // Insufficient available nodes for gang scheduling -> rejected
        let err = store
            .submit_distributed_train_job(
                NewDistributedTrainJobSpec {
                    tenant_id: tenant,
                    name: "llama3-70b-pretrain".to_string(),
                    nodes_required: 8,
                    available_nodes: 6,
                    gpus_per_node: 8,
                    fabric: InterconnectFabric::InfinibandRdma,
                    nccl_topology: "ring".to_string(),
                    s3_checkpoint_uri: None,
                },
                "2026-12-17T18:00:00Z",
            )
            .unwrap_err();
        assert!(matches!(err, StoreError::Parse(_)));

        // Zero nodes or zero GPUs -> rejected
        assert!(store
            .submit_distributed_train_job(
                NewDistributedTrainJobSpec {
                    tenant_id: tenant,
                    name: "invalid-zero-gpu".to_string(),
                    nodes_required: 2,
                    available_nodes: 2,
                    gpus_per_node: 0,
                    fabric: InterconnectFabric::Nvlink,
                    nccl_topology: "nvls".to_string(),
                    s3_checkpoint_uri: None,
                },
                "2026-12-17T18:00:00Z",
            )
            .is_err());

        // Exact node match -> gang scheduled
        let job = store
            .submit_distributed_train_job(
                NewDistributedTrainJobSpec {
                    tenant_id: tenant,
                    name: "llama3-70b-pretrain".to_string(),
                    nodes_required: 8,
                    available_nodes: 8,
                    gpus_per_node: 8,
                    fabric: InterconnectFabric::InfinibandRdma,
                    nccl_topology: "tree".to_string(),
                    s3_checkpoint_uri: None,
                },
                "2026-12-17T18:01:00Z",
            )
            .unwrap();
        assert!(job.gang_scheduled);
        assert_eq!(job.total_gpus, 64);
        assert_eq!(job.fabric, InterconnectFabric::InfinibandRdma);
        assert_eq!(job.nccl_topology, "tree");
        assert_eq!(job.status, "scheduled");
    }

    #[test]
    fn s3_checkpoint_uri_tracking_and_tenant_isolation() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();

        let job = store
            .submit_distributed_train_job(
                NewDistributedTrainJobSpec {
                    tenant_id: tenant_a,
                    name: "roce-finetune".to_string(),
                    nodes_required: 4,
                    available_nodes: 4,
                    gpus_per_node: 8,
                    fabric: InterconnectFabric::RoceV2,
                    nccl_topology: "ring".to_string(),
                    s3_checkpoint_uri: Some("s3://ml-checkpoints/run-1/init".to_string()),
                },
                "2026-12-17T18:10:00Z",
            )
            .unwrap();
        assert_eq!(
            job.s3_checkpoint_uri.as_deref(),
            Some("s3://ml-checkpoints/run-1/init")
        );

        // Non-S3 URI rejected
        assert!(store
            .record_train_checkpoint(
                tenant_a,
                job.id,
                1000,
                "https://example.com/ckpt",
                "2026-12-17T18:15:00Z",
            )
            .is_err());

        // Tenant B cannot checkpoint or list Tenant A's job
        assert!(matches!(
            store.record_train_checkpoint(
                tenant_b,
                job.id,
                1000,
                "s3://ml-checkpoints/run-1/step-1000",
                "2026-12-17T18:15:00Z",
            ),
            Err(StoreError::NotFound(_))
        ));
        assert!(store
            .list_distributed_train_jobs(tenant_b)
            .unwrap()
            .is_empty());

        // Tenant A records valid S3 checkpoint
        let updated = store
            .record_train_checkpoint(
                tenant_a,
                job.id,
                2500,
                "s3://ml-checkpoints/run-1/step-2500",
                "2026-12-17T18:20:00Z",
            )
            .unwrap();
        assert_eq!(updated.checkpoint_step, 2500);
        assert_eq!(
            updated.s3_checkpoint_uri.as_deref(),
            Some("s3://ml-checkpoints/run-1/step-2500")
        );
        assert_eq!(updated.status, "checkpointed");

        let listed = store.list_distributed_train_jobs(tenant_a).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, job.id);
    }
}

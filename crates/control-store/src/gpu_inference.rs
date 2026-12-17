#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum GpuPartitionMode {
    Mig,
    Mps,
    Vgpu,
}

impl GpuPartitionMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mig => "mig",
            Self::Mps => "mps",
            Self::Vgpu => "vgpu",
        }
    }

    pub fn parse(value: &str) -> Result<Self, StoreError> {
        match value {
            "mig" => Ok(Self::Mig),
            "mps" => Ok(Self::Mps),
            "vgpu" => Ok(Self::Vgpu),
            other => Err(StoreError::Parse(format!(
                "unknown GPU partition mode '{other}'"
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum InferenceEngine {
    Vllm,
    LlamaCpp,
}

impl InferenceEngine {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Vllm => "vllm",
            Self::LlamaCpp => "llama_cpp",
        }
    }

    pub fn parse(value: &str) -> Result<Self, StoreError> {
        match value {
            "vllm" => Ok(Self::Vllm),
            "llama_cpp" => Ok(Self::LlamaCpp),
            other => Err(StoreError::Parse(format!(
                "unknown inference engine '{other}'"
            ))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewGpuSliceSpec {
    pub tenant_id: Uuid,
    pub node_id: String,
    pub gpu_model: String,
    pub partition_mode: GpuPartitionMode,
    pub mig_profile: Option<String>,
    pub vram_gb: u32,
    pub compute_units: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GpuSlice {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub node_id: String,
    pub gpu_model: String,
    pub partition_mode: GpuPartitionMode,
    pub mig_profile: Option<String>,
    pub vram_gb: u32,
    pub compute_units: u32,
    pub allocated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewInferenceEndpointSpec {
    pub tenant_id: Uuid,
    pub slice_id: Uuid,
    pub name: String,
    pub engine: InferenceEngine,
    pub model_id: String,
    pub openai_compat_path: Option<String>,
    pub max_context_tokens: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct InferenceEndpoint {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub slice_id: Uuid,
    pub name: String,
    pub engine: InferenceEngine,
    pub model_id: String,
    pub openai_compat_path: String,
    pub max_context_tokens: u32,
    pub prompt_tokens_total: u64,
    pub completion_tokens_total: u64,
    pub total_tokens: u64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct InferenceTokenUsage {
    pub id: Uuid,
    pub endpoint_id: Uuid,
    pub tenant_id: Uuid,
    pub request_id: String,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub total_tokens: u64,
    pub latency_ms: u32,
    pub recorded_at: String,
}

fn parse_uuid(col: usize, s: String) -> Result<Uuid, rusqlite::Error> {
    Uuid::parse_str(&s).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(col, rusqlite::types::Type::Text, Box::new(e))
    })
}

fn row_to_slice(row: &Row<'_>) -> Result<GpuSlice, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let mode_str: String = row.get(4)?;
    let partition_mode = GpuPartitionMode::parse(&mode_str).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(4, rusqlite::types::Type::Text, Box::new(e))
    })?;
    Ok(GpuSlice {
        id: parse_uuid(0, id_str)?,
        tenant_id: parse_uuid(1, tenant_str)?,
        node_id: row.get(2)?,
        gpu_model: row.get(3)?,
        partition_mode,
        mig_profile: row.get(5)?,
        vram_gb: row.get(6)?,
        compute_units: row.get(7)?,
        allocated_at: row.get(8)?,
    })
}

fn row_to_endpoint(row: &Row<'_>) -> Result<InferenceEndpoint, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let slice_str: String = row.get(2)?;
    let engine_str: String = row.get(4)?;
    let engine = InferenceEngine::parse(&engine_str).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(4, rusqlite::types::Type::Text, Box::new(e))
    })?;
    Ok(InferenceEndpoint {
        id: parse_uuid(0, id_str)?,
        tenant_id: parse_uuid(1, tenant_str)?,
        slice_id: parse_uuid(2, slice_str)?,
        name: row.get(3)?,
        engine,
        model_id: row.get(5)?,
        openai_compat_path: row.get(6)?,
        max_context_tokens: row.get(7)?,
        prompt_tokens_total: row.get(8)?,
        completion_tokens_total: row.get(9)?,
        total_tokens: row.get(10)?,
        created_at: row.get(11)?,
        updated_at: row.get(12)?,
    })
}

fn row_to_usage(row: &Row<'_>) -> Result<InferenceTokenUsage, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let endpoint_str: String = row.get(1)?;
    let tenant_str: String = row.get(2)?;
    Ok(InferenceTokenUsage {
        id: parse_uuid(0, id_str)?,
        endpoint_id: parse_uuid(1, endpoint_str)?,
        tenant_id: parse_uuid(2, tenant_str)?,
        request_id: row.get(3)?,
        prompt_tokens: row.get(4)?,
        completion_tokens: row.get(5)?,
        total_tokens: row.get(6)?,
        latency_ms: row.get(7)?,
        recorded_at: row.get(8)?,
    })
}

impl ControlStore {
    pub fn allocate_gpu_slice(
        &self,
        spec: NewGpuSliceSpec,
        now: &str,
    ) -> Result<GpuSlice, StoreError> {
        let node_id = spec.node_id.trim();
        let gpu_model = spec.gpu_model.trim();
        let mig_profile = spec
            .mig_profile
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);

        if node_id.is_empty()
            || gpu_model.is_empty()
            || spec.vram_gb == 0
            || spec.compute_units == 0
            || (spec.partition_mode == GpuPartitionMode::Mig && mig_profile.is_none())
        {
            return Err(StoreError::Parse(
                "invalid GPU slice specification".to_string(),
            ));
        }

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO gpu_slices (
                id, tenant_id, node_id, gpu_model, partition_mode, mig_profile,
                vram_gb, compute_units, allocated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                node_id,
                gpu_model,
                spec.partition_mode.as_str(),
                mig_profile,
                spec.vram_gb,
                spec.compute_units,
                now,
            ],
        )?;
        self.conn
            .query_row(
                "SELECT id, tenant_id, node_id, gpu_model, partition_mode, mig_profile,
                        vram_gb, compute_units, allocated_at
                 FROM gpu_slices WHERE id = ?1",
                params![id.to_string()],
                row_to_slice,
            )
            .map_err(StoreError::from)
    }

    pub fn list_gpu_slices(&self, tenant_id: Uuid) -> Result<Vec<GpuSlice>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, node_id, gpu_model, partition_mode, mig_profile,
                    vram_gb, compute_units, allocated_at
             FROM gpu_slices WHERE tenant_id = ?1 ORDER BY allocated_at ASC, id ASC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_slice)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn deploy_inference_endpoint(
        &self,
        spec: NewInferenceEndpointSpec,
        now: &str,
    ) -> Result<InferenceEndpoint, StoreError> {
        let name = spec.name.trim().to_ascii_lowercase();
        let model_id = spec.model_id.trim();
        if name.is_empty() || model_id.is_empty() || spec.max_context_tokens == 0 {
            return Err(StoreError::Parse(
                "invalid inference endpoint specification".to_string(),
            ));
        }

        let _slice = self
            .conn
            .query_row(
                "SELECT id, tenant_id, node_id, gpu_model, partition_mode, mig_profile,
                        vram_gb, compute_units, allocated_at
                 FROM gpu_slices WHERE tenant_id = ?1 AND id = ?2",
                params![spec.tenant_id.to_string(), spec.slice_id.to_string()],
                row_to_slice,
            )
            .optional()?
            .ok_or(StoreError::NotFound(spec.slice_id))?;

        let openai_compat_path = spec
            .openai_compat_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("/v1/chat/completions")
            .to_string();

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO inference_endpoints (
                id, tenant_id, slice_id, name, engine, model_id, openai_compat_path,
                max_context_tokens, prompt_tokens_total, completion_tokens_total, total_tokens,
                created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, 0, 0, ?9, ?9)",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                spec.slice_id.to_string(),
                name,
                spec.engine.as_str(),
                model_id,
                openai_compat_path,
                spec.max_context_tokens,
                now,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, slice_id, name, engine, model_id, openai_compat_path,
                        max_context_tokens, prompt_tokens_total, completion_tokens_total,
                        total_tokens, created_at, updated_at
                 FROM inference_endpoints WHERE id = ?1",
                params![id.to_string()],
                row_to_endpoint,
            )
            .map_err(StoreError::from)
    }

    pub fn list_inference_endpoints(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<InferenceEndpoint>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, slice_id, name, engine, model_id, openai_compat_path,
                    max_context_tokens, prompt_tokens_total, completion_tokens_total,
                    total_tokens, created_at, updated_at
             FROM inference_endpoints WHERE tenant_id = ?1 ORDER BY name ASC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_endpoint)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn meter_inference_tokens(
        &self,
        tenant_id: Uuid,
        endpoint_id: Uuid,
        request_id: &str,
        prompt_tokens: u64,
        completion_tokens: u64,
        latency_ms: u32,
        now: &str,
    ) -> Result<(InferenceTokenUsage, InferenceEndpoint), StoreError> {
        let request_id = request_id.trim();
        let total_tokens = prompt_tokens
            .checked_add(completion_tokens)
            .ok_or_else(|| StoreError::Parse("token count overflow".to_string()))?;
        if request_id.is_empty() || total_tokens == 0 {
            return Err(StoreError::Parse(
                "invalid inference token metering payload".to_string(),
            ));
        }

        let endpoint = self
            .conn
            .query_row(
                "SELECT id, tenant_id, slice_id, name, engine, model_id, openai_compat_path,
                        max_context_tokens, prompt_tokens_total, completion_tokens_total,
                        total_tokens, created_at, updated_at
                 FROM inference_endpoints WHERE tenant_id = ?1 AND id = ?2",
                params![tenant_id.to_string(), endpoint_id.to_string()],
                row_to_endpoint,
            )
            .optional()?
            .ok_or(StoreError::NotFound(endpoint_id))?;

        let next_prompt = endpoint
            .prompt_tokens_total
            .checked_add(prompt_tokens)
            .ok_or_else(|| StoreError::Parse("prompt token total overflow".to_string()))?;
        let next_completion = endpoint
            .completion_tokens_total
            .checked_add(completion_tokens)
            .ok_or_else(|| StoreError::Parse("completion token total overflow".to_string()))?;
        let next_total = endpoint
            .total_tokens
            .checked_add(total_tokens)
            .ok_or_else(|| StoreError::Parse("total token overflow".to_string()))?;

        self.conn.execute(
            "UPDATE inference_endpoints
             SET prompt_tokens_total = ?3, completion_tokens_total = ?4,
                 total_tokens = ?5, updated_at = ?6
             WHERE tenant_id = ?1 AND id = ?2",
            params![
                tenant_id.to_string(),
                endpoint_id.to_string(),
                next_prompt,
                next_completion,
                next_total,
                now,
            ],
        )?;

        let usage_id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO inference_token_usage (
                id, endpoint_id, tenant_id, request_id, prompt_tokens,
                completion_tokens, total_tokens, latency_ms, recorded_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                usage_id.to_string(),
                endpoint_id.to_string(),
                tenant_id.to_string(),
                request_id,
                prompt_tokens,
                completion_tokens,
                total_tokens,
                latency_ms,
                now,
            ],
        )?;

        let usage = self.conn.query_row(
            "SELECT id, endpoint_id, tenant_id, request_id, prompt_tokens,
                    completion_tokens, total_tokens, latency_ms, recorded_at
             FROM inference_token_usage WHERE id = ?1",
            params![usage_id.to_string()],
            row_to_usage,
        )?;
        let updated_endpoint = self.conn.query_row(
            "SELECT id, tenant_id, slice_id, name, engine, model_id, openai_compat_path,
                    max_context_tokens, prompt_tokens_total, completion_tokens_total,
                    total_tokens, created_at, updated_at
             FROM inference_endpoints WHERE id = ?1",
            params![endpoint_id.to_string()],
            row_to_endpoint,
        )?;
        Ok((usage, updated_endpoint))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_slice_allocation_requires_mig_profile_for_mig_and_supports_vgpu_mps() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant = Uuid::new_v4();

        // MIG without profile is rejected
        assert!(store
            .allocate_gpu_slice(
                NewGpuSliceSpec {
                    tenant_id: tenant,
                    node_id: "gpu-node-01".to_string(),
                    gpu_model: "NVIDIA H100".to_string(),
                    partition_mode: GpuPartitionMode::Mig,
                    mig_profile: None,
                    vram_gb: 40,
                    compute_units: 42,
                },
                "2026-12-17T17:00:00Z",
            )
            .is_err());

        let mig_slice = store
            .allocate_gpu_slice(
                NewGpuSliceSpec {
                    tenant_id: tenant,
                    node_id: "gpu-node-01".to_string(),
                    gpu_model: "NVIDIA H100".to_string(),
                    partition_mode: GpuPartitionMode::Mig,
                    mig_profile: Some("3g.40gb".to_string()),
                    vram_gb: 40,
                    compute_units: 42,
                },
                "2026-12-17T17:00:01Z",
            )
            .unwrap();
        assert_eq!(mig_slice.partition_mode, GpuPartitionMode::Mig);
        assert_eq!(mig_slice.mig_profile.as_deref(), Some("3g.40gb"));

        let vgpu_slice = store
            .allocate_gpu_slice(
                NewGpuSliceSpec {
                    tenant_id: tenant,
                    node_id: "gpu-node-02".to_string(),
                    gpu_model: "NVIDIA L40S".to_string(),
                    partition_mode: GpuPartitionMode::Vgpu,
                    mig_profile: None,
                    vram_gb: 24,
                    compute_units: 16,
                },
                "2026-12-17T17:00:02Z",
            )
            .unwrap();
        assert_eq!(vgpu_slice.partition_mode, GpuPartitionMode::Vgpu);
        assert_eq!(store.list_gpu_slices(tenant).unwrap().len(), 2);
    }

    #[test]
    fn inference_token_metering_accumulates_usage_and_enforces_tenant_isolation() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();

        let slice_a = store
            .allocate_gpu_slice(
                NewGpuSliceSpec {
                    tenant_id: tenant_a,
                    node_id: "gpu-node-01".to_string(),
                    gpu_model: "NVIDIA A100".to_string(),
                    partition_mode: GpuPartitionMode::Mps,
                    mig_profile: None,
                    vram_gb: 80,
                    compute_units: 108,
                },
                "2026-12-17T17:05:00Z",
            )
            .unwrap();

        // Tenant B cannot deploy on Tenant A's GPU slice
        assert!(store
            .deploy_inference_endpoint(
                NewInferenceEndpointSpec {
                    tenant_id: tenant_b,
                    slice_id: slice_a.id,
                    name: "hijack-vllm".to_string(),
                    engine: InferenceEngine::Vllm,
                    model_id: "meta-llama/Llama-3.1-8B-Instruct".to_string(),
                    openai_compat_path: None,
                    max_context_tokens: 32768,
                },
                "2026-12-17T17:05:01Z",
            )
            .is_err());

        let endpoint = store
            .deploy_inference_endpoint(
                NewInferenceEndpointSpec {
                    tenant_id: tenant_a,
                    slice_id: slice_a.id,
                    name: "llama3-chat".to_string(),
                    engine: InferenceEngine::LlamaCpp,
                    model_id: "bartowski/Llama-3.1-8B-Instruct-GGUF".to_string(),
                    openai_compat_path: Some("/v1/chat/completions".to_string()),
                    max_context_tokens: 16384,
                },
                "2026-12-17T17:05:02Z",
            )
            .unwrap();

        let (usage1, ep1) = store
            .meter_inference_tokens(
                tenant_a,
                endpoint.id,
                "req-001",
                120,
                45,
                210,
                "2026-12-17T17:06:00Z",
            )
            .unwrap();
        assert_eq!(usage1.total_tokens, 165);
        assert_eq!(ep1.prompt_tokens_total, 120);
        assert_eq!(ep1.completion_tokens_total, 45);
        assert_eq!(ep1.total_tokens, 165);

        let (usage2, ep2) = store
            .meter_inference_tokens(
                tenant_a,
                endpoint.id,
                "req-002",
                80,
                20,
                95,
                "2026-12-17T17:06:10Z",
            )
            .unwrap();
        assert_eq!(usage2.total_tokens, 100);
        assert_eq!(ep2.prompt_tokens_total, 200);
        assert_eq!(ep2.completion_tokens_total, 65);
        assert_eq!(ep2.total_tokens, 265);

        // Tenant B cannot meter or list Tenant A's endpoint
        assert!(store
            .meter_inference_tokens(
                tenant_b,
                endpoint.id,
                "req-003",
                10,
                10,
                50,
                "2026-12-17T17:06:20Z",
            )
            .is_err());
        assert!(store.list_inference_endpoints(tenant_b).unwrap().is_empty());
        assert_eq!(store.list_inference_endpoints(tenant_a).unwrap().len(), 1);
    }
}

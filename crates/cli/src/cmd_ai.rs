//! AI/GPU, FinOps, AIOps, Carbon, Capacity Market, and Billing v2 CLI subcommands mapped to `/v1/*` routes.
#![forbid(unsafe_code)]

use crate::http::{parse_body_arg, validate_api_path, ApiCall, HttpMethod};
use clap::Subcommand;

/// AI/GPU inference, distributed training, vector store, and agent sandbox commands.
#[derive(Subcommand, Debug)]
pub enum Ai {
    /// List allocated GPU slices.
    ListGpuSlices,
    /// Allocate a new GPU slice from a JSON body (`@file` or inline JSON).
    AllocateGpuSlice {
        #[arg(long)]
        body: String,
    },
    /// List AI inference endpoints.
    ListEndpoints,
    /// Deploy an AI inference endpoint from a JSON body (`@file` or inline JSON).
    DeployEndpoint {
        #[arg(long)]
        body: String,
    },
    /// Meter inference token usage for an endpoint by ID.
    MeterEndpoint {
        id: String,
        #[arg(long)]
        body: String,
    },
    /// List distributed GPU training jobs.
    ListTrainJobs,
    /// Submit a distributed GPU training job from a JSON body (`@file` or inline JSON).
    SubmitTrainJob {
        #[arg(long)]
        body: String,
    },
    /// Record a checkpoint for a distributed training job by ID.
    CheckpointTrainJob {
        id: String,
        #[arg(long)]
        body: String,
    },
    /// List vector store collections.
    ListCollections,
    /// Create a vector store collection from a JSON body (`@file` or inline JSON).
    CreateCollection {
        #[arg(long)]
        body: String,
    },
    /// Ingest RAG chunks into a vector store collection by ID.
    IngestCollection {
        id: String,
        #[arg(long)]
        body: String,
    },
    /// List AI agent sandboxes.
    ListSandboxes,
    /// Create an AI agent sandbox from a JSON body (`@file` or inline JSON).
    CreateSandbox {
        #[arg(long)]
        body: String,
    },
    /// Execute an MCP tool inside an AI agent sandbox by ID.
    ExecuteSandboxTool {
        id: String,
        #[arg(long)]
        body: String,
    },
}

/// FinOps, AIOps, carbon-aware scheduling, capacity marketplace, and billing v2 commands.
#[derive(Subcommand, Debug)]
pub enum Finops {
    /// List recorded FinOps cost entries.
    ListCosts,
    /// Record a FinOps cost entry from a JSON body (`@file` or inline JSON).
    RecordCost {
        #[arg(long)]
        body: String,
    },
    /// Register a spot instance placement from a JSON body (`@file` or inline JSON).
    RegisterSpotPlacement {
        #[arg(long)]
        body: String,
    },
    /// List FinOps rightsizing recommendations.
    ListRightsizing,
    /// Generate a FinOps rightsizing recommendation from a JSON body (`@file` or inline JSON).
    GenerateRightsizing {
        #[arg(long)]
        body: String,
    },
    /// List AIOps detected anomalies.
    ListAnomalies,
    /// Record an AIOps anomaly from a JSON body (`@file` or inline JSON).
    RecordAnomaly {
        #[arg(long)]
        body: String,
    },
    /// Forecast capacity demand via AIOps from a JSON body (`@file` or inline JSON).
    ForecastCapacity {
        #[arg(long)]
        body: String,
    },
    /// Execute an AIOps self-healing action from a JSON body (`@file` or inline JSON).
    ExecuteSelfHeal {
        #[arg(long)]
        body: String,
    },
    /// List carbon intensity telemetry samples.
    ListCarbonTelemetry,
    /// Record carbon intensity telemetry from a JSON body (`@file` or inline JSON).
    RecordCarbonTelemetry {
        #[arg(long)]
        body: String,
    },
    /// Schedule a carbon-aware workload from a JSON body (`@file` or inline JSON).
    ScheduleCarbonWorkload {
        #[arg(long)]
        body: String,
    },
    /// List capacity marketplace listings.
    ListCapacityListings,
    /// Publish a capacity marketplace listing from a JSON body (`@file` or inline JSON).
    PublishCapacityListing {
        #[arg(long)]
        body: String,
    },
    /// Submit a bid on a capacity marketplace listing by ID.
    BidCapacity {
        id: String,
        #[arg(long)]
        body: String,
    },
    /// Create a billing v2 commitment from a JSON body (`@file` or inline JSON).
    CreateCommitment {
        #[arg(long)]
        body: String,
    },
    /// List billing v2 rated usage invoices.
    ListInvoices,
    /// Rate usage against billing v2 commitments from a JSON body (`@file` or inline JSON).
    RateUsage {
        #[arg(long)]
        body: String,
    },
}

fn validate_path_segment<'a>(value: &'a str, field_name: &str) -> Result<&'a str, String> {
    if value.is_empty() {
        return Err(format!("{field_name} cannot be empty"));
    }
    if value
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '/' | '\\' | '?' | '#'))
    {
        return Err(format!("{field_name} contains invalid characters"));
    }
    if value == "." || value == ".." {
        return Err(format!("{field_name} cannot be '.' or '..'"));
    }
    let lower = value.to_ascii_lowercase();
    if lower.contains("%2e") || lower.contains("%2f") || lower.contains("%5c") {
        return Err(format!(
            "{field_name} contains disallowed percent-encoded sequences"
        ));
    }
    Ok(value)
}

fn build_call(
    method: HttpMethod,
    path: String,
    body_arg: Option<&str>,
    tenant_id: Option<String>,
    idempotency_key: Option<String>,
) -> Result<ApiCall, String> {
    let validated_path = validate_api_path(&path)?;
    let body = body_arg.map(parse_body_arg).transpose()?;
    Ok(ApiCall {
        method,
        path: validated_path,
        body,
        idempotency_key,
        tenant_id,
    })
}

impl Ai {
    /// Convert an `Ai` subcommand into a validated [`ApiCall`].
    pub fn to_api_call(
        &self,
        tenant_id: Option<String>,
        idempotency_key: Option<String>,
    ) -> Result<ApiCall, String> {
        match self {
            Self::ListGpuSlices => build_call(
                HttpMethod::Get,
                "/v1/ai/gpu-slices".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::AllocateGpuSlice { body } => build_call(
                HttpMethod::Post,
                "/v1/ai/gpu-slices".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::ListEndpoints => build_call(
                HttpMethod::Get,
                "/v1/ai/endpoints".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::DeployEndpoint { body } => build_call(
                HttpMethod::Post,
                "/v1/ai/endpoints".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::MeterEndpoint { id, body } => {
                let id = validate_path_segment(id, "id")?;
                build_call(
                    HttpMethod::Post,
                    format!("/v1/ai/endpoints/{id}/meter"),
                    Some(body),
                    tenant_id,
                    idempotency_key,
                )
            }
            Self::ListTrainJobs => build_call(
                HttpMethod::Get,
                "/v1/ai/train-jobs".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::SubmitTrainJob { body } => build_call(
                HttpMethod::Post,
                "/v1/ai/train-jobs".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::CheckpointTrainJob { id, body } => {
                let id = validate_path_segment(id, "id")?;
                build_call(
                    HttpMethod::Post,
                    format!("/v1/ai/train-jobs/{id}/checkpoint"),
                    Some(body),
                    tenant_id,
                    idempotency_key,
                )
            }
            Self::ListCollections => build_call(
                HttpMethod::Get,
                "/v1/vector/collections".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::CreateCollection { body } => build_call(
                HttpMethod::Post,
                "/v1/vector/collections".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::IngestCollection { id, body } => {
                let id = validate_path_segment(id, "id")?;
                build_call(
                    HttpMethod::Post,
                    format!("/v1/vector/collections/{id}/ingest"),
                    Some(body),
                    tenant_id,
                    idempotency_key,
                )
            }
            Self::ListSandboxes => build_call(
                HttpMethod::Get,
                "/v1/ai/sandboxes".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::CreateSandbox { body } => build_call(
                HttpMethod::Post,
                "/v1/ai/sandboxes".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::ExecuteSandboxTool { id, body } => {
                let id = validate_path_segment(id, "id")?;
                build_call(
                    HttpMethod::Post,
                    format!("/v1/ai/sandboxes/{id}/execute-tool"),
                    Some(body),
                    tenant_id,
                    idempotency_key,
                )
            }
        }
    }
}

impl Finops {
    /// Convert a `Finops` subcommand into a validated [`ApiCall`].
    pub fn to_api_call(
        &self,
        tenant_id: Option<String>,
        idempotency_key: Option<String>,
    ) -> Result<ApiCall, String> {
        match self {
            Self::ListCosts => build_call(
                HttpMethod::Get,
                "/v1/finops/costs".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::RecordCost { body } => build_call(
                HttpMethod::Post,
                "/v1/finops/costs".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::RegisterSpotPlacement { body } => build_call(
                HttpMethod::Post,
                "/v1/finops/spot-placements".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::ListRightsizing => build_call(
                HttpMethod::Get,
                "/v1/finops/rightsizing".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::GenerateRightsizing { body } => build_call(
                HttpMethod::Post,
                "/v1/finops/rightsizing".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::ListAnomalies => build_call(
                HttpMethod::Get,
                "/v1/aiops/anomalies".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::RecordAnomaly { body } => build_call(
                HttpMethod::Post,
                "/v1/aiops/anomalies".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::ForecastCapacity { body } => build_call(
                HttpMethod::Post,
                "/v1/aiops/forecasts".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::ExecuteSelfHeal { body } => build_call(
                HttpMethod::Post,
                "/v1/aiops/self-heal".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::ListCarbonTelemetry => build_call(
                HttpMethod::Get,
                "/v1/carbon/telemetry".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::RecordCarbonTelemetry { body } => build_call(
                HttpMethod::Post,
                "/v1/carbon/telemetry".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::ScheduleCarbonWorkload { body } => build_call(
                HttpMethod::Post,
                "/v1/carbon/schedule".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::ListCapacityListings => build_call(
                HttpMethod::Get,
                "/v1/marketplace/capacity".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::PublishCapacityListing { body } => build_call(
                HttpMethod::Post,
                "/v1/marketplace/capacity".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::BidCapacity { id, body } => {
                let id = validate_path_segment(id, "id")?;
                build_call(
                    HttpMethod::Post,
                    format!("/v1/marketplace/capacity/{id}/bid"),
                    Some(body),
                    tenant_id,
                    idempotency_key,
                )
            }
            Self::CreateCommitment { body } => build_call(
                HttpMethod::Post,
                "/v1/billing-v2/commitments".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::ListInvoices => build_call(
                HttpMethod::Get,
                "/v1/billing-v2/rate".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::RateUsage { body } => build_call(
                HttpMethod::Post,
                "/v1/billing-v2/rate".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_ai_gpu_and_training_route_mapping() {
        let slices = Ai::ListGpuSlices
            .to_api_call(Some("t1".into()), Some("k1".into()))
            .unwrap();
        assert_eq!(slices.method, HttpMethod::Get);
        assert_eq!(slices.path, "/v1/ai/gpu-slices");
        assert!(slices.body.is_none());
        assert_eq!(slices.tenant_id.as_deref(), Some("t1"));
        assert_eq!(slices.idempotency_key.as_deref(), Some("k1"));

        let alloc = Ai::AllocateGpuSlice {
            body: r#"{"gpu_model":"h100"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(alloc.method, HttpMethod::Post);
        assert_eq!(alloc.path, "/v1/ai/gpu-slices");
        assert_eq!(alloc.body, Some(json!({"gpu_model": "h100"})));

        let endpoints = Ai::ListEndpoints.to_api_call(None, None).unwrap();
        assert_eq!(endpoints.method, HttpMethod::Get);
        assert_eq!(endpoints.path, "/v1/ai/endpoints");

        let deploy = Ai::DeployEndpoint {
            body: r#"{"model":"llama3"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(deploy.method, HttpMethod::Post);
        assert_eq!(deploy.path, "/v1/ai/endpoints");

        let meter = Ai::MeterEndpoint {
            id: "ep-1".to_string(),
            body: r#"{"request_id":"r1","prompt_tokens":10,"completion_tokens":5}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(meter.method, HttpMethod::Post);
        assert_eq!(meter.path, "/v1/ai/endpoints/ep-1/meter");

        let jobs = Ai::ListTrainJobs.to_api_call(None, None).unwrap();
        assert_eq!(jobs.method, HttpMethod::Get);
        assert_eq!(jobs.path, "/v1/ai/train-jobs");

        let submit = Ai::SubmitTrainJob {
            body: r#"{"nodes":4}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(submit.method, HttpMethod::Post);
        assert_eq!(submit.path, "/v1/ai/train-jobs");

        let ckpt = Ai::CheckpointTrainJob {
            id: "job-7".to_string(),
            body: r#"{"step":1000,"s3_checkpoint_uri":"s3://ckpt/1000"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(ckpt.method, HttpMethod::Post);
        assert_eq!(ckpt.path, "/v1/ai/train-jobs/job-7/checkpoint");
    }

    #[test]
    fn test_ai_vector_and_sandbox_route_mapping() {
        let cols = Ai::ListCollections.to_api_call(None, None).unwrap();
        assert_eq!(cols.method, HttpMethod::Get);
        assert_eq!(cols.path, "/v1/vector/collections");

        let create_col = Ai::CreateCollection {
            body: r#"{"name":"docs","dimensions":1536}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(create_col.method, HttpMethod::Post);
        assert_eq!(create_col.path, "/v1/vector/collections");

        let ingest = Ai::IngestCollection {
            id: "col-9".to_string(),
            body: r#"{"source_uri":"s3://docs","chunks_ingested":42,"p99_latency_ms":12}"#
                .to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(ingest.method, HttpMethod::Post);
        assert_eq!(ingest.path, "/v1/vector/collections/col-9/ingest");

        let sandboxes = Ai::ListSandboxes.to_api_call(None, None).unwrap();
        assert_eq!(sandboxes.method, HttpMethod::Get);
        assert_eq!(sandboxes.path, "/v1/ai/sandboxes");

        let create_sb = Ai::CreateSandbox {
            body: r#"{"profile":"strict"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(create_sb.method, HttpMethod::Post);
        assert_eq!(create_sb.path, "/v1/ai/sandboxes");

        let exec = Ai::ExecuteSandboxTool {
            id: "sb-3".to_string(),
            body: r#"{"tool_name":"curl","target_host":"example.com","estimated_tokens":50}"#
                .to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(exec.method, HttpMethod::Post);
        assert_eq!(exec.path, "/v1/ai/sandboxes/sb-3/execute-tool");
    }

    #[test]
    fn test_finops_and_aiops_route_mapping() {
        let costs = Finops::ListCosts.to_api_call(None, None).unwrap();
        assert_eq!(costs.method, HttpMethod::Get);
        assert_eq!(costs.path, "/v1/finops/costs");

        let record_cost = Finops::RecordCost {
            body: r#"{"amount_cents":500}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(record_cost.method, HttpMethod::Post);
        assert_eq!(record_cost.path, "/v1/finops/costs");

        let spot = Finops::RegisterSpotPlacement {
            body: r#"{"region":"us-east"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(spot.method, HttpMethod::Post);
        assert_eq!(spot.path, "/v1/finops/spot-placements");

        let rs_list = Finops::ListRightsizing.to_api_call(None, None).unwrap();
        assert_eq!(rs_list.method, HttpMethod::Get);
        assert_eq!(rs_list.path, "/v1/finops/rightsizing");

        let rs_gen = Finops::GenerateRightsizing {
            body: r#"{"cpu_utilization_pct":15,"memory_utilization_pct":20,"current_monthly_cents":10000}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(rs_gen.method, HttpMethod::Post);
        assert_eq!(rs_gen.path, "/v1/finops/rightsizing");

        let anomalies = Finops::ListAnomalies.to_api_call(None, None).unwrap();
        assert_eq!(anomalies.method, HttpMethod::Get);
        assert_eq!(anomalies.path, "/v1/aiops/anomalies");

        let rec_anom = Finops::RecordAnomaly {
            body: r#"{"severity":"high"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(rec_anom.method, HttpMethod::Post);
        assert_eq!(rec_anom.path, "/v1/aiops/anomalies");

        let forecast = Finops::ForecastCapacity {
            body: r#"{"horizon_days":30}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(forecast.method, HttpMethod::Post);
        assert_eq!(forecast.path, "/v1/aiops/forecasts");

        let heal = Finops::ExecuteSelfHeal {
            body: r#"{"action":"restart"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(heal.method, HttpMethod::Post);
        assert_eq!(heal.path, "/v1/aiops/self-heal");
    }

    #[test]
    fn test_carbon_market_and_billing_v2_route_mapping() {
        let tel = Finops::ListCarbonTelemetry.to_api_call(None, None).unwrap();
        assert_eq!(tel.method, HttpMethod::Get);
        assert_eq!(tel.path, "/v1/carbon/telemetry");

        let rec_tel = Finops::RecordCarbonTelemetry {
            body: r#"{"gco2_per_kwh":120}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(rec_tel.method, HttpMethod::Post);
        assert_eq!(rec_tel.path, "/v1/carbon/telemetry");

        let sched = Finops::ScheduleCarbonWorkload {
            body: r#"{"workload_name":"etl","max_gco2_per_kwh":150,"deferrable":true}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(sched.method, HttpMethod::Post);
        assert_eq!(sched.path, "/v1/carbon/schedule");

        let listings = Finops::ListCapacityListings
            .to_api_call(None, None)
            .unwrap();
        assert_eq!(listings.method, HttpMethod::Get);
        assert_eq!(listings.path, "/v1/marketplace/capacity");

        let publish = Finops::PublishCapacityListing {
            body: r#"{"units":16}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(publish.method, HttpMethod::Post);
        assert_eq!(publish.path, "/v1/marketplace/capacity");

        let bid = Finops::BidCapacity {
            id: "lst-5".to_string(),
            body: r#"{"requested_units":4,"max_price_cents_per_unit_hour":250}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(bid.method, HttpMethod::Post);
        assert_eq!(bid.path, "/v1/marketplace/capacity/lst-5/bid");

        let commit = Finops::CreateCommitment {
            body: r#"{"term_months":12}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(commit.method, HttpMethod::Post);
        assert_eq!(commit.path, "/v1/billing-v2/commitments");

        let invoices = Finops::ListInvoices.to_api_call(None, None).unwrap();
        assert_eq!(invoices.method, HttpMethod::Get);
        assert_eq!(invoices.path, "/v1/billing-v2/rate");

        let rate = Finops::RateUsage {
            body: r#"{"metric_kind":"gpu_hour","quantity":10}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(rate.method, HttpMethod::Post);
        assert_eq!(rate.path, "/v1/billing-v2/rate");
    }

    #[test]
    fn test_ai_and_finops_argument_validation() {
        assert!(Ai::MeterEndpoint {
            id: "".to_string(),
            body: "{}".to_string(),
        }
        .to_api_call(None, None)
        .is_err());

        assert!(Ai::CheckpointTrainJob {
            id: "../escape".to_string(),
            body: "{}".to_string(),
        }
        .to_api_call(None, None)
        .is_err());

        assert!(Ai::IngestCollection {
            id: "a/b".to_string(),
            body: "{}".to_string(),
        }
        .to_api_call(None, None)
        .is_err());

        assert!(Ai::ExecuteSandboxTool {
            id: "%2e%2e".to_string(),
            body: "{}".to_string(),
        }
        .to_api_call(None, None)
        .is_err());

        assert!(Finops::BidCapacity {
            id: "bad id".to_string(),
            body: "{}".to_string(),
        }
        .to_api_call(None, None)
        .is_err());

        assert!(Finops::RecordCost {
            body: "not-json".to_string(),
        }
        .to_api_call(None, None)
        .is_err());
    }
}

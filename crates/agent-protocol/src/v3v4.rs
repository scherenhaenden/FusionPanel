use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Logical driver domains for v3/v4 Linux host agent operations (Sprints 51–90).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum V3V4Domain {
    #[serde(rename = "edge_cloud")]
    EdgeCloud,
    #[serde(rename = "managed_paas")]
    ManagedPaaS,
    #[serde(rename = "ai_gpu")]
    AiGpu,
    #[serde(rename = "finops_carbon")]
    FinOpsCarbon,
    #[serde(rename = "mesh_federation")]
    MeshFederation,
    #[serde(rename = "fleet_pq_ebpf")]
    FleetPqEbpf,
    #[serde(rename = "governance_iac")]
    GovernanceIac,
    #[serde(rename = "chaos_gameday")]
    ChaosGameday,
}

impl V3V4Domain {
    /// Returns the canonical snake_case prefix (without trailing dot) for this domain.
    pub const fn as_prefix(&self) -> &'static str {
        match self {
            Self::EdgeCloud => "edge_cloud",
            Self::ManagedPaaS => "managed_paas",
            Self::AiGpu => "ai_gpu",
            Self::FinOpsCarbon => "finops_carbon",
            Self::MeshFederation => "mesh_federation",
            Self::FleetPqEbpf => "fleet_pq_ebpf",
            Self::GovernanceIac => "governance_iac",
            Self::ChaosGameday => "chaos_gameday",
        }
    }

    /// Resolves a domain from a `<domain>.<action>` operation string.
    pub fn from_operation(operation: &str) -> Option<Self> {
        let (prefix, _) = operation.split_once('.')?;
        match prefix {
            "edge_cloud" => Some(Self::EdgeCloud),
            "managed_paas" => Some(Self::ManagedPaaS),
            "ai_gpu" => Some(Self::AiGpu),
            "finops_carbon" => Some(Self::FinOpsCarbon),
            "mesh_federation" => Some(Self::MeshFederation),
            "fleet_pq_ebpf" => Some(Self::FleetPqEbpf),
            "governance_iac" => Some(Self::GovernanceIac),
            "chaos_gameday" => Some(Self::ChaosGameday),
            _ => None,
        }
    }
}

/// Execution request for a v3/v4 host driver operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct V3V4ExecutionRequest {
    pub operation: String,
    pub domain: V3V4Domain,
    pub payload: Value,
    #[serde(default)]
    pub dry_run: bool,
}

/// Structured result returned by a v3/v4 host driver operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct V3V4ExecutionResult {
    pub status: String,
    pub applied: bool,
    pub capability_available: bool,
    pub details: Value,
    pub logs: Vec<String>,
}

/// Result of probing a single host binary, kernel interface, or device node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostCapabilityProbe {
    pub name: String,
    pub available: bool,
    pub kind: String,
    pub path_or_detail: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn domain_roundtrip_and_prefix_mapping() {
        let domains = [
            (V3V4Domain::EdgeCloud, "edge_cloud"),
            (V3V4Domain::ManagedPaaS, "managed_paas"),
            (V3V4Domain::AiGpu, "ai_gpu"),
            (V3V4Domain::FinOpsCarbon, "finops_carbon"),
            (V3V4Domain::MeshFederation, "mesh_federation"),
            (V3V4Domain::FleetPqEbpf, "fleet_pq_ebpf"),
            (V3V4Domain::GovernanceIac, "governance_iac"),
            (V3V4Domain::ChaosGameday, "chaos_gameday"),
        ];

        for (domain, expected_prefix) in domains {
            assert_eq!(domain.as_prefix(), expected_prefix);
            let op = format!("{expected_prefix}.status");
            assert_eq!(V3V4Domain::from_operation(&op), Some(domain));

            let serialized = serde_json::to_string(&domain).expect("serialize domain");
            assert_eq!(serialized, format!("\"{expected_prefix}\""));
            let deserialized: V3V4Domain =
                serde_json::from_str(&serialized).expect("deserialize domain");
            assert_eq!(deserialized, domain);
        }

        assert_eq!(V3V4Domain::from_operation("unknown.op"), None);
        assert_eq!(V3V4Domain::from_operation("edge_cloud"), None);
    }

    #[test]
    fn execution_request_and_result_serde() {
        let req = V3V4ExecutionRequest {
            operation: "ai_gpu.probe".to_string(),
            domain: V3V4Domain::AiGpu,
            payload: json!({"node": "gpu-01"}),
            dry_run: true,
        };
        let raw = serde_json::to_value(&req).expect("serialize request");
        assert_eq!(raw["domain"], "ai_gpu");
        assert_eq!(raw["dry_run"], true);

        let decoded: V3V4ExecutionRequest =
            serde_json::from_value(raw).expect("deserialize request");
        assert_eq!(decoded, req);

        let res = V3V4ExecutionResult {
            status: "ready".to_string(),
            applied: false,
            capability_available: true,
            details: json!({"driver": "stub"}),
            logs: vec!["probed".to_string()],
        };
        let res_raw = serde_json::to_value(&res).expect("serialize result");
        let res_decoded: V3V4ExecutionResult =
            serde_json::from_value(res_raw).expect("deserialize result");
        assert_eq!(res_decoded, res);
    }

    #[test]
    fn host_capability_probe_serde() {
        let probe = HostCapabilityProbe {
            name: "ebpf-btf".to_string(),
            available: true,
            kind: "kernel".to_string(),
            path_or_detail: Some("/sys/kernel/btf/vmlinux".to_string()),
        };
        let raw = serde_json::to_value(&probe).expect("serialize probe");
        let decoded: HostCapabilityProbe = serde_json::from_value(raw).expect("deserialize probe");
        assert_eq!(decoded, probe);
    }
}

//! Portal, federation, mesh, livepatch, SIEM, PQ, TEE, airgap, and eBPF CLI subcommands.
#![forbid(unsafe_code)]

use crate::http::{parse_body_arg, validate_api_path, ApiCall, HttpMethod};
use clap::Subcommand;

/// Developer portal, federation, cellular mesh, 50k super-cells, and active-active consensus commands.
#[derive(Subcommand, Debug, Clone, PartialEq, Eq)]
pub enum Mesh {
    /// List developer portal marketplace items (`GET /v1/portal/marketplace`).
    ListMarketplace,
    /// Publish a developer portal marketplace item (`POST /v1/portal/marketplace`).
    PublishMarketplace {
        /// Inline JSON or `@<file_path>` request body.
        #[arg(long)]
        body: String,
    },
    /// Create or update the portal PWA manifest (`PUT /v1/portal/pwa-manifest`).
    UpsertPwaManifest {
        /// Inline JSON or `@<file_path>` request body.
        #[arg(long)]
        body: String,
    },
    /// Register a web push subscription (`POST /v1/portal/push-subscriptions`).
    RegisterPushSubscription {
        /// Inline JSON or `@<file_path>` request body.
        #[arg(long)]
        body: String,
    },
    /// List federation delegations (`GET /v1/federation/delegations`).
    ListDelegations,
    /// Grant a federation delegation (`POST /v1/federation/delegations`).
    GrantDelegation {
        /// Inline JSON or `@<file_path>` request body.
        #[arg(long)]
        body: String,
    },
    /// Revoke a federation delegation (`POST /v1/federation/delegations/{id}/revoke`).
    RevokeDelegation {
        /// Delegation UUID.
        id: String,
    },
    /// Create a federation link (`POST /v1/federation/links`).
    CreateLink {
        /// Inline JSON or `@<file_path>` request body.
        #[arg(long)]
        body: String,
    },
    /// Issue a federation invoice (`POST /v1/federation/invoices`).
    IssueInvoice {
        /// Inline JSON or `@<file_path>` request body.
        #[arg(long)]
        body: String,
    },
    /// List cellular control-plane cells (`GET /v1/cells`).
    ListCells,
    /// Register a control-plane cell (`POST /v1/cells`).
    RegisterCell {
        /// Inline JSON or `@<file_path>` request body.
        #[arg(long)]
        body: String,
    },
    /// Upsert a cellular directory entry (`POST /v1/cells/directory`).
    UpsertCellDirectory {
        /// Inline JSON or `@<file_path>` request body.
        #[arg(long)]
        body: String,
    },
    /// Run a 10k-node cellular simulation (`POST /v1/cells/simulate-10k`).
    Simulate10k {
        /// Inline JSON or `@<file_path>` request body.
        #[arg(long)]
        body: String,
    },
    /// List 50k-node mesh super-cells (`GET /v1/super-cells`).
    ListSuperCells,
    /// Register a 50k-node mesh super-cell (`POST /v1/super-cells`).
    RegisterSuperCell {
        /// Inline JSON or `@<file_path>` request body.
        #[arg(long)]
        body: String,
    },
    /// Run a 50k-node / 500k-site mesh benchmark (`POST /v1/super-cells/benchmark-50k`).
    Benchmark50k {
        /// Inline JSON or `@<file_path>` request body.
        #[arg(long)]
        body: String,
    },
    /// List active-active consensus regions (`GET /v1/consensus/regions`).
    ListConsensusRegions,
    /// Register an active-active consensus region (`POST /v1/consensus/regions`).
    RegisterConsensusRegion {
        /// Inline JSON or `@<file_path>` request body.
        #[arg(long)]
        body: String,
    },
    /// Commit an active-active consensus write (`POST /v1/consensus/writes`).
    CommitConsensusWrite {
        /// Inline JSON or `@<file_path>` request body.
        #[arg(long)]
        body: String,
    },
    /// Fence an active-active consensus region (`POST /v1/consensus/regions/{id}/fence`).
    FenceConsensusRegion {
        /// Consensus region ID.
        id: String,
        /// Inline JSON or `@<file_path>` request body.
        #[arg(long)]
        body: String,
    },
}

/// Livepatch, SIEM/forensics, post-quantum crypto, confidential TEE, airgap sync, and eBPF commands.
#[derive(Subcommand, Debug, Clone, PartialEq, Eq)]
pub enum FleetSecurity {
    /// List fleet livepatches (`GET /v1/fleet/livepatches`).
    ListLivepatches,
    /// Apply a fleet livepatch (`POST /v1/fleet/livepatches`).
    ApplyLivepatch {
        /// Inline JSON or `@<file_path>` request body.
        #[arg(long)]
        body: String,
    },
    /// Start a fleet node drain (`POST /v1/fleet/drains`).
    StartDrain {
        /// Inline JSON or `@<file_path>` request body.
        #[arg(long)]
        body: String,
    },
    /// Complete a fleet node drain (`POST /v1/fleet/drains/{id}/complete`).
    CompleteDrain {
        /// Drain ID.
        id: String,
        /// Inline JSON or `@<file_path>` request body.
        #[arg(long)]
        body: String,
    },
    /// List SIEM connectors (`GET /v1/siem/connectors`).
    ListSiemConnectors,
    /// Configure a SIEM connector (`POST /v1/siem/connectors`).
    ConfigureSiemConnector {
        /// Inline JSON or `@<file_path>` request body.
        #[arg(long)]
        body: String,
    },
    /// List forensic snapshots (`GET /v1/forensics/snapshots`).
    ListForensicsSnapshots,
    /// Lock a forensic snapshot (`POST /v1/forensics/snapshots`).
    LockForensicsSnapshot {
        /// Inline JSON or `@<file_path>` request body.
        #[arg(long)]
        body: String,
    },
    /// Get post-quantum TLS policy (`GET /v1/pq/tls-policy`).
    GetPqTlsPolicy,
    /// Upsert post-quantum TLS policy (`PUT /v1/pq/tls-policy`).
    UpsertPqTlsPolicy {
        /// Inline JSON or `@<file_path>` request body.
        #[arg(long)]
        body: String,
    },
    /// List post-quantum SPIFFE certificate rotations (`GET /v1/pq/spiffe-rotations`).
    ListSpiffeRotations,
    /// Rotate a post-quantum SPIFFE certificate (`POST /v1/pq/spiffe-rotations`).
    RotateSpiffeCert {
        /// Inline JSON or `@<file_path>` request body.
        #[arg(long)]
        body: String,
    },
    /// List confidential TEE enclaves (`GET /v1/confidential/enclaves`).
    ListEnclaves,
    /// Register a confidential TEE enclave (`POST /v1/confidential/enclaves`).
    RegisterEnclave {
        /// Inline JSON or `@<file_path>` request body.
        #[arg(long)]
        body: String,
    },
    /// Attest a confidential TEE enclave (`POST /v1/confidential/enclaves/{id}/attest`).
    AttestEnclave {
        /// Enclave ID.
        id: String,
        /// Inline JSON or `@<file_path>` request body.
        #[arg(long)]
        body: String,
    },
    /// List air-gapped sync bundles (`GET /v1/airgap/bundles`).
    ListAirgapBundles,
    /// Export an air-gapped sync bundle (`POST /v1/airgap/bundles`).
    ExportAirgapBundle {
        /// Inline JSON or `@<file_path>` request body.
        #[arg(long)]
        body: String,
    },
    /// Import an air-gapped sync bundle (`POST /v1/airgap/bundles/{id}/import`).
    ImportAirgapBundle {
        /// Air-gapped bundle ID.
        id: String,
        /// Inline JSON or `@<file_path>` request body.
        #[arg(long)]
        body: String,
    },
    /// List eBPF guard policies (`GET /v1/ebpf/policies`).
    ListEbpfPolicies,
    /// Upsert an eBPF guard policy (`POST /v1/ebpf/policies`).
    UpsertEbpfPolicy {
        /// Inline JSON or `@<file_path>` request body.
        #[arg(long)]
        body: String,
    },
    /// Record an eBPF guard event (`POST /v1/ebpf/events`).
    RecordEbpfEvent {
        /// Inline JSON or `@<file_path>` request body.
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

impl Mesh {
    /// Convert a `Mesh` subcommand into a validated [`ApiCall`].
    pub fn to_api_call(
        &self,
        tenant_id: Option<String>,
        idempotency_key: Option<String>,
    ) -> Result<ApiCall, String> {
        match self {
            Self::ListMarketplace => build_call(
                HttpMethod::Get,
                "/v1/portal/marketplace".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::PublishMarketplace { body } => build_call(
                HttpMethod::Post,
                "/v1/portal/marketplace".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::UpsertPwaManifest { body } => build_call(
                HttpMethod::Put,
                "/v1/portal/pwa-manifest".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::RegisterPushSubscription { body } => build_call(
                HttpMethod::Post,
                "/v1/portal/push-subscriptions".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::ListDelegations => build_call(
                HttpMethod::Get,
                "/v1/federation/delegations".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::GrantDelegation { body } => build_call(
                HttpMethod::Post,
                "/v1/federation/delegations".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::RevokeDelegation { id } => {
                let id = validate_path_segment(id, "id")?;
                build_call(
                    HttpMethod::Post,
                    format!("/v1/federation/delegations/{id}/revoke"),
                    None,
                    tenant_id,
                    idempotency_key,
                )
            }
            Self::CreateLink { body } => build_call(
                HttpMethod::Post,
                "/v1/federation/links".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::IssueInvoice { body } => build_call(
                HttpMethod::Post,
                "/v1/federation/invoices".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::ListCells => build_call(
                HttpMethod::Get,
                "/v1/cells".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::RegisterCell { body } => build_call(
                HttpMethod::Post,
                "/v1/cells".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::UpsertCellDirectory { body } => build_call(
                HttpMethod::Post,
                "/v1/cells/directory".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::Simulate10k { body } => build_call(
                HttpMethod::Post,
                "/v1/cells/simulate-10k".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::ListSuperCells => build_call(
                HttpMethod::Get,
                "/v1/super-cells".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::RegisterSuperCell { body } => build_call(
                HttpMethod::Post,
                "/v1/super-cells".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::Benchmark50k { body } => build_call(
                HttpMethod::Post,
                "/v1/super-cells/benchmark-50k".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::ListConsensusRegions => build_call(
                HttpMethod::Get,
                "/v1/consensus/regions".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::RegisterConsensusRegion { body } => build_call(
                HttpMethod::Post,
                "/v1/consensus/regions".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::CommitConsensusWrite { body } => build_call(
                HttpMethod::Post,
                "/v1/consensus/writes".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::FenceConsensusRegion { id, body } => {
                let id = validate_path_segment(id, "id")?;
                build_call(
                    HttpMethod::Post,
                    format!("/v1/consensus/regions/{id}/fence"),
                    Some(body),
                    tenant_id,
                    idempotency_key,
                )
            }
        }
    }
}

impl FleetSecurity {
    /// Convert a `FleetSecurity` subcommand into a validated [`ApiCall`].
    pub fn to_api_call(
        &self,
        tenant_id: Option<String>,
        idempotency_key: Option<String>,
    ) -> Result<ApiCall, String> {
        match self {
            Self::ListLivepatches => build_call(
                HttpMethod::Get,
                "/v1/fleet/livepatches".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::ApplyLivepatch { body } => build_call(
                HttpMethod::Post,
                "/v1/fleet/livepatches".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::StartDrain { body } => build_call(
                HttpMethod::Post,
                "/v1/fleet/drains".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::CompleteDrain { id, body } => {
                let id = validate_path_segment(id, "id")?;
                build_call(
                    HttpMethod::Post,
                    format!("/v1/fleet/drains/{id}/complete"),
                    Some(body),
                    tenant_id,
                    idempotency_key,
                )
            }
            Self::ListSiemConnectors => build_call(
                HttpMethod::Get,
                "/v1/siem/connectors".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::ConfigureSiemConnector { body } => build_call(
                HttpMethod::Post,
                "/v1/siem/connectors".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::ListForensicsSnapshots => build_call(
                HttpMethod::Get,
                "/v1/forensics/snapshots".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::LockForensicsSnapshot { body } => build_call(
                HttpMethod::Post,
                "/v1/forensics/snapshots".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::GetPqTlsPolicy => build_call(
                HttpMethod::Get,
                "/v1/pq/tls-policy".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::UpsertPqTlsPolicy { body } => build_call(
                HttpMethod::Put,
                "/v1/pq/tls-policy".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::ListSpiffeRotations => build_call(
                HttpMethod::Get,
                "/v1/pq/spiffe-rotations".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::RotateSpiffeCert { body } => build_call(
                HttpMethod::Post,
                "/v1/pq/spiffe-rotations".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::ListEnclaves => build_call(
                HttpMethod::Get,
                "/v1/confidential/enclaves".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::RegisterEnclave { body } => build_call(
                HttpMethod::Post,
                "/v1/confidential/enclaves".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::AttestEnclave { id, body } => {
                let id = validate_path_segment(id, "id")?;
                build_call(
                    HttpMethod::Post,
                    format!("/v1/confidential/enclaves/{id}/attest"),
                    Some(body),
                    tenant_id,
                    idempotency_key,
                )
            }
            Self::ListAirgapBundles => build_call(
                HttpMethod::Get,
                "/v1/airgap/bundles".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::ExportAirgapBundle { body } => build_call(
                HttpMethod::Post,
                "/v1/airgap/bundles".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::ImportAirgapBundle { id, body } => {
                let id = validate_path_segment(id, "id")?;
                build_call(
                    HttpMethod::Post,
                    format!("/v1/airgap/bundles/{id}/import"),
                    Some(body),
                    tenant_id,
                    idempotency_key,
                )
            }
            Self::ListEbpfPolicies => build_call(
                HttpMethod::Get,
                "/v1/ebpf/policies".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::UpsertEbpfPolicy { body } => build_call(
                HttpMethod::Post,
                "/v1/ebpf/policies".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::RecordEbpfEvent { body } => build_call(
                HttpMethod::Post,
                "/v1/ebpf/events".to_string(),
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
    fn test_mesh_portal_and_federation_routes() {
        let mkt_list = Mesh::ListMarketplace
            .to_api_call(Some("t-1".to_string()), None)
            .unwrap();
        assert_eq!(mkt_list.method, HttpMethod::Get);
        assert_eq!(mkt_list.path, "/v1/portal/marketplace");
        assert_eq!(mkt_list.tenant_id.as_deref(), Some("t-1"));

        let mkt_pub = Mesh::PublishMarketplace {
            body: r#"{"slug":"redis-ha"}"#.to_string(),
        }
        .to_api_call(None, Some("idem-1".to_string()))
        .unwrap();
        assert_eq!(mkt_pub.method, HttpMethod::Post);
        assert_eq!(mkt_pub.path, "/v1/portal/marketplace");
        assert_eq!(mkt_pub.body, Some(json!({"slug": "redis-ha"})));
        assert_eq!(mkt_pub.idempotency_key.as_deref(), Some("idem-1"));

        let pwa = Mesh::UpsertPwaManifest {
            body: r#"{"name":"FusionPanel"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(pwa.method, HttpMethod::Put);
        assert_eq!(pwa.path, "/v1/portal/pwa-manifest");

        let push = Mesh::RegisterPushSubscription {
            body: r#"{"endpoint":"https://push.example/1"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(push.method, HttpMethod::Post);
        assert_eq!(push.path, "/v1/portal/push-subscriptions");

        let del_list = Mesh::ListDelegations.to_api_call(None, None).unwrap();
        assert_eq!(del_list.method, HttpMethod::Get);
        assert_eq!(del_list.path, "/v1/federation/delegations");

        let del_grant = Mesh::GrantDelegation {
            body: r#"{"child_org":"org-2"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(del_grant.method, HttpMethod::Post);
        assert_eq!(del_grant.path, "/v1/federation/delegations");

        let del_revoke = Mesh::RevokeDelegation {
            id: "del-123".to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(del_revoke.method, HttpMethod::Post);
        assert_eq!(del_revoke.path, "/v1/federation/delegations/del-123/revoke");
        assert_eq!(del_revoke.body, None);

        let link = Mesh::CreateLink {
            body: r#"{"peer":"us-west"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(link.method, HttpMethod::Post);
        assert_eq!(link.path, "/v1/federation/links");

        let inv = Mesh::IssueInvoice {
            body: r#"{"total_amount_cents":5000}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(inv.method, HttpMethod::Post);
        assert_eq!(inv.path, "/v1/federation/invoices");
    }

    #[test]
    fn test_mesh_cellular_50k_and_consensus_routes() {
        let cells = Mesh::ListCells.to_api_call(None, None).unwrap();
        assert_eq!(cells.method, HttpMethod::Get);
        assert_eq!(cells.path, "/v1/cells");

        let reg_cell = Mesh::RegisterCell {
            body: r#"{"cell_name":"cell-eu-1"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(reg_cell.method, HttpMethod::Post);
        assert_eq!(reg_cell.path, "/v1/cells");

        let dir = Mesh::UpsertCellDirectory {
            body: r#"{"tenant_id":"t1"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(dir.method, HttpMethod::Post);
        assert_eq!(dir.path, "/v1/cells/directory");

        let sim = Mesh::Simulate10k {
            body: r#"{"total_nodes":10000}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(sim.method, HttpMethod::Post);
        assert_eq!(sim.path, "/v1/cells/simulate-10k");

        let sc_list = Mesh::ListSuperCells.to_api_call(None, None).unwrap();
        assert_eq!(sc_list.method, HttpMethod::Get);
        assert_eq!(sc_list.path, "/v1/super-cells");

        let sc_reg = Mesh::RegisterSuperCell {
            body: r#"{"region":"global"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(sc_reg.method, HttpMethod::Post);
        assert_eq!(sc_reg.path, "/v1/super-cells");

        let bench = Mesh::Benchmark50k {
            body: r#"{"nodes":50000}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(bench.method, HttpMethod::Post);
        assert_eq!(bench.path, "/v1/super-cells/benchmark-50k");

        let reg_list = Mesh::ListConsensusRegions.to_api_call(None, None).unwrap();
        assert_eq!(reg_list.method, HttpMethod::Get);
        assert_eq!(reg_list.path, "/v1/consensus/regions");

        let reg_add = Mesh::RegisterConsensusRegion {
            body: r#"{"region_id":"eu-central"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(reg_add.method, HttpMethod::Post);
        assert_eq!(reg_add.path, "/v1/consensus/regions");

        let write = Mesh::CommitConsensusWrite {
            body: r#"{"resource_key":"site:1"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(write.method, HttpMethod::Post);
        assert_eq!(write.path, "/v1/consensus/writes");

        let fence = Mesh::FenceConsensusRegion {
            id: "reg-1".to_string(),
            body: r#"{"reason":"split-brain"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(fence.method, HttpMethod::Post);
        assert_eq!(fence.path, "/v1/consensus/regions/reg-1/fence");
        assert_eq!(fence.body, Some(json!({"reason": "split-brain"})));
    }

    #[test]
    fn test_fleet_security_routes() {
        let lp_list = FleetSecurity::ListLivepatches
            .to_api_call(None, None)
            .unwrap();
        assert_eq!(lp_list.method, HttpMethod::Get);
        assert_eq!(lp_list.path, "/v1/fleet/livepatches");

        let lp_apply = FleetSecurity::ApplyLivepatch {
            body: r#"{"patch":"cve-2026-1"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(lp_apply.method, HttpMethod::Post);
        assert_eq!(lp_apply.path, "/v1/fleet/livepatches");

        let drain_start = FleetSecurity::StartDrain {
            body: r#"{"node_id":"n-1"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(drain_start.method, HttpMethod::Post);
        assert_eq!(drain_start.path, "/v1/fleet/drains");

        let drain_done = FleetSecurity::CompleteDrain {
            id: "dr-1".to_string(),
            body: r#"{"health_gate_passed":true}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(drain_done.method, HttpMethod::Post);
        assert_eq!(drain_done.path, "/v1/fleet/drains/dr-1/complete");

        let siem_list = FleetSecurity::ListSiemConnectors
            .to_api_call(None, None)
            .unwrap();
        assert_eq!(siem_list.method, HttpMethod::Get);
        assert_eq!(siem_list.path, "/v1/siem/connectors");

        let siem_cfg = FleetSecurity::ConfigureSiemConnector {
            body: r#"{"sink":"splunk"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(siem_cfg.method, HttpMethod::Post);
        assert_eq!(siem_cfg.path, "/v1/siem/connectors");

        let snap_list = FleetSecurity::ListForensicsSnapshots
            .to_api_call(None, None)
            .unwrap();
        assert_eq!(snap_list.method, HttpMethod::Get);
        assert_eq!(snap_list.path, "/v1/forensics/snapshots");

        let snap_lock = FleetSecurity::LockForensicsSnapshot {
            body: r#"{"workload_id":"w-1"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(snap_lock.method, HttpMethod::Post);
        assert_eq!(snap_lock.path, "/v1/forensics/snapshots");

        let pq_get = FleetSecurity::GetPqTlsPolicy
            .to_api_call(None, None)
            .unwrap();
        assert_eq!(pq_get.method, HttpMethod::Get);
        assert_eq!(pq_get.path, "/v1/pq/tls-policy");

        let pq_put = FleetSecurity::UpsertPqTlsPolicy {
            body: r#"{"kem":"ML-KEM-768"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(pq_put.method, HttpMethod::Put);
        assert_eq!(pq_put.path, "/v1/pq/tls-policy");

        let spiffe_list = FleetSecurity::ListSpiffeRotations
            .to_api_call(None, None)
            .unwrap();
        assert_eq!(spiffe_list.method, HttpMethod::Get);
        assert_eq!(spiffe_list.path, "/v1/pq/spiffe-rotations");

        let spiffe_rot = FleetSecurity::RotateSpiffeCert {
            body: r#"{"spiffe_id":"spiffe://fp/ns/prod"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(spiffe_rot.method, HttpMethod::Post);
        assert_eq!(spiffe_rot.path, "/v1/pq/spiffe-rotations");

        let enc_list = FleetSecurity::ListEnclaves.to_api_call(None, None).unwrap();
        assert_eq!(enc_list.method, HttpMethod::Get);
        assert_eq!(enc_list.path, "/v1/confidential/enclaves");

        let enc_reg = FleetSecurity::RegisterEnclave {
            body: r#"{"platform":"sev-snp"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(enc_reg.method, HttpMethod::Post);
        assert_eq!(enc_reg.path, "/v1/confidential/enclaves");

        let enc_att = FleetSecurity::AttestEnclave {
            id: "enc-1".to_string(),
            body: r#"{"quote_signature_valid":true}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(enc_att.method, HttpMethod::Post);
        assert_eq!(enc_att.path, "/v1/confidential/enclaves/enc-1/attest");

        let ag_list = FleetSecurity::ListAirgapBundles
            .to_api_call(None, None)
            .unwrap();
        assert_eq!(ag_list.method, HttpMethod::Get);
        assert_eq!(ag_list.path, "/v1/airgap/bundles");

        let ag_exp = FleetSecurity::ExportAirgapBundle {
            body: r#"{"scope":"full"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(ag_exp.method, HttpMethod::Post);
        assert_eq!(ag_exp.path, "/v1/airgap/bundles");

        let ag_imp = FleetSecurity::ImportAirgapBundle {
            id: "b-1".to_string(),
            body: r#"{"imported_by_node":"n-air-1"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(ag_imp.method, HttpMethod::Post);
        assert_eq!(ag_imp.path, "/v1/airgap/bundles/b-1/import");

        let ebpf_list = FleetSecurity::ListEbpfPolicies
            .to_api_call(None, None)
            .unwrap();
        assert_eq!(ebpf_list.method, HttpMethod::Get);
        assert_eq!(ebpf_list.path, "/v1/ebpf/policies");

        let ebpf_up = FleetSecurity::UpsertEbpfPolicy {
            body: r#"{"workload_id":"w-1"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(ebpf_up.method, HttpMethod::Post);
        assert_eq!(ebpf_up.path, "/v1/ebpf/policies");

        let ebpf_ev = FleetSecurity::RecordEbpfEvent {
            body: r#"{"syscall_name":"execve"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(ebpf_ev.method, HttpMethod::Post);
        assert_eq!(ebpf_ev.path, "/v1/ebpf/events");
    }

    #[test]
    fn test_mesh_argument_validation() {
        assert!(Mesh::RevokeDelegation { id: "".to_string() }
            .to_api_call(None, None)
            .is_err());
        assert!(Mesh::RevokeDelegation {
            id: "../etc".to_string()
        }
        .to_api_call(None, None)
        .is_err());
        assert!(Mesh::FenceConsensusRegion {
            id: "a/b".to_string(),
            body: "{}".to_string(),
        }
        .to_api_call(None, None)
        .is_err());
        assert!(FleetSecurity::CompleteDrain {
            id: "%2e%2e".to_string(),
            body: "{}".to_string(),
        }
        .to_api_call(None, None)
        .is_err());
        assert!(FleetSecurity::AttestEnclave {
            id: "bad id".to_string(),
            body: "{}".to_string(),
        }
        .to_api_call(None, None)
        .is_err());
        assert!(FleetSecurity::ImportAirgapBundle {
            id: "b-1".to_string(),
            body: "not-json".to_string(),
        }
        .to_api_call(None, None)
        .is_err());
    }
}

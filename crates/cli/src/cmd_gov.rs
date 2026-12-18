//! Governance, IaC parity, policy engine, deep observability, SLSA L4,
//! and release-gate CLI subcommands mapped to `/v1/*` routes.
#![forbid(unsafe_code)]

use crate::http::{parse_body_arg, validate_api_path, ApiCall, HttpMethod};
use clap::Subcommand;

/// Governance, IaC parity, admission policy, deep OTel, live migration, and SLSA L4 commands.
#[derive(Subcommand, Debug)]
pub enum Governance {
    /// List IaC parity resources for the active tenant.
    IacList,
    /// Apply or reconcile an IaC parity resource from a JSON body (`@file` or inline JSON).
    IacApply {
        #[arg(long)]
        body: String,
    },
    /// Detect (and optionally remediate) drift for an IaC resource by ID.
    IacDrift {
        id: String,
        #[arg(long)]
        body: String,
    },
    /// List admission policies for the active tenant.
    PolicyList,
    /// Create or update an admission policy from a JSON body (`@file` or inline JSON).
    PolicyUpsert {
        #[arg(long)]
        body: String,
    },
    /// Evaluate an admission policy against an input payload.
    PolicyEvaluate {
        #[arg(long)]
        body: String,
    },
    /// List continuous OTel profiles, optionally filtered by `--trace-id` and/or `--service-name`.
    OtelProfiles {
        #[arg(long)]
        trace_id: Option<String>,
        #[arg(long)]
        service_name: Option<String>,
    },
    /// Record a continuous OTel profile from a JSON body (`@file` or inline JSON).
    OtelRecordProfile {
        #[arg(long)]
        body: String,
    },
    /// Upsert and evaluate an SLO burn policy from a JSON body (`@file` or inline JSON).
    OtelSloBurn {
        #[arg(long)]
        body: String,
    },
    /// List live volume migrations for the active tenant.
    MigrationList,
    /// Start a live volume migration from a JSON body (`@file` or inline JSON).
    MigrationStart {
        #[arg(long)]
        body: String,
    },
    /// Cut over a live volume migration by ID.
    MigrationCutover {
        id: String,
        #[arg(long)]
        body: String,
    },
    /// Record a SLSA Level 4 provenance attestation.
    SlsaRecord {
        #[arg(long)]
        body: String,
    },
    /// Record a VEX (Vulnerability Exploitability eXchange) statement.
    SlsaVex {
        #[arg(long)]
        body: String,
    },
    /// Verify supply-chain SLSA L4 & VEX posture for an artifact digest.
    SlsaVerify {
        #[arg(long)]
        body: String,
    },
}

/// Chaos/pentest, hardening gameday/redteam, and GA v3/v4 release-gate commands.
#[derive(Subcommand, Debug)]
pub enum ReleaseGates {
    /// Record a chaos engineering certification result.
    ChaosCert {
        #[arg(long)]
        body: String,
    },
    /// Record a penetration test finding.
    PentestRecord {
        #[arg(long)]
        body: String,
    },
    /// Mark a penetration test finding as remediated by ID.
    PentestRemediate {
        id: String,
        #[arg(long)]
        body: String,
    },
    /// Evaluate security chaos/pentest release signoff readiness.
    SecuritySignoff,
    /// Record a GA v3 benchmark result.
    GaV3Benchmark {
        #[arg(long)]
        body: String,
    },
    /// Record a GA v3 disaster-recovery drill result.
    GaV3DrDrill {
        #[arg(long)]
        body: String,
    },
    /// Record a GA v3 release signoff decision.
    GaV3Signoff {
        #[arg(long)]
        body: String,
    },
    /// Fetch GA v3 release readiness status.
    GaV3Status,
    /// Record a hardening gameday-v2 exercise result.
    GamedayV2 {
        #[arg(long)]
        body: String,
    },
    /// Record a redteam hardening exercise result.
    RedteamRecord {
        #[arg(long)]
        body: String,
    },
    /// Fetch v4 hardening release-gate status.
    V4GateStatus,
    /// Record a GA v4 benchmark result.
    GaV4Benchmark {
        #[arg(long)]
        body: String,
    },
    /// Record a GA v4 release signoff decision.
    GaV4Signoff {
        #[arg(long)]
        body: String,
    },
    /// Fetch GA v4 release readiness status.
    GaV4Status,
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

fn encode_query_value(value: &str, field_name: &str) -> Result<String, String> {
    if value.is_empty() {
        return Err(format!("{field_name} cannot be empty"));
    }
    if value.chars().any(|c| c.is_control()) {
        return Err(format!("{field_name} contains invalid control characters"));
    }
    let mut encoded = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(*byte as char);
            }
            _ => encoded.push_str(&format!("%{:02X}", byte)),
        }
    }
    Ok(encoded)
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

impl Governance {
    /// Convert a `Governance` subcommand into a validated [`ApiCall`].
    pub fn to_api_call(
        &self,
        tenant_id: Option<String>,
        idempotency_key: Option<String>,
    ) -> Result<ApiCall, String> {
        match self {
            Self::IacList => build_call(
                HttpMethod::Get,
                "/v1/iac/resources".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::IacApply { body } => build_call(
                HttpMethod::Post,
                "/v1/iac/resources".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::IacDrift { id, body } => {
                let id = validate_path_segment(id, "id")?;
                build_call(
                    HttpMethod::Post,
                    format!("/v1/iac/resources/{id}/drift"),
                    Some(body),
                    tenant_id,
                    idempotency_key,
                )
            }
            Self::PolicyList => build_call(
                HttpMethod::Get,
                "/v1/policy/admission".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::PolicyUpsert { body } => build_call(
                HttpMethod::Post,
                "/v1/policy/admission".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::PolicyEvaluate { body } => build_call(
                HttpMethod::Post,
                "/v1/policy/evaluate".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::OtelProfiles {
                trace_id,
                service_name,
            } => {
                let mut params = Vec::new();
                if let Some(tid) = trace_id.as_deref() {
                    let encoded = encode_query_value(tid, "trace_id")?;
                    params.push(format!("trace_id={encoded}"));
                }
                if let Some(svc) = service_name.as_deref() {
                    let encoded = encode_query_value(svc, "service_name")?;
                    params.push(format!("service_name={encoded}"));
                }
                let path = if params.is_empty() {
                    "/v1/observability/profiles".to_string()
                } else {
                    format!("/v1/observability/profiles?{}", params.join("&"))
                };
                build_call(HttpMethod::Get, path, None, tenant_id, idempotency_key)
            }
            Self::OtelRecordProfile { body } => build_call(
                HttpMethod::Post,
                "/v1/observability/profiles".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::OtelSloBurn { body } => build_call(
                HttpMethod::Post,
                "/v1/observability/slo-burn".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::MigrationList => build_call(
                HttpMethod::Get,
                "/v1/migrations/live-volumes".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::MigrationStart { body } => build_call(
                HttpMethod::Post,
                "/v1/migrations/live-volumes".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::MigrationCutover { id, body } => {
                let id = validate_path_segment(id, "id")?;
                build_call(
                    HttpMethod::Post,
                    format!("/v1/migrations/live-volumes/{id}/cutover"),
                    Some(body),
                    tenant_id,
                    idempotency_key,
                )
            }
            Self::SlsaRecord { body } => build_call(
                HttpMethod::Post,
                "/v1/supply-chain/slsa-l4".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::SlsaVex { body } => build_call(
                HttpMethod::Post,
                "/v1/supply-chain/vex".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::SlsaVerify { body } => build_call(
                HttpMethod::Post,
                "/v1/supply-chain/verify".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
        }
    }
}

impl ReleaseGates {
    /// Convert a `ReleaseGates` subcommand into a validated [`ApiCall`].
    pub fn to_api_call(
        &self,
        tenant_id: Option<String>,
        idempotency_key: Option<String>,
    ) -> Result<ApiCall, String> {
        match self {
            Self::ChaosCert { body } => build_call(
                HttpMethod::Post,
                "/v1/security/chaos-cert".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::PentestRecord { body } => build_call(
                HttpMethod::Post,
                "/v1/security/pentest-findings".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::PentestRemediate { id, body } => {
                let id = validate_path_segment(id, "id")?;
                build_call(
                    HttpMethod::Post,
                    format!("/v1/security/pentest-findings/{id}/remediate"),
                    Some(body),
                    tenant_id,
                    idempotency_key,
                )
            }
            Self::SecuritySignoff => build_call(
                HttpMethod::Get,
                "/v1/security/signoff".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::GaV3Benchmark { body } => build_call(
                HttpMethod::Post,
                "/v1/ga-v3/benchmarks".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::GaV3DrDrill { body } => build_call(
                HttpMethod::Post,
                "/v1/ga-v3/dr-drills".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::GaV3Signoff { body } => build_call(
                HttpMethod::Post,
                "/v1/ga-v3/signoff".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::GaV3Status => build_call(
                HttpMethod::Get,
                "/v1/ga-v3/status".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::GamedayV2 { body } => build_call(
                HttpMethod::Post,
                "/v1/hardening/gameday-v2".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::RedteamRecord { body } => build_call(
                HttpMethod::Post,
                "/v1/hardening/redteam".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::V4GateStatus => build_call(
                HttpMethod::Get,
                "/v1/hardening/v4-gate".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::GaV4Benchmark { body } => build_call(
                HttpMethod::Post,
                "/v1/ga-v4/benchmarks".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::GaV4Signoff { body } => build_call(
                HttpMethod::Post,
                "/v1/ga-v4/signoff".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::GaV4Status => build_call(
                HttpMethod::Get,
                "/v1/ga-v4/status".to_string(),
                None,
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
    fn test_governance_iac_and_policy_routes() {
        let iac_list = Governance::IacList
            .to_api_call(Some("t-1".into()), Some("k-1".into()))
            .unwrap();
        assert_eq!(iac_list.method, HttpMethod::Get);
        assert_eq!(iac_list.path, "/v1/iac/resources");
        assert!(iac_list.body.is_none());
        assert_eq!(iac_list.tenant_id.as_deref(), Some("t-1"));
        assert_eq!(iac_list.idempotency_key.as_deref(), Some("k-1"));

        let iac_apply = Governance::IacApply {
            body: r#"{"kind":"site"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(iac_apply.method, HttpMethod::Post);
        assert_eq!(iac_apply.path, "/v1/iac/resources");
        assert_eq!(iac_apply.body, Some(json!({"kind": "site"})));

        let iac_drift = Governance::IacDrift {
            id: "res-42".to_string(),
            body: r#"{"observed_spec_hash":"abc","apply_fix":true}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(iac_drift.method, HttpMethod::Post);
        assert_eq!(iac_drift.path, "/v1/iac/resources/res-42/drift");
        assert_eq!(
            iac_drift.body,
            Some(json!({"observed_spec_hash": "abc", "apply_fix": true}))
        );

        let policy_list = Governance::PolicyList.to_api_call(None, None).unwrap();
        assert_eq!(policy_list.method, HttpMethod::Get);
        assert_eq!(policy_list.path, "/v1/policy/admission");

        let policy_upsert = Governance::PolicyUpsert {
            body: r#"{"name":"deny-root"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(policy_upsert.method, HttpMethod::Post);
        assert_eq!(policy_upsert.path, "/v1/policy/admission");

        let policy_eval = Governance::PolicyEvaluate {
            body: r#"{"surface":"deploy"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(policy_eval.method, HttpMethod::Post);
        assert_eq!(policy_eval.path, "/v1/policy/evaluate");
    }

    #[test]
    fn test_governance_observability_migration_and_slsa_routes() {
        let profiles_all = Governance::OtelProfiles {
            trace_id: None,
            service_name: None,
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(profiles_all.method, HttpMethod::Get);
        assert_eq!(profiles_all.path, "/v1/observability/profiles");

        let profiles_filtered = Governance::OtelProfiles {
            trace_id: Some("tr-123".to_string()),
            service_name: Some("api gateway".to_string()),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(profiles_filtered.method, HttpMethod::Get);
        assert_eq!(
            profiles_filtered.path,
            "/v1/observability/profiles?trace_id=tr-123&service_name=api%20gateway"
        );

        let record_profile = Governance::OtelRecordProfile {
            body: r#"{"service_name":"api","cpu_ns":100}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(record_profile.method, HttpMethod::Post);
        assert_eq!(record_profile.path, "/v1/observability/profiles");

        let slo_burn = Governance::OtelSloBurn {
            body: r#"{"service_name":"api"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(slo_burn.method, HttpMethod::Post);
        assert_eq!(slo_burn.path, "/v1/observability/slo-burn");

        let mig_list = Governance::MigrationList.to_api_call(None, None).unwrap();
        assert_eq!(mig_list.method, HttpMethod::Get);
        assert_eq!(mig_list.path, "/v1/migrations/live-volumes");

        let mig_start = Governance::MigrationStart {
            body: r#"{"volume_id":"vol-1"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(mig_start.method, HttpMethod::Post);
        assert_eq!(mig_start.path, "/v1/migrations/live-volumes");

        let mig_cutover = Governance::MigrationCutover {
            id: "mig-9".to_string(),
            body: r#"{"mirror_in_sync":true}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(mig_cutover.method, HttpMethod::Post);
        assert_eq!(
            mig_cutover.path,
            "/v1/migrations/live-volumes/mig-9/cutover"
        );

        let slsa_rec = Governance::SlsaRecord {
            body: r#"{"artifact_digest":"sha256:abc"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(slsa_rec.method, HttpMethod::Post);
        assert_eq!(slsa_rec.path, "/v1/supply-chain/slsa-l4");

        let slsa_vex = Governance::SlsaVex {
            body: r#"{"cve":"CVE-2026-0001"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(slsa_vex.method, HttpMethod::Post);
        assert_eq!(slsa_vex.path, "/v1/supply-chain/vex");

        let slsa_verify = Governance::SlsaVerify {
            body: r#"{"artifact_digest":"sha256:abc"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(slsa_verify.method, HttpMethod::Post);
        assert_eq!(slsa_verify.path, "/v1/supply-chain/verify");
    }

    #[test]
    fn test_release_gates_route_mapping() {
        let chaos = ReleaseGates::ChaosCert {
            body: r#"{"passed":true}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(chaos.method, HttpMethod::Post);
        assert_eq!(chaos.path, "/v1/security/chaos-cert");

        let pentest = ReleaseGates::PentestRecord {
            body: r#"{"severity":"high"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(pentest.method, HttpMethod::Post);
        assert_eq!(pentest.path, "/v1/security/pentest-findings");

        let remediate = ReleaseGates::PentestRemediate {
            id: "finding-7".to_string(),
            body: r#"{"remediation_note":"patched"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(remediate.method, HttpMethod::Post);
        assert_eq!(
            remediate.path,
            "/v1/security/pentest-findings/finding-7/remediate"
        );

        let sec_signoff = ReleaseGates::SecuritySignoff
            .to_api_call(None, None)
            .unwrap();
        assert_eq!(sec_signoff.method, HttpMethod::Get);
        assert_eq!(sec_signoff.path, "/v1/security/signoff");

        let v3_bench = ReleaseGates::GaV3Benchmark {
            body: r#"{"p99_ms":12}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(v3_bench.method, HttpMethod::Post);
        assert_eq!(v3_bench.path, "/v1/ga-v3/benchmarks");

        let v3_dr = ReleaseGates::GaV3DrDrill {
            body: r#"{"rto_seconds":30}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(v3_dr.method, HttpMethod::Post);
        assert_eq!(v3_dr.path, "/v1/ga-v3/dr-drills");

        let v3_signoff = ReleaseGates::GaV3Signoff {
            body: r#"{"approved":true}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(v3_signoff.method, HttpMethod::Post);
        assert_eq!(v3_signoff.path, "/v1/ga-v3/signoff");

        let v3_status = ReleaseGates::GaV3Status.to_api_call(None, None).unwrap();
        assert_eq!(v3_status.method, HttpMethod::Get);
        assert_eq!(v3_status.path, "/v1/ga-v3/status");

        let gameday = ReleaseGates::GamedayV2 {
            body: r#"{"scenario":"az-loss"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(gameday.method, HttpMethod::Post);
        assert_eq!(gameday.path, "/v1/hardening/gameday-v2");

        let redteam = ReleaseGates::RedteamRecord {
            body: r#"{"remediated":true}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(redteam.method, HttpMethod::Post);
        assert_eq!(redteam.path, "/v1/hardening/redteam");

        let v4_gate = ReleaseGates::V4GateStatus.to_api_call(None, None).unwrap();
        assert_eq!(v4_gate.method, HttpMethod::Get);
        assert_eq!(v4_gate.path, "/v1/hardening/v4-gate");

        let v4_bench = ReleaseGates::GaV4Benchmark {
            body: r#"{"p99_ms":8}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(v4_bench.method, HttpMethod::Post);
        assert_eq!(v4_bench.path, "/v1/ga-v4/benchmarks");

        let v4_signoff = ReleaseGates::GaV4Signoff {
            body: r#"{"active_active_dr_verified":true}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(v4_signoff.method, HttpMethod::Post);
        assert_eq!(v4_signoff.path, "/v1/ga-v4/signoff");

        let v4_status = ReleaseGates::GaV4Status.to_api_call(None, None).unwrap();
        assert_eq!(v4_status.method, HttpMethod::Get);
        assert_eq!(v4_status.path, "/v1/ga-v4/status");
    }

    #[test]
    fn test_validation_rejects_traversal_and_invalid_json() {
        let traversal = Governance::IacDrift {
            id: "../etc/passwd".to_string(),
            body: r#"{}"#.to_string(),
        }
        .to_api_call(None, None);
        assert!(traversal.is_err());

        let encoded_traversal = ReleaseGates::PentestRemediate {
            id: "%2e%2e".to_string(),
            body: r#"{}"#.to_string(),
        }
        .to_api_call(None, None);
        assert!(encoded_traversal.is_err());

        let empty_query = Governance::OtelProfiles {
            trace_id: Some("".to_string()),
            service_name: None,
        }
        .to_api_call(None, None);
        assert!(empty_query.is_err());

        let bad_json = Governance::SlsaVerify {
            body: "not-json".to_string(),
        }
        .to_api_call(None, None);
        assert!(bad_json.is_err());
    }
}

use crate::{
    ai_gpu_driver, chaos_gameday_driver, edge_cloud_driver, finops_carbon_driver,
    fleet_pq_ebpf_driver, governance_iac_driver, managed_paas_driver, mesh_federation_driver,
};
use fusionpanel_agent_protocol::v3v4::{HostCapabilityProbe, V3V4Domain, V3V4ExecutionResult};
use serde_json::Value;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

const STANDARD_BIN_DIRS: &[&str] = &[
    "/usr/bin",
    "/usr/sbin",
    "/bin",
    "/sbin",
    "/usr/local/bin",
    "/usr/local/sbin",
];

const BINARY_PROBES: &[&str] = &[
    "coredns",
    "ssh",
    "restic",
    "cloud-init",
    "patroni",
    "redis-server",
    "nats-server",
    "wasmtime",
    "cosign",
    "nvidia-smi",
    "bpftool",
    "kpatch",
    "sevctl",
    "tofu",
    "opa",
    "tc",
    "stress-ng",
];

fn binary_search_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut seen = HashSet::new();

    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            if seen.insert(dir.clone()) {
                dirs.push(dir);
            }
        }
    }

    for standard in STANDARD_BIN_DIRS {
        let dir = PathBuf::from(standard);
        if seen.insert(dir.clone()) {
            dirs.push(dir);
        }
    }

    dirs
}

fn find_binary_in_dirs(name: &str, dirs: &[PathBuf]) -> Option<String> {
    for dir in dirs {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate.display().to_string());
        }
    }
    None
}

fn probe_path_capability(name: &str, kind: &str, candidates: &[&str]) -> HostCapabilityProbe {
    for path_str in candidates {
        let path = Path::new(path_str);
        if path.exists() {
            return HostCapabilityProbe {
                name: name.to_string(),
                available: true,
                kind: kind.to_string(),
                path_or_detail: Some((*path_str).to_string()),
            };
        }
    }

    HostCapabilityProbe {
        name: name.to_string(),
        available: false,
        kind: kind.to_string(),
        path_or_detail: None,
    }
}

/// Probes Linux host binaries and kernel/sysfs/device interfaces required by v3/v4 drivers.
pub fn probe_host_capabilities() -> Vec<HostCapabilityProbe> {
    let dirs = binary_search_dirs();
    let mut probes = Vec::with_capacity(BINARY_PROBES.len() + 3);

    for &binary in BINARY_PROBES {
        let found = find_binary_in_dirs(binary, &dirs);
        probes.push(HostCapabilityProbe {
            name: binary.to_string(),
            available: found.is_some(),
            kind: "binary".to_string(),
            path_or_detail: found,
        });
    }

    probes.push(probe_path_capability(
        "intel-rapl",
        "sysfs",
        &["/sys/class/powercap/intel-rapl", "/sys/class/powercap"],
    ));
    probes.push(probe_path_capability(
        "ebpf-btf",
        "kernel",
        &["/sys/kernel/btf/vmlinux"],
    ));
    probes.push(probe_path_capability(
        "sev-guest",
        "device",
        &["/dev/sev-guest"],
    ));

    probes
}

/// Routes v3/v4 operations by domain prefix (`edge_cloud.*`, `managed_paas.*`, etc.)
/// directly to the corresponding host driver module.
///
/// Returns `None` if `operation` does not match a known v3/v4 domain prefix.
pub fn dispatch_v3v4_operation(
    operation: &str,
    payload: &Value,
) -> Option<Result<V3V4ExecutionResult, String>> {
    let domain = V3V4Domain::from_operation(operation)?;
    let (_, action) = operation.split_once('.')?;
    if action.trim().is_empty() {
        return Some(Err("v3/v4 operation action must not be empty".to_string()));
    }

    let dry_run = payload
        .get("dry_run")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let result = match domain {
        V3V4Domain::EdgeCloud => {
            edge_cloud_driver::execute_edge_cloud_action(action, payload, dry_run)
        }
        V3V4Domain::ManagedPaaS => {
            managed_paas_driver::execute_managed_paas_action(action, payload, dry_run)
        }
        V3V4Domain::AiGpu => ai_gpu_driver::execute_ai_gpu_action(action, payload, dry_run),
        V3V4Domain::FinOpsCarbon => {
            finops_carbon_driver::execute_finops_carbon_action(action, payload, dry_run)
        }
        V3V4Domain::MeshFederation => {
            mesh_federation_driver::execute_mesh_federation_action(action, payload, dry_run)
        }
        V3V4Domain::FleetPqEbpf => {
            fleet_pq_ebpf_driver::execute_fleet_pq_ebpf_action(action, payload, dry_run)
        }
        V3V4Domain::GovernanceIac => {
            governance_iac_driver::execute_governance_iac_action(action, payload, dry_run)
        }
        V3V4Domain::ChaosGameday => {
            chaos_gameday_driver::execute_chaos_gameday_action(action, payload, dry_run)
        }
    };

    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn probe_host_capabilities_returns_all_expected_entries() {
        let probes = probe_host_capabilities();
        let names: Vec<&str> = probes.iter().map(|p| p.name.as_str()).collect();

        for expected in [
            "coredns",
            "ssh",
            "restic",
            "cloud-init",
            "patroni",
            "redis-server",
            "nats-server",
            "wasmtime",
            "cosign",
            "nvidia-smi",
            "bpftool",
            "kpatch",
            "sevctl",
            "tofu",
            "opa",
            "tc",
            "stress-ng",
            "intel-rapl",
            "ebpf-btf",
            "sev-guest",
        ] {
            assert!(
                names.contains(&expected),
                "missing expected capability probe: {expected}"
            );
        }
        assert_eq!(probes.len(), 20);
    }

    #[test]
    fn dispatch_routes_all_eight_domains_to_real_drivers_and_rejects_unknown() {
        let pq_staging = tempfile::tempdir().expect("tempdir for pq_crypto staging");
        let ops = [
            (
                "edge_cloud.geo_dns",
                json!({
                    "dry_run": true,
                    "fqdn": "api.example.com",
                    "targets": [{
                        "pop_id": "pop-eu-1",
                        "region": "eu-west",
                        "endpoint_ip": "192.0.2.10",
                        "weight": 100
                    }]
                }),
            ),
            (
                "managed_paas.ha_db_clusters.render_config",
                json!({
                    "dry_run": true,
                    "cluster_name": "pg-main",
                    "engine": "postgres_patroni",
                    "primary_node": "db-01"
                }),
            ),
            (
                "ai_gpu.gpu_inference",
                json!({
                    "dry_run": true,
                    "model_id": "llama-3-8b"
                }),
            ),
            ("finops_carbon.finops", json!({ "dry_run": true })),
            (
                "mesh_federation.mesh_50k",
                json!({
                    "dry_run": true,
                    "super_cell": "cell-eu-01",
                    "continent": "eu"
                }),
            ),
            (
                "fleet_pq_ebpf.pq_crypto",
                json!({
                    "dry_run": true,
                    "staging_dir": pq_staging.path()
                }),
            ),
            ("governance_iac.iac_parity", json!({ "dry_run": true })),
            ("chaos_gameday.ga_v4", json!({ "dry_run": true })),
        ];

        for (op, payload) in ops {
            let outcome = dispatch_v3v4_operation(op, &payload)
                .unwrap_or_else(|| panic!("expected Some for known v3/v4 prefix: {op}"))
                .unwrap_or_else(|err| panic!("expected Ok result for {op}, got: {err}"));
            assert!(
                !outcome.applied,
                "expected dry_run applied=false for {op}, got true"
            );
            assert!(
                !outcome.status.is_empty(),
                "expected non-empty status for {op}"
            );
            assert!(!outcome.logs.is_empty(), "expected non-empty logs for {op}");
        }

        assert!(dispatch_v3v4_operation("site.apply", &json!({})).is_none());
        assert!(dispatch_v3v4_operation("unknown.op", &json!({})).is_none());
    }

    #[test]
    fn dispatch_rejects_empty_and_unsupported_actions() {
        let err = dispatch_v3v4_operation("edge_cloud.", &json!({}))
            .expect("prefix matches")
            .expect_err("empty action should error");
        assert!(err.contains("empty"));

        let unsupported =
            dispatch_v3v4_operation("edge_cloud.nonexistent_action", &json!({ "dry_run": true }))
                .expect("prefix matches")
                .expect_err("unsupported action should error from driver");
        assert!(!unsupported.is_empty());
    }
}

use fusionpanel_agent_protocol::v3v4::{HostCapabilityProbe, V3V4Domain, V3V4ExecutionResult};
use serde_json::{json, Value};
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

fn domain_capability_names(domain: V3V4Domain) -> &'static [&'static str] {
    match domain {
        V3V4Domain::EdgeCloud => &["coredns", "ssh", "restic", "cloud-init"],
        V3V4Domain::ManagedPaaS => &[
            "patroni",
            "redis-server",
            "nats-server",
            "wasmtime",
            "cosign",
        ],
        V3V4Domain::AiGpu => &["nvidia-smi"],
        V3V4Domain::FinOpsCarbon => &["intel-rapl"],
        V3V4Domain::MeshFederation => &["ssh", "restic", "cosign"],
        V3V4Domain::FleetPqEbpf => &["bpftool", "kpatch", "sevctl", "ebpf-btf", "sev-guest"],
        V3V4Domain::GovernanceIac => &["tofu", "opa", "cosign"],
        V3V4Domain::ChaosGameday => &["tc", "stress-ng"],
    }
}

/// Routes v3/v4 operations by domain prefix (`edge_cloud.*`, `managed_paas.*`, etc.).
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

    let all_probes = probe_host_capabilities();
    let expected_names = domain_capability_names(domain);
    let relevant_probes: Vec<HostCapabilityProbe> = all_probes
        .into_iter()
        .filter(|probe| expected_names.contains(&probe.name.as_str()))
        .collect();
    let capability_available = relevant_probes.iter().any(|probe| probe.available);

    Some(Ok(V3V4ExecutionResult {
        status: "ready".to_string(),
        applied: false,
        capability_available,
        details: json!({
            "domain": domain,
            "operation": operation,
            "dry_run": dry_run,
            "capabilities": relevant_probes,
        }),
        logs: vec![format!(
            "v3/v4 dispatch ready for {operation} (domain={}, dry_run={dry_run}, capability_available={capability_available})",
            domain.as_prefix()
        )],
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn dispatch_routes_all_eight_domains_and_rejects_unknown() {
        let ops = [
            ("edge_cloud.dns_sync", "edge_cloud"),
            ("managed_paas.patroni_status", "managed_paas"),
            ("ai_gpu.discover", "ai_gpu"),
            ("finops_carbon.sample", "finops_carbon"),
            ("mesh_federation.peer_check", "mesh_federation"),
            ("fleet_pq_ebpf.btf_probe", "fleet_pq_ebpf"),
            ("governance_iac.plan", "governance_iac"),
            ("chaos_gameday.netem_dry_run", "chaos_gameday"),
        ];

        for (op, expected_domain) in ops {
            let outcome = dispatch_v3v4_operation(op, &json!({ "dry_run": true }))
                .expect("expected Some for known v3/v4 prefix")
                .expect("expected Ok result");
            assert_eq!(outcome.status, "ready");
            assert!(!outcome.applied);
            assert_eq!(outcome.details["domain"], expected_domain);
            assert_eq!(outcome.details["operation"], op);
            assert_eq!(outcome.details["dry_run"], true);
            assert!(!outcome.logs.is_empty());
        }

        assert!(dispatch_v3v4_operation("site.apply", &json!({})).is_none());
        assert!(dispatch_v3v4_operation("unknown.op", &json!({})).is_none());
    }

    #[test]
    fn dispatch_rejects_empty_action() {
        let err = dispatch_v3v4_operation("edge_cloud.", &json!({}))
            .expect("prefix matches")
            .expect_err("empty action should error");
        assert!(err.contains("empty"));
    }
}

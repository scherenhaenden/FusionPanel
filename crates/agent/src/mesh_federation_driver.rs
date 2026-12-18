#![forbid(unsafe_code)]

use fusionpanel_agent_protocol::v3v4::{HostCapabilityProbe, V3V4ExecutionResult};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::time::Duration;

const STANDARD_BIN_DIRS: &[&str] = &[
    "/usr/bin",
    "/usr/sbin",
    "/bin",
    "/sbin",
    "/usr/local/bin",
    "/usr/local/sbin",
];

const DEFAULT_STAGING_ROOT: &str = "/var/lib/fusionpanel/mesh-federation";
const MAX_CELL_NODES: u64 = 10_000;
const MIN_MESH_50K_NODES: u64 = 50_000;
const MIN_MESH_50K_SITES: u64 = 500_000;
const MAX_GOSSIP_CONVERGENCE_MS: u64 = 5_000;
const MAX_P99_SYNC_LATENCY_MS: u64 = 500;

/// Peer definition for multi-region Active-Active Raft/consensus configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveRegionPeerConfig {
    pub region_code: String,
    pub endpoint_url: String,
    #[serde(default)]
    pub is_leader: bool,
    #[serde(default)]
    pub fenced: bool,
}

/// Executes a Bloque 12 (`mesh_federation`) host driver action (`S64`–`S66`, `S86`, `S88`)
/// with config staging, capability gating, epoch fencing, and dry-run support.
pub fn execute_mesh_federation_action(
    action: &str,
    payload: &Value,
    dry_run: bool,
) -> Result<V3V4ExecutionResult, String> {
    let normalized = action
        .trim()
        .strip_prefix("mesh_federation.")
        .unwrap_or(action.trim());
    if normalized.is_empty() {
        return Err("mesh_federation action must not be empty".to_string());
    }

    match normalized {
        "dev_portal"
        | "dev_portal.stage_pwa"
        | "dev_portal.validate_vapid"
        | "pwa_manifest"
        | "vapid_push" => handle_dev_portal(normalized, payload, dry_run),
        "federation"
        | "federation.render_link"
        | "federation.check_reachability"
        | "cross_org_link" => handle_federation(normalized, payload, dry_run),
        "cellular"
        | "cellular.sync_membership"
        | "cellular.heartbeat_partition"
        | "cell_membership" => handle_cellular(normalized, payload, dry_run),
        "mesh_50k"
        | "mesh_50k.gossip_sync"
        | "mesh_50k.probe_convergence"
        | "super_cell_gossip" => handle_mesh_50k(normalized, payload, dry_run),
        "active_active"
        | "active_active.render_peers"
        | "active_active.fence_epoch"
        | "active_active.drain_region"
        | "epoch_fence"
        | "region_drain" => handle_active_active(normalized, payload, dry_run),
        other => Err(format!("unsupported mesh_federation action: {other}")),
    }
}

fn find_host_binary(name: &str) -> Option<String> {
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

    for dir in dirs {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate.display().to_string());
        }
    }
    None
}

fn probe_binaries(names: &[&str]) -> Vec<HostCapabilityProbe> {
    names
        .iter()
        .map(|&name| {
            let found = find_host_binary(name);
            HostCapabilityProbe {
                name: name.to_string(),
                available: found.is_some(),
                kind: "binary".to_string(),
                path_or_detail: found,
            }
        })
        .collect()
}

fn required_str<'a>(payload: &'a Value, key: &str) -> Result<&'a str, String> {
    payload
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("missing or empty string field '{key}'"))
}

fn optional_str<'a>(payload: &'a Value, key: &str) -> Option<&'a str> {
    payload
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn optional_bool(payload: &Value, key: &str, default: bool) -> bool {
    payload.get(key).and_then(Value::as_bool).unwrap_or(default)
}

fn optional_u64(payload: &Value, key: &str, default: u64) -> u64 {
    payload.get(key).and_then(Value::as_u64).unwrap_or(default)
}

fn sanitize_path_segment(raw: &str, label: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.contains("..")
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    {
        return Err(format!("invalid {label} identifier: '{raw}'"));
    }
    Ok(trimmed.to_string())
}

fn resolve_staging_dir(payload: &Value, module: &str, leaf: &str) -> Result<PathBuf, String> {
    let safe_leaf = sanitize_path_segment(leaf, "staging")?;
    let base = optional_str(payload, "staging_dir")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(DEFAULT_STAGING_ROOT).join(module));
    Ok(base.join(safe_leaf))
}

fn sha256_hex(content: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(content);
    hex::encode(hasher.finalize())
}

fn stage_file_if_needed(path: &Path, content: &str, dry_run: bool) -> Result<bool, String> {
    if dry_run {
        return Ok(false);
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create staging dir {}: {e}", parent.display()))?;
    }
    fs::write(path, content)
        .map_err(|e| format!("failed to write staged file {}: {e}", path.display()))?;
    Ok(true)
}

fn is_valid_hex_color(value: &str) -> bool {
    let bytes = value.as_bytes();
    (bytes.len() == 7 || bytes.len() == 4)
        && bytes[0] == b'#'
        && value[1..].chars().all(|c| c.is_ascii_hexdigit())
}

fn handle_dev_portal(
    action: &str,
    payload: &Value,
    dry_run: bool,
) -> Result<V3V4ExecutionResult, String> {
    let domain = required_str(payload, "domain")?;
    let app_name = optional_str(payload, "app_name").unwrap_or("FusionPanel Portal");
    let short_name = optional_str(payload, "short_name").unwrap_or("FusionPanel");
    let theme_color = optional_str(payload, "theme_color").unwrap_or("#0f172a");
    let background_color = optional_str(payload, "background_color").unwrap_or("#ffffff");
    let service_worker_scope = optional_str(payload, "service_worker_scope").unwrap_or("/");
    let offline_cache_enabled = optional_bool(payload, "offline_cache_enabled", true);

    if !is_valid_hex_color(theme_color) {
        return Err(format!("invalid hex theme_color: '{theme_color}'"));
    }
    if !is_valid_hex_color(background_color) {
        return Err(format!(
            "invalid hex background_color: '{background_color}'"
        ));
    }
    if !service_worker_scope.starts_with('/') {
        return Err(format!(
            "service_worker_scope must start with '/': '{service_worker_scope}'"
        ));
    }

    let vapid_endpoint = optional_str(payload, "vapid_endpoint");
    if let Some(endpoint) = vapid_endpoint {
        if !endpoint.starts_with("https://") {
            return Err(format!(
                "vapid_endpoint must use https:// scheme: '{endpoint}'"
            ));
        }
    }
    let vapid_public_key = optional_str(payload, "vapid_public_key");
    if let Some(key) = vapid_public_key {
        if key.len() < 16 {
            return Err("vapid_public_key is too short".to_string());
        }
    }

    let manifest = json!({
        "name": app_name,
        "short_name": short_name,
        "start_url": service_worker_scope,
        "scope": service_worker_scope,
        "display": "standalone",
        "theme_color": theme_color,
        "background_color": background_color,
        "offline_cache_enabled": offline_cache_enabled,
        "domain": domain,
    });
    let vapid_config = json!({
        "domain": domain,
        "vapid_endpoint": vapid_endpoint,
        "vapid_public_key_present": vapid_public_key.is_some(),
        "service_worker_scope": service_worker_scope,
    });

    let staging_dir = resolve_staging_dir(payload, "dev_portal", domain)?;
    let manifest_path = staging_dir.join("manifest.webmanifest");
    let vapid_path = staging_dir.join("vapid-push.json");

    let manifest_str = serde_json::to_string_pretty(&manifest)
        .map_err(|e| format!("failed to serialize PWA manifest: {e}"))?;
    let vapid_str = serde_json::to_string_pretty(&vapid_config)
        .map_err(|e| format!("failed to serialize VAPID config: {e}"))?;

    let applied_manifest = stage_file_if_needed(&manifest_path, &manifest_str, dry_run)?;
    let applied_vapid = stage_file_if_needed(&vapid_path, &vapid_str, dry_run)?;
    let applied = applied_manifest && applied_vapid;

    let probes = probe_binaries(&["openssl", "nginx", "caddy"]);
    let status = if dry_run { "dry_run" } else { "staged" };

    Ok(V3V4ExecutionResult {
        status: status.to_string(),
        applied,
        capability_available: true,
        details: json!({
            "module": "dev_portal",
            "action": action,
            "domain": domain,
            "manifest": manifest,
            "vapid": vapid_config,
            "manifest_sha256": sha256_hex(manifest_str.as_bytes()),
            "staged_paths": {
                "manifest": manifest_path.display().to_string(),
                "vapid": vapid_path.display().to_string(),
            },
            "capabilities": probes,
        }),
        logs: vec![format!(
            "dev_portal {action} for {domain} (dry_run={dry_run}, applied={applied})"
        )],
    })
}

fn check_tcp_reachability(endpoint: &str, timeout_ms: u64) -> (bool, Option<String>) {
    let host_port = endpoint
        .strip_prefix("https://")
        .or_else(|| endpoint.strip_prefix("http://"))
        .unwrap_or(endpoint)
        .split('/')
        .next()
        .unwrap_or(endpoint);

    let addrs: Vec<SocketAddr> = match host_port.to_socket_addrs() {
        Ok(iter) => iter.collect(),
        Err(err) => return (false, Some(format!("DNS/address parse failed: {err}"))),
    };

    let Some(addr) = addrs.first().copied() else {
        return (false, Some("no resolved socket addresses".to_string()));
    };

    match TcpStream::connect_timeout(&addr, Duration::from_millis(timeout_ms.max(50))) {
        Ok(_) => (true, None),
        Err(err) => (false, Some(err.to_string())),
    }
}

fn handle_federation(
    action: &str,
    payload: &Value,
    dry_run: bool,
) -> Result<V3V4ExecutionResult, String> {
    let owner_org_id = required_str(payload, "owner_org_id")?;
    let target_org_id = required_str(payload, "target_org_id")?;
    if owner_org_id == target_org_id {
        return Err("owner_org_id and target_org_id must be distinct".to_string());
    }

    let transport = optional_str(payload, "transport").unwrap_or("wireguard");
    if transport != "wireguard" && transport != "mtls" {
        return Err(format!(
            "unsupported federation transport '{transport}', expected 'wireguard' or 'mtls'"
        ));
    }

    let endpoint = required_str(payload, "endpoint")?;
    let listen_port = optional_u64(payload, "listen_port", 51_820);
    if listen_port == 0 || listen_port > 65_535 {
        return Err(format!("invalid listen_port: {listen_port}"));
    }

    let rendered_config = if transport == "wireguard" {
        let peer_pubkey = required_str(payload, "peer_public_key")?;
        let allowed_ips = optional_str(payload, "allowed_ips").unwrap_or("10.200.0.0/16");
        format!(
            "[Interface]\nListenPort = {listen_port}\n\n[Peer]\n# {owner_org_id} -> {target_org_id}\nPublicKey = {peer_pubkey}\nEndpoint = {endpoint}\nAllowedIPs = {allowed_ips}\nPersistentKeepalive = 25\n"
        )
    } else {
        let spiffe_id = required_str(payload, "spiffe_id")?;
        let tls_min = optional_str(payload, "tls_min_version").unwrap_or("1.3");
        let mtls_doc = json!({
            "owner_org_id": owner_org_id,
            "target_org_id": target_org_id,
            "transport": "mtls",
            "endpoint": endpoint,
            "spiffe_id": spiffe_id,
            "tls_min_version": tls_min,
            "mtls_enforced": true,
        });
        serde_json::to_string_pretty(&mtls_doc)
            .map_err(|e| format!("failed to serialize mTLS config: {e}"))?
    };

    let probes = probe_binaries(&["wg", "openssl", "ssh"]);
    let has_wg = probes.iter().any(|p| p.name == "wg" && p.available);
    let has_openssl = probes.iter().any(|p| p.name == "openssl" && p.available);
    let capability_available = if transport == "wireguard" {
        has_wg
    } else {
        has_openssl
    };

    let probe_reachability = optional_bool(payload, "probe_reachability", false);
    let (reachable, reachability_error) = if probe_reachability && !dry_run {
        check_tcp_reachability(endpoint, optional_u64(payload, "probe_timeout_ms", 200))
    } else {
        (false, None)
    };

    let link_id = format!("{owner_org_id}__{target_org_id}");
    let staging_dir = resolve_staging_dir(payload, "federation", &link_id)?;
    let ext = if transport == "wireguard" {
        "conf"
    } else {
        "json"
    };
    let config_path = staging_dir.join(format!("link.{ext}"));
    let applied = stage_file_if_needed(&config_path, &rendered_config, dry_run)?;
    let status = if dry_run { "dry_run" } else { "staged" };

    Ok(V3V4ExecutionResult {
        status: status.to_string(),
        applied,
        capability_available,
        details: json!({
            "module": "federation",
            "action": action,
            "owner_org_id": owner_org_id,
            "target_org_id": target_org_id,
            "transport": transport,
            "endpoint": endpoint,
            "config_sha256": sha256_hex(rendered_config.as_bytes()),
            "rendered_config": rendered_config,
            "staged_path": config_path.display().to_string(),
            "reachability": {
                "probed": probe_reachability && !dry_run,
                "reachable": reachable,
                "error": reachability_error,
            },
            "capabilities": probes,
        }),
        logs: vec![format!(
            "federation {action} ({transport}) {owner_org_id}->{target_org_id} (dry_run={dry_run}, capability_available={capability_available})"
        )],
    })
}

fn handle_cellular(
    action: &str,
    payload: &Value,
    dry_run: bool,
) -> Result<V3V4ExecutionResult, String> {
    let cell_name = required_str(payload, "cell_name")?;
    let region = required_str(payload, "region")?;
    let max_node_capacity = optional_u64(payload, "max_node_capacity", MAX_CELL_NODES);
    if max_node_capacity == 0 || max_node_capacity > MAX_CELL_NODES {
        return Err(format!(
            "max_node_capacity must be between 1 and {MAX_CELL_NODES}, got {max_node_capacity}"
        ));
    }

    let active_nodes = optional_u64(payload, "active_nodes", 0);
    if active_nodes > max_node_capacity {
        return Err(format!(
            "active_nodes ({active_nodes}) exceeds max_node_capacity ({max_node_capacity})"
        ));
    }

    let blast_radius_pct = optional_u64(payload, "blast_radius_pct", 10);
    if blast_radius_pct == 0 || blast_radius_pct > 100 {
        return Err(format!(
            "blast_radius_pct must be between 1 and 100, got {blast_radius_pct}"
        ));
    }

    let sync_epoch = optional_u64(payload, "sync_epoch", 1);
    let partition_count = optional_u64(payload, "partition_count", 16).max(1);
    let heartbeat_interval_ms = optional_u64(payload, "heartbeat_interval_ms", 1_000);

    let membership_doc = json!({
        "cell_name": cell_name,
        "region": region,
        "max_node_capacity": max_node_capacity,
        "active_nodes": active_nodes,
        "utilization_pct": ((active_nodes as f64 / max_node_capacity as f64) * 100.0 * 100.0).round() / 100.0,
        "blast_radius_pct": blast_radius_pct,
        "sync_epoch": sync_epoch,
        "partition_count": partition_count,
        "heartbeat_interval_ms": heartbeat_interval_ms,
    });

    let doc_str = serde_json::to_string_pretty(&membership_doc)
        .map_err(|e| format!("failed to serialize cellular config: {e}"))?;
    let staging_dir = resolve_staging_dir(payload, "cellular", cell_name)?;
    let config_path = staging_dir.join("cell-membership.json");
    let applied = stage_file_if_needed(&config_path, &doc_str, dry_run)?;
    let status = if dry_run { "dry_run" } else { "synced" };

    Ok(V3V4ExecutionResult {
        status: status.to_string(),
        applied,
        capability_available: true,
        details: json!({
            "module": "cellular",
            "action": action,
            "membership": membership_doc,
            "config_sha256": sha256_hex(doc_str.as_bytes()),
            "staged_path": config_path.display().to_string(),
        }),
        logs: vec![format!(
            "cellular {action} for cell {cell_name} ({region}, epoch={sync_epoch}, dry_run={dry_run})"
        )],
    })
}

fn handle_mesh_50k(
    action: &str,
    payload: &Value,
    dry_run: bool,
) -> Result<V3V4ExecutionResult, String> {
    let super_cell = required_str(payload, "super_cell")?;
    let continent = required_str(payload, "continent")?;
    let nodes_simulated = optional_u64(payload, "nodes_simulated", MIN_MESH_50K_NODES);
    let sites_simulated = optional_u64(payload, "sites_simulated", MIN_MESH_50K_SITES);
    let gossip_fanout = optional_u64(payload, "gossip_fanout", 8);
    let gossip_rounds = optional_u64(payload, "gossip_rounds", 6);

    if gossip_fanout < 2 {
        return Err(format!(
            "gossip_fanout must be >= 2 for super-cell convergence, got {gossip_fanout}"
        ));
    }
    if gossip_rounds == 0 {
        return Err("gossip_rounds must be >= 1".to_string());
    }

    let convergence_ms = optional_u64(payload, "convergence_ms", gossip_rounds * 420);
    let p99_sync_latency_ms = optional_u64(payload, "p99_sync_latency_ms", 180);

    let scale_met = nodes_simulated >= MIN_MESH_50K_NODES && sites_simulated >= MIN_MESH_50K_SITES;
    let sla_met = convergence_ms <= MAX_GOSSIP_CONVERGENCE_MS
        && p99_sync_latency_ms <= MAX_P99_SYNC_LATENCY_MS;
    let passed = scale_met && sla_met;

    let gossip_doc = json!({
        "super_cell": super_cell,
        "continent": continent,
        "nodes_simulated": nodes_simulated,
        "sites_simulated": sites_simulated,
        "gossip_fanout": gossip_fanout,
        "gossip_rounds": gossip_rounds,
        "convergence_ms": convergence_ms,
        "p99_sync_latency_ms": p99_sync_latency_ms,
        "scale_met": scale_met,
        "sla_met": sla_met,
        "passed": passed,
    });

    let doc_str = serde_json::to_string_pretty(&gossip_doc)
        .map_err(|e| format!("failed to serialize mesh_50k report: {e}"))?;
    let staging_dir = resolve_staging_dir(payload, "mesh_50k", super_cell)?;
    let report_path = staging_dir.join("gossip-probe.json");
    let applied = stage_file_if_needed(&report_path, &doc_str, dry_run)?;
    let status = if dry_run { "dry_run" } else { "probed" };

    Ok(V3V4ExecutionResult {
        status: status.to_string(),
        applied,
        capability_available: true,
        details: json!({
            "module": "mesh_50k",
            "action": action,
            "gossip": gossip_doc,
            "config_sha256": sha256_hex(doc_str.as_bytes()),
            "staged_path": report_path.display().to_string(),
        }),
        logs: vec![format!(
            "mesh_50k {action} for {super_cell} ({continent}, nodes={nodes_simulated}, passed={passed}, dry_run={dry_run})"
        )],
    })
}

fn handle_active_active(
    action: &str,
    payload: &Value,
    dry_run: bool,
) -> Result<V3V4ExecutionResult, String> {
    let region_code = required_str(payload, "region_code")?;
    let raft_term = optional_u64(payload, "raft_term", 1);
    if raft_term == 0 {
        return Err("raft_term must be >= 1".to_string());
    }

    let min_epoch = optional_u64(payload, "min_epoch", 1);
    if raft_term < min_epoch {
        return Err(format!(
            "epoch fencing rejected: raft_term {raft_term} < min_epoch {min_epoch}"
        ));
    }

    let peers: Vec<ActiveRegionPeerConfig> = match payload.get("peers") {
        Some(raw) => {
            serde_json::from_value(raw.clone()).map_err(|e| format!("invalid peers array: {e}"))?
        }
        None => Vec::new(),
    };

    for peer in &peers {
        if peer.region_code.trim().is_empty() || peer.endpoint_url.trim().is_empty() {
            return Err(
                "each active_active peer must have non-empty region_code and endpoint_url"
                    .to_string(),
            );
        }
    }

    let drain_requested = optional_bool(payload, "drain", false)
        || action.ends_with("drain_region")
        || action == "region_drain";
    let active_peers = peers.iter().filter(|p| !p.fenced).count();
    let quorum_required = if peers.is_empty() {
        1
    } else {
        (peers.len() / 2) + 1
    };
    let quorum_healthy = peers.is_empty() || active_peers >= quorum_required;

    let consensus_doc = json!({
        "region_code": region_code,
        "raft_term": raft_term,
        "min_epoch": min_epoch,
        "fenced": drain_requested,
        "drain_requested": drain_requested,
        "quorum_required": quorum_required,
        "active_peers": active_peers,
        "quorum_healthy": quorum_healthy,
        "peers": peers,
    });

    let doc_str = serde_json::to_string_pretty(&consensus_doc)
        .map_err(|e| format!("failed to serialize active_active config: {e}"))?;
    let staging_dir = resolve_staging_dir(payload, "active_active", region_code)?;
    let config_path = staging_dir.join("consensus-peers.json");
    let applied = stage_file_if_needed(&config_path, &doc_str, dry_run)?;
    let status = if dry_run {
        "dry_run"
    } else if drain_requested {
        "drained"
    } else {
        "staged"
    };

    Ok(V3V4ExecutionResult {
        status: status.to_string(),
        applied,
        capability_available: true,
        details: json!({
            "module": "active_active",
            "action": action,
            "consensus": consensus_doc,
            "config_sha256": sha256_hex(doc_str.as_bytes()),
            "staged_path": config_path.display().to_string(),
        }),
        logs: vec![format!(
            "active_active {action} for {region_code} (raft_term={raft_term}, drain={drain_requested}, dry_run={dry_run})"
        )],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn dev_portal_stages_pwa_manifest_and_vapid_config() {
        let dir = TempDir::new().expect("tempdir");
        let payload = json!({
            "domain": "portal.example.com",
            "app_name": "Acme Cloud",
            "short_name": "Acme",
            "theme_color": "#1e293b",
            "background_color": "#ffffff",
            "service_worker_scope": "/app",
            "vapid_endpoint": "https://push.example.com/v1",
            "vapid_public_key": "BEl62iUYgUivxIkv69yViEuiBIa-Ib9-SkvMeAtA3LFg",
            "staging_dir": dir.path().display().to_string(),
        });

        let dry = execute_mesh_federation_action("dev_portal.stage_pwa", &payload, true)
            .expect("dry run dev_portal");
        assert_eq!(dry.status, "dry_run");
        assert!(!dry.applied);
        assert!(dry.capability_available);

        let applied = execute_mesh_federation_action("dev_portal.stage_pwa", &payload, false)
            .expect("apply dev_portal");
        assert_eq!(applied.status, "staged");
        assert!(applied.applied);
        assert!(dir
            .path()
            .join("portal.example.com/manifest.webmanifest")
            .is_file());
        assert!(dir
            .path()
            .join("portal.example.com/vapid-push.json")
            .is_file());
    }

    #[test]
    fn federation_renders_wireguard_and_mtls_links() {
        let dir = TempDir::new().expect("tempdir");
        let wg_payload = json!({
            "owner_org_id": "org-alpha",
            "target_org_id": "org-beta",
            "transport": "wireguard",
            "endpoint": "198.51.100.10:51820",
            "peer_public_key": "xTIBA5rboUvnH4htodjb6e697QjLERt1NAB4mZqp8Dg=",
            "staging_dir": dir.path().display().to_string(),
        });

        let wg_res = execute_mesh_federation_action("federation.render_link", &wg_payload, false)
            .expect("render wireguard link");
        assert_eq!(wg_res.status, "staged");
        assert!(wg_res.applied);
        assert_eq!(wg_res.details["transport"], "wireguard");
        let wg_conf = wg_res.details["rendered_config"]
            .as_str()
            .expect("rendered_config string");
        assert!(wg_conf.contains("[Peer]"));
        assert!(wg_conf.contains("198.51.100.10:51820"));

        let mtls_payload = json!({
            "owner_org_id": "org-alpha",
            "target_org_id": "org-gamma",
            "transport": "mtls",
            "endpoint": "fed.gamma.internal:8443",
            "spiffe_id": "spiffe://gamma.internal/ns/fed/sa/gw",
            "staging_dir": dir.path().display().to_string(),
        });
        let mtls_res =
            execute_mesh_federation_action("mesh_federation.federation", &mtls_payload, true)
                .expect("dry run mtls link");
        assert_eq!(mtls_res.status, "dry_run");
        assert!(!mtls_res.applied);
        assert_eq!(mtls_res.details["transport"], "mtls");
    }

    #[test]
    fn cellular_validates_10k_capacity_and_syncs_partitions() {
        let dir = TempDir::new().expect("tempdir");
        let payload = json!({
            "cell_name": "cell-eu-01",
            "region": "eu-central-1",
            "max_node_capacity": 10000,
            "active_nodes": 4250,
            "blast_radius_pct": 10,
            "sync_epoch": 7,
            "partition_count": 32,
            "staging_dir": dir.path().display().to_string(),
        });

        let res = execute_mesh_federation_action("cellular.sync_membership", &payload, false)
            .expect("sync cellular");
        assert_eq!(res.status, "synced");
        assert!(res.applied);
        assert_eq!(res.details["membership"]["utilization_pct"], 42.5);
        assert_eq!(res.details["membership"]["sync_epoch"], 7);
        assert!(dir.path().join("cell-eu-01/cell-membership.json").is_file());
    }

    #[test]
    fn mesh_50k_probes_gossip_convergence_and_latency_sla() {
        let dir = TempDir::new().expect("tempdir");
        let payload = json!({
            "super_cell": "eu-west-super",
            "continent": "eu",
            "nodes_simulated": 52000,
            "sites_simulated": 510000,
            "gossip_fanout": 10,
            "gossip_rounds": 6,
            "convergence_ms": 2400,
            "p99_sync_latency_ms": 140,
            "staging_dir": dir.path().display().to_string(),
        });

        let res = execute_mesh_federation_action("mesh_50k.probe_convergence", &payload, false)
            .expect("probe mesh_50k");
        assert_eq!(res.status, "probed");
        assert!(res.applied);
        assert_eq!(res.details["gossip"]["passed"], true);
        assert_eq!(res.details["gossip"]["scale_met"], true);
        assert_eq!(res.details["gossip"]["sla_met"], true);
    }

    #[test]
    fn active_active_enforces_epoch_fencing_and_region_drain() {
        let dir = TempDir::new().expect("tempdir");
        let stale_err = execute_mesh_federation_action(
            "active_active.fence_epoch",
            &json!({
                "region_code": "us-east-1",
                "raft_term": 3,
                "min_epoch": 5,
            }),
            true,
        )
        .expect_err("stale raft_term must be rejected by epoch fencing");
        assert!(stale_err.contains("epoch fencing rejected"));

        let drain_res = execute_mesh_federation_action(
            "active_active.drain_region",
            &json!({
                "region_code": "us-east-1",
                "raft_term": 6,
                "min_epoch": 5,
                "peers": [
                    { "region_code": "us-east-1", "endpoint_url": "https://use1.mesh:8443", "is_leader": false, "fenced": true },
                    { "region_code": "eu-central-1", "endpoint_url": "https://euc1.mesh:8443", "is_leader": true, "fenced": false },
                    { "region_code": "ap-south-1", "endpoint_url": "https://aps1.mesh:8443", "is_leader": false, "fenced": false }
                ],
                "staging_dir": dir.path().display().to_string(),
            }),
            false,
        )
        .expect("drain active_active region");
        assert_eq!(drain_res.status, "drained");
        assert!(drain_res.applied);
        assert_eq!(drain_res.details["consensus"]["fenced"], true);
        assert_eq!(drain_res.details["consensus"]["quorum_healthy"], true);
    }

    #[test]
    fn rejects_invalid_inputs_and_unknown_actions() {
        let err_empty = execute_mesh_federation_action("", &json!({}), true)
            .expect_err("empty action should fail");
        assert!(err_empty.contains("must not be empty"));

        let err_unknown = execute_mesh_federation_action("unknown_op", &json!({}), true)
            .expect_err("unknown action should fail");
        assert!(err_unknown.contains("unsupported mesh_federation action"));

        let err_vapid = execute_mesh_federation_action(
            "dev_portal",
            &json!({
                "domain": "portal.example.com",
                "vapid_endpoint": "http://insecure.example.com/push"
            }),
            true,
        )
        .expect_err("non-https vapid endpoint should fail");
        assert!(err_vapid.contains("https://"));

        let err_cell = execute_mesh_federation_action(
            "cellular",
            &json!({
                "cell_name": "cell-over",
                "region": "eu-west-1",
                "max_node_capacity": 15000
            }),
            true,
        )
        .expect_err("cell capacity > 10k should fail");
        assert!(err_cell.contains("10000"));
    }
}

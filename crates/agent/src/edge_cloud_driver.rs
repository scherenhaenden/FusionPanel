#![forbid(unsafe_code)]

use crate::executor::{CommandExecutor, CommandRequest};
use fusionpanel_agent_protocol::v3v4::{HostCapabilityProbe, V3V4ExecutionResult};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::fs;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const STANDARD_BIN_DIRS: &[&str] = &[
    "/usr/bin",
    "/usr/sbin",
    "/bin",
    "/sbin",
    "/usr/local/bin",
    "/usr/local/sbin",
];

const DEFAULT_STAGING_ROOT: &str = "/var/lib/fusionpanel/edge-cloud";
const DEFAULT_CMD_TIMEOUT_SECS: u64 = 15;

/// Structured specification of a host command to validate, probe, or apply an edge-cloud action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EdgeCommandSpec {
    pub cmd: String,
    pub args: Vec<String>,
    pub timeout_secs: u64,
}

impl EdgeCommandSpec {
    fn new(cmd: impl Into<String>, args: Vec<String>) -> Self {
        Self {
            cmd: cmd.into(),
            args,
            timeout_secs: DEFAULT_CMD_TIMEOUT_SECS,
        }
    }

    fn to_request(&self) -> CommandRequest {
        CommandRequest {
            cmd: self.cmd.clone(),
            args: self.args.clone(),
            envs: HashMap::new(),
            timeout: Duration::from_secs(self.timeout_secs),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct CommandOutcomeSummary {
    cmd: String,
    args: Vec<String>,
    executed: bool,
    exit_code: Option<i32>,
    timeout: bool,
    stdout: String,
    stderr: String,
}

/// Geo-DNS target POP endpoint definition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeoDnsTargetSpec {
    pub pop_id: String,
    pub region: String,
    pub endpoint_ip: String,
    pub weight: u32,
    #[serde(default)]
    pub fallback: bool,
}

/// Payload for `edge_cloud.geo_dns` operations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeoDnsPayload {
    pub fqdn: String,
    #[serde(default = "default_geo_mode")]
    pub mode: String,
    #[serde(default = "default_ttl")]
    pub ttl: u32,
    pub targets: Vec<GeoDnsTargetSpec>,
    #[serde(default = "default_probe_resolver")]
    pub probe_resolver: String,
    pub staging_dir: Option<String>,
}

fn default_geo_mode() -> String {
    "weighted_healthy".to_string()
}

fn default_ttl() -> u32 {
    60
}

fn default_probe_resolver() -> String {
    "127.0.0.1".to_string()
}

/// Payload for `edge_cloud.zero_trust` operations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZeroTrustPayload {
    pub spiffe_id: String,
    pub trust_domain: String,
    #[serde(default = "default_true")]
    pub mtls_enforced: bool,
    #[serde(default = "default_bastion_user")]
    pub bastion_user: String,
    #[serde(default = "default_bastion_ttl")]
    pub bastion_ttl_seconds: u32,
    pub ssh_public_key: Option<String>,
    #[serde(default = "default_sshd_config_path")]
    pub sshd_config_path: String,
    pub staging_dir: Option<String>,
}

fn default_true() -> bool {
    true
}

fn default_bastion_user() -> String {
    "ops".to_string()
}

fn default_bastion_ttl() -> u32 {
    3600
}

fn default_sshd_config_path() -> String {
    "/etc/ssh/sshd_config".to_string()
}

/// Payload for `edge_cloud.object_storage` operations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObjectStoragePayload {
    pub bucket_name: String,
    #[serde(default = "default_object_driver")]
    pub driver: String,
    pub region: String,
    pub worm_retention_days: u32,
    pub lifecycle_expire_days: Option<u32>,
    #[serde(default = "default_true")]
    pub versioning_enabled: bool,
    pub restic_repo: Option<String>,
    pub staging_dir: Option<String>,
}

fn default_object_driver() -> String {
    "minio".to_string()
}

/// Payload for `edge_cloud.compliance_auto` operations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComplianceAutoPayload {
    pub framework: String,
    #[serde(default)]
    pub control_ids: Vec<String>,
    #[serde(default = "default_true")]
    pub require_sshd_hardening: bool,
    #[serde(default = "default_check_services")]
    pub check_services: Vec<String>,
}

fn default_check_services() -> Vec<String> {
    vec![
        "ssh".to_string(),
        "systemd-journald".to_string(),
        "auditd".to_string(),
    ]
}

/// Payload for `edge_cloud.baremetal` operations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BaremetalPayload {
    pub profile_name: String,
    pub hostname: String,
    pub mac_address: Option<String>,
    pub provision_format: String,
    pub image_uri: String,
    pub sha256: String,
    #[serde(default = "default_slot_a")]
    pub active_slot: String,
    #[serde(default)]
    pub ssh_authorized_keys: Vec<String>,
    pub staging_dir: Option<String>,
}

fn default_slot_a() -> String {
    "A".to_string()
}

/// Payload for `edge_cloud.sovereign_edge` operations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SovereignEdgePayload {
    pub pop_code: String,
    pub region: String,
    pub allowed_jurisdictions: Vec<String>,
    pub data_jurisdiction: String,
    #[serde(default = "default_pop_state")]
    pub state: String,
    #[serde(default)]
    pub pending_mutations: u64,
    #[serde(default)]
    pub last_synced_revision: u64,
    #[serde(default = "default_autonomous_ttl")]
    pub autonomous_ttl_seconds: u64,
}

fn default_pop_state() -> String {
    "connected".to_string()
}

fn default_autonomous_ttl() -> u64 {
    3600
}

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

fn probe_binaries(names: &[&str]) -> Vec<HostCapabilityProbe> {
    let dirs = binary_search_dirs();
    names
        .iter()
        .map(|name| {
            let found = dirs
                .iter()
                .map(|dir| dir.join(name))
                .find(|candidate| candidate.is_file())
                .map(|path| path.display().to_string());
            HostCapabilityProbe {
                name: (*name).to_string(),
                available: found.is_some(),
                kind: "binary".to_string(),
                path_or_detail: found,
            }
        })
        .collect()
}

fn probe_file(name: &str, path: &str) -> HostCapabilityProbe {
    let exists = Path::new(path).exists();
    HostCapabilityProbe {
        name: name.to_string(),
        available: exists,
        kind: "file".to_string(),
        path_or_detail: exists.then(|| path.to_string()),
    }
}

fn resolve_staging_dir(override_dir: Option<&str>, module: &str) -> PathBuf {
    if let Some(dir) = override_dir.filter(|s| !s.trim().is_empty()) {
        return PathBuf::from(dir);
    }
    if let Ok(root) = std::env::var("FUSIONPANEL_EDGE_STAGING_DIR") {
        if !root.trim().is_empty() {
            return PathBuf::from(root).join(module);
        }
    }
    PathBuf::from(DEFAULT_STAGING_ROOT).join(module)
}

fn write_staged_file(dir: &Path, filename: &str, content: &str) -> Result<PathBuf, String> {
    fs::create_dir_all(dir)
        .map_err(|e| format!("failed to create staging dir {}: {e}", dir.display()))?;
    let target = dir.join(filename);
    fs::write(&target, content)
        .map_err(|e| format!("failed to write staged file {}: {e}", target.display()))?;
    Ok(target)
}

fn sha256_hex(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    hex::encode(hasher.finalize())
}

fn run_command_sync(spec: &EdgeCommandSpec) -> CommandOutcomeSummary {
    match Command::new(&spec.cmd).args(&spec.args).output() {
        Ok(out) => CommandOutcomeSummary {
            cmd: spec.cmd.clone(),
            args: spec.args.clone(),
            executed: true,
            exit_code: out.status.code(),
            timeout: false,
            stdout: String::from_utf8_lossy(&out.stdout).trim().to_string(),
            stderr: String::from_utf8_lossy(&out.stderr).trim().to_string(),
        },
        Err(err) => CommandOutcomeSummary {
            cmd: spec.cmd.clone(),
            args: spec.args.clone(),
            executed: false,
            exit_code: None,
            timeout: false,
            stdout: String::new(),
            stderr: err.to_string(),
        },
    }
}

async fn run_command_async(spec: &EdgeCommandSpec) -> CommandOutcomeSummary {
    let req = spec.to_request();
    match CommandExecutor::execute(&req).await {
        Ok(res) => CommandOutcomeSummary {
            cmd: spec.cmd.clone(),
            args: spec.args.clone(),
            executed: true,
            exit_code: res.exit_code,
            timeout: res.timeout,
            stdout: String::from_utf8_lossy(&res.stdout).trim().to_string(),
            stderr: String::from_utf8_lossy(&res.stderr).trim().to_string(),
        },
        Err(err) => CommandOutcomeSummary {
            cmd: spec.cmd.clone(),
            args: spec.args.clone(),
            executed: false,
            exit_code: None,
            timeout: false,
            stdout: String::new(),
            stderr: err.to_string(),
        },
    }
}

fn is_binary_available(probes: &[HostCapabilityProbe], name: &str) -> bool {
    probes.iter().any(|p| p.name == name && p.available)
}

fn parse_module_action(action: &str) -> Result<(&str, Option<&str>), String> {
    let trimmed = action.trim();
    if trimmed.is_empty() {
        return Err("edge_cloud action must not be empty".to_string());
    }
    match trimmed.split_once('.') {
        Some((module, sub)) if !sub.trim().is_empty() => Ok((module, Some(sub))),
        Some((_, _)) => Err(format!(
            "invalid edge_cloud action '{trimmed}': empty sub-action"
        )),
        None => Ok((trimmed, None)),
    }
}

fn validate_fqdn(fqdn: &str) -> Result<(), String> {
    let trimmed = fqdn.trim().trim_end_matches('.');
    if trimmed.is_empty() || trimmed.len() > 253 || trimmed.contains(' ') || trimmed.contains("..")
    {
        return Err(format!("invalid geo_dns fqdn '{fqdn}'"));
    }
    Ok(())
}

fn validate_bucket_name(name: &str) -> Result<(), String> {
    let valid_len = (3..=63).contains(&name.len());
    let valid_chars = name
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'.');
    if !valid_len
        || !valid_chars
        || name.contains("..")
        || name.starts_with('-')
        || name.ends_with('-')
    {
        return Err(format!("invalid object_storage bucket_name '{name}'"));
    }
    Ok(())
}

fn validate_mac_address(mac: &str) -> Result<(), String> {
    let parts: Vec<&str> = mac.split(':').collect();
    let valid = parts.len() == 6
        && parts
            .iter()
            .all(|p| p.len() == 2 && p.bytes().all(|b| b.is_ascii_hexdigit()));
    if !valid {
        return Err(format!("invalid baremetal mac_address '{mac}'"));
    }
    Ok(())
}

fn validate_sha256_hex(digest: &str) -> Result<(), String> {
    if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("baremetal sha256 must be a 64-character hex digest".to_string());
    }
    Ok(())
}

struct PreparedExecution {
    module: &'static str,
    sub_action: String,
    capabilities: Vec<HostCapabilityProbe>,
    commands: Vec<EdgeCommandSpec>,
    details: Value,
    staged_files: Vec<(String, String)>,
    staging_dir: Option<PathBuf>,
    requires_any_binary: bool,
}

fn prepare_geo_dns(sub_action: Option<&str>, payload: &Value) -> Result<PreparedExecution, String> {
    let req: GeoDnsPayload = serde_json::from_value(payload.clone())
        .map_err(|e| format!("invalid geo_dns payload: {e}"))?;
    validate_fqdn(&req.fqdn)?;
    if !matches!(
        req.mode.as_str(),
        "weighted_healthy" | "lowest_latency" | "primary_with_fallback"
    ) {
        return Err(format!("unsupported geo_dns mode '{}'", req.mode));
    }
    if req.targets.is_empty() {
        return Err("geo_dns targets must not be empty".to_string());
    }
    for target in &req.targets {
        if target.pop_id.trim().is_empty() || target.region.trim().is_empty() {
            return Err("geo_dns target pop_id and region must not be empty".to_string());
        }
        target.endpoint_ip.parse::<IpAddr>().map_err(|_| {
            format!(
                "invalid geo_dns target endpoint_ip '{}'",
                target.endpoint_ip
            )
        })?;
    }
    req.probe_resolver
        .parse::<IpAddr>()
        .map_err(|_| format!("invalid geo_dns probe_resolver '{}'", req.probe_resolver))?;

    let fqdn = req.fqdn.trim_end_matches('.');
    let mut zone = String::new();
    let _ = writeln!(zone, "$ORIGIN {fqdn}.");
    let _ = writeln!(zone, "$TTL {}", req.ttl);
    let _ = writeln!(
        zone,
        "@ IN SOA ns1.{fqdn}. hostmaster.{fqdn}. ( 2026121801 3600 900 604800 300 )"
    );
    let _ = writeln!(zone, "@ IN NS ns1.{fqdn}.");
    for target in &req.targets {
        let ip: IpAddr = target
            .endpoint_ip
            .parse()
            .map_err(|_| "invalid target IP".to_string())?;
        let rr_type = if ip.is_ipv4() { "A" } else { "AAAA" };
        let _ = writeln!(
            zone,
            "; pop={} region={} weight={} fallback={}",
            target.pop_id, target.region, target.weight, target.fallback
        );
        let _ = writeln!(zone, "@ {} IN {} {}", req.ttl, rr_type, target.endpoint_ip);
    }

    let staging_dir = resolve_staging_dir(req.staging_dir.as_deref(), "geo_dns");
    let zone_filename = format!("{fqdn}.zone");
    let corefile_filename = "Corefile".to_string();
    let zone_path = staging_dir.join(&zone_filename);
    let corefile_path = staging_dir.join(&corefile_filename);
    let corefile = format!(
        "{fqdn}:53 {{\n    file {}\n    health :8080\n    ready :8181\n    reload 10s\n}}\n",
        zone_path.display()
    );

    let commands = vec![
        EdgeCommandSpec::new(
            "coredns",
            vec![
                "-conf".to_string(),
                corefile_path.display().to_string(),
                "-validate".to_string(),
            ],
        ),
        EdgeCommandSpec::new(
            "dig",
            vec![
                format!("@{}", req.probe_resolver),
                fqdn.to_string(),
                "A".to_string(),
                "+short".to_string(),
                "+time=2".to_string(),
                "+tries=1".to_string(),
            ],
        ),
    ];

    let capabilities = probe_binaries(&["coredns", "dig"]);

    Ok(PreparedExecution {
        module: "geo_dns",
        sub_action: sub_action.unwrap_or("sync_and_probe").to_string(),
        capabilities,
        commands,
        details: json!({
            "fqdn": fqdn,
            "mode": req.mode,
            "target_count": req.targets.len(),
            "zone_file": zone,
            "corefile": corefile,
        }),
        staged_files: vec![(zone_filename, zone), (corefile_filename, corefile)],
        staging_dir: Some(staging_dir),
        requires_any_binary: true,
    })
}

fn prepare_zero_trust(
    sub_action: Option<&str>,
    payload: &Value,
) -> Result<PreparedExecution, String> {
    let req: ZeroTrustPayload = serde_json::from_value(payload.clone())
        .map_err(|e| format!("invalid zero_trust payload: {e}"))?;
    if req.trust_domain.trim().is_empty() {
        return Err("zero_trust trust_domain must not be empty".to_string());
    }
    let expected_prefix = format!("spiffe://{}/", req.trust_domain.trim());
    if !req.spiffe_id.starts_with(&expected_prefix) || req.spiffe_id.len() <= expected_prefix.len()
    {
        return Err(format!(
            "zero_trust spiffe_id '{}' must start with '{}'",
            req.spiffe_id, expected_prefix
        ));
    }
    if req.bastion_ttl_seconds == 0 || req.bastion_ttl_seconds > 86_400 {
        return Err("zero_trust bastion_ttl_seconds must be between 1 and 86400".to_string());
    }
    if req.bastion_user.trim().is_empty() {
        return Err("zero_trust bastion_user must not be empty".to_string());
    }

    let staging_dir = resolve_staging_dir(req.staging_dir.as_deref(), "zero_trust");
    let mut staged_files = Vec::new();
    let mut commands = vec![EdgeCommandSpec::new(
        "sshd",
        vec![
            "-T".to_string(),
            "-f".to_string(),
            req.sshd_config_path.clone(),
        ],
    )];

    if let Some(pubkey) = req.ssh_public_key.as_ref().filter(|s| !s.trim().is_empty()) {
        let pubkey_file = "bastion_ephemeral.pub".to_string();
        let pubkey_path = staging_dir.join(&pubkey_file);
        commands.push(EdgeCommandSpec::new(
            "ssh-keygen",
            vec![
                "-l".to_string(),
                "-f".to_string(),
                pubkey_path.display().to_string(),
            ],
        ));
        staged_files.push((pubkey_file, format!("{pubkey}\n")));
    }

    let capabilities = probe_binaries(&["ssh-keygen", "sshd"]);

    Ok(PreparedExecution {
        module: "zero_trust",
        sub_action: sub_action.unwrap_or("validate_bundle").to_string(),
        capabilities,
        commands,
        details: json!({
            "spiffe_id": req.spiffe_id,
            "trust_domain": req.trust_domain,
            "mtls_enforced": req.mtls_enforced,
            "bastion_user": req.bastion_user,
            "bastion_ttl_seconds": req.bastion_ttl_seconds,
            "sshd_config_path": req.sshd_config_path,
        }),
        staged_files,
        staging_dir: Some(staging_dir),
        requires_any_binary: true,
    })
}

fn prepare_object_storage(
    sub_action: Option<&str>,
    payload: &Value,
) -> Result<PreparedExecution, String> {
    let req: ObjectStoragePayload = serde_json::from_value(payload.clone())
        .map_err(|e| format!("invalid object_storage payload: {e}"))?;
    validate_bucket_name(&req.bucket_name)?;
    if !matches!(req.driver.as_str(), "minio" | "ceph_rgw") {
        return Err(format!(
            "unsupported object_storage driver '{}'",
            req.driver
        ));
    }
    if req.region.trim().is_empty() {
        return Err("object_storage region must not be empty".to_string());
    }
    if req.worm_retention_days == 0 {
        return Err("object_storage worm_retention_days must be >= 1".to_string());
    }
    if !req.versioning_enabled {
        return Err(
            "object_storage versioning_enabled must be true for WORM object lock".to_string(),
        );
    }
    if let Some(expire_days) = req.lifecycle_expire_days {
        if expire_days < req.worm_retention_days {
            return Err(format!(
                "object_storage lifecycle_expire_days ({expire_days}) cannot be less than worm_retention_days ({})",
                req.worm_retention_days
            ));
        }
    }

    let worm_policy = json!({
        "bucket": req.bucket_name,
        "driver": req.driver,
        "region": req.region,
        "object_lock_enabled": true,
        "rule": {
            "default_retention": {
                "mode": "COMPLIANCE",
                "days": req.worm_retention_days,
            }
        },
        "versioning": "Enabled",
        "lifecycle_rules": req.lifecycle_expire_days.map(|days| vec![json!({
            "id": "worm-post-retention-expire",
            "status": "Enabled",
            "expiration_days": days
        })]).unwrap_or_default(),
    });
    let policy_pretty =
        serde_json::to_string_pretty(&worm_policy).map_err(|e| format!("serialize policy: {e}"))?;

    let mut commands = Vec::new();
    if let Some(repo) = req.restic_repo.as_ref().filter(|s| !s.trim().is_empty()) {
        commands.push(EdgeCommandSpec::new(
            "restic",
            vec![
                "-r".to_string(),
                repo.clone(),
                "check".to_string(),
                "--read-data-subset=1%".to_string(),
            ],
        ));
    } else {
        commands.push(EdgeCommandSpec::new("restic", vec!["version".to_string()]));
    }

    let staging_dir = resolve_staging_dir(req.staging_dir.as_deref(), "object_storage");
    let policy_filename = format!("{}-worm-policy.json", req.bucket_name);
    let capabilities = probe_binaries(&["restic"]);

    Ok(PreparedExecution {
        module: "object_storage",
        sub_action: sub_action.unwrap_or("stage_worm_policy").to_string(),
        capabilities,
        commands,
        details: json!({
            "bucket_name": req.bucket_name,
            "driver": req.driver,
            "worm_policy": worm_policy,
        }),
        staged_files: vec![(policy_filename, policy_pretty)],
        staging_dir: Some(staging_dir),
        requires_any_binary: false,
    })
}

fn prepare_compliance_auto(
    sub_action: Option<&str>,
    payload: &Value,
) -> Result<PreparedExecution, String> {
    let req: ComplianceAutoPayload = serde_json::from_value(payload.clone())
        .map_err(|e| format!("invalid compliance_auto payload: {e}"))?;
    let framework = req.framework.to_ascii_lowercase();
    if !matches!(
        framework.as_str(),
        "cis" | "soc2" | "iso27001" | "gdpr" | "hipaa"
    ) {
        return Err(format!(
            "unsupported compliance_auto framework '{}'",
            req.framework
        ));
    }

    let mut commands = Vec::new();
    for svc in &req.check_services {
        if !svc.trim().is_empty() {
            commands.push(EdgeCommandSpec::new(
                "systemctl",
                vec!["is-active".to_string(), svc.clone()],
            ));
        }
    }
    if req.require_sshd_hardening {
        commands.push(EdgeCommandSpec::new("sshd", vec!["-T".to_string()]));
    }

    let mut capabilities = probe_binaries(&["systemctl", "sshd"]);
    capabilities.push(probe_file("os-release", "/etc/os-release"));

    let os_release = read_os_release();

    Ok(PreparedExecution {
        module: "compliance_auto",
        sub_action: sub_action.unwrap_or("collect_posture").to_string(),
        capabilities,
        commands,
        details: json!({
            "framework": framework,
            "control_ids": req.control_ids,
            "check_services": req.check_services,
            "require_sshd_hardening": req.require_sshd_hardening,
            "os_release": os_release,
        }),
        staged_files: Vec::new(),
        staging_dir: None,
        requires_any_binary: false,
    })
}

fn read_os_release() -> Value {
    let Ok(raw) = fs::read_to_string("/etc/os-release") else {
        return json!({ "present": false });
    };
    let mut map = serde_json::Map::new();
    map.insert("present".to_string(), json!(true));
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            if matches!(k, "ID" | "VERSION_ID" | "PRETTY_NAME" | "NAME") {
                map.insert(
                    k.to_ascii_lowercase(),
                    json!(v.trim_matches('"').to_string()),
                );
            }
        }
    }
    Value::Object(map)
}

fn prepare_baremetal(
    sub_action: Option<&str>,
    payload: &Value,
) -> Result<PreparedExecution, String> {
    let req: BaremetalPayload = serde_json::from_value(payload.clone())
        .map_err(|e| format!("invalid baremetal payload: {e}"))?;
    if req.profile_name.trim().is_empty() || req.hostname.trim().is_empty() {
        return Err("baremetal profile_name and hostname must not be empty".to_string());
    }
    if req.image_uri.trim().is_empty() {
        return Err("baremetal image_uri must not be empty".to_string());
    }
    validate_sha256_hex(&req.sha256)?;
    if let Some(mac) = req.mac_address.as_deref() {
        validate_mac_address(mac)?;
    }
    if !matches!(req.provision_format.as_str(), "cloud_init" | "ignition") {
        return Err(format!(
            "unsupported baremetal provision_format '{}'",
            req.provision_format
        ));
    }
    if !matches!(req.active_slot.as_str(), "A" | "B") {
        return Err(format!(
            "invalid baremetal active_slot '{}': expected 'A' or 'B'",
            req.active_slot
        ));
    }

    let rollback_slot = if req.active_slot == "A" { "B" } else { "A" };
    let staging_dir = resolve_staging_dir(req.staging_dir.as_deref(), "baremetal");

    let (userdata_filename, rendered_userdata, commands) = if req.provision_format == "cloud_init" {
        let mut yaml = String::new();
        let _ = writeln!(yaml, "#cloud-config");
        let _ = writeln!(yaml, "hostname: {}", req.hostname);
        let _ = writeln!(yaml, "manage_etc_hosts: true");
        if !req.ssh_authorized_keys.is_empty() {
            let _ = writeln!(yaml, "ssh_authorized_keys:");
            for key in &req.ssh_authorized_keys {
                let _ = writeln!(yaml, "  - {key}");
            }
        }
        let filename = format!("{}-cloud-init.yaml", req.hostname);
        let staged_path = staging_dir.join(&filename);
        let cmds = vec![EdgeCommandSpec::new(
            "cloud-init",
            vec![
                "schema".to_string(),
                "--config-file".to_string(),
                staged_path.display().to_string(),
            ],
        )];
        (filename, yaml, cmds)
    } else {
        let ignition = json!({
            "ignition": { "version": "3.4.0" },
            "storage": {
                "files": [{
                    "path": "/etc/hostname",
                    "mode": 420,
                    "contents": {
                        "source": format!("data:,{}", req.hostname)
                    }
                }]
            },
            "passwd": {
                "users": [{
                    "name": "core",
                    "sshAuthorizedKeys": req.ssh_authorized_keys,
                }]
            }
        });
        let rendered = serde_json::to_string_pretty(&ignition)
            .map_err(|e| format!("serialize ignition: {e}"))?;
        let filename = format!("{}-ignition.json", req.hostname);
        (filename, rendered, Vec::new())
    };

    let ab_manifest = json!({
        "profile_name": req.profile_name,
        "hostname": req.hostname,
        "image_uri": req.image_uri,
        "sha256": req.sha256,
        "active_slot": req.active_slot,
        "rollback_slot": rollback_slot,
    });
    let ab_manifest_pretty = serde_json::to_string_pretty(&ab_manifest)
        .map_err(|e| format!("serialize A/B manifest: {e}"))?;
    let ab_filename = format!("{}-ab-slot.json", req.hostname);

    let capabilities = probe_binaries(&["cloud-init"]);

    Ok(PreparedExecution {
        module: "baremetal",
        sub_action: sub_action.unwrap_or("stage_ab_profile").to_string(),
        capabilities,
        commands,
        details: json!({
            "profile_name": req.profile_name,
            "hostname": req.hostname,
            "provision_format": req.provision_format,
            "rendered_userdata": rendered_userdata,
            "ab_slot_manifest": ab_manifest,
        }),
        staged_files: vec![
            (userdata_filename, rendered_userdata),
            (ab_filename, ab_manifest_pretty),
        ],
        staging_dir: Some(staging_dir),
        requires_any_binary: false,
    })
}

fn prepare_sovereign_edge(
    sub_action: Option<&str>,
    payload: &Value,
) -> Result<PreparedExecution, String> {
    let req: SovereignEdgePayload = serde_json::from_value(payload.clone())
        .map_err(|e| format!("invalid sovereign_edge payload: {e}"))?;
    if req.pop_code.trim().is_empty() || req.region.trim().is_empty() {
        return Err("sovereign_edge pop_code and region must not be empty".to_string());
    }
    if req.allowed_jurisdictions.is_empty() {
        return Err("sovereign_edge allowed_jurisdictions must not be empty".to_string());
    }
    if req.autonomous_ttl_seconds == 0 {
        return Err("sovereign_edge autonomous_ttl_seconds must be > 0".to_string());
    }
    if !matches!(
        req.state.as_str(),
        "connected" | "partitioned_autonomous" | "resyncing"
    ) {
        return Err(format!("invalid sovereign_edge state '{}'", req.state));
    }

    let jurisdiction_upper = req.data_jurisdiction.trim().to_ascii_uppercase();
    let residency_passed = req
        .allowed_jurisdictions
        .iter()
        .any(|j| j.trim().to_ascii_uppercase() == jurisdiction_upper);
    if !residency_passed {
        return Err(format!(
            "sovereign residency gate violation: '{}' not in allowed_jurisdictions {:?}",
            req.data_jurisdiction, req.allowed_jurisdictions
        ));
    }

    let target_revision = req.last_synced_revision + req.pending_mutations;
    let digest_input = format!(
        "{}|{}|{}|{}|{}|{}",
        req.pop_code,
        req.region,
        jurisdiction_upper,
        req.state,
        req.last_synced_revision,
        target_revision
    );
    let deterministic_digest = sha256_hex(&digest_input);

    let commands = vec![
        EdgeCommandSpec::new(
            "systemctl",
            vec!["is-active".to_string(), "systemd-networkd".to_string()],
        ),
        EdgeCommandSpec::new(
            "ip",
            vec!["-j".to_string(), "addr".to_string(), "show".to_string()],
        ),
    ];
    let capabilities = probe_binaries(&["systemctl", "ip"]);

    Ok(PreparedExecution {
        module: "sovereign_edge",
        sub_action: sub_action.unwrap_or("residency_and_resync").to_string(),
        capabilities,
        commands,
        details: json!({
            "pop_code": req.pop_code,
            "region": req.region,
            "data_jurisdiction": jurisdiction_upper,
            "residency_passed": true,
            "state": req.state,
            "pending_mutations": req.pending_mutations,
            "last_synced_revision": req.last_synced_revision,
            "target_revision": target_revision,
            "deterministic_digest": deterministic_digest,
        }),
        staged_files: Vec::new(),
        staging_dir: None,
        requires_any_binary: false,
    })
}

fn prepare_action(action: &str, payload: &Value) -> Result<PreparedExecution, String> {
    let (module, sub_action) = parse_module_action(action)?;
    match module {
        "geo_dns" => prepare_geo_dns(sub_action, payload),
        "zero_trust" => prepare_zero_trust(sub_action, payload),
        "object_storage" => prepare_object_storage(sub_action, payload),
        "compliance_auto" => prepare_compliance_auto(sub_action, payload),
        "baremetal" => prepare_baremetal(sub_action, payload),
        "sovereign_edge" => prepare_sovereign_edge(sub_action, payload),
        other => Err(format!("unknown edge_cloud module '{other}'")),
    }
}

fn build_dry_run_result(prepared: PreparedExecution) -> V3V4ExecutionResult {
    let capability_available = prepared.capabilities.iter().any(|c| c.available);
    let mut details = prepared.details;
    if let Some(obj) = details.as_object_mut() {
        obj.insert("module".to_string(), json!(prepared.module));
        obj.insert("sub_action".to_string(), json!(prepared.sub_action));
        obj.insert("dry_run".to_string(), json!(true));
        obj.insert("commands".to_string(), json!(prepared.commands));
        obj.insert("capabilities".to_string(), json!(prepared.capabilities));
    }

    V3V4ExecutionResult {
        status: "dry_run".to_string(),
        applied: false,
        capability_available,
        details,
        logs: vec![format!(
            "edge_cloud.{} ({}) dry-run prepared {} command(s) (capability_available={capability_available})",
            prepared.module,
            prepared.sub_action,
            prepared.commands.len()
        )],
    }
}

fn stage_files_if_configured(prepared: &PreparedExecution) -> Result<Vec<String>, String> {
    let Some(dir) = prepared.staging_dir.as_ref() else {
        return Ok(Vec::new());
    };
    let mut paths = Vec::with_capacity(prepared.staged_files.len());
    for (name, content) in &prepared.staged_files {
        let written = write_staged_file(dir, name, content)?;
        paths.push(written.display().to_string());
    }
    Ok(paths)
}

fn finalize_live_result(
    prepared: PreparedExecution,
    staged_paths: Vec<String>,
    outcomes: Vec<CommandOutcomeSummary>,
) -> V3V4ExecutionResult {
    let capability_available = prepared.capabilities.iter().any(|c| c.available);
    let any_executed = outcomes.iter().any(|o| o.executed);
    let (status, applied) = if prepared.requires_any_binary && !capability_available {
        ("capability_missing".to_string(), false)
    } else if !staged_paths.is_empty() || any_executed || !prepared.requires_any_binary {
        ("applied".to_string(), true)
    } else {
        ("capability_missing".to_string(), false)
    };

    let mut details = prepared.details;
    if let Some(obj) = details.as_object_mut() {
        obj.insert("module".to_string(), json!(prepared.module));
        obj.insert("sub_action".to_string(), json!(prepared.sub_action));
        obj.insert("dry_run".to_string(), json!(false));
        obj.insert("staged_paths".to_string(), json!(staged_paths));
        obj.insert("command_outcomes".to_string(), json!(outcomes));
        obj.insert("capabilities".to_string(), json!(prepared.capabilities));
    }

    V3V4ExecutionResult {
        status: status.clone(),
        applied,
        capability_available,
        details,
        logs: vec![format!(
            "edge_cloud.{} ({}) finished with status={status}, applied={applied}",
            prepared.module, prepared.sub_action
        )],
    }
}

/// Executes or dry-runs an `edge_cloud` host driver action across the 6 Bloque 8 modules:
/// `geo_dns`, `zero_trust`, `object_storage`, `compliance_auto`, `baremetal`, and `sovereign_edge`.
pub fn execute_edge_cloud_action(
    action: &str,
    payload: &Value,
    dry_run: bool,
) -> Result<V3V4ExecutionResult, String> {
    let prepared = prepare_action(action, payload)?;
    if dry_run {
        return Ok(build_dry_run_result(prepared));
    }

    let staged_paths = stage_files_if_configured(&prepared)?;
    let mut outcomes = Vec::new();
    for spec in &prepared.commands {
        if is_binary_available(&prepared.capabilities, &spec.cmd) {
            outcomes.push(run_command_sync(spec));
        }
    }
    Ok(finalize_live_result(prepared, staged_paths, outcomes))
}

/// Async variant using [`CommandExecutor`] for bounded-timeout, capped-output host execution.
pub async fn execute_edge_cloud_action_async(
    action: &str,
    payload: &Value,
    dry_run: bool,
) -> Result<V3V4ExecutionResult, String> {
    let prepared = prepare_action(action, payload)?;
    if dry_run {
        return Ok(build_dry_run_result(prepared));
    }

    let staged_paths = stage_files_if_configured(&prepared)?;
    let mut outcomes = Vec::new();
    for spec in &prepared.commands {
        if is_binary_available(&prepared.capabilities, &spec.cmd) {
            outcomes.push(run_command_async(spec).await);
        }
    }
    Ok(finalize_live_result(prepared, staged_paths, outcomes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn geo_dns_renders_zone_and_corefile_in_dry_run() {
        let payload = json!({
            "fqdn": "edge.example.com",
            "mode": "weighted_healthy",
            "ttl": 30,
            "probe_resolver": "127.0.0.1",
            "targets": [
                {
                    "pop_id": "fra-01",
                    "region": "eu-central",
                    "endpoint_ip": "198.51.100.10",
                    "weight": 80,
                    "fallback": false
                },
                {
                    "pop_id": "iad-01",
                    "region": "us-east",
                    "endpoint_ip": "2001:db8::10",
                    "weight": 20,
                    "fallback": true
                }
            ]
        });

        let res = execute_edge_cloud_action("geo_dns.sync", &payload, true)
            .expect("geo_dns dry_run should succeed");
        assert_eq!(res.status, "dry_run");
        assert!(!res.applied);
        assert_eq!(res.details["module"], "geo_dns");
        let zone = res.details["zone_file"].as_str().expect("zone_file string");
        assert!(zone.contains("$ORIGIN edge.example.com."));
        assert!(zone.contains("@ 30 IN A 198.51.100.10"));
        assert!(zone.contains("@ 30 IN AAAA 2001:db8::10"));
        let cmds = res.details["commands"].as_array().expect("commands array");
        assert_eq!(cmds[0]["cmd"], "coredns");
        assert_eq!(cmds[1]["cmd"], "dig");
        assert!(res.details["capabilities"].is_array());
    }

    #[test]
    fn zero_trust_validates_spiffe_and_builds_sshd_bastion_commands() {
        let payload = json!({
            "spiffe_id": "spiffe://prod.fusionpanel.internal/ns/edge/sa/gateway",
            "trust_domain": "prod.fusionpanel.internal",
            "mtls_enforced": true,
            "bastion_user": "sre",
            "bastion_ttl_seconds": 1800,
            "ssh_public_key": "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAITestKey sre@edge"
        });

        let res = execute_edge_cloud_action("zero_trust.validate", &payload, true)
            .expect("zero_trust dry_run should succeed");
        assert_eq!(res.status, "dry_run");
        assert_eq!(res.details["module"], "zero_trust");
        let cmds = res.details["commands"].as_array().expect("commands array");
        assert_eq!(cmds.len(), 2);
        assert_eq!(cmds[0]["cmd"], "sshd");
        assert_eq!(cmds[1]["cmd"], "ssh-keygen");

        let bad_spiffe = json!({
            "spiffe_id": "spiffe://other.domain/sa/bad",
            "trust_domain": "prod.fusionpanel.internal"
        });
        let err = execute_edge_cloud_action("zero_trust", &bad_spiffe, true)
            .expect_err("mismatched trust domain must fail");
        assert!(err.contains("spiffe_id"));
    }

    #[test]
    fn object_storage_stages_worm_policy_and_enforces_retention_invariants() {
        let dir = TempDir::new().expect("tempdir");
        let payload = json!({
            "bucket_name": "audit-worm-01",
            "driver": "minio",
            "region": "eu-central-1",
            "worm_retention_days": 365,
            "lifecycle_expire_days": 730,
            "versioning_enabled": true,
            "staging_dir": dir.path().display().to_string()
        });

        let res = execute_edge_cloud_action("object_storage.stage", &payload, false)
            .expect("object_storage live staging should succeed");
        assert_eq!(res.status, "applied");
        assert!(res.applied);
        let staged = res.details["staged_paths"]
            .as_array()
            .expect("staged_paths");
        assert_eq!(staged.len(), 1);
        let staged_path = Path::new(staged[0].as_str().expect("path string"));
        assert!(staged_path.is_file());
        let policy_raw = fs::read_to_string(staged_path).expect("read staged policy");
        assert!(policy_raw.contains("COMPLIANCE"));
        assert!(policy_raw.contains("365"));

        let invalid = json!({
            "bucket_name": "audit-worm-01",
            "region": "eu-central-1",
            "worm_retention_days": 365,
            "lifecycle_expire_days": 30,
            "versioning_enabled": true
        });
        let err = execute_edge_cloud_action("object_storage", &invalid, true)
            .expect_err("lifecycle < worm retention must fail");
        assert!(err.contains("lifecycle_expire_days"));
    }

    #[test]
    fn compliance_auto_collects_os_release_and_reports_capabilities() {
        let payload = json!({
            "framework": "soc2",
            "control_ids": ["CC6.1", "CC7.2"],
            "require_sshd_hardening": true,
            "check_services": ["ssh", "systemd-journald"]
        });

        let dry = execute_edge_cloud_action("compliance_auto.collect", &payload, true)
            .expect("compliance_auto dry_run should succeed");
        assert_eq!(dry.status, "dry_run");
        assert_eq!(dry.details["framework"], "soc2");
        let cmds = dry.details["commands"].as_array().expect("commands");
        assert_eq!(cmds.len(), 3);
        assert_eq!(cmds[0]["cmd"], "systemctl");
        assert_eq!(cmds[2]["cmd"], "sshd");

        let live = execute_edge_cloud_action("compliance_auto.collect", &payload, false)
            .expect("compliance_auto live posture collection should succeed");
        assert_eq!(live.status, "applied");
        assert!(live.applied);
        assert!(live.details["os_release"].is_object());
    }

    #[test]
    fn baremetal_renders_cloud_init_and_stages_ab_slot_manifest() {
        let dir = TempDir::new().expect("tempdir");
        let sha = "a".repeat(64);
        let payload = json!({
            "profile_name": "edge-immutable-v1",
            "hostname": "edge-node-01",
            "mac_address": "52:54:00:12:34:56",
            "provision_format": "cloud_init",
            "image_uri": "oci://registry.internal/os/edge:1.0.0",
            "sha256": sha,
            "active_slot": "A",
            "ssh_authorized_keys": ["ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIEdge"],
            "staging_dir": dir.path().display().to_string()
        });

        let res = execute_edge_cloud_action("baremetal.stage_ab", &payload, false)
            .expect("baremetal staging should succeed");
        assert_eq!(res.status, "applied");
        assert!(res.applied);
        assert_eq!(res.details["ab_slot_manifest"]["active_slot"], "A");
        assert_eq!(res.details["ab_slot_manifest"]["rollback_slot"], "B");
        let userdata = res.details["rendered_userdata"]
            .as_str()
            .expect("rendered_userdata");
        assert!(userdata.starts_with("#cloud-config"));
        assert!(userdata.contains("hostname: edge-node-01"));

        let staged = res.details["staged_paths"]
            .as_array()
            .expect("staged_paths");
        assert_eq!(staged.len(), 2);
        for p in staged {
            assert!(Path::new(p.as_str().expect("path")).is_file());
        }
    }

    #[test]
    fn sovereign_edge_enforces_residency_gate_and_computes_deterministic_digest() {
        let payload = json!({
            "pop_code": "de-fra-01",
            "region": "eu-central",
            "allowed_jurisdictions": ["EU", "DE"],
            "data_jurisdiction": "de",
            "state": "resyncing",
            "pending_mutations": 12,
            "last_synced_revision": 100,
            "autonomous_ttl_seconds": 3600
        });

        let res = execute_edge_cloud_action("sovereign_edge.resync_check", &payload, true)
            .expect("sovereign_edge dry_run should succeed");
        assert_eq!(res.status, "dry_run");
        assert_eq!(res.details["residency_passed"], true);
        assert_eq!(res.details["target_revision"], 112);
        let digest = res.details["deterministic_digest"]
            .as_str()
            .expect("deterministic_digest");
        assert_eq!(digest.len(), 64);

        let violation = json!({
            "pop_code": "de-fra-01",
            "region": "eu-central",
            "allowed_jurisdictions": ["EU", "DE"],
            "data_jurisdiction": "US"
        });
        let err = execute_edge_cloud_action("sovereign_edge", &violation, true)
            .expect_err("residency violation must fail");
        assert!(err.contains("residency gate violation"));
    }

    #[test]
    fn rejects_unknown_module_and_empty_action() {
        let err_empty =
            execute_edge_cloud_action("", &json!({}), true).expect_err("empty action must fail");
        assert!(err_empty.contains("empty"));

        let err_unknown = execute_edge_cloud_action("nonexistent.op", &json!({}), true)
            .expect_err("unknown module must fail");
        assert!(err_unknown.contains("unknown edge_cloud module"));
    }
}

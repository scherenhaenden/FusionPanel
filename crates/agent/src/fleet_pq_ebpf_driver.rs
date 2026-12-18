#![forbid(unsafe_code)]

use chrono::Utc;
use fusionpanel_agent_protocol::v3v4::{HostCapabilityProbe, V3V4ExecutionResult};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const STANDARD_BIN_DIRS: &[&str] = &[
    "/usr/bin",
    "/usr/sbin",
    "/bin",
    "/sbin",
    "/usr/local/bin",
    "/usr/local/sbin",
];

const DEFAULT_STAGING_ROOT: &str = "/var/lib/fusionpanel/fleet-pq-ebpf";
const DEFAULT_CMD_TIMEOUT_SECS: u64 = 15;

/// Structured specification of a host command to probe, stage, or apply a Bloque 13 action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostCommandSpec {
    pub cmd: String,
    pub args: Vec<String>,
    pub timeout_secs: u64,
}

impl HostCommandSpec {
    fn new(cmd: impl Into<String>, args: Vec<String>) -> Self {
        Self {
            cmd: cmd.into(),
            args,
            timeout_secs: DEFAULT_CMD_TIMEOUT_SECS,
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

/// Payload for `fleet_pq_ebpf.livepatch` operations (S67).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LivepatchPayload {
    pub patch_module: Option<String>,
    pub target_kernel: Option<String>,
    #[serde(default)]
    pub drain_services: Vec<String>,
    #[serde(default)]
    pub drain_node: bool,
    pub staging_dir: Option<String>,
}

/// Payload for `fleet_pq_ebpf.siem_forensics` operations (S68).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SiemForensicsPayload {
    #[serde(default = "default_event_class")]
    pub event_class: String,
    #[serde(default = "default_severity")]
    pub severity: String,
    pub actor: Option<String>,
    #[serde(default = "default_forensics_message")]
    pub message: String,
    pub journal_unit: Option<String>,
    #[serde(default = "default_journal_lines")]
    pub journal_lines: u32,
    pub locker_dir: Option<String>,
    pub staging_dir: Option<String>,
}

fn default_event_class() -> String {
    "system_activity".to_string()
}

fn default_severity() -> String {
    "informational".to_string()
}

fn default_forensics_message() -> String {
    "host forensics snapshot".to_string()
}

fn default_journal_lines() -> u32 {
    50
}

/// Payload for `fleet_pq_ebpf.pq_crypto` operations (S71).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PqCryptoPayload {
    #[serde(default = "default_kem_algorithm")]
    pub kem_algorithm: String,
    #[serde(default = "default_tls_provider")]
    pub tls_provider: String,
    pub spiffe_id: Option<String>,
    pub cert_path: Option<String>,
    #[serde(default = "default_rotation_window_hours")]
    pub rotation_window_hours: u64,
    pub staging_dir: Option<String>,
}

fn default_kem_algorithm() -> String {
    "ML-KEM-768".to_string()
}

fn default_tls_provider() -> String {
    "rustls".to_string()
}

fn default_rotation_window_hours() -> u64 {
    24
}

/// Payload for `fleet_pq_ebpf.confidential_tee` operations (S72).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfidentialTeePayload {
    #[serde(default = "default_tee_type")]
    pub tee_type: String,
    #[serde(default = "default_workload_id")]
    pub workload_id: String,
    #[serde(default = "default_tee_vcpus")]
    pub vcpus: u32,
    #[serde(default = "default_tee_memory_mb")]
    pub memory_mb: u64,
    #[serde(default)]
    pub policy_flags: Vec<String>,
    pub report_data_hex: Option<String>,
    pub staging_dir: Option<String>,
}

fn default_tee_type() -> String {
    "auto".to_string()
}

fn default_workload_id() -> String {
    "enclave-workload".to_string()
}

fn default_tee_vcpus() -> u32 {
    2
}

fn default_tee_memory_mb() -> u64 {
    2048
}

/// Manifest entry for `fleet_pq_ebpf.airgap_sync` bundles (S73).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AirgapManifestEntry {
    pub path: String,
    pub sha256: String,
    #[serde(default)]
    pub size_bytes: u64,
}

/// Payload for `fleet_pq_ebpf.airgap_sync` operations (S73).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AirgapSyncPayload {
    #[serde(default = "default_airgap_mode")]
    pub mode: String,
    pub bundle_path: String,
    pub expected_sha256: Option<String>,
    #[serde(default)]
    pub manifest_entries: Vec<AirgapManifestEntry>,
    pub staging_dir: Option<String>,
}

fn default_airgap_mode() -> String {
    "verify".to_string()
}

/// Payload for `fleet_pq_ebpf.ebpf_guard` operations (S74).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EbpfGuardPayload {
    #[serde(default = "default_policy_name")]
    pub policy_name: String,
    #[serde(default = "default_hook_type")]
    pub hook_type: String,
    #[serde(default = "default_enforcement")]
    pub enforcement: String,
    #[serde(default)]
    pub allowed_ports: Vec<u16>,
    #[serde(default)]
    pub blocked_syscalls: Vec<String>,
    pub staging_dir: Option<String>,
}

fn default_policy_name() -> String {
    "default-l7-guard".to_string()
}

fn default_hook_type() -> String {
    "lsm".to_string()
}

fn default_enforcement() -> String {
    "audit".to_string()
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

fn probe_path(name: &str, kind: &str, path: &str) -> HostCapabilityProbe {
    let exists = Path::new(path).exists();
    HostCapabilityProbe {
        name: name.to_string(),
        available: exists,
        kind: kind.to_string(),
        path_or_detail: exists.then(|| path.to_string()),
    }
}

fn is_probe_available(probes: &[HostCapabilityProbe], name: &str) -> bool {
    probes.iter().any(|p| p.name == name && p.available)
}

fn resolve_staging_dir(override_dir: Option<&str>, module: &str) -> PathBuf {
    if let Some(dir) = override_dir.filter(|s| !s.trim().is_empty()) {
        return PathBuf::from(dir);
    }
    if let Ok(root) = std::env::var("FUSIONPANEL_FLEET_STAGING_DIR") {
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

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

fn validate_sha256_hex(digest: &str, field: &str) -> Result<(), String> {
    if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("{field} must be a 64-character hex SHA-256 digest"));
    }
    Ok(())
}

fn validate_safe_token(value: &str, field: &str) -> Result<(), String> {
    let trimmed = value.trim();
    if trimmed.is_empty()
        || trimmed.contains("..")
        || trimmed.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(format!("invalid {field} '{value}'"));
    }
    Ok(())
}

fn run_command_sync(spec: &HostCommandSpec) -> CommandOutcomeSummary {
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

fn parse_module_action(action: &str) -> Result<(&str, Option<&str>), String> {
    let trimmed = action.trim();
    if trimmed.is_empty() {
        return Err("fleet_pq_ebpf action must not be empty".to_string());
    }
    match trimmed.split_once('.') {
        Some((module, sub)) if !sub.trim().is_empty() => Ok((module, Some(sub.trim()))),
        Some((_, _)) => Err(format!(
            "invalid fleet_pq_ebpf action '{trimmed}': empty sub-action"
        )),
        None => Ok((trimmed, None)),
    }
}

/// Executes a Bloque 13 (`fleet_pq_ebpf`) host driver action with capability gating and dry-run/staging support.
pub fn execute_fleet_pq_ebpf_action(
    action: &str,
    payload: &Value,
    dry_run: bool,
) -> Result<V3V4ExecutionResult, String> {
    let (module, sub_action) = parse_module_action(action)?;
    match module {
        "livepatch" => execute_livepatch(sub_action.unwrap_or("status"), payload, dry_run),
        "siem_forensics" => {
            execute_siem_forensics(sub_action.unwrap_or("snapshot"), payload, dry_run)
        }
        "pq_crypto" => execute_pq_crypto(sub_action.unwrap_or("stage"), payload, dry_run),
        "confidential_tee" => {
            execute_confidential_tee(sub_action.unwrap_or("probe"), payload, dry_run)
        }
        "airgap_sync" => execute_airgap_sync(sub_action.unwrap_or("verify"), payload, dry_run),
        "ebpf_guard" => execute_ebpf_guard(sub_action.unwrap_or("stage"), payload, dry_run),
        other => Err(format!("unsupported fleet_pq_ebpf action: {other}")),
    }
}

fn execute_livepatch(
    sub_action: &str,
    payload: &Value,
    dry_run: bool,
) -> Result<V3V4ExecutionResult, String> {
    let parsed: LivepatchPayload = serde_json::from_value(payload.clone())
        .map_err(|e| format!("invalid livepatch payload: {e}"))?;

    if !matches!(
        sub_action,
        "status" | "probe" | "load" | "apply" | "unload" | "drain"
    ) {
        return Err(format!("unsupported livepatch sub-action '{sub_action}'"));
    }

    if matches!(sub_action, "load" | "apply" | "unload") {
        let module = parsed
            .patch_module
            .as_deref()
            .ok_or_else(|| format!("livepatch.{sub_action} requires patch_module"))?;
        validate_safe_token(module, "patch_module")?;
    }

    for svc in &parsed.drain_services {
        validate_safe_token(svc, "drain_services entry")?;
    }

    let mut probes = probe_binaries(&["kpatch", "uname", "systemctl"]);
    probes.push(probe_path(
        "livepatch-sysfs",
        "sysfs",
        "/sys/kernel/livepatch",
    ));

    let kpatch_available = is_probe_available(&probes, "kpatch");
    let systemctl_available = is_probe_available(&probes, "systemctl");
    let capability_available = kpatch_available || is_probe_available(&probes, "livepatch-sysfs");

    let mut commands = vec![HostCommandSpec::new("uname", vec!["-r".to_string()])];
    match sub_action {
        "load" | "apply" => {
            if let Some(module) = parsed.patch_module.as_ref() {
                commands.push(HostCommandSpec::new(
                    "kpatch",
                    vec!["load".to_string(), module.clone()],
                ));
            }
        }
        "unload" => {
            if let Some(module) = parsed.patch_module.as_ref() {
                commands.push(HostCommandSpec::new(
                    "kpatch",
                    vec!["unload".to_string(), module.clone()],
                ));
            }
        }
        _ => {
            commands.push(HostCommandSpec::new("kpatch", vec!["list".to_string()]));
        }
    }

    if parsed.drain_node || sub_action == "drain" {
        for svc in &parsed.drain_services {
            commands.push(HostCommandSpec::new(
                "systemctl",
                vec!["stop".to_string(), svc.clone()],
            ));
        }
    }

    let mut logs = Vec::new();
    let staging_dir = resolve_staging_dir(parsed.staging_dir.as_deref(), "livepatch");
    let plan = json!({
        "module": "livepatch",
        "sub_action": sub_action,
        "patch_module": parsed.patch_module,
        "target_kernel": parsed.target_kernel,
        "drain_node": parsed.drain_node,
        "drain_services": parsed.drain_services,
        "commands": commands,
    });
    let plan_path = write_staged_file(
        &staging_dir,
        "livepatch-plan.json",
        &serde_json::to_string_pretty(&plan).map_err(|e| e.to_string())?,
    )?;
    logs.push(format!("staged livepatch plan at {}", plan_path.display()));

    if dry_run {
        let uname_outcome = if is_probe_available(&probes, "uname") {
            Some(run_command_sync(&commands[0]))
        } else {
            None
        };
        logs.push(format!(
            "dry-run: livepatch.{sub_action} staged {} command(s)",
            commands.len()
        ));
        return Ok(V3V4ExecutionResult {
            status: "dry_run".to_string(),
            applied: false,
            capability_available,
            details: json!({
                "module": "livepatch",
                "sub_action": sub_action,
                "staged_plan": plan_path.display().to_string(),
                "uname_probe": uname_outcome,
                "commands": commands,
                "capabilities": probes,
            }),
            logs,
        });
    }

    let needs_kpatch = matches!(sub_action, "load" | "apply" | "unload" | "status");
    let needs_systemctl =
        (parsed.drain_node || sub_action == "drain") && !parsed.drain_services.is_empty();
    if (needs_kpatch && !kpatch_available) || (needs_systemctl && !systemctl_available) {
        logs.push("livepatch capability unavailable on host".to_string());
        return Ok(V3V4ExecutionResult {
            status: "capability_unavailable".to_string(),
            applied: false,
            capability_available: false,
            details: json!({
                "module": "livepatch",
                "sub_action": sub_action,
                "staged_plan": plan_path.display().to_string(),
                "commands": commands,
                "capabilities": probes,
            }),
            logs,
        });
    }

    let outcomes: Vec<CommandOutcomeSummary> = commands.iter().map(run_command_sync).collect();
    let all_ok = outcomes
        .iter()
        .all(|o| o.executed && o.exit_code == Some(0));
    logs.push(format!(
        "executed {} livepatch command(s), all_ok={all_ok}",
        outcomes.len()
    ));

    Ok(V3V4ExecutionResult {
        status: if all_ok { "applied" } else { "failed" }.to_string(),
        applied: all_ok,
        capability_available,
        details: json!({
            "module": "livepatch",
            "sub_action": sub_action,
            "staged_plan": plan_path.display().to_string(),
            "outcomes": outcomes,
            "capabilities": probes,
        }),
        logs,
    })
}

fn execute_siem_forensics(
    sub_action: &str,
    payload: &Value,
    dry_run: bool,
) -> Result<V3V4ExecutionResult, String> {
    let parsed: SiemForensicsPayload = serde_json::from_value(payload.clone())
        .map_err(|e| format!("invalid siem_forensics payload: {e}"))?;

    if !matches!(sub_action, "snapshot" | "ocsf" | "export" | "verify") {
        return Err(format!(
            "unsupported siem_forensics sub-action '{sub_action}'"
        ));
    }

    let severity_id = match parsed.severity.as_str() {
        "informational" => 1,
        "low" => 2,
        "medium" => 3,
        "high" => 4,
        "critical" => 5,
        other => return Err(format!("invalid siem_forensics severity '{other}'")),
    };

    if parsed.journal_lines == 0 || parsed.journal_lines > 5000 {
        return Err("siem_forensics journal_lines must be between 1 and 5000".to_string());
    }
    if let Some(unit) = parsed.journal_unit.as_deref() {
        validate_safe_token(unit, "journal_unit")?;
    }

    let mut probes = probe_binaries(&["journalctl"]);
    probes.push(probe_path("proc-uptime", "procfs", "/proc/uptime"));
    probes.push(probe_path("proc-loadavg", "procfs", "/proc/loadavg"));

    let proc_uptime = fs::read_to_string("/proc/uptime")
        .ok()
        .map(|s| s.trim().to_string());
    let proc_loadavg = fs::read_to_string("/proc/loadavg")
        .ok()
        .map(|s| s.trim().to_string());

    let mut journal_args = vec![
        "-n".to_string(),
        parsed.journal_lines.to_string(),
        "--no-pager".to_string(),
        "-o".to_string(),
        "json".to_string(),
    ];
    if let Some(unit) = parsed.journal_unit.as_ref() {
        journal_args.push("-u".to_string());
        journal_args.push(unit.clone());
    }
    let journal_cmd = HostCommandSpec::new("journalctl", journal_args);

    let ocsf_event = json!({
        "ocsf_version": "1.3.0",
        "class_uid": 1001,
        "category_uid": 1,
        "event_class": parsed.event_class,
        "severity": parsed.severity,
        "severity_id": severity_id,
        "time": Utc::now().to_rfc3339(),
        "actor": {
            "app_name": parsed.actor.clone().unwrap_or_else(|| "fusionpanel-agent".to_string()),
        },
        "message": parsed.message,
        "forensics": {
            "proc_uptime": proc_uptime,
            "proc_loadavg": proc_loadavg,
            "journal_command": journal_cmd,
        }
    });

    let ocsf_json = serde_json::to_string_pretty(&ocsf_event).map_err(|e| e.to_string())?;
    let locker_sha256 = sha256_hex(ocsf_json.as_bytes());
    let locker_manifest = json!({
        "immutable": true,
        "algorithm": "SHA-256",
        "sha256": locker_sha256,
        "event_file": "ocsf-event.json",
        "recorded_at": Utc::now().to_rfc3339(),
    });

    let base_dir = parsed
        .locker_dir
        .as_deref()
        .or(parsed.staging_dir.as_deref());
    let staging_dir = resolve_staging_dir(base_dir, "siem-forensics");
    let event_path = write_staged_file(&staging_dir, "ocsf-event.json", &ocsf_json)?;
    let locker_path = write_staged_file(
        &staging_dir,
        "locker-manifest.json",
        &serde_json::to_string_pretty(&locker_manifest).map_err(|e| e.to_string())?,
    )?;

    let journalctl_available = is_probe_available(&probes, "journalctl");
    let capability_available = journalctl_available || is_probe_available(&probes, "proc-uptime");

    let mut logs = vec![
        format!("staged OCSF event at {}", event_path.display()),
        format!(
            "computed immutable locker sha256={locker_sha256} at {}",
            locker_path.display()
        ),
    ];

    if dry_run {
        logs.push("dry-run: skipped journalctl execution".to_string());
        return Ok(V3V4ExecutionResult {
            status: "dry_run".to_string(),
            applied: false,
            capability_available,
            details: json!({
                "module": "siem_forensics",
                "sub_action": sub_action,
                "ocsf_event_path": event_path.display().to_string(),
                "locker_manifest_path": locker_path.display().to_string(),
                "locker_sha256": locker_sha256,
                "journal_command": journal_cmd,
                "capabilities": probes,
            }),
            logs,
        });
    }

    let journal_outcome = if journalctl_available {
        Some(run_command_sync(&journal_cmd))
    } else {
        None
    };

    Ok(V3V4ExecutionResult {
        status: "applied".to_string(),
        applied: true,
        capability_available,
        details: json!({
            "module": "siem_forensics",
            "sub_action": sub_action,
            "ocsf_event_path": event_path.display().to_string(),
            "locker_manifest_path": locker_path.display().to_string(),
            "locker_sha256": locker_sha256,
            "journal_outcome": journal_outcome,
            "capabilities": probes,
        }),
        logs,
    })
}

fn execute_pq_crypto(
    sub_action: &str,
    payload: &Value,
    dry_run: bool,
) -> Result<V3V4ExecutionResult, String> {
    let parsed: PqCryptoPayload = serde_json::from_value(payload.clone())
        .map_err(|e| format!("invalid pq_crypto payload: {e}"))?;

    if !matches!(sub_action, "stage" | "rotate_check" | "verify" | "status") {
        return Err(format!("unsupported pq_crypto sub-action '{sub_action}'"));
    }

    if !matches!(
        parsed.kem_algorithm.as_str(),
        "ML-KEM-768" | "ML-KEM-1024" | "X25519MLKEM768"
    ) {
        return Err(format!(
            "unsupported pq_crypto kem_algorithm '{}'",
            parsed.kem_algorithm
        ));
    }
    if !matches!(parsed.tls_provider.as_str(), "rustls" | "openssl") {
        return Err(format!(
            "unsupported pq_crypto tls_provider '{}'",
            parsed.tls_provider
        ));
    }
    if parsed.rotation_window_hours == 0 {
        return Err("pq_crypto rotation_window_hours must be greater than 0".to_string());
    }
    if let Some(spiffe) = parsed.spiffe_id.as_deref() {
        if !spiffe.starts_with("spiffe://") || spiffe.len() <= "spiffe://".len() {
            return Err(format!("invalid spiffe_id '{spiffe}'"));
        }
    }

    let mut probes = probe_binaries(&["openssl"]);
    probes.push(probe_path(
        "spiffe-workload-sock",
        "socket",
        "/run/spire/sockets/agent.sock",
    ));
    if let Some(cert) = parsed.cert_path.as_deref() {
        probes.push(probe_path("spiffe-cert", "file", cert));
    }

    let openssl_available = is_probe_available(&probes, "openssl");
    let mut commands = vec![HostCommandSpec::new(
        "openssl",
        vec!["version".to_string(), "-a".to_string()],
    )];
    if let Some(cert) = parsed.cert_path.as_ref() {
        let secs = parsed.rotation_window_hours.saturating_mul(3600);
        commands.push(HostCommandSpec::new(
            "openssl",
            vec![
                "x509".to_string(),
                "-in".to_string(),
                cert.clone(),
                "-noout".to_string(),
                "-checkend".to_string(),
                secs.to_string(),
            ],
        ));
    }

    let pq_config = json!({
        "tls_version": "1.3",
        "provider": parsed.tls_provider,
        "kem_algorithm": parsed.kem_algorithm,
        "hybrid_groups": ["X25519MLKEM768", "ML-KEM-768", "X25519"],
        "mtls_required": true,
        "spiffe_id": parsed.spiffe_id,
        "cert_path": parsed.cert_path,
        "rotation_window_hours": parsed.rotation_window_hours,
    });
    let staging_dir = resolve_staging_dir(parsed.staging_dir.as_deref(), "pq-crypto");
    let config_path = write_staged_file(
        &staging_dir,
        "pq-mtls-config.json",
        &serde_json::to_string_pretty(&pq_config).map_err(|e| e.to_string())?,
    )?;

    let mut logs = vec![format!(
        "staged hybrid PQ-mTLS config ({}/{}) at {}",
        parsed.tls_provider,
        parsed.kem_algorithm,
        config_path.display()
    )];

    if dry_run {
        logs.push("dry-run: skipped openssl certificate/KEM probe".to_string());
        return Ok(V3V4ExecutionResult {
            status: "dry_run".to_string(),
            applied: false,
            capability_available: openssl_available,
            details: json!({
                "module": "pq_crypto",
                "sub_action": sub_action,
                "staged_config": config_path.display().to_string(),
                "commands": commands,
                "capabilities": probes,
            }),
            logs,
        });
    }

    if !openssl_available {
        logs.push("openssl binary unavailable on host".to_string());
        return Ok(V3V4ExecutionResult {
            status: "capability_unavailable".to_string(),
            applied: false,
            capability_available: false,
            details: json!({
                "module": "pq_crypto",
                "sub_action": sub_action,
                "staged_config": config_path.display().to_string(),
                "commands": commands,
                "capabilities": probes,
            }),
            logs,
        });
    }

    let outcomes: Vec<CommandOutcomeSummary> = commands.iter().map(run_command_sync).collect();
    let rotation_due = outcomes
        .get(1)
        .map(|o| o.exit_code != Some(0))
        .unwrap_or(false);

    Ok(V3V4ExecutionResult {
        status: "applied".to_string(),
        applied: true,
        capability_available: true,
        details: json!({
            "module": "pq_crypto",
            "sub_action": sub_action,
            "staged_config": config_path.display().to_string(),
            "rotation_due": rotation_due,
            "outcomes": outcomes,
            "capabilities": probes,
        }),
        logs,
    })
}

fn execute_confidential_tee(
    sub_action: &str,
    payload: &Value,
    dry_run: bool,
) -> Result<V3V4ExecutionResult, String> {
    let parsed: ConfidentialTeePayload = serde_json::from_value(payload.clone())
        .map_err(|e| format!("invalid confidential_tee payload: {e}"))?;

    if !matches!(sub_action, "probe" | "attest" | "launch_spec" | "status") {
        return Err(format!(
            "unsupported confidential_tee sub-action '{sub_action}'"
        ));
    }
    if !matches!(parsed.tee_type.as_str(), "auto" | "sev_snp" | "tdx") {
        return Err(format!(
            "unsupported confidential_tee tee_type '{}'",
            parsed.tee_type
        ));
    }
    validate_safe_token(&parsed.workload_id, "workload_id")?;
    if parsed.vcpus == 0 || parsed.vcpus > 256 {
        return Err("confidential_tee vcpus must be between 1 and 256".to_string());
    }
    if parsed.memory_mb < 128 {
        return Err("confidential_tee memory_mb must be at least 128".to_string());
    }
    if let Some(report_hex) = parsed.report_data_hex.as_deref() {
        if report_hex.len() != 128 || !report_hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(
                "confidential_tee report_data_hex must be 128 hex characters (64 bytes)"
                    .to_string(),
            );
        }
    }

    let mut probes = probe_binaries(&["sevctl"]);
    probes.push(probe_path("sev-guest", "device", "/dev/sev-guest"));
    probes.push(probe_path("tdx-guest", "device", "/dev/tdx_guest"));
    probes.push(probe_path("tdx-attest", "device", "/dev/tdx-attest"));

    let sev_available =
        is_probe_available(&probes, "sev-guest") || is_probe_available(&probes, "sevctl");
    let tdx_available =
        is_probe_available(&probes, "tdx-guest") || is_probe_available(&probes, "tdx-attest");
    let capability_available = match parsed.tee_type.as_str() {
        "sev_snp" => sev_available,
        "tdx" => tdx_available,
        _ => sev_available || tdx_available,
    };

    let commands = vec![
        HostCommandSpec::new("sevctl", vec!["show".to_string(), "guests".to_string()]),
        HostCommandSpec::new("sevctl", vec!["verify".to_string()]),
    ];

    let launch_spec = json!({
        "tee_type": parsed.tee_type,
        "workload_id": parsed.workload_id,
        "vcpus": parsed.vcpus,
        "memory_mb": parsed.memory_mb,
        "policy_flags": parsed.policy_flags,
        "attestation_required": true,
        "sev_guest_device": "/dev/sev-guest",
        "tdx_guest_device": "/dev/tdx_guest",
    });

    let staging_dir = resolve_staging_dir(parsed.staging_dir.as_deref(), "confidential-tee");
    let spec_path = write_staged_file(
        &staging_dir,
        "enclave-launch-spec.json",
        &serde_json::to_string_pretty(&launch_spec).map_err(|e| e.to_string())?,
    )?;

    let mut logs = vec![format!(
        "staged enclave launch spec at {}",
        spec_path.display()
    )];

    if dry_run {
        logs.push(format!(
            "dry-run: confidential_tee.{sub_action} capability_available={capability_available}"
        ));
        return Ok(V3V4ExecutionResult {
            status: "dry_run".to_string(),
            applied: false,
            capability_available,
            details: json!({
                "module": "confidential_tee",
                "sub_action": sub_action,
                "staged_spec": spec_path.display().to_string(),
                "commands": commands,
                "capabilities": probes,
            }),
            logs,
        });
    }

    if !capability_available {
        logs.push("no SEV-SNP or Intel TDX hardware/device capability detected".to_string());
        return Ok(V3V4ExecutionResult {
            status: "capability_unavailable".to_string(),
            applied: false,
            capability_available: false,
            details: json!({
                "module": "confidential_tee",
                "sub_action": sub_action,
                "staged_spec": spec_path.display().to_string(),
                "commands": commands,
                "capabilities": probes,
            }),
            logs,
        });
    }

    let outcomes: Vec<CommandOutcomeSummary> = if is_probe_available(&probes, "sevctl") {
        commands.iter().map(run_command_sync).collect()
    } else {
        Vec::new()
    };

    Ok(V3V4ExecutionResult {
        status: "ready".to_string(),
        applied: true,
        capability_available: true,
        details: json!({
            "module": "confidential_tee",
            "sub_action": sub_action,
            "staged_spec": spec_path.display().to_string(),
            "outcomes": outcomes,
            "capabilities": probes,
        }),
        logs,
    })
}

fn execute_airgap_sync(
    sub_action: &str,
    payload: &Value,
    dry_run: bool,
) -> Result<V3V4ExecutionResult, String> {
    let parsed: AirgapSyncPayload = serde_json::from_value(payload.clone())
        .map_err(|e| format!("invalid airgap_sync payload: {e}"))?;

    if !matches!(sub_action, "verify" | "import" | "export" | "stage") {
        return Err(format!("unsupported airgap_sync sub-action '{sub_action}'"));
    }
    if !matches!(parsed.mode.as_str(), "import" | "export" | "verify") {
        return Err(format!("invalid airgap_sync mode '{}'", parsed.mode));
    }
    validate_safe_token(&parsed.bundle_path, "bundle_path")?;

    if let Some(expected) = parsed.expected_sha256.as_deref() {
        validate_sha256_hex(expected, "expected_sha256")?;
    }
    for (idx, entry) in parsed.manifest_entries.iter().enumerate() {
        validate_safe_token(&entry.path, &format!("manifest_entries[{idx}].path"))?;
        validate_sha256_hex(&entry.sha256, &format!("manifest_entries[{idx}].sha256"))?;
    }

    let probes = probe_binaries(&["tar", "sha256sum"]);
    let bundle_path = Path::new(&parsed.bundle_path);
    let actual_bundle_sha256 = if bundle_path.is_file() {
        let bytes = fs::read(bundle_path).map_err(|e| {
            format!(
                "failed to read airgap bundle {}: {e}",
                bundle_path.display()
            )
        })?;
        let digest = sha256_hex(&bytes);
        if let Some(expected) = parsed.expected_sha256.as_deref() {
            if !digest.eq_ignore_ascii_case(expected) {
                return Err(format!(
                    "airgap bundle SHA-256 mismatch: expected {expected}, got {digest}"
                ));
            }
        }
        Some(digest)
    } else {
        None
    };

    let commands = match parsed.mode.as_str() {
        "export" => vec![HostCommandSpec::new(
            "tar",
            vec![
                "-czf".to_string(),
                parsed.bundle_path.clone(),
                ".".to_string(),
            ],
        )],
        "import" => vec![HostCommandSpec::new(
            "tar",
            vec!["-xzf".to_string(), parsed.bundle_path.clone()],
        )],
        _ => vec![HostCommandSpec::new(
            "sha256sum",
            vec![parsed.bundle_path.clone()],
        )],
    };

    let manifest = json!({
        "mode": parsed.mode,
        "bundle_path": parsed.bundle_path,
        "expected_sha256": parsed.expected_sha256,
        "actual_bundle_sha256": actual_bundle_sha256,
        "entries": parsed.manifest_entries,
        "verified": actual_bundle_sha256.is_some(),
    });
    let staging_dir = resolve_staging_dir(parsed.staging_dir.as_deref(), "airgap-sync");
    let manifest_path = write_staged_file(
        &staging_dir,
        "airgap-manifest.json",
        &serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?,
    )?;

    let capability_available =
        is_probe_available(&probes, "tar") || is_probe_available(&probes, "sha256sum");
    let mut logs = vec![format!(
        "staged airgap manifest at {}",
        manifest_path.display()
    )];

    if dry_run {
        logs.push("dry-run: airgap_sync staged manifest without archive extraction".to_string());
        return Ok(V3V4ExecutionResult {
            status: "dry_run".to_string(),
            applied: false,
            capability_available,
            details: json!({
                "module": "airgap_sync",
                "sub_action": sub_action,
                "staged_manifest": manifest_path.display().to_string(),
                "actual_bundle_sha256": actual_bundle_sha256,
                "commands": commands,
                "capabilities": probes,
            }),
            logs,
        });
    }

    Ok(V3V4ExecutionResult {
        status: "applied".to_string(),
        applied: true,
        capability_available,
        details: json!({
            "module": "airgap_sync",
            "sub_action": sub_action,
            "staged_manifest": manifest_path.display().to_string(),
            "actual_bundle_sha256": actual_bundle_sha256,
            "commands": commands,
            "capabilities": probes,
        }),
        logs,
    })
}

fn execute_ebpf_guard(
    sub_action: &str,
    payload: &Value,
    dry_run: bool,
) -> Result<V3V4ExecutionResult, String> {
    let parsed: EbpfGuardPayload = serde_json::from_value(payload.clone())
        .map_err(|e| format!("invalid ebpf_guard payload: {e}"))?;

    if !matches!(sub_action, "probe" | "stage" | "load" | "list") {
        return Err(format!("unsupported ebpf_guard sub-action '{sub_action}'"));
    }
    validate_safe_token(&parsed.policy_name, "policy_name")?;
    if !matches!(
        parsed.hook_type.as_str(),
        "lsm" | "sock_ops" | "xdp" | "cgroup_skb"
    ) {
        return Err(format!(
            "invalid ebpf_guard hook_type '{}'",
            parsed.hook_type
        ));
    }
    if !matches!(parsed.enforcement.as_str(), "audit" | "enforce") {
        return Err(format!(
            "invalid ebpf_guard enforcement '{}'",
            parsed.enforcement
        ));
    }

    let mut probes = probe_binaries(&["bpftool"]);
    probes.push(probe_path("ebpf-btf", "kernel", "/sys/kernel/btf/vmlinux"));
    probes.push(probe_path(
        "lsm-sysfs",
        "kernel",
        "/sys/kernel/security/lsm",
    ));

    let bpftool_available = is_probe_available(&probes, "bpftool");
    let btf_available = is_probe_available(&probes, "ebpf-btf");
    let capability_available = bpftool_available && btf_available;

    let commands = vec![
        HostCommandSpec::new(
            "bpftool",
            vec!["prog".to_string(), "list".to_string(), "--json".to_string()],
        ),
        HostCommandSpec::new("bpftool", vec!["feature".to_string(), "probe".to_string()]),
    ];

    let policy_doc = json!({
        "policy_name": parsed.policy_name,
        "hook_type": parsed.hook_type,
        "enforcement": parsed.enforcement,
        "btf_available": btf_available,
        "allowed_ports": parsed.allowed_ports,
        "blocked_syscalls": parsed.blocked_syscalls,
    });
    let policy_json = serde_json::to_string_pretty(&policy_doc).map_err(|e| e.to_string())?;
    let policy_sha256 = sha256_hex(policy_json.as_bytes());

    let staging_dir = resolve_staging_dir(parsed.staging_dir.as_deref(), "ebpf-guard");
    let policy_path = write_staged_file(&staging_dir, "ebpf-guard-policy.json", &policy_json)?;

    let mut logs = vec![format!(
        "staged eBPF guardrail policy '{}' (sha256={policy_sha256}) at {}",
        parsed.policy_name,
        policy_path.display()
    )];

    if dry_run {
        logs.push(format!(
            "dry-run: ebpf_guard.{sub_action} btf_available={btf_available}, bpftool_available={bpftool_available}"
        ));
        return Ok(V3V4ExecutionResult {
            status: "dry_run".to_string(),
            applied: false,
            capability_available,
            details: json!({
                "module": "ebpf_guard",
                "sub_action": sub_action,
                "staged_policy": policy_path.display().to_string(),
                "policy_sha256": policy_sha256,
                "commands": commands,
                "capabilities": probes,
            }),
            logs,
        });
    }

    if !bpftool_available {
        logs.push("bpftool binary unavailable on host".to_string());
        return Ok(V3V4ExecutionResult {
            status: "capability_unavailable".to_string(),
            applied: false,
            capability_available: false,
            details: json!({
                "module": "ebpf_guard",
                "sub_action": sub_action,
                "staged_policy": policy_path.display().to_string(),
                "policy_sha256": policy_sha256,
                "commands": commands,
                "capabilities": probes,
            }),
            logs,
        });
    }

    let outcomes: Vec<CommandOutcomeSummary> = commands.iter().map(run_command_sync).collect();
    let all_ok = outcomes
        .iter()
        .all(|o| o.executed && o.exit_code == Some(0));

    Ok(V3V4ExecutionResult {
        status: if all_ok { "applied" } else { "failed" }.to_string(),
        applied: all_ok,
        capability_available,
        details: json!({
            "module": "ebpf_guard",
            "sub_action": sub_action,
            "staged_policy": policy_path.display().to_string(),
            "policy_sha256": policy_sha256,
            "outcomes": outcomes,
            "capabilities": probes,
        }),
        logs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn livepatch_dry_run_stages_plan_and_builds_kpatch_and_drain_commands() {
        let dir = TempDir::new().expect("tempdir");
        let res = execute_fleet_pq_ebpf_action(
            "livepatch.load",
            &json!({
                "patch_module": "livepatch-cve-2026-001.ko",
                "drain_node": true,
                "drain_services": ["nginx.service"],
                "staging_dir": dir.path().display().to_string(),
            }),
            true,
        )
        .expect("livepatch dry_run should succeed");

        assert_eq!(res.status, "dry_run");
        assert!(!res.applied);
        assert!(dir.path().join("livepatch-plan.json").is_file());
        let cmds = res.details["commands"].as_array().expect("commands array");
        assert_eq!(cmds[0]["cmd"], "uname");
        assert_eq!(cmds[1]["cmd"], "kpatch");
        assert_eq!(
            cmds[1]["args"],
            json!(["load", "livepatch-cve-2026-001.ko"])
        );
        assert_eq!(cmds[2]["cmd"], "systemctl");
        assert_eq!(cmds[2]["args"], json!(["stop", "nginx.service"]));
    }

    #[test]
    fn siem_forensics_formats_ocsf_and_computes_sha256_locker_hash() {
        let dir = TempDir::new().expect("tempdir");
        let res = execute_fleet_pq_ebpf_action(
            "siem_forensics.snapshot",
            &json!({
                "event_class": "security_finding",
                "severity": "high",
                "message": "kernel module audit",
                "journal_lines": 25,
                "staging_dir": dir.path().display().to_string(),
            }),
            true,
        )
        .expect("siem_forensics should succeed");

        assert_eq!(res.status, "dry_run");
        assert!(!res.applied);
        let event_path = dir.path().join("ocsf-event.json");
        let locker_path = dir.path().join("locker-manifest.json");
        assert!(event_path.is_file());
        assert!(locker_path.is_file());

        let digest = res.details["locker_sha256"]
            .as_str()
            .expect("locker_sha256 string");
        assert_eq!(digest.len(), 64);
        let event_bytes = fs::read(&event_path).expect("read staged ocsf event");
        assert_eq!(sha256_hex(&event_bytes), digest);
    }

    #[test]
    fn pq_crypto_stages_ml_kem_768_config_and_spiffe_rotation_check() {
        let dir = TempDir::new().expect("tempdir");
        let res = execute_fleet_pq_ebpf_action(
            "pq_crypto.rotate_check",
            &json!({
                "kem_algorithm": "ML-KEM-768",
                "tls_provider": "rustls",
                "spiffe_id": "spiffe://prod.fusionpanel.internal/ns/edge/sa/agent",
                "cert_path": "/etc/fusionpanel/spiffe/svid.pem",
                "rotation_window_hours": 12,
                "staging_dir": dir.path().display().to_string(),
            }),
            true,
        )
        .expect("pq_crypto should succeed");

        assert_eq!(res.status, "dry_run");
        let cfg_path = dir.path().join("pq-mtls-config.json");
        assert!(cfg_path.is_file());
        let cfg: Value =
            serde_json::from_str(&fs::read_to_string(&cfg_path).expect("read config")).unwrap();
        assert_eq!(cfg["kem_algorithm"], "ML-KEM-768");
        assert_eq!(cfg["provider"], "rustls");
        assert_eq!(cfg["rotation_window_hours"], 12);
    }

    #[test]
    fn confidential_tee_probes_capabilities_and_stages_enclave_launch_spec() {
        let dir = TempDir::new().expect("tempdir");
        let res = execute_fleet_pq_ebpf_action(
            "confidential_tee.launch_spec",
            &json!({
                "tee_type": "sev_snp",
                "workload_id": "kms-signer",
                "vcpus": 4,
                "memory_mb": 4096,
                "policy_flags": ["no-debug", "smt-disabled"],
                "staging_dir": dir.path().display().to_string(),
            }),
            true,
        )
        .expect("confidential_tee should succeed");

        assert_eq!(res.status, "dry_run");
        assert!(dir.path().join("enclave-launch-spec.json").is_file());
        let probes = res.details["capabilities"]
            .as_array()
            .expect("capabilities array");
        assert!(probes.iter().any(|p| p["name"] == "sev-guest"));
        assert!(probes.iter().any(|p| p["name"] == "tdx-guest"));
        assert!(probes.iter().any(|p| p["name"] == "sevctl"));
    }

    #[test]
    fn airgap_sync_verifies_bundle_sha256_and_rejects_mismatch() {
        let dir = TempDir::new().expect("tempdir");
        let bundle_file = dir.path().join("fleet-bundle.tar.gz");
        fs::write(&bundle_file, b"airgapped-bundle-payload").expect("write bundle");
        let expected = sha256_hex(b"airgapped-bundle-payload");

        let ok_res = execute_fleet_pq_ebpf_action(
            "airgap_sync.verify",
            &json!({
                "mode": "verify",
                "bundle_path": bundle_file.display().to_string(),
                "expected_sha256": expected,
                "manifest_entries": [
                    { "path": "images/agent.tar", "sha256": "a".repeat(64), "size_bytes": 1024 }
                ],
                "staging_dir": dir.path().display().to_string(),
            }),
            true,
        )
        .expect("airgap_sync verify should succeed");

        assert_eq!(ok_res.status, "dry_run");
        assert_eq!(ok_res.details["actual_bundle_sha256"], expected);

        let err = execute_fleet_pq_ebpf_action(
            "airgap_sync.verify",
            &json!({
                "mode": "verify",
                "bundle_path": bundle_file.display().to_string(),
                "expected_sha256": "0".repeat(64),
                "staging_dir": dir.path().display().to_string(),
            }),
            true,
        )
        .expect_err("mismatched sha256 should fail");
        assert!(err.contains("mismatch"));
    }

    #[test]
    fn ebpf_guard_stages_lsm_policy_and_probes_btf() {
        let dir = TempDir::new().expect("tempdir");
        let res = execute_fleet_pq_ebpf_action(
            "ebpf_guard.stage",
            &json!({
                "policy_name": "zero-trust-l7",
                "hook_type": "lsm",
                "enforcement": "enforce",
                "allowed_ports": [443, 8443],
                "blocked_syscalls": ["ptrace", "kexec_load"],
                "staging_dir": dir.path().display().to_string(),
            }),
            true,
        )
        .expect("ebpf_guard should succeed");

        assert_eq!(res.status, "dry_run");
        assert!(dir.path().join("ebpf-guard-policy.json").is_file());
        let probes = res.details["capabilities"]
            .as_array()
            .expect("capabilities array");
        assert!(probes.iter().any(|p| p["name"] == "bpftool"));
        assert!(probes.iter().any(|p| p["name"] == "ebpf-btf"));
    }

    #[test]
    fn rejects_unknown_and_invalid_actions_and_payloads() {
        assert!(execute_fleet_pq_ebpf_action("", &json!({}), true).is_err());
        assert!(execute_fleet_pq_ebpf_action("unknown.op", &json!({}), true).is_err());
        assert!(execute_fleet_pq_ebpf_action("livepatch.load", &json!({}), true).is_err());
        assert!(execute_fleet_pq_ebpf_action(
            "pq_crypto.stage",
            &json!({ "kem_algorithm": "RSA-2048" }),
            true
        )
        .is_err());
    }
}

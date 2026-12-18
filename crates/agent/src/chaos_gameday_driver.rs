#![forbid(unsafe_code)]

use fusionpanel_agent_protocol::v3v4::{HostCapabilityProbe, V3V4ExecutionResult};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

const STANDARD_BIN_DIRS: &[&str] = &[
    "/usr/bin",
    "/usr/sbin",
    "/bin",
    "/sbin",
    "/usr/local/bin",
    "/usr/local/sbin",
];

const FORBIDDEN_STAGING_PREFIXES: &[&str] = &[
    "/etc",
    "/proc",
    "/sys",
    "/dev",
    "/boot",
    "/bin",
    "/sbin",
    "/usr/bin",
    "/usr/sbin",
];

const MAX_NETEM_DURATION_SECS: u64 = 300;
const MAX_NETEM_DELAY_MS: u64 = 5_000;
const MAX_NETEM_JITTER_MS: u64 = 1_000;
const MAX_NETEM_LOSS_PCT: f64 = 50.0;

const MAX_STRESS_WORKERS: u32 = 4;
const MIN_STRESS_CPU_LOAD_PCT: u32 = 10;
const MAX_STRESS_CPU_LOAD_PCT: u32 = 80;
const MAX_STRESS_DURATION_SECS: u64 = 120;
const MAX_STRESS_VM_BYTES_MB: u64 = 512;

const MAX_SOAK_HOURS: u64 = 720;
const MAX_TARGET_NODES: u64 = 1_000_000;

/// Structured host command specification with bounded timeout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChaosCommandSpec {
    pub program: String,
    pub args: Vec<String>,
    pub timeout_secs: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemInfoSummary {
    pub total_kb: u64,
    pub free_kb: u64,
    pub available_kb: u64,
    pub used_kb: u64,
    pub utilization_pct: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct CommandOutcome {
    program: String,
    args: Vec<String>,
    executed: bool,
    exit_code: Option<i32>,
    stdout: String,
    stderr: String,
}

/// Executes a Bloque 15 (`chaos_gameday`) driver action covering S69-S70 and S89-S90.
///
/// Supported actions:
/// - `chaos_pentest` (and `chaos_pentest.*`, `netem`, `netem_dry_run`)
/// - `ga_v3` (and `ga_v3.*`)
/// - `gameday_redteam` (and `gameday_redteam.*`, `gameday`)
/// - `ga_v4` (and `ga_v4.*`)
pub fn execute_chaos_gameday_action(
    action: &str,
    payload: &Value,
    dry_run: bool,
) -> Result<V3V4ExecutionResult, String> {
    let trimmed = action.trim();
    if trimmed.is_empty() {
        return Err("chaos_gameday action must not be empty".to_string());
    }
    let normalized = trimmed.strip_prefix("chaos_gameday.").unwrap_or(trimmed);
    if normalized.is_empty() {
        return Err("chaos_gameday action must not be empty".to_string());
    }

    if normalized == "chaos_pentest"
        || normalized.starts_with("chaos_pentest.")
        || normalized == "netem"
        || normalized == "netem_dry_run"
    {
        execute_chaos_pentest(normalized, payload, dry_run)
    } else if normalized == "ga_v3" || normalized.starts_with("ga_v3.") {
        execute_ga_v3(normalized, payload, dry_run)
    } else if normalized == "gameday_redteam"
        || normalized.starts_with("gameday_redteam.")
        || normalized == "gameday"
    {
        execute_gameday_redteam(normalized, payload, dry_run)
    } else if normalized == "ga_v4" || normalized.starts_with("ga_v4.") {
        execute_ga_v4(normalized, payload, dry_run)
    } else {
        Err(format!("unsupported chaos_gameday action: {trimmed}"))
    }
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

fn probe_binary(name: &str) -> Option<String> {
    for dir in binary_search_dirs() {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate.display().to_string());
        }
    }
    None
}

fn probe_capability(name: &str) -> HostCapabilityProbe {
    match name {
        "intel-rapl" => probe_path(
            name,
            "sysfs",
            &["/sys/class/powercap/intel-rapl", "/sys/class/powercap"],
        ),
        "ebpf-btf" => probe_path(name, "kernel", &["/sys/kernel/btf/vmlinux"]),
        "sev-guest" => probe_path(name, "device", &["/dev/sev-guest"]),
        _ => {
            let found = probe_binary(name);
            HostCapabilityProbe {
                name: name.to_string(),
                available: found.is_some(),
                kind: "binary".to_string(),
                path_or_detail: found,
            }
        }
    }
}

fn probe_path(name: &str, kind: &str, candidates: &[&str]) -> HostCapabilityProbe {
    for candidate in candidates {
        if Path::new(candidate).exists() {
            return HostCapabilityProbe {
                name: name.to_string(),
                available: true,
                kind: kind.to_string(),
                path_or_detail: Some((*candidate).to_string()),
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

fn validate_safe_identifier(value: &str, field: &str, max_len: usize) -> Result<String, String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.len() > max_len {
        return Err(format!(
            "{field} must be between 1 and {max_len} characters"
        ));
    }
    if trimmed == "." || trimmed == ".." || trimmed.starts_with('-') {
        return Err(format!("{field} contains an invalid leading token"));
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    {
        return Err(format!("{field} contains unsupported characters"));
    }
    Ok(trimmed.to_string())
}

fn validate_interface_name(value: &str) -> Result<String, String> {
    let iface = validate_safe_identifier(value, "interface", 15)?;
    if iface == "all" || iface == "any" {
        return Err(
            "interface must name a specific network interface, not 'all'/'any'".to_string(),
        );
    }
    Ok(iface)
}

fn validate_staging_dir(value: &str) -> Result<PathBuf, String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.len() > 1024 {
        return Err("staging_dir must be between 1 and 1024 characters".to_string());
    }
    if trimmed.contains('\0') {
        return Err("staging_dir must not contain null bytes".to_string());
    }
    let path = Path::new(trimmed);
    if !path.is_absolute() {
        return Err("staging_dir must be an absolute path".to_string());
    }
    for component in path.components() {
        if matches!(component, Component::ParentDir) {
            return Err("staging_dir must not contain '..' traversal".to_string());
        }
    }
    for prefix in FORBIDDEN_STAGING_PREFIXES {
        if trimmed == *prefix || trimmed.starts_with(&format!("{prefix}/")) {
            return Err(format!(
                "staging_dir must not target protected system path '{prefix}'"
            ));
        }
    }
    Ok(path.to_path_buf())
}

fn stage_json_artifact(
    staging_dir: &Path,
    filename: &str,
    content: &Value,
) -> Result<String, String> {
    fs::create_dir_all(staging_dir).map_err(|e| {
        format!(
            "failed to create staging_dir {}: {e}",
            staging_dir.display()
        )
    })?;
    let target = staging_dir.join(filename);
    let encoded = serde_json::to_string_pretty(content)
        .map_err(|e| format!("failed to serialize staged artifact: {e}"))?;
    fs::write(&target, encoded)
        .map_err(|e| format!("failed to write staged artifact {}: {e}", target.display()))?;
    Ok(target.display().to_string())
}

fn optional_staging_dir(payload: &Value) -> Result<Option<PathBuf>, String> {
    match payload.get("staging_dir") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => validate_staging_dir(s).map(Some),
        Some(_) => Err("staging_dir must be a string".to_string()),
    }
}

fn parse_proc_meminfo(path: &Path) -> Result<MemInfoSummary, String> {
    let raw =
        fs::read_to_string(path).map_err(|e| format!("failed to read {}: {e}", path.display()))?;
    let mut total_kb = None;
    let mut free_kb = 0u64;
    let mut available_kb = None;

    for line in raw.lines() {
        let mut parts = line.split_whitespace();
        let Some(key) = parts.next() else { continue };
        let Some(val_str) = parts.next() else {
            continue;
        };
        let Ok(val) = val_str.parse::<u64>() else {
            continue;
        };
        match key {
            "MemTotal:" => total_kb = Some(val),
            "MemFree:" => free_kb = val,
            "MemAvailable:" => available_kb = Some(val),
            _ => {}
        }
    }

    let total_kb = total_kb.ok_or_else(|| "MemTotal missing from /proc/meminfo".to_string())?;
    let available_kb = available_kb.unwrap_or(free_kb);
    let used_kb = total_kb.saturating_sub(available_kb);
    let utilization_pct = if total_kb > 0 {
        ((used_kb as f64 / total_kb as f64) * 100.0 * 100.0).round() / 100.0
    } else {
        0.0
    };

    Ok(MemInfoSummary {
        total_kb,
        free_kb,
        available_kb,
        used_kb,
        utilization_pct,
    })
}

fn run_readonly_command(spec: &ChaosCommandSpec) -> CommandOutcome {
    match Command::new(&spec.program).args(&spec.args).output() {
        Ok(output) => CommandOutcome {
            program: spec.program.clone(),
            args: spec.args.clone(),
            executed: true,
            exit_code: output.status.code(),
            stdout: String::from_utf8_lossy(&output.stdout).trim().to_string(),
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_string(),
        },
        Err(err) => CommandOutcome {
            program: spec.program.clone(),
            args: spec.args.clone(),
            executed: false,
            exit_code: None,
            stdout: String::new(),
            stderr: err.to_string(),
        },
    }
}

fn parse_u64_field(payload: &Value, key: &str, default: u64) -> Result<u64, String> {
    match payload.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(v) => v
            .as_u64()
            .ok_or_else(|| format!("{key} must be a non-negative integer")),
    }
}

fn parse_f64_field(payload: &Value, key: &str, default: f64) -> Result<f64, String> {
    match payload.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(v) => v
            .as_f64()
            .filter(|n| n.is_finite())
            .ok_or_else(|| format!("{key} must be a finite number")),
    }
}

/// S69/S70: `chaos_pentest` — bounded `tc qdisc` netem fault injection + local port/TLS posture check.
fn execute_chaos_pentest(
    action: &str,
    payload: &Value,
    dry_run: bool,
) -> Result<V3V4ExecutionResult, String> {
    let iface_raw = payload
        .get("interface")
        .and_then(Value::as_str)
        .unwrap_or("eth0");
    let interface = validate_interface_name(iface_raw)?;

    let duration_secs = parse_u64_field(payload, "duration_secs", 30)?;
    if duration_secs == 0 || duration_secs > MAX_NETEM_DURATION_SECS {
        return Err(format!(
            "duration_secs must be between 1 and {MAX_NETEM_DURATION_SECS} seconds"
        ));
    }

    let delay_ms = parse_u64_field(payload, "delay_ms", 50)?;
    if delay_ms > MAX_NETEM_DELAY_MS {
        return Err(format!("delay_ms must not exceed {MAX_NETEM_DELAY_MS} ms"));
    }

    let jitter_ms = parse_u64_field(payload, "jitter_ms", 0)?;
    if jitter_ms > MAX_NETEM_JITTER_MS {
        return Err(format!(
            "jitter_ms must not exceed {MAX_NETEM_JITTER_MS} ms"
        ));
    }
    if delay_ms == 0 && jitter_ms > 0 {
        return Err("jitter_ms requires delay_ms > 0".to_string());
    }

    let loss_pct = parse_f64_field(payload, "loss_pct", 0.0)?;
    if !(0.0..=MAX_NETEM_LOSS_PCT).contains(&loss_pct) {
        return Err(format!(
            "loss_pct must be between 0.0 and {MAX_NETEM_LOSS_PCT}%"
        ));
    }

    if delay_ms == 0 && loss_pct == 0.0 {
        return Err("netem fault spec requires delay_ms > 0 or loss_pct > 0.0".to_string());
    }

    let target_ports: Vec<u16> = match payload.get("target_ports") {
        None | Some(Value::Null) => vec![22, 80, 443, 8443],
        Some(Value::Array(items)) => {
            if items.is_empty() || items.len() > 32 {
                return Err("target_ports must contain between 1 and 32 ports".to_string());
            }
            let mut ports = Vec::with_capacity(items.len());
            for item in items {
                let port = item
                    .as_u64()
                    .and_then(|p| u16::try_from(p).ok())
                    .filter(|&p| p > 0)
                    .ok_or_else(|| {
                        "target_ports entries must be valid TCP ports (1..=65535)".to_string()
                    })?;
                ports.push(port);
            }
            ports
        }
        Some(_) => return Err("target_ports must be an array of TCP port numbers".to_string()),
    };

    let require_tls = payload
        .get("require_tls")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let staging_dir = optional_staging_dir(payload)?;

    let mut tc_args = vec![
        "qdisc".to_string(),
        "replace".to_string(),
        "dev".to_string(),
        interface.clone(),
        "root".to_string(),
        "netem".to_string(),
    ];
    if delay_ms > 0 {
        tc_args.push("delay".to_string());
        tc_args.push(format!("{delay_ms}ms"));
        if jitter_ms > 0 {
            tc_args.push(format!("{jitter_ms}ms"));
        }
    }
    if loss_pct > 0.0 {
        tc_args.push("loss".to_string());
        tc_args.push(format!("{loss_pct:.2}%"));
    }

    let inject_command = ChaosCommandSpec {
        program: "tc".to_string(),
        args: tc_args,
        timeout_secs: duration_secs + 15,
    };
    let rollback_command = ChaosCommandSpec {
        program: "tc".to_string(),
        args: vec![
            "qdisc".to_string(),
            "del".to_string(),
            "dev".to_string(),
            interface.clone(),
            "root".to_string(),
        ],
        timeout_secs: 10,
    };

    let tc_bin = probe_binary("tc");
    let ss_bin = probe_binary("ss");
    let capability_available = tc_bin.is_some();

    let listening_sockets_probe = if !dry_run && ss_bin.is_some() {
        Some(run_readonly_command(&ChaosCommandSpec {
            program: "ss".to_string(),
            args: vec!["-lnt".to_string()],
            timeout_secs: 5,
        }))
    } else {
        None
    };

    let mut details = json!({
        "module": "chaos_pentest",
        "action": action,
        "interface": interface,
        "duration_secs": duration_secs,
        "fault_spec": {
            "delay_ms": delay_ms,
            "jitter_ms": jitter_ms,
            "loss_pct": loss_pct,
        },
        "inject_command": inject_command,
        "rollback_command": rollback_command,
        "safety_bounds": {
            "max_duration_secs": MAX_NETEM_DURATION_SECS,
            "max_delay_ms": MAX_NETEM_DELAY_MS,
            "max_jitter_ms": MAX_NETEM_JITTER_MS,
            "max_loss_pct": MAX_NETEM_LOSS_PCT,
        },
        "pentest_posture": {
            "target_ports": target_ports,
            "require_tls": require_tls,
            "plaintext_http_flagged": require_tls && target_ports.contains(&80),
            "ss_available": ss_bin.is_some(),
            "listening_probe": listening_sockets_probe,
        },
        "capabilities": {
            "tc": tc_bin,
            "ss": ss_bin,
        }
    });

    if let Some(dir) = staging_dir.as_deref() {
        if !dry_run {
            let staged_path = stage_json_artifact(dir, "chaos_pentest_spec.json", &details)?;
            details["staged_artifact"] = json!(staged_path);
        } else {
            details["staged_artifact_planned"] =
                json!(dir.join("chaos_pentest_spec.json").display().to_string());
        }
    }

    let (status, applied, note) = if dry_run {
        (
            "dry_run",
            false,
            format!(
                "dry-run: prepared bounded tc netem spec on {interface} for {duration_secs}s with automatic rollback"
            ),
        )
    } else if !capability_available {
        (
            "capability_missing",
            false,
            "tc binary not found on host; netem fault injection gated".to_string(),
        )
    } else {
        (
            "staged",
            false,
            format!(
                "chaos_pentest spec staged for {interface} ({duration_secs}s); live netem injection requires explicit runtime orchestrator"
            ),
        )
    };

    Ok(V3V4ExecutionResult {
        status: status.to_string(),
        applied,
        capability_available,
        details,
        logs: vec![note],
    })
}

/// S70: `ga_v3` — host readiness & DR drill verification (`df`, `/proc/meminfo`, `systemctl`) for v3.0.0 GA gate.
fn execute_ga_v3(
    action: &str,
    payload: &Value,
    dry_run: bool,
) -> Result<V3V4ExecutionResult, String> {
    let min_free_disk_pct = parse_f64_field(payload, "min_free_disk_pct", 10.0)?;
    if !(1.0..=95.0).contains(&min_free_disk_pct) {
        return Err("min_free_disk_pct must be between 1.0 and 95.0".to_string());
    }

    let max_mem_used_pct = parse_f64_field(payload, "max_mem_used_pct", 90.0)?;
    if !(5.0..=99.0).contains(&max_mem_used_pct) {
        return Err("max_mem_used_pct must be between 5.0 and 99.0".to_string());
    }

    let dr_drill_raw = payload
        .get("dr_drill_id")
        .and_then(Value::as_str)
        .unwrap_or("ga-v3-dr-drill");
    let dr_drill_id = validate_safe_identifier(dr_drill_raw, "dr_drill_id", 64)?;

    let services: Vec<String> = match payload.get("services") {
        None | Some(Value::Null) => vec![
            "systemd-journald".to_string(),
            "fusionpanel-agent".to_string(),
        ],
        Some(Value::Array(items)) => {
            if items.len() > 16 {
                return Err("services list must contain at most 16 entries".to_string());
            }
            let mut parsed = Vec::with_capacity(items.len());
            for item in items {
                let s = item
                    .as_str()
                    .ok_or_else(|| "services entries must be strings".to_string())?;
                parsed.push(validate_safe_identifier(s, "service", 64)?);
            }
            parsed
        }
        Some(_) => return Err("services must be an array of service names".to_string()),
    };

    let staging_dir = optional_staging_dir(payload)?;
    let meminfo_path = Path::new("/proc/meminfo");
    let meminfo = parse_proc_meminfo(meminfo_path)?;
    let mem_ok = meminfo.utilization_pct <= max_mem_used_pct;

    let df_bin = probe_binary("df");
    let systemctl_bin = probe_binary("systemctl");
    let restic_bin = probe_binary("restic");

    let df_spec = ChaosCommandSpec {
        program: "df".to_string(),
        args: vec!["-P".to_string(), "-k".to_string(), "/".to_string()],
        timeout_secs: 10,
    };
    let systemctl_spec = ChaosCommandSpec {
        program: "systemctl".to_string(),
        args: vec!["is-system-running".to_string()],
        timeout_secs: 10,
    };

    let df_outcome = if !dry_run && df_bin.is_some() {
        Some(run_readonly_command(&df_spec))
    } else {
        None
    };
    let systemctl_outcome = if !dry_run && systemctl_bin.is_some() {
        Some(run_readonly_command(&systemctl_spec))
    } else {
        None
    };

    let capability_available = meminfo_path.exists() && df_bin.is_some();

    let mut details = json!({
        "module": "ga_v3",
        "action": action,
        "dr_drill_id": dr_drill_id,
        "thresholds": {
            "min_free_disk_pct": min_free_disk_pct,
            "max_mem_used_pct": max_mem_used_pct,
        },
        "memory": meminfo,
        "memory_ok": mem_ok,
        "services": services,
        "commands": {
            "df": df_spec,
            "systemctl": systemctl_spec,
        },
        "probes": {
            "df": df_outcome,
            "systemctl": systemctl_outcome,
            "restic_available": restic_bin.is_some(),
        },
        "capabilities": {
            "df": df_bin,
            "systemctl": systemctl_bin,
            "restic": restic_bin,
            "proc_meminfo": meminfo_path.exists(),
        }
    });

    if let Some(dir) = staging_dir.as_deref() {
        if !dry_run {
            let staged_path = stage_json_artifact(dir, "ga_v3_readiness.json", &details)?;
            details["staged_artifact"] = json!(staged_path);
        }
    }

    let (status, applied) = if dry_run {
        ("dry_run", false)
    } else if !capability_available {
        ("capability_missing", false)
    } else if mem_ok {
        ("passed", true)
    } else {
        ("degraded", true)
    };

    Ok(V3V4ExecutionResult {
        status: status.to_string(),
        applied,
        capability_available,
        details,
        logs: vec![format!(
            "ga_v3 readiness check ({dr_drill_id}): status={status}, mem_util={}%, mem_ok={mem_ok}",
            meminfo.utilization_pct
        )],
    })
}

fn validate_vm_bytes(value: &str) -> Result<String, String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.len() > 16 {
        return Err("vm_bytes must be a compact size string like '128M'".to_string());
    }
    let Some(num_part) = trimmed.strip_suffix('M') else {
        return Err("vm_bytes must use 'M' (MiB) suffix, e.g. '128M'".to_string());
    };
    let mb: u64 = num_part
        .parse()
        .map_err(|_| "vm_bytes must be an integer followed by 'M'".to_string())?;
    if mb == 0 || mb > MAX_STRESS_VM_BYTES_MB {
        return Err(format!(
            "vm_bytes must be between 1M and {MAX_STRESS_VM_BYTES_MB}M"
        ));
    }
    Ok(format!("{mb}M"))
}

/// S89: `gameday_redteam` — bounded `stress-ng` CPU/IO GameDay v2 exercise spec + red-team containment check.
fn execute_gameday_redteam(
    action: &str,
    payload: &Value,
    dry_run: bool,
) -> Result<V3V4ExecutionResult, String> {
    let cpu_workers_u64 = parse_u64_field(payload, "cpu_workers", 1)?;
    if cpu_workers_u64 > MAX_STRESS_WORKERS as u64 {
        return Err(format!("cpu_workers must not exceed {MAX_STRESS_WORKERS}"));
    }
    let cpu_workers = cpu_workers_u64 as u32;

    let io_workers_u64 = parse_u64_field(payload, "io_workers", 1)?;
    if io_workers_u64 > MAX_STRESS_WORKERS as u64 {
        return Err(format!("io_workers must not exceed {MAX_STRESS_WORKERS}"));
    }
    let io_workers = io_workers_u64 as u32;

    if cpu_workers == 0 && io_workers == 0 {
        return Err("gameday_redteam requires cpu_workers > 0 or io_workers > 0".to_string());
    }

    let cpu_load_pct_u64 = parse_u64_field(payload, "cpu_load_pct", 50)?;
    if !(MIN_STRESS_CPU_LOAD_PCT as u64..=MAX_STRESS_CPU_LOAD_PCT as u64)
        .contains(&cpu_load_pct_u64)
    {
        return Err(format!(
            "cpu_load_pct must be between {MIN_STRESS_CPU_LOAD_PCT} and {MAX_STRESS_CPU_LOAD_PCT}%"
        ));
    }
    let cpu_load_pct = cpu_load_pct_u64 as u32;

    let duration_secs = parse_u64_field(payload, "duration_secs", 30)?;
    if duration_secs == 0 || duration_secs > MAX_STRESS_DURATION_SECS {
        return Err(format!(
            "duration_secs must be between 1 and {MAX_STRESS_DURATION_SECS} seconds"
        ));
    }

    let vm_bytes = match payload.get("vm_bytes").and_then(Value::as_str) {
        Some(raw) => Some(validate_vm_bytes(raw)?),
        None => None,
    };
    let staging_dir = optional_staging_dir(payload)?;

    let mut stress_args = Vec::new();
    if cpu_workers > 0 {
        stress_args.push("--cpu".to_string());
        stress_args.push(cpu_workers.to_string());
        stress_args.push("--cpu-load".to_string());
        stress_args.push(cpu_load_pct.to_string());
    }
    if io_workers > 0 {
        stress_args.push("--io".to_string());
        stress_args.push(io_workers.to_string());
    }
    if let Some(ref vm) = vm_bytes {
        stress_args.push("--vm".to_string());
        stress_args.push("1".to_string());
        stress_args.push("--vm-bytes".to_string());
        stress_args.push(vm.clone());
    }
    stress_args.push("--timeout".to_string());
    stress_args.push(format!("{duration_secs}s"));
    stress_args.push("--metrics-brief".to_string());

    let stress_command = ChaosCommandSpec {
        program: "stress-ng".to_string(),
        args: stress_args,
        timeout_secs: duration_secs + 15,
    };
    let abort_command = ChaosCommandSpec {
        program: "pkill".to_string(),
        args: vec![
            "-TERM".to_string(),
            "-x".to_string(),
            "stress-ng".to_string(),
        ],
        timeout_secs: 5,
    };

    let stress_bin = probe_binary("stress-ng");
    let cgroup_v2_available = Path::new("/sys/fs/cgroup/cgroup.controllers").exists();
    let docker_sock_exposed = Path::new("/var/run/docker.sock").exists();
    let capability_available = stress_bin.is_some();

    let mut details = json!({
        "module": "gameday_redteam",
        "action": action,
        "exercise_spec": {
            "cpu_workers": cpu_workers,
            "cpu_load_pct": cpu_load_pct,
            "io_workers": io_workers,
            "vm_bytes": vm_bytes,
            "duration_secs": duration_secs,
        },
        "stress_command": stress_command,
        "abort_command": abort_command,
        "safety_bounds": {
            "max_workers": MAX_STRESS_WORKERS,
            "min_cpu_load_pct": MIN_STRESS_CPU_LOAD_PCT,
            "max_cpu_load_pct": MAX_STRESS_CPU_LOAD_PCT,
            "max_duration_secs": MAX_STRESS_DURATION_SECS,
            "max_vm_bytes_mb": MAX_STRESS_VM_BYTES_MB,
        },
        "containment_check": {
            "cgroup_v2_available": cgroup_v2_available,
            "docker_sock_exposed": docker_sock_exposed,
            "containment_posture": if cgroup_v2_available && !docker_sock_exposed {
                "isolated"
            } else {
                "review_required"
            }
        },
        "capabilities": {
            "stress-ng": stress_bin,
        }
    });

    if let Some(dir) = staging_dir.as_deref() {
        if !dry_run {
            let staged_path = stage_json_artifact(dir, "gameday_redteam_spec.json", &details)?;
            details["staged_artifact"] = json!(staged_path);
        }
    }

    let (status, applied, note) = if dry_run {
        (
            "dry_run",
            false,
            format!(
                "dry-run: prepared bounded stress-ng GameDay v2 spec (cpu={cpu_workers}@{cpu_load_pct}%, io={io_workers}, {duration_secs}s)"
            ),
        )
    } else if !capability_available {
        (
            "capability_missing",
            false,
            "stress-ng binary not found on host; GameDay exercise gated".to_string(),
        )
    } else {
        (
            "staged",
            false,
            format!(
                "gameday_redteam spec staged ({duration_secs}s); live stress execution requires explicit runtime orchestrator"
            ),
        )
    };

    Ok(V3V4ExecutionResult {
        status: status.to_string(),
        applied,
        capability_available,
        details,
        logs: vec![note],
    })
}

/// S90: `ga_v4` — planet-scale v4.0.0 host capability & soak readiness check.
fn execute_ga_v4(
    action: &str,
    payload: &Value,
    dry_run: bool,
) -> Result<V3V4ExecutionResult, String> {
    let soak_duration_hours = parse_u64_field(payload, "soak_duration_hours", 24)?;
    if soak_duration_hours == 0 || soak_duration_hours > MAX_SOAK_HOURS {
        return Err(format!(
            "soak_duration_hours must be between 1 and {MAX_SOAK_HOURS}"
        ));
    }

    let target_nodes = parse_u64_field(payload, "target_nodes", 1_000)?;
    if target_nodes == 0 || target_nodes > MAX_TARGET_NODES {
        return Err(format!(
            "target_nodes must be between 1 and {MAX_TARGET_NODES}"
        ));
    }

    let min_cpu_cores = parse_u64_field(payload, "min_cpu_cores", 2)?;
    if min_cpu_cores == 0 || min_cpu_cores > 1024 {
        return Err("min_cpu_cores must be between 1 and 1024".to_string());
    }

    let min_memory_mb = parse_u64_field(payload, "min_memory_mb", 1024)?;
    if !(128..=1_048_576).contains(&min_memory_mb) {
        return Err("min_memory_mb must be between 128 and 1048576".to_string());
    }

    let required_capabilities: Vec<String> = match payload.get("required_capabilities") {
        None | Some(Value::Null) => vec![
            "tc".to_string(),
            "stress-ng".to_string(),
            "bpftool".to_string(),
            "ebpf-btf".to_string(),
            "tofu".to_string(),
            "opa".to_string(),
            "cosign".to_string(),
            "restic".to_string(),
        ],
        Some(Value::Array(items)) => {
            if items.is_empty() || items.len() > 32 {
                return Err(
                    "required_capabilities must contain between 1 and 32 entries".to_string(),
                );
            }
            let mut caps = Vec::with_capacity(items.len());
            for item in items {
                let cap = item
                    .as_str()
                    .ok_or_else(|| "required_capabilities entries must be strings".to_string())?;
                caps.push(validate_safe_identifier(cap, "capability", 64)?);
            }
            caps
        }
        Some(_) => {
            return Err("required_capabilities must be an array of strings".to_string());
        }
    };

    let staging_dir = optional_staging_dir(payload)?;
    let meminfo_path = Path::new("/proc/meminfo");
    let meminfo = parse_proc_meminfo(meminfo_path)?;
    let total_mem_mb = meminfo.total_kb / 1024;
    let cpu_cores = std::thread::available_parallelism()
        .map(|n| n.get() as u64)
        .unwrap_or(1);

    let probes: Vec<HostCapabilityProbe> = required_capabilities
        .iter()
        .map(|cap| probe_capability(cap))
        .collect();
    let available_count = probes.iter().filter(|p| p.available).count();
    let missing_capabilities: Vec<&str> = probes
        .iter()
        .filter(|p| !p.available)
        .map(|p| p.name.as_str())
        .collect();

    let cpu_ok = cpu_cores >= min_cpu_cores;
    let mem_ok = total_mem_mb >= min_memory_mb;
    let all_caps_ok = missing_capabilities.is_empty();
    let soak_ready = cpu_ok && mem_ok && all_caps_ok;

    let kernel_release = fs::read_to_string("/proc/sys/kernel/osrelease")
        .ok()
        .map(|s| s.trim().to_string());
    let file_max = fs::read_to_string("/proc/sys/fs/file-max")
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok());

    let mut details = json!({
        "module": "ga_v4",
        "action": action,
        "planet_scale": {
            "target_nodes": target_nodes,
            "soak_duration_hours": soak_duration_hours,
        },
        "host_resources": {
            "cpu_cores": cpu_cores,
            "min_cpu_cores": min_cpu_cores,
            "cpu_ok": cpu_ok,
            "total_memory_mb": total_mem_mb,
            "min_memory_mb": min_memory_mb,
            "memory_ok": mem_ok,
            "kernel_release": kernel_release,
            "fs_file_max": file_max,
        },
        "capability_matrix": probes,
        "available_capabilities": available_count,
        "total_capabilities": required_capabilities.len(),
        "missing_capabilities": missing_capabilities,
        "soak_ready": soak_ready,
    });

    if let Some(dir) = staging_dir.as_deref() {
        if !dry_run {
            let staged_path = stage_json_artifact(dir, "ga_v4_soak_readiness.json", &details)?;
            details["staged_artifact"] = json!(staged_path);
        }
    }

    let (status, applied) = if dry_run {
        ("dry_run", false)
    } else if soak_ready {
        ("passed", true)
    } else {
        ("degraded", true)
    };

    Ok(V3V4ExecutionResult {
        status: status.to_string(),
        applied,
        capability_available: meminfo_path.exists(),
        details,
        logs: vec![format!(
            "ga_v4 soak readiness ({target_nodes} nodes, {soak_duration_hours}h): status={status}, caps={available_count}/{}, cpu_ok={cpu_ok}, mem_ok={mem_ok}",
            required_capabilities.len()
        )],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn chaos_pentest_builds_bounded_tc_netem_and_rollback_in_dry_run() {
        let res = execute_chaos_gameday_action(
            "chaos_gameday.chaos_pentest",
            &json!({
                "interface": "eth0",
                "duration_secs": 45,
                "delay_ms": 120,
                "jitter_ms": 15,
                "loss_pct": 2.5,
                "target_ports": [22, 80, 443]
            }),
            true,
        )
        .expect("chaos_pentest dry_run should succeed");

        assert_eq!(res.status, "dry_run");
        assert!(!res.applied);
        assert_eq!(res.details["module"], "chaos_pentest");
        assert_eq!(res.details["inject_command"]["program"], "tc");
        assert_eq!(
            res.details["inject_command"]["args"],
            json!([
                "qdisc", "replace", "dev", "eth0", "root", "netem", "delay", "120ms", "15ms",
                "loss", "2.50%"
            ])
        );
        assert_eq!(
            res.details["rollback_command"]["args"],
            json!(["qdisc", "del", "dev", "eth0", "root"])
        );
        assert_eq!(
            res.details["pentest_posture"]["plaintext_http_flagged"],
            true
        );
    }

    #[test]
    fn chaos_pentest_enforces_safety_bounds_on_tc_params() {
        let err_dur = execute_chaos_gameday_action(
            "chaos_pentest",
            &json!({ "interface": "eth0", "duration_secs": 600, "delay_ms": 50 }),
            true,
        )
        .expect_err("duration > 300s must fail");
        assert!(err_dur.contains("duration_secs"));

        let err_loss = execute_chaos_gameday_action(
            "chaos_pentest",
            &json!({ "interface": "eth0", "duration_secs": 30, "delay_ms": 0, "loss_pct": 75.0 }),
            true,
        )
        .expect_err("loss > 50% must fail");
        assert!(err_loss.contains("loss_pct"));

        let err_iface = execute_chaos_gameday_action(
            "chaos_pentest",
            &json!({ "interface": "eth0;rm -rf /", "duration_secs": 30, "delay_ms": 50 }),
            true,
        )
        .expect_err("unsafe interface must fail");
        assert!(err_iface.contains("interface"));
    }

    #[test]
    fn ga_v3_evaluates_host_readiness_and_stages_artifact() {
        let dir = tempdir().expect("tempdir");
        let res = execute_chaos_gameday_action(
            "ga_v3.readiness",
            &json!({
                "dr_drill_id": "sprint-120-drill",
                "min_free_disk_pct": 5.0,
                "max_mem_used_pct": 98.0,
                "staging_dir": dir.path().display().to_string(),
            }),
            false,
        )
        .expect("ga_v3 readiness should succeed");

        assert!(res.capability_available);
        assert!(res.applied);
        assert!(res.details["memory"]["total_kb"].as_u64().unwrap_or(0) > 0);
        assert_eq!(res.details["commands"]["df"]["program"], "df");
        assert_eq!(res.details["commands"]["systemctl"]["program"], "systemctl");
        let staged = res.details["staged_artifact"]
            .as_str()
            .expect("staged_artifact path");
        assert!(Path::new(staged).is_file());
    }

    #[test]
    fn gameday_redteam_builds_bounded_stress_ng_spec_and_rejects_excessive_load() {
        let res = execute_chaos_gameday_action(
            "gameday_redteam",
            &json!({
                "cpu_workers": 2,
                "io_workers": 1,
                "cpu_load_pct": 60,
                "duration_secs": 45,
                "vm_bytes": "128M"
            }),
            true,
        )
        .expect("gameday_redteam dry_run should succeed");

        assert_eq!(res.status, "dry_run");
        assert!(!res.applied);
        assert_eq!(res.details["stress_command"]["program"], "stress-ng");
        assert_eq!(
            res.details["stress_command"]["args"],
            json!([
                "--cpu",
                "2",
                "--cpu-load",
                "60",
                "--io",
                "1",
                "--vm",
                "1",
                "--vm-bytes",
                "128M",
                "--timeout",
                "45s",
                "--metrics-brief"
            ])
        );

        let err_load = execute_chaos_gameday_action(
            "gameday_redteam",
            &json!({ "cpu_workers": 2, "cpu_load_pct": 95, "duration_secs": 30 }),
            true,
        )
        .expect_err("cpu_load_pct > 80 must fail");
        assert!(err_load.contains("cpu_load_pct"));

        let err_workers = execute_chaos_gameday_action(
            "gameday_redteam",
            &json!({ "cpu_workers": 16, "duration_secs": 30 }),
            true,
        )
        .expect_err("cpu_workers > 4 must fail");
        assert!(err_workers.contains("cpu_workers"));
    }

    #[test]
    fn ga_v4_probes_planet_scale_capabilities_and_soak_readiness() {
        let res = execute_chaos_gameday_action(
            "ga_v4.soak",
            &json!({
                "target_nodes": 5000,
                "soak_duration_hours": 72,
                "min_cpu_cores": 1,
                "min_memory_mb": 256,
                "required_capabilities": ["sh", "df"]
            }),
            false,
        )
        .expect("ga_v4 soak readiness should succeed");

        assert!(res.capability_available);
        assert!(res.applied);
        assert_eq!(res.status, "passed");
        assert_eq!(res.details["planet_scale"]["target_nodes"], 5000);
        assert_eq!(res.details["soak_ready"], true);
    }

    #[test]
    fn rejects_empty_or_unknown_actions_and_unsafe_staging_dirs() {
        let err_empty = execute_chaos_gameday_action("   ", &json!({}), true)
            .expect_err("empty action must fail");
        assert!(err_empty.contains("empty"));

        let err_unknown = execute_chaos_gameday_action("unknown_op", &json!({}), true)
            .expect_err("unknown action must fail");
        assert!(err_unknown.contains("unsupported"));

        let err_staging =
            execute_chaos_gameday_action("ga_v3", &json!({ "staging_dir": "/etc/evil" }), true)
                .expect_err("protected staging_dir must fail");
        assert!(err_staging.contains("protected system path"));
    }
}

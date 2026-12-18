#![forbid(unsafe_code)]

use fusionpanel_agent_protocol::v3v4::V3V4ExecutionResult;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

const STANDARD_BIN_DIRS: &[&str] = &[
    "/usr/bin",
    "/usr/sbin",
    "/bin",
    "/sbin",
    "/usr/local/bin",
    "/usr/local/sbin",
];

const SHELL_METACHARS: &[char] = &[
    ';', '|', '&', '$', '`', '>', '<', '(', ')', '{', '}', '\n', '\r',
];

const DEFAULT_IAC_WORKDIR: &str = "/var/lib/fusionpanel/iac";
const DEFAULT_OPA_QUERY: &str = "data.fusionpanel.admission.allow";
const DEFAULT_PROFILE_OUTPUT: &str = "/var/lib/fusionpanel/profiles/cpu.perf.data";
const DEFAULT_SLSA_PREDICATE_TYPE: &str = "https://slsa.dev/provenance/v1";
const OPENVEX_PREDICATE_TYPE: &str = "https://openvex.dev/ns/v0.2.0";

/// Structured host command specification built by governance & IaC drivers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandSpec {
    pub program: String,
    pub args: Vec<String>,
    pub envs: BTreeMap<String, String>,
    pub working_dir: Option<String>,
}

/// Snapshot of `/proc/loadavg` used for host pressure context during profiling and SLO checks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoadAvgSnapshot {
    pub load_1m: f64,
    pub load_5m: f64,
    pub load_15m: f64,
    pub runnable_entities: u64,
    pub total_entities: u64,
}

/// Executes a Bloque 14 (`governance_iac`) host driver action with capability gating and dry-run support.
pub fn execute_governance_iac_action(
    action: &str,
    payload: &Value,
    dry_run: bool,
) -> Result<V3V4ExecutionResult, String> {
    let normalized = action.trim();
    if normalized.is_empty() {
        return Err("governance_iac action must not be empty".to_string());
    }

    let effective_dry_run = dry_run
        || payload
            .get("dry_run")
            .and_then(Value::as_bool)
            .unwrap_or(false);

    match normalized {
        "iac_parity" | "iac_plan" | "tofu_plan" | "plan" => {
            execute_iac_parity(payload, "plan", effective_dry_run)
        }
        "iac_apply" | "tofu_apply" | "apply" => {
            execute_iac_parity(payload, "apply", effective_dry_run)
        }
        "iac_drift_check" | "crossplane_drift" | "drift_check" => {
            execute_iac_parity(payload, "drift_check", effective_dry_run)
        }
        "policy_engine" | "policy_eval" | "opa_eval" | "eval" => {
            execute_policy_engine(payload, "opa_eval", effective_dry_run)
        }
        "cel_eval" | "admission_eval" => {
            execute_policy_engine(payload, "cel_eval", effective_dry_run)
        }
        "policy_bundle_stage" | "bundle_stage" => {
            execute_policy_engine(payload, "bundle_stage", effective_dry_run)
        }
        "deep_observability" | "ebpf_profile" | "profile_sample" => {
            execute_ebpf_profile(payload, effective_dry_run)
        }
        "slo_burn_check" | "slo_burn" => execute_slo_burn_check(payload, effective_dry_run),
        "live_migration" | "volume_sync" | "rbd_mirror_sync" | "drbd_sync" => {
            execute_live_migration(payload, normalized, false, effective_dry_run)
        }
        "volume_cutover" | "rbd_cutover" | "drbd_cutover" | "cutover" => {
            execute_live_migration(payload, normalized, true, effective_dry_run)
        }
        "slsa_l4" | "slsa_verify" | "verify_provenance" => {
            execute_slsa_l4(payload, "slsa_verify", effective_dry_run)
        }
        "vex_verify" | "openvex_verify" | "supply_chain_gate" => {
            execute_slsa_l4(payload, "vex_verify", effective_dry_run)
        }
        other => Err(format!("unsupported governance_iac action: {other}")),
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

fn optional_str<'a>(payload: &'a Value, key: &str) -> Result<Option<&'a str>, String> {
    match payload.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.as_str())),
        Some(_) => Err(format!("field '{key}' must be a string")),
    }
}

fn required_str<'a>(payload: &'a Value, key: &str) -> Result<&'a str, String> {
    payload
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing required string field '{key}'"))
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

fn validate_pool_or_image(value: &str, field: &str) -> Result<String, String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.len() > 256 {
        return Err(format!("{field} must be between 1 and 256 characters"));
    }
    if trimmed.starts_with('-') || trimmed.starts_with('/') || trimmed.ends_with('/') {
        return Err(format!("{field} contains invalid leading/trailing token"));
    }
    if trimmed.split('/').any(|seg| seg.is_empty() || seg == "..") {
        return Err(format!("{field} contains empty segment or '..' traversal"));
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"._-/".contains(&b))
    {
        return Err(format!("{field} contains unsupported characters"));
    }
    Ok(trimmed.to_string())
}

fn validate_safe_abs_path(value: &str, field: &str) -> Result<String, String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.len() > 1024 {
        return Err(format!("{field} must be between 1 and 1024 characters"));
    }
    if trimmed.contains('\0') || trimmed.chars().any(char::is_control) {
        return Err(format!("{field} contains control or null characters"));
    }
    if trimmed.chars().any(|c| SHELL_METACHARS.contains(&c)) {
        return Err(format!("{field} contains forbidden shell metacharacters"));
    }
    let path = Path::new(trimmed);
    if !path.is_absolute() {
        return Err(format!("{field} must be an absolute path"));
    }
    for component in path.components() {
        if matches!(component, Component::ParentDir) {
            return Err(format!("{field} must not contain '..' traversal"));
        }
    }
    Ok(trimmed.to_string())
}

fn validate_safe_token(value: &str, field: &str, max_len: usize) -> Result<String, String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.len() > max_len {
        return Err(format!(
            "{field} must be between 1 and {max_len} characters"
        ));
    }
    if trimmed.contains('\0')
        || trimmed.chars().any(char::is_control)
        || trimmed.chars().any(char::is_whitespace)
        || trimmed.chars().any(|c| SHELL_METACHARS.contains(&c))
    {
        return Err(format!(
            "{field} contains forbidden whitespace, control, or shell metacharacters"
        ));
    }
    if trimmed.starts_with('-') || trimmed.split('/').any(|seg| seg == "..") {
        return Err(format!("{field} contains invalid leading '-' or '..'"));
    }
    Ok(trimmed.to_string())
}

fn validate_cel_expression(value: &str) -> Result<String, String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.len() > 2048 {
        return Err("expression must be between 1 and 2048 characters".to_string());
    }
    if trimmed.contains('\0') || trimmed.chars().any(char::is_control) {
        return Err("expression contains control or null characters".to_string());
    }
    Ok(trimmed.to_string())
}

fn run_or_stage(
    module: &str,
    action: &str,
    required_binary: &str,
    spec: CommandSpec,
    metadata: Value,
    dry_run: bool,
    execute_when_capable: bool,
) -> Result<V3V4ExecutionResult, String> {
    let binary_path = probe_binary(required_binary);
    let capability_available = binary_path.is_some();

    if dry_run {
        return Ok(V3V4ExecutionResult {
            status: "dry_run".to_string(),
            applied: false,
            capability_available,
            details: json!({
                "module": module,
                "action": action,
                "dry_run": true,
                "required_binary": required_binary,
                "binary_path": binary_path,
                "command": spec,
                "metadata": metadata,
            }),
            logs: vec![format!(
                "{module}.{action}: dry-run staged command '{}' (capability_available={capability_available})",
                spec.program
            )],
        });
    }

    let Some(resolved_bin) = binary_path else {
        return Ok(V3V4ExecutionResult {
            status: "capability_unavailable".to_string(),
            applied: false,
            capability_available: false,
            details: json!({
                "module": module,
                "action": action,
                "dry_run": false,
                "required_binary": required_binary,
                "binary_path": Value::Null,
                "command": spec,
                "metadata": metadata,
            }),
            logs: vec![format!(
                "{module}.{action}: required host binary '{required_binary}' not found; execution gated"
            )],
        });
    };

    if !execute_when_capable {
        return Ok(V3V4ExecutionResult {
            status: "staged".to_string(),
            applied: false,
            capability_available: true,
            details: json!({
                "module": module,
                "action": action,
                "dry_run": false,
                "required_binary": required_binary,
                "binary_path": resolved_bin,
                "command": spec,
                "metadata": metadata,
            }),
            logs: vec![format!(
                "{module}.{action}: staged command '{}' with verified host binary",
                spec.program
            )],
        });
    }

    let mut cmd = Command::new(&resolved_bin);
    cmd.args(&spec.args)
        .envs(&spec.envs)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(dir) = &spec.working_dir {
        cmd.current_dir(dir);
    }

    let output = cmd
        .output()
        .map_err(|err| format!("{module}.{action}: failed to spawn '{resolved_bin}': {err}"))?;
    let exit_code = output.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();

    if !output.status.success() {
        return Err(format!(
            "{module}.{action}: command '{}' exited with status {exit_code}: {stderr}",
            spec.program
        ));
    }

    Ok(V3V4ExecutionResult {
        status: "applied".to_string(),
        applied: true,
        capability_available: true,
        details: json!({
            "module": module,
            "action": action,
            "dry_run": false,
            "required_binary": required_binary,
            "binary_path": resolved_bin,
            "command": spec,
            "metadata": metadata,
            "exit_code": exit_code,
            "stdout": stdout,
            "stderr": stderr,
        }),
        logs: vec![format!(
            "{module}.{action}: executed '{}' (exit_code={exit_code})",
            spec.program
        )],
    })
}

/// S81: OpenTofu (`tofu plan` / `tofu apply -auto-approve`) & Crossplane drift check.
fn execute_iac_parity(
    payload: &Value,
    default_mode: &str,
    dry_run: bool,
) -> Result<V3V4ExecutionResult, String> {
    let mode = optional_str(payload, "mode")?
        .unwrap_or(default_mode)
        .trim()
        .to_ascii_lowercase();
    let engine = optional_str(payload, "engine")?
        .unwrap_or("opentofu")
        .trim()
        .to_ascii_lowercase();

    let workdir = validate_safe_abs_path(
        optional_str(payload, "workdir")?.unwrap_or(DEFAULT_IAC_WORKDIR),
        "workdir",
    )?;
    let workspace = optional_str(payload, "workspace")?
        .map(|w| validate_safe_identifier(w, "workspace", 64))
        .transpose()?;
    let var_file = optional_str(payload, "var_file")?
        .map(|p| validate_safe_abs_path(p, "var_file"))
        .transpose()?;
    let out_plan = optional_str(payload, "out_plan")?
        .map(|p| validate_safe_abs_path(p, "out_plan"))
        .transpose()?;

    let mut envs = BTreeMap::new();
    envs.insert("TF_IN_AUTOMATION".to_string(), "1".to_string());
    if let Some(ws) = &workspace {
        envs.insert("TF_WORKSPACE".to_string(), ws.clone());
    }

    match (engine.as_str(), mode.as_str()) {
        ("opentofu" | "tofu", "plan") => {
            let mut args = vec![
                "plan".to_string(),
                "-input=false".to_string(),
                "-no-color".to_string(),
            ];
            if let Some(vf) = &var_file {
                args.push(format!("-var-file={vf}"));
            }
            if let Some(out) = &out_plan {
                args.push(format!("-out={out}"));
            }
            let spec = CommandSpec {
                program: "tofu".to_string(),
                args,
                envs,
                working_dir: Some(workdir),
            };
            run_or_stage(
                "iac_parity",
                "tofu_plan",
                "tofu",
                spec,
                json!({
                    "engine": "opentofu",
                    "mode": "plan",
                    "workspace": workspace,
                    "var_file": var_file,
                    "out_plan": out_plan,
                }),
                dry_run,
                false,
            )
        }
        ("opentofu" | "tofu", "apply") => {
            let mut args = vec![
                "apply".to_string(),
                "-auto-approve".to_string(),
                "-input=false".to_string(),
                "-no-color".to_string(),
            ];
            if let Some(vf) = &var_file {
                args.push(format!("-var-file={vf}"));
            }
            if let Some(plan_file) = &out_plan {
                args.push(plan_file.clone());
            }
            let spec = CommandSpec {
                program: "tofu".to_string(),
                args,
                envs,
                working_dir: Some(workdir),
            };
            run_or_stage(
                "iac_parity",
                "tofu_apply",
                "tofu",
                spec,
                json!({
                    "engine": "opentofu",
                    "mode": "apply",
                    "auto_approve": true,
                    "workspace": workspace,
                    "var_file": var_file,
                    "plan_file": out_plan,
                }),
                dry_run,
                false,
            )
        }
        ("opentofu" | "tofu", "drift_check") => {
            let mut args = vec![
                "plan".to_string(),
                "-detailed-exitcode".to_string(),
                "-input=false".to_string(),
                "-no-color".to_string(),
            ];
            if let Some(vf) = &var_file {
                args.push(format!("-var-file={vf}"));
            }
            let spec = CommandSpec {
                program: "tofu".to_string(),
                args,
                envs,
                working_dir: Some(workdir),
            };
            run_or_stage(
                "iac_parity",
                "drift_check",
                "tofu",
                spec,
                json!({
                    "engine": "opentofu",
                    "mode": "drift_check",
                    "workspace": workspace,
                }),
                dry_run,
                false,
            )
        }
        ("crossplane", "drift_check" | "plan") => {
            let resource_kind = validate_safe_identifier(
                optional_str(payload, "resource_kind")?.unwrap_or("managed"),
                "resource_kind",
                128,
            )?;
            let resource_name = optional_str(payload, "resource_name")?
                .map(|n| validate_safe_identifier(n, "resource_name", 128))
                .transpose()?;
            let mut args = vec!["get".to_string(), resource_kind.clone()];
            if let Some(name) = &resource_name {
                args.push(name.clone());
            }
            args.push("-o".to_string());
            args.push("json".to_string());

            let spec = CommandSpec {
                program: "kubectl".to_string(),
                args,
                envs: BTreeMap::new(),
                working_dir: Some(workdir),
            };
            run_or_stage(
                "iac_parity",
                "crossplane_drift_check",
                "kubectl",
                spec,
                json!({
                    "engine": "crossplane",
                    "mode": mode,
                    "resource_kind": resource_kind,
                    "resource_name": resource_name,
                }),
                dry_run,
                false,
            )
        }
        ("crossplane", other_mode) => Err(format!(
            "unsupported crossplane iac_parity mode '{other_mode}' (expected 'drift_check' or 'plan')"
        )),
        (other_engine, _) => Err(format!(
            "unsupported iac_parity engine '{other_engine}' (expected 'opentofu' or 'crossplane')"
        )),
    }
}

/// S82: OPA (`opa eval`) / CEL admission policy evaluation & bundle staging.
fn execute_policy_engine(
    payload: &Value,
    mode: &str,
    dry_run: bool,
) -> Result<V3V4ExecutionResult, String> {
    let enforcement = validate_safe_identifier(
        optional_str(payload, "enforcement")?.unwrap_or("enforce"),
        "enforcement",
        32,
    )?;
    if !matches!(enforcement.as_str(), "enforce" | "warn" | "audit") {
        return Err(format!(
            "unsupported policy enforcement mode '{enforcement}' (expected enforce, warn, or audit)"
        ));
    }

    match mode {
        "opa_eval" => {
            let bundle_path = optional_str(payload, "bundle_path")?
                .map(|p| validate_safe_abs_path(p, "bundle_path"))
                .transpose()?;
            let policy_path = optional_str(payload, "policy_path")?
                .map(|p| validate_safe_abs_path(p, "policy_path"))
                .transpose()?;
            if bundle_path.is_none() && policy_path.is_none() {
                return Err("opa_eval requires either 'policy_path' or 'bundle_path'".to_string());
            }

            let query = validate_safe_token(
                optional_str(payload, "query")?.unwrap_or(DEFAULT_OPA_QUERY),
                "query",
                256,
            )?;
            let input_path = optional_str(payload, "input_path")?
                .map(|p| validate_safe_abs_path(p, "input_path"))
                .transpose()?;

            let mut args = vec!["eval".to_string(), "--format=json".to_string()];
            if let Some(bundle) = &bundle_path {
                args.push("--bundle".to_string());
                args.push(bundle.clone());
            }
            if let Some(policy) = &policy_path {
                args.push("--data".to_string());
                args.push(policy.clone());
            }
            if let Some(input) = &input_path {
                args.push("--input".to_string());
                args.push(input.clone());
            }
            args.push(query.clone());

            let spec = CommandSpec {
                program: "opa".to_string(),
                args,
                envs: BTreeMap::new(),
                working_dir: None,
            };
            run_or_stage(
                "policy_engine",
                "opa_eval",
                "opa",
                spec,
                json!({
                    "language": "rego",
                    "enforcement": enforcement,
                    "query": query,
                    "bundle_path": bundle_path,
                    "policy_path": policy_path,
                    "input_path": input_path,
                }),
                dry_run,
                false,
            )
        }
        "bundle_stage" => {
            let bundle_path =
                validate_safe_abs_path(required_str(payload, "bundle_path")?, "bundle_path")?;
            let policy_id = optional_str(payload, "policy_id")?
                .map(|id| validate_safe_identifier(id, "policy_id", 128))
                .transpose()?;
            let spec = CommandSpec {
                program: "opa".to_string(),
                args: vec![
                    "check".to_string(),
                    "--bundle".to_string(),
                    bundle_path.clone(),
                ],
                envs: BTreeMap::new(),
                working_dir: None,
            };
            run_or_stage(
                "policy_engine",
                "bundle_stage",
                "opa",
                spec,
                json!({
                    "language": "rego",
                    "enforcement": enforcement,
                    "bundle_path": bundle_path,
                    "policy_id": policy_id,
                }),
                dry_run,
                false,
            )
        }
        "cel_eval" => {
            let expression = validate_cel_expression(required_str(payload, "expression")?)?;
            let policy_id = optional_str(payload, "policy_id")?
                .map(|id| validate_safe_identifier(id, "policy_id", 128))
                .transpose()?;
            let input_path = optional_str(payload, "input_path")?
                .map(|p| validate_safe_abs_path(p, "input_path"))
                .transpose()?;

            let mut args = vec!["--expression".to_string(), expression.clone()];
            if let Some(input) = &input_path {
                args.push("--input".to_string());
                args.push(input.clone());
            }
            let spec = CommandSpec {
                program: "cel-eval".to_string(),
                args,
                envs: BTreeMap::new(),
                working_dir: None,
            };
            run_or_stage(
                "policy_engine",
                "cel_eval",
                "cel-eval",
                spec,
                json!({
                    "language": "cel",
                    "enforcement": enforcement,
                    "policy_id": policy_id,
                    "expression": expression,
                    "input_path": input_path,
                }),
                dry_run,
                false,
            )
        }
        other => Err(format!("unsupported policy_engine mode: {other}")),
    }
}

fn parse_proc_loadavg(path: &Path) -> Result<LoadAvgSnapshot, String> {
    let raw = fs::read_to_string(path)
        .map_err(|err| format!("failed to read {}: {err}", path.display()))?;
    let parts: Vec<&str> = raw.split_whitespace().collect();
    if parts.len() < 4 {
        return Err(format!("malformed loadavg contents in {}", path.display()));
    }
    let load_1m: f64 = parts[0]
        .parse()
        .map_err(|_| "invalid 1m loadavg".to_string())?;
    let load_5m: f64 = parts[1]
        .parse()
        .map_err(|_| "invalid 5m loadavg".to_string())?;
    let load_15m: f64 = parts[2]
        .parse()
        .map_err(|_| "invalid 15m loadavg".to_string())?;
    let (runnable, total) = parts[3]
        .split_once('/')
        .ok_or_else(|| "invalid runnable/total entity pair".to_string())?;
    let runnable_entities: u64 = runnable
        .parse()
        .map_err(|_| "invalid runnable entity count".to_string())?;
    let total_entities: u64 = total
        .parse()
        .map_err(|_| "invalid total entity count".to_string())?;

    Ok(LoadAvgSnapshot {
        load_1m,
        load_5m,
        load_15m,
        runnable_entities,
        total_entities,
    })
}

/// S83: Continuous eBPF CPU/mem profile sampling (`perf` / `bpftool` / `/proc/loadavg`).
fn execute_ebpf_profile(payload: &Value, dry_run: bool) -> Result<V3V4ExecutionResult, String> {
    let profiler = optional_str(payload, "profiler")?
        .unwrap_or("perf")
        .trim()
        .to_ascii_lowercase();
    let frequency_hz = payload
        .get("frequency_hz")
        .and_then(Value::as_u64)
        .unwrap_or(99);
    if !(1..=10_000).contains(&frequency_hz) {
        return Err("frequency_hz must be between 1 and 10000".to_string());
    }
    let duration_secs = payload
        .get("duration_secs")
        .and_then(Value::as_u64)
        .unwrap_or(10);
    if !(1..=300).contains(&duration_secs) {
        return Err("duration_secs must be between 1 and 300".to_string());
    }
    let pid = match payload.get("pid") {
        None | Some(Value::Null) => None,
        Some(val) => {
            let p = val
                .as_u64()
                .ok_or_else(|| "pid must be a positive integer".to_string())?;
            if p == 0 || p > u64::from(u32::MAX) {
                return Err("pid must be between 1 and u32::MAX".to_string());
            }
            Some(p as u32)
        }
    };
    let output_path = validate_safe_abs_path(
        optional_str(payload, "output_path")?.unwrap_or(DEFAULT_PROFILE_OUTPUT),
        "output_path",
    )?;
    let loadavg = parse_proc_loadavg(Path::new("/proc/loadavg")).ok();

    match profiler.as_str() {
        "perf" => {
            let mut args = vec![
                "record".to_string(),
                "-F".to_string(),
                frequency_hz.to_string(),
            ];
            if let Some(target_pid) = pid {
                args.push("-p".to_string());
                args.push(target_pid.to_string());
            } else {
                args.push("-a".to_string());
            }
            args.extend([
                "-g".to_string(),
                "-o".to_string(),
                output_path.clone(),
                "--".to_string(),
                "sleep".to_string(),
                duration_secs.to_string(),
            ]);

            let spec = CommandSpec {
                program: "perf".to_string(),
                args,
                envs: BTreeMap::new(),
                working_dir: None,
            };
            run_or_stage(
                "deep_observability",
                "ebpf_profile",
                "perf",
                spec,
                json!({
                    "profiler": "perf",
                    "frequency_hz": frequency_hz,
                    "duration_secs": duration_secs,
                    "pid": pid,
                    "output_path": output_path,
                    "loadavg": loadavg,
                }),
                dry_run,
                false,
            )
        }
        "bpftool" => {
            let prog_id = payload.get("prog_id").and_then(Value::as_u64);
            let args = if let Some(id) = prog_id {
                vec![
                    "prog".to_string(),
                    "profile".to_string(),
                    "id".to_string(),
                    id.to_string(),
                    "duration".to_string(),
                    duration_secs.to_string(),
                    "cycles".to_string(),
                    "instructions".to_string(),
                ]
            } else {
                vec!["prog".to_string(), "list".to_string(), "-j".to_string()]
            };

            let spec = CommandSpec {
                program: "bpftool".to_string(),
                args,
                envs: BTreeMap::new(),
                working_dir: None,
            };
            run_or_stage(
                "deep_observability",
                "ebpf_profile",
                "bpftool",
                spec,
                json!({
                    "profiler": "bpftool",
                    "prog_id": prog_id,
                    "duration_secs": duration_secs,
                    "loadavg": loadavg,
                }),
                dry_run,
                false,
            )
        }
        other => Err(format!(
            "unsupported deep_observability profiler '{other}' (expected 'perf' or 'bpftool')"
        )),
    }
}

/// S83: SLO error-budget burn rate evaluation with `/proc/loadavg` host context.
fn execute_slo_burn_check(payload: &Value, dry_run: bool) -> Result<V3V4ExecutionResult, String> {
    let target_slo_pct = payload
        .get("target_slo_pct")
        .and_then(Value::as_f64)
        .unwrap_or(99.9);
    if !(0.0..100.0).contains(&target_slo_pct) {
        return Err("target_slo_pct must be in (0.0, 100.0)".to_string());
    }

    let observed_error_rate_pct = if let Some(rate) = payload
        .get("observed_error_rate_pct")
        .and_then(Value::as_f64)
    {
        rate
    } else if let (Some(bad), Some(total)) = (
        payload.get("bad_events").and_then(Value::as_f64),
        payload.get("total_events").and_then(Value::as_f64),
    ) {
        if total <= 0.0 || bad < 0.0 || bad > total {
            return Err(
                "bad_events and total_events must satisfy 0 <= bad <= total and total > 0"
                    .to_string(),
            );
        }
        (bad / total) * 100.0
    } else {
        return Err(
                "slo_burn_check requires 'observed_error_rate_pct' or ('bad_events' and 'total_events')"
                    .to_string(),
            );
    };

    if !(0.0..=100.0).contains(&observed_error_rate_pct) {
        return Err("observed_error_rate_pct must be between 0.0 and 100.0".to_string());
    }

    let fast_burn_threshold = payload
        .get("fast_burn_threshold")
        .and_then(Value::as_f64)
        .unwrap_or(14.4);
    let slow_burn_threshold = payload
        .get("slow_burn_threshold")
        .and_then(Value::as_f64)
        .unwrap_or(6.0);
    let window_minutes = payload
        .get("window_minutes")
        .and_then(Value::as_u64)
        .unwrap_or(60);

    let error_budget_pct = 100.0 - target_slo_pct;
    let burn_rate = observed_error_rate_pct / error_budget_pct;
    let burn_state = if burn_rate >= fast_burn_threshold {
        "fast_burn"
    } else if burn_rate >= slow_burn_threshold {
        "slow_burn"
    } else {
        "healthy"
    };
    let alert_triggered = burn_state != "healthy";
    let loadavg = parse_proc_loadavg(Path::new("/proc/loadavg")).ok();

    let status = if dry_run { "dry_run" } else { "evaluated" };

    Ok(V3V4ExecutionResult {
        status: status.to_string(),
        applied: !dry_run,
        capability_available: true,
        details: json!({
            "module": "deep_observability",
            "action": "slo_burn_check",
            "dry_run": dry_run,
            "target_slo_pct": target_slo_pct,
            "error_budget_pct": error_budget_pct,
            "observed_error_rate_pct": observed_error_rate_pct,
            "burn_rate": (burn_rate * 1000.0).round() / 1000.0,
            "window_minutes": window_minutes,
            "fast_burn_threshold": fast_burn_threshold,
            "slow_burn_threshold": slow_burn_threshold,
            "burn_state": burn_state,
            "alert_triggered": alert_triggered,
            "loadavg": loadavg,
        }),
        logs: vec![format!(
            "deep_observability.slo_burn_check: burn_rate={:.3}x state={burn_state} alert_triggered={alert_triggered}",
            burn_rate
        )],
    })
}

/// S84: Live block volume sync & zero-downtime cutover (`rbd mirror` / `drbdadm`).
fn execute_live_migration(
    payload: &Value,
    action: &str,
    is_cutover: bool,
    dry_run: bool,
) -> Result<V3V4ExecutionResult, String> {
    let default_driver = if action.starts_with("drbd") {
        "drbd"
    } else {
        "rbd"
    };
    let driver = optional_str(payload, "driver")?
        .unwrap_or(default_driver)
        .trim()
        .to_ascii_lowercase();

    let peer_cluster = optional_str(payload, "peer_cluster")?
        .map(|p| validate_safe_identifier(p, "peer_cluster", 128))
        .transpose()?;

    if is_cutover {
        let max_lag_ms = payload
            .get("max_lag_ms")
            .and_then(Value::as_u64)
            .unwrap_or(500);
        if let Some(lag_ms) = payload.get("sync_lag_ms").and_then(Value::as_u64) {
            if lag_ms > max_lag_ms {
                return Err(format!(
                    "cutover blocked: sync_lag_ms ({lag_ms}ms) exceeds max_lag_ms ({max_lag_ms}ms)"
                ));
            }
        }
        if payload.get("mirror_synced").and_then(Value::as_bool) == Some(false) {
            return Err("cutover blocked: mirror_synced is false".to_string());
        }
    }

    match driver.as_str() {
        "rbd" => {
            let image = validate_pool_or_image(
                optional_str(payload, "image")?
                    .or(optional_str(payload, "volume_id")?)
                    .ok_or_else(|| {
                        "rbd live_migration requires 'image' or 'volume_id'".to_string()
                    })?,
                "image",
            )?;
            let args = if is_cutover {
                vec![
                    "mirror".to_string(),
                    "image".to_string(),
                    "promote".to_string(),
                    image.clone(),
                ]
            } else {
                vec![
                    "mirror".to_string(),
                    "image".to_string(),
                    "status".to_string(),
                    image.clone(),
                    "--format".to_string(),
                    "json".to_string(),
                ]
            };
            let spec = CommandSpec {
                program: "rbd".to_string(),
                args,
                envs: BTreeMap::new(),
                working_dir: None,
            };
            run_or_stage(
                "live_migration",
                if is_cutover {
                    "rbd_cutover"
                } else {
                    "rbd_mirror_sync"
                },
                "rbd",
                spec,
                json!({
                    "driver": "rbd",
                    "image": image,
                    "peer_cluster": peer_cluster,
                    "cutover": is_cutover,
                }),
                dry_run,
                false,
            )
        }
        "drbd" => {
            let resource = validate_safe_identifier(
                optional_str(payload, "resource")?
                    .or(optional_str(payload, "volume_id")?)
                    .ok_or_else(|| {
                        "drbd live_migration requires 'resource' or 'volume_id'".to_string()
                    })?,
                "resource",
                128,
            )?;
            let args = if is_cutover {
                vec!["primary".to_string(), resource.clone()]
            } else {
                vec!["status".to_string(), resource.clone()]
            };
            let spec = CommandSpec {
                program: "drbdadm".to_string(),
                args,
                envs: BTreeMap::new(),
                working_dir: None,
            };
            run_or_stage(
                "live_migration",
                if is_cutover {
                    "drbd_cutover"
                } else {
                    "drbd_sync"
                },
                "drbdadm",
                spec,
                json!({
                    "driver": "drbd",
                    "resource": resource,
                    "peer_cluster": peer_cluster,
                    "cutover": is_cutover,
                }),
                dry_run,
                false,
            )
        }
        other => Err(format!(
            "unsupported live_migration driver '{other}' (expected 'rbd' or 'drbd')"
        )),
    }
}

/// S87: SLSA L4 provenance & OpenVEX advisory verification (`cosign verify-attestation`).
fn execute_slsa_l4(
    payload: &Value,
    mode: &str,
    dry_run: bool,
) -> Result<V3V4ExecutionResult, String> {
    let artifact_ref =
        validate_safe_token(required_str(payload, "artifact_ref")?, "artifact_ref", 512)?;
    let default_predicate = if mode == "vex_verify" {
        OPENVEX_PREDICATE_TYPE
    } else {
        DEFAULT_SLSA_PREDICATE_TYPE
    };
    let predicate_type = validate_safe_token(
        optional_str(payload, "predicate_type")?.unwrap_or(default_predicate),
        "predicate_type",
        256,
    )?;

    let public_key = optional_str(payload, "public_key")?
        .map(|p| validate_safe_abs_path(p, "public_key"))
        .transpose()?;
    let certificate_identity = optional_str(payload, "certificate_identity")?
        .map(|id| validate_safe_token(id, "certificate_identity", 256))
        .transpose()?;
    let oidc_issuer = optional_str(payload, "oidc_issuer")?
        .map(|iss| validate_safe_token(iss, "oidc_issuer", 256))
        .transpose()?;

    if public_key.is_none() && (certificate_identity.is_none() || oidc_issuer.is_none()) {
        return Err(
            "slsa_l4 verification requires 'public_key' or both 'certificate_identity' and 'oidc_issuer'"
                .to_string(),
        );
    }

    let mut blocking_cves = Vec::new();
    if let Some(advisories) = payload.get("advisories").and_then(Value::as_array) {
        for adv in advisories {
            let status = adv
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("affected");
            if status == "affected" {
                if let Some(cve) = adv.get("cve_id").and_then(Value::as_str) {
                    blocking_cves.push(cve.to_string());
                }
            }
        }
    }

    if mode == "vex_verify" && !blocking_cves.is_empty() {
        return Err(format!(
            "supply chain gate blocked by affected OpenVEX advisories: {}",
            blocking_cves.join(", ")
        ));
    }

    let mut args = vec![
        "verify-attestation".to_string(),
        "--type".to_string(),
        predicate_type.clone(),
    ];
    if let Some(key) = &public_key {
        args.push("--key".to_string());
        args.push(key.clone());
    } else if let (Some(ident), Some(issuer)) = (&certificate_identity, &oidc_issuer) {
        args.push("--certificate-identity".to_string());
        args.push(ident.clone());
        args.push("--certificate-oidc-issuer".to_string());
        args.push(issuer.clone());
    }
    args.push(artifact_ref.clone());

    let spec = CommandSpec {
        program: "cosign".to_string(),
        args,
        envs: BTreeMap::new(),
        working_dir: None,
    };
    run_or_stage(
        "slsa_l4",
        mode,
        "cosign",
        spec,
        json!({
            "artifact_ref": artifact_ref,
            "predicate_type": predicate_type,
            "public_key": public_key,
            "certificate_identity": certificate_identity,
            "oidc_issuer": oidc_issuer,
            "blocking_cves": blocking_cves,
        }),
        dry_run,
        false,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iac_parity_builds_tofu_plan_apply_and_crossplane_drift_specs() {
        let plan_res = execute_governance_iac_action(
            "iac_plan",
            &json!({
                "workdir": "/srv/iac/prod",
                "workspace": "prod",
                "var_file": "/srv/iac/prod/prod.tfvars",
                "out_plan": "/srv/iac/prod/tfplan"
            }),
            true,
        )
        .expect("iac_plan should succeed");
        assert_eq!(plan_res.status, "dry_run");
        assert!(!plan_res.applied);
        assert_eq!(plan_res.details["command"]["program"], "tofu");
        let plan_args = plan_res.details["command"]["args"]
            .as_array()
            .expect("args array");
        assert_eq!(plan_args[0], "plan");
        assert!(plan_args
            .iter()
            .any(|v| v == "-var-file=/srv/iac/prod/prod.tfvars"));
        assert!(plan_args.iter().any(|v| v == "-out=/srv/iac/prod/tfplan"));

        let apply_res = execute_governance_iac_action(
            "tofu_apply",
            &json!({
                "workdir": "/srv/iac/prod",
                "out_plan": "/srv/iac/prod/tfplan"
            }),
            true,
        )
        .expect("tofu_apply should succeed");
        let apply_args = apply_res.details["command"]["args"]
            .as_array()
            .expect("apply args");
        assert_eq!(apply_args[0], "apply");
        assert_eq!(apply_args[1], "-auto-approve");

        let xp_res = execute_governance_iac_action(
            "crossplane_drift",
            &json!({
                "engine": "crossplane",
                "resource_kind": "compositeresourcedefinition",
                "resource_name": "xpostgresinstances"
            }),
            true,
        )
        .expect("crossplane_drift should succeed");
        assert_eq!(xp_res.details["command"]["program"], "kubectl");
        assert_eq!(xp_res.details["metadata"]["engine"], "crossplane");
    }

    #[test]
    fn policy_engine_builds_opa_eval_bundle_stage_and_cel_eval_specs() {
        let opa_res = execute_governance_iac_action(
            "opa_eval",
            &json!({
                "policy_path": "/etc/fusionpanel/policies/admission.rego",
                "input_path": "/run/fusionpanel/req.json",
                "query": "data.fusionpanel.admission.allow",
                "enforcement": "enforce"
            }),
            true,
        )
        .expect("opa_eval should succeed");
        assert_eq!(opa_res.details["command"]["program"], "opa");
        let args = opa_res.details["command"]["args"]
            .as_array()
            .expect("opa args");
        assert_eq!(args[0], "eval");
        assert!(args.iter().any(|v| v == "--data"));

        let bundle_res = execute_governance_iac_action(
            "bundle_stage",
            &json!({
                "bundle_path": "/var/lib/fusionpanel/opa/bundle.tar.gz",
                "policy_id": "pol-admission-v1"
            }),
            true,
        )
        .expect("bundle_stage should succeed");
        assert_eq!(bundle_res.details["command"]["args"][0], "check");

        let cel_res = execute_governance_iac_action(
            "cel_eval",
            &json!({
                "expression": "request.namespace != 'kube-system'",
                "policy_id": "cel-ns-guard"
            }),
            true,
        )
        .expect("cel_eval should succeed");
        assert_eq!(cel_res.details["command"]["program"], "cel-eval");
        assert_eq!(cel_res.details["metadata"]["language"], "cel");
    }

    #[test]
    fn deep_observability_profiles_ebpf_and_evaluates_slo_burn() {
        let perf_res = execute_governance_iac_action(
            "ebpf_profile",
            &json!({
                "profiler": "perf",
                "frequency_hz": 99,
                "duration_secs": 15,
                "output_path": "/var/lib/fusionpanel/profiles/app.perf.data"
            }),
            true,
        )
        .expect("ebpf_profile perf should succeed");
        assert_eq!(perf_res.details["command"]["program"], "perf");
        assert_eq!(perf_res.details["metadata"]["frequency_hz"], 99);

        let bpf_res = execute_governance_iac_action(
            "ebpf_profile",
            &json!({
                "profiler": "bpftool",
                "prog_id": 42,
                "duration_secs": 5
            }),
            true,
        )
        .expect("ebpf_profile bpftool should succeed");
        assert_eq!(bpf_res.details["command"]["program"], "bpftool");
        assert_eq!(bpf_res.details["command"]["args"][3], "42");

        let slo_res = execute_governance_iac_action(
            "slo_burn_check",
            &json!({
                "target_slo_pct": 99.9,
                "observed_error_rate_pct": 1.5,
                "window_minutes": 60
            }),
            false,
        )
        .expect("slo_burn_check should succeed");
        assert!(slo_res.applied);
        assert!(slo_res.capability_available);
        assert_eq!(slo_res.details["burn_state"], "fast_burn");
        assert_eq!(slo_res.details["alert_triggered"], true);
    }

    #[test]
    fn live_migration_builds_rbd_and_drbd_specs_and_gates_unsafe_cutover() {
        let rbd_sync = execute_governance_iac_action(
            "rbd_mirror_sync",
            &json!({
                "image": "rbd-pool/vm-101-disk",
                "peer_cluster": "eu-west-2"
            }),
            true,
        )
        .expect("rbd_mirror_sync should succeed");
        assert_eq!(rbd_sync.details["command"]["program"], "rbd");
        assert_eq!(rbd_sync.details["command"]["args"][2], "status");

        let drbd_cutover = execute_governance_iac_action(
            "drbd_cutover",
            &json!({
                "resource": "vol-prod-01",
                "sync_lag_ms": 12,
                "max_lag_ms": 100,
                "mirror_synced": true
            }),
            true,
        )
        .expect("drbd_cutover should succeed");
        assert_eq!(drbd_cutover.details["command"]["program"], "drbdadm");
        assert_eq!(drbd_cutover.details["command"]["args"][0], "primary");

        let blocked = execute_governance_iac_action(
            "volume_cutover",
            &json!({
                "image": "rbd-pool/vm-101-disk",
                "sync_lag_ms": 2500,
                "max_lag_ms": 500
            }),
            true,
        )
        .expect_err("excessive sync lag must block cutover");
        assert!(blocked.contains("sync_lag_ms"));
    }

    #[test]
    fn slsa_l4_builds_cosign_verify_attestation_and_blocks_affected_vex() {
        let slsa_res = execute_governance_iac_action(
            "slsa_verify",
            &json!({
                "artifact_ref": "ghcr.io/fusionpanel/api@sha256:deadbeef",
                "certificate_identity": "https://github.com/fusionpanel/api/.github/workflows/release.yml@refs/tags/v1.0.0",
                "oidc_issuer": "https://token.actions.githubusercontent.com"
            }),
            true,
        )
        .expect("slsa_verify should succeed");
        assert_eq!(slsa_res.details["command"]["program"], "cosign");
        assert_eq!(slsa_res.details["command"]["args"][0], "verify-attestation");
        assert_eq!(
            slsa_res.details["metadata"]["predicate_type"],
            DEFAULT_SLSA_PREDICATE_TYPE
        );

        let vex_blocked = execute_governance_iac_action(
            "vex_verify",
            &json!({
                "artifact_ref": "ghcr.io/fusionpanel/api@sha256:deadbeef",
                "public_key": "/etc/fusionpanel/keys/cosign.pub",
                "advisories": [
                    { "cve_id": "CVE-2026-0001", "status": "affected" }
                ]
            }),
            true,
        )
        .expect_err("affected OpenVEX advisory must block gate");
        assert!(vex_blocked.contains("CVE-2026-0001"));
    }

    #[test]
    fn rejects_empty_unknown_and_unsafe_inputs() {
        let empty_err = execute_governance_iac_action("  ", &json!({}), true)
            .expect_err("empty action must fail");
        assert!(empty_err.contains("empty"));

        let unknown_err = execute_governance_iac_action("unknown_action", &json!({}), true)
            .expect_err("unknown action must fail");
        assert!(unknown_err.contains("unsupported"));

        let traversal_err = execute_governance_iac_action(
            "iac_plan",
            &json!({ "workdir": "/srv/iac/../etc" }),
            true,
        )
        .expect_err("path traversal must fail");
        assert!(traversal_err.contains(".."));

        let metachar_err = execute_governance_iac_action(
            "slsa_verify",
            &json!({
                "artifact_ref": "ghcr.io/fusionpanel/api;rm -rf /",
                "public_key": "/etc/fusionpanel/cosign.pub"
            }),
            true,
        )
        .expect_err("shell metacharacters must fail");
        assert!(metachar_err.contains("metacharacters"));
    }
}

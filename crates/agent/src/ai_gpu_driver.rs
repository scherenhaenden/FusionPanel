#![forbid(unsafe_code)]

use fusionpanel_agent_protocol::v3v4::V3V4ExecutionResult;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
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

const FORBIDDEN_SANDBOX_PREFIXES: &[&str] = &[
    "/etc/shadow",
    "/etc/gshadow",
    "/etc/passwd",
    "/etc/sudoers",
    "/root",
    "/proc",
    "/sys",
    "/dev/mem",
    "/dev/kmem",
    "/var/run/docker.sock",
    "/run/docker.sock",
];

const SHELL_METACHARS: &[char] = &[
    ';', '|', '&', '$', '`', '>', '<', '(', ')', '{', '}', '\n', '\r',
];

const ARG_FORBIDDEN_CHARS: &[char] = &[';', '|', '&', '$', '`', '>', '<', '\n', '\r'];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandSpec {
    pub program: String,
    pub args: Vec<String>,
    pub envs: BTreeMap<String, String>,
    pub working_dir: Option<String>,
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

fn validate_model_id(value: &str) -> Result<String, String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.len() > 256 {
        return Err("model_id must be between 1 and 256 characters".to_string());
    }
    if trimmed.contains("..") || trimmed.starts_with('-') || trimmed.contains('\0') {
        return Err("model_id contains invalid path or flag syntax".to_string());
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("model_id must not contain whitespace or control characters".to_string());
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"._-/:".contains(&b))
    {
        return Err("model_id contains unsupported characters".to_string());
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

fn validate_checkpoint_location(value: &str) -> Result<String, String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.len() > 1024 {
        return Err("checkpoint_uri must be between 1 and 1024 characters".to_string());
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("checkpoint_uri must not contain whitespace or control characters".to_string());
    }
    if let Some(rest) = trimmed.strip_prefix("s3://") {
        let Some((bucket, key)) = rest.split_once('/') else {
            return Err("s3 checkpoint_uri must include bucket and object prefix".to_string());
        };
        validate_safe_identifier(bucket, "checkpoint_uri bucket", 63)?;
        if key.is_empty() || key.split('/').any(|seg| seg == "..") {
            return Err("s3 checkpoint_uri key must be non-empty without '..'".to_string());
        }
        return Ok(trimmed.to_string());
    }
    validate_safe_abs_path(trimmed, "checkpoint_uri")
}

fn validate_source_uri(value: &str) -> Result<String, String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.len() > 1024 {
        return Err("source_uri must be between 1 and 1024 characters".to_string());
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("source_uri must not contain whitespace or control characters".to_string());
    }
    if trimmed.starts_with("https://") || trimmed.starts_with("s3://") {
        if trimmed.contains("..") {
            return Err("source_uri must not contain '..' traversal".to_string());
        }
        return Ok(trimmed.to_string());
    }
    validate_safe_abs_path(trimmed, "source_uri")
}

fn validate_command_token(value: &str, field: &str) -> Result<String, String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.len() > 256 {
        return Err(format!("{field} must be between 1 and 256 characters"));
    }
    if trimmed.contains('\0')
        || trimmed.chars().any(char::is_control)
        || trimmed.chars().any(|c| c.is_whitespace())
        || trimmed.chars().any(|c| SHELL_METACHARS.contains(&c))
    {
        return Err(format!(
            "{field} contains forbidden whitespace, control, or shell metacharacters"
        ));
    }
    if trimmed.contains("..") || trimmed.starts_with('-') {
        return Err(format!("{field} contains invalid traversal or leading '-'"));
    }
    Ok(trimmed.to_string())
}

fn validate_arg_token(value: &str, field: &str) -> Result<String, String> {
    if value.len() > 1024 {
        return Err(format!("{field} exceeds maximum length of 1024"));
    }
    if value.contains('\0')
        || value.chars().any(char::is_control)
        || value.chars().any(|c| ARG_FORBIDDEN_CHARS.contains(&c))
    {
        return Err(format!(
            "{field} contains forbidden control or shell metacharacters"
        ));
    }
    if value.split('/').any(|seg| seg == "..") {
        return Err(format!("{field} must not contain '..' path traversal"));
    }
    Ok(value.to_string())
}

fn validate_sandbox_bind_path(value: &str, field: &str) -> Result<String, String> {
    let path = validate_safe_abs_path(value, field)?;
    if path.contains(':') || path.chars().any(char::is_whitespace) {
        return Err(format!("{field} must not contain ':' or whitespace"));
    }
    for forbidden in FORBIDDEN_SANDBOX_PREFIXES {
        if path == *forbidden || path.starts_with(&format!("{forbidden}/")) {
            return Err(format!(
                "{field} targets forbidden sensitive host path '{forbidden}'"
            ));
        }
    }
    Ok(path)
}

fn validate_mig_profile(value: &str) -> Result<String, String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.len() > 32 {
        return Err("mig_profile must be between 1 and 32 characters".to_string());
    }
    if trimmed.chars().all(|c| c.is_ascii_digit()) {
        return Ok(trimmed.to_string());
    }
    let Some((compute, mem)) = trimmed.split_once('.') else {
        return Err("mig_profile must be numeric or '<compute>g.<mem>gb'".to_string());
    };
    if !compute.ends_with('g')
        || !mem.ends_with("gb")
        || compute.len() < 2
        || mem.len() < 3
        || !compute[..compute.len() - 1]
            .bytes()
            .all(|b| b.is_ascii_digit())
        || !mem[..mem.len() - 2].bytes().all(|b| b.is_ascii_digit())
    {
        return Err(format!("invalid mig_profile '{trimmed}'"));
    }
    Ok(trimmed.to_string())
}

fn validate_env_key(key: &str) -> Result<String, String> {
    if key.is_empty() || key.len() > 128 {
        return Err("env key must be between 1 and 128 characters".to_string());
    }
    let mut bytes = key.bytes();
    let Some(first) = bytes.next() else {
        return Err("env key must not be empty".to_string());
    };
    if !(first.is_ascii_alphabetic() || first == b'_')
        || !bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err(format!("invalid env key '{key}'"));
    }
    Ok(key.to_string())
}

fn validate_rdzv_endpoint(value: &str) -> Result<String, String> {
    let trimmed = value.trim();
    let Some((host, port_str)) = trimmed.rsplit_once(':') else {
        return Err("rdzv_endpoint must be in '<host>:<port>' format".to_string());
    };
    validate_safe_identifier(host, "rdzv_endpoint host", 253)?;
    let port: u16 = port_str
        .parse()
        .map_err(|_| "rdzv_endpoint port must be a valid u16".to_string())?;
    if port == 0 {
        return Err("rdzv_endpoint port must be > 0".to_string());
    }
    Ok(trimmed.to_string())
}

fn required_str<'a>(payload: &'a Value, key: &str) -> Result<&'a str, String> {
    payload
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing required string field '{key}'"))
}

fn optional_str<'a>(payload: &'a Value, key: &str) -> Result<Option<&'a str>, String> {
    match payload.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.as_str())),
        Some(_) => Err(format!("field '{key}' must be a string")),
    }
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
                "{module}.{action}: host binary '{required_binary}' available; launch spec staged"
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
        .map_err(|e| format!("failed to execute '{resolved_bin}': {e}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    let success = output.status.success();

    Ok(V3V4ExecutionResult {
        status: if success {
            "applied".to_string()
        } else {
            "failed".to_string()
        },
        applied: success,
        capability_available: true,
        details: json!({
            "module": module,
            "action": action,
            "dry_run": false,
            "required_binary": required_binary,
            "binary_path": resolved_bin,
            "command": spec,
            "metadata": metadata,
            "exit_code": output.status.code(),
            "stdout": stdout,
            "stderr": stderr,
        }),
        logs: vec![format!(
            "{module}.{action}: executed '{resolved_bin}' with exit_code={:?}",
            output.status.code()
        )],
    })
}

fn handle_gpu_inference(
    action: &str,
    payload: &Value,
    dry_run: bool,
) -> Result<V3V4ExecutionResult, String> {
    let subaction = action.strip_prefix("gpu_inference.").unwrap_or(action);

    match subaction {
        "discover" => {
            let spec = CommandSpec {
                program: "nvidia-smi".to_string(),
                args: vec![
                    "--query-gpu=index,name,memory.total,mig.mode.current".to_string(),
                    "--format=csv,noheader".to_string(),
                ],
                envs: BTreeMap::new(),
                working_dir: None,
            };
            run_or_stage(
                "gpu_inference",
                "discover",
                "nvidia-smi",
                spec,
                json!({ "query": "gpu_inventory" }),
                dry_run,
                true,
            )
        }
        "mig_allocate" => {
            let gpu_index = payload
                .get("gpu_index")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            if gpu_index > 63 {
                return Err("gpu_index must be <= 63".to_string());
            }
            let mig_profile = validate_mig_profile(required_str(payload, "mig_profile")?)?;
            let create_ci = payload
                .get("create_compute_instance")
                .and_then(Value::as_bool)
                .unwrap_or(true);

            let mut args = vec![
                "mig".to_string(),
                "-i".to_string(),
                gpu_index.to_string(),
                "-cgi".to_string(),
                mig_profile.clone(),
            ];
            if create_ci {
                args.push("-C".to_string());
            }

            let spec = CommandSpec {
                program: "nvidia-smi".to_string(),
                args,
                envs: BTreeMap::new(),
                working_dir: None,
            };
            run_or_stage(
                "gpu_inference",
                "mig_allocate",
                "nvidia-smi",
                spec,
                json!({
                    "gpu_index": gpu_index,
                    "mig_profile": mig_profile,
                    "create_compute_instance": create_ci,
                }),
                dry_run,
                false,
            )
        }
        "vgpu_profile" | "launch_endpoint" | "gpu_inference" => {
            let partition_mode = optional_str(payload, "partition_mode")?.unwrap_or("mig");
            if !matches!(partition_mode, "mig" | "mps" | "vgpu") {
                return Err(format!("unsupported partition_mode '{partition_mode}'"));
            }

            let engine = optional_str(payload, "engine")?.unwrap_or("vllm");
            if !matches!(engine, "vllm" | "llama_cpp") {
                return Err(format!("unsupported inference engine '{engine}'"));
            }

            let model_id = validate_model_id(required_str(payload, "model_id")?)?;
            let port = payload.get("port").and_then(Value::as_u64).unwrap_or(8000);
            if !(1024..=65535).contains(&port) {
                return Err("port must be between 1024 and 65535".to_string());
            }

            let tensor_parallel = payload
                .get("tensor_parallel_size")
                .and_then(Value::as_u64)
                .unwrap_or(1);
            if !(1..=16).contains(&tensor_parallel) {
                return Err("tensor_parallel_size must be between 1 and 16".to_string());
            }

            let vgpu_profile = optional_str(payload, "vgpu_profile")?
                .map(|p| validate_safe_identifier(p, "vgpu_profile", 64))
                .transpose()?;
            if partition_mode == "vgpu" && vgpu_profile.is_none() {
                return Err("vgpu_profile is required when partition_mode is 'vgpu'".to_string());
            }

            let mig_profile = optional_str(payload, "mig_profile")?
                .map(validate_mig_profile)
                .transpose()?;

            let mut envs = BTreeMap::new();
            if let Some(gpu_index) = payload.get("gpu_index").and_then(Value::as_u64) {
                if gpu_index > 63 {
                    return Err("gpu_index must be <= 63".to_string());
                }
                envs.insert("CUDA_VISIBLE_DEVICES".to_string(), gpu_index.to_string());
            }
            if partition_mode == "mps" {
                envs.insert(
                    "CUDA_MPS_PIPE_DIRECTORY".to_string(),
                    "/tmp/nvidia-mps".to_string(),
                );
            }

            let (program, args) = match engine {
                "vllm" => (
                    "python3".to_string(),
                    vec![
                        "-m".to_string(),
                        "vllm.entrypoints.openai.api_server".to_string(),
                        "--model".to_string(),
                        model_id.clone(),
                        "--port".to_string(),
                        port.to_string(),
                        "--tensor-parallel-size".to_string(),
                        tensor_parallel.to_string(),
                    ],
                ),
                "llama_cpp" => (
                    "llama-server".to_string(),
                    vec![
                        "--model".to_string(),
                        model_id.clone(),
                        "--port".to_string(),
                        port.to_string(),
                    ],
                ),
                _ => unreachable!(),
            };

            let spec = CommandSpec {
                program,
                args,
                envs,
                working_dir: None,
            };
            run_or_stage(
                "gpu_inference",
                "launch_endpoint",
                "nvidia-smi",
                spec,
                json!({
                    "partition_mode": partition_mode,
                    "engine": engine,
                    "model_id": model_id,
                    "port": port,
                    "tensor_parallel_size": tensor_parallel,
                    "vgpu_profile": vgpu_profile,
                    "mig_profile": mig_profile,
                }),
                dry_run,
                false,
            )
        }
        other => Err(format!("unknown gpu_inference action '{other}'")),
    }
}

fn handle_distributed_gpu(
    action: &str,
    payload: &Value,
    dry_run: bool,
) -> Result<V3V4ExecutionResult, String> {
    let subaction = action.strip_prefix("distributed_gpu.").unwrap_or(action);
    if !matches!(subaction, "launch" | "distributed_gpu") {
        return Err(format!("unknown distributed_gpu action '{subaction}'"));
    }

    let fabric = optional_str(payload, "fabric")?.unwrap_or("infiniband_rdma");
    if !matches!(fabric, "nvlink" | "infiniband_rdma" | "roce_v2") {
        return Err(format!("unsupported interconnect fabric '{fabric}'"));
    }

    let nnodes = payload
        .get("nnodes")
        .or_else(|| payload.get("nodes_required"))
        .and_then(Value::as_u64)
        .unwrap_or(2);
    if !(1..=1024).contains(&nnodes) {
        return Err("nnodes must be between 1 and 1024".to_string());
    }

    let nproc_per_node = payload
        .get("nproc_per_node")
        .or_else(|| payload.get("gpus_per_node"))
        .and_then(Value::as_u64)
        .unwrap_or(8);
    if !(1..=16).contains(&nproc_per_node) {
        return Err("nproc_per_node must be between 1 and 16".to_string());
    }

    let node_rank = payload
        .get("node_rank")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    if node_rank >= nnodes {
        return Err("node_rank must be < nnodes".to_string());
    }

    let rdzv_endpoint = validate_rdzv_endpoint(
        optional_str(payload, "rdzv_endpoint")?.unwrap_or("127.0.0.1:29500"),
    )?;
    let entrypoint = validate_safe_abs_path(required_str(payload, "entrypoint")?, "entrypoint")?;

    let checkpoint_uri = payload
        .get("checkpoint_uri")
        .or_else(|| payload.get("s3_checkpoint_uri"))
        .or_else(|| payload.get("checkpoint_path"))
        .and_then(Value::as_str)
        .map(validate_checkpoint_location)
        .transpose()?;

    let mut envs = BTreeMap::new();
    envs.insert("NCCL_DEBUG".to_string(), "INFO".to_string());
    match fabric {
        "nvlink" => {
            envs.insert("NCCL_IB_DISABLE".to_string(), "1".to_string());
        }
        "infiniband_rdma" => {
            envs.insert("NCCL_IB_DISABLE".to_string(), "0".to_string());
            envs.insert("NCCL_NET_GDR_LEVEL".to_string(), "5".to_string());
        }
        "roce_v2" => {
            let gid_index = payload
                .get("nccl_ib_gid_index")
                .and_then(Value::as_u64)
                .unwrap_or(3);
            if gid_index > 15 {
                return Err("nccl_ib_gid_index must be <= 15".to_string());
            }
            envs.insert("NCCL_IB_DISABLE".to_string(), "0".to_string());
            envs.insert("NCCL_NET_GDR_LEVEL".to_string(), "5".to_string());
            envs.insert("NCCL_IB_GID_INDEX".to_string(), gid_index.to_string());
        }
        _ => unreachable!(),
    }

    if let Some(ifname) = optional_str(payload, "nccl_socket_ifname")? {
        let valid_if = validate_safe_identifier(ifname, "nccl_socket_ifname", 32)?;
        envs.insert("NCCL_SOCKET_IFNAME".to_string(), valid_if);
    }

    let mut args = vec![
        format!("--nnodes={nnodes}"),
        format!("--nproc_per_node={nproc_per_node}"),
        format!("--node_rank={node_rank}"),
        "--rdzv_backend=c10d".to_string(),
        format!("--rdzv_endpoint={rdzv_endpoint}"),
        entrypoint.clone(),
    ];
    if let Some(ckpt) = &checkpoint_uri {
        args.push("--checkpoint".to_string());
        args.push(ckpt.clone());
    }

    let spec = CommandSpec {
        program: "torchrun".to_string(),
        args,
        envs,
        working_dir: None,
    };

    run_or_stage(
        "distributed_gpu",
        "launch",
        "torchrun",
        spec,
        json!({
            "fabric": fabric,
            "nnodes": nnodes,
            "nproc_per_node": nproc_per_node,
            "node_rank": node_rank,
            "rdzv_endpoint": rdzv_endpoint,
            "entrypoint": entrypoint,
            "checkpoint_uri": checkpoint_uri,
        }),
        dry_run,
        false,
    )
}

fn handle_vector_store(
    action: &str,
    payload: &Value,
    dry_run: bool,
) -> Result<V3V4ExecutionResult, String> {
    let subaction = action.strip_prefix("vector_store.").unwrap_or(action);
    if !matches!(subaction, "create_collection" | "ingest" | "vector_store") {
        return Err(format!("unknown vector_store action '{subaction}'"));
    }

    let collection =
        validate_safe_identifier(required_str(payload, "collection")?, "collection", 64)?;
    let engine = optional_str(payload, "engine")?.unwrap_or("qdrant_ha");
    if !matches!(engine, "pgvector" | "qdrant_ha") {
        return Err(format!("unsupported vector engine '{engine}'"));
    }

    let dimensions = payload
        .get("dimensions")
        .and_then(Value::as_u64)
        .unwrap_or(1536);
    if !(1..=65536).contains(&dimensions) {
        return Err("dimensions must be between 1 and 65536".to_string());
    }

    let distance_metric = optional_str(payload, "distance_metric")?.unwrap_or("cosine");
    if !matches!(distance_metric, "cosine" | "l2" | "dot") {
        return Err(format!("unsupported distance_metric '{distance_metric}'"));
    }

    let hnsw_ef_construct = payload
        .get("hnsw_ef_construct")
        .and_then(Value::as_u64)
        .unwrap_or(128);
    if !(4..=2048).contains(&hnsw_ef_construct) {
        return Err("hnsw_ef_construct must be between 4 and 2048".to_string());
    }

    let hnsw_m = payload.get("hnsw_m").and_then(Value::as_u64).unwrap_or(16);
    if !(4..=128).contains(&hnsw_m) {
        return Err("hnsw_m must be between 4 and 128".to_string());
    }

    let default_dir = format!("/var/lib/fusionpanel/vectors/{collection}");
    let data_dir = validate_safe_abs_path(
        optional_str(payload, "data_dir")?.unwrap_or(&default_dir),
        "data_dir",
    )?;
    let index_manifest_path = format!("{data_dir}/hnsw_index.json");

    let source_uri = optional_str(payload, "source_uri")?
        .map(validate_source_uri)
        .transpose()?;
    let chunk_count = payload
        .get("chunk_count")
        .or_else(|| payload.get("chunks"))
        .and_then(Value::as_u64);

    if subaction == "ingest" {
        if source_uri.is_none() {
            return Err("source_uri is required for vector_store.ingest".to_string());
        }
        if chunk_count.unwrap_or(0) == 0 {
            return Err("chunk_count must be >= 1 for vector_store.ingest".to_string());
        }
    }

    let (required_binary, program, args) = match engine {
        "qdrant_ha" => (
            "qdrant",
            "qdrant".to_string(),
            vec![
                "--config-path".to_string(),
                format!("{data_dir}/config.yaml"),
                "--storage-path".to_string(),
                data_dir.clone(),
            ],
        ),
        "pgvector" => (
            "psql",
            "psql".to_string(),
            vec![
                "-v".to_string(),
                "ON_ERROR_STOP=1".to_string(),
                "-c".to_string(),
                format!(
                    "CREATE INDEX IF NOT EXISTS idx_{collection}_hnsw ON {collection} USING hnsw (embedding vector_{distance_metric}_ops) WITH (m = {hnsw_m}, ef_construction = {hnsw_ef_construct});"
                ),
            ],
        ),
        _ => unreachable!(),
    };

    let spec = CommandSpec {
        program,
        args,
        envs: BTreeMap::new(),
        working_dir: Some(data_dir.clone()),
    };

    run_or_stage(
        "vector_store",
        subaction,
        required_binary,
        spec,
        json!({
            "collection": collection,
            "engine": engine,
            "data_dir": data_dir,
            "index_manifest_path": index_manifest_path,
            "dimensions": dimensions,
            "distance_metric": distance_metric,
            "hnsw_ef_construct": hnsw_ef_construct,
            "hnsw_m": hnsw_m,
            "source_uri": source_uri,
            "chunk_count": chunk_count,
        }),
        dry_run,
        false,
    )
}

fn handle_agent_sandbox(
    action: &str,
    payload: &Value,
    dry_run: bool,
) -> Result<V3V4ExecutionResult, String> {
    let subaction = action.strip_prefix("agent_sandbox.").unwrap_or(action);
    if !matches!(subaction, "run" | "exec" | "agent_sandbox") {
        return Err(format!("unknown agent_sandbox action '{subaction}'"));
    }

    let backend = optional_str(payload, "backend")?.unwrap_or("bwrap");
    if !matches!(backend, "bwrap" | "podman") {
        return Err(format!("unsupported sandbox backend '{backend}'"));
    }

    let command = validate_command_token(required_str(payload, "command")?, "command")?;

    let mut sanitized_args = Vec::new();
    if let Some(raw_args) = payload.get("args") {
        let arr = raw_args
            .as_array()
            .ok_or_else(|| "field 'args' must be an array of strings".to_string())?;
        for (idx, item) in arr.iter().enumerate() {
            let s = item
                .as_str()
                .ok_or_else(|| format!("args[{idx}] must be a string"))?;
            sanitized_args.push(validate_arg_token(s, &format!("args[{idx}]"))?);
        }
    }

    let mut ro_binds = Vec::new();
    if let Some(raw_binds) = payload
        .get("ro_binds")
        .or_else(|| payload.get("read_only_paths"))
    {
        let arr = raw_binds
            .as_array()
            .ok_or_else(|| "field 'ro_binds' must be an array of strings".to_string())?;
        for (idx, item) in arr.iter().enumerate() {
            let s = item
                .as_str()
                .ok_or_else(|| format!("ro_binds[{idx}] must be a string"))?;
            ro_binds.push(validate_sandbox_bind_path(s, &format!("ro_binds[{idx}]"))?);
        }
    }

    let workdir = optional_str(payload, "workdir")?
        .map(|w| validate_sandbox_bind_path(w, "workdir"))
        .transpose()?;

    let memory_mb = payload
        .get("memory_mb")
        .and_then(Value::as_u64)
        .unwrap_or(512);
    if !(64..=16384).contains(&memory_mb) {
        return Err("memory_mb must be between 64 and 16384".to_string());
    }

    let pids_limit = payload
        .get("pids_limit")
        .and_then(Value::as_u64)
        .unwrap_or(64);
    if !(8..=1024).contains(&pids_limit) {
        return Err("pids_limit must be between 8 and 1024".to_string());
    }

    let mut envs = BTreeMap::new();
    if let Some(raw_env) = payload.get("env") {
        let obj = raw_env
            .as_object()
            .ok_or_else(|| "field 'env' must be an object".to_string())?;
        for (k, v) in obj {
            let key = validate_env_key(k)?;
            let val = v
                .as_str()
                .ok_or_else(|| format!("env['{key}'] must be a string"))?;
            if val.contains('\0') || val.chars().any(char::is_control) {
                return Err(format!(
                    "env['{key}'] contains forbidden control characters"
                ));
            }
            envs.insert(key, val.to_string());
        }
    }

    let (program, args) = match backend {
        "bwrap" => {
            let mut bwrap_args = vec![
                "--unshare-all".to_string(),
                "--unshare-net".to_string(),
                "--die-with-parent".to_string(),
                "--new-session".to_string(),
                "--clearenv".to_string(),
                "--ro-bind".to_string(),
                "/usr".to_string(),
                "/usr".to_string(),
                "--proc".to_string(),
                "/proc".to_string(),
                "--dev".to_string(),
                "/dev".to_string(),
                "--tmpfs".to_string(),
                "/tmp".to_string(),
            ];
            for bind in &ro_binds {
                bwrap_args.push("--ro-bind".to_string());
                bwrap_args.push(bind.clone());
                bwrap_args.push(bind.clone());
            }
            if let Some(dir) = &workdir {
                bwrap_args.push("--chdir".to_string());
                bwrap_args.push(dir.clone());
            }
            for (k, v) in &envs {
                bwrap_args.push("--setenv".to_string());
                bwrap_args.push(k.clone());
                bwrap_args.push(v.clone());
            }
            bwrap_args.push("--".to_string());
            bwrap_args.push(command.clone());
            bwrap_args.extend(sanitized_args.clone());
            ("bwrap".to_string(), bwrap_args)
        }
        "podman" => {
            let image =
                optional_str(payload, "image")?.unwrap_or("ghcr.io/fusionpanel/mcp-sandbox:latest");
            let valid_image = validate_model_id(image)?;
            let mut podman_args = vec![
                "run".to_string(),
                "--rm".to_string(),
                "--network=none".to_string(),
                "--read-only".to_string(),
                "--cap-drop=ALL".to_string(),
                "--security-opt=no-new-privileges:true".to_string(),
                format!("--pids-limit={pids_limit}"),
                format!("--memory={memory_mb}m"),
                "--tmpfs=/tmp:rw,noexec,nosuid,size=64m".to_string(),
            ];
            for bind in &ro_binds {
                podman_args.push("-v".to_string());
                podman_args.push(format!("{bind}:{bind}:ro"));
            }
            if let Some(dir) = &workdir {
                podman_args.push("-w".to_string());
                podman_args.push(dir.clone());
            }
            for (k, v) in &envs {
                podman_args.push("-e".to_string());
                podman_args.push(format!("{k}={v}"));
            }
            podman_args.push(valid_image);
            podman_args.push(command.clone());
            podman_args.extend(sanitized_args.clone());
            ("podman".to_string(), podman_args)
        }
        _ => unreachable!(),
    };

    let spec = CommandSpec {
        program: program.clone(),
        args,
        envs: BTreeMap::new(),
        working_dir: None,
    };

    run_or_stage(
        "agent_sandbox",
        subaction,
        &program,
        spec,
        json!({
            "backend": backend,
            "network_isolated": true,
            "read_only": true,
            "command": command,
            "ro_binds": ro_binds,
            "workdir": workdir,
            "memory_mb": memory_mb,
            "pids_limit": pids_limit,
        }),
        dry_run,
        false,
    )
}

/// Executes or stages a Bloque 10 AI/GPU, Vector Store, or Agent Sandbox host operation.
pub fn execute_ai_gpu_action(
    action: &str,
    payload: &Value,
    dry_run: bool,
) -> Result<V3V4ExecutionResult, String> {
    let trimmed = action.trim();
    if trimmed.is_empty() {
        return Err("ai_gpu action must not be empty".to_string());
    }
    let normalized = trimmed.strip_prefix("ai_gpu.").unwrap_or(trimmed);

    if normalized == "discover"
        || normalized == "mig_allocate"
        || normalized == "vgpu_profile"
        || normalized == "launch_endpoint"
        || normalized == "gpu_inference"
        || normalized.starts_with("gpu_inference.")
    {
        handle_gpu_inference(normalized, payload, dry_run)
    } else if normalized == "distributed_gpu" || normalized.starts_with("distributed_gpu.") {
        handle_distributed_gpu(normalized, payload, dry_run)
    } else if normalized == "vector_store" || normalized.starts_with("vector_store.") {
        handle_vector_store(normalized, payload, dry_run)
    } else if normalized == "agent_sandbox" || normalized.starts_with("agent_sandbox.") {
        handle_agent_sandbox(normalized, payload, dry_run)
    } else {
        Err(format!("unsupported ai_gpu action '{trimmed}'"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_inference_mig_allocate_and_endpoint_dry_run() {
        let mig_res = execute_ai_gpu_action(
            "gpu_inference.mig_allocate",
            &json!({
                "gpu_index": 1,
                "mig_profile": "3g.20gb",
                "create_compute_instance": true
            }),
            true,
        )
        .expect("mig allocate dry_run should succeed");

        assert_eq!(mig_res.status, "dry_run");
        assert!(!mig_res.applied);
        assert_eq!(mig_res.details["command"]["program"], "nvidia-smi");
        let args: Vec<String> =
            serde_json::from_value(mig_res.details["command"]["args"].clone()).expect("args array");
        assert_eq!(args, vec!["mig", "-i", "1", "-cgi", "3g.20gb", "-C"]);

        let vgpu_res = execute_ai_gpu_action(
            "gpu_inference.launch_endpoint",
            &json!({
                "partition_mode": "vgpu",
                "vgpu_profile": "nvidia_a100-40c",
                "engine": "vllm",
                "model_id": "meta-llama/Llama-3-8B",
                "port": 8080,
                "tensor_parallel_size": 2
            }),
            true,
        )
        .expect("vgpu endpoint dry_run should succeed");

        assert_eq!(vgpu_res.status, "dry_run");
        assert_eq!(
            vgpu_res.details["metadata"]["vgpu_profile"],
            "nvidia_a100-40c"
        );
        assert_eq!(vgpu_res.details["command"]["program"], "python3");
    }

    #[test]
    fn distributed_gpu_rocev2_and_checkpoint_validation() {
        let res = execute_ai_gpu_action(
            "distributed_gpu.launch",
            &json!({
                "fabric": "roce_v2",
                "nnodes": 4,
                "nproc_per_node": 8,
                "node_rank": 1,
                "rdzv_endpoint": "gpu-master-01:29500",
                "entrypoint": "/opt/ml/train.py",
                "checkpoint_uri": "s3://ml-checkpoints/run-42/step-1000",
                "nccl_ib_gid_index": 3,
                "nccl_socket_ifname": "eth0"
            }),
            true,
        )
        .expect("distributed_gpu roce_v2 dry_run should succeed");

        assert_eq!(res.status, "dry_run");
        assert_eq!(res.details["command"]["program"], "torchrun");
        assert_eq!(res.details["command"]["envs"]["NCCL_IB_DISABLE"], "0");
        assert_eq!(res.details["command"]["envs"]["NCCL_IB_GID_INDEX"], "3");
        assert_eq!(res.details["command"]["envs"]["NCCL_SOCKET_IFNAME"], "eth0");

        let bad_ckpt = execute_ai_gpu_action(
            "distributed_gpu.launch",
            &json!({
                "fabric": "infiniband_rdma",
                "entrypoint": "/opt/ml/train.py",
                "checkpoint_uri": "s3://ml-checkpoints/../../etc/passwd"
            }),
            true,
        );
        assert!(bad_ckpt.is_err());
    }

    #[test]
    fn vector_store_collection_and_rag_ingest_validation() {
        let res = execute_ai_gpu_action(
            "vector_store.ingest",
            &json!({
                "collection": "kb_docs_v1",
                "engine": "qdrant_ha",
                "dimensions": 1536,
                "distance_metric": "cosine",
                "hnsw_ef_construct": 256,
                "hnsw_m": 32,
                "source_uri": "s3://rag-corpus/docs/2026-12",
                "chunk_count": 4096
            }),
            true,
        )
        .expect("vector_store ingest dry_run should succeed");

        assert_eq!(res.status, "dry_run");
        assert_eq!(
            res.details["metadata"]["data_dir"],
            "/var/lib/fusionpanel/vectors/kb_docs_v1"
        );
        assert_eq!(res.details["metadata"]["hnsw_ef_construct"], 256);

        let bad_metric = execute_ai_gpu_action(
            "vector_store.create_collection",
            &json!({
                "collection": "kb_docs_v1",
                "distance_metric": "manhattan"
            }),
            true,
        );
        assert!(bad_metric.is_err());

        let missing_chunks = execute_ai_gpu_action(
            "vector_store.ingest",
            &json!({
                "collection": "kb_docs_v1",
                "source_uri": "https://example.com/corpus.jsonl",
                "chunk_count": 0
            }),
            true,
        );
        assert!(missing_chunks.is_err());
    }

    #[test]
    fn agent_sandbox_bwrap_and_podman_isolation_flags() {
        let bwrap_res = execute_ai_gpu_action(
            "agent_sandbox.run",
            &json!({
                "backend": "bwrap",
                "command": "/usr/bin/python3",
                "args": ["-c", "print(1)"],
                "ro_binds": ["/opt/mcp-tools"],
                "workdir": "/opt/mcp-tools"
            }),
            true,
        )
        .expect("bwrap sandbox dry_run should succeed");

        let bwrap_args: Vec<String> =
            serde_json::from_value(bwrap_res.details["command"]["args"].clone())
                .expect("bwrap args");
        assert!(bwrap_args.contains(&"--unshare-all".to_string()));
        assert!(bwrap_args.contains(&"--unshare-net".to_string()));
        assert!(bwrap_args.contains(&"--die-with-parent".to_string()));
        assert!(bwrap_args.contains(&"--ro-bind".to_string()));

        let podman_res = execute_ai_gpu_action(
            "agent_sandbox.run",
            &json!({
                "backend": "podman",
                "command": "mcp-tool",
                "args": ["--json"],
                "ro_binds": ["/opt/mcp-tools"],
                "memory_mb": 256,
                "pids_limit": 32
            }),
            true,
        )
        .expect("podman sandbox dry_run should succeed");

        let podman_args: Vec<String> =
            serde_json::from_value(podman_res.details["command"]["args"].clone())
                .expect("podman args");
        assert!(podman_args.contains(&"--network=none".to_string()));
        assert!(podman_args.contains(&"--read-only".to_string()));
        assert!(podman_args.contains(&"--cap-drop=ALL".to_string()));
        assert!(podman_args.contains(&"--security-opt=no-new-privileges:true".to_string()));
        assert!(podman_args.contains(&"/opt/mcp-tools:/opt/mcp-tools:ro".to_string()));
    }

    #[test]
    fn agent_sandbox_rejects_command_injection_and_sensitive_paths() {
        let injection = execute_ai_gpu_action(
            "agent_sandbox.run",
            &json!({
                "backend": "bwrap",
                "command": "python3;rm",
                "args": ["-c", "pass"]
            }),
            true,
        );
        assert!(injection.is_err());

        let arg_injection = execute_ai_gpu_action(
            "agent_sandbox.run",
            &json!({
                "backend": "podman",
                "command": "python3",
                "args": ["$(cat /etc/shadow)"]
            }),
            true,
        );
        assert!(arg_injection.is_err());

        let sensitive_bind = execute_ai_gpu_action(
            "agent_sandbox.run",
            &json!({
                "backend": "podman",
                "command": "python3",
                "ro_binds": ["/var/run/docker.sock"]
            }),
            true,
        );
        assert!(sensitive_bind.is_err());
    }

    #[test]
    fn capability_gating_and_invalid_inputs_are_handled_cleanly() {
        assert!(execute_ai_gpu_action("", &json!({}), true).is_err());
        assert!(execute_ai_gpu_action("unknown.op", &json!({}), true).is_err());
        assert!(execute_ai_gpu_action(
            "gpu_inference.mig_allocate",
            &json!({ "mig_profile": "invalid-profile" }),
            true
        )
        .is_err());

        // Non-dry-run with a binary unlikely to exist in CI/container returns capability_unavailable
        // or staged if present, never panics.
        let res = execute_ai_gpu_action(
            "distributed_gpu.launch",
            &json!({
                "fabric": "nvlink",
                "entrypoint": "/opt/ml/train.py"
            }),
            false,
        )
        .expect("capability-gated execution should return Ok result");
        assert!(!res.applied);
        assert!(matches!(
            res.status.as_str(),
            "capability_unavailable" | "staged"
        ));
    }
}

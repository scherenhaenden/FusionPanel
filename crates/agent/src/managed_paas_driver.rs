#![forbid(unsafe_code)]

use fusionpanel_agent_protocol::v3v4::V3V4ExecutionResult;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

const STANDARD_BIN_DIRS: &[&str] = &[
    "/usr/bin",
    "/usr/sbin",
    "/bin",
    "/sbin",
    "/usr/local/bin",
    "/usr/local/sbin",
];

const DEFAULT_STAGING_ROOT: &str = "/var/lib/fusionpanel/managed-paas";

/// Structured host command specification built by Managed PaaS & GitOps actions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandSpec {
    pub cmd: String,
    pub args: Vec<String>,
    pub env_keys: Vec<String>,
}

/// Executes a Managed PaaS & GitOps (`S56`–`S60`) driver action with validation,
/// host command building, capability gating, and dry-run/staging support.
pub fn execute_managed_paas_action(
    action: &str,
    payload: &Value,
    dry_run: bool,
) -> Result<V3V4ExecutionResult, String> {
    let normalized = action
        .trim()
        .strip_prefix("managed_paas.")
        .unwrap_or(action.trim());
    if normalized.is_empty() {
        return Err("managed_paas action must not be empty".to_string());
    }

    match normalized {
        "ha_db_clusters.render_config" => handle_ha_db_render_config(payload, dry_run),
        "ha_db_clusters.failover" => handle_ha_db_failover(payload, dry_run),
        "ha_db_clusters.pitr_restore" => handle_ha_db_pitr_restore(payload, dry_run),
        "brokers.render_config" => handle_broker_render_config(payload, dry_run),
        "brokers.stage_acl" => handle_broker_stage_acl(payload, dry_run),
        "edge_functions.invoke" => handle_edge_function_invoke(payload, dry_run),
        "edge_functions.stage_kv" => handle_edge_function_stage_kv(payload, dry_run),
        "oci_registry.verify_cosign" => handle_oci_verify_cosign(payload, dry_run),
        "oci_registry.admission_gate" => handle_oci_admission_gate(payload, dry_run),
        "gitops.sync" => handle_gitops_sync(payload, dry_run),
        "gitops.detect_drift" => handle_gitops_detect_drift(payload, dry_run),
        "gitops.canary_rollback" => handle_gitops_canary_rollback(payload, dry_run),
        other => Err(format!("unsupported managed_paas action '{other}'")),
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

fn required_str<'a>(payload: &'a Value, key: &str) -> Result<&'a str, String> {
    let val = payload
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("missing or empty string field '{key}'"))?;
    Ok(val)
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

fn required_u64(payload: &Value, key: &str) -> Result<u64, String> {
    payload
        .get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| format!("missing or invalid integer field '{key}'"))
}

fn optional_u64(payload: &Value, key: &str, default: u64) -> u64 {
    payload.get(key).and_then(Value::as_u64).unwrap_or(default)
}

fn validate_identifier<'a>(value: &'a str, field: &str) -> Result<&'a str, String> {
    if value.is_empty() || value.len() > 128 {
        return Err(format!("invalid {field}: must be 1..=128 characters"));
    }
    if !value
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        || value.contains("..")
    {
        return Err(format!(
            "invalid {field} '{value}': only [A-Za-z0-9._-] without '..' allowed"
        ));
    }
    Ok(value)
}

fn validate_sha256_hex(value: &str, field: &str) -> Result<String, String> {
    let hex_part = value.strip_prefix("sha256:").unwrap_or(value);
    if hex_part.len() != 64 || !hex_part.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!(
            "invalid {field} '{value}': expected 64-char sha256 hex digest"
        ));
    }
    Ok(hex_part.to_ascii_lowercase())
}

fn sha256_hex(input: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input);
    hex::encode(hasher.finalize())
}

fn resolve_staging_path(payload: &Value, subdir: &str, filename: &str) -> PathBuf {
    let base = optional_str(payload, "staging_dir")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(DEFAULT_STAGING_ROOT).join(subdir));
    base.join(filename)
}

fn stage_content(path: &Path, content: &str, dry_run: bool) -> Result<bool, String> {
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

fn execute_capability_gated(
    module: &str,
    action: &str,
    command: &CommandSpec,
    capability_bin: &str,
    dry_run: bool,
    mut details: Map<String, Value>,
    mut logs: Vec<String>,
) -> Result<V3V4ExecutionResult, String> {
    let bin_path = find_host_binary(capability_bin);
    let capability_available = bin_path.is_some();

    details.insert("module".to_string(), json!(module));
    details.insert("action".to_string(), json!(action));
    details.insert("dry_run".to_string(), json!(dry_run));
    details.insert("command_spec".to_string(), json!(command));
    details.insert("capability_binary".to_string(), json!(capability_bin));
    details.insert("capability_path".to_string(), json!(bin_path));

    if dry_run {
        logs.push(format!(
            "dry-run: built command `{} {}` (capability `{}` available={capability_available})",
            command.cmd,
            command.args.join(" "),
            capability_bin
        ));
        return Ok(V3V4ExecutionResult {
            status: "dry_run".to_string(),
            applied: false,
            capability_available,
            details: Value::Object(details),
            logs,
        });
    }

    let Some(resolved_bin) = bin_path else {
        logs.push(format!(
            "capability_unavailable: binary `{capability_bin}` not found in PATH or standard directories"
        ));
        return Ok(V3V4ExecutionResult {
            status: "capability_unavailable".to_string(),
            applied: false,
            capability_available: false,
            details: Value::Object(details),
            logs,
        });
    };

    let output = Command::new(&resolved_bin)
        .args(&command.args)
        .output()
        .map_err(|e| format!("failed to execute `{resolved_bin}`: {e}"))?;

    let exit_code = output.status.code();
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    let succeeded = output.status.success();

    details.insert("exit_code".to_string(), json!(exit_code));
    if !stdout.is_empty() {
        details.insert("stdout".to_string(), json!(stdout));
    }
    if !stderr.is_empty() {
        details.insert("stderr".to_string(), json!(stderr));
    }

    logs.push(format!(
        "executed `{}` with exit_code={:?}",
        command.cmd, exit_code
    ));

    Ok(V3V4ExecutionResult {
        status: if succeeded { "applied" } else { "failed" }.to_string(),
        applied: succeeded,
        capability_available: true,
        details: Value::Object(details),
        logs,
    })
}

fn handle_ha_db_render_config(
    payload: &Value,
    dry_run: bool,
) -> Result<V3V4ExecutionResult, String> {
    let cluster_name = validate_identifier(required_str(payload, "cluster_name")?, "cluster_name")?;
    let engine = required_str(payload, "engine")?;
    let primary_node = validate_identifier(required_str(payload, "primary_node")?, "primary_node")?;
    let replication_mode = optional_str(payload, "replication_mode").unwrap_or("sync");
    let wal_archiving = optional_bool(payload, "wal_archiving_enabled", true);
    let failover_epoch = optional_u64(payload, "failover_epoch", 1);

    let sync_mode = match replication_mode {
        "sync" => true,
        "async" => false,
        other => {
            return Err(format!(
                "invalid replication_mode '{other}': expected 'sync' or 'async'"
            ))
        }
    };

    let replicas: Vec<String> = payload
        .get("replicas")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();

    let (rendered_config, filename, capability_bin, cmd_spec) = match engine {
        "postgres_patroni" => {
            let sync_commit = if sync_mode { "remote_apply" } else { "local" };
            let archive_mode = if wal_archiving { "on" } else { "off" };
            let yaml = format!(
                "scope: {cluster_name}\n\
                 name: {primary_node}\n\
                 bootstrap:\n\
                   dcs:\n\
                     synchronous_mode: {sync_mode}\n\
                     synchronous_mode_strict: {sync_mode}\n\
                 postgresql:\n\
                   parameters:\n\
                     wal_level: replica\n\
                     synchronous_commit: {sync_commit}\n\
                     archive_mode: {archive_mode}\n\
                 tags:\n\
                   failover_epoch: {failover_epoch}\n"
            );
            let fname = format!("{cluster_name}-patroni.yml");
            let path = resolve_staging_path(payload, "ha-db", &fname);
            let spec = CommandSpec {
                cmd: "patroni".to_string(),
                args: vec![path.display().to_string()],
                env_keys: vec!["PATRONI_RESTAPI_PASSWORD".to_string()],
            };
            (yaml, fname, "patroni", spec)
        }
        "mariadb_galera" => {
            let mut members = vec![primary_node.to_string()];
            members.extend(replicas.iter().cloned());
            let cluster_addr = format!("gcomm://{}", members.join(","));
            let sync_wait = if sync_mode { 1 } else { 0 };
            let ini = format!(
                "[galera]\n\
                 wsrep_on=ON\n\
                 wsrep_cluster_name={cluster_name}\n\
                 wsrep_cluster_address={cluster_addr}\n\
                 wsrep_node_name={primary_node}\n\
                 wsrep_sst_method=mariabackup\n\
                 wsrep_sync_wait={sync_wait}\n\
                 # failover_epoch={failover_epoch}\n"
            );
            let fname = format!("{cluster_name}-galera.cnf");
            let path = resolve_staging_path(payload, "ha-db", &fname);
            let spec = CommandSpec {
                cmd: "galera_new_cluster".to_string(),
                args: vec![format!("--defaults-file={}", path.display())],
                env_keys: vec!["MYSQL_PWD".to_string()],
            };
            (ini, fname, "galera_new_cluster", spec)
        }
        other => {
            return Err(format!(
                "unsupported ha_db_clusters engine '{other}': expected 'postgres_patroni' or 'mariadb_galera'"
            ))
        }
    };

    let staged_path = resolve_staging_path(payload, "ha-db", &filename);
    let staged = stage_content(&staged_path, &rendered_config, dry_run)?;

    let mut details = Map::new();
    details.insert("cluster_name".to_string(), json!(cluster_name));
    details.insert("engine".to_string(), json!(engine));
    details.insert("replication_mode".to_string(), json!(replication_mode));
    details.insert("failover_epoch".to_string(), json!(failover_epoch));
    details.insert("replicas".to_string(), json!(replicas));
    details.insert("rendered_config".to_string(), json!(rendered_config));
    details.insert(
        "staged_path".to_string(),
        json!(staged_path.display().to_string()),
    );
    details.insert("staged".to_string(), json!(staged));

    let logs = vec![format!(
        "rendered {engine} config for cluster '{cluster_name}' (replication={replication_mode}, epoch={failover_epoch})"
    )];

    execute_capability_gated(
        "ha_db_clusters",
        "ha_db_clusters.render_config",
        &cmd_spec,
        capability_bin,
        dry_run,
        details,
        logs,
    )
}

fn handle_ha_db_failover(payload: &Value, dry_run: bool) -> Result<V3V4ExecutionResult, String> {
    let cluster_name = validate_identifier(required_str(payload, "cluster_name")?, "cluster_name")?;
    let target_leader =
        validate_identifier(required_str(payload, "target_leader")?, "target_leader")?;
    let expected_epoch = required_u64(payload, "expected_epoch")?;
    let current_epoch = required_u64(payload, "current_epoch")?;

    if expected_epoch != current_epoch {
        return Err(format!(
            "epoch fence mismatch for cluster '{cluster_name}': expected_epoch={expected_epoch}, current_epoch={current_epoch}"
        ));
    }

    let config_path = optional_str(payload, "config_path")
        .map(ToString::to_string)
        .unwrap_or_else(|| {
            resolve_staging_path(payload, "ha-db", &format!("{cluster_name}-patroni.yml"))
                .display()
                .to_string()
        });

    let cmd_spec = CommandSpec {
        cmd: "patronictl".to_string(),
        args: vec![
            "-c".to_string(),
            config_path.clone(),
            "failover".to_string(),
            cluster_name.to_string(),
            "--candidate".to_string(),
            target_leader.to_string(),
            "--force".to_string(),
        ],
        env_keys: vec!["PATRONI_RESTAPI_PASSWORD".to_string()],
    };

    let mut details = Map::new();
    details.insert("cluster_name".to_string(), json!(cluster_name));
    details.insert("target_leader".to_string(), json!(target_leader));
    details.insert("fenced_epoch".to_string(), json!(current_epoch));
    details.insert("next_epoch".to_string(), json!(current_epoch + 1));
    details.insert("config_path".to_string(), json!(config_path));

    let logs = vec![format!(
        "epoch-fenced failover prepared for '{cluster_name}' -> '{target_leader}' at epoch {current_epoch}"
    )];

    execute_capability_gated(
        "ha_db_clusters",
        "ha_db_clusters.failover",
        &cmd_spec,
        "patronictl",
        dry_run,
        details,
        logs,
    )
}

fn handle_ha_db_pitr_restore(
    payload: &Value,
    dry_run: bool,
) -> Result<V3V4ExecutionResult, String> {
    let cluster_name = validate_identifier(required_str(payload, "cluster_name")?, "cluster_name")?;
    let target_time = required_str(payload, "target_time")?;
    let wal_archive_dir = required_str(payload, "wal_archive_dir")?;
    let data_dir = required_str(payload, "data_dir")?;

    let cmd_spec = CommandSpec {
        cmd: "pgbackrest".to_string(),
        args: vec![
            format!("--stanza={cluster_name}"),
            "--type=time".to_string(),
            format!("--target={target_time}"),
            format!("--pg1-path={data_dir}"),
            format!("--repo1-path={wal_archive_dir}"),
            "restore".to_string(),
        ],
        env_keys: vec!["PGBACKREST_REPO1_CIPHER_PASS".to_string()],
    };

    let mut details = Map::new();
    details.insert("cluster_name".to_string(), json!(cluster_name));
    details.insert("target_time".to_string(), json!(target_time));
    details.insert("wal_archive_dir".to_string(), json!(wal_archive_dir));
    details.insert("data_dir".to_string(), json!(data_dir));

    let logs = vec![format!(
        "PITR restore spec built for '{cluster_name}' target_time='{target_time}'"
    )];

    execute_capability_gated(
        "ha_db_clusters",
        "ha_db_clusters.pitr_restore",
        &cmd_spec,
        "pgbackrest",
        dry_run,
        details,
        logs,
    )
}

fn handle_broker_render_config(
    payload: &Value,
    dry_run: bool,
) -> Result<V3V4ExecutionResult, String> {
    let broker_name = validate_identifier(required_str(payload, "broker_name")?, "broker_name")?;
    let engine = required_str(payload, "engine")?;
    let sentinel_quorum = optional_u64(payload, "sentinel_quorum", 2);
    let tls_enforced = optional_bool(payload, "tls_enforced", true);
    let max_memory_mb = optional_u64(payload, "max_memory_mb", 512);
    let eviction_alert_pct = optional_u64(payload, "eviction_alert_pct", 85);

    if max_memory_mb == 0 {
        return Err("max_memory_mb must be greater than 0".to_string());
    }
    if eviction_alert_pct > 100 {
        return Err("eviction_alert_pct must be <= 100".to_string());
    }

    let (rendered_config, filename, capability_bin, cmd_spec) = match engine {
        "redis_sentinel" | "valkey_sentinel" => {
            if sentinel_quorum == 0 {
                return Err("sentinel_quorum must be >= 1 for sentinel engines".to_string());
            }
            let bin = if engine == "valkey_sentinel" {
                "valkey-server"
            } else {
                "redis-server"
            };
            let tls_line = if tls_enforced {
                "tls-port 26379\nport 0\n"
            } else {
                "port 26379\n"
            };
            let conf = format!(
                "{tls_line}\
                 sentinel monitor {broker_name} 127.0.0.1 6379 {sentinel_quorum}\n\
                 sentinel down-after-milliseconds {broker_name} 5000\n\
                 maxmemory {max_memory_mb}mb\n\
                 # eviction_alert_pct={eviction_alert_pct}\n"
            );
            let fname = format!("{broker_name}-sentinel.conf");
            let path = resolve_staging_path(payload, "brokers", &fname);
            let spec = CommandSpec {
                cmd: bin.to_string(),
                args: vec![path.display().to_string(), "--sentinel".to_string()],
                env_keys: vec!["REDISCLI_AUTH".to_string()],
            };
            (conf, fname, bin, spec)
        }
        "nats_jetstream" => {
            let max_bytes = max_memory_mb * 1024 * 1024;
            let tls_block = if tls_enforced {
                "tls {\n  cert_file: \"/etc/nats/tls.crt\"\n  key_file: \"/etc/nats/tls.key\"\n}\n"
            } else {
                ""
            };
            let conf = format!(
                "server_name: \"{broker_name}\"\n\
                 jetstream {{\n\
                   max_mem_store: {max_bytes}\n\
                 }}\n\
                 {tls_block}"
            );
            let fname = format!("{broker_name}-nats.conf");
            let path = resolve_staging_path(payload, "brokers", &fname);
            let spec = CommandSpec {
                cmd: "nats-server".to_string(),
                args: vec!["-c".to_string(), path.display().to_string()],
                env_keys: vec!["NATS_AUTH_TOKEN".to_string()],
            };
            (conf, fname, "nats-server", spec)
        }
        "rabbitmq_quorum" => {
            let tls_line = if tls_enforced {
                "listeners.ssl.default = 5671\nlisteners.tcp = none\n"
            } else {
                "listeners.tcp.default = 5672\n"
            };
            let conf = format!(
                "default_queue_type = quorum\n\
                 vm_memory_high_watermark.absolute = {max_memory_mb}MB\n\
                 {tls_line}"
            );
            let fname = format!("{broker_name}-rabbitmq.conf");
            let path = resolve_staging_path(payload, "brokers", &fname);
            let spec = CommandSpec {
                cmd: "rabbitmq-server".to_string(),
                args: vec![format!("--config={}", path.display())],
                env_keys: vec!["RABBITMQ_ERLANG_COOKIE".to_string()],
            };
            (conf, fname, "rabbitmq-server", spec)
        }
        other => {
            return Err(format!(
                "unsupported broker engine '{other}': expected redis_sentinel, valkey_sentinel, nats_jetstream, or rabbitmq_quorum"
            ))
        }
    };

    let staged_path = resolve_staging_path(payload, "brokers", &filename);
    let staged = stage_content(&staged_path, &rendered_config, dry_run)?;

    let mut details = Map::new();
    details.insert("broker_name".to_string(), json!(broker_name));
    details.insert("engine".to_string(), json!(engine));
    details.insert("sentinel_quorum".to_string(), json!(sentinel_quorum));
    details.insert("tls_enforced".to_string(), json!(tls_enforced));
    details.insert("max_memory_mb".to_string(), json!(max_memory_mb));
    details.insert("rendered_config".to_string(), json!(rendered_config));
    details.insert(
        "staged_path".to_string(),
        json!(staged_path.display().to_string()),
    );
    details.insert("staged".to_string(), json!(staged));

    let logs = vec![format!(
        "rendered {engine} config for broker '{broker_name}' (tls={tls_enforced}, max_memory_mb={max_memory_mb})"
    )];

    execute_capability_gated(
        "brokers",
        "brokers.render_config",
        &cmd_spec,
        capability_bin,
        dry_run,
        details,
        logs,
    )
}

fn handle_broker_stage_acl(payload: &Value, dry_run: bool) -> Result<V3V4ExecutionResult, String> {
    let broker_name = validate_identifier(required_str(payload, "broker_name")?, "broker_name")?;
    let engine = optional_str(payload, "engine").unwrap_or("redis_sentinel");
    let rules = payload
        .get("acl_rules")
        .and_then(Value::as_array)
        .filter(|arr| !arr.is_empty())
        .ok_or_else(|| "missing or empty 'acl_rules' array".to_string())?;

    let mut lines = Vec::with_capacity(rules.len());
    let mut hashed_usernames = Vec::with_capacity(rules.len());

    for (idx, rule) in rules.iter().enumerate() {
        let username = rule
            .get("username")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("acl_rules[{idx}].username must be non-empty"))?;
        validate_identifier(username, "acl_rule.username")?;

        let permissions = rule
            .get("permissions")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("+@read");
        let revoked = rule
            .get("revoked")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let secret = rule
            .get("secret")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("acl_rules[{idx}].secret must be non-empty"))?;

        let digest = sha256_hex(secret.as_bytes());
        let state_flag = if revoked { "off" } else { "on" };
        lines.push(format!(
            "user {username} {state_flag} #{digest} {permissions}"
        ));
        hashed_usernames.push(json!({
            "username": username,
            "revoked": revoked,
            "hash_prefix": &digest[..12],
        }));
    }

    let acl_content = format!("{}\n", lines.join("\n"));
    let fname = format!("{broker_name}.acl");
    let staged_path = resolve_staging_path(payload, "brokers", &fname);
    let staged = stage_content(&staged_path, &acl_content, dry_run)?;

    let capability_bin = match engine {
        "nats_jetstream" => "nats-server",
        "valkey_sentinel" => "valkey-server",
        _ => "redis-server",
    };

    let cmd_spec = CommandSpec {
        cmd: capability_bin.to_string(),
        args: vec!["--aclfile".to_string(), staged_path.display().to_string()],
        env_keys: vec![],
    };

    let mut details = Map::new();
    details.insert("broker_name".to_string(), json!(broker_name));
    details.insert("engine".to_string(), json!(engine));
    details.insert(
        "acl_entries_count".to_string(),
        json!(hashed_usernames.len()),
    );
    details.insert("acl_entries".to_string(), json!(hashed_usernames));
    details.insert(
        "staged_path".to_string(),
        json!(staged_path.display().to_string()),
    );
    details.insert("staged".to_string(), json!(staged));

    let logs = vec![format!(
        "staged {} hashed ACL entries for broker '{broker_name}' (dry_run={dry_run})",
        lines.len()
    )];

    execute_capability_gated(
        "brokers",
        "brokers.stage_acl",
        &cmd_spec,
        capability_bin,
        dry_run,
        details,
        logs,
    )
}

fn handle_edge_function_invoke(
    payload: &Value,
    dry_run: bool,
) -> Result<V3V4ExecutionResult, String> {
    let started = Instant::now();
    let function_name =
        validate_identifier(required_str(payload, "function_name")?, "function_name")?;
    let runtime = required_str(payload, "runtime")?;
    let module_path = required_str(payload, "module_path")?;
    let memory_limit_mb = optional_u64(payload, "memory_limit_mb", 128);
    if memory_limit_mb == 0 || memory_limit_mb > 4096 {
        return Err("memory_limit_mb must be within 1..=4096".to_string());
    }

    let (capability_bin, cmd_spec) = match runtime {
        "wasm" => {
            let max_bytes = memory_limit_mb * 1024 * 1024;
            let spec = CommandSpec {
                cmd: "wasmtime".to_string(),
                args: vec![
                    "run".to_string(),
                    format!("--max-memory-size={max_bytes}"),
                    module_path.to_string(),
                ],
                env_keys: vec!["EDGE_KV_DIR".to_string()],
            };
            ("wasmtime", spec)
        }
        "v8_isolate" => {
            let spec = CommandSpec {
                cmd: "deno".to_string(),
                args: vec![
                    "run".to_string(),
                    format!("--v8-flags=--max-old-space-size={memory_limit_mb}"),
                    module_path.to_string(),
                ],
                env_keys: vec!["EDGE_KV_DIR".to_string()],
            };
            ("deno", spec)
        }
        other => {
            return Err(format!(
                "unsupported isolate runtime '{other}': expected 'wasm' or 'v8_isolate'"
            ))
        }
    };

    let mut details = Map::new();
    details.insert("function_name".to_string(), json!(function_name));
    details.insert("runtime".to_string(), json!(runtime));
    details.insert("module_path".to_string(), json!(module_path));
    details.insert("memory_limit_mb".to_string(), json!(memory_limit_mb));
    if let Some(route) = optional_str(payload, "http_route") {
        details.insert("http_route".to_string(), json!(route));
    }

    let logs = vec![format!(
        "prepared {runtime} isolate for '{function_name}' (memory_limit_mb={memory_limit_mb})"
    )];

    let mut res = execute_capability_gated(
        "edge_functions",
        "edge_functions.invoke",
        &cmd_spec,
        capability_bin,
        dry_run,
        details,
        logs,
    )?;

    let cold_start_ms = started.elapsed().as_millis() as u64;
    if let Some(obj) = res.details.as_object_mut() {
        obj.insert("cold_start_ms".to_string(), json!(cold_start_ms));
    }
    Ok(res)
}

fn handle_edge_function_stage_kv(
    payload: &Value,
    dry_run: bool,
) -> Result<V3V4ExecutionResult, String> {
    let namespace = validate_identifier(required_str(payload, "namespace")?, "namespace")?;
    let entries = payload
        .get("entries")
        .and_then(Value::as_array)
        .filter(|arr| !arr.is_empty())
        .ok_or_else(|| "missing or empty 'entries' array".to_string())?;

    let mut kv_map = Map::new();
    for (idx, entry) in entries.iter().enumerate() {
        let key = entry
            .get("key")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("entries[{idx}].key must be non-empty"))?;
        let value = entry
            .get("value")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("entries[{idx}].value must be a string"))?;
        kv_map.insert(key.to_string(), json!(value));
    }

    let kv_json = serde_json::to_string_pretty(&Value::Object(kv_map.clone()))
        .map_err(|e| format!("failed to serialize kv entries: {e}"))?;
    let kv_digest_sha256 = sha256_hex(kv_json.as_bytes());
    let fname = format!("{namespace}-kv.json");
    let staged_path = resolve_staging_path(payload, "edge-kv", &fname);
    let staged = stage_content(&staged_path, &kv_json, dry_run)?;

    let mut details = Map::new();
    details.insert("module".to_string(), json!("edge_functions"));
    details.insert("action".to_string(), json!("edge_functions.stage_kv"));
    details.insert("dry_run".to_string(), json!(dry_run));
    details.insert("namespace".to_string(), json!(namespace));
    details.insert("entry_count".to_string(), json!(kv_map.len()));
    details.insert("kv_digest_sha256".to_string(), json!(kv_digest_sha256));
    details.insert(
        "staged_path".to_string(),
        json!(staged_path.display().to_string()),
    );
    details.insert("staged".to_string(), json!(staged));

    let capability_available = find_host_binary("wasmtime").is_some();

    Ok(V3V4ExecutionResult {
        status: if dry_run { "dry_run" } else { "applied" }.to_string(),
        applied: !dry_run && staged,
        capability_available,
        details: Value::Object(details),
        logs: vec![format!(
            "staged {} KV entries for namespace '{namespace}' (sha256={kv_digest_sha256})",
            kv_map.len()
        )],
    })
}

fn handle_oci_verify_cosign(payload: &Value, dry_run: bool) -> Result<V3V4ExecutionResult, String> {
    let image_ref = required_str(payload, "image_ref")?;
    let digest = validate_sha256_hex(required_str(payload, "digest_sha256")?, "digest_sha256")?;

    let mut args = vec!["verify".to_string()];
    if let Some(key_ref) = optional_str(payload, "cosign_key_ref") {
        args.push("--key".to_string());
        args.push(key_ref.to_string());
    } else if let (Some(ident), Some(issuer)) = (
        optional_str(payload, "certificate_identity"),
        optional_str(payload, "certificate_oidc_issuer"),
    ) {
        args.push("--certificate-identity".to_string());
        args.push(ident.to_string());
        args.push("--certificate-oidc-issuer".to_string());
        args.push(issuer.to_string());
    } else {
        return Err(
            "cosign verification requires either 'cosign_key_ref' or ('certificate_identity' and 'certificate_oidc_issuer')".to_string(),
        );
    }
    args.push(image_ref.to_string());

    let cmd_spec = CommandSpec {
        cmd: "cosign".to_string(),
        args,
        env_keys: vec!["COSIGN_PASSWORD".to_string()],
    };

    let mut details = Map::new();
    details.insert("image_ref".to_string(), json!(image_ref));
    details.insert("digest_sha256".to_string(), json!(digest));

    let logs = vec![format!("cosign verification spec built for '{image_ref}'")];

    execute_capability_gated(
        "oci_registry",
        "oci_registry.verify_cosign",
        &cmd_spec,
        "cosign",
        dry_run,
        details,
        logs,
    )
}

fn handle_oci_admission_gate(
    payload: &Value,
    dry_run: bool,
) -> Result<V3V4ExecutionResult, String> {
    let image_ref = required_str(payload, "image_ref")?;
    let require_cosign = optional_bool(payload, "require_cosign", true);
    let cosign_verified = optional_bool(payload, "cosign_verified", false);
    let block_critical_cves = optional_bool(payload, "block_critical_cves", true);
    let critical_cves = optional_u64(payload, "critical_cves", 0);
    let high_cves = optional_u64(payload, "high_cves", 0);
    let max_high_cves = payload.get("max_high_cves").and_then(Value::as_u64);

    let mut denial_reasons = Vec::new();
    if require_cosign && !cosign_verified {
        denial_reasons.push("missing valid cosign signature".to_string());
    }
    if block_critical_cves && critical_cves > 0 {
        denial_reasons.push(format!(
            "{critical_cves} critical CVE(s) exceed policy limit 0"
        ));
    }
    if let Some(max_high) = max_high_cves {
        if high_cves > max_high {
            denial_reasons.push(format!(
                "{high_cves} high CVE(s) exceed policy limit {max_high}"
            ));
        }
    }

    let allowed = denial_reasons.is_empty();
    let trivy_spec = CommandSpec {
        cmd: "trivy".to_string(),
        args: vec![
            "image".to_string(),
            "--severity".to_string(),
            "CRITICAL,HIGH".to_string(),
            "--exit-code".to_string(),
            "1".to_string(),
            image_ref.to_string(),
        ],
        env_keys: vec!["TRIVY_USERNAME".to_string(), "TRIVY_PASSWORD".to_string()],
    };

    let cosign_available = find_host_binary("cosign").is_some();

    let details = json!({
        "module": "oci_registry",
        "action": "oci_registry.admission_gate",
        "dry_run": dry_run,
        "image_ref": image_ref,
        "allowed": allowed,
        "denial_reasons": denial_reasons,
        "require_cosign": require_cosign,
        "cosign_verified": cosign_verified,
        "critical_cves": critical_cves,
        "high_cves": high_cves,
        "cve_scan_command_spec": trivy_spec,
    });

    let status = if !allowed {
        "denied"
    } else if dry_run {
        "dry_run"
    } else {
        "allowed"
    };

    Ok(V3V4ExecutionResult {
        status: status.to_string(),
        applied: allowed && !dry_run,
        capability_available: cosign_available,
        details,
        logs: vec![format!(
            "OCI admission gate for '{image_ref}': allowed={allowed}"
        )],
    })
}

fn validate_repo_url(url: &str) -> Result<&str, String> {
    let valid_scheme = url.starts_with("https://")
        || url.starts_with("http://")
        || url.starts_with("ssh://")
        || url.starts_with("git@")
        || url.starts_with("file://")
        || url.starts_with('/');
    if !valid_scheme {
        return Err(format!("invalid repo_url '{url}': unsupported scheme"));
    }
    Ok(url)
}

fn handle_gitops_sync(payload: &Value, dry_run: bool) -> Result<V3V4ExecutionResult, String> {
    let app_name = validate_identifier(required_str(payload, "app_name")?, "app_name")?;
    let repo_url = validate_repo_url(required_str(payload, "repo_url")?)?;
    let target_revision =
        validate_identifier(required_str(payload, "target_revision")?, "target_revision")?;
    let repo_dir = required_str(payload, "repo_dir")?;

    let cmd_spec = CommandSpec {
        cmd: "git".to_string(),
        args: vec![
            "-C".to_string(),
            repo_dir.to_string(),
            "checkout".to_string(),
            target_revision.to_string(),
        ],
        env_keys: vec!["GIT_SSH_COMMAND".to_string()],
    };

    let mut details = Map::new();
    details.insert("app_name".to_string(), json!(app_name));
    details.insert("repo_url".to_string(), json!(repo_url));
    details.insert("target_revision".to_string(), json!(target_revision));
    details.insert("repo_dir".to_string(), json!(repo_dir));

    let logs = vec![format!(
        "gitops sync prepared for '{app_name}' at revision '{target_revision}'"
    )];

    execute_capability_gated(
        "gitops",
        "gitops.sync",
        &cmd_spec,
        "git",
        dry_run,
        details,
        logs,
    )
}

fn handle_gitops_detect_drift(
    payload: &Value,
    dry_run: bool,
) -> Result<V3V4ExecutionResult, String> {
    let app_name = validate_identifier(required_str(payload, "app_name")?, "app_name")?;
    let repo_dir = required_str(payload, "repo_dir")?;
    let target_revision = optional_str(payload, "target_revision").unwrap_or("HEAD");
    validate_identifier(target_revision, "target_revision")?;

    let cmd_spec = CommandSpec {
        cmd: "git".to_string(),
        args: vec![
            "-C".to_string(),
            repo_dir.to_string(),
            "diff".to_string(),
            "--exit-code".to_string(),
            target_revision.to_string(),
        ],
        env_keys: vec![],
    };

    let mut details = Map::new();
    details.insert("app_name".to_string(), json!(app_name));
    details.insert("repo_dir".to_string(), json!(repo_dir));
    details.insert("target_revision".to_string(), json!(target_revision));

    let logs = vec![format!(
        "gitops drift check prepared for '{app_name}' against '{target_revision}'"
    )];

    let mut res = execute_capability_gated(
        "gitops",
        "gitops.detect_drift",
        &cmd_spec,
        "git",
        dry_run,
        details,
        logs,
    )?;

    if !dry_run && res.capability_available {
        let exit_code = res.details.get("exit_code").and_then(Value::as_i64);
        let drift_detected = exit_code == Some(1);
        if let Some(obj) = res.details.as_object_mut() {
            obj.insert("drift_detected".to_string(), json!(drift_detected));
        }
        if drift_detected {
            res.status = "drift_detected".to_string();
        }
    }

    Ok(res)
}

fn handle_gitops_canary_rollback(
    payload: &Value,
    dry_run: bool,
) -> Result<V3V4ExecutionResult, String> {
    let app_name = validate_identifier(required_str(payload, "app_name")?, "app_name")?;
    let repo_dir = required_str(payload, "repo_dir")?;
    let previous_revision = validate_identifier(
        required_str(payload, "previous_revision")?,
        "previous_revision",
    )?;
    let observed_5xx_rate_pct = required_u64(payload, "observed_5xx_rate_pct")?;
    let max_5xx_rate_pct = required_u64(payload, "max_5xx_rate_pct")?;
    let canary_weight_pct = optional_u64(payload, "canary_weight_pct", 25);
    if canary_weight_pct > 100 {
        return Err("canary_weight_pct must be <= 100".to_string());
    }

    let rollback_triggered = observed_5xx_rate_pct > max_5xx_rate_pct;
    let resulting_weight = if rollback_triggered {
        0
    } else {
        canary_weight_pct
    };

    let cmd_spec = CommandSpec {
        cmd: "git".to_string(),
        args: vec![
            "-C".to_string(),
            repo_dir.to_string(),
            "checkout".to_string(),
            previous_revision.to_string(),
        ],
        env_keys: vec![],
    };

    if !rollback_triggered {
        let git_available = find_host_binary("git").is_some();
        return Ok(V3V4ExecutionResult {
            status: "healthy".to_string(),
            applied: false,
            capability_available: git_available,
            details: json!({
                "module": "gitops",
                "action": "gitops.canary_rollback",
                "dry_run": dry_run,
                "app_name": app_name,
                "rollback_triggered": false,
                "observed_5xx_rate_pct": observed_5xx_rate_pct,
                "max_5xx_rate_pct": max_5xx_rate_pct,
                "resulting_canary_weight_pct": resulting_weight,
            }),
            logs: vec![format!(
                "canary healthy for '{app_name}': 5xx={observed_5xx_rate_pct}% <= max={max_5xx_rate_pct}%"
            )],
        });
    }

    let mut details = Map::new();
    details.insert("app_name".to_string(), json!(app_name));
    details.insert("repo_dir".to_string(), json!(repo_dir));
    details.insert("previous_revision".to_string(), json!(previous_revision));
    details.insert("rollback_triggered".to_string(), json!(true));
    details.insert(
        "observed_5xx_rate_pct".to_string(),
        json!(observed_5xx_rate_pct),
    );
    details.insert("max_5xx_rate_pct".to_string(), json!(max_5xx_rate_pct));
    details.insert(
        "resulting_canary_weight_pct".to_string(),
        json!(resulting_weight),
    );

    let logs = vec![format!(
        "canary 5xx threshold breached for '{app_name}' ({observed_5xx_rate_pct}% > {max_5xx_rate_pct}%): rolling back to '{previous_revision}'"
    )];

    execute_capability_gated(
        "gitops",
        "gitops.canary_rollback",
        &cmd_spec,
        "git",
        dry_run,
        details,
        logs,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn ha_db_clusters_renders_patroni_and_enforces_epoch_fence() {
        let dir = TempDir::new().expect("tempdir");
        let res = execute_managed_paas_action(
            "ha_db_clusters.render_config",
            &json!({
                "cluster_name": "pg-prod-01",
                "engine": "postgres_patroni",
                "primary_node": "db-node-1",
                "replication_mode": "sync",
                "wal_archiving_enabled": true,
                "failover_epoch": 4,
                "staging_dir": dir.path().display().to_string(),
            }),
            true,
        )
        .expect("patroni render should succeed");

        assert_eq!(res.status, "dry_run");
        assert!(!res.applied);
        let yaml = res.details["rendered_config"].as_str().expect("yaml");
        assert!(yaml.contains("synchronous_mode: true"));
        assert!(yaml.contains("synchronous_commit: remote_apply"));
        assert!(yaml.contains("failover_epoch: 4"));
        assert_eq!(res.details["command_spec"]["cmd"], "patroni");

        let fence_err = execute_managed_paas_action(
            "ha_db_clusters.failover",
            &json!({
                "cluster_name": "pg-prod-01",
                "target_leader": "db-node-2",
                "expected_epoch": 3,
                "current_epoch": 4,
            }),
            true,
        )
        .expect_err("mismatched epoch must fail");
        assert!(fence_err.contains("epoch fence mismatch"));

        let pitr = execute_managed_paas_action(
            "ha_db_clusters.pitr_restore",
            &json!({
                "cluster_name": "pg-prod-01",
                "target_time": "2026-12-18T11:00:00Z",
                "wal_archive_dir": "/var/lib/wal-archive",
                "data_dir": "/var/lib/postgresql/data",
            }),
            true,
        )
        .expect("pitr spec should succeed");
        assert_eq!(pitr.details["command_spec"]["cmd"], "pgbackrest");
    }

    #[test]
    fn brokers_renders_configs_and_stages_hashed_acls() {
        let dir = TempDir::new().expect("tempdir");
        let nats = execute_managed_paas_action(
            "brokers.render_config",
            &json!({
                "broker_name": "events-bus",
                "engine": "nats_jetstream",
                "tls_enforced": true,
                "max_memory_mb": 256,
                "staging_dir": dir.path().display().to_string(),
            }),
            true,
        )
        .expect("nats config should succeed");
        assert_eq!(nats.details["command_spec"]["cmd"], "nats-server");
        let conf = nats.details["rendered_config"].as_str().expect("conf");
        assert!(conf.contains("jetstream"));
        assert!(conf.contains("tls {"));

        let acl = execute_managed_paas_action(
            "brokers.stage_acl",
            &json!({
                "broker_name": "cache-01",
                "engine": "redis_sentinel",
                "staging_dir": dir.path().display().to_string(),
                "acl_rules": [
                    {
                        "username": "app_writer",
                        "permissions": "+get +set ~app:*",
                        "secret": "super-secret-token",
                        "revoked": false
                    }
                ]
            }),
            false,
        )
        .expect("acl staging should succeed");

        assert_eq!(acl.details["staged"], true);
        assert_eq!(acl.details["acl_entries_count"], 1);
        let staged_file = PathBuf::from(acl.details["staged_path"].as_str().expect("path"));
        let contents = fs::read_to_string(&staged_file).expect("read staged acl");
        assert!(contents.contains("user app_writer on #"));
        assert!(!contents.contains("super-secret-token"));
    }

    #[test]
    fn edge_functions_meters_wasm_isolate_and_stages_kv() {
        let dir = TempDir::new().expect("tempdir");
        let invoke = execute_managed_paas_action(
            "edge_functions.invoke",
            &json!({
                "function_name": "auth-edge",
                "runtime": "wasm",
                "module_path": "/opt/edge/auth.wasm",
                "memory_limit_mb": 64,
                "http_route": "/api/auth"
            }),
            true,
        )
        .expect("edge invoke dry-run should succeed");
        assert_eq!(invoke.status, "dry_run");
        assert_eq!(invoke.details["command_spec"]["cmd"], "wasmtime");
        assert!(invoke.details["cold_start_ms"].as_u64().is_some());

        let kv = execute_managed_paas_action(
            "edge_functions.stage_kv",
            &json!({
                "namespace": "feature-flags",
                "staging_dir": dir.path().display().to_string(),
                "entries": [
                    { "key": "dark_mode", "value": "enabled" },
                    { "key": "canary_pct", "value": "10" }
                ]
            }),
            false,
        )
        .expect("kv staging should succeed");
        assert_eq!(kv.status, "applied");
        assert!(kv.applied);
        assert_eq!(kv.details["entry_count"], 2);
        assert_eq!(
            kv.details["kv_digest_sha256"]
                .as_str()
                .expect("digest")
                .len(),
            64
        );
    }

    #[test]
    fn oci_registry_verifies_cosign_spec_and_enforces_cve_gate() {
        let cosign = execute_managed_paas_action(
            "oci_registry.verify_cosign",
            &json!({
                "image_ref": "ghcr.io/fusionpanel/api:v1.2.0",
                "digest_sha256": "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
                "cosign_key_ref": "/etc/cosign/cosign.pub"
            }),
            true,
        )
        .expect("cosign spec should succeed");
        assert_eq!(cosign.details["command_spec"]["cmd"], "cosign");

        let denied = execute_managed_paas_action(
            "oci_registry.admission_gate",
            &json!({
                "image_ref": "ghcr.io/fusionpanel/api:v1.2.0",
                "require_cosign": true,
                "cosign_verified": false,
                "block_critical_cves": true,
                "critical_cves": 2,
                "high_cves": 1
            }),
            false,
        )
        .expect("admission gate should return denied result");
        assert_eq!(denied.status, "denied");
        assert!(!denied.applied);
        assert_eq!(denied.details["allowed"], false);
        assert_eq!(
            denied.details["denial_reasons"]
                .as_array()
                .expect("reasons")
                .len(),
            2
        );
    }

    #[test]
    fn gitops_sync_drift_detection_and_canary_rollback() {
        let dir = TempDir::new().expect("tempdir");
        let sync = execute_managed_paas_action(
            "managed_paas.gitops.sync",
            &json!({
                "app_name": "web-frontend",
                "repo_url": "https://github.com/fusionpanel/manifests.git",
                "target_revision": "v2.4.0",
                "repo_dir": dir.path().display().to_string(),
            }),
            true,
        )
        .expect("gitops sync dry-run should succeed");
        assert_eq!(sync.details["command_spec"]["cmd"], "git");

        let drift = execute_managed_paas_action(
            "gitops.detect_drift",
            &json!({
                "app_name": "web-frontend",
                "repo_dir": dir.path().display().to_string(),
                "target_revision": "HEAD"
            }),
            true,
        )
        .expect("gitops drift dry-run should succeed");
        assert_eq!(drift.details["command_spec"]["args"][2], "diff");

        let rollback = execute_managed_paas_action(
            "gitops.canary_rollback",
            &json!({
                "app_name": "web-frontend",
                "repo_dir": dir.path().display().to_string(),
                "previous_revision": "v2.3.9",
                "observed_5xx_rate_pct": 8,
                "max_5xx_rate_pct": 2,
                "canary_weight_pct": 30
            }),
            true,
        )
        .expect("canary rollback should succeed");
        assert_eq!(rollback.details["rollback_triggered"], true);
        assert_eq!(rollback.details["resulting_canary_weight_pct"], 0);

        let healthy = execute_managed_paas_action(
            "gitops.canary_rollback",
            &json!({
                "app_name": "web-frontend",
                "repo_dir": dir.path().display().to_string(),
                "previous_revision": "v2.3.9",
                "observed_5xx_rate_pct": 1,
                "max_5xx_rate_pct": 2,
                "canary_weight_pct": 30
            }),
            true,
        )
        .expect("healthy canary should succeed");
        assert_eq!(healthy.status, "healthy");
        assert_eq!(healthy.details["rollback_triggered"], false);
        assert_eq!(healthy.details["resulting_canary_weight_pct"], 30);
    }

    #[test]
    fn rejects_invalid_actions_and_malformed_payloads() {
        assert!(execute_managed_paas_action("", &json!({}), true).is_err());
        assert!(execute_managed_paas_action("unknown.op", &json!({}), true).is_err());
        assert!(execute_managed_paas_action(
            "ha_db_clusters.render_config",
            &json!({
                "cluster_name": "../bad",
                "engine": "postgres_patroni",
                "primary_node": "db-1"
            }),
            true
        )
        .is_err());
        assert!(execute_managed_paas_action(
            "oci_registry.verify_cosign",
            &json!({
                "image_ref": "ghcr.io/app:latest",
                "digest_sha256": "not-a-sha256"
            }),
            true
        )
        .is_err());
    }
}

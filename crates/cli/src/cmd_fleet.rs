//! Fleet CLI subcommands: `nodes`, `jobs`, `files`, and `cron`.
#![forbid(unsafe_code)]

use crate::http::{parse_body_arg, validate_api_path, ApiCall, HttpMethod};
use clap::Subcommand;
use serde_json::{json, Map, Value};

/// Manage registered agent nodes.
#[derive(Subcommand, Debug)]
pub enum Nodes {
    /// List nodes visible to the caller.
    List,
    /// Register a new node.
    Register {
        /// Human-readable node name.
        #[arg(long)]
        name: Option<String>,
        /// Node scheduling scope (e.g. "general").
        #[arg(long)]
        scope: Option<String>,
        /// Optional tenant UUID to bind the node to.
        #[arg(long)]
        tenant_id: Option<String>,
        /// Inline JSON or @<file_path> request body.
        #[arg(long)]
        body: Option<String>,
    },
    /// Fetch details for a single node.
    Get {
        /// Node UUID.
        id: String,
    },
    /// Assign an unowned node to a tenant.
    AssignTenant {
        /// Node UUID.
        id: String,
        /// Tenant UUID.
        #[arg(long)]
        tenant_id: Option<String>,
        /// Inline JSON or @<file_path> request body.
        #[arg(long)]
        body: Option<String>,
    },
    /// Update node eligibility/capabilities.
    Capabilities {
        /// Node UUID.
        id: String,
        /// Whether the node is eligible to claim jobs.
        #[arg(long, action = clap::ArgAction::Set)]
        eligible: Option<bool>,
        /// Optional scheduling scope.
        #[arg(long)]
        scope: Option<String>,
        /// Inline JSON or @<file_path> request body.
        #[arg(long)]
        body: Option<String>,
    },
    /// Revoke/delete a node.
    Delete {
        /// Node UUID.
        id: String,
    },
}

/// Manage background jobs.
#[derive(Subcommand, Debug)]
pub enum Jobs {
    /// List jobs.
    List,
    /// Get a job by ID.
    Get {
        /// Job ID.
        id: String,
    },
    /// Enqueue a new job.
    Run {
        /// Operation name (e.g. "backup.verify").
        #[arg(long)]
        operation: Option<String>,
        /// Inline JSON or @<file_path> payload object.
        #[arg(long)]
        payload: Option<String>,
        /// Inline JSON or @<file_path> full request body.
        #[arg(long)]
        body: Option<String>,
    },
    /// Fetch logs for a job.
    Logs {
        /// Job ID.
        id: String,
    },
    /// Cancel a job.
    Cancel {
        /// Job ID.
        id: String,
        /// Optional inline JSON or @<file_path> request body.
        #[arg(long)]
        body: Option<String>,
    },
}

/// Manage static website files.
#[derive(Subcommand, Debug)]
pub enum Files {
    /// List files in a site directory.
    List {
        /// Site UUID.
        site_id: String,
        /// Optional relative directory path.
        #[arg(long)]
        path: Option<String>,
    },
    /// Read a UTF-8 file from a site.
    Read {
        /// Site UUID.
        site_id: String,
        /// Relative file path.
        #[arg(long)]
        path: String,
    },
    /// Write a UTF-8 file to a site.
    Write {
        /// Site UUID.
        site_id: String,
        /// Relative file path.
        #[arg(long)]
        path: Option<String>,
        /// File content.
        #[arg(long)]
        content: Option<String>,
        /// Inline JSON or @<file_path> request body.
        #[arg(long)]
        body: Option<String>,
    },
    /// Delete a file or empty directory from a site.
    Delete {
        /// Site UUID.
        site_id: String,
        /// Relative file path.
        #[arg(long)]
        path: String,
    },
}

/// Manage scheduled cron jobs.
#[derive(Subcommand, Debug)]
pub enum Cron {
    /// List cron jobs.
    List,
    /// Create a new cron job.
    Create {
        /// Cron job name.
        #[arg(long)]
        name: Option<String>,
        /// Cron schedule expression.
        #[arg(long)]
        schedule: Option<String>,
        /// Command to execute.
        #[arg(long)]
        command: Option<String>,
        /// Whether the cron job is enabled.
        #[arg(long, action = clap::ArgAction::Set)]
        enabled: Option<bool>,
        /// Inline JSON or @<file_path> request body.
        #[arg(long)]
        body: Option<String>,
    },
    /// Update an existing cron job.
    Update {
        /// Cron job UUID.
        id: String,
        /// Cron job name.
        #[arg(long)]
        name: Option<String>,
        /// Cron schedule expression.
        #[arg(long)]
        schedule: Option<String>,
        /// Command to execute.
        #[arg(long)]
        command: Option<String>,
        /// Whether the cron job is enabled.
        #[arg(long, action = clap::ArgAction::Set)]
        enabled: Option<bool>,
        /// Inline JSON or @<file_path> request body.
        #[arg(long)]
        body: Option<String>,
    },
    /// Delete a cron job.
    Delete {
        /// Cron job UUID.
        id: String,
    },
    /// Trigger a cron job immediately.
    Run {
        /// Cron job UUID.
        id: String,
    },
}

/// Unified fleet command wrapper for API call construction.
#[derive(Debug)]
pub enum FleetCommand {
    Nodes(Nodes),
    Jobs(Jobs),
    Files(Files),
    Cron(Cron),
}

impl FleetCommand {
    /// Convert a fleet subcommand into a validated [`ApiCall`].
    pub fn to_api_call(
        &self,
        tenant_id: Option<String>,
        idempotency_key: Option<String>,
    ) -> Result<ApiCall, String> {
        let call = match self {
            Self::Nodes(cmd) => nodes_to_api_call(cmd, tenant_id, idempotency_key)?,
            Self::Jobs(cmd) => jobs_to_api_call(cmd, tenant_id, idempotency_key)?,
            Self::Files(cmd) => files_to_api_call(cmd, tenant_id, idempotency_key)?,
            Self::Cron(cmd) => cron_to_api_call(cmd, tenant_id, idempotency_key)?,
        };
        let validated_path = validate_api_path(&call.path)?;
        Ok(ApiCall {
            path: validated_path,
            ..call
        })
    }
}

fn validate_path_segment<'a>(label: &str, value: &'a str) -> Result<&'a str, String> {
    if value.is_empty() {
        return Err(format!("{label} cannot be empty"));
    }
    if value.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(format!(
            "{label} contains invalid whitespace or control characters"
        ));
    }
    if value.contains('/') || value.contains('\\') || value.contains('?') || value.contains('#') {
        return Err(format!("{label} contains disallowed path characters"));
    }
    if value == "." || value == ".." || value.contains("..") {
        return Err(format!("{label} must not contain path traversal segments"));
    }
    let lower = value.to_ascii_lowercase();
    if lower.contains("%2e") || lower.contains("%2f") || lower.contains("%5c") {
        return Err(format!(
            "{label} contains disallowed percent-encoded traversal sequences"
        ));
    }
    Ok(value)
}

fn validate_and_encode_file_query(raw: &str, allow_empty: bool) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        if allow_empty {
            return Ok(String::new());
        }
        return Err("File path cannot be empty".to_string());
    }
    if trimmed.chars().any(char::is_control) {
        return Err("File path contains control characters".to_string());
    }
    if trimmed.contains('\\') || trimmed.contains('#') || trimmed.contains("//") {
        return Err("File path contains disallowed characters".to_string());
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("%2e") || lower.contains("%2f") || lower.contains("%5c") {
        return Err(
            "File path contains disallowed percent-encoded traversal sequences".to_string(),
        );
    }
    for seg in trimmed.split('/') {
        if seg == "." || seg == ".." {
            return Err("File path must not contain '.' or '..' segments".to_string());
        }
    }
    let mut encoded = String::with_capacity(trimmed.len());
    for byte in trimmed.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'/' => {
                encoded.push(*byte as char);
            }
            _ => {
                encoded.push_str(&format!("%{:02X}", byte));
            }
        }
    }
    Ok(encoded)
}

fn make_call(
    method: HttpMethod,
    path: String,
    body: Option<Value>,
    tenant_id: Option<String>,
    idempotency_key: Option<String>,
) -> ApiCall {
    ApiCall {
        method,
        path,
        body,
        idempotency_key,
        tenant_id,
    }
}

fn nodes_to_api_call(
    cmd: &Nodes,
    tenant_id: Option<String>,
    idempotency_key: Option<String>,
) -> Result<ApiCall, String> {
    match cmd {
        Nodes::List => Ok(make_call(
            HttpMethod::Get,
            "/v1/nodes".to_string(),
            None,
            tenant_id,
            idempotency_key,
        )),
        Nodes::Register {
            name,
            scope,
            tenant_id: body_tenant_id,
            body,
        } => {
            let payload = match body {
                Some(raw) => parse_body_arg(raw)?,
                None => {
                    let name = name.as_ref().ok_or_else(|| {
                        "Either --name or --body must be provided for 'nodes register'".to_string()
                    })?;
                    let mut obj = Map::new();
                    obj.insert("name".to_string(), Value::String(name.clone()));
                    if let Some(s) = scope {
                        obj.insert("scope".to_string(), Value::String(s.clone()));
                    }
                    if let Some(tid) = body_tenant_id {
                        obj.insert("tenant_id".to_string(), Value::String(tid.clone()));
                    }
                    Value::Object(obj)
                }
            };
            Ok(make_call(
                HttpMethod::Post,
                "/v1/nodes/register".to_string(),
                Some(payload),
                tenant_id,
                idempotency_key,
            ))
        }
        Nodes::Get { id } => {
            let id = validate_path_segment("node id", id)?;
            Ok(make_call(
                HttpMethod::Get,
                format!("/v1/nodes/{id}"),
                None,
                tenant_id,
                idempotency_key,
            ))
        }
        Nodes::AssignTenant {
            id,
            tenant_id: target_tenant_id,
            body,
        } => {
            let id = validate_path_segment("node id", id)?;
            let payload = match body {
                Some(raw) => parse_body_arg(raw)?,
                None => {
                    let tid = target_tenant_id.as_ref().ok_or_else(|| {
                        "Either --tenant-id or --body must be provided for 'nodes assign-tenant'"
                            .to_string()
                    })?;
                    json!({ "tenant_id": tid })
                }
            };
            Ok(make_call(
                HttpMethod::Post,
                format!("/v1/nodes/{id}/tenant"),
                Some(payload),
                tenant_id,
                idempotency_key,
            ))
        }
        Nodes::Capabilities {
            id,
            eligible,
            scope,
            body,
        } => {
            let id = validate_path_segment("node id", id)?;
            let payload = match body {
                Some(raw) => parse_body_arg(raw)?,
                None => {
                    let eligible = (*eligible).ok_or_else(|| {
                        "Either --eligible or --body must be provided for 'nodes capabilities'"
                            .to_string()
                    })?;
                    let mut obj = Map::new();
                    obj.insert("eligible".to_string(), Value::Bool(eligible));
                    if let Some(s) = scope {
                        obj.insert("scope".to_string(), Value::String(s.clone()));
                    }
                    Value::Object(obj)
                }
            };
            Ok(make_call(
                HttpMethod::Post,
                format!("/v1/nodes/{id}/eligibility"),
                Some(payload),
                tenant_id,
                idempotency_key,
            ))
        }
        Nodes::Delete { id } => {
            let id = validate_path_segment("node id", id)?;
            Ok(make_call(
                HttpMethod::Post,
                format!("/v1/nodes/{id}/revoke"),
                None,
                tenant_id,
                idempotency_key,
            ))
        }
    }
}

fn jobs_to_api_call(
    cmd: &Jobs,
    tenant_id: Option<String>,
    idempotency_key: Option<String>,
) -> Result<ApiCall, String> {
    match cmd {
        Jobs::List => Ok(make_call(
            HttpMethod::Get,
            "/v1/jobs".to_string(),
            None,
            tenant_id,
            idempotency_key,
        )),
        Jobs::Get { id } => {
            let id = validate_path_segment("job id", id)?;
            Ok(make_call(
                HttpMethod::Get,
                format!("/v1/jobs/{id}"),
                None,
                tenant_id,
                idempotency_key,
            ))
        }
        Jobs::Run {
            operation,
            payload,
            body,
        } => {
            let req_body = match body {
                Some(raw) => parse_body_arg(raw)?,
                None => {
                    let op = operation.as_ref().ok_or_else(|| {
                        "Either --operation or --body must be provided for 'jobs run'".to_string()
                    })?;
                    let payload_val = match payload {
                        Some(raw_payload) => parse_body_arg(raw_payload)?,
                        None => json!({}),
                    };
                    json!({
                        "operation": op,
                        "payload": payload_val,
                    })
                }
            };
            Ok(make_call(
                HttpMethod::Post,
                "/v1/jobs".to_string(),
                Some(req_body),
                tenant_id,
                idempotency_key,
            ))
        }
        Jobs::Logs { id } => {
            let id = validate_path_segment("job id", id)?;
            Ok(make_call(
                HttpMethod::Get,
                format!("/v1/jobs/{id}/logs"),
                None,
                tenant_id,
                idempotency_key,
            ))
        }
        Jobs::Cancel { id, body } => {
            let id = validate_path_segment("job id", id)?;
            let req_body = body.as_deref().map(parse_body_arg).transpose()?;
            Ok(make_call(
                HttpMethod::Post,
                format!("/v1/jobs/{id}/cancel"),
                req_body,
                tenant_id,
                idempotency_key,
            ))
        }
    }
}

fn files_to_api_call(
    cmd: &Files,
    tenant_id: Option<String>,
    idempotency_key: Option<String>,
) -> Result<ApiCall, String> {
    match cmd {
        Files::List { site_id, path } => {
            let site_id = validate_path_segment("site id", site_id)?;
            let url_path = match path {
                Some(p) => {
                    let encoded = validate_and_encode_file_query(p, true)?;
                    if encoded.is_empty() {
                        format!("/v1/files/{site_id}/list")
                    } else {
                        format!("/v1/files/{site_id}/list?path={encoded}")
                    }
                }
                None => format!("/v1/files/{site_id}/list"),
            };
            Ok(make_call(
                HttpMethod::Get,
                url_path,
                None,
                tenant_id,
                idempotency_key,
            ))
        }
        Files::Read { site_id, path } => {
            let site_id = validate_path_segment("site id", site_id)?;
            let encoded = validate_and_encode_file_query(path, false)?;
            Ok(make_call(
                HttpMethod::Get,
                format!("/v1/files/{site_id}/read?path={encoded}"),
                None,
                tenant_id,
                idempotency_key,
            ))
        }
        Files::Write {
            site_id,
            path,
            content,
            body,
        } => {
            let site_id = validate_path_segment("site id", site_id)?;
            let req_body = match body {
                Some(raw) => parse_body_arg(raw)?,
                None => {
                    let file_path = path.as_ref().ok_or_else(|| {
                        "Either --path and --content, or --body must be provided for 'files write'"
                            .to_string()
                    })?;
                    let file_content = content.as_ref().ok_or_else(|| {
                        "Either --content or --body must be provided for 'files write'".to_string()
                    })?;
                    json!({
                        "path": file_path,
                        "content": file_content,
                    })
                }
            };
            Ok(make_call(
                HttpMethod::Put,
                format!("/v1/files/{site_id}/write"),
                Some(req_body),
                tenant_id,
                idempotency_key,
            ))
        }
        Files::Delete { site_id, path } => {
            let site_id = validate_path_segment("site id", site_id)?;
            let encoded = validate_and_encode_file_query(path, false)?;
            Ok(make_call(
                HttpMethod::Delete,
                format!("/v1/files/{site_id}/delete?path={encoded}"),
                None,
                tenant_id,
                idempotency_key,
            ))
        }
    }
}

fn build_cron_body(
    name: Option<&str>,
    schedule: Option<&str>,
    command: Option<&str>,
    enabled: Option<bool>,
    require_all: bool,
    subcommand_name: &str,
) -> Result<Value, String> {
    if require_all && (name.is_none() || schedule.is_none() || command.is_none()) {
        return Err(format!(
            "--name, --schedule, and --command (or --body) are required for 'cron {subcommand_name}'"
        ));
    }
    let mut obj = Map::new();
    if let Some(v) = name {
        obj.insert("name".to_string(), Value::String(v.to_string()));
    }
    if let Some(v) = schedule {
        obj.insert("schedule".to_string(), Value::String(v.to_string()));
    }
    if let Some(v) = command {
        obj.insert("command".to_string(), Value::String(v.to_string()));
    }
    if let Some(v) = enabled {
        obj.insert("enabled".to_string(), Value::Bool(v));
    }
    if obj.is_empty() {
        return Err(format!(
            "At least one field flag or --body must be provided for 'cron {subcommand_name}'"
        ));
    }
    Ok(Value::Object(obj))
}

fn cron_to_api_call(
    cmd: &Cron,
    tenant_id: Option<String>,
    idempotency_key: Option<String>,
) -> Result<ApiCall, String> {
    match cmd {
        Cron::List => Ok(make_call(
            HttpMethod::Get,
            "/v1/cron".to_string(),
            None,
            tenant_id,
            idempotency_key,
        )),
        Cron::Create {
            name,
            schedule,
            command,
            enabled,
            body,
        } => {
            let req_body = match body {
                Some(raw) => parse_body_arg(raw)?,
                None => build_cron_body(
                    name.as_deref(),
                    schedule.as_deref(),
                    command.as_deref(),
                    *enabled,
                    true,
                    "create",
                )?,
            };
            Ok(make_call(
                HttpMethod::Post,
                "/v1/cron".to_string(),
                Some(req_body),
                tenant_id,
                idempotency_key,
            ))
        }
        Cron::Update {
            id,
            name,
            schedule,
            command,
            enabled,
            body,
        } => {
            let id = validate_path_segment("cron id", id)?;
            let req_body = match body {
                Some(raw) => parse_body_arg(raw)?,
                None => build_cron_body(
                    name.as_deref(),
                    schedule.as_deref(),
                    command.as_deref(),
                    *enabled,
                    false,
                    "update",
                )?,
            };
            Ok(make_call(
                HttpMethod::Put,
                format!("/v1/cron/{id}"),
                Some(req_body),
                tenant_id,
                idempotency_key,
            ))
        }
        Cron::Delete { id } => {
            let id = validate_path_segment("cron id", id)?;
            Ok(make_call(
                HttpMethod::Delete,
                format!("/v1/cron/{id}"),
                None,
                tenant_id,
                idempotency_key,
            ))
        }
        Cron::Run { id } => {
            let id = validate_path_segment("cron id", id)?;
            Ok(make_call(
                HttpMethod::Post,
                format!("/v1/cron/{id}/run"),
                None,
                tenant_id,
                idempotency_key,
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::NamedTempFile;

    #[test]
    fn nodes_routes_map_correctly() {
        let list = FleetCommand::Nodes(Nodes::List)
            .to_api_call(None, None)
            .unwrap();
        assert_eq!(list.method, HttpMethod::Get);
        assert_eq!(list.path, "/v1/nodes");

        let reg = FleetCommand::Nodes(Nodes::Register {
            name: Some("worker-1".into()),
            scope: Some("general".into()),
            tenant_id: None,
            body: None,
        })
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(reg.method, HttpMethod::Post);
        assert_eq!(reg.path, "/v1/nodes/register");
        assert_eq!(
            reg.body,
            Some(json!({"name": "worker-1", "scope": "general"}))
        );

        let get = FleetCommand::Nodes(Nodes::Get { id: "n-1".into() })
            .to_api_call(None, None)
            .unwrap();
        assert_eq!(get.method, HttpMethod::Get);
        assert_eq!(get.path, "/v1/nodes/n-1");

        let assign = FleetCommand::Nodes(Nodes::AssignTenant {
            id: "n-1".into(),
            tenant_id: Some("t-1".into()),
            body: None,
        })
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(assign.method, HttpMethod::Post);
        assert_eq!(assign.path, "/v1/nodes/n-1/tenant");
        assert_eq!(assign.body, Some(json!({"tenant_id": "t-1"})));

        let caps = FleetCommand::Nodes(Nodes::Capabilities {
            id: "n-1".into(),
            eligible: Some(false),
            scope: Some("gpu".into()),
            body: None,
        })
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(caps.method, HttpMethod::Post);
        assert_eq!(caps.path, "/v1/nodes/n-1/eligibility");
        assert_eq!(caps.body, Some(json!({"eligible": false, "scope": "gpu"})));

        let del = FleetCommand::Nodes(Nodes::Delete { id: "n-1".into() })
            .to_api_call(None, None)
            .unwrap();
        assert_eq!(del.method, HttpMethod::Post);
        assert_eq!(del.path, "/v1/nodes/n-1/revoke");
    }

    #[test]
    fn jobs_routes_map_correctly() {
        let list = FleetCommand::Jobs(Jobs::List)
            .to_api_call(None, None)
            .unwrap();
        assert_eq!(list.method, HttpMethod::Get);
        assert_eq!(list.path, "/v1/jobs");

        let get = FleetCommand::Jobs(Jobs::Get { id: "j-1".into() })
            .to_api_call(None, None)
            .unwrap();
        assert_eq!(get.method, HttpMethod::Get);
        assert_eq!(get.path, "/v1/jobs/j-1");

        let run = FleetCommand::Jobs(Jobs::Run {
            operation: Some("backup.verify".into()),
            payload: Some(r#"{"site":"s-1"}"#.into()),
            body: None,
        })
        .to_api_call(None, Some("idem-1".into()))
        .unwrap();
        assert_eq!(run.method, HttpMethod::Post);
        assert_eq!(run.path, "/v1/jobs");
        assert_eq!(run.idempotency_key.as_deref(), Some("idem-1"));
        assert_eq!(
            run.body,
            Some(json!({"operation": "backup.verify", "payload": {"site": "s-1"}}))
        );

        let logs = FleetCommand::Jobs(Jobs::Logs { id: "j-1".into() })
            .to_api_call(None, None)
            .unwrap();
        assert_eq!(logs.method, HttpMethod::Get);
        assert_eq!(logs.path, "/v1/jobs/j-1/logs");

        let cancel = FleetCommand::Jobs(Jobs::Cancel {
            id: "j-1".into(),
            body: None,
        })
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(cancel.method, HttpMethod::Post);
        assert_eq!(cancel.path, "/v1/jobs/j-1/cancel");
    }

    #[test]
    fn files_routes_map_correctly() {
        let list = FleetCommand::Files(Files::List {
            site_id: "site-1".into(),
            path: Some("sub/dir".into()),
        })
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(list.method, HttpMethod::Get);
        assert_eq!(list.path, "/v1/files/site-1/list?path=sub/dir");

        let read = FleetCommand::Files(Files::Read {
            site_id: "site-1".into(),
            path: "my file.txt".into(),
        })
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(read.method, HttpMethod::Get);
        assert_eq!(read.path, "/v1/files/site-1/read?path=my%20file.txt");

        let write = FleetCommand::Files(Files::Write {
            site_id: "site-1".into(),
            path: Some("index.html".into()),
            content: Some("<h1>hi</h1>".into()),
            body: None,
        })
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(write.method, HttpMethod::Put);
        assert_eq!(write.path, "/v1/files/site-1/write");
        assert_eq!(
            write.body,
            Some(json!({"path": "index.html", "content": "<h1>hi</h1>"}))
        );

        let del = FleetCommand::Files(Files::Delete {
            site_id: "site-1".into(),
            path: "old.txt".into(),
        })
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(del.method, HttpMethod::Delete);
        assert_eq!(del.path, "/v1/files/site-1/delete?path=old.txt");
    }

    #[test]
    fn cron_routes_map_correctly() {
        let list = FleetCommand::Cron(Cron::List)
            .to_api_call(None, None)
            .unwrap();
        assert_eq!(list.method, HttpMethod::Get);
        assert_eq!(list.path, "/v1/cron");

        let create = FleetCommand::Cron(Cron::Create {
            name: Some("nightly".into()),
            schedule: Some("0 2 * * *".into()),
            command: Some("echo ok".into()),
            enabled: Some(true),
            body: None,
        })
        .to_api_call(Some("t-1".into()), Some("k-1".into()))
        .unwrap();
        assert_eq!(create.method, HttpMethod::Post);
        assert_eq!(create.path, "/v1/cron");
        assert_eq!(create.tenant_id.as_deref(), Some("t-1"));
        assert_eq!(create.idempotency_key.as_deref(), Some("k-1"));
        assert_eq!(
            create.body,
            Some(json!({
                "name": "nightly",
                "schedule": "0 2 * * *",
                "command": "echo ok",
                "enabled": true
            }))
        );

        let update = FleetCommand::Cron(Cron::Update {
            id: "c-1".into(),
            name: None,
            schedule: None,
            command: None,
            enabled: Some(false),
            body: None,
        })
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(update.method, HttpMethod::Put);
        assert_eq!(update.path, "/v1/cron/c-1");
        assert_eq!(update.body, Some(json!({"enabled": false})));

        let del = FleetCommand::Cron(Cron::Delete { id: "c-1".into() })
            .to_api_call(None, None)
            .unwrap();
        assert_eq!(del.method, HttpMethod::Delete);
        assert_eq!(del.path, "/v1/cron/c-1");

        let run = FleetCommand::Cron(Cron::Run { id: "c-1".into() })
            .to_api_call(None, None)
            .unwrap();
        assert_eq!(run.method, HttpMethod::Post);
        assert_eq!(run.path, "/v1/cron/c-1/run");
    }

    #[test]
    fn rejects_path_injection_in_ids_and_file_paths() {
        for bad_id in [
            "",
            "../admin",
            "a/b",
            "a\\b",
            "a?x=1",
            "a#frag",
            "%2e%2e",
            "id with space",
            "id\nnewline",
        ] {
            assert!(FleetCommand::Nodes(Nodes::Get { id: bad_id.into() })
                .to_api_call(None, None)
                .is_err());
            assert!(FleetCommand::Jobs(Jobs::Get { id: bad_id.into() })
                .to_api_call(None, None)
                .is_err());
            assert!(FleetCommand::Files(Files::List {
                site_id: bad_id.into(),
                path: None,
            })
            .to_api_call(None, None)
            .is_err());
            assert!(FleetCommand::Cron(Cron::Delete { id: bad_id.into() })
                .to_api_call(None, None)
                .is_err());
        }

        for bad_file_path in ["../etc/passwd", "a/../../b", "a\\b", "a#frag", "%2e%2e/x"] {
            assert!(FleetCommand::Files(Files::Read {
                site_id: "site-1".into(),
                path: bad_file_path.into(),
            })
            .to_api_call(None, None)
            .is_err());
        }
    }

    #[test]
    fn supports_inline_and_file_body_parsing() {
        let inline = FleetCommand::Nodes(Nodes::Register {
            name: None,
            scope: None,
            tenant_id: None,
            body: Some(r#"{"name":"node-a","scope":"edge"}"#.into()),
        })
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(
            inline.body,
            Some(json!({"name": "node-a", "scope": "edge"}))
        );

        let mut tmp = NamedTempFile::new().unwrap();
        write!(
            tmp,
            r#"{{"name":"from-file","schedule":"* * * * *","command":"true","enabled":true}}"#
        )
        .unwrap();
        let file_call = FleetCommand::Cron(Cron::Create {
            name: None,
            schedule: None,
            command: None,
            enabled: None,
            body: Some(format!("@{}", tmp.path().display())),
        })
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(
            file_call.body,
            Some(json!({
                "name": "from-file",
                "schedule": "* * * * *",
                "command": "true",
                "enabled": true
            }))
        );

        let bad = FleetCommand::Jobs(Jobs::Run {
            operation: None,
            payload: None,
            body: Some("{not-json}".into()),
        })
        .to_api_call(None, None);
        assert!(bad.is_err());
    }
}

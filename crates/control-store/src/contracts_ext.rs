#![forbid(unsafe_code)]

//! Sprint 39 persistence & contract engine: Versioned OpenAPI 3.1.0 contract
//! & route drift check (NODE-13, ADM-08), deterministic typed SDK metadata
//! (ADM-08), and native Terraform provider schema & state simulator (ADM-13).

use crate::{sha256_hex, ControlStore, StoreError};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

pub const OPENAPI_VERSION: &str = "3.1.0";
pub const CONTRACT_SPEC_VERSION: &str = "1.0.0";

pub const SUPPORTED_TERRAFORM_RESOURCES: &[&str] = &[
    "fusionpanel_node",
    "fusionpanel_website",
    "fusionpanel_dns_zone",
    "fusionpanel_database",
    "fusionpanel_container",
    "fusionpanel_rbac_role",
];

const TS_SDK_SOURCE: &str = include_str!("../../../sdks/typescript/src/index.ts");
const PY_SDK_SOURCE: &str = include_str!("../../../sdks/python/fusionpanel_sdk/__init__.py");
const RUST_SDK_SOURCE: &str = include_str!("../../../sdks/rust/src/lib.rs");
const TF_SCHEMA_SOURCE: &str =
    include_str!("../../../sdks/terraform-provider-fusionpanel/schema.json");

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DriftCheckReport {
    pub id: Uuid,
    pub zero_drift: bool,
    pub status: String,
    pub contract_version: String,
    pub checked_routes: usize,
    pub documented_routes: usize,
    pub missing_in_spec: Vec<String>,
    pub extra_in_spec: Vec<String>,
    pub spec_sha256: String,
    pub checked_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SdkArtifactMetadata {
    pub language: String,
    pub package_name: String,
    pub version: String,
    pub entry_point: String,
    pub sha256: String,
    pub bytes: usize,
    pub endpoints_covered: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerraformResourceInput {
    pub resource_type: String,
    pub resource_name: String,
    #[serde(default)]
    pub attributes: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerraformResourceRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub address: String,
    pub resource_type: String,
    pub resource_name: String,
    pub attributes: Value,
    pub state_serial: i64,
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerraformPlannedChange {
    pub address: String,
    pub resource_type: String,
    pub action: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerraformPlanResult {
    pub plan_id: Uuid,
    pub valid: bool,
    pub format: String,
    pub to_add: usize,
    pub to_change: usize,
    pub to_destroy: usize,
    pub no_change: usize,
    pub summary: String,
    pub changes: Vec<TerraformPlannedChange>,
    pub diagnostics: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerraformApplyResult {
    pub status: String,
    pub applied_count: usize,
    pub created: usize,
    pub updated: usize,
    pub state_serial: i64,
    pub resources: Vec<TerraformResourceRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerraformDestroyResult {
    pub status: String,
    pub destroyed_count: usize,
    pub destroyed_addresses: Vec<String>,
    pub state_serial: i64,
}

fn op_entry(tag: &str, summary: &str, has_body: bool) -> Value {
    let mut obj = Map::new();
    obj.insert("tags".to_string(), json!([tag]));
    obj.insert("summary".to_string(), json!(summary));
    if has_body {
        obj.insert(
            "requestBody".to_string(),
            json!({
                "required": true,
                "content": {
                    "application/json": {
                        "schema": { "type": "object" }
                    }
                }
            }),
        );
    }
    obj.insert(
        "responses".to_string(),
        json!({
            "200": { "description": "Success" }
        }),
    );
    Value::Object(obj)
}

/// Canonical route table covered by the OpenAPI 3.1.0 contract.
pub fn canonical_registered_routes() -> Vec<(String, String)> {
    vec![
        ("GET".into(), "/v1/health".into()),
        ("GET".into(), "/v1/capabilities".into()),
        ("GET".into(), "/v1/nodes".into()),
        ("POST".into(), "/v1/nodes/register".into()),
        ("POST".into(), "/v1/nodes/{id}/heartbeat".into()),
        ("GET".into(), "/v1/nodes/{id}/jobs".into()),
        ("POST".into(), "/v1/jobs/{id}/result".into()),
        ("GET".into(), "/v1/websites".into()),
        ("POST".into(), "/v1/websites".into()),
        ("GET".into(), "/v1/websites/{id}".into()),
        ("DELETE".into(), "/v1/websites/{id}".into()),
        ("PUT".into(), "/v1/websites/{id}/tls".into()),
        ("GET".into(), "/v1/databases".into()),
        ("POST".into(), "/v1/databases".into()),
        ("GET".into(), "/v1/databases/{id}".into()),
        ("DELETE".into(), "/v1/databases/{id}".into()),
        ("POST".into(), "/v1/databases/{id}/users".into()),
        ("GET".into(), "/v1/dns/zones".into()),
        ("POST".into(), "/v1/dns/zones".into()),
        ("POST".into(), "/v1/dns/zones/{id}/records".into()),
        ("GET".into(), "/v1/containers".into()),
        ("POST".into(), "/v1/containers".into()),
        ("GET".into(), "/v1/containers/{id}".into()),
        ("POST".into(), "/v1/containers/{id}/action".into()),
        ("GET".into(), "/v1/admin/users".into()),
        ("POST".into(), "/v1/admin/users".into()),
        ("DELETE".into(), "/v1/admin/users/{id}".into()),
        ("GET".into(), "/v1/admin/tokens".into()),
        ("POST".into(), "/v1/admin/tokens".into()),
        ("DELETE".into(), "/v1/admin/tokens/{id}".into()),
        ("GET".into(), "/v1/admin/audit".into()),
        ("GET".into(), "/v1/backups".into()),
        ("POST".into(), "/v1/backups".into()),
        ("POST".into(), "/v1/backups/{id}/restore".into()),
        ("GET".into(), "/v1/backup-schedules".into()),
        ("GET".into(), "/v1/telemetry/summary".into()),
        ("GET".into(), "/v1/telemetry/slo".into()),
        ("GET".into(), "/v1/admin/resellers".into()),
        ("GET".into(), "/v1/admin/whitelabel".into()),
        ("GET".into(), "/v1/admin/iac/export".into()),
        ("GET".into(), "/v1/cicd/targets".into()),
        ("POST".into(), "/v1/cicd/builds".into()),
        ("GET".into(), "/v1/openapi.json".into()),
        ("POST".into(), "/v1/contracts/drift-check".into()),
        ("GET".into(), "/v1/contracts/sdks".into()),
        ("GET".into(), "/v1/contracts/terraform/state".into()),
        ("POST".into(), "/v1/contracts/terraform/plan".into()),
        ("POST".into(), "/v1/contracts/terraform/apply".into()),
        ("POST".into(), "/v1/contracts/terraform/destroy".into()),
    ]
}

fn route_meta(method: &str, path: &str) -> (&'static str, &'static str, bool) {
    let tag = if path.starts_with("/v1/nodes") || path.starts_with("/v1/jobs") {
        "nodes"
    } else if path.starts_with("/v1/websites") {
        "websites"
    } else if path.starts_with("/v1/databases") {
        "databases"
    } else if path.starts_with("/v1/dns") {
        "dns"
    } else if path.starts_with("/v1/containers") {
        "containers"
    } else if path.starts_with("/v1/admin/users")
        || path.starts_with("/v1/admin/tokens")
        || path.starts_with("/v1/admin/audit")
    {
        "rbac"
    } else if path.starts_with("/v1/backups") || path.starts_with("/v1/backup-schedules") {
        "backups"
    } else if path.starts_with("/v1/telemetry") {
        "telemetry"
    } else if path.starts_with("/v1/admin") {
        "admin"
    } else if path.starts_with("/v1/cicd") {
        "cicd"
    } else {
        "contracts"
    };
    let has_body = matches!(method, "POST" | "PUT" | "PATCH");
    let summary = match (method, path) {
        ("GET", "/v1/openapi.json") => "Retrieve OpenAPI 3.1.0 contract specification",
        ("POST", "/v1/contracts/drift-check") => {
            "Verify zero drift between registered routes and OpenAPI spec"
        }
        ("GET", "/v1/contracts/sdks") => "List deterministic typed SDK artifacts and checksums",
        ("GET", "/v1/contracts/terraform/state") => {
            "List tenant Terraform provider state resources"
        }
        ("POST", "/v1/contracts/terraform/plan") => {
            "Compute deterministic Terraform execution plan"
        }
        ("POST", "/v1/contracts/terraform/apply") => "Apply Terraform resources to tenant state",
        ("POST", "/v1/contracts/terraform/destroy") => {
            "Destroy Terraform resources from tenant state"
        }
        _ => "Control plane operation",
    };
    (tag, summary, has_body)
}

/// Builds the deterministic OpenAPI 3.1.0 specification document.
pub fn build_openapi_spec() -> Value {
    let mut paths_map: BTreeMap<String, Map<String, Value>> = BTreeMap::new();
    for (method, path) in canonical_registered_routes() {
        let (tag, summary, has_body) = route_meta(&method, &path);
        let method_lower = method.to_ascii_lowercase();
        paths_map
            .entry(path)
            .or_default()
            .insert(method_lower, op_entry(tag, summary, has_body));
    }

    let paths_json: Map<String, Value> = paths_map
        .into_iter()
        .map(|(k, v)| (k, Value::Object(v)))
        .collect();

    json!({
        "openapi": OPENAPI_VERSION,
        "info": {
            "title": "FusionPanel Control Plane API",
            "version": CONTRACT_SPEC_VERSION,
            "summary": "Versioned OpenAPI 3.1.0 contract for FusionPanel control plane",
            "license": {
                "name": "AGPL-3.0-or-later"
            }
        },
        "servers": [
            { "url": "/", "description": "Active control plane endpoint" }
        ],
        "tags": [
            { "name": "nodes", "description": "Node registration, heartbeats, and jobs" },
            { "name": "websites", "description": "Website lifecycle and TLS management" },
            { "name": "databases", "description": "Database instances and users" },
            { "name": "dns", "description": "Authoritative DNS zones and records" },
            { "name": "containers", "description": "OCI container workloads" },
            { "name": "rbac", "description": "Operators, API tokens, and audit logs" },
            { "name": "backups", "description": "Backups, schedules, and restores" },
            { "name": "telemetry", "description": "Control plane telemetry and SLOs" },
            { "name": "admin", "description": "Resellers, branding, and IaC" },
            { "name": "cicd", "description": "Git targets and build pipelines" },
            { "name": "contracts", "description": "OpenAPI, SDKs, and Terraform provider" }
        ],
        "paths": Value::Object(paths_json),
        "components": {
            "securitySchemes": {
                "bearerAuth": {
                    "type": "http",
                    "scheme": "bearer",
                    "bearerFormat": "JWT"
                }
            },
            "schemas": {
                "Node": {
                    "type": "object",
                    "properties": {
                        "node_id": { "type": "string", "format": "uuid" },
                        "name": { "type": "string" },
                        "scope": { "type": "string" },
                        "eligible": { "type": "boolean" }
                    },
                    "required": ["node_id", "name"]
                },
                "Website": {
                    "type": "object",
                    "properties": {
                        "id": { "type": "string", "format": "uuid" },
                        "domain": { "type": "string" },
                        "kind": { "type": "string" },
                        "state": { "type": "string" }
                    },
                    "required": ["id", "domain", "kind"]
                },
                "Database": {
                    "type": "object",
                    "properties": {
                        "id": { "type": "string", "format": "uuid" },
                        "name": { "type": "string" },
                        "engine": { "type": "string", "enum": ["postgresql", "mariadb"] }
                    },
                    "required": ["id", "name", "engine"]
                },
                "DnsZone": {
                    "type": "object",
                    "properties": {
                        "id": { "type": "string", "format": "uuid" },
                        "domain": { "type": "string" },
                        "default_ttl": { "type": "integer" }
                    },
                    "required": ["id", "domain"]
                },
                "Container": {
                    "type": "object",
                    "properties": {
                        "id": { "type": "string", "format": "uuid" },
                        "name": { "type": "string" },
                        "image": { "type": "string" },
                        "state": { "type": "string" }
                    },
                    "required": ["id", "name", "image"]
                },
                "RbacRole": {
                    "type": "object",
                    "properties": {
                        "name": { "type": "string" },
                        "permissions": { "type": "array", "items": { "type": "string" } }
                    },
                    "required": ["name", "permissions"]
                },
                "DriftCheckReport": {
                    "type": "object",
                    "properties": {
                        "zero_drift": { "type": "boolean" },
                        "contract_version": { "type": "string" },
                        "checked_routes": { "type": "integer" },
                        "documented_routes": { "type": "integer" },
                        "missing_in_spec": { "type": "array", "items": { "type": "string" } },
                        "extra_in_spec": { "type": "array", "items": { "type": "string" } },
                        "spec_sha256": { "type": "string" }
                    },
                    "required": ["zero_drift", "contract_version", "spec_sha256"]
                }
            }
        }
    })
}

/// Evaluates route drift between registered routes and the OpenAPI 3.1.0 spec.
pub fn evaluate_route_drift(
    registered_routes: Option<&[(String, String)]>,
    checked_at: &str,
) -> DriftCheckReport {
    let spec = build_openapi_spec();
    let spec_bytes = serde_json::to_vec(&spec).unwrap_or_default();
    let spec_sha256 = sha256_hex(&spec_bytes);

    let mut documented: BTreeSet<String> = BTreeSet::new();
    if let Some(paths) = spec.get("paths").and_then(|v| v.as_object()) {
        for (path, methods_val) in paths {
            if let Some(methods_obj) = methods_val.as_object() {
                for method in methods_obj.keys() {
                    documented.insert(format!("{} {}", method.to_ascii_uppercase(), path));
                }
            }
        }
    }

    let canonical = canonical_registered_routes();
    let target_routes = registered_routes.unwrap_or(&canonical);
    let mut registered: BTreeSet<String> = BTreeSet::new();
    for (method, path) in target_routes {
        registered.insert(format!(
            "{} {}",
            method.trim().to_ascii_uppercase(),
            path.trim()
        ));
    }

    let missing_in_spec: Vec<String> = registered.difference(&documented).cloned().collect();
    let extra_in_spec: Vec<String> = documented.difference(&registered).cloned().collect();
    let zero_drift = missing_in_spec.is_empty() && extra_in_spec.is_empty();

    DriftCheckReport {
        id: Uuid::new_v4(),
        zero_drift,
        status: if zero_drift {
            "clean".to_string()
        } else {
            "drift_detected".to_string()
        },
        contract_version: OPENAPI_VERSION.to_string(),
        checked_routes: registered.len(),
        documented_routes: documented.len(),
        missing_in_spec,
        extra_in_spec,
        spec_sha256,
        checked_at: checked_at.to_string(),
    }
}

/// Returns deterministic metadata and SHA-256 checksums for all generated SDKs.
pub fn list_sdk_artifacts() -> Vec<SdkArtifactMetadata> {
    let endpoints_covered = canonical_registered_routes().len();
    vec![
        SdkArtifactMetadata {
            language: "typescript".to_string(),
            package_name: "@fusionpanel/sdk".to_string(),
            version: CONTRACT_SPEC_VERSION.to_string(),
            entry_point: "sdks/typescript/src/index.ts".to_string(),
            sha256: sha256_hex(TS_SDK_SOURCE.as_bytes()),
            bytes: TS_SDK_SOURCE.len(),
            endpoints_covered,
        },
        SdkArtifactMetadata {
            language: "python".to_string(),
            package_name: "fusionpanel-sdk".to_string(),
            version: CONTRACT_SPEC_VERSION.to_string(),
            entry_point: "sdks/python/fusionpanel_sdk/__init__.py".to_string(),
            sha256: sha256_hex(PY_SDK_SOURCE.as_bytes()),
            bytes: PY_SDK_SOURCE.len(),
            endpoints_covered,
        },
        SdkArtifactMetadata {
            language: "rust".to_string(),
            package_name: "fusionpanel-sdk".to_string(),
            version: CONTRACT_SPEC_VERSION.to_string(),
            entry_point: "sdks/rust/src/lib.rs".to_string(),
            sha256: sha256_hex(RUST_SDK_SOURCE.as_bytes()),
            bytes: RUST_SDK_SOURCE.len(),
            endpoints_covered,
        },
        SdkArtifactMetadata {
            language: "terraform".to_string(),
            package_name: "terraform-provider-fusionpanel".to_string(),
            version: CONTRACT_SPEC_VERSION.to_string(),
            entry_point: "sdks/terraform-provider-fusionpanel/schema.json".to_string(),
            sha256: sha256_hex(TF_SCHEMA_SOURCE.as_bytes()),
            bytes: TF_SCHEMA_SOURCE.len(),
            endpoints_covered: SUPPORTED_TERRAFORM_RESOURCES.len(),
        },
    ]
}

pub fn terraform_provider_schema() -> Value {
    serde_json::from_str(TF_SCHEMA_SOURCE).unwrap_or_else(|_| json!({}))
}

fn validate_terraform_resource(res: &TerraformResourceInput) -> Result<(), StoreError> {
    if !SUPPORTED_TERRAFORM_RESOURCES.contains(&res.resource_type.as_str()) {
        return Err(StoreError::Parse(format!(
            "Unsupported Terraform resource type: {}",
            res.resource_type
        )));
    }
    let name = res.resource_name.trim();
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(StoreError::Parse(format!(
            "Invalid Terraform resource name: {}",
            res.resource_name
        )));
    }
    Ok(())
}

fn parse_hcl_resources(content: &str) -> Result<Vec<TerraformResourceInput>, StoreError> {
    let mut parsed = Vec::new();
    let mut rest = content;
    while let Some(idx) = rest.find("resource ") {
        let after = rest[idx + "resource ".len()..].trim_start();
        let Some(q1_start) = after.find('"') else {
            return Err(StoreError::Parse("Malformed HCL resource block".into()));
        };
        let after_q1 = &after[q1_start + 1..];
        let Some(q1_end) = after_q1.find('"') else {
            return Err(StoreError::Parse("Unterminated HCL resource type".into()));
        };
        let resource_type = after_q1[..q1_end].to_string();

        let after_type = after_q1[q1_end + 1..].trim_start();
        let Some(q2_start) = after_type.find('"') else {
            return Err(StoreError::Parse("Missing HCL resource name".into()));
        };
        let after_q2 = &after_type[q2_start + 1..];
        let Some(q2_end) = after_q2.find('"') else {
            return Err(StoreError::Parse("Unterminated HCL resource name".into()));
        };
        let resource_name = after_q2[..q2_end].to_string();

        let after_name = &after_q2[q2_end + 1..];
        let Some(brace_open) = after_name.find('{') else {
            return Err(StoreError::Parse(
                "Missing '{' in HCL resource block".into(),
            ));
        };
        let body_start = &after_name[brace_open + 1..];
        let Some(brace_close) = body_start.find('}') else {
            return Err(StoreError::Parse(
                "Missing '}' in HCL resource block".into(),
            ));
        };
        let body = &body_start[..brace_close];
        let mut attrs = Map::new();
        for line in body.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with("//") {
                continue;
            }
            if let Some((k, v)) = trimmed.split_once('=') {
                let key = k.trim().to_string();
                let val_raw = v.trim();
                let val =
                    if val_raw.starts_with('"') && val_raw.ends_with('"') && val_raw.len() >= 2 {
                        Value::String(val_raw[1..val_raw.len() - 1].to_string())
                    } else if val_raw == "true" {
                        Value::Bool(true)
                    } else if val_raw == "false" {
                        Value::Bool(false)
                    } else if let Ok(num) = val_raw.parse::<i64>() {
                        json!(num)
                    } else {
                        Value::String(val_raw.to_string())
                    };
                attrs.insert(key, val);
            }
        }

        let item = TerraformResourceInput {
            resource_type,
            resource_name,
            attributes: Value::Object(attrs),
        };
        validate_terraform_resource(&item)?;
        parsed.push(item);
        rest = &body_start[brace_close + 1..];
    }
    if parsed.is_empty() {
        return Err(StoreError::Parse(
            "No Terraform resource blocks found in HCL content".into(),
        ));
    }
    Ok(parsed)
}

pub fn parse_terraform_input(
    format: &str,
    content: &str,
    resources: Option<&[TerraformResourceInput]>,
) -> Result<Vec<TerraformResourceInput>, StoreError> {
    let trimmed = content.trim();
    if trimmed.contains("local-exec") || trimmed.contains("provisioner") {
        return Err(StoreError::Parse(
            "Unsafe provisioner/local-exec blocks are prohibited in control-plane Terraform".into(),
        ));
    }
    if let Some(items) = resources {
        if !items.is_empty() {
            for item in items {
                validate_terraform_resource(item)?;
            }
            return Ok(items.to_vec());
        }
    }
    if trimmed.is_empty() {
        return Err(StoreError::Parse(
            "Terraform content or resources list is required".into(),
        ));
    }
    match format {
        "hcl" => parse_hcl_resources(trimmed),
        "json" => {
            let val: Value = serde_json::from_str(trimmed)
                .map_err(|_| StoreError::Parse("Invalid JSON Terraform manifest".into()))?;
            let list_val = if let Some(arr) = val.as_array() {
                arr.clone()
            } else if let Some(arr) = val.get("resources").and_then(|v| v.as_array()) {
                arr.clone()
            } else {
                return Err(StoreError::Parse(
                    "JSON manifest must contain a 'resources' array".into(),
                ));
            };
            let mut out = Vec::with_capacity(list_val.len());
            for entry in list_val {
                let item: TerraformResourceInput = serde_json::from_value(entry)
                    .map_err(|e| StoreError::Parse(format!("Invalid resource entry: {e}")))?;
                validate_terraform_resource(&item)?;
                out.push(item);
            }
            if out.is_empty() {
                return Err(StoreError::Parse(
                    "No resources found in JSON manifest".into(),
                ));
            }
            Ok(out)
        }
        _ => Err(StoreError::Parse("format must be 'hcl' or 'json'".into())),
    }
}

impl ControlStore {
    pub fn record_drift_check(
        &mut self,
        report: &DriftCheckReport,
        now: &str,
    ) -> Result<(), StoreError> {
        let missing_json = serde_json::to_string(&report.missing_in_spec)
            .map_err(|e| StoreError::Parse(e.to_string()))?;
        let extra_json = serde_json::to_string(&report.extra_in_spec)
            .map_err(|e| StoreError::Parse(e.to_string()))?;
        self.conn.execute(
            "INSERT INTO contract_drift_checks (id, contract_version, zero_drift, checked_routes, documented_routes, missing_in_spec_json, extra_in_spec_json, spec_sha256, checked_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                report.id.to_string(),
                report.contract_version,
                if report.zero_drift { 1i64 } else { 0i64 },
                report.checked_routes as i64,
                report.documented_routes as i64,
                missing_json,
                extra_json,
                report.spec_sha256,
                now,
            ],
        )?;
        Ok(())
    }

    pub fn list_terraform_state(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<TerraformResourceRecord>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, address, resource_type, resource_name, attributes_json, state_serial, status, created_at, updated_at
             FROM terraform_resources
             WHERE tenant_id = ?1
             ORDER BY address ASC",
        )?;
        let rows = stmt.query_map([tenant_id.to_string()], |row| {
            let id_str: String = row.get(0)?;
            let tenant_str: String = row.get(1)?;
            let attrs_str: String = row.get(5)?;
            Ok((
                id_str,
                tenant_str,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                attrs_str,
                row.get::<_, i64>(6)?,
                row.get::<_, String>(7)?,
                row.get::<_, String>(8)?,
                row.get::<_, String>(9)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (
                id_s,
                tenant_s,
                address,
                resource_type,
                resource_name,
                attrs_s,
                state_serial,
                status,
                created_at,
                updated_at,
            ) = row?;
            out.push(TerraformResourceRecord {
                id: Uuid::parse_str(&id_s).map_err(|e| StoreError::Parse(e.to_string()))?,
                tenant_id: Uuid::parse_str(&tenant_s)
                    .map_err(|e| StoreError::Parse(e.to_string()))?,
                address,
                resource_type,
                resource_name,
                attributes: serde_json::from_str(&attrs_s).unwrap_or_else(|_| json!({})),
                state_serial,
                status,
                created_at,
                updated_at,
            });
        }
        Ok(out)
    }

    fn next_terraform_serial(&self, tenant_id: Uuid) -> Result<i64, StoreError> {
        let max_serial: Option<i64> = self
            .conn
            .query_row(
                "SELECT MAX(state_serial) FROM terraform_runs WHERE tenant_id = ?1",
                [tenant_id.to_string()],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        Ok(max_serial.unwrap_or(0) + 1)
    }

    pub fn plan_terraform(
        &mut self,
        tenant_id: Uuid,
        format: &str,
        content: &str,
        resources: Option<&[TerraformResourceInput]>,
        destroy: bool,
        now: &str,
    ) -> Result<TerraformPlanResult, StoreError> {
        let existing = self.list_terraform_state(tenant_id)?;
        let existing_map: BTreeMap<String, TerraformResourceRecord> = existing
            .into_iter()
            .map(|r| (r.address.clone(), r))
            .collect();

        let mut to_add = 0usize;
        let mut to_change = 0usize;
        let mut to_destroy = 0usize;
        let mut no_change = 0usize;
        let mut changes = Vec::new();

        if destroy {
            for (addr, rec) in &existing_map {
                to_destroy += 1;
                changes.push(TerraformPlannedChange {
                    address: addr.clone(),
                    resource_type: rec.resource_type.clone(),
                    action: "destroy".to_string(),
                });
            }
        } else {
            let desired = parse_terraform_input(format, content, resources)?;
            let mut desired_addrs = BTreeSet::new();
            for item in desired {
                let addr = format!("{}.{}", item.resource_type, item.resource_name.trim());
                desired_addrs.insert(addr.clone());
                match existing_map.get(&addr) {
                    None => {
                        to_add += 1;
                        changes.push(TerraformPlannedChange {
                            address: addr,
                            resource_type: item.resource_type,
                            action: "create".to_string(),
                        });
                    }
                    Some(prev) => {
                        if prev.attributes != item.attributes {
                            to_change += 1;
                            changes.push(TerraformPlannedChange {
                                address: addr,
                                resource_type: item.resource_type,
                                action: "update".to_string(),
                            });
                        } else {
                            no_change += 1;
                            changes.push(TerraformPlannedChange {
                                address: addr,
                                resource_type: item.resource_type,
                                action: "no-op".to_string(),
                            });
                        }
                    }
                }
            }
        }

        let summary = format!(
            "Plan: {} to add, {} to change, {} to destroy ({} unchanged).",
            to_add, to_change, to_destroy, no_change
        );
        let serial = self.next_terraform_serial(tenant_id)?;
        let plan_id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO terraform_runs (id, tenant_id, action, summary, to_add, to_change, to_destroy, state_serial, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                plan_id.to_string(),
                tenant_id.to_string(),
                "plan",
                summary,
                to_add as i64,
                to_change as i64,
                to_destroy as i64,
                serial,
                now,
            ],
        )?;

        Ok(TerraformPlanResult {
            plan_id,
            valid: true,
            format: format.to_string(),
            to_add,
            to_change,
            to_destroy,
            no_change,
            summary,
            changes,
            diagnostics: Vec::new(),
        })
    }

    pub fn apply_terraform(
        &mut self,
        tenant_id: Uuid,
        format: &str,
        content: &str,
        resources: Option<&[TerraformResourceInput]>,
        now: &str,
    ) -> Result<TerraformApplyResult, StoreError> {
        let desired = parse_terraform_input(format, content, resources)?;
        let serial = self.next_terraform_serial(tenant_id)?;
        let existing = self.list_terraform_state(tenant_id)?;
        let existing_map: BTreeMap<String, TerraformResourceRecord> = existing
            .into_iter()
            .map(|r| (r.address.clone(), r))
            .collect();

        let mut created = 0usize;
        let mut updated = 0usize;

        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        for item in &desired {
            let name = item.resource_name.trim();
            let addr = format!("{}.{}", item.resource_type, name);
            let attrs_json = serde_json::to_string(&item.attributes)
                .map_err(|e| StoreError::Parse(e.to_string()))?;
            if let Some(prev) = existing_map.get(&addr) {
                if prev.attributes != item.attributes {
                    updated += 1;
                }
                tx.execute(
                    "UPDATE terraform_resources
                     SET attributes_json = ?1, state_serial = ?2, status = 'active', updated_at = ?3
                     WHERE tenant_id = ?4 AND address = ?5",
                    params![attrs_json, serial, now, tenant_id.to_string(), addr],
                )?;
            } else {
                created += 1;
                tx.execute(
                    "INSERT INTO terraform_resources (id, tenant_id, address, resource_type, resource_name, attributes_json, state_serial, status, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'active', ?8, ?8)",
                    params![
                        Uuid::new_v4().to_string(),
                        tenant_id.to_string(),
                        addr,
                        item.resource_type,
                        name,
                        attrs_json,
                        serial,
                        now,
                    ],
                )?;
            }
        }
        let summary = format!(
            "Apply complete! Resources: {} added, {} changed, 0 destroyed.",
            created, updated
        );
        tx.execute(
            "INSERT INTO terraform_runs (id, tenant_id, action, summary, to_add, to_change, to_destroy, state_serial, created_at)
             VALUES (?1, ?2, 'apply', ?3, ?4, ?5, 0, ?6, ?7)",
            params![
                Uuid::new_v4().to_string(),
                tenant_id.to_string(),
                summary,
                created as i64,
                updated as i64,
                serial,
                now,
            ],
        )?;
        tx.commit()?;

        let resources = self.list_terraform_state(tenant_id)?;
        Ok(TerraformApplyResult {
            status: "applied".to_string(),
            applied_count: created + updated,
            created,
            updated,
            state_serial: serial,
            resources,
        })
    }

    pub fn destroy_terraform(
        &mut self,
        tenant_id: Uuid,
        addresses: Option<&[String]>,
        destroy_all: bool,
        now: &str,
    ) -> Result<TerraformDestroyResult, StoreError> {
        let existing = self.list_terraform_state(tenant_id)?;
        let targets: Vec<String> = match addresses {
            Some(list) if !list.is_empty() && !destroy_all => existing
                .iter()
                .filter(|r| list.contains(&r.address))
                .map(|r| r.address.clone())
                .collect(),
            _ => existing.iter().map(|r| r.address.clone()).collect(),
        };

        let serial = self.next_terraform_serial(tenant_id)?;
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        for addr in &targets {
            tx.execute(
                "DELETE FROM terraform_resources WHERE tenant_id = ?1 AND address = ?2",
                params![tenant_id.to_string(), addr],
            )?;
        }
        let summary = format!("Destroy complete! Resources: {} destroyed.", targets.len());
        tx.execute(
            "INSERT INTO terraform_runs (id, tenant_id, action, summary, to_add, to_change, to_destroy, state_serial, created_at)
             VALUES (?1, ?2, 'destroy', ?3, 0, 0, ?4, ?5, ?6)",
            params![
                Uuid::new_v4().to_string(),
                tenant_id.to_string(),
                summary,
                targets.len() as i64,
                serial,
                now,
            ],
        )?;
        tx.commit()?;

        Ok(TerraformDestroyResult {
            status: "destroyed".to_string(),
            destroyed_count: targets.len(),
            destroyed_addresses: targets,
            state_serial: serial,
        })
    }
}

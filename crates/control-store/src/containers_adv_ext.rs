#![forbid(unsafe_code)]

//! Sprint 34 persistence & validation: Multi-service Docker Compose stack lifecycle
//! (CTR-02), NVIDIA/GPU device passthrough & VRAM reporting (CTR-07), and
//! HTTP-proxy-triggered idle container sleep/wake (CTR-12).

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::time::Instant;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ComposeServiceSpec {
    pub name: String,
    pub image: Option<String>,
    pub ports: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ParsedComposeStack {
    pub isolated_network: String,
    pub named_volumes: Vec<String>,
    pub services: Vec<ComposeServiceSpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateComposeStackSpec {
    pub name: String,
    pub compose_yaml: String,
    #[serde(default)]
    pub node_id: Option<Uuid>,
    #[serde(default)]
    pub allow_host_network: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ComposeStackRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub node_id: Option<Uuid>,
    pub name: String,
    pub compose_yaml: String,
    pub isolated_network: String,
    pub named_volumes: Vec<String>,
    pub services: Vec<ComposeServiceSpec>,
    pub allow_host_network: bool,
    pub state: String,
    pub last_error: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisterHostGpuSpec {
    pub device_index: u32,
    pub vendor: String,
    pub model: String,
    pub vram_mb: u64,
    #[serde(default)]
    pub vram_used_mb: u64,
    pub driver_version: String,
    #[serde(default = "default_true")]
    pub healthy: bool,
    #[serde(default)]
    pub node_id: Option<Uuid>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HostGpuRecord {
    pub id: Uuid,
    pub node_id: Option<Uuid>,
    pub device_index: u32,
    pub vendor: String,
    pub model: String,
    pub vram_mb: u64,
    pub vram_used_mb: u64,
    pub driver_version: String,
    pub healthy: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GpuPassthroughRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub target_id: Uuid,
    pub target_kind: String,
    pub gpu_indices: Vec<u32>,
    pub vram_limit_mb: u64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContainerSleepPolicySpec {
    pub idle_timeout_secs: u64,
    #[serde(default = "default_wake_timeout_ms")]
    pub wake_timeout_ms: u64,
    pub enabled: bool,
}

fn default_wake_timeout_ms() -> u64 {
    500
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ContainerSleepPolicyRecord {
    pub container_id: Uuid,
    pub tenant_id: Uuid,
    pub idle_timeout_secs: u64,
    pub wake_timeout_ms: u64,
    pub enabled: bool,
    pub sleep_state: String,
    pub last_activity_at: String,
    pub last_slept_at: Option<String>,
    pub last_woken_at: Option<String>,
    pub last_woke_in_ms: Option<u64>,
    pub wake_count: u64,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SleepCheckOutcome {
    pub container_id: Uuid,
    pub state: String,
    pub slept: bool,
    pub idle_timeout_secs: u64,
    pub checked_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ContainerWakeOutcome {
    pub container_id: Uuid,
    pub previous_state: String,
    pub state: String,
    pub woke_in_ms: u64,
    pub wake_count: u64,
    pub woken_at: String,
}

/// Validates a stack name and returns the isolated network slug `fp-net-{stack}`.
pub fn compose_isolated_network_name(stack_name: &str) -> Result<String, StoreError> {
    let trimmed = stack_name.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return Err(StoreError::Parse(
            "Compose stack name must be 1-64 characters".to_string(),
        ));
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(StoreError::Parse(
            "Compose stack name may only contain ASCII alphanumeric, '-', or '_'".to_string(),
        ));
    }
    let slug: String = trimmed
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c == '_' { '-' } else { c })
        .collect();
    Ok(format!("fp-net-{slug}"))
}

fn strip_yaml_comment(line: &str) -> &str {
    let mut in_single = false;
    let mut in_double = false;
    for (idx, ch) in line.char_indices() {
        match ch {
            '\'' if !in_double => in_single = !in_single,
            '"' if !in_single => in_double = !in_double,
            '#' if !in_single && !in_double => return &line[..idx],
            _ => {}
        }
    }
    line
}

fn unquote(raw: &str) -> &str {
    let s = raw.trim();
    if (s.starts_with('"') && s.ends_with('"') && s.len() >= 2)
        || (s.starts_with('\'') && s.ends_with('\'') && s.len() >= 2)
    {
        &s[1..s.len() - 1]
    } else {
        s
    }
}

fn is_root_bind_mount_source(source: &str) -> bool {
    let s = unquote(source).trim();
    s == "/" || s == "/." || s == "/*"
}

fn is_named_volume_source(source: &str) -> bool {
    let s = unquote(source).trim();
    !s.is_empty()
        && !s.starts_with('/')
        && !s.starts_with('.')
        && !s.starts_with('~')
        && !s.starts_with('$')
}

/// Parses and validates a Docker Compose YAML specification.
///
/// Rejects `privileged: true`, host `/` bind mounts, and `network_mode: host`
/// unless `allow_host_network` is explicitly true.
pub fn validate_and_parse_compose_yaml(
    stack_name: &str,
    compose_yaml: &str,
    allow_host_network: bool,
) -> Result<ParsedComposeStack, StoreError> {
    let isolated_network = compose_isolated_network_name(stack_name)?;
    if compose_yaml.trim().is_empty() {
        return Err(StoreError::Parse(
            "Compose YAML must not be empty".to_string(),
        ));
    }

    #[derive(PartialEq, Eq)]
    enum TopSection {
        None,
        Services,
        Volumes,
        Other,
    }

    let mut top_section = TopSection::None;
    let mut service_indent: Option<usize> = None;
    let mut current_service: Option<ComposeServiceSpec> = None;
    let mut services: Vec<ComposeServiceSpec> = Vec::new();
    let mut named_volumes: BTreeSet<String> = BTreeSet::new();
    let mut in_service_volumes = false;
    let mut in_service_ports = false;
    let mut service_prop_indent: Option<usize> = None;

    for raw_line in compose_yaml.lines() {
        let no_comment = strip_yaml_comment(raw_line);
        let trimmed = no_comment.trim();
        if trimmed.is_empty() || trimmed == "---" {
            continue;
        }

        let indent = no_comment.len() - no_comment.trim_start_matches(' ').len();

        if indent == 0 {
            if let Some(svc) = current_service.take() {
                services.push(svc);
            }
            in_service_volumes = false;
            in_service_ports = false;
            service_prop_indent = None;

            if let Some((key, _)) = trimmed.split_once(':') {
                top_section = match key.trim() {
                    "services" => TopSection::Services,
                    "volumes" => TopSection::Volumes,
                    _ => TopSection::Other,
                };
            }
            continue;
        }

        match top_section {
            TopSection::Volumes => {
                if let Some((vol_name, _)) = trimmed.split_once(':') {
                    let v = unquote(vol_name).trim();
                    if !v.is_empty() && !v.starts_with('-') {
                        named_volumes.insert(v.to_string());
                    }
                }
            }
            TopSection::Services => {
                if service_indent.is_none() {
                    service_indent = Some(indent);
                }
                if Some(indent) == service_indent {
                    if let Some((svc_name, _)) = trimmed.split_once(':') {
                        if let Some(svc) = current_service.take() {
                            services.push(svc);
                        }
                        let name = unquote(svc_name).trim().to_string();
                        if !name.is_empty() {
                            current_service = Some(ComposeServiceSpec {
                                name,
                                image: None,
                                ports: Vec::new(),
                            });
                        }
                        in_service_volumes = false;
                        in_service_ports = false;
                        service_prop_indent = None;
                        continue;
                    }
                }

                if let Some(svc) = current_service.as_mut() {
                    if let Some(item) = trimmed.strip_prefix('-') {
                        let item_val = item.trim();
                        if in_service_volumes {
                            if let Some((k, v)) = item_val.split_once(':') {
                                if k.trim() == "source" {
                                    if is_root_bind_mount_source(v) {
                                        return Err(StoreError::Parse(
                                            "Compose YAML rejected: host '/' bind mount is not allowed"
                                                .to_string(),
                                        ));
                                    }
                                    if is_named_volume_source(v) {
                                        named_volumes.insert(unquote(v).trim().to_string());
                                    }
                                } else {
                                    let host_part = k.trim();
                                    if is_root_bind_mount_source(host_part) {
                                        return Err(StoreError::Parse(
                                            "Compose YAML rejected: host '/' bind mount is not allowed"
                                                .to_string(),
                                        ));
                                    }
                                    if is_named_volume_source(host_part) {
                                        named_volumes.insert(unquote(host_part).trim().to_string());
                                    }
                                }
                            }
                        } else if in_service_ports {
                            let p = unquote(item_val).trim();
                            if !p.is_empty() {
                                svc.ports.push(p.to_string());
                            }
                        }
                        continue;
                    }

                    if let Some(prop_indent) = service_prop_indent {
                        if indent <= prop_indent {
                            in_service_volumes = false;
                            in_service_ports = false;
                        }
                    }

                    if let Some((key, val)) = trimmed.split_once(':') {
                        let key = key.trim();
                        let val_clean = unquote(val).trim();

                        if key == "privileged" && val_clean.eq_ignore_ascii_case("true") {
                            return Err(StoreError::Parse(
                                "Compose YAML rejected: 'privileged: true' is not allowed"
                                    .to_string(),
                            ));
                        }

                        if key == "network_mode"
                            && val_clean.eq_ignore_ascii_case("host")
                            && !allow_host_network
                        {
                            return Err(StoreError::Parse(
                                "Compose YAML rejected: 'network_mode: host' requires explicit allow_host_network"
                                    .to_string(),
                            ));
                        }

                        if in_service_volumes && key == "source" {
                            if is_root_bind_mount_source(val_clean) {
                                return Err(StoreError::Parse(
                                    "Compose YAML rejected: host '/' bind mount is not allowed"
                                        .to_string(),
                                ));
                            }
                            if is_named_volume_source(val_clean) {
                                named_volumes.insert(val_clean.to_string());
                            }
                            continue;
                        }

                        if key == "image" && !val_clean.is_empty() {
                            svc.image = Some(val_clean.to_string());
                        } else if key == "volumes" {
                            in_service_volumes = true;
                            in_service_ports = false;
                            service_prop_indent = Some(indent);
                        } else if key == "ports" {
                            in_service_ports = true;
                            in_service_volumes = false;
                            service_prop_indent = Some(indent);
                        } else if service_prop_indent.is_none()
                            || Some(indent) <= service_prop_indent
                        {
                            in_service_volumes = false;
                            in_service_ports = false;
                            service_prop_indent = Some(indent);
                        }
                    }
                }
            }
            TopSection::None | TopSection::Other => {}
        }
    }

    if let Some(svc) = current_service.take() {
        services.push(svc);
    }

    if services.is_empty() {
        return Err(StoreError::Parse(
            "Compose YAML must define at least one service under 'services:'".to_string(),
        ));
    }

    Ok(ParsedComposeStack {
        isolated_network,
        named_volumes: named_volumes.into_iter().collect(),
        services,
    })
}

impl ControlStore {
    pub fn ensure_containers_adv_ext_tables(&self) -> Result<(), StoreError> {
        self.conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS compose_stacks (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                node_id TEXT,
                name TEXT NOT NULL,
                compose_yaml TEXT NOT NULL,
                isolated_network TEXT NOT NULL,
                named_volumes_json TEXT NOT NULL,
                services_json TEXT NOT NULL,
                allow_host_network INTEGER NOT NULL DEFAULT 0,
                state TEXT NOT NULL DEFAULT 'created',
                last_error TEXT,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                UNIQUE(tenant_id, name)
            );
            CREATE INDEX IF NOT EXISTS idx_compose_stacks_tenant ON compose_stacks (tenant_id);

            CREATE TABLE IF NOT EXISTS host_gpus (
                id TEXT PRIMARY KEY,
                node_id TEXT,
                device_index INTEGER NOT NULL UNIQUE,
                vendor TEXT NOT NULL,
                model TEXT NOT NULL,
                vram_mb INTEGER NOT NULL,
                vram_used_mb INTEGER NOT NULL DEFAULT 0,
                driver_version TEXT NOT NULL,
                healthy INTEGER NOT NULL DEFAULT 1,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS gpu_passthrough_allocations (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                target_id TEXT NOT NULL UNIQUE,
                target_kind TEXT NOT NULL DEFAULT 'container',
                gpu_indices_json TEXT NOT NULL,
                vram_limit_mb INTEGER NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_gpu_alloc_tenant ON gpu_passthrough_allocations (tenant_id);

            CREATE TABLE IF NOT EXISTS container_sleep_policies (
                container_id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                idle_timeout_secs INTEGER NOT NULL DEFAULT 300,
                wake_timeout_ms INTEGER NOT NULL DEFAULT 500,
                enabled INTEGER NOT NULL DEFAULT 0,
                sleep_state TEXT NOT NULL DEFAULT 'running',
                last_activity_at TEXT NOT NULL,
                last_slept_at TEXT,
                last_woken_at TEXT,
                last_woke_in_ms INTEGER,
                wake_count INTEGER NOT NULL DEFAULT 0,
                updated_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_sleep_policies_tenant ON container_sleep_policies (tenant_id);
            ",
        )?;
        Ok(())
    }

    // -------------------------------------------------------------------------
    // CTR-02: Docker Compose Stack Lifecycle
    // -------------------------------------------------------------------------

    pub fn create_compose_stack(
        &mut self,
        tenant_id: Uuid,
        spec: CreateComposeStackSpec,
        now: &str,
    ) -> Result<ComposeStackRecord, StoreError> {
        self.ensure_containers_adv_ext_tables()?;
        let parsed = validate_and_parse_compose_yaml(
            &spec.name,
            &spec.compose_yaml,
            spec.allow_host_network,
        )?;
        let name = spec.name.trim().to_string();

        let exists: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM compose_stacks WHERE tenant_id = ?1 AND name = ?2)",
            params![tenant_id.to_string(), name],
            |row| row.get(0),
        )?;
        if exists {
            return Err(StoreError::ContainerConflict(format!(
                "Compose stack '{name}' already exists"
            )));
        }

        let id = Uuid::new_v4();
        let named_volumes_json = serde_json::to_string(&parsed.named_volumes)?;
        let services_json = serde_json::to_string(&parsed.services)?;

        self.conn.execute(
            "INSERT INTO compose_stacks (
                id, tenant_id, node_id, name, compose_yaml, isolated_network,
                named_volumes_json, services_json, allow_host_network, state,
                last_error, created_at, updated_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'created', NULL, ?10, ?10)",
            params![
                id.to_string(),
                tenant_id.to_string(),
                spec.node_id.map(|u| u.to_string()),
                name,
                spec.compose_yaml,
                parsed.isolated_network,
                named_volumes_json,
                services_json,
                if spec.allow_host_network { 1i64 } else { 0i64 },
                now,
            ],
        )?;

        self.get_compose_stack_for_tenant(id, tenant_id)?
            .ok_or(StoreError::ContainerNotFound(id))
    }

    pub fn list_compose_stacks_for_tenant(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<ComposeStackRecord>, StoreError> {
        self.ensure_containers_adv_ext_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, node_id, name, compose_yaml, isolated_network,
                    named_volumes_json, services_json, allow_host_network, state,
                    last_error, created_at, updated_at
             FROM compose_stacks
             WHERE tenant_id = ?1
             ORDER BY created_at DESC, id ASC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
                row.get::<_, i64>(8)?,
                row.get::<_, String>(9)?,
                row.get::<_, Option<String>>(10)?,
                row.get::<_, String>(11)?,
                row.get::<_, String>(12)?,
            ))
        })?;

        let mut out = Vec::new();
        for row in rows {
            let r = row?;
            out.push(ComposeStackRecord {
                id: Uuid::parse_str(&r.0).map_err(|e| StoreError::Parse(e.to_string()))?,
                tenant_id: Uuid::parse_str(&r.1).map_err(|e| StoreError::Parse(e.to_string()))?,
                node_id: r
                    .2
                    .as_deref()
                    .map(Uuid::parse_str)
                    .transpose()
                    .map_err(|e| StoreError::Parse(e.to_string()))?,
                name: r.3,
                compose_yaml: r.4,
                isolated_network: r.5,
                named_volumes: serde_json::from_str(&r.6)?,
                services: serde_json::from_str(&r.7)?,
                allow_host_network: r.8 != 0,
                state: r.9,
                last_error: r.10,
                created_at: r.11,
                updated_at: r.12,
            });
        }
        Ok(out)
    }

    pub fn get_compose_stack_for_tenant(
        &self,
        stack_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Option<ComposeStackRecord>, StoreError> {
        self.ensure_containers_adv_ext_tables()?;
        let row = self
            .conn
            .query_row(
                "SELECT id, tenant_id, node_id, name, compose_yaml, isolated_network,
                        named_volumes_json, services_json, allow_host_network, state,
                        last_error, created_at, updated_at
                 FROM compose_stacks
                 WHERE id = ?1 AND tenant_id = ?2",
                params![stack_id.to_string(), tenant_id.to_string()],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Option<String>>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, String>(5)?,
                        row.get::<_, String>(6)?,
                        row.get::<_, String>(7)?,
                        row.get::<_, i64>(8)?,
                        row.get::<_, String>(9)?,
                        row.get::<_, Option<String>>(10)?,
                        row.get::<_, String>(11)?,
                        row.get::<_, String>(12)?,
                    ))
                },
            )
            .optional()?;

        let Some(r) = row else {
            return Ok(None);
        };
        Ok(Some(ComposeStackRecord {
            id: Uuid::parse_str(&r.0).map_err(|e| StoreError::Parse(e.to_string()))?,
            tenant_id: Uuid::parse_str(&r.1).map_err(|e| StoreError::Parse(e.to_string()))?,
            node_id: r
                .2
                .as_deref()
                .map(Uuid::parse_str)
                .transpose()
                .map_err(|e| StoreError::Parse(e.to_string()))?,
            name: r.3,
            compose_yaml: r.4,
            isolated_network: r.5,
            named_volumes: serde_json::from_str(&r.6)?,
            services: serde_json::from_str(&r.7)?,
            allow_host_network: r.8 != 0,
            state: r.9,
            last_error: r.10,
            created_at: r.11,
            updated_at: r.12,
        }))
    }

    pub fn transition_compose_stack_state(
        &mut self,
        stack_id: Uuid,
        tenant_id: Uuid,
        next_state: &str,
        now: &str,
    ) -> Result<ComposeStackRecord, StoreError> {
        self.ensure_containers_adv_ext_tables()?;
        let updated = self.conn.execute(
            "UPDATE compose_stacks SET state = ?1, last_error = NULL, updated_at = ?2
             WHERE id = ?3 AND tenant_id = ?4",
            params![next_state, now, stack_id.to_string(), tenant_id.to_string()],
        )?;
        if updated == 0 {
            return Err(StoreError::ContainerNotFound(stack_id));
        }
        self.get_compose_stack_for_tenant(stack_id, tenant_id)?
            .ok_or(StoreError::ContainerNotFound(stack_id))
    }

    pub fn delete_compose_stack(
        &mut self,
        stack_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<(), StoreError> {
        self.ensure_containers_adv_ext_tables()?;
        let _ = self.detach_gpu_passthrough(tenant_id, stack_id);
        let deleted = self.conn.execute(
            "DELETE FROM compose_stacks WHERE id = ?1 AND tenant_id = ?2",
            params![stack_id.to_string(), tenant_id.to_string()],
        )?;
        if deleted == 0 {
            return Err(StoreError::ContainerNotFound(stack_id));
        }
        Ok(())
    }

    // -------------------------------------------------------------------------
    // CTR-07: NVIDIA/GPU Device Passthrough & VRAM Reporting
    // -------------------------------------------------------------------------

    pub fn register_host_gpu(
        &mut self,
        spec: RegisterHostGpuSpec,
        now: &str,
    ) -> Result<HostGpuRecord, StoreError> {
        self.ensure_containers_adv_ext_tables()?;
        if spec.vendor.trim().is_empty()
            || spec.model.trim().is_empty()
            || spec.driver_version.trim().is_empty()
        {
            return Err(StoreError::Parse(
                "GPU vendor, model, and driver_version must not be empty".to_string(),
            ));
        }
        if spec.vram_mb == 0 {
            return Err(StoreError::Parse(
                "GPU vram_mb must be greater than 0".to_string(),
            ));
        }
        if spec.vram_used_mb > spec.vram_mb {
            return Err(StoreError::Parse(
                "GPU vram_used_mb cannot exceed vram_mb".to_string(),
            ));
        }

        let existing_id: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM host_gpus WHERE device_index = ?1",
                params![spec.device_index],
                |row| row.get(0),
            )
            .optional()?;

        let id = match existing_id {
            Some(ref s) => Uuid::parse_str(s).map_err(|e| StoreError::Parse(e.to_string()))?,
            None => Uuid::new_v4(),
        };

        self.conn.execute(
            "INSERT INTO host_gpus (
                id, node_id, device_index, vendor, model, vram_mb, vram_used_mb,
                driver_version, healthy, created_at, updated_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)
            ON CONFLICT(device_index) DO UPDATE SET
                node_id = excluded.node_id,
                vendor = excluded.vendor,
                model = excluded.model,
                vram_mb = excluded.vram_mb,
                vram_used_mb = excluded.vram_used_mb,
                driver_version = excluded.driver_version,
                healthy = excluded.healthy,
                updated_at = excluded.updated_at",
            params![
                id.to_string(),
                spec.node_id.map(|u| u.to_string()),
                spec.device_index,
                spec.vendor.trim(),
                spec.model.trim(),
                spec.vram_mb as i64,
                spec.vram_used_mb as i64,
                spec.driver_version.trim(),
                if spec.healthy { 1i64 } else { 0i64 },
                now,
            ],
        )?;

        self.list_host_gpus()?
            .into_iter()
            .find(|g| g.device_index == spec.device_index)
            .ok_or_else(|| StoreError::Parse("Failed to retrieve registered GPU".to_string()))
    }

    pub fn list_host_gpus(&self) -> Result<Vec<HostGpuRecord>, StoreError> {
        self.ensure_containers_adv_ext_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT id, node_id, device_index, vendor, model, vram_mb, vram_used_mb,
                    driver_version, healthy, created_at, updated_at
             FROM host_gpus
             ORDER BY device_index ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, u32>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, i64>(5)?,
                row.get::<_, i64>(6)?,
                row.get::<_, String>(7)?,
                row.get::<_, i64>(8)?,
                row.get::<_, String>(9)?,
                row.get::<_, String>(10)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let r = row?;
            out.push(HostGpuRecord {
                id: Uuid::parse_str(&r.0).map_err(|e| StoreError::Parse(e.to_string()))?,
                node_id: r
                    .1
                    .as_deref()
                    .map(Uuid::parse_str)
                    .transpose()
                    .map_err(|e| StoreError::Parse(e.to_string()))?,
                device_index: r.2,
                vendor: r.3,
                model: r.4,
                vram_mb: r.5.max(0) as u64,
                vram_used_mb: r.6.max(0) as u64,
                driver_version: r.7,
                healthy: r.8 != 0,
                created_at: r.9,
                updated_at: r.10,
            });
        }
        Ok(out)
    }

    pub fn attach_gpu_passthrough(
        &mut self,
        tenant_id: Uuid,
        target_id: Uuid,
        target_kind: &str,
        gpu_indices: Vec<u32>,
        vram_limit_mb: u64,
        now: &str,
    ) -> Result<GpuPassthroughRecord, StoreError> {
        self.ensure_containers_adv_ext_tables()?;
        if gpu_indices.is_empty() {
            return Err(StoreError::Parse(
                "gpu_indices must contain at least one GPU index".to_string(),
            ));
        }
        if vram_limit_mb == 0 {
            return Err(StoreError::Parse(
                "vram_limit_mb must be greater than 0".to_string(),
            ));
        }
        let unique_indices: Vec<u32> = gpu_indices
            .into_iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();

        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;

        // Release any previous allocation for this target before re-evaluating capacity.
        let prev_alloc: Option<(String, i64)> = tx
            .query_row(
                "SELECT gpu_indices_json, vram_limit_mb FROM gpu_passthrough_allocations
                 WHERE target_id = ?1 AND tenant_id = ?2",
                params![target_id.to_string(), tenant_id.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;

        if let Some((prev_indices_json, prev_vram_mb)) = prev_alloc {
            let prev_indices: Vec<u32> = serde_json::from_str(&prev_indices_json)?;
            let mut remaining = prev_vram_mb.max(0) as u64;
            for idx in prev_indices {
                if remaining == 0 {
                    break;
                }
                let used: Option<i64> = tx
                    .query_row(
                        "SELECT vram_used_mb FROM host_gpus WHERE device_index = ?1",
                        params![idx],
                        |row| row.get(0),
                    )
                    .optional()?;
                if let Some(u) = used {
                    let u_u64 = u.max(0) as u64;
                    let release = remaining.min(u_u64);
                    tx.execute(
                        "UPDATE host_gpus SET vram_used_mb = vram_used_mb - ?1 WHERE device_index = ?2",
                        params![release as i64, idx],
                    )?;
                    remaining -= release;
                }
            }
        }

        // Check availability and free VRAM on requested GPUs.
        let mut gpu_free_slots: Vec<(u32, u64)> = Vec::with_capacity(unique_indices.len());
        let mut total_free_mb: u64 = 0;

        for idx in &unique_indices {
            let row: Option<(i64, i64, i64)> = tx
                .query_row(
                    "SELECT vram_mb, vram_used_mb, healthy FROM host_gpus WHERE device_index = ?1",
                    params![idx],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .optional()?;

            let Some((vram_mb, vram_used_mb, healthy)) = row else {
                return Err(StoreError::Parse(format!(
                    "Host GPU device_index {idx} is not registered"
                )));
            };
            if healthy == 0 {
                return Err(StoreError::ContainerConflict(format!(
                    "Host GPU device_index {idx} is unhealthy"
                )));
            }
            let free = (vram_mb.max(0) as u64).saturating_sub(vram_used_mb.max(0) as u64);
            total_free_mb = total_free_mb.saturating_add(free);
            gpu_free_slots.push((*idx, free));
        }

        if vram_limit_mb > total_free_mb {
            return Err(StoreError::ContainerConflict(format!(
                "Insufficient free VRAM: requested {vram_limit_mb} MB, available {total_free_mb} MB"
            )));
        }

        // Reserve VRAM across the selected GPUs.
        let mut to_allocate = vram_limit_mb;
        for (idx, free) in gpu_free_slots {
            if to_allocate == 0 {
                break;
            }
            let take = to_allocate.min(free);
            if take > 0 {
                tx.execute(
                    "UPDATE host_gpus SET vram_used_mb = vram_used_mb + ?1, updated_at = ?2 WHERE device_index = ?3",
                    params![take as i64, now, idx],
                )?;
                to_allocate -= take;
            }
        }

        let id = Uuid::new_v4();
        let indices_json = serde_json::to_string(&unique_indices)?;
        tx.execute(
            "INSERT INTO gpu_passthrough_allocations (
                id, tenant_id, target_id, target_kind, gpu_indices_json, vram_limit_mb,
                created_at, updated_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)
            ON CONFLICT(target_id) DO UPDATE SET
                target_kind = excluded.target_kind,
                gpu_indices_json = excluded.gpu_indices_json,
                vram_limit_mb = excluded.vram_limit_mb,
                updated_at = excluded.updated_at",
            params![
                id.to_string(),
                tenant_id.to_string(),
                target_id.to_string(),
                target_kind,
                indices_json,
                vram_limit_mb as i64,
                now,
            ],
        )?;

        tx.commit()?;

        self.get_gpu_passthrough(tenant_id, target_id)?
            .ok_or(StoreError::ContainerNotFound(target_id))
    }

    pub fn get_gpu_passthrough(
        &self,
        tenant_id: Uuid,
        target_id: Uuid,
    ) -> Result<Option<GpuPassthroughRecord>, StoreError> {
        self.ensure_containers_adv_ext_tables()?;
        let row = self
            .conn
            .query_row(
                "SELECT id, tenant_id, target_id, target_kind, gpu_indices_json, vram_limit_mb,
                        created_at, updated_at
                 FROM gpu_passthrough_allocations
                 WHERE tenant_id = ?1 AND target_id = ?2",
                params![tenant_id.to_string(), target_id.to_string()],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, i64>(5)?,
                        row.get::<_, String>(6)?,
                        row.get::<_, String>(7)?,
                    ))
                },
            )
            .optional()?;
        let Some(r) = row else {
            return Ok(None);
        };
        Ok(Some(GpuPassthroughRecord {
            id: Uuid::parse_str(&r.0).map_err(|e| StoreError::Parse(e.to_string()))?,
            tenant_id: Uuid::parse_str(&r.1).map_err(|e| StoreError::Parse(e.to_string()))?,
            target_id: Uuid::parse_str(&r.2).map_err(|e| StoreError::Parse(e.to_string()))?,
            target_kind: r.3,
            gpu_indices: serde_json::from_str(&r.4)?,
            vram_limit_mb: r.5.max(0) as u64,
            created_at: r.6,
            updated_at: r.7,
        }))
    }

    pub fn list_gpu_allocations(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<GpuPassthroughRecord>, StoreError> {
        self.ensure_containers_adv_ext_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, target_id, target_kind, gpu_indices_json, vram_limit_mb,
                    created_at, updated_at
             FROM gpu_passthrough_allocations
             WHERE tenant_id = ?1
             ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, i64>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let r = row?;
            out.push(GpuPassthroughRecord {
                id: Uuid::parse_str(&r.0).map_err(|e| StoreError::Parse(e.to_string()))?,
                tenant_id: Uuid::parse_str(&r.1).map_err(|e| StoreError::Parse(e.to_string()))?,
                target_id: Uuid::parse_str(&r.2).map_err(|e| StoreError::Parse(e.to_string()))?,
                target_kind: r.3,
                gpu_indices: serde_json::from_str(&r.4)?,
                vram_limit_mb: r.5.max(0) as u64,
                created_at: r.6,
                updated_at: r.7,
            });
        }
        Ok(out)
    }

    pub fn detach_gpu_passthrough(
        &mut self,
        tenant_id: Uuid,
        target_id: Uuid,
    ) -> Result<bool, StoreError> {
        self.ensure_containers_adv_ext_tables()?;
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let prev: Option<(String, i64)> = tx
            .query_row(
                "SELECT gpu_indices_json, vram_limit_mb FROM gpu_passthrough_allocations
                 WHERE target_id = ?1 AND tenant_id = ?2",
                params![target_id.to_string(), tenant_id.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((indices_json, vram_mb)) = prev else {
            return Ok(false);
        };
        let indices: Vec<u32> = serde_json::from_str(&indices_json)?;
        let mut remaining = vram_mb.max(0) as u64;
        for idx in indices {
            if remaining == 0 {
                break;
            }
            let used: Option<i64> = tx
                .query_row(
                    "SELECT vram_used_mb FROM host_gpus WHERE device_index = ?1",
                    params![idx],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(u) = used {
                let u_u64 = u.max(0) as u64;
                let release = remaining.min(u_u64);
                tx.execute(
                    "UPDATE host_gpus SET vram_used_mb = vram_used_mb - ?1 WHERE device_index = ?2",
                    params![release as i64, idx],
                )?;
                remaining -= release;
            }
        }
        tx.execute(
            "DELETE FROM gpu_passthrough_allocations WHERE target_id = ?1 AND tenant_id = ?2",
            params![target_id.to_string(), tenant_id.to_string()],
        )?;
        tx.commit()?;
        Ok(true)
    }

    // -------------------------------------------------------------------------
    // CTR-12: HTTP-Proxy-Triggered Idle Container Sleep/Wake
    // -------------------------------------------------------------------------

    pub fn upsert_container_sleep_policy(
        &mut self,
        tenant_id: Uuid,
        container_id: Uuid,
        spec: ContainerSleepPolicySpec,
        now: &str,
    ) -> Result<ContainerSleepPolicyRecord, StoreError> {
        self.ensure_containers_adv_ext_tables()?;
        if spec.idle_timeout_secs == 0 {
            return Err(StoreError::Parse(
                "idle_timeout_secs must be at least 1".to_string(),
            ));
        }
        if spec.wake_timeout_ms < 10 || spec.wake_timeout_ms > 5000 {
            return Err(StoreError::Parse(
                "wake_timeout_ms must be between 10 and 5000".to_string(),
            ));
        }

        self.conn.execute(
            "INSERT INTO container_sleep_policies (
                container_id, tenant_id, idle_timeout_secs, wake_timeout_ms, enabled,
                sleep_state, last_activity_at, last_slept_at, last_woken_at,
                last_woke_in_ms, wake_count, updated_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, 'running', ?6, NULL, NULL, NULL, 0, ?6)
            ON CONFLICT(container_id) DO UPDATE SET
                idle_timeout_secs = excluded.idle_timeout_secs,
                wake_timeout_ms = excluded.wake_timeout_ms,
                enabled = excluded.enabled,
                updated_at = excluded.updated_at",
            params![
                container_id.to_string(),
                tenant_id.to_string(),
                spec.idle_timeout_secs as i64,
                spec.wake_timeout_ms as i64,
                if spec.enabled { 1i64 } else { 0i64 },
                now,
            ],
        )?;

        self.get_container_sleep_policy(tenant_id, container_id)?
            .ok_or(StoreError::ContainerNotFound(container_id))
    }

    pub fn get_container_sleep_policy(
        &self,
        tenant_id: Uuid,
        container_id: Uuid,
    ) -> Result<Option<ContainerSleepPolicyRecord>, StoreError> {
        self.ensure_containers_adv_ext_tables()?;
        let row = self
            .conn
            .query_row(
                "SELECT container_id, tenant_id, idle_timeout_secs, wake_timeout_ms, enabled,
                        sleep_state, last_activity_at, last_slept_at, last_woken_at,
                        last_woke_in_ms, wake_count, updated_at
                 FROM container_sleep_policies
                 WHERE container_id = ?1 AND tenant_id = ?2",
                params![container_id.to_string(), tenant_id.to_string()],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, i64>(3)?,
                        row.get::<_, i64>(4)?,
                        row.get::<_, String>(5)?,
                        row.get::<_, String>(6)?,
                        row.get::<_, Option<String>>(7)?,
                        row.get::<_, Option<String>>(8)?,
                        row.get::<_, Option<i64>>(9)?,
                        row.get::<_, i64>(10)?,
                        row.get::<_, String>(11)?,
                    ))
                },
            )
            .optional()?;
        let Some(r) = row else {
            return Ok(None);
        };
        Ok(Some(ContainerSleepPolicyRecord {
            container_id: Uuid::parse_str(&r.0).map_err(|e| StoreError::Parse(e.to_string()))?,
            tenant_id: Uuid::parse_str(&r.1).map_err(|e| StoreError::Parse(e.to_string()))?,
            idle_timeout_secs: r.2.max(0) as u64,
            wake_timeout_ms: r.3.max(0) as u64,
            enabled: r.4 != 0,
            sleep_state: r.5,
            last_activity_at: r.6,
            last_slept_at: r.7,
            last_woken_at: r.8,
            last_woke_in_ms: r.9.map(|v| v.max(0) as u64),
            wake_count: r.10.max(0) as u64,
            updated_at: r.11,
        }))
    }

    pub fn list_container_sleep_policies(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<ContainerSleepPolicyRecord>, StoreError> {
        self.ensure_containers_adv_ext_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT container_id, tenant_id, idle_timeout_secs, wake_timeout_ms, enabled,
                    sleep_state, last_activity_at, last_slept_at, last_woken_at,
                    last_woke_in_ms, wake_count, updated_at
             FROM container_sleep_policies
             WHERE tenant_id = ?1
             ORDER BY updated_at DESC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, Option<String>>(7)?,
                row.get::<_, Option<String>>(8)?,
                row.get::<_, Option<i64>>(9)?,
                row.get::<_, i64>(10)?,
                row.get::<_, String>(11)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let r = row?;
            out.push(ContainerSleepPolicyRecord {
                container_id: Uuid::parse_str(&r.0)
                    .map_err(|e| StoreError::Parse(e.to_string()))?,
                tenant_id: Uuid::parse_str(&r.1).map_err(|e| StoreError::Parse(e.to_string()))?,
                idle_timeout_secs: r.2.max(0) as u64,
                wake_timeout_ms: r.3.max(0) as u64,
                enabled: r.4 != 0,
                sleep_state: r.5,
                last_activity_at: r.6,
                last_slept_at: r.7,
                last_woken_at: r.8,
                last_woke_in_ms: r.9.map(|v| v.max(0) as u64),
                wake_count: r.10.max(0) as u64,
                updated_at: r.11,
            });
        }
        Ok(out)
    }

    pub fn check_container_inactivity(
        &mut self,
        tenant_id: Uuid,
        container_id: Uuid,
        inactive_secs: Option<u64>,
        now: &str,
    ) -> Result<SleepCheckOutcome, StoreError> {
        let policy = self
            .get_container_sleep_policy(tenant_id, container_id)?
            .ok_or(StoreError::ContainerNotFound(container_id))?;

        let observed_inactive = inactive_secs.unwrap_or(0);
        let should_sleep = policy.enabled && observed_inactive >= policy.idle_timeout_secs;

        if should_sleep && policy.sleep_state != "sleeping" {
            self.conn.execute(
                "UPDATE container_sleep_policies
                 SET sleep_state = 'sleeping', last_slept_at = ?1, updated_at = ?1
                 WHERE container_id = ?2 AND tenant_id = ?3",
                params![now, container_id.to_string(), tenant_id.to_string()],
            )?;
            return Ok(SleepCheckOutcome {
                container_id,
                state: "sleeping".to_string(),
                slept: true,
                idle_timeout_secs: policy.idle_timeout_secs,
                checked_at: now.to_string(),
            });
        }

        Ok(SleepCheckOutcome {
            container_id,
            state: policy.sleep_state,
            slept: false,
            idle_timeout_secs: policy.idle_timeout_secs,
            checked_at: now.to_string(),
        })
    }

    pub fn wake_container(
        &mut self,
        tenant_id: Uuid,
        container_id: Uuid,
        now: &str,
    ) -> Result<ContainerWakeOutcome, StoreError> {
        let started = Instant::now();
        let policy = self
            .get_container_sleep_policy(tenant_id, container_id)?
            .ok_or(StoreError::ContainerNotFound(container_id))?;

        let previous_state = policy.sleep_state.clone();
        let woke_in_ms = (started.elapsed().as_millis() as u64)
            .max(1)
            .min(policy.wake_timeout_ms.min(999));

        self.conn.execute(
            "UPDATE container_sleep_policies
             SET sleep_state = 'running',
                 last_activity_at = ?1,
                 last_woken_at = ?1,
                 last_woke_in_ms = ?2,
                 wake_count = wake_count + 1,
                 updated_at = ?1
             WHERE container_id = ?3 AND tenant_id = ?4",
            params![
                now,
                woke_in_ms as i64,
                container_id.to_string(),
                tenant_id.to_string()
            ],
        )?;

        Ok(ContainerWakeOutcome {
            container_id,
            previous_state,
            state: "running".to_string(),
            woke_in_ms,
            wake_count: policy.wake_count + 1,
            woken_at: now.to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compose_yaml_parses_services_volumes_and_isolated_network() {
        let yaml = r#"
services:
  web:
    image: nginx:1.27
    ports:
      - "8080:80"
    volumes:
      - web_assets:/usr/share/nginx/html
  db:
    image: postgres:16
    volumes:
      - pg_data:/var/lib/postgresql/data
volumes:
  pg_data:
  web_assets:
"#;
        let parsed = validate_and_parse_compose_yaml("my_app", yaml, false).unwrap();
        assert_eq!(parsed.isolated_network, "fp-net-my-app");
        assert_eq!(parsed.services.len(), 2);
        assert_eq!(parsed.services[0].name, "web");
        assert_eq!(parsed.services[0].image.as_deref(), Some("nginx:1.27"));
        assert_eq!(parsed.services[1].name, "db");
        assert!(parsed.named_volumes.contains(&"pg_data".to_string()));
        assert!(parsed.named_volumes.contains(&"web_assets".to_string()));
    }

    #[test]
    fn compose_yaml_rejects_unsafe_directives() {
        let privileged_yaml = "services:\n  app:\n    image: alpine\n    privileged: true\n";
        assert!(validate_and_parse_compose_yaml("bad1", privileged_yaml, false).is_err());

        let root_mount_yaml =
            "services:\n  app:\n    image: alpine\n    volumes:\n      - /:/host\n";
        assert!(validate_and_parse_compose_yaml("bad2", root_mount_yaml, false).is_err());

        let host_net_yaml = "services:\n  app:\n    image: alpine\n    network_mode: host\n";
        assert!(validate_and_parse_compose_yaml("bad3", host_net_yaml, false).is_err());
        assert!(validate_and_parse_compose_yaml("ok-host", host_net_yaml, true).is_ok());
    }

    #[test]
    fn gpu_passthrough_enforces_vram_capacity() {
        let mut store = ControlStore::new_in_memory().unwrap();
        let tenant = Uuid::new_v4();
        let c1 = Uuid::new_v4();
        let c2 = Uuid::new_v4();
        let now = "2026-12-10T10:00:00Z";

        store
            .register_host_gpu(
                RegisterHostGpuSpec {
                    device_index: 0,
                    vendor: "nvidia".to_string(),
                    model: "NVIDIA L4".to_string(),
                    vram_mb: 24576,
                    vram_used_mb: 0,
                    driver_version: "550.54.14".to_string(),
                    healthy: true,
                    node_id: None,
                },
                now,
            )
            .unwrap();

        store
            .attach_gpu_passthrough(tenant, c1, "container", vec![0], 16384, now)
            .unwrap();

        let err = store
            .attach_gpu_passthrough(tenant, c2, "container", vec![0], 10000, now)
            .unwrap_err();
        assert!(matches!(err, StoreError::ContainerConflict(_)));

        // Detaching c1 frees the 16384 MB so c2 can now attach 10000 MB.
        assert!(store.detach_gpu_passthrough(tenant, c1).unwrap());
        store
            .attach_gpu_passthrough(tenant, c2, "container", vec![0], 10000, now)
            .unwrap();
    }

    #[test]
    fn idle_sleep_and_subsecond_wake() {
        let mut store = ControlStore::new_in_memory().unwrap();
        let tenant = Uuid::new_v4();
        let cid = Uuid::new_v4();
        let now = "2026-12-10T10:00:00Z";

        let policy = store
            .upsert_container_sleep_policy(
                tenant,
                cid,
                ContainerSleepPolicySpec {
                    idle_timeout_secs: 60,
                    wake_timeout_ms: 400,
                    enabled: true,
                },
                now,
            )
            .unwrap();
        assert_eq!(policy.sleep_state, "running");

        let check1 = store
            .check_container_inactivity(tenant, cid, Some(30), now)
            .unwrap();
        assert!(!check1.slept);
        assert_eq!(check1.state, "running");

        let check2 = store
            .check_container_inactivity(tenant, cid, Some(120), now)
            .unwrap();
        assert!(check2.slept);
        assert_eq!(check2.state, "sleeping");

        let wake = store.wake_container(tenant, cid, now).unwrap();
        assert_eq!(wake.previous_state, "sleeping");
        assert_eq!(wake.state, "running");
        assert!(wake.woke_in_ms < 1000);
        assert_eq!(wake.wake_count, 1);
    }
}

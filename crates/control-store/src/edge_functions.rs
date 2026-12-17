#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum IsolateRuntime {
    Wasm,
    V8Isolate,
}

impl IsolateRuntime {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Wasm => "wasm",
            Self::V8Isolate => "v8_isolate",
        }
    }

    pub fn parse(value: &str) -> Result<Self, StoreError> {
        match value {
            "wasm" => Ok(Self::Wasm),
            "v8_isolate" => Ok(Self::V8Isolate),
            other => Err(StoreError::Parse(format!(
                "unknown isolate runtime '{other}'"
            ))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EdgeKvNamespace {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EdgeKvEntry {
    pub namespace_id: Uuid,
    pub tenant_id: Uuid,
    pub key: String,
    pub value: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewEdgeFunctionSpec {
    pub tenant_id: Uuid,
    pub name: String,
    pub runtime: IsolateRuntime,
    pub module_sha256: String,
    pub http_route: Option<String>,
    pub cron_schedule: Option<String>,
    pub kv_namespace_id: Option<Uuid>,
    pub memory_limit_mb: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EdgeFunction {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub runtime: IsolateRuntime,
    pub module_sha256: String,
    pub http_route: Option<String>,
    pub cron_schedule: Option<String>,
    pub kv_namespace_id: Option<Uuid>,
    pub memory_limit_mb: u32,
    pub invocation_count: u64,
    pub last_cold_start_ms: u32,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EdgeInvocationRecord {
    pub id: Uuid,
    pub function_id: Uuid,
    pub tenant_id: Uuid,
    pub cold_start_ms: u32,
    pub duration_ms: u32,
    pub status_code: u16,
    pub invoked_at: String,
}

fn row_to_kv_ns(row: &Row<'_>) -> Result<EdgeKvNamespace, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    Ok(EdgeKvNamespace {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        name: row.get(2)?,
        created_at: row.get(3)?,
    })
}

fn row_to_kv_entry(row: &Row<'_>) -> Result<EdgeKvEntry, rusqlite::Error> {
    let ns_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    Ok(EdgeKvEntry {
        namespace_id: Uuid::parse_str(&ns_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        key: row.get(2)?,
        value: row.get(3)?,
        updated_at: row.get(4)?,
    })
}

fn row_to_fn(row: &Row<'_>) -> Result<EdgeFunction, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let rt_str: String = row.get(3)?;
    let kv_opt: Option<String> = row.get(7)?;
    let inv_count: i64 = row.get(9)?;
    Ok(EdgeFunction {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        name: row.get(2)?,
        runtime: IsolateRuntime::parse(&rt_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(e))
        })?,
        module_sha256: row.get(4)?,
        http_route: row.get(5)?,
        cron_schedule: row.get(6)?,
        kv_namespace_id: kv_opt
            .as_deref()
            .map(Uuid::parse_str)
            .transpose()
            .map_err(|e| {
                rusqlite::Error::FromSqlConversionFailure(
                    7,
                    rusqlite::types::Type::Text,
                    Box::new(e),
                )
            })?,
        memory_limit_mb: row.get(8)?,
        invocation_count: u64::try_from(inv_count).unwrap_or(0),
        last_cold_start_ms: row.get(10)?,
        created_at: row.get(11)?,
        updated_at: row.get(12)?,
    })
}

fn row_to_invocation(row: &Row<'_>) -> Result<EdgeInvocationRecord, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let fn_str: String = row.get(1)?;
    let tenant_str: String = row.get(2)?;
    Ok(EdgeInvocationRecord {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        function_id: Uuid::parse_str(&fn_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
        })?,
        cold_start_ms: row.get(3)?,
        duration_ms: row.get(4)?,
        status_code: row.get(5)?,
        invoked_at: row.get(6)?,
    })
}

impl ControlStore {
    pub fn create_edge_kv_namespace(
        &self,
        tenant_id: Uuid,
        name: &str,
        now: &str,
    ) -> Result<EdgeKvNamespace, StoreError> {
        let trimmed = name.trim().to_ascii_lowercase();
        if trimmed.is_empty() {
            return Err(StoreError::Parse(
                "kv namespace name must not be empty".to_string(),
            ));
        }
        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO edge_kv_namespaces (id, tenant_id, name, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![id.to_string(), tenant_id.to_string(), trimmed, now],
        )?;
        self.conn
            .query_row(
                "SELECT id, tenant_id, name, created_at FROM edge_kv_namespaces WHERE id = ?1",
                params![id.to_string()],
                row_to_kv_ns,
            )
            .map_err(StoreError::from)
    }

    pub fn put_edge_kv_entry(
        &self,
        tenant_id: Uuid,
        namespace_id: Uuid,
        key: &str,
        value: &str,
        now: &str,
    ) -> Result<EdgeKvEntry, StoreError> {
        let exists: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM edge_kv_namespaces WHERE tenant_id = ?1 AND id = ?2",
                params![tenant_id.to_string(), namespace_id.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Err(StoreError::NotFound(namespace_id));
        }
        if key.trim().is_empty() {
            return Err(StoreError::Parse("kv key must not be empty".to_string()));
        }
        self.conn.execute(
            "INSERT INTO edge_kv_entries (namespace_id, tenant_id, key_name, value_text, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(namespace_id, key_name) DO UPDATE SET
                value_text = excluded.value_text,
                updated_at = excluded.updated_at",
            params![
                namespace_id.to_string(),
                tenant_id.to_string(),
                key.trim(),
                value,
                now,
            ],
        )?;
        self.conn
            .query_row(
                "SELECT namespace_id, tenant_id, key_name, value_text, updated_at
                 FROM edge_kv_entries WHERE namespace_id = ?1 AND key_name = ?2",
                params![namespace_id.to_string(), key.trim()],
                row_to_kv_entry,
            )
            .map_err(StoreError::from)
    }

    pub fn get_edge_kv_entry(
        &self,
        tenant_id: Uuid,
        namespace_id: Uuid,
        key: &str,
    ) -> Result<Option<EdgeKvEntry>, StoreError> {
        self.conn
            .query_row(
                "SELECT namespace_id, tenant_id, key_name, value_text, updated_at
                 FROM edge_kv_entries WHERE tenant_id = ?1 AND namespace_id = ?2 AND key_name = ?3",
                params![tenant_id.to_string(), namespace_id.to_string(), key.trim()],
                row_to_kv_entry,
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn deploy_edge_function(
        &self,
        spec: NewEdgeFunctionSpec,
        now: &str,
    ) -> Result<EdgeFunction, StoreError> {
        let name = spec.name.trim().to_ascii_lowercase();
        let sha = spec.module_sha256.trim().to_ascii_lowercase();
        if name.is_empty() || !crate::is_valid_sha256_hex(&sha) || spec.memory_limit_mb == 0 {
            return Err(StoreError::Parse(
                "invalid edge function deployment specification".to_string(),
            ));
        }
        if spec.http_route.is_none() && spec.cron_schedule.is_none() {
            return Err(StoreError::Parse(
                "edge function must define http_route or cron_schedule".to_string(),
            ));
        }
        if let Some(ns_id) = spec.kv_namespace_id {
            let exists: Option<String> = self
                .conn
                .query_row(
                    "SELECT id FROM edge_kv_namespaces WHERE tenant_id = ?1 AND id = ?2",
                    params![spec.tenant_id.to_string(), ns_id.to_string()],
                    |row| row.get(0),
                )
                .optional()?;
            if exists.is_none() {
                return Err(StoreError::NotFound(ns_id));
            }
        }

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO edge_functions (
                id, tenant_id, name, runtime, module_sha256, http_route, cron_schedule, kv_namespace_id,
                memory_limit_mb, invocation_count, last_cold_start_ms, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, 0, ?10, ?10)",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                name,
                spec.runtime.as_str(),
                sha,
                spec.http_route.as_deref().map(str::trim),
                spec.cron_schedule.as_deref().map(str::trim),
                spec.kv_namespace_id.map(|u| u.to_string()),
                spec.memory_limit_mb,
                now,
            ],
        )?;
        self.conn
            .query_row(
                "SELECT id, tenant_id, name, runtime, module_sha256, http_route, cron_schedule, kv_namespace_id,
                        memory_limit_mb, invocation_count, last_cold_start_ms, created_at, updated_at
                 FROM edge_functions WHERE id = ?1",
                params![id.to_string()],
                row_to_fn,
            )
            .map_err(StoreError::from)
    }

    pub fn list_edge_functions(&self, tenant_id: Uuid) -> Result<Vec<EdgeFunction>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, name, runtime, module_sha256, http_route, cron_schedule, kv_namespace_id,
                    memory_limit_mb, invocation_count, last_cold_start_ms, created_at, updated_at
             FROM edge_functions WHERE tenant_id = ?1 ORDER BY name ASC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_fn)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn record_edge_invocation(
        &self,
        tenant_id: Uuid,
        function_id: Uuid,
        cold_start_ms: u32,
        duration_ms: u32,
        status_code: u16,
        now: &str,
    ) -> Result<(EdgeInvocationRecord, EdgeFunction), StoreError> {
        let exists: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM edge_functions WHERE tenant_id = ?1 AND id = ?2",
                params![tenant_id.to_string(), function_id.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Err(StoreError::NotFound(function_id));
        }

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO edge_invocations (
                id, function_id, tenant_id, cold_start_ms, duration_ms, status_code, invoked_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                id.to_string(),
                function_id.to_string(),
                tenant_id.to_string(),
                cold_start_ms,
                duration_ms,
                status_code,
                now,
            ],
        )?;
        self.conn.execute(
            "UPDATE edge_functions
             SET invocation_count = invocation_count + 1, last_cold_start_ms = ?3, updated_at = ?4
             WHERE tenant_id = ?1 AND id = ?2",
            params![
                tenant_id.to_string(),
                function_id.to_string(),
                cold_start_ms,
                now,
            ],
        )?;
        let inv = self.conn.query_row(
            "SELECT id, function_id, tenant_id, cold_start_ms, duration_ms, status_code, invoked_at
             FROM edge_invocations WHERE id = ?1",
            params![id.to_string()],
            row_to_invocation,
        )?;
        let func = self.conn.query_row(
            "SELECT id, tenant_id, name, runtime, module_sha256, http_route, cron_schedule, kv_namespace_id,
                    memory_limit_mb, invocation_count, last_cold_start_ms, created_at, updated_at
             FROM edge_functions WHERE id = ?1",
            params![function_id.to_string()],
            row_to_fn,
        )?;
        Ok((inv, func))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edge_wasm_function_kv_binding_and_invocation_metering_work() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();

        let kv = store
            .create_edge_kv_namespace(tenant_a, "edge-config", "2026-12-17T16:00:00Z")
            .unwrap();
        store
            .put_edge_kv_entry(
                tenant_a,
                kv.id,
                "feature_flag",
                "enabled",
                "2026-12-17T16:00:00Z",
            )
            .unwrap();
        assert_eq!(
            store
                .get_edge_kv_entry(tenant_a, kv.id, "feature_flag")
                .unwrap()
                .unwrap()
                .value,
            "enabled"
        );
        assert!(store
            .get_edge_kv_entry(tenant_b, kv.id, "feature_flag")
            .unwrap()
            .is_none());

        let func = store
            .deploy_edge_function(
                NewEdgeFunctionSpec {
                    tenant_id: tenant_a,
                    name: "auth-edge-hook".to_string(),
                    runtime: IsolateRuntime::Wasm,
                    module_sha256: "c".repeat(64),
                    http_route: Some("/edge/auth".to_string()),
                    cron_schedule: None,
                    kv_namespace_id: Some(kv.id),
                    memory_limit_mb: 64,
                },
                "2026-12-17T16:01:00Z",
            )
            .unwrap();
        let (inv, updated_fn) = store
            .record_edge_invocation(tenant_a, func.id, 4, 2, 200, "2026-12-17T16:02:00Z")
            .unwrap();
        assert!(inv.cold_start_ms < 10);
        assert_eq!(updated_fn.invocation_count, 1);
        assert_eq!(updated_fn.last_cold_start_ms, 4);
    }
}

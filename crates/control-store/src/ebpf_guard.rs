#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EbpfPolicyMode {
    Audit,
    Enforce,
}

impl EbpfPolicyMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Audit => "audit",
            Self::Enforce => "enforce",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, StoreError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "audit" => Ok(Self::Audit),
            "enforce" => Ok(Self::Enforce),
            other => Err(StoreError::Parse(format!(
                "unsupported eBPF policy mode: {other}"
            ))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewEbpfRuntimePolicySpec {
    pub tenant_id: Uuid,
    pub workload_id: String,
    pub mode: EbpfPolicyMode,
    pub blocked_syscalls: Vec<String>,
    pub allowed_spiffe_ids: Vec<String>,
    pub l7_allowed_methods: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EbpfRuntimePolicy {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub workload_id: String,
    pub mode: EbpfPolicyMode,
    pub blocked_syscalls: Vec<String>,
    pub allowed_spiffe_ids: Vec<String>,
    pub l7_allowed_methods: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EbpfSyscallEventSpec {
    pub tenant_id: Uuid,
    pub workload_id: String,
    pub syscall_name: String,
    pub peer_spiffe_id: Option<String>,
    pub l7_method: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EbpfBlockedEvent {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub policy_id: Uuid,
    pub workload_id: String,
    pub syscall_name: String,
    pub peer_spiffe_id: Option<String>,
    pub l7_method: Option<String>,
    pub mode: EbpfPolicyMode,
    pub blocked: bool,
    pub reason: String,
    pub recorded_at: String,
}

fn parse_uuid_col(col: usize, raw: String) -> Result<Uuid, rusqlite::Error> {
    Uuid::parse_str(&raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(col, rusqlite::types::Type::Text, Box::new(e))
    })
}

fn parse_json_vec(col: usize, raw: String) -> Result<Vec<String>, rusqlite::Error> {
    serde_json::from_str(&raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(col, rusqlite::types::Type::Text, Box::new(e))
    })
}

fn row_to_policy(row: &Row<'_>) -> Result<EbpfRuntimePolicy, rusqlite::Error> {
    let id = parse_uuid_col(0, row.get(0)?)?;
    let tenant_id = parse_uuid_col(1, row.get(1)?)?;
    let mode_raw: String = row.get(3)?;
    let mode = EbpfPolicyMode::parse(&mode_raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(e))
    })?;
    let blocked_syscalls = parse_json_vec(4, row.get(4)?)?;
    let allowed_spiffe_ids = parse_json_vec(5, row.get(5)?)?;
    let l7_allowed_methods = parse_json_vec(6, row.get(6)?)?;
    Ok(EbpfRuntimePolicy {
        id,
        tenant_id,
        workload_id: row.get(2)?,
        mode,
        blocked_syscalls,
        allowed_spiffe_ids,
        l7_allowed_methods,
        created_at: row.get(7)?,
        updated_at: row.get(8)?,
    })
}

fn row_to_event(row: &Row<'_>) -> Result<EbpfBlockedEvent, rusqlite::Error> {
    let id = parse_uuid_col(0, row.get(0)?)?;
    let tenant_id = parse_uuid_col(1, row.get(1)?)?;
    let policy_id = parse_uuid_col(2, row.get(2)?)?;
    let mode_raw: String = row.get(7)?;
    let mode = EbpfPolicyMode::parse(&mode_raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(7, rusqlite::types::Type::Text, Box::new(e))
    })?;
    let blocked_int: i64 = row.get(8)?;
    Ok(EbpfBlockedEvent {
        id,
        tenant_id,
        policy_id,
        workload_id: row.get(3)?,
        syscall_name: row.get(4)?,
        peer_spiffe_id: row.get(5)?,
        l7_method: row.get(6)?,
        mode,
        blocked: blocked_int != 0,
        reason: row.get(9)?,
        recorded_at: row.get(10)?,
    })
}

fn normalize_list(items: Vec<String>, uppercase: bool) -> Vec<String> {
    let mut out: Vec<String> = items
        .into_iter()
        .map(|item| {
            let trimmed = item.trim();
            if uppercase {
                trimmed.to_ascii_uppercase()
            } else {
                trimmed.to_ascii_lowercase()
            }
        })
        .filter(|s| !s.is_empty())
        .collect();
    out.sort();
    out.dedup();
    out
}

impl ControlStore {
    pub fn upsert_ebpf_policy(
        &self,
        spec: NewEbpfRuntimePolicySpec,
        now: &str,
    ) -> Result<EbpfRuntimePolicy, StoreError> {
        let workload_id = spec.workload_id.trim().to_ascii_lowercase();
        if workload_id.is_empty() {
            return Err(StoreError::Parse(
                "eBPF runtime policy workload_id must not be empty".to_string(),
            ));
        }

        let blocked_syscalls = normalize_list(spec.blocked_syscalls, false);
        let allowed_spiffe_ids: Vec<String> = spec
            .allowed_spiffe_ids
            .into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        for spiffe_id in &allowed_spiffe_ids {
            if !spiffe_id.starts_with("spiffe://") {
                return Err(StoreError::Parse(format!(
                    "invalid SPIFFE ID '{spiffe_id}': must start with spiffe://"
                )));
            }
        }
        let l7_allowed_methods = normalize_list(spec.l7_allowed_methods, true);

        let id = Uuid::new_v4();
        let blocked_json = serde_json::to_string(&blocked_syscalls)
            .map_err(|e| StoreError::Parse(e.to_string()))?;
        let spiffe_json = serde_json::to_string(&allowed_spiffe_ids)
            .map_err(|e| StoreError::Parse(e.to_string()))?;
        let l7_json = serde_json::to_string(&l7_allowed_methods)
            .map_err(|e| StoreError::Parse(e.to_string()))?;

        self.conn.execute(
            "INSERT INTO ebpf_runtime_policies (
                id, tenant_id, workload_id, mode, blocked_syscalls_json,
                allowed_spiffe_ids_json, l7_allowed_methods_json, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)
             ON CONFLICT(tenant_id, workload_id) DO UPDATE SET
                mode = excluded.mode,
                blocked_syscalls_json = excluded.blocked_syscalls_json,
                allowed_spiffe_ids_json = excluded.allowed_spiffe_ids_json,
                l7_allowed_methods_json = excluded.l7_allowed_methods_json,
                updated_at = excluded.updated_at",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                workload_id,
                spec.mode.as_str(),
                blocked_json,
                spiffe_json,
                l7_json,
                now,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, workload_id, mode, blocked_syscalls_json,
                        allowed_spiffe_ids_json, l7_allowed_methods_json, created_at, updated_at
                 FROM ebpf_runtime_policies
                 WHERE tenant_id = ?1 AND workload_id = ?2",
                params![spec.tenant_id.to_string(), workload_id],
                row_to_policy,
            )
            .map_err(StoreError::from)
    }

    pub fn list_ebpf_policies(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<EbpfRuntimePolicy>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, workload_id, mode, blocked_syscalls_json,
                    allowed_spiffe_ids_json, l7_allowed_methods_json, created_at, updated_at
             FROM ebpf_runtime_policies
             WHERE tenant_id = ?1
             ORDER BY workload_id ASC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_policy)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn record_ebpf_syscall_event(
        &self,
        spec: EbpfSyscallEventSpec,
        now: &str,
    ) -> Result<EbpfBlockedEvent, StoreError> {
        let workload_id = spec.workload_id.trim().to_ascii_lowercase();
        let syscall_name = spec.syscall_name.trim().to_ascii_lowercase();
        if workload_id.is_empty() || syscall_name.is_empty() {
            return Err(StoreError::Parse(
                "workload_id and syscall_name must not be empty".to_string(),
            ));
        }

        let policy = self
            .conn
            .query_row(
                "SELECT id, tenant_id, workload_id, mode, blocked_syscalls_json,
                        allowed_spiffe_ids_json, l7_allowed_methods_json, created_at, updated_at
                 FROM ebpf_runtime_policies
                 WHERE tenant_id = ?1 AND workload_id = ?2",
                params![spec.tenant_id.to_string(), workload_id],
                row_to_policy,
            )
            .optional()?
            .ok_or(StoreError::NotFound(spec.tenant_id))?;

        let peer_spiffe = spec
            .peer_spiffe_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        let l7_method = spec
            .l7_method
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_ascii_uppercase);

        let syscall_denied = policy.blocked_syscalls.iter().any(|s| s == &syscall_name);
        let spiffe_denied = match peer_spiffe.as_deref() {
            Some(spiffe) if !policy.allowed_spiffe_ids.is_empty() => {
                !policy.allowed_spiffe_ids.iter().any(|a| a == spiffe)
            }
            _ => false,
        };
        let l7_denied = match l7_method.as_deref() {
            Some(method) if !policy.l7_allowed_methods.is_empty() => {
                !policy.l7_allowed_methods.iter().any(|m| m == method)
            }
            _ => false,
        };

        let violation = if syscall_denied {
            Some("lsm_syscall_denied")
        } else if spiffe_denied {
            Some("spiffe_identity_denied")
        } else if l7_denied {
            Some("l7_method_denied")
        } else {
            None
        };

        let blocked = violation.is_some() && policy.mode == EbpfPolicyMode::Enforce;
        let reason = match (violation, policy.mode) {
            (Some(v), EbpfPolicyMode::Enforce) => v.to_string(),
            (Some(v), EbpfPolicyMode::Audit) => format!("audit:{v}"),
            (None, _) => "allowed".to_string(),
        };

        let event_id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO ebpf_blocked_events (
                id, tenant_id, policy_id, workload_id, syscall_name, peer_spiffe_id,
                l7_method, mode, blocked, reason, recorded_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                event_id.to_string(),
                spec.tenant_id.to_string(),
                policy.id.to_string(),
                workload_id,
                syscall_name,
                peer_spiffe,
                l7_method,
                policy.mode.as_str(),
                if blocked { 1 } else { 0 },
                reason,
                now,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, policy_id, workload_id, syscall_name, peer_spiffe_id,
                        l7_method, mode, blocked, reason, recorded_at
                 FROM ebpf_blocked_events
                 WHERE id = ?1",
                params![event_id.to_string()],
                row_to_event,
            )
            .map_err(StoreError::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ebpf_lsm_syscall_and_l7_spiffe_enforcement_vs_audit_and_tenant_isolation() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();

        // Audit mode: violations are logged with blocked = false
        let audit_policy = store
            .upsert_ebpf_policy(
                NewEbpfRuntimePolicySpec {
                    tenant_id: tenant_a,
                    workload_id: "payments-api".to_string(),
                    mode: EbpfPolicyMode::Audit,
                    blocked_syscalls: vec!["ptrace".to_string(), "kexec_load".to_string()],
                    allowed_spiffe_ids: vec![
                        "spiffe://cluster.local/ns/prod/sa/gateway".to_string()
                    ],
                    l7_allowed_methods: vec!["GET".to_string(), "POST".to_string()],
                },
                "2026-12-17T18:00:00Z",
            )
            .unwrap();
        assert_eq!(audit_policy.mode, EbpfPolicyMode::Audit);

        let audit_event = store
            .record_ebpf_syscall_event(
                EbpfSyscallEventSpec {
                    tenant_id: tenant_a,
                    workload_id: "payments-api".to_string(),
                    syscall_name: "ptrace".to_string(),
                    peer_spiffe_id: Some("spiffe://cluster.local/ns/prod/sa/gateway".to_string()),
                    l7_method: Some("GET".to_string()),
                },
                "2026-12-17T18:01:00Z",
            )
            .unwrap();
        assert!(!audit_event.blocked);
        assert_eq!(audit_event.mode, EbpfPolicyMode::Audit);
        assert_eq!(audit_event.reason, "audit:lsm_syscall_denied");

        // Enforce mode: upsert updates mode and blocks violating syscalls, SPIFFE peers, and L7 methods
        let enforced_policy = store
            .upsert_ebpf_policy(
                NewEbpfRuntimePolicySpec {
                    tenant_id: tenant_a,
                    workload_id: "payments-api".to_string(),
                    mode: EbpfPolicyMode::Enforce,
                    blocked_syscalls: vec!["ptrace".to_string(), "kexec_load".to_string()],
                    allowed_spiffe_ids: vec![
                        "spiffe://cluster.local/ns/prod/sa/gateway".to_string()
                    ],
                    l7_allowed_methods: vec!["GET".to_string(), "POST".to_string()],
                },
                "2026-12-17T18:02:00Z",
            )
            .unwrap();
        assert_eq!(enforced_policy.id, audit_policy.id);
        assert_eq!(enforced_policy.mode, EbpfPolicyMode::Enforce);

        let blocked_syscall = store
            .record_ebpf_syscall_event(
                EbpfSyscallEventSpec {
                    tenant_id: tenant_a,
                    workload_id: "payments-api".to_string(),
                    syscall_name: "ptrace".to_string(),
                    peer_spiffe_id: Some("spiffe://cluster.local/ns/prod/sa/gateway".to_string()),
                    l7_method: Some("GET".to_string()),
                },
                "2026-12-17T18:03:00Z",
            )
            .unwrap();
        assert!(blocked_syscall.blocked);
        assert_eq!(blocked_syscall.reason, "lsm_syscall_denied");

        let blocked_spiffe = store
            .record_ebpf_syscall_event(
                EbpfSyscallEventSpec {
                    tenant_id: tenant_a,
                    workload_id: "payments-api".to_string(),
                    syscall_name: "read".to_string(),
                    peer_spiffe_id: Some("spiffe://cluster.local/ns/dev/sa/rogue".to_string()),
                    l7_method: Some("GET".to_string()),
                },
                "2026-12-17T18:04:00Z",
            )
            .unwrap();
        assert!(blocked_spiffe.blocked);
        assert_eq!(blocked_spiffe.reason, "spiffe_identity_denied");

        let blocked_l7 = store
            .record_ebpf_syscall_event(
                EbpfSyscallEventSpec {
                    tenant_id: tenant_a,
                    workload_id: "payments-api".to_string(),
                    syscall_name: "read".to_string(),
                    peer_spiffe_id: Some("spiffe://cluster.local/ns/prod/sa/gateway".to_string()),
                    l7_method: Some("DELETE".to_string()),
                },
                "2026-12-17T18:05:00Z",
            )
            .unwrap();
        assert!(blocked_l7.blocked);
        assert_eq!(blocked_l7.reason, "l7_method_denied");

        let allowed_event = store
            .record_ebpf_syscall_event(
                EbpfSyscallEventSpec {
                    tenant_id: tenant_a,
                    workload_id: "payments-api".to_string(),
                    syscall_name: "read".to_string(),
                    peer_spiffe_id: Some("spiffe://cluster.local/ns/prod/sa/gateway".to_string()),
                    l7_method: Some("POST".to_string()),
                },
                "2026-12-17T18:06:00Z",
            )
            .unwrap();
        assert!(!allowed_event.blocked);
        assert_eq!(allowed_event.reason, "allowed");

        // Tenant isolation: Tenant B sees no policies from Tenant A and cannot record events for Tenant A's workload
        assert!(store.list_ebpf_policies(tenant_b).unwrap().is_empty());
        assert_eq!(store.list_ebpf_policies(tenant_a).unwrap().len(), 1);
        assert!(store
            .record_ebpf_syscall_event(
                EbpfSyscallEventSpec {
                    tenant_id: tenant_b,
                    workload_id: "payments-api".to_string(),
                    syscall_name: "ptrace".to_string(),
                    peer_spiffe_id: None,
                    l7_method: None,
                },
                "2026-12-17T18:07:00Z",
            )
            .is_err());
    }
}

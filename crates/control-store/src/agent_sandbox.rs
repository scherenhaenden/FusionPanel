#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SandboxIsolation {
    MicroVm,
    WasmIsolate,
}

impl SandboxIsolation {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::MicroVm => "micro_vm",
            Self::WasmIsolate => "wasm_isolate",
        }
    }

    pub fn parse(value: &str) -> Result<Self, StoreError> {
        match value {
            "micro_vm" => Ok(Self::MicroVm),
            "wasm_isolate" => Ok(Self::WasmIsolate),
            other => Err(StoreError::Parse(format!(
                "unknown sandbox isolation '{other}'"
            ))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewAgentSandboxSpec {
    pub tenant_id: Uuid,
    pub name: String,
    pub isolation: SandboxIsolation,
    pub allowed_egress_hosts: Vec<String>,
    pub token_budget_limit: u64,
    pub require_human_approval: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentSandboxPolicy {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub isolation: SandboxIsolation,
    pub allowed_egress_hosts: Vec<String>,
    pub token_budget_limit: u64,
    pub tokens_used: u64,
    pub require_human_approval: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct McpToolCallSpec {
    pub tool_name: String,
    pub target_host: String,
    pub estimated_tokens: u64,
    pub human_approved: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct McpToolExecution {
    pub id: Uuid,
    pub sandbox_id: Uuid,
    pub tenant_id: Uuid,
    pub tool_name: String,
    pub target_host: String,
    pub estimated_tokens: u64,
    pub human_approved: bool,
    pub allowed: bool,
    pub denial_reason: Option<String>,
    pub executed_at: String,
}

fn row_to_sandbox(row: &Row<'_>) -> Result<AgentSandboxPolicy, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let isolation_str: String = row.get(3)?;
    let hosts_json: String = row.get(4)?;
    let token_budget_limit: i64 = row.get(5)?;
    let tokens_used: i64 = row.get(6)?;
    let require_approval_int: i64 = row.get(7)?;

    let isolation = SandboxIsolation::parse(&isolation_str).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(e))
    })?;
    let allowed_egress_hosts: Vec<String> = serde_json::from_str(&hosts_json).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(4, rusqlite::types::Type::Text, Box::new(e))
    })?;

    Ok(AgentSandboxPolicy {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        name: row.get(2)?,
        isolation,
        allowed_egress_hosts,
        token_budget_limit: token_budget_limit.max(0) as u64,
        tokens_used: tokens_used.max(0) as u64,
        require_human_approval: require_approval_int != 0,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
    })
}

fn row_to_execution(row: &Row<'_>) -> Result<McpToolExecution, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let sandbox_str: String = row.get(1)?;
    let tenant_str: String = row.get(2)?;
    let estimated_tokens: i64 = row.get(5)?;
    let human_approved_int: i64 = row.get(6)?;
    let allowed_int: i64 = row.get(7)?;

    Ok(McpToolExecution {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        sandbox_id: Uuid::parse_str(&sandbox_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tool_name: row.get(3)?,
        target_host: row.get(4)?,
        estimated_tokens: estimated_tokens.max(0) as u64,
        human_approved: human_approved_int != 0,
        allowed: allowed_int != 0,
        denial_reason: row.get(8)?,
        executed_at: row.get(9)?,
    })
}

impl ControlStore {
    pub fn create_agent_sandbox(
        &self,
        spec: NewAgentSandboxSpec,
        now: &str,
    ) -> Result<AgentSandboxPolicy, StoreError> {
        let name = spec.name.trim().to_ascii_lowercase();
        if name.is_empty() || spec.token_budget_limit == 0 {
            return Err(StoreError::Parse(
                "invalid agent sandbox policy specification".to_string(),
            ));
        }

        let mut hosts = Vec::with_capacity(spec.allowed_egress_hosts.len());
        for raw in spec.allowed_egress_hosts {
            let host = raw.trim().to_ascii_lowercase();
            if host.is_empty() {
                return Err(StoreError::Parse(
                    "egress allowlist host cannot be empty".to_string(),
                ));
            }
            if !hosts.contains(&host) {
                hosts.push(host);
            }
        }
        let hosts_json = serde_json::to_string(&hosts)
            .map_err(|e| StoreError::Parse(format!("failed to serialize egress hosts: {e}")))?;

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO agent_sandboxes (
                id, tenant_id, name, isolation, allowed_egress_hosts_json,
                token_budget_limit, tokens_used, require_human_approval, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, ?7, ?8, ?8)",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                name,
                spec.isolation.as_str(),
                hosts_json,
                spec.token_budget_limit as i64,
                if spec.require_human_approval { 1 } else { 0 },
                now,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, name, isolation, allowed_egress_hosts_json,
                        token_budget_limit, tokens_used, require_human_approval, created_at, updated_at
                 FROM agent_sandboxes WHERE id = ?1",
                params![id.to_string()],
                row_to_sandbox,
            )
            .map_err(StoreError::from)
    }

    pub fn list_agent_sandboxes(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<AgentSandboxPolicy>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, name, isolation, allowed_egress_hosts_json,
                    token_budget_limit, tokens_used, require_human_approval, created_at, updated_at
             FROM agent_sandboxes WHERE tenant_id = ?1 ORDER BY name ASC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_sandbox)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn execute_mcp_tool_call(
        &self,
        tenant_id: Uuid,
        sandbox_id: Uuid,
        call: McpToolCallSpec,
        now: &str,
    ) -> Result<(McpToolExecution, AgentSandboxPolicy), StoreError> {
        let tool_name = call.tool_name.trim().to_string();
        let target_host = call.target_host.trim().to_ascii_lowercase();
        if tool_name.is_empty() || target_host.is_empty() {
            return Err(StoreError::Parse(
                "tool_name and target_host must not be empty".to_string(),
            ));
        }

        let sandbox = self
            .conn
            .query_row(
                "SELECT id, tenant_id, name, isolation, allowed_egress_hosts_json,
                        token_budget_limit, tokens_used, require_human_approval, created_at, updated_at
                 FROM agent_sandboxes WHERE tenant_id = ?1 AND id = ?2",
                params![tenant_id.to_string(), sandbox_id.to_string()],
                row_to_sandbox,
            )
            .optional()?
            .ok_or(StoreError::NotFound(sandbox_id))?;

        let denial_reason = if !sandbox
            .allowed_egress_hosts
            .iter()
            .any(|h| h == &target_host)
        {
            Some(format!("egress host '{target_host}' is not allowlisted"))
        } else if sandbox.require_human_approval && !call.human_approved {
            Some("human approval required before executing MCP tool".to_string())
        } else if sandbox.tokens_used.saturating_add(call.estimated_tokens)
            > sandbox.token_budget_limit
        {
            Some("token budget limit exceeded".to_string())
        } else {
            None
        };

        let allowed = denial_reason.is_none();
        if allowed {
            let next_tokens = sandbox.tokens_used.saturating_add(call.estimated_tokens);
            self.conn.execute(
                "UPDATE agent_sandboxes
                 SET tokens_used = ?3, updated_at = ?4
                 WHERE tenant_id = ?1 AND id = ?2",
                params![
                    tenant_id.to_string(),
                    sandbox_id.to_string(),
                    next_tokens as i64,
                    now,
                ],
            )?;
        }

        let exec_id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO mcp_tool_executions (
                id, sandbox_id, tenant_id, tool_name, target_host,
                estimated_tokens, human_approved, allowed, denial_reason, executed_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                exec_id.to_string(),
                sandbox_id.to_string(),
                tenant_id.to_string(),
                tool_name,
                target_host,
                call.estimated_tokens as i64,
                if call.human_approved { 1 } else { 0 },
                if allowed { 1 } else { 0 },
                denial_reason,
                now,
            ],
        )?;

        let execution = self.conn.query_row(
            "SELECT id, sandbox_id, tenant_id, tool_name, target_host,
                    estimated_tokens, human_approved, allowed, denial_reason, executed_at
             FROM mcp_tool_executions WHERE id = ?1",
            params![exec_id.to_string()],
            row_to_execution,
        )?;
        let updated_sandbox = self.conn.query_row(
            "SELECT id, tenant_id, name, isolation, allowed_egress_hosts_json,
                    token_budget_limit, tokens_used, require_human_approval, created_at, updated_at
             FROM agent_sandboxes WHERE id = ?1",
            params![sandbox_id.to_string()],
            row_to_sandbox,
        )?;
        Ok((execution, updated_sandbox))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_sandbox_enforces_egress_human_approval_budget_and_tenant_isolation() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();

        let sandbox = store
            .create_agent_sandbox(
                NewAgentSandboxSpec {
                    tenant_id: tenant_a,
                    name: "deploy-agent".to_string(),
                    isolation: SandboxIsolation::MicroVm,
                    allowed_egress_hosts: vec!["mcp.internal.net".to_string()],
                    token_budget_limit: 1_000,
                    require_human_approval: true,
                },
                "2026-12-17T18:00:00Z",
            )
            .unwrap();

        // 1. Egress allowlist blocking
        let (egress_exec, sb_after_egress) = store
            .execute_mcp_tool_call(
                tenant_a,
                sandbox.id,
                McpToolCallSpec {
                    tool_name: "http_fetch".to_string(),
                    target_host: "evil.example.org".to_string(),
                    estimated_tokens: 100,
                    human_approved: true,
                },
                "2026-12-17T18:01:00Z",
            )
            .unwrap();
        assert!(!egress_exec.allowed);
        assert!(egress_exec
            .denial_reason
            .as_deref()
            .unwrap()
            .contains("allowlisted"));
        assert_eq!(sb_after_egress.tokens_used, 0);

        // 2. Human approval gate
        let (approval_exec, sb_after_approval) = store
            .execute_mcp_tool_call(
                tenant_a,
                sandbox.id,
                McpToolCallSpec {
                    tool_name: "k8s_apply".to_string(),
                    target_host: "mcp.internal.net".to_string(),
                    estimated_tokens: 200,
                    human_approved: false,
                },
                "2026-12-17T18:02:00Z",
            )
            .unwrap();
        assert!(!approval_exec.allowed);
        assert!(approval_exec
            .denial_reason
            .as_deref()
            .unwrap()
            .contains("human approval"));
        assert_eq!(sb_after_approval.tokens_used, 0);

        // 3. Approved call within budget succeeds and consumes tokens
        let (ok_exec, sb_after_ok) = store
            .execute_mcp_tool_call(
                tenant_a,
                sandbox.id,
                McpToolCallSpec {
                    tool_name: "k8s_apply".to_string(),
                    target_host: "mcp.internal.net".to_string(),
                    estimated_tokens: 700,
                    human_approved: true,
                },
                "2026-12-17T18:03:00Z",
            )
            .unwrap();
        assert!(ok_exec.allowed);
        assert!(ok_exec.denial_reason.is_none());
        assert_eq!(sb_after_ok.tokens_used, 700);

        // 4. Token budget cap enforcement (700 + 400 > 1000)
        let (budget_exec, sb_after_budget) = store
            .execute_mcp_tool_call(
                tenant_a,
                sandbox.id,
                McpToolCallSpec {
                    tool_name: "k8s_apply".to_string(),
                    target_host: "mcp.internal.net".to_string(),
                    estimated_tokens: 400,
                    human_approved: true,
                },
                "2026-12-17T18:04:00Z",
            )
            .unwrap();
        assert!(!budget_exec.allowed);
        assert!(budget_exec
            .denial_reason
            .as_deref()
            .unwrap()
            .contains("token budget"));
        assert_eq!(sb_after_budget.tokens_used, 700);

        // 5. Tenant isolation: Tenant B cannot list or execute on Tenant A's sandbox
        assert!(store.list_agent_sandboxes(tenant_b).unwrap().is_empty());
        assert!(store
            .execute_mcp_tool_call(
                tenant_b,
                sandbox.id,
                McpToolCallSpec {
                    tool_name: "k8s_apply".to_string(),
                    target_host: "mcp.internal.net".to_string(),
                    estimated_tokens: 50,
                    human_approved: true,
                },
                "2026-12-17T18:05:00Z",
            )
            .is_err());

        // Also verify WasmIsolate creation
        let wasm_sb = store
            .create_agent_sandbox(
                NewAgentSandboxSpec {
                    tenant_id: tenant_b,
                    name: "wasm-runner".to_string(),
                    isolation: SandboxIsolation::WasmIsolate,
                    allowed_egress_hosts: vec!["api.internal.net".to_string()],
                    token_budget_limit: 500,
                    require_human_approval: false,
                },
                "2026-12-17T18:06:00Z",
            )
            .unwrap();
        assert_eq!(wasm_sb.isolation, SandboxIsolation::WasmIsolate);
        assert_eq!(store.list_agent_sandboxes(tenant_b).unwrap().len(), 1);
    }
}

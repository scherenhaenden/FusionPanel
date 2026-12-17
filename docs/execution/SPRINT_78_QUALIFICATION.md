# Sprint 78 Qualification — AI Agent Sandbox & MCP Tool Gateway

- **Scope**: Implements AI Agent Sandbox & MCP Tool Gateway with egress allowlist enforcement, token budget caps, human-in-the-loop approval gates, and tenant isolation in `crates/control-store/src/agent_sandbox.rs` and `crates/api/src/agent_sandbox.rs`:
  - Isolation modes (`SandboxIsolation::MicroVm`, `SandboxIsolation::WasmIsolate`).
  - Sandbox policy management (`AgentSandboxPolicy`, `create_agent_sandbox`, `list_agent_sandboxes`).
  - MCP tool gateway execution (`McpToolExecution`, `execute_mcp_tool_call`) enforcing egress allowlist, human approval gate, token budget cap, and tenant isolation.
- **Schema**: `user_version = 50` in `crates/control-store/src/lib.rs` (`agent_sandboxes`, `mcp_tool_executions`).
- **API Endpoints** (`Permission::TenantManageUsers`):
  - `GET /v1/ai/sandboxes`
  - `POST /v1/ai/sandboxes`
  - `POST /v1/ai/sandboxes/{id}/execute-tool`
- **Verification**:
  - `cargo fmt -p fusionpanel-control-store -p fusionpanel-api`
  - `cargo clippy --offline -p fusionpanel-control-store --all-targets -- -D warnings`
  - `cargo test --offline -p fusionpanel-control-store`

# Sprint 74 Qualification — eBPF Kernel Runtime Guardrails (LSM Syscall Blocking & L7 SPIFFE Network Policy)

- **Scope**: Implements eBPF kernel runtime guardrails for LSM syscall blocking and L7 SPIFFE network policy in `crates/control-store/src/ebpf_guard.rs` and `crates/api/src/ebpf_guard.rs`:
  - `EbpfPolicyMode` (`Audit`, `Enforce`) distinguishing audit-only logging (`blocked = false`) from active enforcement (`blocked = true`).
  - `EbpfRuntimePolicy` and `upsert_ebpf_policy` / `list_ebpf_policies` with per-tenant, per-workload policy isolation, blocked syscall lists, allowed `spiffe://` peer identities, and L7 allowed HTTP methods.
  - `EbpfBlockedEvent` and `record_ebpf_syscall_event` evaluating LSM syscall, SPIFFE peer identity, and L7 method guardrails.
- **Schema**: `user_version = 46` in `crates/control-store/src/lib.rs` (`ebpf_runtime_policies`, `ebpf_blocked_events`).
- **API Endpoints** (`Permission::TenantManageUsers`):
  - `GET /v1/ebpf/policies`
  - `POST /v1/ebpf/policies`
  - `POST /v1/ebpf/events`

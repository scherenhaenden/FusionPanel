# FusionPanel STRIDE Threat Model

## Scope & Trust Boundaries

FusionPanel separates an **unprivileged control plane** from **node-local execution planes** and a **narrowly scoped privileged Nginx helper**:

1. **External Untrusted Boundary (Internet -> `fusionpanel-api`)**: Browser clients (SvelteKit static bundle), CLI (`fusionpanel-cli`), CI/CD OIDC callers, and webhook producers.
2. **Control Plane (`fusionpanel-api` + `fusionpanel-control-store` / `fusionpanel-jobs`)**: Unprivileged HTTP/API server enforcing authentication, RBAC, tenant isolation, and epoch-fenced job state.
3. **Control-to-Node Boundary (`fusionpanel-api` <-> `fusionpanel-agent`)**: Default HTTP pull-based worker (`AgentMode::Http`) and HMAC-SHA256 signed heartbeats over TLS (outside loopback); legacy WebSocket mode requires explicit opt-in (`FUSIONPANEL_AGENT_MODE=legacy-ws`).
4. **Node-Local Privilege Boundary (`fusionpanel-agent` -> `fusionpanel-nginx-helper`)**: Unix domain socket (`/run/fusionpanel-nginx/nginx-helper.sock`) with bounded request/response sizes (`128 KiB` request, `4 KiB` response), `5s` I/O timeouts, and strict `Request::validate()` allowlists.

---

## Component Threat Analysis (STRIDE)

### 1. Control Plane (`fusionpanel-api`)

| Threat | Vector | Mitigation |
| --- | --- | --- |
| **Spoofing** | Forged session cookies, `fp_tok_` API tokens, or OIDC/WebAuthn assertions | Sessions verified via `IdentityStore::authenticate_session`; `fp_tok_` tokens hashed with SHA-256 and checked for expiry, IP allowlist, and rate limits (`ApiTokenGovernanceVerdict`); WebAuthn & OIDC callbacks verified server-side; MFA codes compared with `subtle::ConstantTimeEq`. |
| **Tampering** | Unknown JSON fields, mass assignment, or invalid resource IDs | Request structs use `#[serde(deny_unknown_fields)]`; domain IDs validated in `fusionpanel-domain`; state transitions audited in `/v1/audit`. |
| **Repudiation** | Unattributed administrative or destructive actions | Immutable audit log entries record actor, tenant, action, and timestamp (`GET /v1/audit`, `GET /v1/admin/audit`). |
| **Information Disclosure** | Secret leakage in API responses, error messages, or logs | Secrets redacted on read (`***redacted***`, `***abcd`, or omitted); `ErrorResponse` returns structured error codes without stack traces or internal DB details. |
| **Denial of Service** | Token brute-force or unbounded API payloads | Per-token rate limiting (`ApiTokenGovernanceVerdict::RateLimited`), bounded request bodies, and blocking DB work offloaded from Tokio async workers. |
| **Elevation of Privilege** | Horizontal/vertical RBAC bypass or admin-header spoofing | `require_website_permission` and `AccessControl::evaluate_principal` enforce `Permission` + `Scope` (`Global`, `Tenant`, `Site`); admin token requires valid `X-Tenant-Id` (`TENANT_CONTEXT_HEADER`) and verified tenant existence. |

### 2. Node Agent (`fusionpanel-agent`)

| Threat | Vector | Mitigation |
| --- | --- | --- |
| **Spoofing** | Rogue node impersonating a registered host | Node heartbeats signed with HMAC-SHA256 (`fusionpanel-node-heartbeat-v1\n{node}\n{timestamp}\n{nonce}\n`) using the node token; TLS required outside loopback. |
| **Tampering** | Arbitrary shell injection or unvalidated operation payloads | Operations use typed `fusionpanel_agent_protocol::Operation` variants validated via `Request::validate()`; `CommandExecutor` passes arguments as `Vec<String>` without shell interpolation. |
| **Repudiation** | Unclear execution outcome or missing node logs | Job logs and completion states are attributed to `node_id` and `claim_epoch` and persisted in `fusionpanel-jobs`. |
| **Information Disclosure** | Node environment secrets leaked in job logs or stdout/stderr | `node_jobs.rs` applies `redact_known_secrets` (stripping node tokens and `admin_token`); `CommandExecutor::redact_env` replaces sensitive env keys with `[REDACTED]`. |
| **Denial of Service** | Runaway child processes or memory exhaustion from command output | `CommandExecutor::execute` enforces per-command `timeout`, `kill_on_drop(true)`, and `MAX_OUTPUT_SIZE = 1 MiB` on stdout/stderr. |
| **Elevation of Privilege** | Agent executing unsupported or unconfigured host drivers | Capability-gated drivers (`v3v4_runtime`, `managed_paas_driver`, `mesh_federation_driver`) probe host binaries/paths before execution and fail closed with `capability_unavailable` when absent. |

### 3. Privileged Nginx Helper (`fusionpanel-nginx-helper`)

| Threat | Vector | Mitigation |
| --- | --- | --- |
| **Spoofing** | Unauthorized local process connecting to helper socket | Socket lives in `/run/fusionpanel-nginx/nginx-helper.sock` with restricted Unix filesystem permissions. |
| **Tampering** | Malicious Nginx config injection or path traversal | Helper accepts only typed `Operation` payloads (`SiteApply`, `SiteDelete`, `TlsApply`, `TlsDelete`) validated by `Request::validate()` and rendered via `NginxSiteAdapter`. |
| **Repudiation** | Silent reload or config failure | Helper returns structured `Response` correlated by `request_id` (`Uuid`) and `version: 1`, logging failures to stderr/journal. |
| **Information Disclosure** | Oversized or malformed RPC responses leaking memory | Strict `MAX_RPC_RESPONSE_BYTES = 4 KiB` and `read_bounded` framing; `#![forbid(unsafe_code)]` eliminates memory-corruption leaks. |
| **Denial of Service** | Slowloris or oversized payload on Unix socket | `MAX_RPC_REQUEST_BYTES = 128 KiB` cap and `RPC_IO_TIMEOUT = 5s` read/write timeouts. |
| **Elevation of Privilege** | Full root compromise from web/API tier | Control plane (`fusionpanel-api`) has zero host privileges; only `fusionpanel-nginx-helper` touches Nginx vhost/TLS paths, isolating privilege to a minimal binary. |

---

## Cross-Cutting Security Controls

### Multi-Tenant Isolation
- Every tenant-owned resource is scoped by `TenantId` (`Uuid`).
- Authorization checks (`website_authorization_context`, `require_website_permission`) bind the caller's `tenant_id` from their session, `fp_tok_` token record, or validated `TENANT_CONTEXT_HEADER` (admin token only).
- Cross-tenant resource references (foreign-resource checks in `wordpress.rs`, `telemetry.rs`, `websites.rs`) are rejected with `403 Forbidden` or `404 Not Found`.

### Epoch Fencing
- `fusionpanel-jobs` (`store.rs` and `postgres_store.rs`) maintains a monotonic `claim_epoch` integer on every job row.
- Claiming a job atomically increments `claim_epoch = claim_epoch + 1`.
- Log appends and job completions from a node agent supply `claim_epoch`; if `actual_epoch != expected_epoch`, the control plane fences out the stale worker with `409 Conflict`, preventing split-brain state overwrites after node lease expiry or reclaim.
- In PostgreSQL control-store deployments (`postgres_control.rs`), fenced leadership prevents concurrent control-plane writers from diverging.

### Secret Redaction & SHA-256 Hashing
- **Hashing**: `fp_tok_` API tokens, `fps_` object storage keys, PHP launch tokens, and OTel scrape tokens are stored as SHA-256 hex digests.
- **Redaction**:
  - `node_jobs::redact_known_secrets` scrubs node and admin tokens from streamed job logs.
  - `CommandExecutor::redact_env` masks sensitive environment variables as `[REDACTED]`.
  - List/read endpoints omit raw secrets or return masked forms (`***abcd` + `token_sha256` in `siem_forensics.rs`, `***redacted***` in `otel_ext.rs`, `launch_token_redacted: true` in `php_ext.rs`).

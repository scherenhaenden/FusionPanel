# Authentication, RBAC, and Secrets Guide

## 1. RBAC Model & Scopes (`modules/identity/src/rbac.rs`)

FusionPanel uses a principal-based RBAC model combining **Roles**, **Permissions**, and hierarchical **Scopes**.

### Scopes
| Scope Variant | Description | Matching Rules (`Scope::matches`) |
| --- | --- | --- |
| `Scope::Global` | Platform-wide administrative scope | Matches `Global`, `Tenant`, and `Site` |
| `Scope::Tenant { tenant_id }` | Organization/tenant boundary | Matches matching `Tenant` and any `Site` within that `tenant_id` |
| `Scope::Site { tenant_id, site_id }` | Single-site boundary | Matches only the exact `(tenant_id, site_id)` pair |

### Standard Role Templates (`RoleType`)
- `SuperAdmin`: Full `Permission` set across `Global` scope.
- `TenantAdmin`: Tenant-scoped management of sites, users, databases, backups, DNS, and mail.
- `SiteOperator`: Operational permissions (`site:read`, `site:update`, `site:deploy`, etc.) scoped to a tenant or site.
- `Viewer`: Read-only access (`tenant:read`, `site:read`, `system:audit_read`).
- `Custom`: Arbitrary subset of `Permission` values.

### Granular Permissions (`Permission`)
- **System**: `system:admin`, `system:audit_read`
- **Tenant**: `tenant:create`, `tenant:read`, `tenant:update`, `tenant:delete`, `tenant:manage_users`
- **Site**: `site:create`, `site:read`, `site:update`, `site:delete`, `site:deploy`
- **Data & Backups**: `database:manage`, `backup:create`, `backup:restore`
- **Networking & Mail**: `dns:manage`, `mail:manage`
- **Identity**: `session:revoke`, `user:manage`

---

## 2. Authentication Methods (`crates/api/src/audit_mfa.rs`, `websites.rs`)

### Interactive Sessions
- Authenticated via `Authorization: Bearer <session_id>` or HTTP session cookies (`extract_session_from_cookies`).
- Validated by `IdentityStore::authenticate_session(session_id, Utc::now())`.

### Multi-Factor Authentication (TOTP)
- Endpoints:
  - `GET /v1/auth/mfa` / `DELETE /v1/auth/mfa` — Check status or disable MFA.
  - `POST /v1/auth/mfa/enroll` — Generate TOTP secret and provisioning URI.
  - `POST /v1/auth/mfa/verify` — Verify 6-digit TOTP code using constant-time comparison (`subtle::ConstantTimeEq`).

### Passkeys / WebAuthn
- Endpoints:
  - `GET /v1/auth/webauthn/credentials` & `DELETE /v1/auth/webauthn/credentials/{id}`
  - `POST /v1/auth/webauthn/register/start` & `POST /v1/auth/webauthn/register/finish`
  - `POST /v1/auth/webauthn/login/start` & `POST /v1/auth/webauthn/login/finish`

### OIDC Single Sign-On & CI/CD Trust Bindings
- **User SSO**:
  - `GET/POST /v1/auth/oidc/providers`, `DELETE /v1/auth/oidc/providers/{id}`
  - `POST /v1/auth/oidc/login`, `POST /v1/auth/oidc/callback`
- **GitHub Actions OIDC Workload Trust (`cicd_ext.rs`)**:
  - `GET/POST /v1/cicd/oidc/bindings`, `DELETE /v1/cicd/oidc/bindings/{id}`
  - `GET/POST /v1/cicd/oidc/artifacts` — Requires an enabled OIDC trust binding matching `(repo, branch, oidc_subject)` before registering artifact digests.

### Scoped API Tokens (`fp_tok_`)
- Format: `fp_tok_<uuid_simple>` (e.g., generated in `mail.rs` / token management routes).
- **Storage**: Hashed with SHA-256 (`node_jobs::hash_token`) before lookup (`lookup_active_api_token_by_hash`).
- **Governance (`check_api_token_governance`)**: Enforces token expiration (`Expired`), client IP allowlists (`IpDenied`), and per-token rate limits (`RateLimited`).
- **Scope Enforcement (`scope_allows`)**: Evaluates `token_scopes` against the requested `Permission` (supports `*`, exact permission strings like `site:read`, and read aliases `read`, `sites:read`, `site:read`), in addition to the underlying user's `RoleBinding` evaluation.

---

## 3. Secret Encryption & Redaction

### Encryption at Rest (`modules/secrets/src/envelope_encryption.rs`)
- Uses **AES-256-GCM** envelope encryption:
  - 256-bit `Kek` (Key Encryption Key) wraps per-secret 256-bit `Dek` (Data Encryption Key).
  - Both `Kek` and `Dek` implement `Drop` with `zeroize::Zeroize` and redact `Debug` output (`Kek([REDACTED])`).

### Redaction Guarantees
| Subsystem | Secret Type | Storage / Wire Behavior |
| --- | --- | --- |
| **API Tokens** | `fp_tok_*` | Stored as SHA-256 hex digest; plaintext shown only on creation. |
| **Object Storage** | `fps_*` S3-compatible secret keys | Plaintext returned once on creation (`object_storage.rs`); never returned on list/get. |
| **SIEM Forensics** | Connector tokens | Stored/returned with `token_sha256` and suffix-masked `token_redacted` (`***abcd`). |
| **OTel / Telemetry** | Scrape tokens | Stored as SHA-256; returned as `***redacted***`. |
| **PHP / Webhooks** | Launch tokens & webhook secrets | Hashed with SHA-256; `launch_token_redacted: true` on session listing. |
| **Node Jobs & Agent** | Node tokens, admin token, env vars | `redact_known_secrets` and `CommandExecutor::redact_env` scrub secrets from logs and command environments. |

---

## 4. Input Validation Boundaries

1. **HTTP / JSON Boundary (`crates/api`)**:
   - Strict deserialization with `#[serde(deny_unknown_fields)]` on security, MFA, SSH hardening, and policy payloads.
   - Domain-type parsing (`Uuid`, `SessionId`, `TenantId`, `SiteId`, `sha256:<64-hex>` digest validation).
2. **Agent Protocol Boundary (`crates/agent-protocol`)**:
   - `Request::validate()` validates `version`, `request_id`, and typed `Operation` payloads before serialization and again on receipt.
3. **Host Execution Boundary (`crates/agent`, `fusionpanel-nginx-helper`)**:
   - No shell invocation (`sh -c`); arguments are passed as structured `Vec<String>`.
   - Unix socket RPC bounded to `128 KiB` request / `4 KiB` response with `5s` timeouts.

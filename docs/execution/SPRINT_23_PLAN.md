# Sprint 23 Plan — Passkeys, OIDC/SSO & API Governance

- **Status** · Planned / Ready for kickoff · 7 December 2026
- **Integration branch** · `sprint-23` from `master`
- **Related references** · [SPRINTS_21_30_PLAN.md](SPRINTS_21_30_PLAN.md) · [SPRINTS.md](SPRINTS.md) · [SEC-02](features/sec-02.md) · [SEC-03](features/sec-03.md) · [ADM-09](features/adm-09.md) · [ADM-10](features/adm-10.md)

Part of the [Sprints 21–30 delivery plan](SPRINTS_21_30_PLAN.md).

## Goal

Operators can enroll and sign in with WebAuthn/Passkeys or an external OIDC/SSO identity provider, and manage scoped API keys with per-key CIDR IP allowlists and rate limits enforced at the control-plane API gateway.

## Starting point and kickoff

- `modules/security/src/webauthn_store.rs` and `modules/identity/src/` (`rbac.rs`, `session.rs`, `storage.rs`) provide the existing identity, session, and TOTP MFA foundation from Sprint 9.
- `integration/security/src/` (`rate_limit.rs`, `route_limiter.rs`, `middleware.rs`) and `integration/identity/src/` (`routes.rs`, `extractors.rs`, `middleware.rs`) provide the Axum middleware and extractor baseline.
- `crates/api/src/audit_mfa.rs` handles MFA and audit endpoints; `frontend/src/views/Login/` and `frontend/src/views/Security/` host auth and token UI.

## Work items and branch ownership

All branches below start from `sprint-23` and all PRs target `sprint-23`.

| Work item | Branch and scope | Prerequisite | Estimate |
| --- | --- | --- | --- |
| 23.1 · WebAuthn Passkeys & OIDC/SSO Backend | `feat/sprint-23-webauthn-oidc` | Kickoff | 5 |
| 23.2 · Scoped API Keys, IP Allowlists & Rate Limiting | `feat/sprint-23-api-governance` | Kickoff | 3 |
| 23.3 · Passkey, SSO & API Key Governance UI | `feat/sprint-23-auth-ui` | 23.1 and 23.2 DTOs merged | 2 |
| 23.4 · Auth, SSO & API Governance E2E Fixture | `test/sprint-23-auth-e2e` | 23.1–23.3 merged | 3 |

### 23.1 · WebAuthn Passkeys & OIDC/SSO Backend

**Write paths:** `crates/api/src/audit_mfa.rs`, `crates/api/src/main.rs`, `crates/control-store/src/`, `modules/identity/src/`, `modules/security/src/webauthn_store.rs`, and `integration/identity/src/`.

- Implement WebAuthn/Passkeys registration (`/v1/auth/webauthn/register/*`) and assertion login (`/v1/auth/webauthn/login/*`) with challenge TTL, RP ID / origin validation, and credential counter/clone checks.
- Implement OIDC/OAuth2 Authorization Code + PKCE flow (`/v1/auth/oidc/providers`, `/v1/auth/oidc/login`, `/v1/auth/oidc/callback`) with encrypted client secrets, state/nonce verification, and role/tenant claim mapping.
- Emit tamper-evident audit log entries for passkey enrollment/revocation, OIDC provider changes, and SSO logins.
- **Unit acceptance:** WebAuthn challenge replay rejection, RP origin mismatch rejection, OIDC state/nonce/PKCE validation, unmapped/disallowed OIDC group denial, and audit recording. Run:
  `CARGO_BUILD_JOBS=2 cargo test --locked --offline -p fusionpanel-api -p fusionpanel-identity -p fusionpanel-control-store`

### 23.2 · Scoped API Keys, IP Allowlists & Rate Limiting

**Write paths:** `crates/api/src/audit_mfa.rs`, `crates/api/src/admin.rs`, `crates/control-store/src/`, and `integration/security/src/` (`rate_limit.rs`, `route_limiter.rs`, `middleware.rs`).

- Extend `fp_tok_` API key management with explicit expiration, scope narrowing, per-key IPv4/IPv6 CIDR allowlists, and configurable requests-per-minute/burst rate limits.
- Enforce CIDR allowlist checks (`403 Forbidden` with audit entry) and token-bucket rate limiting (`429 Too Many Requests` with `Retry-After` header) in Axum middleware before route handlers execute.
- **Unit acceptance:** CIDR allowlist match/reject (`403`), trusted proxy header handling, rate-limit `429` + `Retry-After`, expired/revoked key `401`, and scope enforcement. Run:
  `CARGO_BUILD_JOBS=2 cargo test --locked --offline -p fusionpanel-api`
  `CARGO_BUILD_JOBS=2 cargo test --locked --offline --manifest-path integration/security/Cargo.toml`

### 23.3 · Passkey, SSO & API Key Governance UI

**Write paths:** `frontend/src/views/Login/`, `frontend/src/views/Security/`, `frontend/src/views/Administration/`, `frontend/src/api/`, and `frontend/src/__tests__/`.

- Add `Sign in with Passkey` and configured OIDC/SSO buttons on `/login`.
- Add Passkey credential management (enroll, rename, revoke) and API key creation/editing with CIDR allowlist and rate-limit inputs in Security/Administration views.
- **Unit acceptance:** WebAuthn browser API mocking, CIDR validation, one-time token secret display, and role-gating tests. From `frontend/`, run:
  `CI=true npm test -- --runInBand`

### 23.4 · Auth, SSO & API Governance E2E Fixture

**Write paths:** `tests/e2e/identity/` and `tests/e2e/browser/`.

- Spin up a local mock OIDC IdP fixture and virtual WebAuthn authenticator (Playwright CDP `WebAuthn.enable`).
- Verify end-to-end Passkey enrollment + login, OIDC login + RBAC role mapping, API key CIDR `403` rejection from disallowed IP, and `429` rate-limit enforcement.

## Sprint integration and release gate

1. Advance 23.1 and 23.2 in parallel on `sprint-23`, then 23.3 and 23.4.
2. **Release gate:** Authenticate via Passkey and mock OIDC provider in browser E2E, enforce API key IP allowlist `403` and rate-limit `429` on live API, and confirm zero regressions in existing Sprint 9 RBAC/TOTP gates, then open `sprint-23` → `master`.

# Sprint 24 Plan — WAF, Brute-Force, SSH Hardening & SBOM/CVE Gates

- **Status** · Planned / Ready for kickoff · 7 December 2026
- **Integration branch** · `sprint-24` from `master`
- **Related references** · [SPRINTS_21_30_PLAN.md](SPRINTS_21_30_PLAN.md) · [SPRINTS.md](SPRINTS.md) · [SEC-05](features/sec-05.md)–[SEC-09](features/sec-09.md) · [SEC-14](features/sec-14.md) · [CTR-09](features/ctr-09.md) · [CTR-10](features/ctr-10.md)

Part of the [Sprints 21–30 delivery plan](SPRINTS_21_30_PLAN.md).

## Goal

An operator can enforce per-site ModSecurity WAF profiles, configure brute-force/bot jail policies, apply and safely roll back SSH hardening revisions, and block vulnerable container deployments using automated Trivy/Grype CVE and SBOM gates.

## Starting point and kickoff

- `modules/hosting/src/modsecurity_rules.rs` and `modules/security/src/` (`firewall.rs`, `jail.rs`, `jail_aggregator.rs`, `bot_jail.rs`, `ssh.rs`, `ssh_key_type_enforcer.rs`, `ssh_whitelist.rs`, `pci_dss_audit.rs`) contain domain primitives.
- `modules/app-catalog/src/scanner/` provides initial Trivy/Grype report parsing and severity gating primitives.
- `crates/api/src/audit_mfa.rs` and `crates/agent/src/security_driver.rs` handle Sprint 18 host security and secret rotation.
- Confirm availability of disposable Docker with Nginx+ModSecurity (or OWASP CRS fixture), Trivy/Grype CLI (or pinned scanner container), and a disposable Debian VM/container for SSH policy rollback testing.

## Work items and branch ownership

All branches below start from `sprint-24` and all PRs target `sprint-24`.

| Work item | Branch and scope | Prerequisite | Estimate |
| --- | --- | --- | --- |
| 24.1 · WAF Profiles & Brute-Force Protection | `feat/sprint-24-waf-bruteforce` | Kickoff | 4 |
| 24.2 · SSH Hardening Revisions & SBOM/CVE Gates | `feat/sprint-24-ssh-sbom-gates` | Kickoff | 4 |
| 24.3 · Security Posture, WAF & CVE Gate UI | `feat/sprint-24-security-ui` | 24.1 and 24.2 DTOs merged | 2 |
| 24.4 · WAF, SSH Rollback & CVE Gate E2E Fixture | `test/sprint-24-security-e2e` | 24.1–24.3 merged | 3 |

### 24.1 · WAF Profiles & Brute-Force Protection

**Write paths:** `crates/api/src/websites.rs`, `crates/api/src/audit_mfa.rs`, `crates/control-store/src/security.rs`, `crates/agent/src/security_driver.rs`, `modules/hosting/src/modsecurity_rules.rs`, and `modules/security/src/` (`jail.rs`, `bot_jail.rs`, `jail_aggregator.rs`).

- Wire per-site ModSecurity WAF modes (`Off`, `DetectionOnly`, `On`), OWASP CRS rule-set toggles, and custom rule exclusions with `nginx -t` validation and rollback.
- Wire brute-force & bot-jail policies (auth/SSH/mail/HTTP thresholds, ban duration, IP allowlist exemptions, and manual unban) in `crates/agent/src/security_driver.rs`.
- **Unit acceptance:** WAF rule rendering & syntax validation, exclusion validation, ban/unban state transitions, and allowlist exemption checks. Run:
  `CARGO_BUILD_JOBS=2 cargo test --locked --offline -p fusionpanel-api -p fusionpanel-control-store`
  `CARGO_BUILD_JOBS=2 cargo test --locked --offline --manifest-path modules/security/Cargo.toml`

### 24.2 · SSH Hardening Revisions & SBOM/CVE Gates

**Write paths:** `crates/api/src/containers.rs`, `crates/api/src/deployments.rs`, `crates/control-store/src/`, `crates/agent/src/security_driver.rs`, `crates/agent/src/container_driver.rs`, `modules/security/src/ssh*.rs`, and `modules/app-catalog/src/scanner/`.

- Implement versioned SSH hardening policies (disable password auth, enforce Ed25519/ECDSA key types, custom port, `AllowUsers`/CIDR whitelist) with `sshd -t` pre-flight, dead-man's timer / auto-rollback if operator confirmation is missed, and out-of-band lock prevention.
- Integrate Trivy/Grype image scanning and CycloneDX/SPDX SBOM generation into container/deployment admission (`modules/app-catalog/src/scanner/`): enforce configurable severity thresholds (e.g., block `CRITICAL` CVEs unless explicitly waived with audit trail) and persist SBOM artifacts per digest.
- **Unit acceptance:** `sshd_config` validation & rollback state machine, SSH key-type enforcement, Trivy/Grype JSON parsing, severity gate blocking vs. audited waiver, and SBOM persistence. Run:
  `CARGO_BUILD_JOBS=2 cargo test --locked --offline --manifest-path modules/app-catalog/Cargo.toml`
  `CARGO_BUILD_JOBS=2 cargo test --locked --offline --manifest-path crates/agent/Cargo.toml`

### 24.3 · Security Posture, WAF & CVE Gate UI

**Write paths:** `frontend/src/views/Security/`, `frontend/src/views/Websites/`, `frontend/src/views/Containers/`, `frontend/src/api/`, and `frontend/src/__tests__/`.

- Add WAF profile & blocked-request log viewer to Website settings.
- Add Brute-Force Jail status/unban table, SSH Hardening revision + confirm/rollback banner, and Container CVE/SBOM report drawer with policy gate status.
- **Unit acceptance:** WAF mode toggles, SSH confirmation countdown/rollback state, CVE severity badge & waiver confirmation, and RBAC `403` gating. From `frontend/`, run:
  `CI=true npm test -- --runInBand`

### 24.4 · WAF, SSH Rollback & CVE Gate E2E Fixture

**Write paths:** `tests/e2e/security/` and `tests/e2e/containers/`.

- Verify SQLi/XSS probe blocked (`403`) by Nginx+ModSecurity in `On` mode and logged in `DetectionOnly` mode.
- Verify critical-CVE fixture image is blocked at deployment admission and SBOM is stored for a clean image.
- Verify SSH hardening policy apply + simulated failed confirmation triggers automatic rollback to prior `sshd_config`.

## Sprint integration and release gate

1. Advance 24.1 and 24.2 in parallel on `sprint-24`, then 24.3 and 24.4.
2. **Release gate:** Block a simulated SQLi/XSS probe via WAF, block a critical-CVE container deployment while generating an SBOM for a clean image, and verify SSH policy rollback safety, then open `sprint-24` → `master`.

# FusionPanel delivery plan for Sprints 21–30

Planning checkpoint · 5 December 2026 · Europe/Berlin

This plan extends the [Sprints 11–20 delivery plan](SPRINTS_11_20_PLAN.md) and [roadmap](SPRINTS.md) to cover the remaining capabilities in the [readiness catalog](READINESS_CATALOG_2026-11-17.md).

> **Owner Priority Directive:** All PHP-related features (`HOST-01`, `HOST-05`, `DB-07` phpMyAdmin, `php_pool`, `fpm_profiler`, PHP versions/extensions) are assigned **Priority 20 (lowest / deferred)** and isolated in **Sprint 30** so they never block core infrastructure, containers, security, observability, backups, or multi-node delivery.

---

## Roadmap & Priority Summary (Sprints 21–30)

| Sprint | Operator Outcome | Priority | Depends On | Key Catalog Features | Estimate |
| --- | --- | --- | --- | --- | --- |
| **21** | Deploy curated App Catalog templates plus Node.js & Python runtimes | P2 | 13, 14 | `HOST-03`, `CTR-03`, `CTR-04`, `CTR-08` | 13 |
| **22** | Manage wildcard TLS, HSTS/redirects, FastCGI/Redis caching & CDN hooks | P2 | 4, 14 | `HOST-07`, `HOST-08`, `HOST-09`, `HOST-10`, `HOST-17` | 13 |
| **23** | Sign in with Passkeys/WebAuthn & OIDC/SSO and enforce API key IP/rate limits | P2 | 9, 20 | `SEC-02`, `SEC-03`, `ADM-09`, `ADM-10` | 13 |
| **24** | Enforce WAF, brute-force protection, SSH hardening & container CVE/SBOM gates | P2 | 13, 18 | `SEC-05`–`SEC-09`, `SEC-14`, `CTR-09`, `CTR-10` | 13 |
| **25** | Inspect metrics history, per-site/container telemetry, status page & incident routing | P2 | 10, 13 | `OBS-02`, `OBS-04`, `OBS-05`, `OBS-07`, `OBS-10`–`OBS-15` | 13 |
| **26** | Run encrypted Restic snapshots to SFTP/B2/GCS and verify restore confidence | P2 | 6, 16 | `BAK-04`–`BAK-07`, `BAK-12`–`BAK-15` | 13 |
| **27** | Browse DB schemas safely, enable DNSSEC/templates & antispam/relay/webmail | P3 | 5, 7, 11 | `DB-05`, `DB-06`, `NET-02`, `NET-03`, `NET-05`, `NET-08`–`NET-10` | 13 |
| **28** | Operate reseller hierarchy, white-label UI, Web SSH/systemd, IaC & care reports | P3 | 9, 18, 20 | `ADM-01`–`ADM-03`, `ADM-06`, `ADM-07`, `ADM-13`–`ADM-15` | 13 |
| **29** | Execute HestiaCP/cPanel/Plesk migrations, HA control plane & container autoscaling | P3 | 17, 19, 20 | `MIG-03`–`MIG-07`, `MIG-09`–`MIG-12`, `NODE-12`, `CTR-13` | 16 |
| **30** | **PHP Management & Legacy PHP Tooling (Optional / Deferred)** | **P20 (Lowest)** | 3, 5, 20 | `HOST-01`, `HOST-05`, `DB-07` (`php_pool`, `fpm_profiler`) | 13 |

---

## Sprint 21 · App Catalog, Node.js & Python Hosting
- **Detailed plan:** [SPRINT_21_PLAN.md](SPRINT_21_PLAN.md)
- **Scope:** Curated one-click app templates from `modules/app-catalog/`, private/public registry image update detection, and managed Node.js/Python runtime reverse-proxy templates (zero PHP).
- **Branches:** `feat/sprint-21-app-catalog-api`, `feat/sprint-21-node-python-runtimes`, `feat/sprint-21-catalog-ui`, `test/sprint-21-catalog-e2e`.
- **Release gate:** Deploy one catalog template and one pinned Node.js/Python app behind Nginx/TLS, verify health, update detection, and clean removal.

## Sprint 22 · Advanced TLS, Caching & Edge Controls
- **Detailed plan:** [SPRINT_22_PLAN.md](SPRINT_22_PLAN.md)
- **Scope:** DNS-01 wildcard certificates, HTTP→HTTPS / canonical redirects, HSTS policies, FastCGI & Redis cache toggles, and CDN purge/integration hooks.
- **Branches:** `feat/sprint-22-wildcard-tls`, `feat/sprint-22-cache-redirects`, `feat/sprint-22-edge-ui`, `test/sprint-22-edge-e2e`.
- **Release gate:** Issue a wildcard cert against a disposable DNS fixture, verify HSTS/redirect headers and cache hit/purge behavior.

## Sprint 23 · Passkeys, OIDC/SSO & API Governance
- **Detailed plan:** [SPRINT_23_PLAN.md](SPRINT_23_PLAN.md)
- **Scope:** WebAuthn/Passkeys enrollment & sign-in, external OIDC/OAuth SSO provider binding, scoped API key lifecycle, per-key IP allowlists, and rate limiting.
- **Branches:** `feat/sprint-23-webauthn-oidc`, `feat/sprint-23-api-governance`, `feat/sprint-23-auth-ui`, `test/sprint-23-auth-e2e`.
- **Release gate:** Authenticate via Passkey and mock OIDC provider, enforce IP allowlist `403` and rate-limit `429` on API keys.

## Sprint 24 · WAF, Brute-Force, SSH Hardening & SBOM/CVE Gates
- **Detailed plan:** [SPRINT_24_PLAN.md](SPRINT_24_PLAN.md)
- **Scope:** ModSecurity/WAF rule profiles, fail2ban/brute-force protection, SSH hardening policy revisions, and Trivy/Grype CVE/SBOM deployment gates (`modules/app-catalog/src/scanner/`).
- **Branches:** `feat/sprint-24-waf-bruteforce`, `feat/sprint-24-ssh-sbom-gates`, `feat/sprint-24-security-ui`, `test/sprint-24-security-e2e`.
- **Release gate:** Block a simulated SQLi/XSS probe via WAF, block critical-CVE container deployment, and verify SSH policy rollback safety.

## Sprint 25 · Full Observability, Diagnostics & Public Status Page
- **Scope:** Long-term metrics history, per-site & per-container resource breakdown, TCP/ping checks, PagerDuty/Slack alert connectors, automated recovery hooks, system diagnostics bundle, and public status page.
- **Branches:** `feat/sprint-25-telemetry-history`, `feat/sprint-25-incident-integrations`, `feat/sprint-25-status-page-ui`, `test/sprint-25-obs-e2e`.
- **Release gate:** Trigger a real TCP/HTTP incident, verify Slack/PagerDuty webhook payload, auto-recovery action, and public status page state transition.

## Sprint 26 · Multi-Destination Backups & Restic Encryption
- **Scope:** Encrypted Restic snapshot driver, SFTP/FTPS, Backblaze B2 & GCS destination drivers (`modules/backup-destinations/`), pre-update automatic backups, cross-domain restore, and restore confidence dashboard.
- **Branches:** `feat/sprint-26-restic-encryption`, `feat/sprint-26-destinations-drivers`, `feat/sprint-26-backup-confidence-ui`, `test/sprint-26-restic-e2e`.
- **Release gate:** Run an encrypted Restic backup to SFTP/MinIO, verify checksums, and restore to a different domain without touching source state.

## Sprint 27 · DB Explorer, DNSSEC & Mail Extensions
- **Scope:** Read-only SQL browser & schema explorer (PostgreSQL/MariaDB), DNSSEC key rollover & zone templates, plus Rspamd antispam, SMTP relay, mail logs, and webmail integration.
- **Branches:** `feat/sprint-27-db-explorer`, `feat/sprint-27-dnssec-templates`, `feat/sprint-27-mail-antispam-relay`, `test/sprint-27-net-db-e2e`.
- **Release gate:** Inspect schema safely with tenant isolation, sign a DNS zone with DNSSEC, and verify Rspamd/SMTP relay routing.

## Sprint 28 · Resellers, White-Label, Web SSH/Systemd & IaC
- **Scope:** Multi-tier reseller hierarchy, white-label branding, restricted Web SSH terminal, systemd service & OS update manager, Terraform/IaC export, care plans, and monthly client reports.
- **Branches:** `feat/sprint-28-reseller-whitelabel`, `feat/sprint-28-webssh-systemd-iac`, `feat/sprint-28-admin-ui`, `test/sprint-28-admin-e2e`.
- **Release gate:** Verify reseller tenant isolation, systemd service restart/status, and deterministic IaC export/apply.

## Sprint 29 · Multi-Panel Migrations & HA Control Plane
- **Scope:** HestiaCP, cPanel, and Plesk import profiles (`modules/migration/`), SSH/exporter-based migration, same-server & whole-server rollback, DNS/mail migration, HA control plane (`NODE-12`), and horizontal container autoscaling (`CTR-13`).
- **Branches:** `feat/sprint-29-panel-importers`, `feat/sprint-29-ha-autoscaling`, `feat/sprint-29-migration-ui`, `test/sprint-29-ha-mig-e2e`.
- **Release gate:** Rehearse an import + cutover + rollback from a synthetic HestiaCP/cPanel export and verify HA control-plane failover.

## Sprint 30 · PHP Management & Legacy PHP Tooling *(Priority 20 — Deferred)*
- **Status:** Explicitly **deprioritized (Priority 20)** per project owner direction. Only execute after Sprints 11–29 or if explicitly requested.
- **Scope:** Multi-version PHP-FPM pool management (`HOST-01`, `HOST-05`, `php_pool`, `fpm_profiler`), PHP extensions, and protected phpMyAdmin access (`DB-07`).
- **Branches:** `feat/sprint-30-php-fpm-pools`, `feat/sprint-30-php-ui`, `test/sprint-30-php-e2e`.
- **Release gate:** Provision an isolated per-site PHP-FPM pool, serve a dynamic PHP probe over Nginx FastCGI, and verify tenant pool isolation.

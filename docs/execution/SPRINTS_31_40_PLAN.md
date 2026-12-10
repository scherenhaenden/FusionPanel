# FusionPanel delivery plan for Sprints 31–40

Planning checkpoint · 7 December 2026 · Europe/Berlin

This plan extends the [Sprints 21–30 delivery plan](SPRINTS_21_30_PLAN.md) and [roadmap](SPRINTS.md) to complete all remaining capabilities in the [readiness catalog](READINESS_CATALOG_2026-11-17.md) (`DEP`, `WP`, `NODE`, `HOST`, `CTR`, `SEC`, `MIG`, `OBS`, `ADM`, `DB`) and qualify FusionPanel for Enterprise General Availability (GA).

> **Status Update (10 December 2026):** Sprints 31–40 are **DONE** on `master`, with all 162 readiness catalog features closed across `C/I/E/X` gates (100%) and Enterprise GA `1.0.0` qualification gates (soak benchmark, multi-region DR drill, security regression sweep, and GA sign-off) verified.

> **Priority & Scope Directive:** Sprints 31–40 assume core infrastructure, security, observability, backups, multi-node, and migrations (Sprints 1–29) are landed. Legacy PHP management (`HOST-01`, `HOST-05`, `DB-07`) remains isolated in Sprint 30 (Priority 20) and never blocks Sprints 31–40.

---

## Roadmap & Priority Summary (Sprints 31–40)

| Sprint | Operator Outcome | Priority | Depends On | Key Catalog Features | Estimate |
| --- | --- | --- | --- | --- | --- |
| **31** | Deploy via Git push/webhooks, multi-language builds, preview envs & two-person approval | P2 | 14, 21, 23 | `DEP-01`–`DEP-03`, `DEP-05`, `DEP-06`, `DEP-08`, `DEP-09`, `DEP-11`, `DEP-12` | 16 |
| **32** | Enforce OS disk quotas, bandwidth limits, per-user isolation & edge image optimization | P2 | 3, 8, 22, 24 | `HOST-13`, `HOST-14`, `HOST-16`, `SEC-10` | 13 |
| **33** | Move/copy sites across nodes, place workloads by load & unify site+DB LIFO provisioning | P2 | 5, 17, 29 | `NODE-07`, `NODE-08`, `NODE-09`, `HOST-15`, `DB-09` | 13 |
| **34** | Run multi-container Compose stacks, GPU passthrough & idle container sleep/wake | P3 | 13, 21, 25 | `CTR-02`, `CTR-07`, `CTR-12` | 13 |
| **35** | Operate WordPress fleets with staging push, CVE scan, core repair & Redis cache | P3 | 15, 22, 26 | `WP-02`–`WP-12` | 13 |
| **36** | Verify tamper-evident audit logs, SLSA release provenance, CSP & AGPL compliance | P2 | 9, 20, 24 | `SEC-13`, `SEC-16`, `SEC-17`, `NODE-15` | 13 |
| **37** | Discover & import CloudPanel SQLite hosts with zero-downtime cutover automation | P3 | 19, 29 | `MIG-01`, `MIG-02`, `MIG-08`, `MIG-12` | 13 |
| **38** | Stream live network traffic, Prometheus federation & OpenTelemetry traces/metrics | P2 | 10, 25 | `OBS-03`, `OBS-08` | 13 |
| **39** | Consume versioned OpenAPI 3.1 contract, typed SDKs & native Terraform provider | P2 | 23, 28 | `NODE-13`, `ADM-08`, `ADM-13` | 13 |
| **40** | Pass Enterprise GA qualification, multi-region DR drill & full 162-feature closure | P1 | 31–39 | All 162 catalog features closure & GA RC | 16 |

---

## Sprint 31 · Git-Native CI/CD, Preview Environments & Two-Person Approvals
- **Scope:** Git push-to-deploy and signed webhook receivers (`DEP-01`, `DEP-02`), Nixpacks/Buildpacks multi-language builds (`DEP-03`), ephemeral per-commit preview environments (`DEP-05`), staging promotion (`DEP-06`), scheduled deployment windows (`DEP-08`), two-person production approval gates (`DEP-09`), build failure diagnostics (`DEP-11`), and GitHub Actions OIDC/artifact integration (`DEP-12`).
- **Branches:** `feat/sprint-31-git-webhooks-builds`, `feat/sprint-31-preview-approvals`, `feat/sprint-31-cicd-ui`, `test/sprint-31-cicd-e2e`.
- **Release gate:** Push a commit to a local Git fixture, trigger a multi-language build into a preview URL, require second-operator approval before promoting to production, and verify scheduled deploy + failure diagnostics.

## Sprint 32 · OS Resource Quotas, Bandwidth Limits & Per-User Isolation
- **Scope:** Filesystem quota enforcement (`HOST-13`, `quota`/`xfs_quota` or loop-backed tenant roots), Nginx/tc bandwidth shaping (`HOST-14`), per-tenant OS user/systemd/AppArmor isolation (`SEC-10`), and on-the-fly WebP/AVIF/Brotli edge image optimization (`HOST-16`).
- **Branches:** `feat/sprint-32-quotas-bandwidth`, `feat/sprint-32-user-isolation-imgopt`, `feat/sprint-32-limits-ui`, `test/sprint-32-isolation-e2e`.
- **Release gate:** Enforce a hard disk quota write failure (`EDQUOT`) and bandwidth cap in a disposable VM, verify cross-tenant process/filesystem isolation under `SEC-10`, and serve negotiated WebP/Brotli assets.

## Sprint 33 · Multi-Node Workload Mobility, Load-Aware Placement & LIFO Compensation
- **Scope:** Live/staged site + DB move and copy between nodes (`NODE-07`), scheduler scoring & load-aware placement (`NODE-08`), strict LIFO rollback compensation on partial multi-resource failures (`NODE-09`, `HOST-15`), and unified atomic site + database provisioning (`DB-09`).
- **Branches:** `feat/sprint-33-node-mobility`, `feat/sprint-33-placement-lifo`, `feat/sprint-33-mobility-ui`, `test/sprint-33-mobility-e2e`.
- **Release gate:** Move a live site and its database from Node A to Node B with zero data loss, verify load-aware placement selects the lower-load node, and inject a mid-flight failure to prove complete LIFO compensation.

## Sprint 34 · Compose Stacks, GPU Passthrough & Idle Container Sleep/Wake
- **Scope:** Multi-service Docker Compose stack lifecycle with isolated networks/volumes (`CTR-02`), NVIDIA/GPU device passthrough & VRAM reporting (`CTR-07`), and HTTP-proxy-triggered idle container scale-to-zero sleep/wake (`CTR-12`).
- **Branches:** `feat/sprint-34-compose-stacks`, `feat/sprint-34-gpu-sleep-wake`, `feat/sprint-34-containers-adv-ui`, `test/sprint-34-containers-adv-e2e`.
- **Release gate:** Deploy a multi-container Compose stack, verify idle sleep after inactivity and sub-second wake on incoming HTTP request, and validate GPU passthrough device capability checks (with mock/real device fixture).

## Sprint 35 · WordPress Fleet Operations, Staging Push & Diagnostics
- **Scope:** WordPress plugin/theme lifecycle & safe auto-updates (`WP-02`–`WP-04`), one-click WP staging & selective production push (`WP-05`), WPScan/vulnerability advisory checks (`WP-06`), core checksum repair (`WP-07`), plugin failure isolation (`WP-08`), URL-rewriting restore (`WP-09`), Redis object cache (`WP-10`), WP hardening (`WP-11`), and multi-site fleet view (`WP-12`).
- **Branches:** `feat/sprint-35-wp-staging-repair`, `feat/sprint-35-wp-fleet-hardening`, `feat/sprint-35-wp-fleet-ui`, `test/sprint-35-wp-fleet-e2e`.
- **Release gate:** Clone a WordPress site to staging, push changes back to production, repair a corrupted core file, restore to a new domain with URL rewrite, and verify Redis object cache hit behavior.

## Sprint 36 · Tamper-Evident Audit, Supply-Chain Provenance & CSP Controls
- **Scope:** Cryptographic hash-chained audit log with external WORM/syslog export & integrity verifier (`SEC-13`), per-site Content Security Policy builder & violation reporting (`SEC-16`), SLSA/cosign-verified panel & agent release provenance (`SEC-17`), and automated AGPL-3.0 source/license compliance bundle (`NODE-15`).
- **Branches:** `feat/sprint-36-audit-chain-csp`, `feat/sprint-36-provenance-agpl`, `feat/sprint-36-compliance-ui`, `test/sprint-36-compliance-e2e`.
- **Release gate:** Detect a tampered audit row via CLI/API verifier, enforce a signed release provenance check during update preflight, capture a CSP violation report, and generate a passing AGPL source compliance bundle.

## Sprint 37 · CloudPanel Discovery/Import & Zero-Downtime Cutover Automation
- **Scope:** Read-only CloudPanel SQLite discovery (`MIG-02`), full CloudPanel site/DB/TLS/cron importer (`MIG-01`), deterministic migration dry-run diffing (`MIG-08`), and orchestrated low-downtime DNS/proxy cutover with automated pre-cutover sync (`MIG-12`).
- **Branches:** `feat/sprint-37-cloudpanel-importer`, `feat/sprint-37-cutover-orchestrator`, `feat/sprint-37-cloudpanel-ui`, `test/sprint-37-cloudpanel-e2e`.
- **Release gate:** Discover and dry-run import a synthetic CloudPanel SQLite + vhost/DB fixture, execute low-downtime cutover with traffic verification, and confirm clean rollback if post-cutover health fails.

## Sprint 38 · OpenTelemetry, Prometheus Federation & Live Network Telemetry
- **Scope:** Real-time per-interface and per-vhost network traffic streaming (`OBS-03`), hardened `/metrics` Prometheus scrape endpoint with bearer auth & federation labels (`OBS-08`), and optional OpenTelemetry OTLP trace/metric export across `fusionpanel-api` and `fusionpanel-agent`.
- **Branches:** `feat/sprint-38-live-net-telemetry`, `feat/sprint-38-prom-otel`, `feat/sprint-38-telemetry-ui`, `test/sprint-38-telemetry-e2e`.
- **Release gate:** Scrape authenticated Prometheus metrics, stream live traffic deltas in the Dashboard UI, and verify OTLP trace context propagation from API request to agent job execution.

## Sprint 39 · OpenAPI 3.1 Contract, Typed SDKs & Terraform Provider
- **Scope:** Generated & CI-enforced OpenAPI 3.1 specification (`NODE-13`, `ADM-08`), auto-generated typed client SDKs (TypeScript, Rust, Python), and an official Terraform provider (`ADM-13`) covering nodes, websites, DNS zones, databases, containers, and RBAC resources.
- **Branches:** `feat/sprint-39-openapi-contract`, `feat/sprint-39-sdks-terraform`, `docs/sprint-39-api-sdk-docs`, `test/sprint-39-iac-e2e`.
- **Release gate:** Verify zero drift between Axum routes and `openapi.json` in CI, run `terraform plan`/`apply`/`destroy` against a live FusionPanel instance, and pass SDK smoke tests.

## Sprint 40 · Enterprise GA Qualification, Multi-Region DR Drill & 162-Feature Closure
- **Scope:** Full-system scale/soak benchmarks, multi-region backup + HA control-plane disaster recovery drill, security penetration/regression sweep, and final `C/I/E/X` closure audit across all 162 rows in the [readiness catalog](READINESS_CATALOG_2026-11-17.md).
- **Branches:** `test/sprint-40-dr-soak`, `docs/sprint-40-ga-closure`, `chore/sprint-40-ga-release`.
- **Release gate:** Complete end-to-end DR recovery from encrypted off-site backups onto fresh Debian nodes, achieve 100% green CI + release matrix + security/compliance sign-off, and tag `1.0.0` GA.

# FusionPanel Post-GA Delivery Plan: Sprints 41–50 (`v1.1` → `v2.0`)

Planning checkpoint · 10 December 2026 · Europe/Berlin

This plan extends [Sprints 31–40](SPRINTS_31_40_PLAN.md) and [SPRINTS.md](SPRINTS.md) after closing all 162 catalog capabilities and `1.0.0` GA sign-off.

> **Why Sprints 41–50 (and NOT 41–70):** A codebase audit at `master` (`787f6ab`) shows that Sprints 22–40 delivered complete Control Plane APIs, SQLite schemas, config renderers, and React UIs, while the highest-leverage remaining gaps are **real OS/host-level `fusionpanel-agent` drivers**, **real-time WebSocket/SSE UX & bundle splitting**, **CLI/packaging distribution**, and **true cloud-scale multi-region persistence (PostgreSQL + mTLS WAN mesh)**. Ten focused sprints cleanly cover every real engineering gap through `v2.0.0` without padding the roadmap to Sprint 70.

---

## Roadmap & Priority Summary (Sprints 41–50)

### Phase A · Sprints 41–45 (`v1.1`–`v1.5` — Host Agent Parity, Real-Time UX & Distribution)

| Sprint | Operator Outcome | Priority | Depends On | Key Engineering Scope | Estimate |
| --- | --- | --- | --- | --- | --- |
| **41** | Execute real host WAF, fail2ban, disk quotas, `tc` bandwidth & AppArmor isolation via Agent | P1 | 24, 32, 36 | `agent-protocol` v2 envelopes + `crates/agent` drivers (`quota`/`xfs_quota`, `tc htb`, `apparmor_parser`, ModSecurity/fail2ban, CSP/Nginx edge) | 16 |
| **42** | Execute real host Restic backups, DNSSEC/Rspamd, PHP-FPM pools & WP-CLI/Redis ops via Agent | P1 | 26, 27, 30, 35 | `crates/agent` Restic CLI + SFTP/B2/GCS runner, `dnssec-signzone`/Rspamd sync, PHP-FPM socket reload & WP-CLI/Redis driver | 16 |
| **43** | Execute real Nixpacks/Git builds, Compose/GPU/sleep-wake proxy, live migrations & OTLP agent | P1 | 29, 31, 34, 37, 38 | `crates/agent` Nixpacks/Buildpacks runner, Docker Compose/NVIDIA CDI/proxy wake daemon, SSH/CloudPanel importer & `/proc/net/dev` + OTLP exporter | 16 |
| **44** | Stream live Web SSH/build/network feeds, code-split frontend (`<300 kB`), white-label & i18n | P2 | 28, 31, 38, 43 | Axum WebSocket/SSE transport, PTY Web SSH, Vite lazy route splitting, runtime white-label CSS tokens & EN/ES/DE i18n | 13 |
| **45** | Ship full `fusionpanel-cli`, signed `.deb`/APT repo (Debian 12/13 & Ubuntu 24.04) & VM E2E matrix | P1 | 41–44 | `crates/cli` full subcommands (`sites`, `backups`, `ha`, `migrations`, `audit-verify`, `ga-drill`), cosign/SLSA release CI & Playwright/Docker E2E | 13 |

### Phase B · Sprints 46–50 (`v2.0` — Cloud-Scale HA, Monetization & Ecosystem)

| Sprint | Operator Outcome | Priority | Depends On | Key Engineering Scope | Estimate |
| --- | --- | --- | --- | --- | --- |
| **46** | Run active-active Control Plane on PostgreSQL with zero-downtime migration & mTLS WAN mesh | P1 | 29, 45 | Optional PostgreSQL `ControlStore` backend, online SQLite → PG migrator, mTLS + WireGuard WAN agent mesh & real leader election | 16 |
| **47** | Automate usage metering, invoicing & reseller billing tied to quotas and care plans | P2 | 28, 32, 46 | Metering collector (sites/DB/disk/bandwidth/GPU), plan pricing, Stripe/webhook billing adapter, suspension grace & PDF/CSV invoices | 13 |
| **48** | Deploy workloads to optional K3s/Kubernetes clusters alongside Docker/Podman | P3 | 33, 34, 46 | K8s/K3s cluster registration, Helm/manifest deployment driver, Ingress/cert-manager sync & unified container/pod observability | 13 |
| **49** | Extend FusionPanel via sandboxed WASM/webhook plugins & external App Catalog feeds | P3 | 21, 39, 44 | Signed plugin manifest & WASM/webhook hook runtime, custom OCI/Git App Catalog registries & UI extension slots | 13 |
| **50** | Qualify `v2.0.0` with chaos testing, live multi-node failover & external security audit sign-off | P1 | 46–49 | Multi-node chaos/packet-loss/failover drills, Dependabot/cargo-audit zero-vuln sweep, public benchmarks & `v2.0.0` signed release | 16 |

---

## Sprint Details & Release Gates

### Sprint 41 · Agent Protocol v2 & Host Drivers I (Security, Quotas & Isolation)
- **Scope:** Extend `crates/agent-protocol` with typed envelopes for Sprint 22/24/32/36 operations; implement real OS drivers in `crates/agent` for `xfs_quota`/`setquota`, `tc htb` + Nginx `limit_rate`, `systemd` slice + AppArmor profile enforcement, ModSecurity/fail2ban rules, and CSP/edge optimization headers.
- **Release gate:** Enforce real disk quota (`EDQUOT`) and bandwidth cap in a disposable privileged Linux container, verify AppArmor/slice isolation, and confirm rollback on invalid config.

### Sprint 42 · Host Drivers II (Backups, DNSSEC/Mail, PHP-FPM & WordPress)
- **Scope:** Implement `crates/agent` execution drivers for encrypted `restic` snapshots/restores (SFTP/B2/GCS/S3), `dnssec-signzone`/PowerDNS/BIND9 DNSSEC rollover, Rspamd/Postfix relay config sync, per-site PHP-FPM pool reload + Nginx FastCGI wiring, and WP-CLI staging/checksum-repair/Redis cache toggles.
- **Release gate:** Run a real encrypted Restic snapshot + cross-domain restore, sign a live BIND9 zone with DNSSEC, and serve a live PHP-FPM probe isolated to its tenant user.

### Sprint 43 · Host Drivers III (CI/CD Builds, Compose/GPU/Wake, Migrations & OTLP)
- **Scope:** Implement `crates/agent` runners for Git clone + Nixpacks/Buildpacks builds, Docker Compose stack orchestration + NVIDIA device/VRAM probing + HTTP wake reverse-proxy listener, live SSH/CloudPanel SQLite extraction, and `/proc/net/dev` + OTLP span/metric export.
- **Release gate:** Trigger a real Git webhook build into a running preview container, sleep and wake a Compose service via HTTP, and verify OTLP traceparent continuity from API to agent job.

### Sprint 44 · Real-Time Streaming UX, Bundle Code-Splitting, White-Label & i18n
- **Scope:** Replace polling with WebSocket/SSE streams for Web SSH PTY, live CI/CD build logs, and real-time network traffic; code-split `frontend/` views with `React.lazy` so no production JS chunk exceeds `300 kB`; apply runtime white-label CSS variables from `/v1/admin/whitelabel`; add EN/ES/DE localization.
- **Release gate:** Verify live interactive Web SSH + streaming build logs in Playwright, confirm `vite build` emits zero chunk-size warnings, and verify white-label branding persists across login/dashboard.

### Sprint 45 · Operator CLI Parity, Signed Packaging & Real E2E Matrix
- **Scope:** Expand `crates/cli` (`fusionpanel-cli`) with full operator commands (`sites`, `backups`, `ha`, `migrations`, `audit-verify`, `ga-drill`, `iac export`); publish signed `.deb` packages and APT repository metadata for Debian 12/13 & Ubuntu 24.04 LTS with cosign/SLSA CI attestation; expand Playwright + Docker E2E suites across Sprints 21–40.
- **Release gate:** Clean-install the signed `.deb` on fresh Debian 12 and Ubuntu 24.04 containers, verify `systemd` startup + CLI workflows + Playwright E2E pass 100%.

### Sprint 46 · PostgreSQL Control Plane & mTLS WAN Agent Mesh
- **Scope:** Introduce a dual-backend `ControlStore` trait supporting both SQLite (single-node default) and PostgreSQL (multi-region HA), an online zero-downtime SQLite → PostgreSQL migrator, and mutual-TLS + WireGuard WAN enrollment for remote agents with real Raft/advisory-lock leader election.
- **Release gate:** Migrate a live populated SQLite panel to PostgreSQL with zero data loss, kill the primary API replica, and verify automatic follower promotion and remote mTLS agent reconnection.

### Sprint 47 · Usage Metering, Billing & Reseller Subscriptions
- **Scope:** Aggregate tenant/reseller usage (sites, DBs, disk GB, bandwidth GB, GPU hours, care plans), expose pricing/subscription APIs, integrate Stripe/generic billing webhooks with idempotent invoice generation, grace-period auto-suspension, and downloadable PDF/CSV invoices.
- **Release gate:** Simulate a billing cycle from usage ingestion → invoice generation → failed-payment grace notice → suspension → payment recovery reactivation with full audit trail.

### Sprint 48 · Optional Kubernetes / K3s Workload Target
- **Scope:** Allow operators to register K3s/Kubernetes clusters as workload targets alongside Docker/Podman, deploy catalog apps/containers as Deployments + Services + Ingress, sync TLS certificates, and surface pod logs/metrics/autoscaling in the unified Containers view.
- **Release gate:** Deploy, scale, inspect logs, and cleanly delete a workload on an ephemeral K3s cluster through the unified FusionPanel API/UI.

### Sprint 49 · Sandboxed Plugin Runtime & External Catalog Feeds
- **Scope:** Define a signed plugin manifest (`fusionpanel-plugin.json`) with scoped permissions, sandboxed WASM/webhook lifecycle hooks (`on_site_create`, `on_backup_complete`, `on_alert_fire`), external OCI/Git App Catalog feed sync, and safe UI extension slots.
- **Release gate:** Install a signed sample plugin, verify hook execution with least-privilege isolation, block an unsigned/over-privileged plugin, and sync a custom catalog feed.

### Sprint 50 · `v2.0.0` Production Launch Qualification
- **Scope:** Execute multi-node chaos tests (network partition, node kill, disk full, DB failover), resolve all `cargo audit` / `npm audit` / Dependabot advisories, publish reproducible scale benchmarks, and cut the signed `v2.0.0` release with full AGPL-3.0 + SLSA provenance bundles.
- **Release gate:** 100% green CI, zero high/moderate security advisories, passing multi-node chaos & DR qualification, and signed `v2.0.0` release artifacts.

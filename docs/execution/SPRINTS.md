# FusionPanel — Project Delivery Roadmap & Sprint Status

Source of truth for active engineering execution, sprint governance, quality gates, and end-to-end product readiness. Updated at the close of each sprint.

---

## Sprint 41 integration checkpoint

The integrated candidate at `76aa1ff629126384d7dead355045e3be8772f15b` includes
typed host operations, node-targeted jobs, quota and bandwidth drivers,
managed security configuration, and administrator-controlled API enqueueing.
The sprint release gate remains **BLOCKED** pending disposable Linux host
acceptance. This checkpoint does not qualify a release.

The root workspace command `cargo test --locked --offline --workspace` passed
240 tests with two build jobs and two test threads on the host. The initial
sandbox run failed four loopback tests with EPERM. The same command passed
outside the sandbox. The separate agent workspace is not included in that
count. Focused agent tests covered the new drivers, inventory and v2 worker
validation. Job-store tests covered migration, idempotency and node affinity.
The API test verified targeted, idempotent enqueueing.

The following still require an isolated Linux environment with a dedicated
filesystem and service instances

- Demonstrate a real EDQUOT and enforce traffic limits on a dedicated interface.
- Verify ModSecurity rules, fail2ban, CSP, AppArmor attachment and systemd
  slice enforcement against actual services.
- Exercise invalid configuration and recovery, including service reload and
  managed-unit restart failures.
- Record live evidence against the exact release candidate before merging
  the sprint to master. No privileged host mutation was performed here.

See [the Sprint 41 plan](SPRINTS_41_50_PLAN.md) for the full release gate.

## 1. Workflow & Governance Rules (Mandatory)

```text
master                                (verified sprint releases only)
  └── sprint-<N>                      (sprint integration branch; NO direct feature commits)
        ├── feat/sprint-<N>-<topic-1> ──(local unit tests only)──▶ PR into sprint-<N>
        ├── feat/sprint-<N>-<topic-2> ──(local unit tests only)──▶ PR into sprint-<N>
        └── fix/sprint-<N>-<bug>      ──(local unit tests only)──▶ PR into sprint-<N>
              │
              ▼  [All atomic sprint PRs merged into sprint-<N>]
        Run full integration + live E2E + quality gates on sprint-<N> (+ fix PRs if needed)
        Update docs/execution/SPRINTS.md & related docs
              │
              ▼
        Single PR: sprint-<N> ──▶ master
```

1. **Sprint Integration Branch (`sprint-<N>`)**: Each sprint starts by branching `sprint-<N>` from `master` (and pushing `origin/sprint-<N>`). Feature code must **never** be committed directly onto `sprint-<N>`.
2. **Atomic Feature/Fix Branches (`feat/*`, `fix/*`, `docs/*`) -> `sprint-<N>`**:
   - Plan each sprint into small, independent atomic branches created from `sprint-<N>`.
   - On each atomic branch, run **only local unit tests** for the touched crate/module/view (do not run heavy workspace/E2E suites for every small change unless specifically needed).
   - Once unit tests pass, open an atomic PR **targeting `sprint-<N>`** (never targeting `master`).
3. **Sprint Close, Quality Gates & PR to `master`**:
   - Once all planned atomic PRs are merged into `sprint-<N>`, execute the full **workspace integration tests + live E2E verification + quality gates** on `sprint-<N>`. If failures occur, land fix PRs into `sprint-<N>` until green.
   - Update this document with exact verification evidence and feature readiness status.
   - Only when `sprint-<N>` is 100% green and documented, open the single sprint release PR **`sprint-<N>` -> `master`**.
4. **Operational Safety**: Never `push`, `--force`, or `merge` pre-existing/remote user branches without explicit approval.
5. **Priority Scope**: Deliver 100% end-to-end usable core infrastructure features first. **PHP management is explicitly deprioritized.**
6. **CI Cost Control**: Atomic PRs into `sprint-<N>` run only their touched local unit tests. PRs to `master` run checks for changed packages; the Sprint release PR adds its required workspace and live E2E gates. Add the `release-ready` label only after those gates pass; the PR package workflow then tests the current merge candidate (head plus base) and runs again on later head updates while the label remains. Before merging any later head, wait for its CI gate result and package result. Reopening alone does not rebuild the package; rerun a failed package workflow explicitly. The actual prerelease artifact is rebuilt from its release tag. For Sprint 2, a docs-only merge can reuse evidence from its immediate first parent only when the exact PR and base already have a successful full gate or reuse marker; every successful reuse leaves a marker for the next docs-only update. Missing or uncertain evidence runs the full gate. Manual `workflow_dispatch` defaults to changed manifests; choose `full` to intentionally audit the whole catalog. The merge push does not repeat the release matrix.

---

## 2. Critical Path & Sprint Dependencies

```text
[Sprint 1: Auth + Unified API + UI + DKIM Prober] (DONE - PR #574)
        │
        ▼  (unlocks real host execution)
[Sprint 2: Node Agent + Jobs Runtime] ──────────────────────────────┐
        │                                                           │
        ├──▶ [Sprint 3: Websites + Reverse Proxy]                   ├──▶ [Sprint 8: File Manager + Cron]
        │           │                                               │
        │           ▼                                               ├──▶ [Sprint 9: RBAC Multi-user + Audit + MFA]
        │    [Sprint 4: TLS / SSL]                                  │
        │           │                                               └──▶ [Sprint 10: Observability & Alerts]
        │           ▼
        ├──▶ [Sprint 5: Databases (PG & MariaDB)] ──▶ [Sprint 6: Backups & Restore]
        │
        └──▶ [Sprint 7: DNS + DKIM Sync] ──▶ [Sprint 11: Mail Core + Debian Packaging]
```

**Why this sequencing:** Without **Sprint 2** (`agent` + `jobs`), the control-plane API cannot apply real changes to any host; UI views would remain disconnected. From Sprint 3 onward, each sprint delivers a complete, usable end-to-end capability while keeping PHP out of the critical path.

- **Sprints 11–20 Plan & Release Matrix:** [SPRINTS_11_20_PLAN.md](SPRINTS_11_20_PLAN.md) · [SPRINT_20_RELEASE_MATRIX.md](../releases/SPRINT_20_RELEASE_MATRIX.md)
- **Sprints 21–30 Plan (PHP deferred to Priority 20 / Sprint 30):** [SPRINTS_21_30_PLAN.md](SPRINTS_21_30_PLAN.md) · Detailed plans: [Sprint 21](SPRINT_21_PLAN.md) · [Sprint 22](SPRINT_22_PLAN.md) · [Sprint 23](SPRINT_23_PLAN.md) · [Sprint 24](SPRINT_24_PLAN.md)
- **Sprints 31–40 Plan (Enterprise & GA Closure):** [SPRINTS_31_40_PLAN.md](SPRINTS_31_40_PLAN.md)
- **Sprints 41–50 Plan (Post-GA `v1.1` → `v2.0` — Real Agent Parity, HA PG & Ecosystem):** [SPRINTS_41_50_PLAN.md](SPRINTS_41_50_PLAN.md)
- **Sprints 51–70 Plan (Global Cloud Platform `v2.1` → `v3.0`):** [SPRINTS_51_70_PLAN.md](SPRINTS_51_70_PLAN.md)

---

## 3. Verified Sprint Gates

| Sprint | Branch / PR | Scope (100% E2E Goal) | Status | Quality & Verification Gate |
| :--- | :--- | :--- | :--- | :--- |
| **Sprint 1** | `sprint-1` -> `master` ([#574](https://github.com/scherenhaenden/FusionPanel/pull/574)) | **P0 + P1 + Mail DKIM Prober**: Workspace recovery (PR #513 modules), unified `fusionpanel-api` + SQLite auth/RBAC + `/v1/auth/me` + static SPA serving, sprint governance docs, and `dkim_prober` merge (`dac4ab4`). | **DONE (100% E2E)** | - `cargo test --locked --workspace`: all crates PASS (`fusionpanel-api` 7/7, `integration-identity` 22/22, `identity` 22/22, `fusionpanel-cli` 11/11, `fusionpanel-agent-protocol` 14/14, `fusionpanel-control-store` 6/6, `fusionpanel-domain` 2/2, `fusionpanel-jobs` OK)<br>- `modules/mail`: unit + local integration PASS (`unit_dkim_prober` 6/6; 1 SMTP/IMAP live network test `ignored` pending Postfix/Dovecot container)<br>- Frontend: 5 suites / 17 tests PASS + `vite build` PASS<br>- Live E2E (no Docker): CLI `bootstrap operator` -> API + SPA `/` & `/login` -> cookie login -> `/v1/auth/me` (`SuperAdmin`) -> `/v1/capabilities` -> API restart preserving SQLite session -> `logout` revocation (`401`) |
| **Sprint 2** | `sprint-2` ([release PR #590](https://github.com/scherenhaenden/FusionPanel/pull/590) to `master`) | Node registration, local agent job execution, Nodes/Jobs UI, restart persistence, and a bundled install package. | **Final release gate PASS on head `3a7a845`; regular merge commit `d573f5b` is on `master`** | - CI run [43873222372](https://github.com/scherenhaenden/FusionPanel/actions/runs/43873222372) passed all 11 runner jobs: discovery, validation, dependency lane, 4 Cargo manifests, 2 npm manifests, Docker/Playwright restart E2E, and aggregate sentinel. The E2E passed in 3m14s.<br>- Package run [43873965518](https://github.com/scherenhaenden/FusionPanel/actions/runs/43873965518) passed in 3m46s and uploaded candidate artifact `fusionpanel-debian-x86_64-43873965518` (21,246,474 bytes). It is not a published release artifact; no date/hash tag was created.<br>- CI cost-control PR #617 merged to `sprint-2` at `3a7a845`; after its merge, docs-only Sprint 2 updates can use 2 CI runner jobs after exact-base evidence, while a release-ready package build remains explicit.<br>- The `integration/nodes::test_blocked_migration` case remains explicitly ignored pending disposable full-machine VMs; remote-node transport, multi-node behavior, and systemd activation remain unqualified. Issue #24 tracks S21 node management and remains open for that separate acceptance. See [Sprint 2 plan](SPRINT_02_PLAN.md), [handoff](SPRINT_02_HANDOFF_2026-11-15.md), and [PR evidence tracker](PR_ISSUE_TRACKER.md). |
| **Sprint 3** | `sprint-3` -> `master` | **Websites & Reverse Proxy (Nginx + Privilege-Separated Helper + Websites UI)** | **DONE (100% E2E)** | - Workspace `cargo test --locked --offline --workspace`: all crates PASS<br>- Agent `cargo test --locked --offline --manifest-path crates/agent/Cargo.toml`: 43/43 PASS<br>- Frontend: 7 suites / 36 tests PASS + `vite build` PASS<br>- Docker/Playwright E2E (`tests/e2e/hosting/fixtures/sprint3/run.sh` on `b475316`): PASS (static site `200`, reverse proxy `200`, `.invalid` upstream rejected with rollback & no leftover config, site delete, unrelated vhost preserved; zero Docker storage growth) |

### Sprint 2 Upgrade Compatibility

The Sprint 2 agent defaults to HTTP mode. Existing deployments that use the legacy WebSocket transport must set `FUSIONPANEL_AGENT_MODE=legacy-ws` and retain `FUSIONPANEL_AGENT_URL` and `FUSIONPANEL_AGENT_SECRET`; the heartbeat URL is optional. Legacy WebSocket variables without an explicit mode now cause startup to exit with a configuration error.

---

## 4. Master Sprint Plan (Sprints 2 – 11)

| Sprint | Depends On | User-Facing E2E Value | Planned Atomic Branches (`-> sprint-<N>`) | Explicit Out of Scope | Definition of Done (Sprint Gate: Integration + E2E) | Environment / Docker | Primary Risk & Mitigation | Estimate |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **Sprint 2**<br>*Node Agent & Jobs Runtime* | Sprint 1 | Register local node, enqueue jobs via API/UI, execute them on `agent`, and inspect persistent status & logs across restarts. | 1. `feat/sprint-2-node-jobs-api`<br>2. `feat/sprint-2-agent-job-worker`<br>3. `feat/sprint-2-nodes-jobs-ui` | Multi-node WAN clustering, distributed mTLS, autoscaling. | Bootstrap -> start API + local Agent -> trigger job from UI/API -> restart API/Agent -> verify `succeeded` status & logs in UI. | **Yes for release gates** (disposable Docker E2E and clean-install smoke; development can run native binaries + SQLite) | **Risk:** Concurrent job claim races/duplicates.<br>**Mitigation:** Atomic SQLite claim in `ControlStore` with lease timeout and idempotency key. | **L (8 pts)** |
| **Sprint 3**<br>*Websites & Reverse Proxy* | Sprint 2 | Create, list, and delete static or reverse-proxy sites on `/v1/websites` via UI and serve real HTTP traffic. | 1. `feat/sprint-3-websites-api`<br>2. `feat/sprint-3-proxy-config-apply`<br>3. `feat/sprint-3-websites-ui` | PHP-FPM, advanced ModSecurity WAF rules, custom HTTP/3 tuning. | Create vhost `app.local` in UI -> agent renders config & reloads proxy -> `curl` returns `200 OK` -> delete reverts config & returns `404`. | **Optional** (ephemeral Nginx/Caddy Docker container to keep host clean) | **Risk:** Invalid config breaks global proxy.<br>**Mitigation:** Mandatory `nginx -t` pre-flight validation + automatic rollback before reload. | **L (8 pts)** |
| **Sprint 4**<br>*TLS / SSL Core* | Sprint 3 | Issue/import certificates (ACME or custom PEM) per site and serve HTTPS with automatic renewal. | 1. `feat/sprint-4-tls-api`<br>2. `feat/sprint-4-acme-runner`<br>3. `feat/sprint-4-tls-ui` | Multi-provider DNS-01 wildcards, custom OCSP stapling. | Enable HTTPS on Sprint 3 site -> ACME issuance against Pebble -> `curl --cacert` `200 OK` on `443` -> renewal without downtime. | **Yes** (Pebble ACME + Nginx in Docker) | **Risk:** Challenge failure disrupts active HTTP vhost.<br>**Mitigation:** Isolate HTTP-01 challenge location and promote cert only after TLS validation. | **M (5 pts)** |
| **Sprint 5**<br>*Databases Core (PG & MariaDB)* | Sprint 2 | Provision tenant-scoped PostgreSQL and MariaDB databases and users from UI/API. | 1. `feat/sprint-5-databases-api`<br>2. `feat/sprint-5-db-agent-driver`<br>3. `feat/sprint-5-databases-ui` | Multi-node replication, PgBouncer tuning UI, slow-log analyzer UI. | Create DB + role in UI -> connect via real `psql`/`mysql` client -> verify cross-tenant isolation -> clean drop. | **Yes** (PostgreSQL + MariaDB containers) | **Risk:** Credential leakage in logs or SQL identifier injection.<br>**Mitigation:** Strict identifier validation, secret redaction in job logs, and secure rotation. | **L (8 pts)** |
| **Sprint 6**<br>*Backups & Restore Core* | Sprint 3, Sprint 5 | Run consistent snapshots (site files + DB dump) to local or S3 storage and restore on demand. | 1. `feat/sprint-6-backups-api`<br>2. `feat/sprint-6-backup-s3-worker`<br>3. `feat/sprint-6-backups-ui` | Glacier transitions, multi-tier retention policies, external KMS encryption. | Populate site file + DB row -> snapshot to MinIO S3 -> delete file & DB row -> restore from UI -> verify byte/row integrity. | **Yes** (MinIO S3 + PG/MariaDB in Docker) | **Risk:** Partial restore leaves files and DB out of sync.<br>**Mitigation:** Per-artifact SHA-256 manifest + staged restore before atomic swap. | **L (8 pts)** |
| **Sprint 7**<br>*DNS Manager & DKIM Sync* | Sprint 2 | Manage DNS zones and records (`A`, `AAAA`, `CNAME`, `MX`, `TXT`) plus DKIM TXT sync & propagation probing. | 1. `feat/sprint-7-dns-api`<br>2. `feat/sprint-7-dns-zone-worker`<br>3. `feat/sprint-7-dns-ui` | Anycast probes, Route53/Cloudflare cloud sync, automated DNSSEC rollover. | Create zone + DKIM TXT in UI -> apply to PowerDNS/CoreDNS -> verify via `dig` and `dkim_prober` -> update/delete record. | **Yes** (PowerDNS or CoreDNS in Docker) | **Risk:** Drift between panel DB and authoritative zone.<br>**Mitigation:** Monotonic SOA serial increments + post-apply local DNS query verification. | **M (5 pts)** |
| **Sprint 8**<br>*File Manager & Cron Jobs* | Sprint 2, Sprint 3 | Upload, edit, rename, and download site files and schedule per-tenant Cron jobs. | 1. `feat/sprint-8-files-api`<br>2. `feat/sprint-8-cron-api-agent`<br>3. `feat/sprint-8-files-cron-ui` | Embedded SFTP server, WebDAV, full web IDE features. | Upload `index.html` via UI into Sprint 3 vhost -> served over HTTP; schedule cron -> verify execution + reject `../` traversal. | **No** (local filesystem sandbox) | **Risk:** Path traversal or symlink escape outside tenant root.<br>**Mitigation:** Strict path canonicalization inside tenant jail and external symlink rejection. | **M (5 pts)** |
| **Sprint 9**<br>*Multi-User RBAC, Audit & MFA* | Sprint 1, Sprint 2 | Create operators/tenants, assign scoped roles, issue API tokens, inspect Audit Log, and enable TOTP/Passkeys. | 1. `feat/sprint-9-rbac-users-api`<br>2. `feat/sprint-9-audit-tokens-api`<br>3. `feat/sprint-9-security-admin-ui` | Enterprise OIDC/SAML SSO, external LDAP. | Non-admin gets `403` on foreign tenant resource; Audit Log records mutations; scoped API token works. | **No** | **Risk:** Horizontal privilege escalation across tenants.<br>**Mitigation:** Mandatory `RequirePermission` / tenant-scope extractors + negative tests per endpoint. | **L (8 pts)** |
| **Sprint 10**<br>*Observability, Metrics & Alerts* | Sprint 2 | Display CPU, memory and disk-I/O telemetry, node/job state, configure threshold alerts, send signed webhooks, and monitor managed HTTP uptime targets. | 1. `feat/sprint-10-metrics-agent`<br>2. `feat/sprint-10-alerts-webhook-api`<br>3. `feat/sprint-10-dashboard-metrics-ui`<br>4. `feat/sprint-10-uptime` | Full Prometheus/Grafana stack, distributed OpenTelemetry tracing. | Registered agent sends a live sample -> Dashboard renders fresh/stale metrics -> threshold transition records alert state and signs a webhook event; an HTTP target records a measured outage and recovery. | **No** | **Risk:** High-frequency polling or delivery delays saturate SQLite/API requests.<br>**Mitigation:** 30-second agent cadence, in-memory bounded telemetry, bounded delivery history and retries. | **M (5 pts)** |
| **Sprint 11**<br>*Mail Core & Debian Packaging* | Sprint 4, Sprint 7 | Manage mail domains/mailboxes/aliases/DKIM E2E and build a reproducible `.deb` installer for clean Debian hosts. | 1. `feat/sprint-11-mail-api-ui`<br>2. `feat/sprint-11-mail-agent-sync`<br>3. `feat/sprint-11-deb-packaging` | ML antispam tuning, multi-node IMAP clustering, PHP. | Real SMTP/IMAP send/receive against Postfix+Dovecot + clean `.deb` install in fresh Debian container running API+Agent+UI under `systemd`. | **Yes** (Postfix/Dovecot + clean Debian container) | **Risk:** `.deb` permissions/systemd paths diverge from dev.<br>**Mitigation:** Automated `.deb` clean-install smoke test inside disposable Debian container. | **XL (13 pts)** |

### Deprioritized Backlog
* **PHP Management** (`php_pool`, `fpm_profiler`, PHP extensions/versions): explicitly deprioritized per project owner direction.

---

## 5. What Works Today (Sprint 1 Baseline)

* **Bootstrap Admin Operator**: `fusionpanel-cli bootstrap operator --database-url <db> --username <user> --password <pass>`
* **Unified Control Plane Server**: `fusionpanel-api` serves:
  * `/v1/health`, `/v1/capabilities` (both `Bearer $FUSIONPANEL_ADMIN_TOKEN` for CLI and `SESSION_ID` cookie for browser)
  * `/v1/auth/login`, `/v1/auth/refresh`, `/v1/auth/logout`, `/v1/auth/me` backed by persistent SQLite (`SqliteIdentityStore` + `ControlStore`)
  * Built React SPA from `FUSIONPANEL_FRONTEND_DIR` (or `./frontend/dist`) on `/` and client-side routes

---

## 6. Sprint Progress & Next Backlog (Sprint 10: Observability, Metrics & Alerts)

* **Sprint 3 (Websites & Reverse Proxy — `0.4.0-dev.1`)**: **DONE** — merged into `master` via [PR #640](https://github.com/scherenhaenden/FusionPanel/pull/640) (`678fab8`) with all 14 CI checks passing and disposable Docker Nginx/Playwright E2E verified.
* **Sprint 4 (TLS / SSL Core — `0.5.0-dev.1`)**: **DONE** — merged into `master` via [PR #649](https://github.com/scherenhaenden/FusionPanel/pull/649) (`2aa430b`) with all 14 CI checks passing and Pebble ACME HTTP-01 + Nginx `:443` E2E verified.
* **Sprint 5 (Databases Core — PG & MariaDB — `0.6.0-dev.1`)**: **DONE** — merged into `master` via [PR #656](https://github.com/scherenhaenden/FusionPanel/pull/656) (`7617a9c`) with all 14 CI checks passing and real PostgreSQL 15 + MariaDB 11.4 E2E verified.
* **Sprint 6 (Backups & Restore Core — `0.7.0-dev.1`)**: **DONE** — merged into `master` via [PR #664](https://github.com/scherenhaenden/FusionPanel/pull/664) (`65f3afa`) with all 13 CI checks passing and MinIO S3 + PostgreSQL 15 + Nginx E2E verified.
* **Sprint 7 (DNS Manager & DKIM Sync — `0.8.0-dev.1`)**: **DONE** — merged into `master` via [PR #672](https://github.com/scherenhaenden/FusionPanel/pull/672) (`d552948`) with BIND9 9.18 Docker E2E verified.
* **Sprint 8 (File Manager & Cron Jobs — `0.9.0-dev.1`)**: **DONE** — merged into `master` via [PR #679](https://github.com/scherenhaenden/FusionPanel/pull/679) (`289f49a`) with Nginx jailed file manager and Cron `Run Now` Docker E2E verified.
* **Sprint 9 (Multi-User RBAC, Audit & MFA — `0.10.0-dev.1`)**: **DONE** — implemented across `feat/sprint-9-rbac-users-api` ([PR #690](https://github.com/scherenhaenden/FusionPanel/pull/690)), `feat/sprint-9-audit-mfa-api` ([PR #691](https://github.com/scherenhaenden/FusionPanel/pull/691)), `feat/sprint-9-security-admin-ui` ([PR #692](https://github.com/scherenhaenden/FusionPanel/pull/692)), and `test/sprint-9-rbac-audit-mfa-e2e` ([PR #693](https://github.com/scherenhaenden/FusionPanel/pull/693)). Verified end-to-end in Docker (multi-user `Viewer` `403` isolation, `fp_tok_` scoped API token `200`/`403` enforcement, audit log persistence, and RFC 6238 TOTP MFA enrollment/verification) alongside full workspace, `crates/agent`, and `frontend` test suites. See [the Sprint 9 implementation plan](./SPRINT_09_PLAN.md).
* **Sprint 10 (Observability, Metrics & Alerts — `0.11.0-dev.1`)**: **RELEASE QUALIFIED** on `sprint-10` head `8de77acebeced37db45fd758c5c9cd598b8fac92` after [PR #707](https://github.com/scherenhaenden/FusionPanel/pull/707). All workspace, `crates/agent`, `modules/observability`, `frontend` (11 suites / 48 tests + build), live API process E2E (`live_api_alerts`: 3/3 including real agent telemetry, measured 503→200 HTTP outage/recovery, down-monitor cancellation, and pending webhook replay with same `delivery_id`), and Playwright browser E2E (`observability-dashboard.spec.js`: 1/1) passed on this exact head. See [Sprint 10 plan](./SPRINT_10_PLAN.md).
* **Sprint 21 (App Catalog, Node.js & Python Hosting)**: **DONE** — merged into `master` via [PR #787](https://github.com/scherenhaenden/FusionPanel/pull/787) (`d02404f`). Curated digest-pinned App Catalog templates (`/v1/containers/catalog`, `/v1/catalog/deployments`), OCI digest update detection (`/v1/catalog/updates`), `ManagedRuntime` (Node.js/Python) site specs, agent reverse-proxy mapping, and Websites/Catalog UI.
* **Sprint 22 (Advanced TLS, Caching & Edge Controls)**: **DONE** — merged into `master` via [PR #791](https://github.com/scherenhaenden/FusionPanel/pull/791) (`552d3af`). `AcmeDns01` wildcard TLS mode, per-site Edge Policy (`/v1/websites/{id}/edge` for Force HTTPS, canonical host, HSTS, FastCGI/Redis caching), cache/CDN purge (`/v1/websites/{id}/cache/purge`), and UI.
* **Sprint 23 (Passkeys, OIDC/SSO & API Governance)**: **DONE** — merged into `master` via [PR #795](https://github.com/scherenhaenden/FusionPanel/pull/795) (`3d7dbff`). WebAuthn/Passkeys enrollment & login with `sign_count` replay protection, OIDC PKCE provider/login/callback SSO flows, and `fp_tok_` API token CIDR allowlists (`403`), expiration (`401`), and rate limiting (`429` + `Retry-After`).
* **Sprint 24 (WAF, Brute-Force, SSH Hardening & SBOM/CVE Gates)**: **DONE** — merged into `master` via [PR #800](https://github.com/scherenhaenden/FusionPanel/pull/800). Per-site ModSecurity WAF policies & SQLi/XSS probe verification, brute-force jail policies & IP unban API, SSH hardening revisions with confirm/rollback, and Trivy/Grype CVE admission gate with audited waivers and CycloneDX 1.5 SBOM persistence.
* **Sprint 25 (Observability History, Checks, Connectors, Auto-Recovery & Status Page)**: **DONE** — merged into `master` (`8b27803`, `PR #805`, `PR #806`). 7-day node metric history (`/v1/telemetry/history`), 48-hour per-site/per-container resource breakdown (`/v1/telemetry/resources`), TCP/ping network checks (`/v1/telemetry/checks`), incidents (`/v1/telemetry/incidents`), Slack/PagerDuty/webhook connectors & delivery logs (`/v1/telemetry/connectors`), auto-recovery container restart on check failure, diagnostics bundle (`/v1/telemetry/diagnostics`), public unauthenticated status page (`/v1/status/{slug}` & `/status/:slug`), and Observability console UI (`/observability`).
* **Sprint 26 (Multi-Destination Backups & Restic Encryption)**: **DONE** — merged into `master` (`6174575`, `PR #807`). Multi-destination backup targets (`sftp`, `ftps`, `b2`, `gcs`, `s3`, `local`) with Restic encryption & secret redaction (`/v1/backups/destinations`), encrypted pre-update Restic snapshots & SHA-256 verification (`/v1/backups/restic/snapshots`), cross-domain restore verification without touching source state (`/v1/backups/restic/snapshots/{id}/restore`), restore confidence summary (`/v1/backups/confidence`), and Backups UI + Jest/workspace E2E tests.
* **Sprint 27 (DB Explorer, DNSSEC & Mail Extensions)**: **DONE** — merged into `master` (`49f3333`, `PR #808`). Read-only SQL & schema explorer with mutating/multi-statement guard (`/v1/databases/{id}/schema`, `/v1/databases/{id}/query`), DNSSEC signing & key rollover (`/v1/dns/zones/{id}/dnssec/*`), DNS zone templates (`/v1/dns/templates`, `/v1/dns/zones/{id}/apply-template`), Rspamd antispam/SMTP relay/webmail policy with secret redaction & delivery logs (`/v1/mail/domains/{id}/policy`, `/v1/mail/domains/{id}/logs`), and UI panels + Jest (`19 suites / 81 tests`) & workspace E2E tests.
* **Sprint 28 (Resellers, White-Label, Web SSH/Systemd, IaC, Care Plans & Client Reports)**: **DONE** — merged into `master` (`admin_ext.rs`, `Sprint28Panels.tsx`). Multi-tier reseller hierarchy & quota checks (`/v1/admin/resellers`), white-label branding (`/v1/admin/whitelabel`), restricted Web SSH sessions & command audit (`/v1/admin/ssh/sessions`), systemd service control & OS update runs (`/v1/admin/systemd/services`, `/v1/admin/os-updates`), deterministic HCL/JSON IaC export & dry-run plan (`/v1/admin/iac/*`), care plans & monthly client reports (`/v1/admin/care-plans`, `/v1/admin/reports`), Administration tabs, and Jest + workspace E2E tests.
* **Sprint 29 (Multi-Panel Migrations, HA Control Plane & Container Autoscaling)**: **DONE** — merged into `master` (`ha_mig_ext.rs`, `Sprint29Panels.tsx`). HestiaCP/cPanel/Plesk manifest importers & conflict checks (`/v1/migrations/import`, `/v1/migrations/manifests`), SSH/exporter/same-server transport with secret redaction, DNS/mail mapping, downtime control, restore-point & whole-server rollback, HA control-plane peers/quorum/failover (`/v1/ha/*`), horizontal container autoscaling (`/v1/containers/{id}/autoscale*`), Migrations/Nodes/Containers UI panels, and Jest + workspace E2E tests.
* **Sprint 30 (PHP Management & Legacy PHP Tooling)**: **DONE** — merged into `master` (`php_ext.rs`, `Sprint30Panels.tsx`). Multi-version PHP (`8.1`–`8.4`) & extension management (`/v1/php/versions*`), isolated per-site PHP-FPM pools & Nginx FastCGI config rendering (`/v1/websites/{id}/php-pool*`), FPM profiler/slow-log diagnostics (`/v1/websites/{id}/php-pool/profiler`), protected CIDR-allowlisted/time-limited/single-use phpMyAdmin sessions with audit log (`/v1/databases/phpmyadmin/sessions*`), Websites/Databases UI panels, and Jest (`22 suites / 89 tests`) + full workspace (`fusionpanel-api` `68/68`, `fusionpanel-control-store` `32/32`) E2E tests.
* **Sprint 31 (Git-Native CI/CD, Preview Environments & Two-Person Approvals)**: **DONE** — merged into `master` (`cicd_ext.rs`, `Sprint31Panels.tsx`). Git push/webhooks, multi-language builds, ephemeral per-commit preview environments, staging promotion, scheduled deployment windows, two-person production approvals, failure diagnostics, and GitHub Actions OIDC/artifact integration.
* **Sprint 32 (OS Resource Quotas, Bandwidth Limits & Per-User Isolation)**: **DONE** — merged into `master` (`limits_ext.rs`, `Sprint32Panels.tsx`). Filesystem quota enforcement (`HOST-13`), bandwidth shaping (`HOST-14`), per-tenant OS/systemd/AppArmor isolation (`SEC-10`), and edge image optimization (`HOST-16`).
* **Sprint 33 (Multi-Node Workload Mobility, Load-Aware Placement & LIFO Compensation)**: **DONE** — merged into `master` (`mobility_ext.rs`, `Sprint33Panels.tsx`). Live/staged site + DB transfer across nodes (`NODE-07`), load-aware placement scoring (`NODE-08`), strict LIFO rollback compensation (`NODE-09`, `HOST-15`), and unified atomic site + DB provisioning (`DB-09`).
* **Sprint 34 (Compose Stacks, GPU Passthrough & Idle Container Sleep/Wake)**: **DONE** — merged into `master` (`containers_adv_ext.rs`, `Sprint34Panels.tsx`). Multi-service Docker Compose stacks (`CTR-02`), NVIDIA/GPU passthrough (`CTR-07`), and idle container sleep/wake (`CTR-12`).
* **Sprint 35 (WordPress Fleet Operations, Staging Push & Diagnostics)**: **DONE** — merged into `master` (`wp_fleet_ext.rs`, `Sprint35Panels.tsx`). Plugin/theme lifecycle, staging & selective production push, CVE scan, core checksum repair, plugin isolation, URL-rewriting restore, Redis object cache, hardening, and fleet view (`WP-02`–`WP-12`).
* **Sprint 36 (Tamper-Evident Audit, Supply-Chain Provenance & CSP Controls)**: **DONE** — merged into `master` (`compliance_ext.rs`, `Sprint36Panels.tsx`). Cryptographic hash-chained audit log & WORM/syslog export (`SEC-13`), per-site CSP builder & reporting (`SEC-16`), SLSA/cosign release provenance (`SEC-17`), and AGPL-3.0 compliance bundle (`NODE-15`).
* **Sprint 37 (CloudPanel Discovery/Import & Zero-Downtime Cutover Automation)**: **DONE** — merged into `master` (`cloudpanel_ext.rs`, `Sprint37Panels.tsx`). Read-only CloudPanel SQLite discovery (`MIG-02`), full importer (`MIG-01`), deterministic dry-run diff (`MIG-08`), and orchestrated cutover with rollback (`MIG-12`).
* **Sprint 38 (OpenTelemetry, Prometheus Federation & Live Network Telemetry)**: **DONE** — merged into `master` (`otel_ext.rs`, `Sprint38Panels.tsx`). Live per-interface/per-vhost network traffic streaming (`OBS-03`), authenticated Prometheus `/metrics` federation (`OBS-08`), and OTLP trace/metric export.
* **Sprint 39 (OpenAPI 3.1 Contract, Typed SDKs & Terraform Provider)**: **DONE** — merged into `master` (`contracts_ext.rs`, `Sprint39Panels.tsx`). Versioned OpenAPI 3.1.0 contract & zero-drift verifier (`NODE-13`, `ADM-08`), TypeScript/Python/Rust typed SDKs, and native Terraform provider plan/apply/destroy (`ADM-13`).
* **Sprint 40 (Enterprise GA 1.0.0 Qualification, Multi-Region DR Drill & 162-Feature Closure)**: **DONE** — `ga_ext.rs`, `Sprint40Panels.tsx`. Multi-tenant soak/scale benchmarks (`/v1/ga/soak-benchmark`), multi-region backup + HA leader DR drill (`/v1/ga/dr-drill`), security regression sweep (`/v1/ga/security-sweep`), 162-feature `C/I/E/X` = 100% closure audit (`/v1/ga/readiness-audit`), and gated `1.0.0` GA sign-off (`/v1/ga/signoff`).

### Sprint 25 release qualification — 7 December 2026

- `NO_PROXY=127.0.0.1,localhost http_proxy= https_proxy= HTTP_PROXY= HTTPS_PROXY= CARGO_BUILD_JOBS=2 cargo test --locked --offline --workspace` — passed (including `telemetry::tests::e2e_check_down_connector_recovery_and_status_page` loopback E2E: TCP check down -> mock Slack webhook delivery -> auto-recovery container restart job -> public `/v1/status/{slug}` `major_outage` -> `operational` transition).
- `CARGO_BUILD_JOBS=2 cargo test --locked --offline` in `crates/agent/` — passed (49 unit + 5 integration + 4 executor + 6 files + 1 metrics).
- `npm test -- --watchAll=false && npm run build` in `frontend/` — 18 suites / 77 tests passed; `tsc -b && vite build` passed.

### Sprint 10 release qualification — 27 November 2026

Candidate: `sprint-10` at `8de77acebeced37db45fd758c5c9cd598b8fac92`, version `0.11.0-dev.1` (after [PR #707](https://github.com/scherenhaenden/FusionPanel/pull/707)).

- `CI=true npm test -- --runInBand` in `frontend/` — 11 suites / 48 tests passed; `npm run build` — passed.
- `git diff --check` and `cargo fmt --all -- --check` — passed.
- `CARGO_BUILD_JOBS=2 cargo test --locked --offline --workspace`, `crates/agent`, and `modules/observability` — all passed.
- `tests/e2e/observability` (`e2e.rs`) — 2 passed, 1 external SMTP test ignored; `live_api_alerts --ignored --test-threads=1` — 3/3 passed (real agent metrics, measured 503→200 HTTP outage/recovery + cancellation, and pending webhook replay across API restart with identical `x-fusionpanel-delivery-id`).
- `node tests/e2e/browser/fixtures/sprint10/run.mjs` — 1/1 passed (Playwright Chromium login, live `Fresh` agent telemetry, CPU history chart, alert rule creation, HMAC-SHA256 webhook verification, and Dashboard delivery/active alert rendering).

**Release decision:** Sprint 10 acceptance is green on `8de77acebeced37db45fd758c5c9cd598b8fac92`; ready for the single `sprint-10` → `master` release PR. External SMTP remains ignored without a disposable SMTP fixture, and pre-existing Clippy 1.99 lints in `crates/agent` test targets and `modules/observability` (`record_uptime_check`) are unchanged.

### Sprint 10 current integration after PR #705 — 19 November 2026

Current `sprint-10` head: `7f8883755679d40dbe693dea73c5bb7fe61a7556` (`0.11.0-dev.1`). PR [#705](https://github.com/scherenhaenden/FusionPanel/pull/705) merged the product-managed HTTP uptime feature by regular merge. Its focused tests passed (4 observability alert-store tests and 8 API alert tests); local listeners were loopback-only. The full candidate gate recorded below belongs to the earlier head `752ebbd4265b7073278bd063d82fae100a3c86d7` and does not qualify this later head.

### Sprint 10 versioned gate — 19 November 2026

Candidate: `sprint-10` at `752ebbd4265b7073278bd063d82fae100a3c86d7`, version `0.11.0-dev.1`.

- Merged sprint PRs: feature PRs [#697](https://github.com/scherenhaenden/FusionPanel/pull/697), [#698](https://github.com/scherenhaenden/FusionPanel/pull/698), and [#699](https://github.com/scherenhaenden/FusionPanel/pull/699); version bump [#700](https://github.com/scherenhaenden/FusionPanel/pull/700); live product E2E, Rust quality, and E2E Clippy fixes [#701](https://github.com/scherenhaenden/FusionPanel/pull/701), [#702](https://github.com/scherenhaenden/FusionPanel/pull/702), and [#703](https://github.com/scherenhaenden/FusionPanel/pull/703).
- `CARGO_BUILD_JOBS=2 cargo test --locked --offline --workspace` — 151 passed, 0 failed.
- `CARGO_BUILD_JOBS=2 cargo test --locked --offline --manifest-path crates/agent/Cargo.toml` — 51 passed, 0 failed.
- `CARGO_BUILD_JOBS=2 cargo test --locked --offline --manifest-path modules/observability/Cargo.toml` — 36 passed, 0 failed.
- `CARGO_BUILD_JOBS=2 cargo test --locked --offline --manifest-path modules/secrets/Cargo.toml` — 31 passed, 0 failed; 1 systemd/machine-restore integration test explicitly ignored because it requires an isolated service runner and machine restore capability.
- `CARGO_BUILD_JOBS=2 cargo test --locked --offline --manifest-path tests/e2e/observability/Cargo.toml` — 2 passed, 0 failed; 1 external SMTP case ignored because no disposable provider is configured. The separate `live_api_alerts` process lane passed 1/1 using the exact API and agent binaries built from this candidate and ephemeral loopback fixtures.
- `CI=true npm test -- --runInBand` in `frontend/` — 11 suites / 48 tests passed; `npm run build` — passed.
- `cargo fmt --all --manifest-path Cargo.toml -- --check` and Clippy with `-D warnings` for the root workspace, agent, observability, secrets, and observability E2E packages — passed.
- Exact-candidate builds for `fusionpanel-api` and `fusionpanel-agent` — passed.

The live product test proves a real agent sample can trigger a signed alert and that a synthetic low sample resolves it across API restart. It does not prove a measured service outage or actual uptime-monitor recovery. Dashboard behavior has 48 passing frontend unit tests, but no browser-based run against the integrated API and a real agent. The standalone SMTP and systemd/machine-restore cases were not run; they remain explicit blockers for their respective capabilities. No Docker, Playwright, or Act workload was started on the workstation.

**Release decision:** the documented S48 acceptance is not 100% green. Keep the single `sprint-10` → `master` release PR unopened until product uptime/outage observation, measured recovery, and Dashboard browser acceptance have a disposable fixture and pass on one exact candidate. Issues #683–#685, #34, and #51 remain open.

### Sprint 2 focused release gate — 16 November 2026

The final gate passed on `sprint-2` head `3a7a8457d9d1b5c7202990de10ec037f4d9d72d0`. CI run [43873222372](https://github.com/scherenhaenden/FusionPanel/actions/runs/43873222372) passed the 11 runner jobs for 4 Cargo and 2 npm manifests, validation, dependency checks, the Docker/Playwright restart E2E, and aggregate sentinel. Package run [43873965518](https://github.com/scherenhaenden/FusionPanel/actions/runs/43873965518) passed and uploaded the candidate artifact. GitHub created regular merge commit `d573f5bbeaca54944cc6f996fd96b8ba659e2370` on `master`, with the qualified Sprint 2 head as its second parent.

The merge endpoint initially returned 502 while creating the regular release merge commit. GitHub marked PR #590 merged at 13:42 UTC after docs PR #618 advanced `master`; the release merge commit remains `d573f5bbeaca54944cc6f996fd96b8ba659e2370`. The all-catalog audit remains manual, and the earlier cancelled full-catalog run is not treated as a Sprint 2 PASS. `integration/nodes::test_blocked_migration` is explicitly ignored until disposable full-machine VMs are available; its other five tests passed. Remote-node transport, multi-node behavior, and systemd activation remain unqualified. The candidate artifact is not a date/hash release tag or published release. Issue #24 tracks S21 node management and remains open for its separate acceptance.

### Sprint 41 qualification

See [Sprint 41 qualification evidence](SPRINT_41_QUALIFICATION.md) for the exact candidate, passing tests and open quality gates. Release remains pending.

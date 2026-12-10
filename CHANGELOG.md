# Changelog

Release identities follow [the versioning policy](docs/engineering/VERSIONING.md): the visible version and tag consist solely of the requested date stamp and source hash. Historical release entries retain their original names.

## 1.0.0 — Enterprise GA (10 December 2026 · Sprints 1–40)

### Added (Sprints 21–40)

- **Hosting, Apps & Runtimes (Sprints 21, 22, 30, 32, 35):** Curated App Catalog & Node.js/Python runtimes, DNS-01 wildcard TLS & HSTS/FastCGI/Redis edge policies, OS disk quotas (`EDQUOT`), bandwidth shaping (`nginx`/`tc`), AppArmor/systemd tenant isolation, WebP/AVIF/Brotli edge optimization, WordPress fleet/staging/CVE/core repair/Redis cache, and isolated multi-version PHP-FPM pools + FPM profiler + CIDR/TTL-protected phpMyAdmin.
- **CI/CD, Containers & Mobility (Sprints 29, 31, 33, 34):** Git push/HMAC-SHA256 webhooks, Nixpacks/Buildpacks builds & failure diagnostics, ephemeral previews, two-person production approvals, GitHub Actions OIDC artifacts, Compose stacks, GPU passthrough/VRAM limits, idle container sleep/wake, horizontal autoscaling, multi-node site+DB move/copy, load-aware placement, and strict LIFO rollback compensation.
- **Data, Network & Backups (Sprints 26, 27, 29, 37):** Encrypted Restic multi-destination backups (SFTP/FTPS/B2/GCS/S3) with cross-domain restore & confidence dashboard, read-only SQL/schema explorer, DNSSEC rollover & templates, Rspamd/SMTP relay/logs, and HestiaCP/cPanel/Plesk/CloudPanel SQLite discovery, dry-run diff & low-downtime cutover with automated rollback.
- **Security, Observability, Governance & GA (Sprints 23–25, 28, 36, 38–40):** WebAuthn Passkeys, OIDC PKCE SSO, API token CIDR/rate governance, WAF/fail2ban/SSH hardening/SBOM-CVE gates, 7-day telemetry, TCP/ping checks, Slack/PagerDuty connectors, public status pages, resellers/white-label/Web SSH/systemd/OS updates/IaC/care plans/reports, hash-chained audit logs + WORM/syslog, CSP builder/reports, SLSA/cosign provenance, AGPL-3.0 bundle, live network streaming, authenticated Prometheus `/metrics` federation, OTLP `traceparent` propagation, OpenAPI 3.1 contract + TS/Python/Rust SDKs + Terraform provider, and GA `1.0.0` soak/DR/security/162-feature closure gates.

### Verification (on `master`)

- `cargo test --locked --offline --workspace`: **239 passed, 0 failed** (`fusionpanel-api` 91/91, `fusionpanel-control-store` 45/45).
- `frontend`: **32 Jest suites / 103 tests passed**, `tsc -b && vite build` clean.

## Unreleased (Historical Pre-GA Notes)

- Adopt the date-and-hash release identity; preserve existing annotated SemVer tags as historical records. Cargo package versions remain internal.

### Sprint 2 — Node Agent and Jobs Runtime

- Added authenticated node registration, heartbeats, job queueing, and status/log retrieval through the API and Nodes/Jobs UI.
- Added the local HTTP agent worker for typed `system.info` and `site.validate` jobs, with persisted execution history and logs.
- Verified the local single-node browser flow through a successful `system.info` job; store reopen tests cover persisted records. A manual API/agent restart check was recorded on the earlier gate head `55e1a143`, but was not repeated on the final versioned head. Remote-node transport, clean-host installation, final-head process restarts, and multi-node behavior remain unqualified.
- Remote HTTP agents now require pre-provisioned node credentials and never bootstrap with the global admin token. Register each node from a trusted operator host through `POST /v1/nodes/register`, then configure `FUSIONPANEL_NODE_ID` and `FUSIONPANEL_NODE_TOKEN` on that agent; see [packaging/README.md](packaging/README.md).
- Set the internal Cargo workspace package version to `0.3.0-dev.1`. Release PR [#590](https://github.com/scherenhaenden/FusionPanel/pull/590) is open to `master`; no date/hash release tag or published release artifact is recorded.
- Upgrade compatibility: the agent now defaults to HTTP mode. Existing loopback deployments can keep `FUSIONPANEL_ADMIN_TOKEN` and `FUSIONPANEL_NODE_NAME` for automatic self-registration. Remote HTTP agents must remove the admin token and configure a pre-provisioned node ID/token; otherwise startup fails. The installer preserves a regular existing agent environment across upgrades. Existing deployments that use the legacy WebSocket transport must set `FUSIONPANEL_AGENT_MODE=legacy-ws` and retain `FUSIONPANEL_AGENT_URL` and `FUSIONPANEL_AGENT_SECRET` (the heartbeat URL remains optional). Remote legacy endpoints require `wss://` through Rustls with verified system certificate roots; `ws://` is accepted only for loopback/localhost, including the default local heartbeat endpoint. If legacy WebSocket environment variables are present without an explicit mode, the agent exits with a configuration error.

## 0.1.0-dev.1 — Initial development snapshot

### Added

- Product capability catalog and preservation policy, including selectable workflow modes.
- A dependency-aware delivery plan through 11 November 2026, detailed session specifications and real-system test expectations.
- Initial Rust workspace and independently assigned foundation packages.
- Actual-process API qualification tooling and recorded isolated foundation test observations, where available in this snapshot.
- Strict SemVer/date/hash validation, immutable annotated-tag generation and real local Git integration tests.

### Compatibility and status

- Early development prerelease. Hosting, migration and operational readiness require their individual acceptance evidence.
- Existing foundation PRs and parallel sessions remain separately reviewable until integrated. A tag must describe only code present at its exact commit.
- Initial package version is `0.1.0-dev.1`; executables and build metadata must be reconciled during integration instead of retaining unrelated hard-coded version strings.
- No production deployment or zero-downtime guarantee is implied.

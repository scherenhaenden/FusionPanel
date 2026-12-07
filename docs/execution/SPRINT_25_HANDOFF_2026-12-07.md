# Sprint 25 Handoff Status — 7 December 2026

- **Current branch:** `sprint-25` (branched from `master` at `16dca81`)
- **Related plan:** [SPRINTS_21_30_PLAN.md](SPRINTS_21_30_PLAN.md) (`OBS-02`, `OBS-04`, `OBS-05`, `OBS-07`, `OBS-10`–`OBS-15`)
- **Prior completed sprints on `master`:** Sprints 1–24 (`#787`, `#791`, `#795`, `#800`) + PR cleanup (`#735`, `#739`, `#744`, `#802`); **0 open PRs on `master`**.

---

## 1. Completed in Sprint 25 so far

### 25.1 · Telemetry History & Per-Site/Container Resource Store (**MERGED to `sprint-25`** via [PR #803](https://github.com/scherenhaenden/FusionPanel/pull/803))
- [`crates/control-store/src/telemetry.rs`](../../crates/control-store/src/telemetry.rs):
  - `metric_history` table (7-day retention pruning) + `metric_history()` bucketed aggregation
  - `resource_samples` table (48-hour retention pruning) + `resource_breakdown()` & `resource_history()` for `site` and `container`
  - `network_checks`, `telemetry_incidents`, `notification_connectors`, `connector_deliveries`, and `status_pages` tables + `public_status()` + `claim_recovery_slot()`
  - 4/4 unit tests passing in `fusionpanel-control-store`
- [`crates/api/src/telemetry.rs`](../../crates/api/src/telemetry.rs) & [`crates/api/src/metrics.rs`](../../crates/api/src/metrics.rs):
  - `GET /v1/telemetry/history` (global observability admin)
  - `GET /v1/telemetry/resources` & `GET /v1/telemetry/resources/{kind}/{id}` (tenant-scoped)
  - `POST /v1/nodes/{id}/resources` (node-authenticated ingestion)
  - Automatic persistence of node metric samples into `metric_history`
- [`crates/api/src/containers.rs`](../../crates/api/src/containers.rs):
  - Extracted `pub(super) async fn lifecycle_container_inner(...)` for safe internal recovery restarts.

### 25.2 · Checks, Incidents, Slack/PagerDuty Connectors, Diagnostics & Public Status Page
- Implemented on `feat/sprint-25-incident-integrations` in [`crates/api/src/telemetry.rs`](../../crates/api/src/telemetry.rs):
  - `GET/POST /v1/telemetry/checks`, `DELETE /v1/telemetry/checks/{id}`, `POST /v1/telemetry/checks/{id}/run`
  - `GET /v1/telemetry/incidents`
  - `GET/POST /v1/telemetry/connectors` (`slack`, `pagerduty`, `webhook`), `DELETE /v1/telemetry/connectors/{id}`, `GET /v1/telemetry/connectors/deliveries`
  - Auto-recovery hook via `lifecycle_container_inner` when a check transitions to `down` with `recovery_container_id` and `claim_recovery_slot`
  - `GET /v1/telemetry/diagnostics` (sanitized tenant diagnostics summary)
  - `GET/PUT /v1/telemetry/status-page` and public unauthenticated `GET /v1/status/{slug}` (hides internal hosts, ports, and IDs)

---

## 2. Remaining Work to Close Sprint 25 (Next Chat)

1. **25.3 · Frontend API & Status/Observability UI (`feat/sprint-25-status-page-ui` -> `sprint-25`)**:
   - Add Sprint 25 telemetry/checks/connectors/diagnostics/status-page client methods in `frontend/src/api/index.ts`.
   - Expose telemetry history, per-site/container breakdown, TCP/ping checks, Slack/PagerDuty connectors, diagnostics, and public status page view in `frontend/src/views/Dashboard/` (or `StatusPage/`) + Jest unit tests + `npm run build`.
2. **25.4 · Safe E2E & Release Qualification (`test/sprint-25-obs-e2e` -> `sprint-25`)**:
   - Run full workspace tests (`CARGO_BUILD_JOBS=2 cargo test --locked --offline --workspace`, `crates/agent`, `frontend` tests + build).
   - Run safe loopback E2E (TCP check down -> Slack/PagerDuty mock webhook delivery -> auto-recovery restart job -> public `/v1/status/{slug}` state transition) with zero leftover processes/containers.
   - Update `docs/execution/SPRINTS.md` and merge `sprint-25` -> `master`.

---

## 3. Environment & Resource Notes
- Keep `CARGO_BUILD_JOBS=2` and reuse the single `FusionPanel/target/` directory (never create parallel compiled `target/` clones).
- Clear proxy env vars (`NO_PROXY=127.0.0.1,localhost http_proxy= https_proxy= HTTP_PROXY= HTTPS_PROXY=`) when running local `fusionpanel-cli` tests or loopback `curl` probes.
- Disk state at handoff: ~143 GB free on `/`, 0 active E2E containers.

# Sprint 21 Plan — App Catalog, Node.js & Python Hosting

- **Status** · Planned / Ready for kickoff · 7 December 2026
- **Integration branch** · `sprint-21` from `master` (post-Sprint 20 `dabc5bd` / `2505fb0`)
- **Related references** · [SPRINTS_21_30_PLAN.md](SPRINTS_21_30_PLAN.md) · [SPRINTS.md](SPRINTS.md) · [HOST-03](features/host-03.md) · [CTR-03](features/ctr-03.md) · [CTR-04](features/ctr-04.md) · [CTR-08](features/ctr-08.md)

Part of the [Sprints 21–30 delivery plan](SPRINTS_21_30_PLAN.md).

## Goal

An operator can deploy a curated, digest-pinned application template from the App Catalog and launch a managed Node.js or Python runtime behind an Nginx TLS reverse proxy (zero PHP), detect upstream image updates, and cleanly remove workloads without affecting other tenants.

## Starting point and kickoff

- `master` includes Sprints 1–20 (`0.12.0-dev.1`), with single-node containers (`crates/api/src/containers.rs`, `crates/agent/src/container_driver.rs`), container deployments (`crates/api/src/deployments.rs`, `crates/agent/src/deploy_driver.rs`), and Nginx + ACME TLS (`crates/api/src/websites.rs`, `modules/hosting/`).
- Existing catalog primitives live in [`modules/app-catalog/`](../../modules/app-catalog/) (`schema/`, `dependency_solver.rs`, `installer/`, `scanner/`).
- Confirm availability of a disposable Docker daemon, local OCI registry fixture (with two tagged/digest-pinned versions for update detection), and Playwright runner before sprint-close qualification.

## Work items and branch ownership

All branches below start from `sprint-21` and all PRs target `sprint-21`. Points are relative planning estimates, including associated fixture work.

| Work item | Branch and scope | Prerequisite | Estimate |
| --- | --- | --- | --- |
| 21.1 · App Catalog API & Registry Contract | `feat/sprint-21-app-catalog-api` | Kickoff | 3 |
| 21.2 · Node.js & Python Runtime Worker | `feat/sprint-21-node-python-runtimes` | 21.1 contract merged | 5 |
| 21.3 · App Catalog & Runtime UI | `feat/sprint-21-catalog-ui` | 21.1 DTOs/routes merged | 2 |
| 21.4 · Catalog & Runtime E2E Fixture | `test/sprint-21-catalog-e2e` | 21.2 and 21.3 merged | 3 |

### 21.1 · App Catalog API & Registry Contract

**Write paths:** `crates/api/src/`, `crates/control-store/src/`, `crates/agent-protocol/src/`, and `modules/app-catalog/src/` (schema/registry metadata).

- Expose `/v1/catalog/templates` (list/inspect curated templates from `modules/app-catalog/`), `/v1/catalog/deployments` (install/uninstall template instances), and `/v1/catalog/updates` (digest-based image update check).
- Extend `/v1/websites` (or `/v1/runtimes`) contract to support `nodejs` and `python` managed runtime specifications (pinned runtime version/image digest, entrypoint, port, bounded env vars, healthcheck path) with zero PHP dependencies.
- Enforce tenant ownership, RBAC permissions (`403` for read-only/foreign tenant), idempotent install requests, and secret redaction for environment variables in DTOs and audit logs.
- **Unit acceptance:** template validation, dependency solver checks, foreign-tenant `403`, unpinned/invalid runtime rejection, and registry update-check diffing. Run:
  `CARGO_BUILD_JOBS=2 cargo test --locked --offline -p fusionpanel-api -p fusionpanel-control-store -p fusionpanel-agent-protocol`
  `CARGO_BUILD_JOBS=2 cargo test --locked --offline --manifest-path modules/app-catalog/Cargo.toml`

### 21.2 · Node.js & Python Runtime Worker

**Write paths:** `crates/agent/src/`, `modules/hosting/src/`, `modules/containers/src/`, and `integration/containers/src/`.

- Wire catalog template install/uninstall and registry digest polling in `crates/agent/src/container_driver.rs` (using `modules/app-catalog/`).
- Implement managed Node.js and Python runtime provisioning in `crates/agent/` with isolated container/process execution, loopback upstream binding, Nginx reverse-proxy vhost generation (`modules/hosting/`), and `nginx -t` pre-flight + rollback on failure.
- Stamp all catalog and runtime resources with FusionPanel tenant/workload labels so removal releases ports and vhosts cleanly without touching unmanaged workloads.
- **Unit acceptance:** Nginx upstream config generation for Node.js/Python, `nginx -t` rollback on invalid upstream, registry digest comparison, and clean resource teardown. Run:
  `CARGO_BUILD_JOBS=2 cargo test --locked --offline --manifest-path crates/agent/Cargo.toml`
  `CARGO_BUILD_JOBS=2 cargo test --locked --offline --manifest-path modules/hosting/Cargo.toml`

### 21.3 · App Catalog & Runtime UI

**Write paths:** `frontend/src/views/Containers/`, `frontend/src/views/Websites/`, `frontend/src/api/`, `frontend/src/types/`, and `frontend/src/__tests__/`.

- Add an App Catalog browser and guided template install form (showing pinned digest, required variables, and update-available badge).
- Add Node.js / Python runtime selection to the Websites / Deployments workflow with health status, port/entrypoint configuration, and confirmed uninstall.
- **Unit acceptance:** capability gating (read-only role), template variable validation, update badge rendering, and error/retry states. From `frontend/`, run:
  `CI=true npm test -- --runInBand`

### 21.4 · Catalog & Runtime E2E Fixture

**Write paths:** `tests/e2e/containers/` and `tests/e2e/hosting/`.

- Build a disposable E2E fixture with a local OCI registry, a curated catalog template, and sample Node.js and Python apps behind Nginx + TLS.
- Verify: template deploy → HTTP `200` → push newer digest to local registry → update detection surfaces new digest → clean uninstall releases ports and vhost.
- **Unit acceptance:** deterministic fixture manifest and label-scoped cleanup verification.

## Sprint integration and release gate

1. Merge 21.1 first into `sprint-21`, then 21.2 and 21.3 in parallel, followed by 21.4.
2. **Release gate:** Deploy one catalog template and one pinned Node.js/Python app behind Nginx/TLS, verify health, update detection, and clean removal with zero orphaned containers or Nginx configs, then open `sprint-21` → `master`.

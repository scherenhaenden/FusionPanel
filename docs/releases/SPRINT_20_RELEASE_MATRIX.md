# Sprint 20 Bounded Release Candidate Matrix (`v0.12.0-rc1`)

This matrix defines the supported capability boundary for the Sprint 20 Release Candidate, mapping each sprint (1–19) to its verified manifests and E2E runners.

## Supported Capabilities & Verification Gates

| Sprint | Capability | Verified Manifests | E2E Runner |
| --- | --- | --- | --- |
| 1–10 | Core control plane, RBAC, Nginx sites, TLS, DNS, Observability, Admin | `Cargo.toml`, `crates/agent/Cargo.toml`, `frontend/package.json` | `tests/e2e/observability/`, `tests/e2e/network-services/`, `tests/e2e/administration/` |
| 11–12 | Mail core hardening, Debian packaging, Safe upgrade & rollback | `crates/api/Cargo.toml`, `crates/cli/Cargo.toml`, `crates/agent/Cargo.toml` | CI + Debian packaging checks |
| 13 | Single-node pinned container lifecycle | `crates/api/Cargo.toml`, `crates/agent/Cargo.toml` | `tests/e2e/containers/run.sh` |
| 14 | Container deployments & atomic revision switch | `modules/deployments/Cargo.toml`, `crates/api/Cargo.toml`, `crates/agent/Cargo.toml` | `tests/e2e/deployments/run.sh` |
| 15 | WordPress container lifecycle | `crates/control-store/Cargo.toml`, `crates/api/Cargo.toml`, `crates/agent/Cargo.toml` | `tests/e2e/wordpress/run.sh` |
| 16 | Scheduled backup & independent restore | `modules/backups/Cargo.toml`, `crates/api/Cargo.toml`, `crates/agent/Cargo.toml` | `tests/e2e/data/run.sh` |
| 17 | Remote nodes & failure recovery | `crates/control-store/Cargo.toml`, `crates/api/Cargo.toml`, `crates/agent/Cargo.toml` | `tests/e2e/nodes/run.sh` |
| 18 | Host security policies & secret rotation | `crates/control-store/Cargo.toml`, `crates/api/Cargo.toml`, `crates/agent/Cargo.toml` | `tests/e2e/security/run.sh` |
| 19 | Assisted CloudPanel migration & cutover/rollback | `modules/migration/Cargo.toml`, `crates/control-store/Cargo.toml`, `crates/api/Cargo.toml`, `crates/agent/Cargo.toml` | `tests/e2e/migration/run.sh` |

## Explicit Bounded Exclusions

- **PHP-FPM / Multi-PHP runtime management**: Deferred (Priority 20 / Sprint 30); not part of `v0.12.0-rc1`.

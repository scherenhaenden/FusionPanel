# FusionPanel `v0.12.0-rc1` Compatibility Matrix

## Control Plane & Schema

- **Release Candidate:** `v0.12.0-rc1` (Sprints 1–20)
- **Control-Store SQLite Schema:** `PRAGMA user_version = 18`
- **Agent Protocol:** `fusionpanel-agent-protocol` (`0.12.0-dev.1`)
- **Frontend:** React + Vite (`frontend/dist`)

## Supported Runtime Modes

| Capability | Status | Verification Reference |
| --- | --- | --- |
| Static & reverse-proxy Nginx sites + ACME TLS | Supported | [SPRINT_20_RELEASE_MATRIX.md](../SPRINT_20_RELEASE_MATRIX.md) |
| Mail core (Postfix/Dovecot/DKIM) & Debian packaging | Supported | [SPRINT_20_RELEASE_MATRIX.md](../SPRINT_20_RELEASE_MATRIX.md) |
| Pinned Docker containers & atomic deployments | Supported | `tests/e2e/containers/run.sh`, `tests/e2e/deployments/run.sh` |
| WordPress container lifecycle | Supported | `tests/e2e/wordpress/run.sh` |
| Scheduled backups & independent restore | Supported | `tests/e2e/data/run.sh` |
| Multi-node job leasing & failure recovery | Supported | `tests/e2e/nodes/run.sh` |
| Host security policy revisions & secret rotation | Supported | `tests/e2e/security/run.sh` |
| Assisted CloudPanel migration & cutover/rollback | Supported | `tests/e2e/migration/run.sh` |
| PHP-FPM / Multi-PHP runtime management | Deferred (Priority 20 / Sprint 30) | Out of `v0.12.0-rc1` scope |

## Related Documentation

- [SPRINT_20_RELEASE_MATRIX.md](../SPRINT_20_RELEASE_MATRIX.md)
- [SPRINT_20_BUDGETS.md](../../qualification/performance/SPRINT_20_BUDGETS.md)
- [OPERATOR_RECOVERY_HANDBOOK.md](../../operations/OPERATOR_RECOVERY_HANDBOOK.md)

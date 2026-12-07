# FusionPanel Operator & Recovery Handbook (`v0.12.0-rc1`)

Runbook for installing, upgrading, backing up, and recovering FusionPanel across Sprints 1–20.

## 1. Bootstrap & Service Startup

```bash
fusionpanel-cli --json bootstrap operator \
  --database-url /var/lib/fusionpanel/fusionpanel.db \
  --username admin \
  --password '<strong-password>'
```

Verify control-plane health:

```bash
curl -fsS http://127.0.0.1:8080/v1/health
```

## 2. Safe Upgrade & Rollback (Sprint 12)

- Control-store SQLite migrations are forward-only per `PRAGMA user_version` (`18` in `v0.12.0-rc1`).
- Always snapshot `fusionpanel.db` before upgrading binaries/packages.
- On package or health failure, restore the pre-upgrade `fusionpanel.db` snapshot and downgrade to the previous package version before restarting `fusionpanel-api` and `fusionpanel-agent`.

## 3. Scheduled Backup & Independent Restore (Sprint 16)

- Backups are triggered via `/v1/backups` or `/v1/backup-schedules` and verified with SHA-256 checksums.
- Independent restore (`POST /v1/backups/{id}/restore`) stages artifacts into an isolated target path without overwriting live active sites unless explicitly confirmed.

## 4. Remote Node Failure Recovery (Sprint 17)

- Register and inspect nodes via `/v1/nodes/register` and `/v1/nodes`.
- Node job leases (`POST /v1/jobs/claim` / `POST /v1/jobs/{id}/complete`) enforce `lease_token` fencing so stale workers cannot overwrite a reassigned job.
- To recover an offline node, rotate or re-provision its node token and re-run `fusionpanel-agent` against `/v1/nodes/{id}/heartbeat`.

## 5. Host Security Policy Rollback & Secret Rotation (Sprint 18)

- Firewall policy changes (`POST /v1/security/policies/apply`) require `expected_revision` optimistic locking and reject management port (`22`) lockouts (`400 Bad Request`).
- Unconfirmed policy revisions auto-revert on `confirm_timeout_secs` or manually via `POST /v1/security/policies/{id}/rollback`.
- Scoped secrets rotated via `POST /v1/security/secrets/rotate` are never echoed in API responses, job payloads, or audit logs.

## 6. Assisted Migration Cutover & Rollback (Sprint 19)

- CloudPanel exports require preflight inspection (`POST /v1/migrations`) and explicit operator approval (`POST /v1/migrations/{id}/approve`) before staging.
- Staging (`POST /v1/migrations/{id}/stage`) verifies the bundle SHA-256 without modifying the source archive.
- If post-cutover checks fail, invoke `POST /v1/migrations/{id}/rollback` (`expected_revision`) to return to `rolled_back_to_source` with the source archive intact.

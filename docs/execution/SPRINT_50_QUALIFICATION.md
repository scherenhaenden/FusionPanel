# Sprint 50 production qualification

Run `python3 scripts/qualification-v2/qualify.py --output /path/outside/checkout/new-run`
from a clean checkout with at least 10 GiB free on the output filesystem. Rust
compilation is limited to two jobs and tests to two threads. Install frontend
dependencies from the lockfile first. Rust auditing requires cargo-audit and network
access. Missing tools are blocked. Logs may contain environment details.

A selected `--gate` run provides partial evidence only. Full qualification remains
blocked until dedicated isolated fixtures implement partition, node kill, disk
full, database failover, disaster recovery and scale gates. Dependabot review and
verification of signed artifacts require real remote evidence. Never interpret a
partial run as approval to release.

Before publishing `v2.0.0`, verify the exact commit, all CI checks, zero moderate
or higher advisories, signed packages and SLSA provenance, AGPL notices, and the
successful multi-node and recovery exercises.

## Cross-sprint evidence checkpoint (2026-12-16)

Sprint 46 job migration was merged in [PR #873](https://github.com/scherenhaenden/FusionPanel/pull/873)
at `7faa9e0afe2e5ac40e21466561ee1888af68cc02`. The
[hosted PostgreSQL contract](https://github.com/scherenhaenden/FusionPanel/actions/runs/49781822525)
passed on PR head `a00e5ae`. It covered the offline queue contract and two
online cases using a private TLS PostgreSQL instance and SQLite WAL. The
online cases exercised concurrent SQLite changes, replay, the persistent
source fence, failure after the SQLite commit, and a successful retry with
the source data intact.

The online operation requires an existing WAL source. The final reconciliation
holds a SQLite write lock whose duration depends on the changed jobs and logs.
Clients must reconnect to the integrated PostgreSQL API after cutover.
Cross-database commits are not atomic. An interrupted or ambiguous commit
requires an operator to inspect the destination and source identity before
retrying. This evidence does not establish uninterrupted client requests,
automatic recovery, multi-node failover or full Sprint 50 production
qualification.

At this checkpoint [PR #874](https://github.com/scherenhaenden/FusionPanel/pull/874)
(real Debian extraction and ABI across Debian and Ubuntu) and
[PR #875](https://github.com/scherenhaenden/FusionPanel/pull/875)
(PHP-FPM isolation with real non-root UIDs) remain open. Their results are
pending merge and verification against the integrated sprint commit.

## Recovery and provenance checkpoint (2026-12-16)

The following hosted runs completed successfully at exact commit
`07cd1e7c1ddaf0e2ef3a0d074942069b5567cc42`.

- [PostgreSQL chaos](https://github.com/scherenhaenden/FusionPanel/actions/runs/49818807569)
  exercised isolated infrastructure partition, node kill, manual promotion,
  backup restore and bounded disk-full behavior. Promotion was manual. This
  does not establish automatic application failover or separate-host recovery.
- [Release provenance dry-run](https://github.com/scherenhaenden/FusionPanel/actions/runs/49818813949)
  signed and verified a source archive and rejected tampering and an unrelated
  key. The key was ephemeral on the runner. Official release identity,
  independently trusted signing, package provenance and publication remain
  separate gates.
- [SQLite disk-full recovery](https://github.com/scherenhaenden/FusionPanel/actions/runs/49818819963)
  exercised real `SQLITE_FULL` through a connection page limit, checked
  integrity and committed data after reopening, and verified a subsequent
  write. It did not fill the host filesystem.

[PR #914](https://github.com/scherenhaenden/FusionPanel/pull/914), merged at
`f258e8418b6803f379d9b3094dbe9630a892b3d4`, passed the
[API/SQLite recovery fixture](https://github.com/scherenhaenden/FusionPanel/actions/runs/49818976690)
on PR head `b97145495d88cecaf3954c0c0aeadab6d4378f87`. Two real API
processes shared a disposable SQLite database. The test cut a loopback proxy
connection, killed the primary, manually switched the proxy to the secondary,
restored an online snapshot to a separate file and checked tenant-scoped
website records and a post-restore write across restart. Tenant records were
seeded in the fixture. The test does not qualify separate hosts, PostgreSQL
application failover or automatic routing. Writes committed after the
snapshot are absent from the restored database, as expected for this recovery
point.

## Audit and scale checkpoint (2026-12-16)

The coordinator audited the six tracked Cargo lockfiles at
`7836ae53f98fbae40d9c047ff6ff7b6287617765` using the project-pinned
cargo-audit 0.23.0. The audit exited successfully with no vulnerability findings.
The unmaintained chrono advisory RUSTSEC-2026-0543 remains a maintenance warning
without an available upgrade. Lockfile-only npm audits for the frontend and
browser test packages reported zero vulnerabilities. These are local audit
results and depend on the advisory database at execution time.

The [bounded scale run](https://github.com/scherenhaenden/FusionPanel/actions/runs/49819234621)
succeeded at `07cd1e7c1ddaf0e2ef3a0d074942069b5567cc42`. It measured one
SQLite ControlStore process with 10, 100 and 500 tenants, 20 resources per
tenant, and three warm list rounds. It checked persisted records and tenant
scope. It does not measure concurrent API traffic, distributed scale or
production capacity. The subsequent `f258e84` and `7836ae5` commits added
recovery fixtures and documentation, without rerunning that benchmark.

## Security remediation checkpoint (2026-12-16)

[PR #931](https://github.com/scherenhaenden/FusionPanel/pull/931) was
merged into the sprint branch at `25097b7e4a5d9dc2693da0168456a191cf2e2b8f`.
The [focused hosted run](https://github.com/scherenhaenden/FusionPanel/actions/runs/49833323928)
passed the locked frontend/browser dependency installation, glob regression
cases, API Jest coverage and the Prometheus TextEncoder regression. The
tracked lockfiles no longer contain the affected protobuf dependency.

[PR #932](https://github.com/scherenhaenden/FusionPanel/pull/932) was
merged at `5de95c42fb1188097002395c0e21ab98d2571df1`. Its
[focused hosted run](https://github.com/scherenhaenden/FusionPanel/actions/runs/49834161941)
passed the job access regression. Tenant sessions can read only their own
scoped jobs, while global enqueue and reconciliation require a global
administrator.

The three moderate Dependabot alerts on the default branch were still open
at this checkpoint. The fixes require an authorized sprint release to master
and subsequent GitHub reevaluation. Neither these focused runs nor the
earlier manual-promotion drill establish automatic multi-host failover,
external security sign-off or a signed production release.

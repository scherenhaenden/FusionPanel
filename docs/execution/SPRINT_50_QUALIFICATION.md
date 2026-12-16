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

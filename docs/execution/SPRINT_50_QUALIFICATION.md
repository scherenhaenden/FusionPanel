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

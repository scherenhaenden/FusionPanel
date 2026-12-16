# Sprint 49 qualification

The integrated candidate at `29f2dbe9c5ef9f5ea33aec3f734c86f457ac95d6`
passed the [changed-manifest CI matrix](https://github.com/scherenhaenden/FusionPanel/actions/runs/49811309442)
and [live signed plugin acceptance](https://github.com/scherenhaenden/FusionPanel/actions/runs/49811315688).
The candidate was merged in [PR #903](https://github.com/scherenhaenden/FusionPanel/pull/903)
as `0952b833421eff266b36bc70d15bd732e000a0c2`. The two trees were verified identical.

The acceptance process starts the real API against a private SQLite database.
It signs a sample manifest, installs and invokes its WASM hook, rejects an
invalid signature and an unapproved hook, and verifies that WASI host imports
are unavailable. It checks durable dispatch and the dashboard extension slot.
It synchronizes and refreshes the pinned custom Git catalog and rejects path
traversal. The signing key and database are disposable. The Git feed uses the
public repository over the network.

The test does not qualify an external OCI registry or production signing
infrastructure. The release gate covers a signed sample, least-privilege
isolation, rejection of unauthorized plugins and a custom catalog feed.

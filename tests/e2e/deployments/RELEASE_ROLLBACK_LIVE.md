# Release rollback qualification

The hosted Sprint 46 workflow exercises the agent's real promotion and rollback
entry points, state persistence, HTTP health checks and file route switcher.
A loopback HTTP proxy forwards to the route selected by the agent. Three small
scratch images are built from distinct local Git revisions with rootless
Podman. The test-only Docker CLI adapter resolves verified OCI manifest digests
to the corresponding local image IDs and executes real Podman operations.
It adds restrictions to the containers and disallows image pulls.

The test observes A, B and A through the proxy, rejects an unhealthy rollback
while preserving A and checks duplicate rollback idempotency. The workflow
requires a GitHub-hosted non-root runner, rootless Podman with slirp4netns,
working user namespaces and cgroups, a static C toolchain and 10 GiB free
for the scoped Cargo target. Missing prerequisites fail the job.

This is a driver-level qualification. The local Git revisions are not a signed
webhook, the proxy is a fixture rather than Nginx, and the Podman adapter does
not qualify production Docker. API authorization, two-person approval,
scheduled releases, persistent-volume policy, interruption recovery and
browser workflows remain outside this test. Sprint 43 has separate hosted
Git-to-Podman preview evidence. The full Sprint 46 release gate remains open
until the other required journeys and variants are independently verified.

The job removes its isolated Podman containers and images and stops only
verified task-owned pause processes. It then removes its scratch and Cargo
target directories. Cleanup failure fails the job.

## Blue-green volume guard

Before staging a new revision, the deployment driver inspects the pinned
image configuration and rejects any declared VOLUME. If the image is not
cached it pulls the pinned reference and inspects it before proceeding.
Inspection errors fail closed. No existing container or volume is removed
on rejection. This conservative policy does not classify safe shared
storage or provide volume migration.

The separate hosted volume-guard lane builds a real image declaring VOLUME
with rootless Podman, serves the active revision through the fixture proxy,
and checks rejection, unchanged route and state, and preserved existing
volume data. The test-only Docker adapter resolves verified OCI references
to the isolated Podman store. Production Docker and persistent-volume
migration remain unqualified.

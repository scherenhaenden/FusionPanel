# Sprint 42 user-space checks

The workflow checks driver declarations and compiles the agent as an
unprivileged user. A small dependency-free Rust harness also extracts and
tests the exact pure validation helpers for DNS names, site identities and
Restic paths and endpoints. It compiles into a temporary directory, runs with
one test thread and removes the directory afterward. The extraction is limited
to these named helpers, so it does not exercise complete driver operations.

The workflow does not install packages, start or reload services,
use elevated privileges, contact production services, or exercise host
mutations. Cargo may download pinned dependencies and create build artifacts
in the designated temporary target directory.

The live acceptance gates remain **BLOCKED**. Signed DNS answers, mail
relay and milter behavior, PHP-FPM tenant isolation through Nginx,
WordPress checksum staging, isolated Redis and Restic backup/restore need
independently provisioned disposable services and separate authorization
for their host operations. Source presence and compilation do not establish
those outcomes.

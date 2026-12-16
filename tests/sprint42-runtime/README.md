# Sprint 42 user-space checks

The workflow checks driver declarations and compiles the agent as an
unprivileged user. It does not install packages, start or reload services,
use elevated privileges, contact production services, or exercise host
mutations. Cargo may download pinned dependencies and create build artifacts
in the designated temporary target directory.

The live acceptance gates remain **BLOCKED**. Signed DNS answers, mail
relay and milter behavior, PHP-FPM tenant isolation through Nginx,
WordPress checksum staging, isolated Redis and Restic backup/restore need
independently provisioned disposable services and separate authorization
for their host operations. Source presence and compilation do not establish
those outcomes.

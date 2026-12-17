# Sprint 46 PostgreSQL live acceptance

The same-repository `feat/s46-runtime` pull request runs the integration test
on a GitHub-hosted runner. The fixture generates a private CA and a localhost
server certificate, starts one bounded PostgreSQL container bound to loopback,
and removes only its labeled container and temporary files. No secrets or
production services are required.

The test uses the public control-store API for a real SQLite snapshot, change
replay, resource fencing and activation, PostgreSQL resource access, and
competing leader leases. It also checks the live TLS session and rejects an
untrusted CA and a hostname mismatch. Only the resource backend is activated.
Other feature repositories remain SQLite-specific. This fixture does not test
mTLS agent enrollment, WireGuard connectivity, multi-host failover or recovery
from a killed process.

Run only through the restricted hosted workflow. A missing prerequisite fails
the job. The fixture intentionally rejects local and self-hosted execution.

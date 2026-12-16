# Sprint 44 browser acceptance

The GitHub-hosted workflow builds the real API, CLI and frontend, then starts one
resource-limited container without host mounts or privileged mode. OpenSSH runs
inside it with a disposable unprivileged account, generated keys and pinned host
key. The API's root-owned inventory is provisioned only inside the container.
No production credentials or services are used.

Playwright signs in, verifies the persisted brand across logout, login and reload,
executes a command in the actual browser SSH terminal, and reads a real
unprivileged agent's system.info output from the authenticated job SSE endpoint.
It then checks the build log stream in Deployments. The API's existing build trigger simulates build
execution. The real agent job SSE check does not qualify build execution. A controlled SQLite producer appends a second log entry to verify
that the real API and browser deliver an incremental SSE event. This does not
qualify execution of an external CI build, remote SSH connectivity, or a
production deployment. The fixture fails if the real services or UI fail.

The runner refuses execution outside GitHub-hosted Actions. Cleanup removes only
the invocation's labeled container and the workflow's labeled image.

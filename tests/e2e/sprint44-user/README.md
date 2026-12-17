# Unprivileged Sprint 44 acceptance

On a disposable GitHub-hosted runner, the fixture starts a loopback-only
unprivileged OpenSSH server and the real API. Playwright checks interactive
terminal input and output, branding after logout and reload, and incremental
build SSE. The stream receives output from a real local C compilation and
execution, persisted by the fixture producer.

The current API build trigger still simulates the build. The fixture replaces
that simulated record's logs and status with the compiler's output. This
qualifies the browser transport and local compiler fixture, and leaves actual
production CI/CD execution unverified.

The opt-in API feature is solely for this hosted fixture. It accepts files owned
by the current non-root runner only within a private directory under its home,
and only a loopback SSH target for the current user. Default builds retain the
root-owned inventory requirement. The runner fails when OpenSSH or the compiler
is unavailable. It removes its temporary directory and stops its child
processes on normal completion and failure. No Docker or privileged commands
are used.

# Unprivileged systemd user runtime

The hosted job first checks for a real user manager. If none is reachable,
it attempts a private user manager only when the current cgroup is writable
and systemd is booted. The private manager uses isolated runtime, home, unit
and generator paths. Missing prerequisites fail with BLOCKED diagnostics
before the package build.

When available, the job builds a Debian package with the repository's packaging
script, extracts it into private scratch, and starts the packaged API as a
uniquely named transient user service. It checks API and CLI health, frontend
serving, systemd process replacement on restart and stop. It removes only its
own transient unit, private manager and scratch. Cargo runs with two jobs.

This is user-service runtime evidence. It does not install the package, run
maintainer scripts, exercise the packaged system service's users, hardening
or privileged helper, or establish official release signing. A system-service
clean installation still requires a separately provisioned disposable system.

# PHP and HTTP rate qualification

The hosted job extracts distribution packages into a private directory without
installing host services. It starts two real unprivileged PHP-FPM masters and
one Nginx instance on loopback. The pool settings come from the production
renderer exported by the Sprint 42 test, with fixture paths relocated and
identity switching omitted for unprivileged execution.

The probe checks domain routing and PHP open_basedir restrictions, invokes the
production Nginx rate driver against a private configuration and PID, measures
a limited response, and verifies rollback after an invalid directive context.
The driver is compiled directly from its production source. The wrapper only
allows configuration tests and reloads against the fixture configuration.

The job requires a GitHub-hosted unprivileged runner, at least 10 GiB free,
and two Cargo build jobs. It stops only its own process groups and removes its
run-specific scratch directory. It does not qualify distinct operating-system
UIDs, systemd-managed PHP pools, filesystem quotas, or kernel traffic control.
The separate Sprint 42 UID fixture covers OS boundaries. Quota and tc
enforcement require an authorized privileged disposable environment.

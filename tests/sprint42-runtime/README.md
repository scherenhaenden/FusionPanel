# Sprint 42 disposable runtime acceptance

The manually dispatched workflow and same-repository `feat/s42-runtime` PR
run on a GitHub-hosted Ubuntu VM. The scripts reject other runner environments.
Set the repository variable `SPRINT42_WP_CLI_SHA256` to an independently
verified SHA-256 of the upstream WP-CLI 2.12.0 release asset. Missing or invalid
digests fail the gate before service installation.

The harness calls the actual agent host drivers. It checks signed BIND and
PowerDNS answers, Postfix/Rspamd listeners and configuration, the PHP-FPM
worker UID through Nginx, WordPress checksums, isolated Redis persistence,
staged core files, and a Restic backup and staged restore. All services are
provisioned on the disposable VM. WordPress downloads, checksum verification
and plugin installation require network access to upstream services.

This fixture does not establish public DNS delegation or DS publication,
external SMTP delivery, ACME issuance, remote Restic providers, production
traffic, or rollback under injected service failures. Failed prerequisites
and unexecuted steps are not passes. The job stops on the first failure.
Fixture-owned paths and services are removed in the always-run cleanup step;
the hosted VM is discarded after the job.

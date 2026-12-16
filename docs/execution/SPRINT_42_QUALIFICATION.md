# Sprint 42 qualification evidence

## Integrated candidate

The integrated code at `778ae381abc605274e188eb16368cf256f1ab913` passed
[CI Qualification](https://github.com/scherenhaenden/FusionPanel/actions/runs/49782579341).
The following hosted Linux acceptance runs passed on the same commit.

- [DNSSEC](https://github.com/scherenhaenden/FusionPanel/actions/runs/49804913881) exercised real BIND signing and DNS responses.
- [PHP-FPM](https://github.com/scherenhaenden/FusionPanel/actions/runs/49804922162) served FastCGI probes from two non-root tenant UIDs and checked filesystem isolation.
- [Restic](https://github.com/scherenhaenden/FusionPanel/actions/runs/49804928588) exercised encrypted backup, restore and tenant isolation.

The documentation commit following this candidate changes no executable code.
Earlier [S3](https://github.com/scherenhaenden/FusionPanel/pull/867) and
[SFTP](https://github.com/scherenhaenden/FusionPanel/pull/869) acceptance
used isolated MinIO TLS and SSH fixtures. The two PHP-FPM masters were
unprivileged and separate. B2/GCS provider IAM, production host service
activation and external DNS were not qualified by these fixtures.

No production deployment or external provider account was used.

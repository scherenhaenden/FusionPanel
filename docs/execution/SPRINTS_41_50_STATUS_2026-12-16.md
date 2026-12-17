# Sprints 41–50 qualification checkpoint

## Release status as verified on 16 December

[Interactive sprint release rings](SPRINT_RELEASE_RINGS_2026-12-16.html) track
release merges, independently of the [feature catalog](READINESS_CHECKPOINT_2026-12-16.html).
Three of ten sprint release PRs have merged to master, for Sprints
[41](https://github.com/scherenhaenden/FusionPanel/pull/834),
[42](https://github.com/scherenhaenden/FusionPanel/pull/894), and
[49](https://github.com/scherenhaenden/FusionPanel/pull/907).
The 30% figure measures release merges, not implementation completion. The
catalog's S41–S50 identifiers refer to work packages and do not identify
Sprints 41–50. The earlier checkpoint below predates these release merges.

## Historical checkpoint

Evidence available on 16 December 2026. A merged atomic PR does not constitute a
sprint release. Only [Sprint 41](https://github.com/scherenhaenden/FusionPanel/pull/834)
has a release merge to master. The release count is 1 of 10 (10%). This is not a
measure of code implementation. Remaining releases require qualification of the
final candidate under [SPRINTS.md](SPRINTS.md).

| Sprint | Evidence | Remaining qualification |
| --- | --- | --- |
| 41 | [Release #834](https://github.com/scherenhaenden/FusionPanel/pull/834), [qualification](https://github.com/scherenhaenden/FusionPanel/blob/master/docs/execution/SPRINT_41_QUALIFICATION.md) | Released. |
| 42 | [DNSSEC #842](https://github.com/scherenhaenden/FusionPanel/pull/842), [Restic and FPM #846](https://github.com/scherenhaenden/FusionPanel/pull/846), [PHP confinement #858](https://github.com/scherenhaenden/FusionPanel/pull/858), [S3 #867](https://github.com/scherenhaenden/FusionPanel/pull/867), [SFTP #869](https://github.com/scherenhaenden/FusionPanel/pull/869), [two-UID FPM #875](https://github.com/scherenhaenden/FusionPanel/pull/875) | Real isolated FastCGI probes and OS permission denial passed with two tenant UIDs. Separate FPM masters were used. Host service activation, B2, GCS and provider-specific IAM remain unqualified. [CI](https://github.com/scherenhaenden/FusionPanel/actions/runs/49782071884). |
| 43 | [Webhook runtime #855](https://github.com/scherenhaenden/FusionPanel/pull/855), [Compose and trace #847](https://github.com/scherenhaenden/FusionPanel/pull/847), [preflight #862](https://github.com/scherenhaenden/FusionPanel/pull/862), [master sync #878](https://github.com/scherenhaenden/FusionPanel/pull/878) | [Changed matrix](https://github.com/scherenhaenden/FusionPanel/actions/runs/49792131334) passed. Real Git build to running preview still requires a provisioned rootless builder. |
| 44 | [Browser acceptance #848](https://github.com/scherenhaenden/FusionPanel/pull/848), [master sync #879](https://github.com/scherenhaenden/FusionPanel/pull/879) | [Matrix](https://github.com/scherenhaenden/FusionPanel/actions/runs/49785115946) and [live browser](https://github.com/scherenhaenden/FusionPanel/actions/runs/49792917436) passed for SSH, branding and streamed logs. Logs use a local compiler fixture. Production build execution remains unqualified. |
| 45 | [Real package #849](https://github.com/scherenhaenden/FusionPanel/pull/849), [APT client #861](https://github.com/scherenhaenden/FusionPanel/pull/861), [package matrix #874](https://github.com/scherenhaenden/FusionPanel/pull/874), [master sync #880](https://github.com/scherenhaenden/FusionPanel/pull/880) | [Package matrix](https://github.com/scherenhaenden/FusionPanel/actions/runs/49792380106) passed on Debian 12/13 and Ubuntu 24.04 with the same package and non-root smoke checks. Clean systemd installs, reboot and official signing remain unqualified. |
| 46 | [Resource cutover #854](https://github.com/scherenhaenden/FusionPanel/pull/854), [fenced leader #859](https://github.com/scherenhaenden/FusionPanel/pull/859), [mTLS #864](https://github.com/scherenhaenden/FusionPanel/pull/864), [job API #868](https://github.com/scherenhaenden/FusionPanel/pull/868), [online jobs #873](https://github.com/scherenhaenden/FusionPanel/pull/873), [PG nodes #884](https://github.com/scherenhaenden/FusionPanel/pull/884), [RBAC fixture #886](https://github.com/scherenhaenden/FusionPanel/pull/886) | Online job copy and fenced cutover passed on PostgreSQL; node registry dispatch and tenant-scoped heartbeat passed. [Final changed matrix](https://github.com/scherenhaenden/FusionPanel/actions/runs/49797122869) passed. Other repositories remain SQLite-only. Full populated-panel online cutover, automatic failover and remote WAN transport remain open. |
| 47 | [Persistent billing #856](https://github.com/scherenhaenden/FusionPanel/pull/856) | [Signed webhook lifecycle](https://github.com/scherenhaenden/FusionPanel/actions/runs/49794218250) and [matrix](https://github.com/scherenhaenden/FusionPanel/actions/runs/49795043758) passed using fixture events. No external Stripe account was contacted. |
| 48 | [Kubernetes API #851](https://github.com/scherenhaenden/FusionPanel/pull/851), [browser UI #871](https://github.com/scherenhaenden/FusionPanel/pull/871), [cert-manager #877](https://github.com/scherenhaenden/FusionPanel/pull/877), [master sync #881](https://github.com/scherenhaenden/FusionPanel/pull/881) | [Matrix](https://github.com/scherenhaenden/FusionPanel/actions/runs/49785126130) and [browser](https://github.com/scherenhaenden/FusionPanel/actions/runs/49795048202) passed against a real API server and etcd. Certificate issuance passed. Running pods, live logs and metrics, real ingress and renewal remain unqualified. |
| 49 | [Live signed plugin #845](https://github.com/scherenhaenden/FusionPanel/pull/845), [master sync #882](https://github.com/scherenhaenden/FusionPanel/pull/882), [manual workflow #885](https://github.com/scherenhaenden/FusionPanel/pull/885) | [Signed WASM and custom Git feed](https://github.com/scherenhaenden/FusionPanel/actions/runs/49795987314) and [matrix](https://github.com/scherenhaenden/FusionPanel/actions/runs/49797127794) passed on the integrated candidate. |
| 50 | [Scale #853](https://github.com/scherenhaenden/FusionPanel/pull/853), [provenance dry-run #860](https://github.com/scherenhaenden/FusionPanel/pull/860), [SQLite full #863](https://github.com/scherenhaenden/FusionPanel/pull/863), [master sync #883](https://github.com/scherenhaenden/FusionPanel/pull/883) | SQLite full and recovery passed. Scale evidence is single-process SQLite. The open sync PR adds synthetic CloudPanel discovery and planning. Real export qualification remains open. Its [matrix](https://github.com/scherenhaenden/FusionPanel/actions/runs/49798181448) failed on the pre-existing missing node E2E driver; the synthetic migration tests passed. Official signing, external security sign-off, full application multi-node chaos and disaster recovery remain open. Three Dependabot alerts were open on master. |

The provenance dry-run uses an ephemeral key and does not publish a release.
The open alerts concern glob and protobuf. The Sprint 50 candidate removes
vulnerable versions from its locks, but default-branch alert closure must be
confirmed after release integration.

No production deployment, privileged host configuration or official release
publication is implied by these checks.

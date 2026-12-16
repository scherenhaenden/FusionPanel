# Sprints 41–50 qualification checkpoint

Evidence available on 16 December 2026. A merged atomic PR does not constitute a
sprint release. Only [Sprint 41](https://github.com/scherenhaenden/FusionPanel/pull/834)
has a release merge to master. Remaining releases require qualification of the
final candidate under [SPRINTS.md](SPRINTS.md).

| Sprint | Evidence | Remaining qualification |
| --- | --- | --- |
| 41 | [Release #834](https://github.com/scherenhaenden/FusionPanel/pull/834), [qualification](SPRINT_41_QUALIFICATION.md) | Review documented host evidence against release SHA. |
| 42 | [DNSSEC #842](https://github.com/scherenhaenden/FusionPanel/pull/842), [Restic and FPM #846](https://github.com/scherenhaenden/FusionPanel/pull/846), [PHP confinement #858](https://github.com/scherenhaenden/FusionPanel/pull/858) | FPM file confinement passed with one OS UID. Distinct tenant UIDs, host service activation and remote backup providers remain unqualified. |
| 43 | [Webhook runtime #855](https://github.com/scherenhaenden/FusionPanel/pull/855), [Compose and trace #847](https://github.com/scherenhaenden/FusionPanel/pull/847) | Real successful Git build to preview needs a provisioned rootless builder. [Preflight #862](https://github.com/scherenhaenden/FusionPanel/pull/862) records the missing hosted prerequisite. |
| 44 | [Browser acceptance #848](https://github.com/scherenhaenden/FusionPanel/pull/848) | Verify the final integrated candidate. SSH fixture and build-log producer limits are recorded in the PR. |
| 45 | [Real package #849](https://github.com/scherenhaenden/FusionPanel/pull/849), [APT client #861](https://github.com/scherenhaenden/FusionPanel/pull/861) | Clean systemd installs on Debian and Ubuntu, reboot and official signing remain unqualified. Fixture keys are ephemeral. |
| 46 | [Resource cutover #854](https://github.com/scherenhaenden/FusionPanel/pull/854), [fenced leader #859](https://github.com/scherenhaenden/FusionPanel/pull/859) | Two API replicas and resource maintenance promotion passed against PostgreSQL. Other repositories remain SQLite-only. Complete online cutover and WAN agent recovery are separate gates. |
| 47 | [Persistent billing #856](https://github.com/scherenhaenden/FusionPanel/pull/856) | HTTP lifecycle with signed fixture webhooks passed. No external Stripe account was contacted. Verify the final integrated candidate. |
| 48 | [Kubernetes API #851](https://github.com/scherenhaenden/FusionPanel/pull/851) | Real API server and etcd qualification passed. A worker cluster with running pods and live pod logs remains unqualified. |
| 49 | [Live signed plugin #845](https://github.com/scherenhaenden/FusionPanel/pull/845) | Signed WASM and custom Git feed passed. Verify the final integrated candidate. |
| 50 | [Scale #853](https://github.com/scherenhaenden/FusionPanel/pull/853), [provenance dry-run #860](https://github.com/scherenhaenden/FusionPanel/pull/860) | Scale evidence is single-process SQLite. Official signing, external security sign-off, full multi-node chaos and disaster recovery remain open. Three Dependabot alerts were open on master. |

The provenance dry-run uses an ephemeral key and does not publish a release.
The open alerts concern glob and protobuf. The Sprint 50 candidate removes
vulnerable versions from its locks, but default-branch alert closure must be
confirmed after release integration.

No production deployment, privileged host configuration or official release
publication is implied by these checks.

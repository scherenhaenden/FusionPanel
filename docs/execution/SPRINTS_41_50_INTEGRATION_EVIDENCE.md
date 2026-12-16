# Sprints 41–50 integration candidate

This branch combines the sprint candidates for cross-sprint verification. It is
not a signed release or a replacement for the individual sprint release gates.
The individual sprint branches remain the targets for atomic fixes.

## Local verification

- `cargo fmt --all -- --check` and standalone agent formatting passed.
- `cargo clippy --locked --workspace --all-targets -- -D warnings` and standalone
  agent Clippy passed.
- `cargo test --locked --workspace` and standalone agent tests passed, with
  348 passed, zero failed and three ignored in total.
- `npm test -- --runInBand` passed 106 tests in 33 suites. `npm run build`
  passed. The frontend source and Jest configuration used for these checks
  are included in this branch.
- Rust builds were limited to two jobs and tests to two threads. The hosted
  acceptance runs below used isolated fixtures.

## Acceptance coverage and remaining gates

| Sprint | Evidence | Remaining qualification |
| --- | --- | --- |
| 41 | [Linux fixture](https://github.com/scherenhaenden/FusionPanel/actions/runs/49751896591), [CI](https://github.com/scherenhaenden/FusionPanel/actions/runs/49763109251) | Linux fixture ran on an earlier SHA, before later quality fixes. |
| 42 | [Restic](https://github.com/scherenhaenden/FusionPanel/actions/runs/49757519514), [BIND DNSSEC](https://github.com/scherenhaenden/FusionPanel/actions/runs/49761340263) | Remote backup providers, external DNS delegation, mail, PHP-FPM and WordPress live acceptance. |
| 43 | [OTLP](https://github.com/scherenhaenden/FusionPanel/actions/runs/49754489988), [Compose](https://github.com/scherenhaenden/FusionPanel/actions/runs/49762155171) | GPU, CloudPanel, real Git builds and HTTP wake proxy. |
| 44 | [Browser SSE](https://github.com/scherenhaenden/FusionPanel/actions/runs/49761111589) | Real deployment build output and external build execution. |
| 45 | [CLI and package metadata](https://github.com/scherenhaenden/FusionPanel/actions/runs/49753408377) | Signed release and Debian/Ubuntu systemd installation VM matrix. |
| 46 | [PostgreSQL](https://github.com/scherenhaenden/FusionPanel/actions/runs/49756928064) | Full PostgreSQL ControlStore migration, application failover and WAN mesh. |
| 47 | [Billing cycle](https://github.com/scherenhaenden/FusionPanel/actions/runs/49754092600) | External Stripe acceptance. |
| 48 | [Kubernetes API](https://github.com/scherenhaenden/FusionPanel/actions/runs/49759495237) | Worker and controller workloads, metrics, TLS issuance and K3s. |
| 49 | [Plugin and catalog](https://github.com/scherenhaenden/FusionPanel/actions/runs/49754104227) | Full external ecosystem qualification. |
| 50 | [Chaos fixture](https://github.com/scherenhaenden/FusionPanel/actions/runs/49758024897), [dependency audit](https://github.com/scherenhaenden/FusionPanel/actions/runs/49758025061) | Application automatic failover, external security sign-off, scale benchmarks and signed v2.0.0. |

The standalone migration end-to-end suite remains blocked by the missing
`sanitized_server.sqlite` fixture. Hosted fixture results do not establish
production deployment readiness. Default-branch dependency alerts remain open
until the corresponding fixes reach the default branch and GitHub re-evaluates
its alerts.

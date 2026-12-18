# FusionPanel

FusionPanel is an AGPL-3.0-licensed, self-hosted control panel for Linux servers. It manages websites, containers, databases, DNS, mail, CI/CD, backups, observability, and multi-node workloads through a unified SvelteKit/TypeScript web UI, Rust HTTP API (`fusionpanel-api`), CLI (`fusionpanel-cli`), typed SDKs, and Terraform provider.

## Project status

**Enterprise GA `1.0.0` (Sprints 1–40 complete on `master`):**

| Area | Available on `master` | Verification |
| --- | --- | --- |
| Control plane & Auth | Unified `fusionpanel-api` with SQLite `ControlStore`, RBAC, TOTP/Passkeys/WebAuthn, OIDC SSO, scoped `fp_tok_` API tokens, hash-chained audit logs, and HA peers/failover | `cargo test --locked --offline --workspace` (**239 passed, 0 failed**) |
| Web UI | SvelteKit (`@sveltejs/adapter-static`) + Svelte 5 + TypeScript + Vite SPA covering Websites, Containers, Databases, DNS, Mail, Files, Cron, Backups, Deployments/CI-CD, WordPress, Migrations, Security, Observability, Status Page, Nodes, Jobs, and Administration | `npm test` (**9 files / 105 tests**, Vitest) + `npm run check` (`svelte-check`) + `npm run build` |
| Hosting, Data & Ops | Nginx/TLS/Edge optimization, OS quotas & AppArmor isolation, App Catalog & Node.js/Python/PHP-FPM, PG/MariaDB + read-only SQL explorer, Restic multi-destination backups, DNSSEC/Rspamd, Compose/GPU/sleep-wake, multi-panel/CloudPanel migrations | Verified via API E2E & store integration tests; host-level agent parity & PG HA planned in Sprints 41–50 |
| Contracts & IaC | OpenAPI 3.1 (`/v1/openapi.json`), typed SDKs (`sdks/typescript`, `sdks/python`, `sdks/rust`), Terraform provider (`sdks/terraform-provider-fusionpanel`), and GA `1.0.0` soak/DR/security/162-feature closure | Covered by `contracts_ext` & `ga_ext` E2E gates |

## Try the API and CLI locally

Use a Rust toolchain with Cargo, a POSIX-compatible shell, and OpenSSL to generate a disposable token. Run these commands from the repository root.

```sh
cargo build --locked -p fusionpanel-api -p fusionpanel-cli
```

Start the API on loopback in the background.

```sh
export FUSIONPANEL_ADMIN_TOKEN="$(openssl rand -hex 32)"
export FUSIONPANEL_LISTEN=127.0.0.1:8080
./target/debug/fusionpanel-api &
fusionpanel_api_pid=$!
```

Once the API prints `Listening on 127.0.0.1:8080`, use the same terminal to check health and list capabilities. The CLI defaults to `http://127.0.0.1:8080`. Use `--server` before the subcommand if you changed the address.

```sh
./target/debug/fusionpanel-cli health
FUSIONPANEL_TOKEN="$FUSIONPANEL_ADMIN_TOKEN" ./target/debug/fusionpanel-cli --json capabilities
```

The health command reports the service status and version. The capabilities command requires the token and lists the operations advertised by the running API. When finished, stop the API and clear the local configuration.

```sh
kill "$fusionpanel_api_pid"
unset fusionpanel_api_pid FUSIONPANEL_ADMIN_TOKEN FUSIONPANEL_LISTEN
```

## Development and testing

Run the core Rust workspace tests from the repository root.

```sh
cargo test --locked --workspace
```

For frontend development, use Node.js 20.19+ in the 20.x series or Node.js 22.12+ and npm.

```sh
cd frontend
npm ci
npm run check
npm test
npm run build
```

The root Rust workspace covers the foundation crates. Service modules and integration suites can have their own manifests and prerequisites. End-to-end suites use real binaries and services in disposable environments. A missing prerequisite is a blocked qualification run. See the [real-system test strategy](docs/testing/TEST_STRATEGY.md), [test plan](TEST_PLAN.md), and [performance qualification notes](docs/qualification/performance/README.md).

## Architecture and documentation

The architecture separates the control plane from a node agent that applies host changes. The core workspace contains domain types, the HTTP API and CLI, a versioned agent protocol, and SQLite-backed job persistence. The [architecture](ARCHITECTURE.md) describes the intended boundaries and data flows.

- [Project charter](PROJECT_CHARTER.md), [capability catalog](CAPABILITY_CATALOG.md), and [roadmap](ROADMAP.md)
- [Sprint execution ledger](docs/execution/SPRINTS.md), [Sprints 31–40 (`1.0.0` GA)](docs/execution/SPRINTS_31_40_PLAN.md), [Sprints 41–50 (`v2.0`)](docs/execution/SPRINTS_41_50_PLAN.md), and [Sprints 51–70 (`v3.0`)](docs/execution/SPRINTS_51_70_PLAN.md)
- [Readiness snapshots](docs/execution/READINESS.md), [capability and evidence ledger](docs/execution/CAPABILITY_LEDGER.md), and [work packages](docs/execution/DELIVERY_PLAN.md)
- [Migration plan](ARCHITECTURE_AND_MIGRATION.md) and [open decisions](DECISIONS_AND_OPEN_QUESTIONS.md)
- [Feature preservation](docs/engineering/FEATURE_PRESERVATION.md) and [selectable workflow modes](docs/engineering/VARIANT_DESIGN.md)
- [Contributing](CONTRIBUTING.md) and [repository instructions](AGENTS.md)

## License

FusionPanel is licensed under the AGPL-3.0-only license. See [LICENSE](LICENSE).

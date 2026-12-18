<div align="center">
  <img src="docs/assets/fusionpanel-banner.svg" alt="FusionPanel — Your infrastructure. Your rules.">
  <h1>FusionPanel</h1>
  <p><strong>Your infrastructure. Your rules.</strong></p>
  <p>An open-source control panel for Linux infrastructure.</p>
  <p>Manage hosting, data, deployments and operations through one web UI, API and CLI.</p>
  <p>
    <a href="https://github.com/scherenhaenden/FusionPanel/actions/workflows/ci.yml"><img src="https://github.com/scherenhaenden/FusionPanel/actions/workflows/ci.yml/badge.svg?branch=master" alt="CI Qualification on master"></a>
    <a href="LICENSE"><img src="https://img.shields.io/badge/license-AGPL--3.0-blue?style=flat-square" alt="AGPL-3.0 license"></a>
    <a href="Cargo.toml"><img src="https://img.shields.io/badge/backend-Rust-dea584?style=flat-square&logo=rust&logoColor=black" alt="Rust backend"></a>
    <a href="frontend/package.json"><img src="https://img.shields.io/badge/frontend-TypeScript-3178c6?style=flat-square&logo=typescript&logoColor=white" alt="TypeScript frontend"></a>
    <a href="packaging/README.md"><img src="https://img.shields.io/badge/platform-Linux-334155?style=flat-square&logo=linux&logoColor=white" alt="Linux platform"></a>
  </p>
  <p>
    <a href="#quickstart">Quickstart</a> ·
    <a href="#capabilities">Capabilities</a> ·
    <a href="#architecture">Architecture</a> ·
    <a href="#documentation">Documentation</a> ·
    <a href="#development">Development</a>
  </p>
</div>

---

## Why FusionPanel?

FusionPanel brings hosting and infrastructure workflows together under one control plane. Use the web interface for everyday operations, the CLI for administration, and the API and SDKs for automation.

**For developers** managing applications and deployments. **For operators** responsible for servers, backups and recovery. **For teams** exploring a shared interface for hosting infrastructure.

## Capabilities

FusionPanel brings server administration into a unified control plane. The catalog defines the full scope and the evidence ledger tracks qualification by capability and mode.

| Area | Includes |
| --- | --- |
| Hosting | Websites, Nginx, TLS, runtimes and WordPress |
| Data | PostgreSQL, MariaDB, database administration and backups |
| Infrastructure | Containers, nodes, jobs and resource management |
| Networking | DNS, mail and edge configuration |
| Delivery | Git-based deployments, build logs and rollback workflows |
| Security | Identity, scoped access, audit trails and security controls |
| Operations | Observability, alerts, recovery and migration workflows |
| Integrations | HTTP API, CLI, typed SDKs and Terraform provider |

Availability depends on the selected mode, host prerequisites and qualification evidence. Consult the [capability ledger](docs/execution/CAPABILITY_LEDGER.md) and [readiness report](docs/execution/READINESS.md) before relying on a workflow in production.

## Quickstart

### Run the API and CLI locally

You need Rust with Cargo, a POSIX-compatible shell and OpenSSL. From the repository root, build the local binaries.

```sh
cargo build --locked -p fusionpanel-api -p fusionpanel-cli
```

Start the API on loopback with a disposable token. Keep this terminal open for the following commands.

```sh
export FUSIONPANEL_ADMIN_TOKEN="$(openssl rand -hex 32)"
export FUSIONPANEL_LISTEN=127.0.0.1:8080
./target/debug/fusionpanel-api &
fusionpanel_api_pid=$!
```

Once the API is listening, check its health and list its advertised capabilities.

```sh
./target/debug/fusionpanel-cli health
FUSIONPANEL_TOKEN="$FUSIONPANEL_ADMIN_TOKEN" ./target/debug/fusionpanel-cli --json capabilities
```

The CLI defaults to `http://127.0.0.1:8080`. Use `--server` before the subcommand for a different address. The token grants administrative access, so keep it private.

When finished, stop the local process and clear the variables.

```sh
kill "$fusionpanel_api_pid"
unset fusionpanel_api_pid FUSIONPANEL_ADMIN_TOKEN FUSIONPANEL_LISTEN
```

### Install a package

See the [packaging guide](packaging/README.md) for Debian-compatible x86_64 packages, prerequisites and version-specific installation. Review the [operator handbook](docs/operations/OPERATOR_HANDBOOK.md) and [recovery handbook](docs/operations/OPERATOR_RECOVERY_HANDBOOK.md) before deploying to a server.

## Security and access

FusionPanel includes identity and scoped access controls, audit capabilities and node-agent boundaries. Check the [security qualification](docs/qualification/security/README.md) for what has been tested and its remaining gaps.

The bootstrap token used by the local API quickstart is an administrative API credential. The web login asks for a username and password. Consult the [operator recovery handbook](docs/operations/OPERATOR_RECOVERY_HANDBOOK.md) for its release-specific bootstrap procedure, and verify those instructions against the installed version.

## API and automation

The API advertises an OpenAPI contract at `/v1/openapi.json`. Explore the [TypeScript](sdks/typescript), [Python](sdks/python), and [Rust](sdks/rust) SDKs, and the [Terraform provider](sdks/terraform-provider-fusionpanel/README.md). The quickstart above demonstrates an authenticated CLI request.

## Architecture

The control plane exposes the API and coordinates work. Node agents apply host changes through typed requests. The web UI, CLI and SDKs provide client access.

```mermaid
flowchart LR
    UI[Web UI] --> API[Control plane API]
    CLI[CLI / SDKs] --> API
    API --> Store[(Control state / jobs)]
    API --> Agent[Node agent]
    Agent --> Host[Linux services and resources]
```

The diagram shows the main responsibilities at a high level. See the [architecture overview](ARCHITECTURE.md), [module contracts](docs/engineering/MODULE_CONTRACTS.md) and [migration design](ARCHITECTURE_AND_MIGRATION.md) for boundaries and limitations.

## Documentation

| Audience | Start here |
| --- | --- |
| Operators | [Operator handbook](docs/operations/OPERATOR_HANDBOOK.md) · [Recovery handbook](docs/operations/OPERATOR_RECOVERY_HANDBOOK.md) · [Packaging](packaging/README.md) |
| Product and business | [Project charter](PROJECT_CHARTER.md) · [Roadmap](ROADMAP.md) · [Capability catalog](CAPABILITY_CATALOG.md) |
| Architects | [Architecture](ARCHITECTURE.md) · [Decisions](DECISIONS_AND_OPEN_QUESTIONS.md) · [Workflow variants](docs/engineering/VARIANT_DESIGN.md) |
| Developers | [Contributing](CONTRIBUTING.md) · [Module contracts](docs/engineering/MODULE_CONTRACTS.md) · [Versioning](docs/engineering/VERSIONING.md) |
| Quality and security | [Test strategy](docs/testing/TEST_STRATEGY.md) · [Test plan](TEST_PLAN.md) · [Security qualification](docs/qualification/security/README.md) |
| Project status | [Readiness](docs/execution/READINESS.md) · [Evidence ledger](docs/execution/CAPABILITY_LEDGER.md) · [Documentation status](docs/execution/DOCUMENTATION_STATUS_2026-12-18.md) |

The documentation status inventory tracks gaps in the end-user guide, accessibility, security and other areas. The operator guides are intended for administration and recovery.

## Development

### Backend

```sh
cargo test --locked --workspace
```

The root workspace covers the foundation crates. Some modules and integration suites have independent manifests and additional prerequisites.

### Frontend

Use Node.js 20.19+ in the 20.x series or Node.js 22.12+ and npm.

```sh
cd frontend
npm ci
npm run check
CI=true npm test
npm run build
```

### Qualification

Real-system tests require disposable services or VMs. Follow the [test strategy](docs/testing/TEST_STRATEGY.md) for prerequisites, evidence and blocked runs. Do not run privileged host-mutation tests on a workstation or production server.

## Project status and roadmap

Use the [readiness report](docs/execution/READINESS.md) and [capability ledger](docs/execution/CAPABILITY_LEDGER.md) to review evidence and outstanding qualification. The [roadmap](ROADMAP.md) describes planned delivery. The [documentation inventory](docs/execution/DOCUMENTATION_STATUS_2026-12-18.md) records the dated assessment and outstanding user-guide work.

## Contributing

Read [CONTRIBUTING.md](CONTRIBUTING.md) and [AGENTS.md](AGENTS.md) before opening a change. Include the affected capability, test evidence, environment and known limitations in your pull request.

## License

FusionPanel is distributed under [AGPL-3.0-only](LICENSE).

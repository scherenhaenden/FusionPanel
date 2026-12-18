<div align="center">
  <img src="docs/assets/fusionpanel-banner.svg" alt="FusionPanel — Your infrastructure. Your rules.">
  <h1>FusionPanel</h1>
  <p>An open-source control panel for Linux infrastructure.</p>
  <p>Manage hosting, data, deployments and operations through one web UI, API and CLI.</p>
  <p>
    <a href="https://github.com/scherenhaenden/FusionPanel/actions/workflows/ci.yml"><img src="https://github.com/scherenhaenden/FusionPanel/actions/workflows/ci.yml/badge.svg?event=pull_request" alt="CI qualification on pull requests"></a>
    <a href="LICENSE"><img src="https://img.shields.io/badge/license-AGPL--3.0-blue?style=flat-square" alt="AGPL-3.0 license"></a>
    <a href="Cargo.toml"><img src="https://img.shields.io/badge/backend-Rust-dea584?style=flat-square&logo=rust&logoColor=black" alt="Rust backend"></a>
    <a href="frontend/package.json"><img src="https://img.shields.io/badge/frontend-TypeScript-3178c6?style=flat-square&logo=typescript&logoColor=white" alt="TypeScript frontend"></a>
    <a href="packaging/README.md"><img src="https://img.shields.io/badge/platform-Linux-334155?style=flat-square&logo=linux&logoColor=white" alt="Linux platform"></a>
    <a href="https://github.com/scherenhaenden/FusionPanel/releases"><img src="https://img.shields.io/github/v/release/scherenhaenden/FusionPanel?include_prereleases&amp;style=flat-square" alt="Latest release"></a>
    <a href="https://github.com/scherenhaenden/FusionPanel/stargazers"><img src="https://img.shields.io/github/stars/scherenhaenden/FusionPanel?style=flat-square" alt="GitHub stars"></a>
    <a href="https://github.com/scherenhaenden/FusionPanel/graphs/contributors"><img src="https://img.shields.io/github/contributors/scherenhaenden/FusionPanel?style=flat-square" alt="Contributors"></a>
    <a href="https://github.com/scherenhaenden/FusionPanel/commits/master"><img src="https://img.shields.io/github/last-commit/scherenhaenden/FusionPanel/master?style=flat-square" alt="Last commit"></a>
  </p>
  <p>
    <a href="docs/execution/DOCUMENTATION_STATUS_2026-12-18.md"><img src="https://img.shields.io/badge/docs%20coverage%20(Dec%2018)-62.5%25-7c3aed?style=flat-square" alt="Historical documentation coverage 62.5 percent"></a>
    <a href="https://github.com/scherenhaenden/FusionPanel/actions/workflows/package.yml"><img src="https://github.com/scherenhaenden/FusionPanel/actions/workflows/package.yml/badge.svg" alt="Package workflow"></a>
    <a href="https://github.com/scherenhaenden/FusionPanel/actions/workflows/s50-dependency-audit.yml"><img src="https://github.com/scherenhaenden/FusionPanel/actions/workflows/s50-dependency-audit.yml/badge.svg" alt="Dependency audit workflow"></a>
  </p>
  <p>
    <a href="#quickstart">Quickstart</a> ·
    <a href="#capabilities">Capabilities</a> ·
    <a href="#architecture">Architecture</a> ·
    <a href="#documentation">Documentation</a> ·
    <a href="#project-readiness">Readiness</a> ·
    <a href="#development">Development</a> ·
    <a href="https://github.com/scherenhaenden/FusionPanel/releases">Releases</a>
  </p>
</div>

---

## Why FusionPanel?

Manage application hosting, infrastructure and day-to-day operations from a common control plane. FusionPanel combines a web console for interactive work with a Rust API, a CLI and integration contracts for automation.

| For | Use FusionPanel to explore |
| --- | --- |
| Developers | Deploy applications, inspect build jobs and manage databases |
| Agencies | Organize websites, domains, WordPress instances and customer resources |
| Infrastructure operators | Manage nodes, containers, backups, recovery and alerts |
| Platform teams | Integrate provisioning into existing API, CLI and infrastructure-as-code workflows |

## Product showcase

![FusionPanel capability map](docs/assets/fusionpanel-product-map.svg)

*Illustrated product map based on the actual route inventory. The panel includes individual screens for websites, databases, containers, security, backups, deployments and observability.*

<details>
<summary>Real lab capture and usability findings</summary>

The Debian 13 lab was exercised on 18 December 2026 with version 0.12.0-dev.1 (source 4aa42202). This database dialog capture records a contrast defect identified during manual testing.

<img src="docs/assets/lab-database-contrast.png" width="420" alt="Create New Database dialog with low contrast in the dark theme">

A full showcase should follow the theme and accessibility corrections. See the [user walkthrough](docs/user/GETTING_STARTED.md) for the recorded login result and current workflow limitations.

</details>

## Capabilities

| Domain | Workflows |
| --- | --- |
| **Hosting** | Websites, Nginx, TLS, PHP and application runtimes, WordPress |
| **Data** | MariaDB, PostgreSQL, database users and backups |
| **Containers** | Docker and Compose lifecycle, images, networks and volumes |
| **Networking** | DNS, mail and edge configuration |
| **Delivery** | Git-based deployments, build logs, job tracking and rollback |
| **Security** | Identity, scoped access, policy management and audit |
| **Operations** | Alerts, metrics, nodes, files, cron, recovery and migration |
| **Automation** | HTTP API, CLI, SDKs and Terraform |

Availability depends on the selected mode and host prerequisites. The [capability catalog](CAPABILITY_CATALOG.md) and [evidence ledger](docs/execution/CAPABILITY_LEDGER.md) track the complete scope.

### Feature matrix

The following scores are taken from the **16 December 2026** catalog checkpoint. Each package includes scope, implementation, unit, integration and E2E gates. A score describes its historical evidence coverage.

| Package | Score | Outstanding qualification |
| --- | ---: | --- |
| Control-plane API | 100% | Review current release evidence |
| Hosting | 80% | Real service configuration and E2E |
| Databases | 70% | End-to-end create, grants and restore |
| Backup and recovery | 80% | Independent restore workflow |
| Containers | 80% | Live end-to-end lifecycle |
| DNS | 80% | Authoritative DNS workflow |
| Mail | 80% | End-to-end delivery |
| Host security | 60% | Real enforcement and emergency access |
| Observability | 100% | Review current release evidence |
| Web interface | 70% | Real browser journeys |
| Deployment workflows | 90% | Full end-to-end release path |
| Node management | 60% | Live enrollment and placement |

[Full 63-package checkpoint](docs/execution/READINESS_TABLE_2026-12-16.md)

## Technology stack

<p>
<img src="https://img.shields.io/badge/Rust-111827?style=for-the-badge&amp;logo=rust" alt="Rust">
<img src="https://img.shields.io/badge/SvelteKit-FF3E00?style=for-the-badge&amp;logo=svelte&amp;logoColor=white" alt="SvelteKit">
<img src="https://img.shields.io/badge/TypeScript-3178C6?style=for-the-badge&amp;logo=typescript&amp;logoColor=white" alt="TypeScript">
<img src="https://img.shields.io/badge/PostgreSQL-4169E1?style=for-the-badge&amp;logo=postgresql&amp;logoColor=white" alt="PostgreSQL">
<img src="https://img.shields.io/badge/SQLite-003B57?style=for-the-badge&amp;logo=sqlite" alt="SQLite">
<img src="https://img.shields.io/badge/Linux-111827?style=for-the-badge&amp;logo=linux" alt="Linux">
</p>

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

### Install on a Debian-compatible server

1. Choose an actual tagged build from [Releases](https://github.com/scherenhaenden/FusionPanel/releases).
2. Review the [packaging guide](packaging/README.md), supported x86_64 environment and release checksums.
3. On a disposable server, run the installer as an administrator with the chosen complete release tag.

```sh
git clone https://github.com/scherenhaenden/FusionPanel.git
cd FusionPanel
read -r -p 'Complete release tag: ' release_tag
git checkout --detach "$release_tag"
sudo ./packaging/install.sh --version "$release_tag"
```

Check service health on the server.

```sh
curl -fsS http://127.0.0.1:8080/v1/health
```

### First login and first website

Follow the [first-login and website walkthrough](docs/user/GETTING_STARTED.md) to create the initial operator, connect through SSH and open the web UI. The generated API token is used for API authentication. The login form requires the operator password.

## Security and access

FusionPanel includes identity and scoped access controls, audit capabilities and node-agent boundaries. Check the [security qualification](docs/qualification/security/README.md) for what has been tested and its remaining gaps.

The bootstrap token used by the local API quickstart is an administrative API credential. The web login asks for a username and password. Consult the [operator recovery handbook](docs/operations/OPERATOR_RECOVERY_HANDBOOK.md) for its release-specific bootstrap procedure, and verify those instructions against the installed version.

## API and automation

The API advertises an OpenAPI contract at `/v1/openapi.json`. Explore the [TypeScript](sdks/typescript), [Python](sdks/python), and [Rust](sdks/rust) SDKs, and the [Terraform provider](sdks/terraform-provider-fusionpanel/README.md). The quickstart above demonstrates an authenticated CLI request.

## Architecture

The control plane exposes the API and coordinates work. Node agents apply host changes through typed requests. The web UI, CLI and SDKs provide client access.

```mermaid
flowchart LR
    subgraph Clients
      UI[Web UI]
      CLI[CLI / SDKs]
      IaC[Terraform]
    end
    subgraph ControlPlane[Control plane]
      API[HTTP API]
      Auth[Identity and authorization]
      Jobs[Job orchestration]
      Store[(Control state)]
      API --> Auth
      API --> Jobs
      Auth --> Store
      Jobs --> Store
    end
    UI --> API
    CLI --> API
    IaC --> API
    Jobs --> Agent[Authenticated node agent]
    Agent --> Host[Linux services and resources]
```

The diagram shows the main responsibilities at a high level. See the [architecture overview](ARCHITECTURE.md), [module contracts](docs/engineering/MODULE_CONTRACTS.md) and [migration design](ARCHITECTURE_AND_MIGRATION.md) for boundaries and limitations.

## Documentation

| Audience | Start here |
| --- | --- |
| End users | [Getting started](docs/user/GETTING_STARTED.md) · Full user manual in progress |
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

## Project readiness

![Readiness checkpoint and documentation coverage](docs/assets/fusionpanel-readiness.svg)

Historical catalog scores are from 16 December 2026. Documentation coverage is from 18 December 2026. The underlying score definitions and remaining gaps are recorded in the [catalog checkpoint](docs/execution/READINESS_TABLE_2026-12-16.md) and [documentation inventory](docs/execution/DOCUMENTATION_STATUS_2026-12-18.md).

## Roadmap

Use the [readiness report](docs/execution/READINESS.md) and [capability ledger](docs/execution/CAPABILITY_LEDGER.md) to review evidence and outstanding qualification. The [roadmap](ROADMAP.md) describes planned delivery. The [documentation inventory](docs/execution/DOCUMENTATION_STATUS_2026-12-18.md) records the dated assessment and outstanding user-guide work.

## Contributing

Read [CONTRIBUTING.md](CONTRIBUTING.md) and [AGENTS.md](AGENTS.md) before opening a change. Include the affected capability, test evidence, environment and known limitations in your pull request.

## Community and support

Report reproducible bugs and suggest features via [GitHub Issues](https://github.com/scherenhaenden/FusionPanel/issues). Include the version, environment, steps and expected result, with secrets removed. Follow the [contribution guide](CONTRIBUTING.md) to propose improvements. A formal support lifecycle is tracked as a documentation gap.

## License

FusionPanel is distributed under [AGPL-3.0-only](LICENSE).

# Sprints 122–131: `fusionpanel-cli` Modular Expansion Plan

This plan defines the 10-sprint roadmap for evolving `crates/cli` (`fusionpanel-cli`) from a minimal operator tool into a full-featured, modular CLI covering all FusionPanel control-plane capabilities (Sprints 51–90) while preserving 100% backward compatibility with existing commands (`health`, `capabilities`, `bootstrap`, `sites`, `backups`, `ha`, `migrations`, `audit-verify`, `ga-drill`, `iac`).

All CLI code adheres to `#![forbid(unsafe_code)]`, strict input/path validation, bounded JSON body loading, token redaction in error messages, and full `--json` machine-readable output support.

## Sprint Breakdown

| Sprint | Module / Deliverable | Scope & Capabilities |
| :--- | :--- | :--- |
| **122** | **Modular CLI Base & Generic `api` Command** (`http.rs`, `main.rs`) | Shared HTTP client (`HttpMethod`, `ApiCall`, `parse_body_arg`, `validate_api_path`, `execute_api_call`), `fusionpanel-cli api <METHOD> <PATH>` with `--body` (`@file` or inline JSON), `--idempotency-key`, `--tenant-id` |
| **123** | **Edge, DNS & Zero-Trust Commands** (`edge.rs`) | Anycast DNS zones/records, Zero-Trust mTLS & ephemeral bastion sessions, S3 object storage buckets |
| **124** | **Compliance & Bare-Metal Commands** (`infra.rs`) | Compliance evidence export/verification, bare-metal PXE/cloud-init provisioning & inventory |
| **125** | **Managed PaaS Commands** (`paas.rs`) | HA PostgreSQL/MariaDB clusters, Redis Sentinel & NATS/RabbitMQ brokers, WASM isolates, OCI registry & Cosign, GitOps fleet |
| **126** | **AI, GPU & Vector/MCP Commands** (`ai.rs`) | AI/GPU inference endpoints, distributed training/NCCL jobs, managed Vector/RAG stores, AI agent sandbox & MCP gateway |
| **127** | **FinOps, AIOps & Carbon Commands** (`finops.rs`) | Cost/energy metering reports, AIOps self-healing policies, carbon-aware placement, GPU capacity marketplace |
| **128** | **Mesh, Federation & DR Commands** (`federation.rs`) | Multi-org federation, cellular control plane, air-gapped sovereign bundles, live migration, active-active fencing |
| **129** | **Fleet, Post-Quantum & eBPF Commands** (`security.rs`) | Live kernel patching (`kpatch`), SIEM/forensics streams, PQ SPIFFE rotation, confidential computing, eBPF LSM & continuous profiling |
| **130** | **Governance, IaC & Chaos Commands** (`governance.rs`) | OpenTofu/Terraform & Crossplane parity, OPA/Rego & CEL admission policies, enterprise billing v2, SLSA L4 attestation, chaos & GameDays v2 |
| **131** | **CLI E2E Qualification, Shell Completions & Release Gate** | Cross-command integration tests, shell completion generation (`bash`/`zsh`/`fish`), `cargo fmt`/`clippy`/`test` release gate |

## Architecture Notes

- **HTTP Layer (`crates/cli/src/http.rs`)**: Centralizes `HttpMethod`, `ApiCall`, `@file` / inline JSON body parsing (`parse_body_arg`), path traversal / query-injection validation (`validate_api_path`), and authenticated request execution (`execute_api_call`) with `X-FusionPanel-Tenant-ID`, `Idempotency-Key`, and `Authorization: Bearer` headers.
- **Backward Compatibility**: All existing top-level commands (`health`, `capabilities`, `bootstrap operator`, `sites`, `backups`, `ha`, `migrations`, `audit-verify`, `ga-drill`, `iac export`) retain their exact CLI flags, exit codes, and JSON/human output schemas.

# Sprints 112–121: Linux/Host Agent Drivers Plan (Sprints 51–90)

This plan defines the 10-sprint roadmap for implementing real Linux/host agent drivers in `crates/agent` and `crates/agent-protocol` corresponding to the control-plane capabilities delivered in Sprints 51–90.

All agent code adheres to `#![forbid(unsafe_code)]`, strict input validation, bounded command execution, and capability-aware host probing.

## Sprint Breakdown

| Sprint | Module / Deliverable | Control-Plane Scope | Host Capabilities / Tools |
| :--- | :--- | :--- | :--- |
| **112** | **Agent Protocol & v3/v4 Driver Framework** (`v3v4.rs`, `v3v4_runtime.rs`, `worker.rs`) | Foundation for Sprints 51–90 | `probe_host_capabilities()` across 20 Linux binaries & kernel/sysfs/dev paths; `dispatch_v3v4_operation()` router |
| **113** | **Edge & Cloud Driver** (`edge_cloud.*`) | Sprints 51–55 (Anycast DNS, Zero-Trust mTLS & Ephemeral Bastion, S3 Object Storage, Compliance Evidence, Bare-Metal PXE/Cloud-Init) | `coredns`, `ssh`, `restic`, `cloud-init` |
| **114** | **Managed PaaS Driver** (`managed_paas.*`) | Sprints 56–60 (HA PostgreSQL/MariaDB, Redis Sentinel & NATS/RabbitMQ, WASM Isolates, OCI Registry & Cosign, GitOps Fleet) | `patroni`, `redis-server`, `nats-server`, `wasmtime`, `cosign` |
| **115** | **AI & GPU Driver** (`ai_gpu.*`) | Sprints 61, 76–78 (AI/GPU Inference, Distributed Training/NCCL, Managed Vector/RAG Store, AI Agent Sandbox & MCP Gateway) | `nvidia-smi` |
| **116** | **FinOps & Carbon Driver** (`finops_carbon.*`) | Sprints 62–63, 79–80 (Cost/Energy Metering, AIOps Self-Healing, Carbon-Aware Placement, GPU Capacity Marketplace) | `intel-rapl` (`/sys/class/powercap`) |
| **117** | **Mesh & Federation Driver** (`mesh_federation.*`) | Sprints 65–66, 73, 84, 86, 88 (Multi-Org Federation, Cellular Control Plane, Air-Gapped Sovereign Bundles, Live Migration, Active-Active Fencing) | `ssh`, `restic`, `cosign` |
| **118** | **Fleet, Post-Quantum & eBPF Driver** (`fleet_pq_ebpf.*`) | Sprints 67–68, 71–72, 74–75, 83 (Live Kernel Patching, SIEM/Forensics, PQ SPIFFE Rotation, Confidential Computing, eBPF LSM & Continuous Profiling) | `kpatch`, `sevctl`, `sev-guest` (`/dev/sev-guest`), `bpftool`, `ebpf-btf` (`/sys/kernel/btf/vmlinux`) |
| **119** | **Governance & IaC Driver** (`governance_iac.*`) | Sprints 81–82, 85, 87 (OpenTofu/Terraform & Crossplane Parity, OPA/Rego & CEL Admission, Enterprise Billing v2, SLSA L4 / in-toto Attestation) | `tofu`, `opa`, `cosign` |
| **120** | **Chaos & GameDay Driver** (`chaos_gameday.*`) | Sprints 69, 89–90 (Full-Stack Chaos Certification, GameDays v2, Red-Team Adversarial Exercises, Phase J v4.0.0 GA) | `tc`, `stress-ng` |
| **121** | **E2E Qualification & Release Gate** | Cross-sprint integration, live host verification, clippy/fmt/test gates | Full 20-probe host matrix |

## Architecture Notes

- **Protocol (`crates/agent-protocol/src/v3v4.rs`)**: Defines `V3V4Domain`, `V3V4ExecutionRequest`, `V3V4ExecutionResult`, and `HostCapabilityProbe`.
- **Runtime (`crates/agent/src/v3v4_runtime.rs`)**: Probes host capabilities without spawning shells or using `unsafe`, and routes `<domain>.<action>` operations to the corresponding driver module.
- **Worker (`crates/agent/src/worker.rs`)**: Intercepts `v3v4.*` and domain-prefixed operations in `parse_operation` and dispatches them through `v3v4_runtime::dispatch_v3v4_operation`, preserving all existing v1/v2/v3 protocol paths.

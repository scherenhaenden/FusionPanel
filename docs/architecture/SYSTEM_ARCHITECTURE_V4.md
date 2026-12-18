# FusionPanel System Architecture (v4)

## 1. High-Level Topology

```mermaid
flowchart LR
    subgraph Client["Untrusted Clients"]
        UI["SvelteKit SPA (adapter-static dist/)"]
        CLI["fusionpanel-cli"]
        CICD["CI/CD & Webhooks"]
    end

    subgraph ControlPlane["Unprivileged Control Plane"]
        API["fusionpanel-api (Axum HTTP/TLS)"]
        ID["Identity & RBAC (modules/identity)"]
        SEC["Secrets (AES-256-GCM)"]
        CS["fusionpanel-control-store (SQLite v62 / PG)"]
        JOBS["fusionpanel-jobs (SQLite / PG, claim_epoch)"]
    end

    subgraph DataPlane["Managed Node Data Plane"]
        AGENT["fusionpanel-agent (HTTP default / legacy-ws)"]
        DRIVERS["Capability-Gated Drivers"]
        HELPER["fusionpanel-nginx-helper (Unix Socket)"]
        HOST["Host Services (Nginx, PHP, DB, Podman, Restic)"]
    end

    UI -->|"HTTPS + Session / Passkey / TOTP"| API
    CLI -->|"HTTPS + fp_tok_ / Admin Token"| API
    CICD -->|"HTTPS + OIDC / Webhook Digest"| API

    API --> ID
    API --> SEC
    API --> CS
    API --> JOBS

    AGENT -->|"HTTPS Pull + HMAC-SHA256 Heartbeat"| API
    AGENT --> DRIVERS
    DRIVERS -->|"Bounded RPC (/run/fusionpanel-nginx/nginx-helper.sock)"| HELPER
    DRIVERS --> HOST
    HELPER --> HOST
```

---

## 2. Control Plane vs. Data Plane Topology

- **Control Plane (`fusionpanel-api`)**: Runs completely unprivileged. It owns identity, RBAC (`Global`, `Tenant`, `Site`), desired-state records, audit logs, and job scheduling. It never executes host system commands directly.
- **Data Plane (`fusionpanel-agent`)**: Runs on managed nodes. By default (`AgentMode::Http`), it polls the control plane over HTTPS, sends HMAC-SHA256 signed heartbeats (`fusionpanel-node-heartbeat-v1`), claims jobs with monotonic `claim_epoch` fencing, and dispatches typed `Operation`s to capability-gated drivers.
- **Privileged Helper (`fusionpanel-nginx-helper`)**: Isolates Nginx vhost and TLS certificate writes behind a minimal Unix domain socket (`/run/fusionpanel-nginx/nginx-helper.sock`) with `128 KiB` request / `4 KiB` response limits and `5s` timeouts.

---

## 3. Storage & Migration Topology: SQLite (`user_version 62`) vs. PostgreSQL

### SQLite Control Store (`crates/control-store/src/lib.rs`)
- Uses `PRAGMA user_version` for deterministic, transactional schema migrations from `user_version 1` through **`user_version 62`**.
- Ideal for single-node / embedded control-plane deployments with zero external database dependencies.

### PostgreSQL Control & Jobs Topology (`postgres_control.rs`, `postgres_store.rs`)
- **`ControlResourceBackend` trait**: Abstracts core resource CRUD (`create_resource`, `get_resource`, `list_tenant_resources`) across `ControlStore` (SQLite) and PostgreSQL.
- **Fenced Leadership & Online Replication**: `postgres_control.rs` provides fenced leadership for multi-instance control planes and online SQLite-to-PostgreSQL replication (archiving SQLite table DDL and rows into PostgreSQL).
- **PostgreSQL Job Queue (`crates/jobs/src/postgres_store.rs`)**: Mirrors the SQLite `jobs` schema including `claim_epoch` and `reconciled` columns, enabling shared multi-worker job claiming and epoch fencing across control-plane replicas.

---

## 4. Consolidated Architecture Decision Records (ADRs)

### ADR-001: SvelteKit with `@sveltejs/adapter-static`
- **Context**: The web UI (`frontend/`) needs to be served with minimal operational overhead alongside `fusionpanel-api`, without requiring a separate Node.js SSR runtime in production.
- **Decision**: Configure `frontend/svelte.config.js` with `@sveltejs/adapter-static`, outputting static assets to `dist/` with `fallback: 'index.html'` for client-side SPA routing.
- **Consequences**: Zero Node.js runtime dependency in production; `fusionpanel-api` or Nginx serves static assets directly; all API state is fetched over authenticated `/v1/*` endpoints.

### ADR-002: `#![forbid(unsafe_code)]` Across Workspace Crates
- **Context**: A hosting control plane and node agent process untrusted network inputs, archive payloads, and system configurations. Memory-safety bugs in privileged or network-facing components pose critical risks.
- **Decision**: Enforce `#![forbid(unsafe_code)]` across workspace crates (`domain`, `api`, `agent`, `agent-protocol`, `jobs`, `control-store`, `plugin-runtime`, `modules/secrets`).
- **Consequences**: Eliminates undefined behavior and memory-corruption vulnerabilities in first-party Rust code at compile time; requires safe Rust abstractions for FFI-free crypto (`aes-gcm`, `sha2`, `hmac`) and OS interaction.

### ADR-003: Regular Merge Commits (No History-Rewriting Merges)
- **Context**: Multiple sprint branches and parallel worktrees contribute to `master` with explicit sprint boundaries and auditability requirements.
- **Decision**: Integrate completed sprint branches using regular merge commits (`git merge --no-ff`) rather than squash or rebase merges.
- **Consequences**: Preserves exact commit provenance, per-sprint diffs, and revertability on `master` while keeping branch history intact.

### ADR-004: Capability-Gated Agent Drivers
- **Context**: FusionPanel supports diverse host subsystems (Nginx, PHP-FPM, WordPress, Podman, Restic, WireGuard mesh, PaaS runtimes, eBPF/telemetry) that may not all be installed on every managed node.
- **Decision**: Node drivers (`v3v4_runtime`, `managed_paas_driver`, `mesh_federation_driver`, etc.) probe host binary/path availability before execution, support `dry_run` command construction, and return structured `capability_unavailable` results when prerequisites are absent.
- **Consequences**: Prevents partial/broken host mutations on heterogeneous nodes, enables safe dry-run planning, and surfaces accurate node capability inventories to the control plane.

# Sprint 60 Qualification — GitOps Fleet Reconciliation, Canary Splits & Phase D Gate (`v2.6`)

- **Scope**: Implements GitOps desired-state fleet reconciliation (`gitops_apps`), drift auto-heal, weighted canary splits, and error-budget (`5xx`) automatic rollback (`gitops_reconcile_runs`) in `crates/control-store/src/gitops.rs` and `crates/api/src/gitops.rs`.
- **Schema**: `user_version = 32` in `crates/control-store/src/lib.rs`.
- **API Endpoints**:
  - `GET / POST /v1/gitops/apps`
  - `POST /v1/gitops/apps/{id}/reconcile`
- **Phase D Gate (`v2.6`, Sprints 56–60)**:
  - Sprint 56: HA PostgreSQL/MariaDB clusters, replicas & PITR (`#1058`).
  - Sprint 57: Managed Redis/Valkey Sentinel & NATS/RabbitMQ brokers (`#1060`).
  - Sprint 58: Serverless WASM/V8 edge functions & KV bindings (`#1062`).
  - Sprint 59: Integrated OCI registry, cosign & CVE admission proxy (`#1064`).
  - Sprint 60: GitOps drift auto-heal & canary auto-rollback on 5xx spike.

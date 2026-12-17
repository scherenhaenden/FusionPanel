# Sprint 83 Qualification — Distributed Tracing, eBPF Continuous Profiling & SLO Error-Budget Burn Alerts

- **Scope**: Implements deep observability primitives in `crates/control-store/src/deep_observability.rs` and `crates/api/src/deep_observability.rs`:
  - Trace-to-profile correlation (`ContinuousProfileSample`, `record_continuous_profile`, `list_continuous_profiles`) linking eBPF CPU/off-CPU/alloc stack frames to distributed `trace_id` and `span_id`.
  - SLO error-budget burn policies and fast/slow burn alert evaluation (`SloBurnPolicy`, `SloBurnEvaluation`, `upsert_slo_burn_policy`, `evaluate_slo_burn`).
  - Strict tenant isolation across profile queries and SLO burn evaluations.
- **Schema**: `user_version = 55` in `crates/control-store/src/lib.rs` (`continuous_profiles`, `slo_burn_policies`).
- **API Endpoints** (`Permission::SiteCreate`):
  - `POST /v1/observability/profiles` (and `GET /v1/observability/profiles` with optional `trace_id` / `service_name` filters)
  - `POST /v1/observability/slo-burn`

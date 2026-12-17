# Sprint 82 Qualification — Policy-as-Code Admission Engine (`OPA/Rego` & `CEL`)

- **Scope**: Implements the Policy-as-Code Admission Engine (`OPA/Rego` and `CEL` guardrails across API, GitOps, and OCI surfaces) in `crates/control-store/src/policy_engine.rs` and `crates/api/src/policy_engine.rs`:
  - `PolicyLanguage` (`OpaRego`, `Cel`) and `PolicyEnforcement` (`DryRun`, `Enforce`) models.
  - Tenant-scoped `AdmissionPolicy` upsert, listing, and deterministic guardrail evaluation (`upsert_admission_policy`, `list_admission_policies`, `evaluate_admission_policy`, `PolicyEvaluationResult`).
  - Dry-run mode logs violations while admitting requests; enforce mode blocks violating requests across `api`, `gitops`, and `oci` surfaces.
- **Schema**: `user_version = 54` in `crates/control-store/src/lib.rs` (`admission_policies`, `policy_evaluations`).
- **API Endpoints** (`Permission::TenantManageUsers`):
  - `GET /v1/policy/admission`
  - `POST /v1/policy/admission`
  - `POST /v1/policy/evaluate`
- **Verification**:
  - `cargo fmt -p fusionpanel-control-store -p fusionpanel-api`
  - `cargo clippy --offline -p fusionpanel-control-store --all-targets -- -D warnings`
  - `cargo test --offline -p fusionpanel-control-store`
  - `cargo test --offline -p fusionpanel-api policy_engine`

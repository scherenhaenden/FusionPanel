# Sprint 81 Qualification — Full OpenTofu/Terraform Provider & Crossplane CRDs Parity (`v2.x–v3.x`)

- **Scope**: Implements `v2.x–v3.x` Infrastructure-as-Code parity for OpenTofu/Terraform Provider resources and Crossplane CRDs in `crates/control-store/src/iac_parity.rs` and `crates/api/src/iac_parity.rs`:
  - `IacEngine` (`OpenTofu`, `Crossplane`), `IacResourceState`, and `IacDriftCheck`.
  - `ControlStore::apply_iac_resource_v3`, `ControlStore::list_iac_resources`, and `ControlStore::detect_iac_drift` supporting plan-only drift checks and apply-reconcile generation updates with strict tenant isolation.
- **Schema**: `user_version = 53` in `crates/control-store/src/lib.rs` (`iac_resources_v3`).
- **API Endpoints** (`Permission::SiteCreate`):
  - `GET /v1/iac/resources`
  - `POST /v1/iac/resources`
  - `POST /v1/iac/resources/{id}/drift`
- **Verification**:
  - `cargo fmt -p fusionpanel-control-store -p fusionpanel-api`
  - `cargo clippy --offline -p fusionpanel-control-store --all-targets -- -D warnings`
  - `cargo test --offline -p fusionpanel-control-store`
  - `cargo test --offline -p fusionpanel-api iac_parity`

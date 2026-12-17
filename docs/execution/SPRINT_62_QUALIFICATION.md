# Sprint 62 Qualification — FinOps Cost Ledger, Spot Arbitrage & Rightsizing Advice (`v2.7`)

- **Scope**: Implements per-tenant/project FinOps cost attribution ledger (`finops_cost_entries`), cloud-provider spot/arbitrage placement hooks (`spot_placements`), and idle/oversized workload rightsizing recommendations (`rightsizing_advice`) in `crates/control-store/src/finops.rs` and `crates/api/src/finops.rs`.
- **Schema**: `user_version = 34` in `crates/control-store/src/lib.rs`.
- **API Endpoints** (`Permission::TenantManageUsers`):
  - `GET / POST /v1/finops/costs`
  - `POST /v1/finops/spot-placements`
  - `GET / POST /v1/finops/rightsizing`
- **Verification**:
  - `cargo fmt -p fusionpanel-control-store -p fusionpanel-api`
  - `cargo clippy --offline -p fusionpanel-control-store --all-targets -- -D warnings`
  - `cargo test --offline -p fusionpanel-control-store` (71 passed, 0 failed, 1 ignored)

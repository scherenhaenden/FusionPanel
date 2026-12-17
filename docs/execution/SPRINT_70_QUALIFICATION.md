# Sprint 70 Qualification — Global Cloud Platform GA & Phase F Gate (`v3.0.0`)

- **Scope**: Implements `v3.0.0` Global Cloud Platform GA qualification gates in `crates/control-store/src/ga_v3.rs` and `crates/api/src/ga_v3.rs`:
  - 10,000-node / 100,000-site cellular soak scale benchmark gate (`GaV3ScaleBenchmark`, `record_v3_scale_benchmark`).
  - Multi-continent DR drill gate (`GaV3ContinentDrDrill`, `record_v3_continent_dr_drill`, requiring >= 2 continents, zero data loss, RTO <= 300s, RPO <= 60s).
  - External pen-test remediation & `v3.0.0` GA release sign-off gate (`GaV3ReleaseSignoff`, `signoff_v3_ga_release`, `get_v3_ga_status`).
- **Schema**: `user_version = 42` in `crates/control-store/src/lib.rs` (`ga_v3_benchmarks`, `ga_v3_dr_drills`, `ga_v3_signoffs`).
- **API Endpoints** (`Permission::TenantManageUsers`):
  - `POST /v1/ga-v3/benchmarks`
  - `POST /v1/ga-v3/dr-drills`
  - `POST /v1/ga-v3/signoff`
  - `GET /v1/ga-v3/status`
- **Phase F Gate (`v3.0.0`, Sprints 66–70)**:
  - 10,000-node / 100,000-site scale benchmark gate enforced.
  - Multi-continent DR drill gate enforced.
  - `v3.0.0` GA release sign-off blocked until scale, DR, and pen-test remediation gates are green.

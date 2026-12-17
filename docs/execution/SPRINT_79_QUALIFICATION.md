# Sprint 79 Qualification — Carbon-Aware & Renewable Workload Placement

- **Scope**: Implements Carbon-Aware & Renewable Workload Placement with grid carbon intensity telemetry in `crates/control-store/src/carbon_aware.rs` and `crates/api/src/carbon_aware.rs`:
  - Grid carbon intensity & renewable share telemetry ingestion and listing (`GridCarbonTelemetry`, `record_grid_carbon_telemetry`, `list_grid_carbon_telemetry`).
  - Carbon-aware workload placement scheduler (`GreenPlacementDecision`, `schedule_carbon_aware_workload`) selecting the lowest-gCO2/kWh region (tie-broken by highest renewable percentage) and deferring deferrable workloads to the next `green_window_available_at` when grid intensity exceeds `max_gco2_per_kwh`.
  - Strict tenant isolation enforced across telemetry queries and placement decisions.
- **Schema**: `user_version = 51` in `crates/control-store/src/lib.rs` (`grid_carbon_telemetry`, `carbon_placement_decisions`).
- **API Endpoints** (`Permission::SiteCreate`):
  - `GET /v1/carbon/telemetry`
  - `POST /v1/carbon/telemetry`
  - `POST /v1/carbon/schedule`
- **Verification**:
  - Control-store unit tests covering lowest-gCO2 region selection, green-window deferral, and tenant isolation.
  - API router integration test exercising `/v1/carbon/telemetry` and `/v1/carbon/schedule`.

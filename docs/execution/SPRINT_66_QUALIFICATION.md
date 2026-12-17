# Sprint 66 Qualification — Regional Cellular Control Plane (`10,000+` Managed Nodes)

- **Scope**: Implements regional cellular control plane sharding (`control_plane_cells`), global directory routing & sync (`cell_directory_entries`), bounded blast-radius capacity enforcement, and 10,000-node synthetic scale simulation (`cell_scale_sims`) in `crates/control-store/src/cellular.rs` and `crates/api/src/cellular.rs`.
- **Schema**: `user_version = 38` in `crates/control-store/src/lib.rs`.
- **API Endpoints** (gated by `Permission::TenantManageUsers`):
  - `GET / POST /v1/cells`
  - `POST /v1/cells/directory`
  - `POST /v1/cells/simulate-10k`
- **Qualification Checks**:
  - Regional routing prefers healthy cells in `preferred_region` and spills over to the least-loaded healthy cell when regional capacity is exhausted.
  - Bounded blast-radius (`1..=100%`) and positive `max_node_capacity` validated at registration; existing directory entries increment `sync_epoch` without double-counting capacity.
  - Synthetic 10,000-node simulation (`10` cells × `1,000` nodes/cell) verifies `all_cells_within_capacity = true`, `max_blast_radius_pct = 10%` (`all_cells_within_blast_radius = true`), and sub-50ms p99 routing latency.

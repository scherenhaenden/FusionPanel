# Sprint 86 Qualification — Hierarchical Mesh Federation for 50,000+ Nodes & 500,000+ Sites

- **Scope**: Implements continental super-cell hierarchical mesh federation and 50,000-node / 500,000-site gossip convergence qualification gates in `crates/control-store/src/mesh_50k.rs` and `crates/api/src/mesh_50k.rs`:
  - Continental super-cell registry (`ContinentalSuperCell`, `register_continental_super_cell`, `list_continental_super_cells`) with tenant isolation and configurable region cells, node/site capacity, and gossip fanout.
  - 50k-node / 500k-site gossip sync benchmark gate (`GossipSyncBenchmark`, `run_50k_node_500k_site_benchmark`), enforcing `>= 50,000` nodes, `>= 500,000` sites, `converged = true`, convergence `<= 5,000 ms`, and p99 sync latency `<= 500 ms`.
- **Schema**: `user_version = 58` in `crates/control-store/src/lib.rs` (`continental_super_cells`, `mesh_50k_benchmarks`).
- **API Endpoints** (`Permission::TenantManageUsers`):
  - `GET /v1/super-cells`
  - `POST /v1/super-cells`
  - `POST /v1/super-cells/benchmark-50k`
- **Verification**:
  - Unit tests for 50k-node / 500k-site scale gate and gossip convergence in `fusionpanel-control-store`.
  - Router integration test (`crate::app`) in `fusionpanel-api`.

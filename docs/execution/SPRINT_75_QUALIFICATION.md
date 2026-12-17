# Sprint 75 Qualification — Sovereign Edge Mesh & Phase G Gate (`v3.3`)

- **Scope**: Implements `v3.3` Sovereign Edge Mesh disconnected POP caching and deterministic WAN resync in `crates/control-store/src/sovereign_edge.rs` and `crates/api/src/sovereign_edge.rs`:
  - POP registration and inventory (`SovereignEdgePop`, `EdgeMeshPopState`: `Connected`, `PartitionedAutonomous`, `Resyncing`, `register_sovereign_pop`, `list_sovereign_pops`).
  - Autonomous partition caching (`mark_pop_partitioned` tracking `cached_entries` and `pending_mutations` during WAN disconnect).
  - Deterministic WAN resync (`EdgePartitionResync`, `resync_partitioned_pop` replaying pending mutations, recording conflict counts and deterministic digest, and advancing `last_synced_revision` back to `Connected`).
- **Schema**: `user_version = 47` in `crates/control-store/src/lib.rs` (`sovereign_edge_pops`, `edge_partition_resyncs`).
- **API Endpoints** (`Permission::TenantManageUsers`):
  - `GET /v1/sovereign-edge/pops`
  - `POST /v1/sovereign-edge/pops`
  - `POST /v1/sovereign-edge/pops/{id}/partition`
  - `POST /v1/sovereign-edge/pops/{id}/resync`
- **Phase G Gate (`v3.3`)**:
  - Autonomous partition caching verified for disconnected edge POPs.
  - Deterministic WAN resync and conflict accounting enforced on reconnect.
  - Tenant isolation verified across POP registration, partition transitions, and resyncs.

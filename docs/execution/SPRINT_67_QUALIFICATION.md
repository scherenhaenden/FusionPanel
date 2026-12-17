# Sprint 67 Qualification — Live Kernel Patching & Zero-Reboot Rolling Node Drains

- **Scope**: Implements live kernel patch tracking (`kernel_livepatches`) and zero-reboot rolling node drains with post-drain health gating (`node_drain_operations`) in `crates/control-store/src/livepatch.rs` and `crates/api/src/livepatch.rs`.
- **Schema**: `user_version = 39` in `crates/control-store/src/lib.rs`.
- **API Endpoints**:
  - `GET / POST /v1/fleet/livepatches`
  - `POST /v1/fleet/drains`
  - `POST /v1/fleet/drains/{id}/complete`
- **Key Guarantees**:
  - Tenant-isolated livepatch inventory and node drain operations (`Permission::TenantManageUsers`).
  - Automated workload evacuation tracking during rolling node drains.
  - Post-drain health gate enforcement: failing health checks transition the drain to `blocked_unhealthy` and block undrain (`undrained = false`) until a subsequent passing health gate.

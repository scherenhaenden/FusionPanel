# Sprint 88 Qualification — Multi-Region Active-Active Control Plane Consensus & Split-Brain Fencing

- **Scope**: Implements multi-region active-active control plane consensus and split-brain fencing in `crates/control-store/src/active_active.rs` and `crates/api/src/active_active.rs`:
  - Active region peer registration (`ActiveRegionPeer`, `NewActiveRegionPeerSpec`, `register_active_region_peer`, `list_active_region_peers`).
  - Quorum-gated consensus writes (`ConsensusWriteFence`, `commit_active_active_write`) enforcing `(total_peers / 2) + 1` healthy peers and rejecting partitioned or fenced writes.
  - Split-brain region fencing (`fence_split_brain_region`) demoting and fencing stale or partitioned leaders with tenant isolation.
- **Schema**: `user_version = 60` in `crates/control-store/src/lib.rs` (`active_region_peers`, `active_consensus_writes`).
- **API Endpoints** (`Permission::TenantManageUsers`):
  - `GET /v1/consensus/regions`
  - `POST /v1/consensus/regions`
  - `POST /v1/consensus/writes`
  - `POST /v1/consensus/regions/{id}/fence`
- **Verification**:
  - `cargo fmt -p fusionpanel-control-store -p fusionpanel-api`
  - `cargo clippy --offline -p fusionpanel-control-store --all-targets -- -D warnings`
  - `cargo test --offline -p fusionpanel-control-store` (101 passed, 0 failed, 1 ignored)

# Sprint 84 Qualification — Zero-Downtime Cross-Region Live Workload & Stateful Volume Migration

- **Scope**: Implements zero-downtime cross-region live workload and stateful volume migration via RBD/DRBD replication mirrors in `crates/control-store/src/live_migration.rs` and `crates/api/src/live_migration.rs`:
  - `ReplicationMirrorDriver` (`CephRbdMirror`, `Drbd`), `LiveVolumeMigration`, `NewLiveVolumeMigrationSpec`.
  - `ControlStore` methods `start_live_volume_migration`, `cutover_live_volume_migration`, and `list_live_migrations`.
  - Enforces mirror sync (`mirror_in_sync == true` and `mirror_lag_bytes == 0`) prior to zero-downtime cutover (`downtime_ms = 0`) and strict tenant isolation.
- **Schema**: `user_version = 56` in `crates/control-store/src/lib.rs` (`live_volume_migrations`).
- **API Endpoints** (`Permission::SiteCreate`):
  - `GET /v1/migrations/live-volumes`
  - `POST /v1/migrations/live-volumes`
  - `POST /v1/migrations/live-volumes/{id}/cutover`
- **Verification**:
  - `cargo fmt -p fusionpanel-control-store -p fusionpanel-api`
  - `cargo clippy --offline -p fusionpanel-control-store --all-targets -- -D warnings`
  - `cargo test --offline -p fusionpanel-control-store` (100 passed, 0 failed, 1 ignored)

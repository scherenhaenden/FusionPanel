# Sprint 73 Qualification — Air-Gapped / Disconnected Sovereign Bundles & Signed Offline Sync

- **Scope**: Implements air-gapped sovereign bundle sealing and signed offline sync verification in `crates/control-store/src/airgap_sync.rs` and `crates/api/src/airgap_sync.rs`:
  - `AirgapBundle` and `NewAirgapBundleSpec` with SHA-256 payload digest (`payload_sha256`) and canonical bundle seal (`signature_sha256`).
  - `OfflineSyncReceipt` generation (`export_airgap_bundle`, `list_airgap_bundles`, `import_airgap_bundle`) with strict verification against tampered payloads, mismatched digests/signatures, and cross-tenant access.
- **Schema**: `user_version = 45` in `crates/control-store/src/lib.rs` (`airgap_bundles`, `offline_sync_receipts`).
- **API Endpoints** (`Permission::TenantManageUsers`):
  - `GET /v1/airgap/bundles`
  - `POST /v1/airgap/bundles`
  - `POST /v1/airgap/bundles/{id}/import`
- **Verification**:
  - `cargo fmt -p fusionpanel-control-store -p fusionpanel-api`
  - `cargo clippy --offline -p fusionpanel-control-store --all-targets -- -D warnings`
  - `cargo test --offline -p fusionpanel-control-store`
  - `cargo test --offline -p fusionpanel-api airgap_routes_export_list_and_import_signed_bundle`

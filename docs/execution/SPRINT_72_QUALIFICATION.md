# Sprint 72 Qualification — Confidential Computing (AMD SEV-SNP / Intel TDX)

- **Scope**: Implements Confidential Computing enclave management, remote hardware attestation, and sealed-secret unsealing gates in `crates/control-store/src/confidential_tee.rs` and `crates/api/src/confidential_tee.rs`:
  - `TeeArchitecture` (`AmdSevSnp`, `IntelTdx`), `ConfidentialEnclave`, and `TeeAttestationReport`.
  - `ControlStore::register_tee_enclave`, `ControlStore::list_tee_enclaves`, and `ControlStore::verify_tee_attestation` with hardware quote signature validation, expected measurement matching, and tenant isolation.
- **Schema**: `user_version = 44` in `crates/control-store/src/lib.rs` (`confidential_enclaves`, `tee_attestations`).
- **API Endpoints** (`Permission::TenantManageUsers`):
  - `GET /v1/confidential/enclaves`
  - `POST /v1/confidential/enclaves`
  - `POST /v1/confidential/enclaves/{id}/attest`
- **Verification**:
  - `cargo fmt -p fusionpanel-control-store -p fusionpanel-api`
  - `cargo clippy --offline -p fusionpanel-control-store --all-targets -- -D warnings`
  - `cargo test --offline -p fusionpanel-control-store`
  - `cargo test --offline -p fusionpanel-api confidential_tee`

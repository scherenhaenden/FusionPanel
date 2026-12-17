# Sprint 71 Qualification — Post-Quantum Hybrid Cryptography & SPIFFE PQ-Cert Rotation (`v3.1`)

- **Scope**: Implements Post-Quantum hybrid cryptography (`ML-KEM/X25519`) policy enforcement and SPIFFE PQ-certificate rotation tracking in `crates/control-store/src/pq_crypto.rs` and `crates/api/src/pq_crypto.rs`:
  - Hybrid KEM algorithm support (`PqKemAlgorithm`: `MlKem768X25519`, `MlKem1024X25519`).
  - Tenant-isolated hybrid PQ TLS 1.3 policies (`PqTlsPolicy`, `upsert_pq_tls_policy`, `get_pq_tls_policy`) blocking classical fallback and sub-1.3 TLS when hybrid PQ is enforced.
  - SPIFFE PQ-certificate rotation ledger (`PqSpiffeCertRotation`, `rotate_pq_spiffe_cert`, `list_pq_cert_rotations`) validating `spiffe://` identity, non-trivial serial rotation, and tenant KEM policy conformance.
- **Schema**: `user_version = 43` in `crates/control-store/src/lib.rs` (`pq_tls_policies`, `pq_spiffe_rotations`).
- **API Endpoints** (`Permission::TenantManageUsers`):
  - `GET /v1/pq/tls-policy`
  - `PUT /v1/pq/tls-policy`
  - `GET /v1/pq/spiffe-rotations`
  - `POST /v1/pq/spiffe-rotations`
- **Roadmap**: Added `docs/execution/SPRINTS_71_90_PLAN.md` covering Phases G–J (Sprints 71–90, `v3.1` → `v4.0.0`).

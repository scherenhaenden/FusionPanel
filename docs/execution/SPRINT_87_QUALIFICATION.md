# Sprint 87 Qualification — Automated Supply-Chain Attestation (SLSA Level 4, in-toto & VEX Triage)

- **Scope**: Implements automated supply-chain attestation and VEX triage runtime gating in `crates/control-store/src/slsa_l4.rs` and `crates/api/src/slsa_l4.rs`:
  - Hermetic, reproducible, two-person-reviewed SLSA Level 4 & in-toto provenance attestation recording (`SlsaAttestationL4`, `record_slsa_l4_attestation`).
  - VEX advisory triage tracking (`VexTriageStatus`: `NotAffected`, `Affected`, `Fixed`; `VexAdvisory`, `record_vex_advisory`).
  - Runtime supply-chain gate verification (`SupplyChainGateDecision`, `verify_supply_chain_gate`) blocking non-hermetic/non-L4 artifacts and `Affected` VEX advisories.
- **Schema**: `user_version = 59` in `crates/control-store/src/lib.rs` (`slsa_l4_attestations`, `vex_advisories`).
- **API Endpoints** (`Permission::TenantManageUsers`):
  - `POST /v1/supply-chain/slsa-l4`
  - `POST /v1/supply-chain/vex`
  - `POST /v1/supply-chain/verify`
- **Verification**:
  - Control-store unit tests verify non-hermetic SLSA rejection, hermetic SLSA L4 + `NotAffected` pass, `Affected` VEX runtime blocking, tenant isolation, and `Fixed` remediation unblocking.
  - API router integration test verifies end-to-end attestation, VEX triage, and runtime gate verification via `crate::app`.

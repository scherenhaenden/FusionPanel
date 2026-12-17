# Sprint 52 Qualification — Zero-Trust mTLS Mesh, Hardware Root Auth & Ephemeral Bastion (`v2.1`)

- **Scope**: Implements SPIFFE workload identity registration/revocation (`spiffe_identities`), PKCS#11/FIDO2 hardware root auth policies (`hardware_auth_policies`), and TTL-bounded ephemeral bastion sessions (`bastion_sessions`) in `crates/control-store/src/zero_trust.rs` and `crates/api/src/zero_trust.rs`.
- **Schema**: `user_version = 24` in `crates/control-store/src/lib.rs`.
- **API Endpoints**:
  - `GET / POST /v1/zero-trust/identities`, `POST /v1/zero-trust/identities/{id}/revoke`
  - `GET / PUT /v1/zero-trust/hardware-policy`
  - `GET / POST /v1/zero-trust/bastion/sessions`, `POST /v1/zero-trust/bastion/sessions/{id}/revoke`
- **Verification**:
  - `fusionpanel-control-store` unit tests (`zero_trust::tests::zero_trust_spiffe_hardware_policy_and_bastion_ttl_are_enforced`).
  - `fusionpanel-api` router tests (`zero_trust::tests::zero_trust_routes_enforce_fido2_and_bastion_ttl`).

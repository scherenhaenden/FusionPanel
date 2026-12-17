# Sprint 59 Qualification — Integrated OCI Registry, Cosign Signing & CVE Proxy (`v2.5`)

- **Scope**: Implements tenant-scoped OCI repositories (`oci_repositories` with pull-through upstream config, `require_cosign`, and `block_critical_cves`), artifact manifests (`oci_artifact_manifests`), and admission checks in `crates/control-store/src/oci_registry.rs` and `crates/api/src/oci_registry.rs`.
- **Schema**: `user_version = 31` in `crates/control-store/src/lib.rs`.
- **API Endpoints**:
  - `GET / POST /v1/registry/repos`
  - `POST /v1/registry/repos/{id}/artifacts`
  - `POST /v1/registry/repos/{id}/admission-check`
- **Verification**:
  - `fusionpanel-control-store` unit tests (`oci_registry::tests::oci_registry_enforces_cosign_and_cve_admission_policy`).
  - `fusionpanel-api` router tests (`oci_registry::tests::oci_registry_routes_enforce_cosign_and_cve_policy`).

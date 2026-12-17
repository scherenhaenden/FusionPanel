# Sprint 55 Qualification — Bare-Metal PXE/Cloud-Init & Phase C Gate (`v2.3`)

- **Scope**: Implements signed immutable OS image profiles with A/B root slot rollback (`immutable_os_profiles`), Cloud-Init/Ignition userdata generation, and bare-metal auto-enroll tracking (`baremetal_enrollments`) in `crates/control-store/src/baremetal.rs` and `crates/api/src/baremetal.rs`.
- **Schema**: `user_version = 27` in `crates/control-store/src/lib.rs`.
- **API Endpoints**:
  - `GET / POST /v1/baremetal/profiles`, `POST /v1/baremetal/profiles/{id}/rollback`
  - `POST /v1/baremetal/cloud-init`, `POST /v1/baremetal/enroll/{id}/complete`
- **Phase C Gate (`v2.3`, Sprints 51–55)**:
  - Sprint 51: Geo-DNS POP health-checked failover (`#1047`).
  - Sprint 52: Zero-Trust SPIFFE mTLS mesh, FIDO2/PKCS#11 & ephemeral bastion (`#1050`).
  - Sprint 53: Tenant S3 buckets with WORM & SHA-256 IAM keys (`#1052`).
  - Sprint 54: Automated SOC 2 / ISO 27001 / GDPR / HIPAA evidence bundles (`#1054`).
  - Sprint 55: Bare-metal Cloud-Init/Ignition, A/B rollback & auto-enroll.

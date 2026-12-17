# Sprint 54 Qualification — Automated SOC 2, ISO 27001, GDPR & HIPAA Compliance (`v2.2`)

- **Scope**: Implements continuous control evaluators (`compliance_control_evals`), drift detection, and SHA-256 signed auditor evidence bundles (`compliance_evidence_bundles`) across `soc2`, `iso27001`, `gdpr`, and `hipaa` in `crates/control-store/src/compliance_auto.rs` and `crates/api/src/compliance_auto.rs`.
- **Schema**: `user_version = 26` in `crates/control-store/src/lib.rs`.
- **API Endpoints**:
  - `GET / POST /v1/compliance-auto/controls`
  - `GET / POST /v1/compliance-auto/bundles`
- **Verification**:
  - `fusionpanel-control-store` unit tests (`compliance_auto::tests::compliance_automation_tracks_drift_and_signs_evidence_bundles`).
  - `fusionpanel-api` router tests (`compliance_auto::tests::compliance_auto_routes_evaluate_controls_and_sign_bundle`).

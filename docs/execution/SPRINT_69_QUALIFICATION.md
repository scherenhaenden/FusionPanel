# Sprint 69 Qualification — Full-Stack Chaos Certification & Pen-Test Remediation

- **Scope**: Implements multi-cell chaos certification drills (`chaos_certifications`), pen-test CVE finding tracking and remediation (`pentest_findings`), and security signoff gating (`evaluate_security_signoff`) in `crates/control-store/src/chaos_pentest.rs` and `crates/api/src/chaos_pentest.rs`.
- **Schema**: `user_version = 41` in `crates/control-store/src/lib.rs`.
- **API Endpoints**:
  - `POST /v1/security/chaos-cert`
  - `POST /v1/security/pentest-findings`
  - `POST /v1/security/pentest-findings/{id}/remediate`
  - `GET /v1/security/signoff`
- **Verification**:
  - Multi-cell chaos certification drill records target cells and enforces `rto_seconds <= max_allowed_rto_seconds`.
  - Open `Critical` and `High` pentest findings block security signoff until remediated; `Medium` and `Low` findings do not block signoff once a passing chaos certification drill is recorded.
  - Cross-tenant remediation attempts are rejected (`NotFound`).

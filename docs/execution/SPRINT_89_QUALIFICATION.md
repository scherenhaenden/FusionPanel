# Sprint 89 Qualification — Chaos GameDays v2, Red-Team Adversarial AI/Cloud Exercises & Zero-CVE Hardening

- **Scope**: Implements `v4.0.0` hardening qualification gates in `crates/control-store/src/gameday_redteam.rs` and `crates/api/src/gameday_redteam.rs`:
  - Chaos GameDays v2 (`ChaosGameDayV2`, `record_chaos_gameday_v2`, enforcing zero data loss, auto-recovery, `rto_seconds <= 300`, `rpo_seconds <= 60`, and active-active multi-region failover coverage).
  - Red-Team Adversarial AI & eBPF Kernel Exercises (`RedTeamExercise`, `record_redteam_exercise`, tracking critical/high/medium/low CVEs and remediation closure).
  - Zero-CVE & `v4.0.0` Hardening Gate (`evaluate_v4_hardening_gate`, `V4HardeningGateReport`, requiring passing active-active GameDay v2, closed adversarial AI and eBPF red-team exercises, and zero open critical/high CVEs).
- **Schema**: `user_version = 61` in `crates/control-store/src/lib.rs` (`chaos_gamedays_v2`, `redteam_exercises`).
- **API Endpoints** (`Permission::TenantManageUsers`):
  - `POST /v1/hardening/gameday-v2`
  - `POST /v1/hardening/redteam`
  - `GET /v1/hardening/v4-gate`

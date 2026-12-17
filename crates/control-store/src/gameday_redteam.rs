#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewChaosGameDayV2Spec {
    pub tenant_id: Uuid,
    pub scenario_name: String,
    pub scenario_type: String,
    pub target_regions: Vec<String>,
    pub rto_seconds: u32,
    pub rpo_seconds: u32,
    pub data_loss_detected: bool,
    pub auto_recovered: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChaosGameDayV2 {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub scenario_name: String,
    pub scenario_type: String,
    pub target_regions: Vec<String>,
    pub rto_seconds: u32,
    pub rpo_seconds: u32,
    pub data_loss_detected: bool,
    pub auto_recovered: bool,
    pub passed: bool,
    pub executed_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewRedTeamExerciseSpec {
    pub tenant_id: Uuid,
    pub exercise_name: String,
    pub domain: String,
    pub attack_vector: String,
    pub critical_cves_found: u32,
    pub high_cves_found: u32,
    pub medium_cves_found: u32,
    pub low_cves_found: u32,
    pub remediated: bool,
    pub findings_summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RedTeamExercise {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub exercise_name: String,
    pub domain: String,
    pub attack_vector: String,
    pub critical_cves_found: u32,
    pub high_cves_found: u32,
    pub medium_cves_found: u32,
    pub low_cves_found: u32,
    pub remediated: bool,
    pub findings_summary: String,
    pub executed_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct V4HardeningGateReport {
    pub tenant_id: Uuid,
    pub gamedays_total: u32,
    pub gamedays_passed: u32,
    pub active_active_gameday_passed: bool,
    pub redteam_exercises_total: u32,
    pub adversarial_ai_closed: bool,
    pub ebpf_exercise_closed: bool,
    pub open_critical_cves: u32,
    pub open_high_cves: u32,
    pub zero_cve_hardened: bool,
    pub v4_gate_passed: bool,
    pub blocking_reasons: Vec<String>,
    pub evaluated_at: String,
}

fn row_to_gameday_v2(row: &Row<'_>) -> Result<ChaosGameDayV2, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let regions_json: String = row.get(4)?;
    let data_loss_int: i64 = row.get(7)?;
    let auto_recovered_int: i64 = row.get(8)?;
    let passed_int: i64 = row.get(9)?;
    let target_regions: Vec<String> = serde_json::from_str(&regions_json).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(4, rusqlite::types::Type::Text, Box::new(e))
    })?;

    Ok(ChaosGameDayV2 {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        scenario_name: row.get(2)?,
        scenario_type: row.get(3)?,
        target_regions,
        rto_seconds: row.get(5)?,
        rpo_seconds: row.get(6)?,
        data_loss_detected: data_loss_int != 0,
        auto_recovered: auto_recovered_int != 0,
        passed: passed_int != 0,
        executed_at: row.get(10)?,
    })
}

fn row_to_redteam_exercise(row: &Row<'_>) -> Result<RedTeamExercise, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let remediated_int: i64 = row.get(9)?;

    Ok(RedTeamExercise {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        exercise_name: row.get(2)?,
        domain: row.get(3)?,
        attack_vector: row.get(4)?,
        critical_cves_found: row.get(5)?,
        high_cves_found: row.get(6)?,
        medium_cves_found: row.get(7)?,
        low_cves_found: row.get(8)?,
        remediated: remediated_int != 0,
        findings_summary: row.get(10)?,
        executed_at: row.get(11)?,
    })
}

impl ControlStore {
    pub fn record_chaos_gameday_v2(
        &self,
        spec: NewChaosGameDayV2Spec,
        now: &str,
    ) -> Result<ChaosGameDayV2, StoreError> {
        let scenario_name = spec.scenario_name.trim().to_string();
        let scenario_type = spec.scenario_type.trim().to_ascii_lowercase();
        let target_regions: Vec<String> = spec
            .target_regions
            .into_iter()
            .map(|r| r.trim().to_string())
            .filter(|r| !r.is_empty())
            .collect();
        if scenario_name.is_empty() || scenario_type.is_empty() || target_regions.is_empty() {
            return Err(StoreError::Parse(
                "invalid chaos gameday v2 specification".to_string(),
            ));
        }

        let passed = !spec.data_loss_detected
            && spec.auto_recovered
            && spec.rto_seconds <= 300
            && spec.rpo_seconds <= 60;

        let id = Uuid::new_v4();
        let regions_json = serde_json::to_string(&target_regions)
            .map_err(|e| StoreError::Parse(format!("failed to serialize regions: {e}")))?;
        self.conn.execute(
            "INSERT INTO chaos_gamedays_v2 (
                id, tenant_id, scenario_name, scenario_type, target_regions_json,
                rto_seconds, rpo_seconds, data_loss_detected, auto_recovered, passed, executed_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                scenario_name,
                scenario_type,
                regions_json,
                spec.rto_seconds,
                spec.rpo_seconds,
                if spec.data_loss_detected { 1 } else { 0 },
                if spec.auto_recovered { 1 } else { 0 },
                if passed { 1 } else { 0 },
                now,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, scenario_name, scenario_type, target_regions_json,
                        rto_seconds, rpo_seconds, data_loss_detected, auto_recovered, passed, executed_at
                 FROM chaos_gamedays_v2 WHERE id = ?1",
                params![id.to_string()],
                row_to_gameday_v2,
            )
            .map_err(StoreError::from)
    }

    pub fn record_redteam_exercise(
        &self,
        spec: NewRedTeamExerciseSpec,
        now: &str,
    ) -> Result<RedTeamExercise, StoreError> {
        let exercise_name = spec.exercise_name.trim().to_string();
        let domain = spec.domain.trim().to_ascii_lowercase();
        let attack_vector = spec.attack_vector.trim().to_string();
        let findings_summary = spec.findings_summary.trim().to_string();
        if exercise_name.is_empty()
            || domain.is_empty()
            || attack_vector.is_empty()
            || findings_summary.is_empty()
        {
            return Err(StoreError::Parse(
                "invalid red-team exercise specification".to_string(),
            ));
        }

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO redteam_exercises (
                id, tenant_id, exercise_name, domain, attack_vector,
                critical_cves_found, high_cves_found, medium_cves_found, low_cves_found,
                remediated, findings_summary, executed_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                exercise_name,
                domain,
                attack_vector,
                spec.critical_cves_found,
                spec.high_cves_found,
                spec.medium_cves_found,
                spec.low_cves_found,
                if spec.remediated { 1 } else { 0 },
                findings_summary,
                now,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, exercise_name, domain, attack_vector,
                        critical_cves_found, high_cves_found, medium_cves_found, low_cves_found,
                        remediated, findings_summary, executed_at
                 FROM redteam_exercises WHERE id = ?1",
                params![id.to_string()],
                row_to_redteam_exercise,
            )
            .map_err(StoreError::from)
    }

    pub fn evaluate_v4_hardening_gate(
        &self,
        tenant_id: Uuid,
        now: &str,
    ) -> Result<V4HardeningGateReport, StoreError> {
        let mut gameday_stmt = self.conn.prepare(
            "SELECT id, tenant_id, scenario_name, scenario_type, target_regions_json,
                    rto_seconds, rpo_seconds, data_loss_detected, auto_recovered, passed, executed_at
             FROM chaos_gamedays_v2 WHERE tenant_id = ?1",
        )?;
        let gamedays: Vec<ChaosGameDayV2> = gameday_stmt
            .query_map(params![tenant_id.to_string()], row_to_gameday_v2)?
            .collect::<Result<Vec<_>, _>>()?;

        let mut redteam_stmt = self.conn.prepare(
            "SELECT id, tenant_id, exercise_name, domain, attack_vector,
                    critical_cves_found, high_cves_found, medium_cves_found, low_cves_found,
                    remediated, findings_summary, executed_at
             FROM redteam_exercises WHERE tenant_id = ?1",
        )?;
        let exercises: Vec<RedTeamExercise> = redteam_stmt
            .query_map(params![tenant_id.to_string()], row_to_redteam_exercise)?
            .collect::<Result<Vec<_>, _>>()?;

        let gamedays_total = gamedays.len() as u32;
        let gamedays_passed = gamedays.iter().filter(|g| g.passed).count() as u32;
        let active_active_gameday_passed = gamedays.iter().any(|g| {
            g.passed
                && (g.scenario_type.contains("active_active")
                    || g.scenario_type.contains("active-active"))
        });

        let redteam_exercises_total = exercises.len() as u32;
        let ai_exercises: Vec<&RedTeamExercise> = exercises
            .iter()
            .filter(|e| e.domain.contains("adversarial_ai") || e.domain == "ai")
            .collect();
        let ebpf_exercises: Vec<&RedTeamExercise> = exercises
            .iter()
            .filter(|e| e.domain.contains("ebpf"))
            .collect();

        let adversarial_ai_closed =
            !ai_exercises.is_empty() && ai_exercises.iter().all(|e| e.remediated);
        let ebpf_exercise_closed =
            !ebpf_exercises.is_empty() && ebpf_exercises.iter().all(|e| e.remediated);

        let open_critical_cves: u32 = exercises
            .iter()
            .filter(|e| !e.remediated)
            .map(|e| e.critical_cves_found)
            .sum();
        let open_high_cves: u32 = exercises
            .iter()
            .filter(|e| !e.remediated)
            .map(|e| e.high_cves_found)
            .sum();

        let zero_cve_hardened =
            redteam_exercises_total > 0 && open_critical_cves == 0 && open_high_cves == 0;

        let mut blocking_reasons = Vec::new();
        if gamedays_passed == 0 {
            blocking_reasons.push("no passing Chaos GameDay v2 exercise recorded".to_string());
        }
        if !active_active_gameday_passed {
            blocking_reasons
                .push("active-active multi-region GameDay v2 has not passed".to_string());
        }
        if !adversarial_ai_closed {
            blocking_reasons.push("adversarial AI red-team exercise is not closed".to_string());
        }
        if !ebpf_exercise_closed {
            blocking_reasons.push("eBPF kernel red-team exercise is not closed".to_string());
        }
        if open_critical_cves > 0 {
            blocking_reasons.push(format!(
                "{open_critical_cves} open critical CVE(s) block v4.0.0 hardening gate"
            ));
        }
        if open_high_cves > 0 {
            blocking_reasons.push(format!(
                "{open_high_cves} open high CVE(s) block v4.0.0 hardening gate"
            ));
        }
        if redteam_exercises_total == 0 {
            blocking_reasons.push("no red-team security exercises recorded".to_string());
        }

        let v4_gate_passed = blocking_reasons.is_empty();

        Ok(V4HardeningGateReport {
            tenant_id,
            gamedays_total,
            gamedays_passed,
            active_active_gameday_passed,
            redteam_exercises_total,
            adversarial_ai_closed,
            ebpf_exercise_closed,
            open_critical_cves,
            open_high_cves,
            zero_cve_hardened,
            v4_gate_passed,
            blocking_reasons,
            evaluated_at: now.to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v4_hardening_gate_requires_active_active_gameday_ai_ebpf_closure_and_zero_cves() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant = Uuid::new_v4();
        let other_tenant = Uuid::new_v4();

        // Initially blocked
        let initial = store
            .evaluate_v4_hardening_gate(tenant, "2026-12-17T18:00:00Z")
            .unwrap();
        assert!(!initial.v4_gate_passed);
        assert!(!initial.active_active_gameday_passed);
        assert!(!initial.adversarial_ai_closed);
        assert!(!initial.ebpf_exercise_closed);
        assert!(!initial.zero_cve_hardened);

        // Failed active-active GameDay (data loss or high RTO) does not satisfy gate
        let failed_gd = store
            .record_chaos_gameday_v2(
                NewChaosGameDayV2Spec {
                    tenant_id: tenant,
                    scenario_name: "eu-us-cutover-dryrun".to_string(),
                    scenario_type: "active_active_failover".to_string(),
                    target_regions: vec!["eu-central-1".to_string(), "us-east-1".to_string()],
                    rto_seconds: 420,
                    rpo_seconds: 10,
                    data_loss_detected: false,
                    auto_recovered: true,
                },
                "2026-12-17T18:01:00Z",
            )
            .unwrap();
        assert!(!failed_gd.passed);

        // Passing active-active GameDay v2
        let passed_gd = store
            .record_chaos_gameday_v2(
                NewChaosGameDayV2Spec {
                    tenant_id: tenant,
                    scenario_name: "eu-us-active-active-failover".to_string(),
                    scenario_type: "active_active_failover".to_string(),
                    target_regions: vec!["eu-central-1".to_string(), "us-east-1".to_string()],
                    rto_seconds: 45,
                    rpo_seconds: 0,
                    data_loss_detected: false,
                    auto_recovered: true,
                },
                "2026-12-17T18:02:00Z",
            )
            .unwrap();
        assert!(passed_gd.passed);

        // Unremediated adversarial AI exercise with 1 critical CVE blocks gate
        let ai_open = store
            .record_redteam_exercise(
                NewRedTeamExerciseSpec {
                    tenant_id: tenant,
                    exercise_name: "llm-gateway-jailbreak".to_string(),
                    domain: "adversarial_ai".to_string(),
                    attack_vector: "indirect_prompt_injection".to_string(),
                    critical_cves_found: 1,
                    high_cves_found: 2,
                    medium_cves_found: 1,
                    low_cves_found: 0,
                    remediated: false,
                    findings_summary: "System prompt leakage via tool output".to_string(),
                },
                "2026-12-17T18:03:00Z",
            )
            .unwrap();
        assert!(!ai_open.remediated);

        let blocked = store
            .evaluate_v4_hardening_gate(tenant, "2026-12-17T18:04:00Z")
            .unwrap();
        assert!(!blocked.v4_gate_passed);
        assert_eq!(blocked.open_critical_cves, 1);
        assert_eq!(blocked.open_high_cves, 2);
        assert!(!blocked.zero_cve_hardened);

        // Other tenant remains isolated
        let other_gate = store
            .evaluate_v4_hardening_gate(other_tenant, "2026-12-17T18:04:00Z")
            .unwrap();
        assert_eq!(other_gate.gamedays_total, 0);
        assert_eq!(other_gate.redteam_exercises_total, 0);
    }

    #[test]
    fn v4_hardening_gate_passes_when_all_exercises_closed_and_zero_critical_high_cves() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant = Uuid::new_v4();

        store
            .record_chaos_gameday_v2(
                NewChaosGameDayV2Spec {
                    tenant_id: tenant,
                    scenario_name: "global-active-active-cutover".to_string(),
                    scenario_type: "active_active_failover".to_string(),
                    target_regions: vec![
                        "eu-central-1".to_string(),
                        "us-east-1".to_string(),
                        "ap-south-1".to_string(),
                    ],
                    rto_seconds: 38,
                    rpo_seconds: 0,
                    data_loss_detected: false,
                    auto_recovered: true,
                },
                "2026-12-17T18:10:00Z",
            )
            .unwrap();

        store
            .record_redteam_exercise(
                NewRedTeamExerciseSpec {
                    tenant_id: tenant,
                    exercise_name: "adversarial-ai-redteam-v2".to_string(),
                    domain: "adversarial_ai".to_string(),
                    attack_vector: "prompt_injection_and_tenant_exfiltration".to_string(),
                    critical_cves_found: 0,
                    high_cves_found: 0,
                    medium_cves_found: 1,
                    low_cves_found: 2,
                    remediated: true,
                    findings_summary: "Guardrails verified; zero critical/high findings"
                        .to_string(),
                },
                "2026-12-17T18:11:00Z",
            )
            .unwrap();

        store
            .record_redteam_exercise(
                NewRedTeamExerciseSpec {
                    tenant_id: tenant,
                    exercise_name: "ebpf-syscall-escape-audit".to_string(),
                    domain: "ebpf_kernel".to_string(),
                    attack_vector: "bpf_map_oob_and_cgroup_bypass".to_string(),
                    critical_cves_found: 0,
                    high_cves_found: 0,
                    medium_cves_found: 0,
                    low_cves_found: 1,
                    remediated: true,
                    findings_summary: "Verifier and seccomp-bpf policies enforced".to_string(),
                },
                "2026-12-17T18:12:00Z",
            )
            .unwrap();

        let report = store
            .evaluate_v4_hardening_gate(tenant, "2026-12-17T18:15:00Z")
            .unwrap();
        assert!(report.v4_gate_passed);
        assert!(report.active_active_gameday_passed);
        assert!(report.adversarial_ai_closed);
        assert!(report.ebpf_exercise_closed);
        assert!(report.zero_cve_hardened);
        assert_eq!(report.open_critical_cves, 0);
        assert_eq!(report.open_high_cves, 0);
        assert!(report.blocking_reasons.is_empty());
    }
}

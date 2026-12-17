#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewContinuousProfileSpec {
    pub tenant_id: Uuid,
    pub service_name: String,
    pub trace_id: String,
    pub span_id: String,
    pub profile_type: String,
    pub stack_frames: String,
    pub cpu_ns: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ContinuousProfileSample {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub service_name: String,
    pub trace_id: String,
    pub span_id: String,
    pub profile_type: String,
    pub stack_frames: String,
    pub cpu_ns: u64,
    pub recorded_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NewSloBurnPolicySpec {
    pub tenant_id: Uuid,
    pub service_name: String,
    pub objective_pct: f64,
    pub fast_burn_threshold: f64,
    pub slow_burn_threshold: f64,
    pub window_minutes: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SloBurnPolicy {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub service_name: String,
    pub objective_pct: f64,
    pub fast_burn_threshold: f64,
    pub slow_burn_threshold: f64,
    pub window_minutes: u32,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SloBurnEvaluation {
    pub policy_id: Uuid,
    pub tenant_id: Uuid,
    pub service_name: String,
    pub objective_pct: f64,
    pub error_budget_pct: f64,
    pub observed_error_rate_pct: f64,
    pub burn_rate: f64,
    pub fast_burn_alert: bool,
    pub slow_burn_alert: bool,
    pub window_minutes: u32,
    pub correlated_profiles: Vec<ContinuousProfileSample>,
}

fn row_to_profile(row: &Row<'_>) -> Result<ContinuousProfileSample, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let cpu_ns_i64: i64 = row.get(7)?;
    Ok(ContinuousProfileSample {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        service_name: row.get(2)?,
        trace_id: row.get(3)?,
        span_id: row.get(4)?,
        profile_type: row.get(5)?,
        stack_frames: row.get(6)?,
        cpu_ns: cpu_ns_i64.max(0) as u64,
        recorded_at: row.get(8)?,
    })
}

fn row_to_policy(row: &Row<'_>) -> Result<SloBurnPolicy, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    Ok(SloBurnPolicy {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        service_name: row.get(2)?,
        objective_pct: row.get(3)?,
        fast_burn_threshold: row.get(4)?,
        slow_burn_threshold: row.get(5)?,
        window_minutes: row.get(6)?,
        updated_at: row.get(7)?,
    })
}

impl ControlStore {
    pub fn record_continuous_profile(
        &self,
        spec: NewContinuousProfileSpec,
        now: &str,
    ) -> Result<ContinuousProfileSample, StoreError> {
        let service_name = spec.service_name.trim().to_ascii_lowercase();
        let trace_id = spec.trace_id.trim();
        let span_id = spec.span_id.trim();
        let profile_type = spec.profile_type.trim().to_ascii_lowercase();
        let stack_frames = spec.stack_frames.trim();
        if service_name.is_empty()
            || trace_id.is_empty()
            || span_id.is_empty()
            || profile_type.is_empty()
            || stack_frames.is_empty()
            || spec.cpu_ns > i64::MAX as u64
        {
            return Err(StoreError::Parse(
                "invalid continuous profile sample".to_string(),
            ));
        }

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO continuous_profiles (
                id, tenant_id, service_name, trace_id, span_id, profile_type,
                stack_frames, cpu_ns, recorded_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                service_name,
                trace_id,
                span_id,
                profile_type,
                stack_frames,
                spec.cpu_ns as i64,
                now,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, service_name, trace_id, span_id, profile_type,
                        stack_frames, cpu_ns, recorded_at
                 FROM continuous_profiles WHERE id = ?1",
                params![id.to_string()],
                row_to_profile,
            )
            .map_err(StoreError::from)
    }

    pub fn list_continuous_profiles(
        &self,
        tenant_id: Uuid,
        trace_id: Option<&str>,
        service_name: Option<&str>,
    ) -> Result<Vec<ContinuousProfileSample>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, service_name, trace_id, span_id, profile_type,
                    stack_frames, cpu_ns, recorded_at
             FROM continuous_profiles
             WHERE tenant_id = ?1
               AND (?2 IS NULL OR trace_id = ?2)
               AND (?3 IS NULL OR service_name = ?3)
             ORDER BY recorded_at DESC, cpu_ns DESC",
        )?;
        let normalized_service = service_name
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty());
        let normalized_trace = trace_id.map(str::trim).filter(|s| !s.is_empty());
        let rows = stmt.query_map(
            params![
                tenant_id.to_string(),
                normalized_trace,
                normalized_service.as_deref(),
            ],
            row_to_profile,
        )?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn upsert_slo_burn_policy(
        &self,
        spec: NewSloBurnPolicySpec,
        now: &str,
    ) -> Result<SloBurnPolicy, StoreError> {
        let service_name = spec.service_name.trim().to_ascii_lowercase();
        if service_name.is_empty()
            || !spec.objective_pct.is_finite()
            || spec.objective_pct <= 0.0
            || spec.objective_pct >= 100.0
            || !spec.fast_burn_threshold.is_finite()
            || !spec.slow_burn_threshold.is_finite()
            || spec.slow_burn_threshold <= 0.0
            || spec.fast_burn_threshold < spec.slow_burn_threshold
            || spec.window_minutes == 0
        {
            return Err(StoreError::Parse(
                "invalid SLO burn policy specification".to_string(),
            ));
        }

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO slo_burn_policies (
                id, tenant_id, service_name, objective_pct, fast_burn_threshold,
                slow_burn_threshold, window_minutes, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(tenant_id, service_name) DO UPDATE SET
                objective_pct = excluded.objective_pct,
                fast_burn_threshold = excluded.fast_burn_threshold,
                slow_burn_threshold = excluded.slow_burn_threshold,
                window_minutes = excluded.window_minutes,
                updated_at = excluded.updated_at",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                service_name,
                spec.objective_pct,
                spec.fast_burn_threshold,
                spec.slow_burn_threshold,
                spec.window_minutes,
                now,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, service_name, objective_pct, fast_burn_threshold,
                        slow_burn_threshold, window_minutes, updated_at
                 FROM slo_burn_policies
                 WHERE tenant_id = ?1 AND service_name = ?2",
                params![spec.tenant_id.to_string(), service_name],
                row_to_policy,
            )
            .map_err(StoreError::from)
    }

    pub fn evaluate_slo_burn(
        &self,
        tenant_id: Uuid,
        service_name: &str,
        observed_error_rate_pct: f64,
    ) -> Result<SloBurnEvaluation, StoreError> {
        if !observed_error_rate_pct.is_finite()
            || observed_error_rate_pct < 0.0
            || observed_error_rate_pct > 100.0
        {
            return Err(StoreError::Parse(
                "invalid observed error rate percentage".to_string(),
            ));
        }

        let normalized_service = service_name.trim().to_ascii_lowercase();
        let policy = self
            .conn
            .query_row(
                "SELECT id, tenant_id, service_name, objective_pct, fast_burn_threshold,
                        slow_burn_threshold, window_minutes, updated_at
                 FROM slo_burn_policies
                 WHERE tenant_id = ?1 AND service_name = ?2",
                params![tenant_id.to_string(), normalized_service],
                row_to_policy,
            )
            .optional()?
            .ok_or(StoreError::NotFound(tenant_id))?;

        let error_budget_pct = 100.0 - policy.objective_pct;
        let burn_rate = observed_error_rate_pct / error_budget_pct;
        let fast_burn_alert = burn_rate >= policy.fast_burn_threshold;
        let slow_burn_alert = burn_rate >= policy.slow_burn_threshold;
        let correlated_profiles =
            self.list_continuous_profiles(tenant_id, None, Some(&policy.service_name))?;

        Ok(SloBurnEvaluation {
            policy_id: policy.id,
            tenant_id: policy.tenant_id,
            service_name: policy.service_name,
            objective_pct: policy.objective_pct,
            error_budget_pct,
            observed_error_rate_pct,
            burn_rate,
            fast_burn_alert,
            slow_burn_alert,
            window_minutes: policy.window_minutes,
            correlated_profiles,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trace_to_profile_correlation_links_ebpf_samples() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant = Uuid::new_v4();
        let trace_a = "4bf92f3577b34da6a3ce929d0e0e4736";
        let trace_b = "00f067aa0ba902b7219129f32b4f2100";

        let s1 = store
            .record_continuous_profile(
                NewContinuousProfileSpec {
                    tenant_id: tenant,
                    service_name: "checkout-api".to_string(),
                    trace_id: trace_a.to_string(),
                    span_id: "00f067aa0ba902b7".to_string(),
                    profile_type: "cpu".to_string(),
                    stack_frames: "main;handle_checkout;sql_query".to_string(),
                    cpu_ns: 45_000_000,
                },
                "2026-12-17T18:00:00Z",
            )
            .unwrap();
        store
            .record_continuous_profile(
                NewContinuousProfileSpec {
                    tenant_id: tenant,
                    service_name: "checkout-api".to_string(),
                    trace_id: trace_b.to_string(),
                    span_id: "a1b2c3d4e5f60708".to_string(),
                    profile_type: "cpu".to_string(),
                    stack_frames: "main;healthz".to_string(),
                    cpu_ns: 1_000_000,
                },
                "2026-12-17T18:00:01Z",
            )
            .unwrap();

        let correlated = store
            .list_continuous_profiles(tenant, Some(trace_a), None)
            .unwrap();
        assert_eq!(correlated.len(), 1);
        assert_eq!(correlated[0].id, s1.id);
        assert_eq!(correlated[0].span_id, "00f067aa0ba902b7");
        assert_eq!(correlated[0].stack_frames, "main;handle_checkout;sql_query");
    }

    #[test]
    fn fast_burn_alert_fires_when_error_budget_burn_exceeds_threshold() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant = Uuid::new_v4();

        store
            .record_continuous_profile(
                NewContinuousProfileSpec {
                    tenant_id: tenant,
                    service_name: "edge-proxy".to_string(),
                    trace_id: "trace-burn-1".to_string(),
                    span_id: "span-burn-1".to_string(),
                    profile_type: "offcpu".to_string(),
                    stack_frames: "epoll_wait;upstream_connect".to_string(),
                    cpu_ns: 120_000_000,
                },
                "2026-12-17T18:05:00Z",
            )
            .unwrap();

        store
            .upsert_slo_burn_policy(
                NewSloBurnPolicySpec {
                    tenant_id: tenant,
                    service_name: "edge-proxy".to_string(),
                    objective_pct: 99.9, // 0.1% error budget
                    fast_burn_threshold: 14.4,
                    slow_burn_threshold: 6.0,
                    window_minutes: 60,
                },
                "2026-12-17T18:05:00Z",
            )
            .unwrap();

        // 0.2% error rate => 2.0x burn rate -> neither fast nor slow alert
        let healthy = store.evaluate_slo_burn(tenant, "edge-proxy", 0.2).unwrap();
        assert!(!healthy.fast_burn_alert);
        assert!(!healthy.slow_burn_alert);

        // 1.5% error rate => 15.0x burn rate >= 14.4 -> fast burn alert fires
        let burning = store.evaluate_slo_burn(tenant, "edge-proxy", 1.5).unwrap();
        assert!(burning.fast_burn_alert);
        assert!(burning.slow_burn_alert);
        assert!((burning.burn_rate - 15.0).abs() < 1e-6);
        assert_eq!(burning.correlated_profiles.len(), 1);
    }

    #[test]
    fn tenant_isolation_prevents_cross_tenant_profile_and_slo_access() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();

        store
            .record_continuous_profile(
                NewContinuousProfileSpec {
                    tenant_id: tenant_a,
                    service_name: "payments".to_string(),
                    trace_id: "trace-iso-1".to_string(),
                    span_id: "span-iso-1".to_string(),
                    profile_type: "cpu".to_string(),
                    stack_frames: "main;charge_card".to_string(),
                    cpu_ns: 9_000_000,
                },
                "2026-12-17T18:10:00Z",
            )
            .unwrap();

        store
            .upsert_slo_burn_policy(
                NewSloBurnPolicySpec {
                    tenant_id: tenant_a,
                    service_name: "payments".to_string(),
                    objective_pct: 99.95,
                    fast_burn_threshold: 14.4,
                    slow_burn_threshold: 6.0,
                    window_minutes: 60,
                },
                "2026-12-17T18:10:00Z",
            )
            .unwrap();

        let b_profiles = store
            .list_continuous_profiles(tenant_b, Some("trace-iso-1"), None)
            .unwrap();
        assert!(b_profiles.is_empty());

        let b_eval = store.evaluate_slo_burn(tenant_b, "payments", 1.0);
        assert!(matches!(b_eval, Err(StoreError::NotFound(_))));
    }
}

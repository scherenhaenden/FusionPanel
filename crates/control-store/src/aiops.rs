#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NewAiopsAnomalySpec {
    pub tenant_id: Uuid,
    pub target_id: String,
    pub metric_name: String,
    pub baseline_mean: f64,
    pub baseline_stddev: f64,
    pub observed_value: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AiopsAnomalyRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub target_id: String,
    pub metric_name: String,
    pub baseline_mean: f64,
    pub baseline_stddev: f64,
    pub observed_value: f64,
    pub z_score: f64,
    pub is_anomalous: bool,
    pub severity: String,
    pub recorded_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NewCapacityForecastSpec {
    pub tenant_id: Uuid,
    pub target_id: String,
    pub resource_kind: String,
    pub current_utilization_pct: f64,
    pub growth_rate_pct_per_hour: f64,
    pub threshold_pct: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CapacityForecast {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub target_id: String,
    pub resource_kind: String,
    pub current_utilization_pct: f64,
    pub growth_rate_pct_per_hour: f64,
    pub threshold_pct: f64,
    pub hours_to_exhaustion: Option<f64>,
    pub exhaustion_imminent: bool,
    pub forecasted_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SelfHealingRequest {
    pub tenant_id: Uuid,
    pub target_id: String,
    pub playbook: String,
    pub cooldown_seconds: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SelfHealingExecution {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub target_id: String,
    pub playbook: String,
    pub cooldown_seconds: i64,
    pub executed: bool,
    pub guardrail_reason: Option<String>,
    pub executed_at: String,
}

fn parse_uuid_col(col: usize, raw: String) -> Result<Uuid, rusqlite::Error> {
    Uuid::parse_str(&raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(col, rusqlite::types::Type::Text, Box::new(e))
    })
}

fn row_to_anomaly(row: &Row<'_>) -> Result<AiopsAnomalyRecord, rusqlite::Error> {
    let id = parse_uuid_col(0, row.get(0)?)?;
    let tenant_id = parse_uuid_col(1, row.get(1)?)?;
    let anomalous_int: i64 = row.get(8)?;
    Ok(AiopsAnomalyRecord {
        id,
        tenant_id,
        target_id: row.get(2)?,
        metric_name: row.get(3)?,
        baseline_mean: row.get(4)?,
        baseline_stddev: row.get(5)?,
        observed_value: row.get(6)?,
        z_score: row.get(7)?,
        is_anomalous: anomalous_int != 0,
        severity: row.get(9)?,
        recorded_at: row.get(10)?,
    })
}

fn row_to_forecast(row: &Row<'_>) -> Result<CapacityForecast, rusqlite::Error> {
    let id = parse_uuid_col(0, row.get(0)?)?;
    let tenant_id = parse_uuid_col(1, row.get(1)?)?;
    let imminent_int: i64 = row.get(8)?;
    Ok(CapacityForecast {
        id,
        tenant_id,
        target_id: row.get(2)?,
        resource_kind: row.get(3)?,
        current_utilization_pct: row.get(4)?,
        growth_rate_pct_per_hour: row.get(5)?,
        threshold_pct: row.get(6)?,
        hours_to_exhaustion: row.get(7)?,
        exhaustion_imminent: imminent_int != 0,
        forecasted_at: row.get(9)?,
    })
}

fn row_to_execution(row: &Row<'_>) -> Result<SelfHealingExecution, rusqlite::Error> {
    let id = parse_uuid_col(0, row.get(0)?)?;
    let tenant_id = parse_uuid_col(1, row.get(1)?)?;
    let executed_int: i64 = row.get(5)?;
    Ok(SelfHealingExecution {
        id,
        tenant_id,
        target_id: row.get(2)?,
        playbook: row.get(3)?,
        cooldown_seconds: row.get(4)?,
        executed: executed_int != 0,
        guardrail_reason: row.get(6)?,
        executed_at: row.get(7)?,
    })
}

/// Parses an RFC3339 timestamp (`YYYY-MM-DDTHH:MM:SS[...](Z|+HH:MM|-HH:MM)`) into Unix seconds.
fn parse_rfc3339_unix(ts: &str) -> Result<i64, StoreError> {
    let s = ts.trim();
    if s.len() < 20 {
        return Err(StoreError::Parse("invalid RFC3339 timestamp".to_string()));
    }
    let date_part = &s[0..10];
    let sep = s.as_bytes()[10];
    if sep != b'T' && sep != b't' && sep != b' ' {
        return Err(StoreError::Parse("invalid RFC3339 separator".to_string()));
    }
    let year: i64 = date_part[0..4]
        .parse()
        .map_err(|_| StoreError::Parse("invalid year".to_string()))?;
    let month: i64 = date_part[5..7]
        .parse()
        .map_err(|_| StoreError::Parse("invalid month".to_string()))?;
    let day: i64 = date_part[8..10]
        .parse()
        .map_err(|_| StoreError::Parse("invalid day".to_string()))?;
    if date_part.as_bytes()[4] != b'-' || date_part.as_bytes()[7] != b'-' {
        return Err(StoreError::Parse("invalid date format".to_string()));
    }

    let time_and_tz = &s[11..];
    let hour: i64 = time_and_tz[0..2]
        .parse()
        .map_err(|_| StoreError::Parse("invalid hour".to_string()))?;
    let minute: i64 = time_and_tz[3..5]
        .parse()
        .map_err(|_| StoreError::Parse("invalid minute".to_string()))?;
    let second: i64 = time_and_tz[6..8]
        .parse()
        .map_err(|_| StoreError::Parse("invalid second".to_string()))?;
    if time_and_tz.as_bytes()[2] != b':' || time_and_tz.as_bytes()[5] != b':' {
        return Err(StoreError::Parse("invalid time format".to_string()));
    }
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || !(0..=23).contains(&hour)
        || !(0..=59).contains(&minute)
        || !(0..=60).contains(&second)
    {
        return Err(StoreError::Parse(
            "timestamp component out of range".to_string(),
        ));
    }

    let rest = &time_and_tz[8..];
    let tz_part = if let Some(stripped) = rest.strip_prefix('.') {
        let idx = stripped
            .find(|c: char| !c.is_ascii_digit())
            .ok_or_else(|| StoreError::Parse("missing timezone offset".to_string()))?;
        &stripped[idx..]
    } else {
        rest
    };

    let tz_offset_secs: i64 = if tz_part == "Z" || tz_part == "z" {
        0
    } else if tz_part.len() == 6 && (tz_part.starts_with('+') || tz_part.starts_with('-')) {
        let sign = if tz_part.starts_with('+') { 1 } else { -1 };
        let off_h: i64 = tz_part[1..3]
            .parse()
            .map_err(|_| StoreError::Parse("invalid tz hour".to_string()))?;
        let off_m: i64 = tz_part[4..6]
            .parse()
            .map_err(|_| StoreError::Parse("invalid tz minute".to_string()))?;
        sign * (off_h * 3600 + off_m * 60)
    } else {
        return Err(StoreError::Parse("invalid timezone offset".to_string()));
    };

    // Howard Hinnant's civil-from-days algorithm (days since 1970-01-01).
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * m + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;

    Ok(days * 86_400 + hour * 3600 + minute * 60 + second - tz_offset_secs)
}

impl ControlStore {
    pub fn record_aiops_anomaly(
        &self,
        spec: NewAiopsAnomalySpec,
        now: &str,
    ) -> Result<AiopsAnomalyRecord, StoreError> {
        let target_id = spec.target_id.trim();
        let metric_name = spec.metric_name.trim().to_ascii_lowercase();
        let recorded_at = now.trim();
        if target_id.is_empty()
            || metric_name.is_empty()
            || recorded_at.is_empty()
            || !spec.baseline_mean.is_finite()
            || !spec.baseline_stddev.is_finite()
            || spec.baseline_stddev <= 0.0
            || !spec.observed_value.is_finite()
        {
            return Err(StoreError::Parse(
                "invalid AIOps anomaly specification".to_string(),
            ));
        }

        let z_score = (spec.observed_value - spec.baseline_mean).abs() / spec.baseline_stddev;
        let is_anomalous = z_score >= 3.0;
        let severity = if z_score >= 5.0 {
            "critical"
        } else if z_score >= 3.0 {
            "warning"
        } else {
            "normal"
        };

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO aiops_anomalies (
                id, tenant_id, target_id, metric_name, baseline_mean, baseline_stddev,
                observed_value, z_score, is_anomalous, severity, recorded_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                target_id,
                metric_name,
                spec.baseline_mean,
                spec.baseline_stddev,
                spec.observed_value,
                z_score,
                if is_anomalous { 1 } else { 0 },
                severity,
                recorded_at,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, target_id, metric_name, baseline_mean, baseline_stddev,
                        observed_value, z_score, is_anomalous, severity, recorded_at
                 FROM aiops_anomalies WHERE id = ?1",
                params![id.to_string()],
                row_to_anomaly,
            )
            .map_err(StoreError::from)
    }

    pub fn list_aiops_anomalies(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<AiopsAnomalyRecord>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, target_id, metric_name, baseline_mean, baseline_stddev,
                    observed_value, z_score, is_anomalous, severity, recorded_at
             FROM aiops_anomalies
             WHERE tenant_id = ?1
             ORDER BY recorded_at DESC, id ASC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_anomaly)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn forecast_capacity_exhaustion(
        &self,
        spec: NewCapacityForecastSpec,
        now: &str,
    ) -> Result<CapacityForecast, StoreError> {
        let target_id = spec.target_id.trim();
        let resource_kind = spec.resource_kind.trim().to_ascii_lowercase();
        let forecasted_at = now.trim();
        if target_id.is_empty()
            || resource_kind.is_empty()
            || forecasted_at.is_empty()
            || !spec.current_utilization_pct.is_finite()
            || !(0.0..=100.0).contains(&spec.current_utilization_pct)
            || !spec.growth_rate_pct_per_hour.is_finite()
            || !spec.threshold_pct.is_finite()
            || !(1.0..=100.0).contains(&spec.threshold_pct)
        {
            return Err(StoreError::Parse(
                "invalid capacity forecast specification".to_string(),
            ));
        }

        let hours_to_exhaustion = if spec.current_utilization_pct >= spec.threshold_pct {
            Some(0.0)
        } else if spec.growth_rate_pct_per_hour > 0.0 {
            Some(
                (spec.threshold_pct - spec.current_utilization_pct) / spec.growth_rate_pct_per_hour,
            )
        } else {
            None
        };
        let exhaustion_imminent = hours_to_exhaustion.is_some_and(|h| h <= 24.0);

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO capacity_forecasts (
                id, tenant_id, target_id, resource_kind, current_utilization_pct,
                growth_rate_pct_per_hour, threshold_pct, hours_to_exhaustion,
                exhaustion_imminent, forecasted_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                target_id,
                resource_kind,
                spec.current_utilization_pct,
                spec.growth_rate_pct_per_hour,
                spec.threshold_pct,
                hours_to_exhaustion,
                if exhaustion_imminent { 1 } else { 0 },
                forecasted_at,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, target_id, resource_kind, current_utilization_pct,
                        growth_rate_pct_per_hour, threshold_pct, hours_to_exhaustion,
                        exhaustion_imminent, forecasted_at
                 FROM capacity_forecasts WHERE id = ?1",
                params![id.to_string()],
                row_to_forecast,
            )
            .map_err(StoreError::from)
    }

    pub fn execute_self_healing_playbook(
        &self,
        spec: SelfHealingRequest,
        now: &str,
    ) -> Result<SelfHealingExecution, StoreError> {
        let target_id = spec.target_id.trim();
        let playbook = spec.playbook.trim().to_ascii_lowercase();
        let executed_at = now.trim();
        if target_id.is_empty() || playbook.is_empty() || spec.cooldown_seconds < 0 {
            return Err(StoreError::Parse(
                "invalid self-healing playbook request".to_string(),
            ));
        }
        let now_unix = parse_rfc3339_unix(executed_at)?;

        let last_executed_at: Option<String> = self
            .conn
            .query_row(
                "SELECT executed_at
                 FROM self_healing_executions
                 WHERE tenant_id = ?1 AND target_id = ?2 AND playbook = ?3 AND executed = 1
                 ORDER BY executed_at DESC, id DESC
                 LIMIT 1",
                params![spec.tenant_id.to_string(), target_id, playbook],
                |row| row.get(0),
            )
            .optional()?;

        let mut executed = true;
        let mut guardrail_reason: Option<String> = None;

        if let Some(prev_ts) = last_executed_at {
            if spec.cooldown_seconds > 0 {
                let prev_unix = parse_rfc3339_unix(&prev_ts)?;
                let cooldown_until = prev_unix.saturating_add(spec.cooldown_seconds);
                if now_unix < cooldown_until {
                    executed = false;
                    guardrail_reason = Some(format!(
                        "cooldown_active: {}s remaining",
                        cooldown_until - now_unix
                    ));
                }
            }
        }

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO self_healing_executions (
                id, tenant_id, target_id, playbook, cooldown_seconds,
                executed, guardrail_reason, executed_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                target_id,
                playbook,
                spec.cooldown_seconds,
                if executed { 1 } else { 0 },
                guardrail_reason,
                executed_at,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, target_id, playbook, cooldown_seconds,
                        executed, guardrail_reason, executed_at
                 FROM self_healing_executions WHERE id = ?1",
                params![id.to_string()],
                row_to_execution,
            )
            .map_err(StoreError::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aiops_anomaly_scoring_classifies_normal_warning_and_critical() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant = Uuid::new_v4();

        let normal = store
            .record_aiops_anomaly(
                NewAiopsAnomalySpec {
                    tenant_id: tenant,
                    target_id: "node-1".to_string(),
                    metric_name: "cpu_pct".to_string(),
                    baseline_mean: 40.0,
                    baseline_stddev: 5.0,
                    observed_value: 48.0,
                },
                "2026-12-17T17:00:00Z",
            )
            .unwrap();
        assert!(!normal.is_anomalous);
        assert_eq!(normal.severity, "normal");
        assert!((normal.z_score - 1.6).abs() < 1e-9);

        let warning = store
            .record_aiops_anomaly(
                NewAiopsAnomalySpec {
                    tenant_id: tenant,
                    target_id: "node-1".to_string(),
                    metric_name: "cpu_pct".to_string(),
                    baseline_mean: 40.0,
                    baseline_stddev: 5.0,
                    observed_value: 57.5,
                },
                "2026-12-17T17:01:00Z",
            )
            .unwrap();
        assert!(warning.is_anomalous);
        assert_eq!(warning.severity, "warning");
        assert!((warning.z_score - 3.5).abs() < 1e-9);

        let critical = store
            .record_aiops_anomaly(
                NewAiopsAnomalySpec {
                    tenant_id: tenant,
                    target_id: "node-1".to_string(),
                    metric_name: "cpu_pct".to_string(),
                    baseline_mean: 40.0,
                    baseline_stddev: 5.0,
                    observed_value: 70.0,
                },
                "2026-12-17T17:02:00Z",
            )
            .unwrap();
        assert!(critical.is_anomalous);
        assert_eq!(critical.severity, "critical");
        assert!((critical.z_score - 6.0).abs() < 1e-9);
    }

    #[test]
    fn aiops_capacity_exhaustion_forecasts_eta_and_imminence() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant = Uuid::new_v4();

        let imminent = store
            .forecast_capacity_exhaustion(
                NewCapacityForecastSpec {
                    tenant_id: tenant,
                    target_id: "node-disk-1".to_string(),
                    resource_kind: "disk".to_string(),
                    current_utilization_pct: 80.0,
                    growth_rate_pct_per_hour: 2.0,
                    threshold_pct: 96.0,
                },
                "2026-12-17T17:00:00Z",
            )
            .unwrap();
        assert!(imminent.exhaustion_imminent);
        assert!((imminent.hours_to_exhaustion.unwrap() - 8.0).abs() < 1e-9);

        let steady = store
            .forecast_capacity_exhaustion(
                NewCapacityForecastSpec {
                    tenant_id: tenant,
                    target_id: "node-cpu-1".to_string(),
                    resource_kind: "cpu".to_string(),
                    current_utilization_pct: 50.0,
                    growth_rate_pct_per_hour: 0.0,
                    threshold_pct: 95.0,
                },
                "2026-12-17T17:00:00Z",
            )
            .unwrap();
        assert!(!steady.exhaustion_imminent);
        assert!(steady.hours_to_exhaustion.is_none());
    }

    #[test]
    fn aiops_self_healing_cooldown_blocks_repeated_remediation_and_isolates_tenants() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();

        // First execution succeeds
        let first = store
            .execute_self_healing_playbook(
                SelfHealingRequest {
                    tenant_id: tenant_a,
                    target_id: "node-1".to_string(),
                    playbook: "prune_tmp_logs".to_string(),
                    cooldown_seconds: 300,
                },
                "2026-12-17T17:00:00Z",
            )
            .unwrap();
        assert!(first.executed);
        assert!(first.guardrail_reason.is_none());

        // Repeated execution within 300s is blocked by cooldown guardrail
        let blocked = store
            .execute_self_healing_playbook(
                SelfHealingRequest {
                    tenant_id: tenant_a,
                    target_id: "node-1".to_string(),
                    playbook: "prune_tmp_logs".to_string(),
                    cooldown_seconds: 300,
                },
                "2026-12-17T17:02:00Z",
            )
            .unwrap();
        assert!(!blocked.executed);
        assert!(blocked
            .guardrail_reason
            .as_deref()
            .unwrap()
            .contains("cooldown_active"));

        // Tenant B is isolated and can execute on the same target_id/playbook immediately
        let tenant_b_exec = store
            .execute_self_healing_playbook(
                SelfHealingRequest {
                    tenant_id: tenant_b,
                    target_id: "node-1".to_string(),
                    playbook: "prune_tmp_logs".to_string(),
                    cooldown_seconds: 300,
                },
                "2026-12-17T17:02:00Z",
            )
            .unwrap();
        assert!(tenant_b_exec.executed);

        // Tenant A after cooldown expires (300s) succeeds again
        let after_cooldown = store
            .execute_self_healing_playbook(
                SelfHealingRequest {
                    tenant_id: tenant_a,
                    target_id: "node-1".to_string(),
                    playbook: "prune_tmp_logs".to_string(),
                    cooldown_seconds: 300,
                },
                "2026-12-17T17:05:00Z",
            )
            .unwrap();
        assert!(after_cooldown.executed);
    }

    #[test]
    fn aiops_anomalies_are_isolated_per_tenant() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();

        store
            .record_aiops_anomaly(
                NewAiopsAnomalySpec {
                    tenant_id: tenant_a,
                    target_id: "node-a".to_string(),
                    metric_name: "disk_pct".to_string(),
                    baseline_mean: 50.0,
                    baseline_stddev: 4.0,
                    observed_value: 74.0,
                },
                "2026-12-17T17:00:00Z",
            )
            .unwrap();

        let list_a = store.list_aiops_anomalies(tenant_a).unwrap();
        let list_b = store.list_aiops_anomalies(tenant_b).unwrap();
        assert_eq!(list_a.len(), 1);
        assert_eq!(list_a[0].target_id, "node-a");
        assert!(list_b.is_empty());
    }
}

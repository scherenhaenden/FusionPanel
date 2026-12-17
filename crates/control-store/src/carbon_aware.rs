#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewGridCarbonTelemetrySpec {
    pub tenant_id: Uuid,
    pub region: String,
    pub gco2_per_kwh: u32,
    pub renewable_pct: u32,
    pub green_window_available_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GridCarbonTelemetry {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub region: String,
    pub gco2_per_kwh: u32,
    pub renewable_pct: u32,
    pub green_window_available_at: Option<String>,
    pub recorded_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CarbonScheduleRequestSpec {
    pub tenant_id: Uuid,
    pub workload_name: String,
    pub max_gco2_per_kwh: u32,
    pub deferrable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GreenPlacementDecision {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub workload_name: String,
    pub selected_region: String,
    pub gco2_per_kwh: u32,
    pub renewable_pct: u32,
    pub deferred: bool,
    pub scheduled_for: String,
    pub decided_at: String,
}

fn row_to_telemetry(row: &Row<'_>) -> Result<GridCarbonTelemetry, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    Ok(GridCarbonTelemetry {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        region: row.get(2)?,
        gco2_per_kwh: row.get(3)?,
        renewable_pct: row.get(4)?,
        green_window_available_at: row.get(5)?,
        recorded_at: row.get(6)?,
    })
}

fn row_to_decision(row: &Row<'_>) -> Result<GreenPlacementDecision, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let deferred_int: i64 = row.get(6)?;
    Ok(GreenPlacementDecision {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        workload_name: row.get(2)?,
        selected_region: row.get(3)?,
        gco2_per_kwh: row.get(4)?,
        renewable_pct: row.get(5)?,
        deferred: deferred_int != 0,
        scheduled_for: row.get(7)?,
        decided_at: row.get(8)?,
    })
}

impl ControlStore {
    pub fn record_grid_carbon_telemetry(
        &self,
        spec: NewGridCarbonTelemetrySpec,
        now: &str,
    ) -> Result<GridCarbonTelemetry, StoreError> {
        let region = spec.region.trim().to_ascii_lowercase();
        if region.is_empty() || spec.renewable_pct > 100 {
            return Err(StoreError::Parse(
                "invalid grid carbon telemetry specification".to_string(),
            ));
        }
        let green_window = spec
            .green_window_available_at
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO grid_carbon_telemetry (
                id, tenant_id, region, gco2_per_kwh, renewable_pct, green_window_available_at, recorded_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                region,
                spec.gco2_per_kwh,
                spec.renewable_pct,
                green_window,
                now,
            ],
        )?;
        self.conn
            .query_row(
                "SELECT id, tenant_id, region, gco2_per_kwh, renewable_pct, green_window_available_at, recorded_at
                 FROM grid_carbon_telemetry WHERE id = ?1",
                params![id.to_string()],
                row_to_telemetry,
            )
            .map_err(StoreError::from)
    }

    pub fn list_grid_carbon_telemetry(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<GridCarbonTelemetry>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, region, gco2_per_kwh, renewable_pct, green_window_available_at, recorded_at
             FROM grid_carbon_telemetry
             WHERE tenant_id = ?1
             ORDER BY gco2_per_kwh ASC, renewable_pct DESC, region ASC, recorded_at DESC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_telemetry)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn schedule_carbon_aware_workload(
        &self,
        spec: CarbonScheduleRequestSpec,
        now: &str,
    ) -> Result<GreenPlacementDecision, StoreError> {
        let workload_name = spec.workload_name.trim().to_string();
        if workload_name.is_empty() {
            return Err(StoreError::Parse(
                "invalid carbon-aware workload specification".to_string(),
            ));
        }

        let candidates = self.list_grid_carbon_telemetry(spec.tenant_id)?;
        let best = candidates.first().ok_or_else(|| {
            StoreError::Parse("no grid carbon telemetry available for tenant".to_string())
        })?;

        let (selected, deferred, scheduled_for) = if best.gco2_per_kwh <= spec.max_gco2_per_kwh {
            (best, false, now.to_string())
        } else if spec.deferrable {
            let defer_target = if best.green_window_available_at.is_some() {
                best
            } else {
                candidates
                    .iter()
                    .find(|c| c.green_window_available_at.is_some())
                    .ok_or_else(|| {
                        StoreError::Parse(
                            "grid carbon intensity exceeds threshold and no green window is available"
                                .to_string(),
                        )
                    })?
            };
            let window = defer_target
                .green_window_available_at
                .clone()
                .expect("checked is_some above");
            (defer_target, true, window)
        } else {
            (best, false, now.to_string())
        };

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO carbon_placement_decisions (
                id, tenant_id, workload_name, selected_region, gco2_per_kwh, renewable_pct,
                deferred, scheduled_for, decided_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                workload_name,
                selected.region,
                selected.gco2_per_kwh,
                selected.renewable_pct,
                if deferred { 1 } else { 0 },
                scheduled_for,
                now,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, workload_name, selected_region, gco2_per_kwh, renewable_pct,
                        deferred, scheduled_for, decided_at
                 FROM carbon_placement_decisions WHERE id = ?1",
                params![id.to_string()],
                row_to_decision,
            )
            .map_err(StoreError::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn carbon_aware_selects_lowest_gco2_region() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant = Uuid::new_v4();
        let now = "2026-12-17T18:00:00Z";

        store
            .record_grid_carbon_telemetry(
                NewGridCarbonTelemetrySpec {
                    tenant_id: tenant,
                    region: "us-east-1".to_string(),
                    gco2_per_kwh: 380,
                    renewable_pct: 25,
                    green_window_available_at: Some("2026-12-17T22:00:00Z".to_string()),
                },
                now,
            )
            .unwrap();
        store
            .record_grid_carbon_telemetry(
                NewGridCarbonTelemetrySpec {
                    tenant_id: tenant,
                    region: "eu-north-1".to_string(),
                    gco2_per_kwh: 28,
                    renewable_pct: 96,
                    green_window_available_at: None,
                },
                now,
            )
            .unwrap();

        let decision = store
            .schedule_carbon_aware_workload(
                CarbonScheduleRequestSpec {
                    tenant_id: tenant,
                    workload_name: "nightly-etl".to_string(),
                    max_gco2_per_kwh: 100,
                    deferrable: true,
                },
                now,
            )
            .unwrap();

        assert_eq!(decision.selected_region, "eu-north-1");
        assert_eq!(decision.gco2_per_kwh, 28);
        assert_eq!(decision.renewable_pct, 96);
        assert!(!decision.deferred);
        assert_eq!(decision.scheduled_for, now);
    }

    #[test]
    fn carbon_aware_defers_to_green_window_when_above_threshold() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant = Uuid::new_v4();
        let now = "2026-12-17T18:00:00Z";
        let green_window = "2026-12-18T02:00:00Z";

        store
            .record_grid_carbon_telemetry(
                NewGridCarbonTelemetrySpec {
                    tenant_id: tenant,
                    region: "de-central-1".to_string(),
                    gco2_per_kwh: 240,
                    renewable_pct: 42,
                    green_window_available_at: Some(green_window.to_string()),
                },
                now,
            )
            .unwrap();

        let decision = store
            .schedule_carbon_aware_workload(
                CarbonScheduleRequestSpec {
                    tenant_id: tenant,
                    workload_name: "ml-batch-train".to_string(),
                    max_gco2_per_kwh: 100,
                    deferrable: true,
                },
                now,
            )
            .unwrap();

        assert_eq!(decision.selected_region, "de-central-1");
        assert!(decision.deferred);
        assert_eq!(decision.scheduled_for, green_window);
    }

    #[test]
    fn carbon_aware_enforces_tenant_isolation() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();
        let now = "2026-12-17T18:00:00Z";

        store
            .record_grid_carbon_telemetry(
                NewGridCarbonTelemetrySpec {
                    tenant_id: tenant_a,
                    region: "eu-north-1".to_string(),
                    gco2_per_kwh: 20,
                    renewable_pct: 98,
                    green_window_available_at: None,
                },
                now,
            )
            .unwrap();

        assert!(store
            .list_grid_carbon_telemetry(tenant_b)
            .unwrap()
            .is_empty());
        assert!(store
            .schedule_carbon_aware_workload(
                CarbonScheduleRequestSpec {
                    tenant_id: tenant_b,
                    workload_name: "isolated-job".to_string(),
                    max_gco2_per_kwh: 50,
                    deferrable: false,
                },
                now,
            )
            .is_err());
    }
}

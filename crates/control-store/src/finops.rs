#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewFinOpsCostSpec {
    pub tenant_id: Uuid,
    pub project_name: String,
    pub resource_kind: String,
    pub resource_id: String,
    pub provider: String,
    pub cost_cents: i64,
    pub currency: String,
    pub period_start: String,
    pub period_end: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FinOpsCostEntry {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub project_name: String,
    pub resource_kind: String,
    pub resource_id: String,
    pub provider: String,
    pub cost_cents: i64,
    pub currency: String,
    pub period_start: String,
    pub period_end: String,
    pub recorded_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewSpotPlacementSpec {
    pub tenant_id: Uuid,
    pub workload_name: String,
    pub primary_provider: String,
    pub primary_region: String,
    pub on_demand_cents_per_hour: i64,
    pub spot_provider: String,
    pub spot_region: String,
    pub spot_cents_per_hour: i64,
    pub min_savings_pct: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SpotPlacementHook {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub workload_name: String,
    pub primary_provider: String,
    pub primary_region: String,
    pub on_demand_cents_per_hour: i64,
    pub spot_provider: String,
    pub spot_region: String,
    pub spot_cents_per_hour: i64,
    pub arbitrage_savings_pct: u32,
    pub arbitrage_triggered: bool,
    pub min_savings_pct: u32,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RightsizingInput {
    pub tenant_id: Uuid,
    pub workload_name: String,
    pub current_instance_type: String,
    pub recommended_instance_type: String,
    pub cpu_utilization_pct: u32,
    pub memory_utilization_pct: u32,
    pub current_monthly_cents: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RightsizingAdvice {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub workload_name: String,
    pub current_instance_type: String,
    pub recommended_instance_type: String,
    pub cpu_utilization_pct: u32,
    pub memory_utilization_pct: u32,
    pub current_monthly_cents: i64,
    pub projected_monthly_cents: i64,
    pub estimated_monthly_savings_cents: i64,
    pub recommendation_kind: String,
    pub generated_at: String,
}

fn parse_uuid_col(col: usize, raw: String) -> Result<Uuid, rusqlite::Error> {
    Uuid::parse_str(&raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(col, rusqlite::types::Type::Text, Box::new(e))
    })
}

fn row_to_cost_entry(row: &Row<'_>) -> Result<FinOpsCostEntry, rusqlite::Error> {
    Ok(FinOpsCostEntry {
        id: parse_uuid_col(0, row.get(0)?)?,
        tenant_id: parse_uuid_col(1, row.get(1)?)?,
        project_name: row.get(2)?,
        resource_kind: row.get(3)?,
        resource_id: row.get(4)?,
        provider: row.get(5)?,
        cost_cents: row.get(6)?,
        currency: row.get(7)?,
        period_start: row.get(8)?,
        period_end: row.get(9)?,
        recorded_at: row.get(10)?,
    })
}

fn row_to_spot_placement(row: &Row<'_>) -> Result<SpotPlacementHook, rusqlite::Error> {
    let triggered_int: i64 = row.get(10)?;
    Ok(SpotPlacementHook {
        id: parse_uuid_col(0, row.get(0)?)?,
        tenant_id: parse_uuid_col(1, row.get(1)?)?,
        workload_name: row.get(2)?,
        primary_provider: row.get(3)?,
        primary_region: row.get(4)?,
        on_demand_cents_per_hour: row.get(5)?,
        spot_provider: row.get(6)?,
        spot_region: row.get(7)?,
        spot_cents_per_hour: row.get(8)?,
        arbitrage_savings_pct: row.get(9)?,
        arbitrage_triggered: triggered_int != 0,
        min_savings_pct: row.get(11)?,
        created_at: row.get(12)?,
    })
}

fn row_to_rightsizing_advice(row: &Row<'_>) -> Result<RightsizingAdvice, rusqlite::Error> {
    Ok(RightsizingAdvice {
        id: parse_uuid_col(0, row.get(0)?)?,
        tenant_id: parse_uuid_col(1, row.get(1)?)?,
        workload_name: row.get(2)?,
        current_instance_type: row.get(3)?,
        recommended_instance_type: row.get(4)?,
        cpu_utilization_pct: row.get(5)?,
        memory_utilization_pct: row.get(6)?,
        current_monthly_cents: row.get(7)?,
        projected_monthly_cents: row.get(8)?,
        estimated_monthly_savings_cents: row.get(9)?,
        recommendation_kind: row.get(10)?,
        generated_at: row.get(11)?,
    })
}

impl ControlStore {
    pub fn record_finops_cost(
        &self,
        spec: NewFinOpsCostSpec,
        now: &str,
    ) -> Result<FinOpsCostEntry, StoreError> {
        let project_name = spec.project_name.trim().to_ascii_lowercase();
        let resource_kind = spec.resource_kind.trim().to_ascii_lowercase();
        let resource_id = spec.resource_id.trim();
        let provider = spec.provider.trim().to_ascii_lowercase();
        let currency = spec.currency.trim().to_ascii_uppercase();
        if project_name.is_empty()
            || resource_kind.is_empty()
            || resource_id.is_empty()
            || provider.is_empty()
            || currency.len() != 3
            || spec.cost_cents < 0
            || spec.period_start.trim().is_empty()
            || spec.period_end.trim().is_empty()
        {
            return Err(StoreError::Parse(
                "invalid FinOps cost entry specification".to_string(),
            ));
        }

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO finops_cost_entries (
                id, tenant_id, project_name, resource_kind, resource_id, provider,
                cost_cents, currency, period_start, period_end, recorded_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                project_name,
                resource_kind,
                resource_id,
                provider,
                spec.cost_cents,
                currency,
                spec.period_start.trim(),
                spec.period_end.trim(),
                now,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, project_name, resource_kind, resource_id, provider,
                        cost_cents, currency, period_start, period_end, recorded_at
                 FROM finops_cost_entries WHERE id = ?1",
                params![id.to_string()],
                row_to_cost_entry,
            )
            .map_err(StoreError::from)
    }

    pub fn list_finops_costs(&self, tenant_id: Uuid) -> Result<Vec<FinOpsCostEntry>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, project_name, resource_kind, resource_id, provider,
                    cost_cents, currency, period_start, period_end, recorded_at
             FROM finops_cost_entries
             WHERE tenant_id = ?1
             ORDER BY recorded_at DESC, project_name ASC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_cost_entry)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn register_spot_placement(
        &self,
        spec: NewSpotPlacementSpec,
        now: &str,
    ) -> Result<SpotPlacementHook, StoreError> {
        let workload_name = spec.workload_name.trim().to_ascii_lowercase();
        let primary_provider = spec.primary_provider.trim().to_ascii_lowercase();
        let primary_region = spec.primary_region.trim().to_ascii_lowercase();
        let spot_provider = spec.spot_provider.trim().to_ascii_lowercase();
        let spot_region = spec.spot_region.trim().to_ascii_lowercase();
        if workload_name.is_empty()
            || primary_provider.is_empty()
            || primary_region.is_empty()
            || spot_provider.is_empty()
            || spot_region.is_empty()
            || spec.on_demand_cents_per_hour <= 0
            || spec.spot_cents_per_hour < 0
            || spec.min_savings_pct > 100
        {
            return Err(StoreError::Parse(
                "invalid spot placement specification".to_string(),
            ));
        }

        let arbitrage_savings_pct = if spec.spot_cents_per_hour < spec.on_demand_cents_per_hour {
            let diff = spec.on_demand_cents_per_hour - spec.spot_cents_per_hour;
            ((diff * 100) / spec.on_demand_cents_per_hour) as u32
        } else {
            0
        };
        let arbitrage_triggered = spec.spot_cents_per_hour < spec.on_demand_cents_per_hour
            && arbitrage_savings_pct >= spec.min_savings_pct;

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO spot_placements (
                id, tenant_id, workload_name, primary_provider, primary_region,
                on_demand_cents_per_hour, spot_provider, spot_region, spot_cents_per_hour,
                arbitrage_savings_pct, arbitrage_triggered, min_savings_pct, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                workload_name,
                primary_provider,
                primary_region,
                spec.on_demand_cents_per_hour,
                spot_provider,
                spot_region,
                spec.spot_cents_per_hour,
                arbitrage_savings_pct,
                if arbitrage_triggered { 1 } else { 0 },
                spec.min_savings_pct,
                now,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, workload_name, primary_provider, primary_region,
                        on_demand_cents_per_hour, spot_provider, spot_region, spot_cents_per_hour,
                        arbitrage_savings_pct, arbitrage_triggered, min_savings_pct, created_at
                 FROM spot_placements WHERE id = ?1",
                params![id.to_string()],
                row_to_spot_placement,
            )
            .map_err(StoreError::from)
    }

    pub fn generate_rightsizing_advice(
        &self,
        input: RightsizingInput,
        now: &str,
    ) -> Result<RightsizingAdvice, StoreError> {
        let workload_name = input.workload_name.trim().to_ascii_lowercase();
        let current_instance_type = input.current_instance_type.trim().to_string();
        if workload_name.is_empty()
            || current_instance_type.is_empty()
            || input.cpu_utilization_pct > 100
            || input.memory_utilization_pct > 100
            || input.current_monthly_cents <= 0
        {
            return Err(StoreError::Parse(
                "invalid rightsizing advice input".to_string(),
            ));
        }

        let (recommendation_kind, recommended_instance_type, projected_monthly_cents) =
            if input.cpu_utilization_pct < 5 && input.memory_utilization_pct < 10 {
                let rec = if input.recommended_instance_type.trim().is_empty() {
                    "none (idle)".to_string()
                } else {
                    input.recommended_instance_type.trim().to_string()
                };
                ("terminate_idle".to_string(), rec, 0)
            } else if input.cpu_utilization_pct < 40 && input.memory_utilization_pct < 50 {
                let rec = if input.recommended_instance_type.trim().is_empty() {
                    format!("{current_instance_type}-small")
                } else {
                    input.recommended_instance_type.trim().to_string()
                };
                ("downsize".to_string(), rec, input.current_monthly_cents / 2)
            } else {
                (
                    "rightsized".to_string(),
                    current_instance_type.clone(),
                    input.current_monthly_cents,
                )
            };

        let estimated_monthly_savings_cents = input.current_monthly_cents - projected_monthly_cents;
        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO rightsizing_advice (
                id, tenant_id, workload_name, current_instance_type, recommended_instance_type,
                cpu_utilization_pct, memory_utilization_pct, current_monthly_cents,
                projected_monthly_cents, estimated_monthly_savings_cents, recommendation_kind,
                generated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                id.to_string(),
                input.tenant_id.to_string(),
                workload_name,
                current_instance_type,
                recommended_instance_type,
                input.cpu_utilization_pct,
                input.memory_utilization_pct,
                input.current_monthly_cents,
                projected_monthly_cents,
                estimated_monthly_savings_cents,
                recommendation_kind,
                now,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, workload_name, current_instance_type,
                        recommended_instance_type, cpu_utilization_pct, memory_utilization_pct,
                        current_monthly_cents, projected_monthly_cents,
                        estimated_monthly_savings_cents, recommendation_kind, generated_at
                 FROM rightsizing_advice WHERE id = ?1",
                params![id.to_string()],
                row_to_rightsizing_advice,
            )
            .map_err(StoreError::from)
    }

    pub fn list_rightsizing_advice(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<RightsizingAdvice>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, workload_name, current_instance_type,
                    recommended_instance_type, cpu_utilization_pct, memory_utilization_pct,
                    current_monthly_cents, projected_monthly_cents,
                    estimated_monthly_savings_cents, recommendation_kind, generated_at
             FROM rightsizing_advice
             WHERE tenant_id = ?1
             ORDER BY generated_at DESC, workload_name ASC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_rightsizing_advice)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finops_cost_attribution_and_tenant_isolation() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();

        let entry_a = store
            .record_finops_cost(
                NewFinOpsCostSpec {
                    tenant_id: tenant_a,
                    project_name: "ai-inference".to_string(),
                    resource_kind: "gpu".to_string(),
                    resource_id: "gpu-node-01".to_string(),
                    provider: "hetzner".to_string(),
                    cost_cents: 42_500,
                    currency: "usd".to_string(),
                    period_start: "2026-12-01T00:00:00Z".to_string(),
                    period_end: "2026-12-17T00:00:00Z".to_string(),
                },
                "2026-12-17T17:00:00Z",
            )
            .unwrap();
        assert_eq!(entry_a.currency, "USD");
        assert_eq!(entry_a.cost_cents, 42_500);

        store
            .record_finops_cost(
                NewFinOpsCostSpec {
                    tenant_id: tenant_b,
                    project_name: "web-hosting".to_string(),
                    resource_kind: "compute".to_string(),
                    resource_id: "vm-02".to_string(),
                    provider: "aws".to_string(),
                    cost_cents: 12_000,
                    currency: "USD".to_string(),
                    period_start: "2026-12-01T00:00:00Z".to_string(),
                    period_end: "2026-12-17T00:00:00Z".to_string(),
                },
                "2026-12-17T17:01:00Z",
            )
            .unwrap();

        let costs_a = store.list_finops_costs(tenant_a).unwrap();
        assert_eq!(costs_a.len(), 1);
        assert_eq!(costs_a[0].project_name, "ai-inference");

        let costs_b = store.list_finops_costs(tenant_b).unwrap();
        assert_eq!(costs_b.len(), 1);
        assert_eq!(costs_b[0].project_name, "web-hosting");
    }

    #[test]
    fn finops_spot_arbitrage_triggers_when_savings_meet_threshold() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant = Uuid::new_v4();

        let triggered = store
            .register_spot_placement(
                NewSpotPlacementSpec {
                    tenant_id: tenant,
                    workload_name: "batch-transcode".to_string(),
                    primary_provider: "aws".to_string(),
                    primary_region: "us-east-1".to_string(),
                    on_demand_cents_per_hour: 200,
                    spot_provider: "gcp".to_string(),
                    spot_region: "us-central1".to_string(),
                    spot_cents_per_hour: 70,
                    min_savings_pct: 50,
                },
                "2026-12-17T17:05:00Z",
            )
            .unwrap();
        assert_eq!(triggered.arbitrage_savings_pct, 65);
        assert!(triggered.arbitrage_triggered);

        let not_triggered = store
            .register_spot_placement(
                NewSpotPlacementSpec {
                    tenant_id: tenant,
                    workload_name: "latency-api".to_string(),
                    primary_provider: "aws".to_string(),
                    primary_region: "eu-central-1".to_string(),
                    on_demand_cents_per_hour: 100,
                    spot_provider: "hetzner".to_string(),
                    spot_region: "fsn1".to_string(),
                    spot_cents_per_hour: 85,
                    min_savings_pct: 30,
                },
                "2026-12-17T17:06:00Z",
            )
            .unwrap();
        assert_eq!(not_triggered.arbitrage_savings_pct, 15);
        assert!(!not_triggered.arbitrage_triggered);
    }

    #[test]
    fn finops_rightsizing_savings_and_tenant_isolation() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();

        let idle = store
            .generate_rightsizing_advice(
                RightsizingInput {
                    tenant_id: tenant_a,
                    workload_name: "stale-preview".to_string(),
                    current_instance_type: "c6i.2xlarge".to_string(),
                    recommended_instance_type: String::new(),
                    cpu_utilization_pct: 2,
                    memory_utilization_pct: 4,
                    current_monthly_cents: 24_000,
                },
                "2026-12-17T17:10:00Z",
            )
            .unwrap();
        assert_eq!(idle.recommendation_kind, "terminate_idle");
        assert_eq!(idle.estimated_monthly_savings_cents, 24_000);

        let downsize = store
            .generate_rightsizing_advice(
                RightsizingInput {
                    tenant_id: tenant_a,
                    workload_name: "staging-api".to_string(),
                    current_instance_type: "m6i.xlarge".to_string(),
                    recommended_instance_type: "m6i.large".to_string(),
                    cpu_utilization_pct: 18,
                    memory_utilization_pct: 25,
                    current_monthly_cents: 14_000,
                },
                "2026-12-17T17:11:00Z",
            )
            .unwrap();
        assert_eq!(downsize.recommendation_kind, "downsize");
        assert_eq!(downsize.recommended_instance_type, "m6i.large");
        assert_eq!(downsize.estimated_monthly_savings_cents, 7_000);

        assert_eq!(store.list_rightsizing_advice(tenant_a).unwrap().len(), 2);
        assert!(store.list_rightsizing_advice(tenant_b).unwrap().is_empty());
    }
}

#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UsageMetricKind {
    InferenceTokens,
    StorageIops,
    EgressGb,
    CpuSeconds,
}

impl UsageMetricKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::InferenceTokens => "inference_tokens",
            Self::StorageIops => "storage_iops",
            Self::EgressGb => "egress_gb",
            Self::CpuSeconds => "cpu_seconds",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, StoreError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "inference_tokens" => Ok(Self::InferenceTokens),
            "storage_iops" => Ok(Self::StorageIops),
            "egress_gb" => Ok(Self::EgressGb),
            "cpu_seconds" => Ok(Self::CpuSeconds),
            _ => Err(StoreError::Parse(format!(
                "unsupported usage metric kind: {raw}"
            ))),
        }
    }

    pub fn default_unit_price_cents(&self) -> i64 {
        match self {
            Self::InferenceTokens => 1,
            Self::StorageIops => 2,
            Self::EgressGb => 9,
            Self::CpuSeconds => 1,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewBillingCommitmentSpec {
    pub tenant_id: Uuid,
    pub plan_name: String,
    pub committed_cents: i64,
    pub tier_discount_pct: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BillingCommitment {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub plan_name: String,
    pub committed_cents: i64,
    pub remaining_cents: i64,
    pub tier_discount_pct: u32,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewUsageRatingSpec {
    pub tenant_id: Uuid,
    pub commitment_id: Option<Uuid>,
    pub metric_kind: UsageMetricKind,
    pub quantity: u64,
    pub unit_price_cents: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UsageRatingInvoice {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub commitment_id: Option<Uuid>,
    pub metric_kind: UsageMetricKind,
    pub quantity: u64,
    pub unit_price_cents: i64,
    pub gross_cents: i64,
    pub applied_discount_pct: u32,
    pub discount_cents: i64,
    pub net_cents: i64,
    pub commitment_drawn_cents: i64,
    pub payable_cents: i64,
    pub rated_at: String,
}

pub fn compute_tiered_discount_pct(quantity: u64, commitment_discount_pct: u32) -> u32 {
    let volume_discount_pct: u32 = if quantity >= 100_000 {
        20
    } else if quantity >= 10_000 {
        10
    } else if quantity >= 1_000 {
        5
    } else {
        0
    };
    volume_discount_pct
        .saturating_add(commitment_discount_pct)
        .min(80)
}

fn row_to_commitment(row: &Row<'_>) -> Result<BillingCommitment, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    Ok(BillingCommitment {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        plan_name: row.get(2)?,
        committed_cents: row.get(3)?,
        remaining_cents: row.get(4)?,
        tier_discount_pct: row.get(5)?,
        created_at: row.get(6)?,
        updated_at: row.get(7)?,
    })
}

fn row_to_invoice(row: &Row<'_>) -> Result<UsageRatingInvoice, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let commitment_str: Option<String> = row.get(2)?;
    let metric_str: String = row.get(3)?;
    let quantity_i64: i64 = row.get(4)?;

    let commitment_id = match commitment_str {
        Some(s) => Some(Uuid::parse_str(&s).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
        })?),
        None => None,
    };

    let metric_kind = UsageMetricKind::parse(&metric_str).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(e))
    })?;

    Ok(UsageRatingInvoice {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        commitment_id,
        metric_kind,
        quantity: quantity_i64 as u64,
        unit_price_cents: row.get(5)?,
        gross_cents: row.get(6)?,
        applied_discount_pct: row.get(7)?,
        discount_cents: row.get(8)?,
        net_cents: row.get(9)?,
        commitment_drawn_cents: row.get(10)?,
        payable_cents: row.get(11)?,
        rated_at: row.get(12)?,
    })
}

impl ControlStore {
    pub fn create_billing_commitment(
        &self,
        spec: NewBillingCommitmentSpec,
        now: &str,
    ) -> Result<BillingCommitment, StoreError> {
        let plan_name = spec.plan_name.trim().to_string();
        if plan_name.is_empty() || spec.committed_cents <= 0 || spec.tier_discount_pct > 80 {
            return Err(StoreError::Parse(
                "invalid billing commitment specification".to_string(),
            ));
        }

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO billing_commitments_v2 (
                id, tenant_id, plan_name, committed_cents, remaining_cents,
                tier_discount_pct, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?4, ?5, ?6, ?6)",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                plan_name,
                spec.committed_cents,
                spec.tier_discount_pct,
                now,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, plan_name, committed_cents, remaining_cents,
                        tier_discount_pct, created_at, updated_at
                 FROM billing_commitments_v2 WHERE id = ?1",
                params![id.to_string()],
                row_to_commitment,
            )
            .map_err(StoreError::from)
    }

    pub fn get_billing_commitment(
        &self,
        tenant_id: Uuid,
        commitment_id: Uuid,
    ) -> Result<BillingCommitment, StoreError> {
        self.conn
            .query_row(
                "SELECT id, tenant_id, plan_name, committed_cents, remaining_cents,
                        tier_discount_pct, created_at, updated_at
                 FROM billing_commitments_v2 WHERE tenant_id = ?1 AND id = ?2",
                params![tenant_id.to_string(), commitment_id.to_string()],
                row_to_commitment,
            )
            .optional()?
            .ok_or(StoreError::NotFound(commitment_id))
    }

    pub fn rate_usage_and_invoice(
        &self,
        spec: NewUsageRatingSpec,
        now: &str,
    ) -> Result<UsageRatingInvoice, StoreError> {
        if spec.quantity == 0 || spec.unit_price_cents <= 0 {
            return Err(StoreError::Parse(
                "usage quantity and unit_price_cents must be positive".to_string(),
            ));
        }

        let qty_i64 = i64::try_from(spec.quantity)
            .map_err(|_| StoreError::Parse("usage quantity exceeds i64 range".to_string()))?;
        let gross_cents = qty_i64
            .checked_mul(spec.unit_price_cents)
            .ok_or_else(|| StoreError::Parse("gross amount overflow".to_string()))?;

        let commitment = match spec.commitment_id {
            Some(cid) => Some(self.get_billing_commitment(spec.tenant_id, cid)?),
            None => None,
        };

        let commitment_discount_pct = commitment
            .as_ref()
            .map(|c| c.tier_discount_pct)
            .unwrap_or(0);
        let applied_discount_pct =
            compute_tiered_discount_pct(spec.quantity, commitment_discount_pct);
        let discount_cents = gross_cents * i64::from(applied_discount_pct) / 100;
        let net_cents = gross_cents - discount_cents;

        let commitment_drawn_cents = match &commitment {
            Some(c) => net_cents.min(c.remaining_cents),
            None => 0,
        };
        let payable_cents = net_cents - commitment_drawn_cents;

        if let Some(c) = &commitment {
            let next_remaining = c.remaining_cents - commitment_drawn_cents;
            self.conn.execute(
                "UPDATE billing_commitments_v2
                 SET remaining_cents = ?3, updated_at = ?4
                 WHERE tenant_id = ?1 AND id = ?2",
                params![
                    spec.tenant_id.to_string(),
                    c.id.to_string(),
                    next_remaining,
                    now,
                ],
            )?;
        }

        let invoice_id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO billing_usage_invoices_v2 (
                id, tenant_id, commitment_id, metric_kind, quantity, unit_price_cents,
                gross_cents, applied_discount_pct, discount_cents, net_cents,
                commitment_drawn_cents, payable_cents, rated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                invoice_id.to_string(),
                spec.tenant_id.to_string(),
                spec.commitment_id.map(|id| id.to_string()),
                spec.metric_kind.as_str(),
                qty_i64,
                spec.unit_price_cents,
                gross_cents,
                applied_discount_pct,
                discount_cents,
                net_cents,
                commitment_drawn_cents,
                payable_cents,
                now,
            ],
        )?;

        self.conn
            .query_row(
                "SELECT id, tenant_id, commitment_id, metric_kind, quantity, unit_price_cents,
                        gross_cents, applied_discount_pct, discount_cents, net_cents,
                        commitment_drawn_cents, payable_cents, rated_at
                 FROM billing_usage_invoices_v2 WHERE id = ?1",
                params![invoice_id.to_string()],
                row_to_invoice,
            )
            .map_err(StoreError::from)
    }

    pub fn list_billing_v2_invoices(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<UsageRatingInvoice>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, commitment_id, metric_kind, quantity, unit_price_cents,
                    gross_cents, applied_discount_pct, discount_cents, net_cents,
                    commitment_drawn_cents, payable_cents, rated_at
             FROM billing_usage_invoices_v2
             WHERE tenant_id = ?1
             ORDER BY rated_at DESC, id DESC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_invoice)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiered_discount_calculation_scales_with_volume_and_commitment() {
        assert_eq!(compute_tiered_discount_pct(500, 0), 0);
        assert_eq!(compute_tiered_discount_pct(1_000, 0), 5);
        assert_eq!(compute_tiered_discount_pct(10_000, 10), 20);
        assert_eq!(compute_tiered_discount_pct(100_000, 15), 35);
        assert_eq!(compute_tiered_discount_pct(200_000, 75), 80);
    }

    #[test]
    fn commitment_drawdown_and_overflow_to_payable() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant = Uuid::new_v4();

        let commitment = store
            .create_billing_commitment(
                NewBillingCommitmentSpec {
                    tenant_id: tenant,
                    plan_name: "enterprise-annual".to_string(),
                    committed_cents: 10_000,
                    tier_discount_pct: 10,
                },
                "2026-12-17T18:00:00Z",
            )
            .unwrap();
        assert_eq!(commitment.remaining_cents, 10_000);

        // 10_000 units @ 1 cent = 10_000 gross; 10% volume + 10% commitment = 20% discount -> 8_000 net
        let inv1 = store
            .rate_usage_and_invoice(
                NewUsageRatingSpec {
                    tenant_id: tenant,
                    commitment_id: Some(commitment.id),
                    metric_kind: UsageMetricKind::InferenceTokens,
                    quantity: 10_000,
                    unit_price_cents: 1,
                },
                "2026-12-17T18:01:00Z",
            )
            .unwrap();
        assert_eq!(inv1.gross_cents, 10_000);
        assert_eq!(inv1.applied_discount_pct, 20);
        assert_eq!(inv1.discount_cents, 2_000);
        assert_eq!(inv1.net_cents, 8_000);
        assert_eq!(inv1.commitment_drawn_cents, 8_000);
        assert_eq!(inv1.payable_cents, 0);

        let updated_c = store.get_billing_commitment(tenant, commitment.id).unwrap();
        assert_eq!(updated_c.remaining_cents, 2_000);

        // 500 units @ 10 cents = 5_000 gross; 0% volume + 10% commitment = 10% discount -> 4_500 net
        // Draws remaining 2_000 from commitment, leaving 2_500 payable
        let inv2 = store
            .rate_usage_and_invoice(
                NewUsageRatingSpec {
                    tenant_id: tenant,
                    commitment_id: Some(commitment.id),
                    metric_kind: UsageMetricKind::EgressGb,
                    quantity: 500,
                    unit_price_cents: 10,
                },
                "2026-12-17T18:02:00Z",
            )
            .unwrap();
        assert_eq!(inv2.net_cents, 4_500);
        assert_eq!(inv2.commitment_drawn_cents, 2_000);
        assert_eq!(inv2.payable_cents, 2_500);

        let exhausted_c = store.get_billing_commitment(tenant, commitment.id).unwrap();
        assert_eq!(exhausted_c.remaining_cents, 0);
    }

    #[test]
    fn tenant_isolation_enforced_for_commitments_and_invoices() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();

        let commitment_a = store
            .create_billing_commitment(
                NewBillingCommitmentSpec {
                    tenant_id: tenant_a,
                    plan_name: "pro-commit".to_string(),
                    committed_cents: 5_000,
                    tier_discount_pct: 5,
                },
                "2026-12-17T18:00:00Z",
            )
            .unwrap();

        // Tenant B cannot draw down Tenant A's commitment
        assert!(store
            .rate_usage_and_invoice(
                NewUsageRatingSpec {
                    tenant_id: tenant_b,
                    commitment_id: Some(commitment_a.id),
                    metric_kind: UsageMetricKind::StorageIops,
                    quantity: 1_000,
                    unit_price_cents: 2,
                },
                "2026-12-17T18:01:00Z",
            )
            .is_err());

        // Tenant A rates usage; Tenant B cannot see Tenant A's invoices
        store
            .rate_usage_and_invoice(
                NewUsageRatingSpec {
                    tenant_id: tenant_a,
                    commitment_id: Some(commitment_a.id),
                    metric_kind: UsageMetricKind::CpuSeconds,
                    quantity: 1_000,
                    unit_price_cents: 1,
                },
                "2026-12-17T18:02:00Z",
            )
            .unwrap();

        assert_eq!(store.list_billing_v2_invoices(tenant_a).unwrap().len(), 1);
        assert_eq!(store.list_billing_v2_invoices(tenant_b).unwrap().len(), 0);
    }
}

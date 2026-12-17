#![forbid(unsafe_code)]
//! Transactional, tenant-scoped usage and billing ledger.
use crate::ControlStore;
use rusqlite::{params, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use uuid::Uuid;

#[derive(Debug, thiserror::Error)]
pub enum BillingError {
    #[error("invalid billing input")]
    Invalid,
    #[error("billing resource not found")]
    NotFound,
    #[error("billing conflict")]
    Conflict,
    #[error("billing database error")]
    Database(#[from] rusqlite::Error),
    #[error("billing data error")]
    Data(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Meter {
    Sites,
    Databases,
    DiskGb,
    BandwidthGb,
    GpuHours,
    CareUnits,
}
impl Meter {
    fn key(self) -> &'static str {
        match self {
            Self::Sites => "sites",
            Self::Databases => "databases",
            Self::DiskGb => "disk_gb",
            Self::BandwidthGb => "bandwidth_gb",
            Self::GpuHours => "gpu_hours",
            Self::CareUnits => "care_units",
        }
    }
    fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "sites" => Self::Sites,
            "databases" => Self::Databases,
            "disk_gb" => Self::DiskGb,
            "bandwidth_gb" => Self::BandwidthGb,
            "gpu_hours" => Self::GpuHours,
            "care_units" => Self::CareUnits,
            _ => return None,
        })
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BillingPlan {
    pub id: Uuid,
    pub name: String,
    pub currency: String,
    pub grace_seconds: i64,
    /// Integer minor currency units per metered unit.
    pub rates: BTreeMap<Meter, u64>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UsageEvent {
    pub source_key: String,
    pub meter: Meter,
    pub quantity: u64,
    pub occurred: i64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InvoiceLine {
    pub meter: Meter,
    pub quantity: u64,
    pub unit_price: u64,
    pub amount: u64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Invoice {
    pub id: Uuid,
    pub reseller: Uuid,
    pub start: i64,
    pub end: i64,
    pub currency: String,
    pub total: u64,
    pub lines: Vec<InvoiceLine>,
    pub status: String,
    pub grace_until: Option<i64>,
}
#[derive(Debug, Clone, Serialize)]
pub struct Subscription {
    pub reseller: Uuid,
    pub plan: Uuid,
    pub status: String,
}

fn audit(
    tx: &Transaction<'_>,
    tenant: Uuid,
    reseller: Option<Uuid>,
    action: &str,
    resource: &str,
    actor: &str,
    now: i64,
) -> Result<(), BillingError> {
    tx.execute(
        "INSERT INTO billing_audit VALUES (?1,?2,?3,?4,?5,?6,?7)",
        params![
            Uuid::new_v4().to_string(),
            tenant.to_string(),
            reseller.map(|r| r.to_string()),
            action,
            resource,
            actor,
            now
        ],
    )?;
    Ok(())
}
fn reseller_exists(tx: &Transaction<'_>, tenant: Uuid, reseller: Uuid) -> Result<(), BillingError> {
    let n: i64 = tx.query_row(
        "SELECT COUNT(*) FROM resellers WHERE tenant_id=?1 AND id=?2",
        params![tenant.to_string(), reseller.to_string()],
        |r| r.get(0),
    )?;
    if n != 1 {
        return Err(BillingError::NotFound);
    }
    Ok(())
}
fn valid_id(id: Uuid) -> Result<(), BillingError> {
    if id.is_nil() {
        Err(BillingError::Invalid)
    } else {
        Ok(())
    }
}
fn valid_key(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 200
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:-/".contains(&b))
}
type InvoiceRow = (
    String,
    String,
    i64,
    i64,
    String,
    i64,
    String,
    String,
    Option<i64>,
);

fn invoice_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<InvoiceRow> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
        row.get(5)?,
        row.get(6)?,
        row.get(7)?,
        row.get(8)?,
    ))
}
fn decode_invoice(r: InvoiceRow) -> Result<Invoice, BillingError> {
    Ok(Invoice {
        id: Uuid::parse_str(&r.0).map_err(|_| BillingError::Invalid)?,
        reseller: Uuid::parse_str(&r.1).map_err(|_| BillingError::Invalid)?,
        start: r.2,
        end: r.3,
        currency: r.4,
        total: u64::try_from(r.5).map_err(|_| BillingError::Invalid)?,
        lines: serde_json::from_str(&r.6)?,
        status: r.7,
        grace_until: r.8,
    })
}
const INVOICE_SELECT: &str =
    "SELECT id,reseller,start,end,currency,total,lines,status,grace_until FROM billing_invoices";

impl ControlStore {
    pub fn put_billing_plan(
        &mut self,
        tenant: Uuid,
        plan: &BillingPlan,
        actor: &str,
        now: i64,
    ) -> Result<(), BillingError> {
        valid_id(tenant)?;
        valid_id(plan.id)?;
        if plan.name.trim().is_empty()
            || plan.name.len() > 100
            || !matches!(plan.currency.as_str(), "USD" | "EUR" | "GBP")
            || !(0..=2_592_000).contains(&plan.grace_seconds)
            || plan.rates.is_empty()
            || plan.rates.values().any(|v| *v > i64::MAX as u64)
        {
            return Err(BillingError::Invalid);
        }
        let rates = serde_json::to_string(&plan.rates)?;
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let used: i64 = tx.query_row(
            "SELECT COUNT(*) FROM billing_subscriptions WHERE tenant=?1 AND plan=?2",
            params![tenant.to_string(), plan.id.to_string()],
            |r| r.get(0),
        )?;
        if used > 0 {
            let existing:(String,String,i64,String)=tx.query_row(
                "SELECT name,currency,grace_seconds,rates FROM billing_plans WHERE tenant=?1 AND id=?2",
                params![tenant.to_string(),plan.id.to_string()], |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)))?;
            if existing
                != (
                    plan.name.clone(),
                    plan.currency.clone(),
                    plan.grace_seconds,
                    rates.clone(),
                )
            {
                return Err(BillingError::Conflict);
            }
        }
        tx.execute(
            "INSERT INTO billing_plans VALUES (?1,?2,?3,?4,?5,?6)
            ON CONFLICT(tenant,id) DO UPDATE SET name=excluded.name,currency=excluded.currency,
            grace_seconds=excluded.grace_seconds,rates=excluded.rates",
            params![
                tenant.to_string(),
                plan.id.to_string(),
                plan.name,
                plan.currency,
                plan.grace_seconds,
                rates
            ],
        )?;
        audit(
            &tx,
            tenant,
            None,
            "plan.updated",
            &plan.id.to_string(),
            actor,
            now,
        )?;
        tx.commit()?;
        Ok(())
    }
    pub fn subscribe_billing(
        &mut self,
        tenant: Uuid,
        reseller: Uuid,
        plan: Uuid,
        actor: &str,
        now: i64,
    ) -> Result<(), BillingError> {
        valid_id(tenant)?;
        valid_id(reseller)?;
        valid_id(plan)?;
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        reseller_exists(&tx, tenant, reseller)?;
        let exists: i64 = tx.query_row(
            "SELECT COUNT(*) FROM billing_plans WHERE tenant=?1 AND id=?2",
            params![tenant.to_string(), plan.to_string()],
            |r| r.get(0),
        )?;
        if exists != 1 {
            return Err(BillingError::NotFound);
        }
        let prior: Option<String> = tx
            .query_row(
                "SELECT plan FROM billing_subscriptions WHERE tenant=?1 AND reseller=?2",
                params![tenant.to_string(), reseller.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(prior) = prior {
            if prior == plan.to_string() {
                return Ok(());
            }
            return Err(BillingError::Conflict);
        }
        tx.execute("INSERT INTO billing_subscriptions (tenant,reseller,plan,status) VALUES (?1,?2,?3,'active')",
            params![tenant.to_string(),reseller.to_string(),plan.to_string()])?;
        audit(
            &tx,
            tenant,
            Some(reseller),
            "subscription.created",
            &plan.to_string(),
            actor,
            now,
        )?;
        tx.commit()?;
        Ok(())
    }
    pub fn record_billing_usage(
        &mut self,
        tenant: Uuid,
        reseller: Uuid,
        event: &UsageEvent,
        actor: &str,
        now: i64,
    ) -> Result<bool, BillingError> {
        valid_id(tenant)?;
        valid_id(reseller)?;
        if !valid_key(&event.source_key)
            || event.quantity > i64::MAX as u64
            || event.occurred < 0
            || event.occurred > now
        {
            return Err(BillingError::Invalid);
        }
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let subscribed: i64 = tx.query_row(
            "SELECT COUNT(*) FROM billing_subscriptions WHERE tenant=?1 AND reseller=?2",
            params![tenant.to_string(), reseller.to_string()],
            |r| r.get(0),
        )?;
        if subscribed != 1 {
            return Err(BillingError::NotFound);
        }
        let prior:Option<(String,i64,i64)>=tx.query_row("SELECT meter,quantity,occurred FROM billing_usage WHERE tenant=?1 AND reseller=?2 AND source_key=?3",
            params![tenant.to_string(),reseller.to_string(),event.source_key],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?;
        if let Some((meter, quantity, occurred)) = prior {
            return if meter == event.meter.key()
                && quantity == event.quantity as i64
                && occurred == event.occurred
            {
                Ok(false)
            } else {
                Err(BillingError::Conflict)
            };
        }
        let closed:i64=tx.query_row("SELECT COUNT(*) FROM billing_invoices WHERE tenant=?1 AND reseller=?2 AND start<=?3 AND end>?3",
            params![tenant.to_string(),reseller.to_string(),event.occurred],|r|r.get(0))?;
        if closed != 0 {
            return Err(BillingError::Conflict);
        }
        tx.execute(
            "INSERT INTO billing_usage VALUES (?1,?2,?3,?4,?5,?6)",
            params![
                tenant.to_string(),
                reseller.to_string(),
                event.source_key,
                event.meter.key(),
                event.quantity as i64,
                event.occurred
            ],
        )?;
        audit(
            &tx,
            tenant,
            Some(reseller),
            "usage.recorded",
            &event.source_key,
            actor,
            now,
        )?;
        tx.commit()?;
        Ok(true)
    }
    /// Sample the reseller's persisted quota usage once per UTC day. These
    /// quantities are unit-days. Bandwidth is a cumulative counter and is not
    /// sampled here. Record measured deltas separately.
    pub fn sample_billing_usage(
        &mut self,
        tenant: Uuid,
        reseller: Uuid,
        now: i64,
        actor: &str,
    ) -> Result<(), BillingError> {
        if now < 0 {
            return Err(BillingError::Invalid);
        }
        let (sites,dbs,disk):(u64,u64,u64)=self.conn.query_row(
            "SELECT used_sites,used_databases,used_disk_gb FROM resellers WHERE tenant_id=?1 AND id=?2",
            params![tenant.to_string(),reseller.to_string()],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))
            .optional()?.ok_or(BillingError::NotFound)?;
        let rates: String = self
            .conn
            .query_row(
                "SELECT p.rates FROM billing_subscriptions s JOIN billing_plans p
             ON p.tenant=s.tenant AND p.id=s.plan WHERE s.tenant=?1 AND s.reseller=?2",
                params![tenant.to_string(), reseller.to_string()],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(BillingError::NotFound)?;
        let rates: BTreeMap<Meter, u64> = serde_json::from_str(&rates)?;
        let day = now / 86400;
        for (meter, quantity) in [
            (Meter::Sites, sites),
            (Meter::Databases, dbs),
            (Meter::DiskGb, disk),
        ] {
            if !rates.contains_key(&meter) {
                continue;
            }
            let key = format!("daily:{day}:{}", meter.key());
            let exists:i64=self.conn.query_row("SELECT COUNT(*) FROM billing_usage WHERE tenant=?1 AND reseller=?2 AND source_key=?3",
                params![tenant.to_string(),reseller.to_string(),key],|r|r.get(0))?;
            if exists == 0 {
                self.record_billing_usage(
                    tenant,
                    reseller,
                    &UsageEvent {
                        source_key: key,
                        meter,
                        quantity,
                        occurred: day * 86400,
                    },
                    actor,
                    now,
                )?;
            }
        }
        Ok(())
    }
    pub fn generate_billing_invoice(
        &mut self,
        tenant: Uuid,
        reseller: Uuid,
        start: i64,
        end: i64,
        actor: &str,
        now: i64,
    ) -> Result<Invoice, BillingError> {
        valid_id(tenant)?;
        valid_id(reseller)?;
        if start < 0 || end <= start || end > now || end - start > 31_622_400 {
            return Err(BillingError::Invalid);
        }
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing = tx
            .query_row(
                &format!(
                    "{INVOICE_SELECT} WHERE tenant=?1 AND reseller=?2 AND start=?3 AND end=?4"
                ),
                params![tenant.to_string(), reseller.to_string(), start, end],
                invoice_row,
            )
            .optional()?;
        if let Some(row) = existing {
            return decode_invoice(row);
        }
        let overlap:i64=tx.query_row("SELECT COUNT(*) FROM billing_invoices WHERE tenant=?1 AND reseller=?2 AND start<?4 AND end>?3",
            params![tenant.to_string(),reseller.to_string(),start,end],|r|r.get(0))?;
        if overlap != 0 {
            return Err(BillingError::Conflict);
        }
        let (currency,grace,rates):(String,i64,String)=tx.query_row(
            "SELECT p.currency,p.grace_seconds,p.rates FROM billing_subscriptions s JOIN billing_plans p
             ON p.tenant=s.tenant AND p.id=s.plan WHERE s.tenant=?1 AND s.reseller=?2",
            params![tenant.to_string(),reseller.to_string()],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))
            .optional()?.ok_or(BillingError::NotFound)?;
        let rates: BTreeMap<Meter, u64> = serde_json::from_str(&rates)?;
        let mut lines = Vec::new();
        let mut total = 0u64;
        {
            let mut stmt=tx.prepare("SELECT meter,SUM(quantity) FROM billing_usage WHERE tenant=?1 AND reseller=?2 AND occurred>=?3 AND occurred<?4 GROUP BY meter ORDER BY meter")?;
            let rows = stmt.query_map(
                params![tenant.to_string(), reseller.to_string(), start, end],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
            )?;
            for row in rows {
                let (name, qty) = row?;
                let meter = Meter::parse(&name).ok_or(BillingError::Invalid)?;
                let quantity = u64::try_from(qty).map_err(|_| BillingError::Invalid)?;
                let unit_price = *rates.get(&meter).ok_or(BillingError::Conflict)?;
                let amount = quantity
                    .checked_mul(unit_price)
                    .ok_or(BillingError::Invalid)?;
                total = total
                    .checked_add(amount)
                    .filter(|v| *v <= i64::MAX as u64)
                    .ok_or(BillingError::Invalid)?;
                lines.push(InvoiceLine {
                    meter,
                    quantity,
                    unit_price,
                    amount,
                });
            }
        }
        let id = Uuid::new_v4();
        let encoded = serde_json::to_string(&lines)?;
        tx.execute(
            "INSERT INTO billing_invoices VALUES (?1,?2,?3,?4,?5,?6,?7,?8,'open',?9,NULL)",
            params![
                id.to_string(),
                tenant.to_string(),
                reseller.to_string(),
                start,
                end,
                currency,
                total as i64,
                encoded,
                grace
            ],
        )?;
        audit(
            &tx,
            tenant,
            Some(reseller),
            "invoice.created",
            &id.to_string(),
            actor,
            now,
        )?;
        tx.commit()?;
        Ok(Invoice {
            id,
            reseller,
            start,
            end,
            currency,
            total,
            lines,
            status: "open".into(),
            grace_until: None,
        })
    }
    pub fn billing_invoice(&self, tenant: Uuid, id: Uuid) -> Result<Invoice, BillingError> {
        let row = self
            .conn
            .query_row(
                &format!("{INVOICE_SELECT} WHERE tenant=?1 AND id=?2"),
                params![tenant.to_string(), id.to_string()],
                invoice_row,
            )
            .optional()?
            .ok_or(BillingError::NotFound)?;
        decode_invoice(row)
    }
    pub fn billing_subscription(
        &self,
        tenant: Uuid,
        reseller: Uuid,
    ) -> Result<Subscription, BillingError> {
        let (plan, status): (String, String) = self
            .conn
            .query_row(
                "SELECT plan,status FROM billing_subscriptions WHERE tenant=?1 AND reseller=?2",
                params![tenant.to_string(), reseller.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or(BillingError::NotFound)?;
        Ok(Subscription {
            reseller,
            plan: Uuid::parse_str(&plan).map_err(|_| BillingError::Invalid)?,
            status,
        })
    }
    /// Accept an already authenticated provider event. Event IDs are globally
    /// unique and the digest fences conflicting replays.
    #[expect(
        clippy::too_many_arguments,
        reason = "Preserve the authenticated payment event storage contract"
    )]
    pub fn apply_billing_payment(
        &mut self,
        event_id: &str,
        digest: &str,
        invoice_id: Uuid,
        amount: u64,
        currency: &str,
        paid: bool,
        now: i64,
    ) -> Result<bool, BillingError> {
        if !valid_key(event_id)
            || digest.len() != 64
            || !digest.bytes().all(|b| b.is_ascii_hexdigit())
            || now < 0
        {
            return Err(BillingError::Invalid);
        }
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let prior: Option<(String, String)> = tx
            .query_row(
                "SELECT digest,invoice FROM billing_webhooks WHERE id=?1",
                [event_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((old, id)) = prior {
            return if old == digest && id == invoice_id.to_string() {
                Ok(false)
            } else {
                Err(BillingError::Conflict)
            };
        }
        let (tenant,reseller,total,code,status,grace):(String,String,i64,String,String,i64)=tx.query_row(
            "SELECT tenant,reseller,total,currency,status,grace_seconds FROM billing_invoices WHERE id=?1",
            [invoice_id.to_string()],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?)))
            .optional()?.ok_or(BillingError::NotFound)?;
        if total < 0 || total as u64 != amount || code != currency {
            return Err(BillingError::Conflict);
        }
        let tenant = Uuid::parse_str(&tenant).map_err(|_| BillingError::Invalid)?;
        let reseller = Uuid::parse_str(&reseller).map_err(|_| BillingError::Invalid)?;
        if paid {
            tx.execute(
                "UPDATE billing_invoices SET status='paid',grace_until=NULL WHERE id=?1",
                [invoice_id.to_string()],
            )?;
        } else if status == "open" {
            let until = now.checked_add(grace).ok_or(BillingError::Invalid)?;
            tx.execute(
                "UPDATE billing_invoices SET status='failed',grace_until=?2 WHERE id=?1",
                params![invoice_id.to_string(), until],
            )?;
        }
        tx.execute(
            "INSERT INTO billing_webhooks VALUES (?1,?2,?3)",
            params![event_id, digest, invoice_id.to_string()],
        )?;
        reconcile(&tx, tenant, reseller, now)?;
        audit(
            &tx,
            tenant,
            Some(reseller),
            if !paid && status == "paid" {
                "payment.ignored"
            } else if paid {
                "payment.paid"
            } else {
                "payment.failed"
            },
            &invoice_id.to_string(),
            "payment-provider",
            now,
        )?;
        tx.commit()?;
        Ok(paid || status != "paid")
    }
    /// Run periodically from a trusted scheduler, and after payment events.
    pub fn reconcile_billing(
        &mut self,
        tenant: Uuid,
        reseller: Uuid,
        now: i64,
    ) -> Result<String, BillingError> {
        if now < 0 {
            return Err(BillingError::Invalid);
        }
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let status = reconcile(&tx, tenant, reseller, now)?;
        audit(
            &tx,
            tenant,
            Some(reseller),
            "subscription.reconciled",
            &reseller.to_string(),
            "billing-scheduler",
            now,
        )?;
        tx.commit()?;
        Ok(status)
    }
    /// Page through subscriptions for the bounded daily sampler.
    pub fn billing_sample_targets(&self, after: &str) -> Result<Vec<(Uuid, Uuid)>, BillingError> {
        let mut stmt = self.conn.prepare(
            "SELECT tenant,reseller FROM billing_subscriptions
            WHERE tenant || ':' || reseller > ?1 ORDER BY tenant,reseller LIMIT 100",
        )?;
        let rows = stmt.query_map([after], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        let mut result = Vec::new();
        for row in rows {
            let (tenant, reseller) = row?;
            result.push((
                Uuid::parse_str(&tenant).map_err(|_| BillingError::Invalid)?,
                Uuid::parse_str(&reseller).map_err(|_| BillingError::Invalid)?,
            ));
        }
        Ok(result)
    }
    pub fn reconcile_due_billing(&mut self, now: i64) -> Result<usize, BillingError> {
        if now < 0 {
            return Err(BillingError::Invalid);
        }
        let due: Vec<(String, String)> = {
            let mut stmt = self.conn.prepare(
                "SELECT DISTINCT i.tenant,i.reseller FROM billing_invoices i
                JOIN billing_subscriptions s ON s.tenant=i.tenant AND s.reseller=i.reseller
                WHERE i.status='failed' AND i.grace_until<=?1 AND s.status='grace'
                ORDER BY i.tenant,i.reseller LIMIT 1000",
            )?;
            let rows = stmt.query_map([now], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        let mut count = 0;
        for (tenant, reseller) in due {
            let tenant = Uuid::parse_str(&tenant).map_err(|_| BillingError::Invalid)?;
            let reseller = Uuid::parse_str(&reseller).map_err(|_| BillingError::Invalid)?;
            self.reconcile_billing(tenant, reseller, now)?;
            count += 1;
        }
        Ok(count)
    }
    pub fn billing_audit_entries(
        &self,
        tenant: Uuid,
        reseller: Uuid,
    ) -> Result<Vec<serde_json::Value>, BillingError> {
        let mut stmt=self.conn.prepare("SELECT action,resource,actor,occurred FROM billing_audit WHERE tenant=?1 AND reseller=?2 ORDER BY occurred,id LIMIT 1000")?;
        let rows = stmt.query_map(params![tenant.to_string(), reseller.to_string()], |r| {
            Ok(
                serde_json::json!({"action":r.get::<_,String>(0)?,"resource":r.get::<_,String>(1)?,
                "actor":r.get::<_,String>(2)?,"occurred":r.get::<_,i64>(3)?}),
            )
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }
}

fn reconcile(
    tx: &Transaction<'_>,
    tenant: Uuid,
    reseller: Uuid,
    now: i64,
) -> Result<String, BillingError> {
    let (previous,owns):(String,bool)=tx.query_row(
        "SELECT status,owns_suspension FROM billing_subscriptions WHERE tenant=?1 AND reseller=?2",
        params![tenant.to_string(),reseller.to_string()],|r|Ok((r.get(0)?,r.get(1)?)))
        .optional()?.ok_or(BillingError::NotFound)?;
    let (failed, overdue): (i64, i64) = tx.query_row(
        "SELECT COUNT(*),COALESCE(SUM(CASE WHEN grace_until<=?3 THEN 1 ELSE 0 END),0)
         FROM billing_invoices WHERE tenant=?1 AND reseller=?2 AND status='failed'",
        params![tenant.to_string(), reseller.to_string(), now],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let status = if overdue > 0 {
        "suspended"
    } else if failed > 0 {
        "grace"
    } else {
        "active"
    };
    tx.execute(
        "UPDATE billing_subscriptions SET status=?3 WHERE tenant=?1 AND reseller=?2",
        params![tenant.to_string(), reseller.to_string(), status],
    )?;
    let mut owns = owns;
    if status == "suspended" && previous != "suspended" {
        owns=tx.execute("UPDATE resellers SET status='suspended' WHERE tenant_id=?1 AND id=?2 AND status='active'",
            params![tenant.to_string(),reseller.to_string()])?==1;
    } else if status != "suspended" && owns {
        tx.execute("UPDATE resellers SET status='active' WHERE tenant_id=?1 AND id=?2 AND status='suspended'",
            params![tenant.to_string(),reseller.to_string()])?;
        owns = false;
    }
    tx.execute("UPDATE billing_subscriptions SET status=?3,owns_suspension=?4 WHERE tenant=?1 AND reseller=?2",
        params![tenant.to_string(),reseller.to_string(),status,owns])?;
    if previous != status {
        audit(
            tx,
            tenant,
            Some(reseller),
            match status {
                "suspended" => "subscription.suspended",
                "grace" => "subscription.grace",
                _ => "subscription.reactivated",
            },
            &reseller.to_string(),
            "billing-scheduler",
            now,
        )?;
    }
    Ok(status.into())
}

/// CSV contains only validated identifiers, currency and numeric values.
pub fn invoice_csv(invoice: &Invoice) -> String {
    let mut out = String::from("invoice,currency,meter,quantity,unit_price_minor,amount_minor\n");
    for line in &invoice.lines {
        out.push_str(&format!(
            "{},{},{},{},{},{}\n",
            invoice.id,
            invoice.currency,
            line.meter.key(),
            line.quantity,
            line.unit_price,
            line.amount
        ));
    }
    out
}

/// Minimal standards-compliant single-page PDF with an ASCII invoice summary.
pub fn invoice_pdf(invoice: &Invoice) -> Vec<u8> {
    let mut lines = vec![
        format!("Invoice {}", invoice.id),
        format!("Reseller {}", invoice.reseller),
        format!("Period {} - {}", invoice.start, invoice.end),
        format!("Currency {}", invoice.currency),
    ];
    for l in &invoice.lines {
        lines.push(format!(
            "{}: {} x {} = {} minor units",
            l.meter.key(),
            l.quantity,
            l.unit_price,
            l.amount
        ));
    }
    lines.push(format!("Total: {} minor units", invoice.total));
    // All values originate from UUIDs, fixed meter names and validated currency.
    let mut stream = String::from("BT /F1 11 Tf 50 780 Td 16 TL\n");
    for (i, line) in lines.iter().enumerate() {
        let escaped = line
            .replace('\\', "\\\\")
            .replace('(', "\\(")
            .replace(')', "\\)");
        if i > 0 {
            stream.push_str("T* ");
        }
        stream.push_str(&format!("({escaped}) Tj\n"));
    }
    stream.push_str("ET\n");
    let objects=[
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>".to_string(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
        format!("<< /Length {} >>\nstream\n{}endstream",stream.len(),stream),
    ];
    let mut pdf = b"%PDF-1.4\n".to_vec();
    let mut offsets = vec![0usize];
    for (i, obj) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.extend_from_slice(format!("{} 0 obj\n{}\nendobj\n", i + 1, obj).as_bytes());
    }
    let xref = pdf.len();
    pdf.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len()).as_bytes());
    for off in offsets.iter().skip(1) {
        pdf.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            offsets.len()
        )
        .as_bytes(),
    );
    pdf
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ControlStore, NewResellerSpec};
    #[test]
    fn invoice_grace_suspend_and_recover_with_idempotent_events() {
        let mut store = ControlStore::new_in_memory().unwrap();
        let tenant = Uuid::new_v4();
        let reseller = store
            .create_reseller(
                tenant,
                &NewResellerSpec {
                    parent_reseller_id: None,
                    name: "Example".into(),
                    contact_email: "example@example.test".into(),
                    max_sites: 10,
                    max_databases: 10,
                    disk_gb: 10,
                    bandwidth_gb: 10,
                },
                "now",
            )
            .unwrap()
            .id;
        let plan = BillingPlan {
            id: Uuid::new_v4(),
            name: "Basic".into(),
            currency: "EUR".into(),
            grace_seconds: 20,
            rates: [(Meter::Sites, 125)].into_iter().collect(),
        };
        store.put_billing_plan(tenant, &plan, "admin", 100).unwrap();
        store
            .subscribe_billing(tenant, reseller, plan.id, "admin", 100)
            .unwrap();
        let usage = UsageEvent {
            source_key: "sample:1".into(),
            meter: Meter::Sites,
            quantity: 3,
            occurred: 10,
        };
        assert!(store
            .record_billing_usage(tenant, reseller, &usage, "meter", 100)
            .unwrap());
        assert!(!store
            .record_billing_usage(tenant, reseller, &usage, "meter", 100)
            .unwrap());
        let invoice = store
            .generate_billing_invoice(tenant, reseller, 0, 50, "admin", 100)
            .unwrap();
        assert_eq!(invoice.total, 375);
        assert_eq!(
            store
                .generate_billing_invoice(tenant, reseller, 0, 50, "admin", 100)
                .unwrap()
                .id,
            invoice.id
        );
        assert!(store.billing_invoice(Uuid::new_v4(), invoice.id).is_err());
        assert!(invoice_pdf(&invoice).starts_with(b"%PDF-1.4"));
        assert!(invoice_csv(&invoice).contains("sites,3,125,375"));
        let digest = "a".repeat(64);
        assert!(store
            .apply_billing_payment("evt_failed", &digest, invoice.id, 375, "EUR", false, 100)
            .unwrap());
        assert!(!store
            .apply_billing_payment("evt_failed", &digest, invoice.id, 375, "EUR", false, 101)
            .unwrap());
        assert_eq!(
            store.billing_subscription(tenant, reseller).unwrap().status,
            "grace"
        );
        assert_eq!(store.reconcile_due_billing(120).unwrap(), 1);
        assert_eq!(
            store
                .get_reseller(tenant, reseller)
                .unwrap()
                .unwrap()
                .status,
            "suspended"
        );
        assert!(store
            .apply_billing_payment("evt_paid", &digest, invoice.id, 375, "EUR", true, 130)
            .unwrap());
        assert_eq!(
            store.billing_subscription(tenant, reseller).unwrap().status,
            "active"
        );
        assert_eq!(
            store
                .get_reseller(tenant, reseller)
                .unwrap()
                .unwrap()
                .status,
            "active"
        );
        assert!(store
            .record_billing_usage(
                tenant,
                reseller,
                &UsageEvent {
                    source_key: "late".into(),
                    ..usage
                },
                "meter",
                140
            )
            .is_err());
    }
}

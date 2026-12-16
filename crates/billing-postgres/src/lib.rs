#![forbid(unsafe_code)]
//! PostgreSQL billing ledger. The caller supplies an authenticated, TLS-verified
//! connection and explicitly provisions reseller scope and usage.
use fusionpanel_control_store::billing::{
    BillingPlan, Invoice, InvoiceLine, Meter, Subscription, UsageEvent,
};
use postgres::{Client, Transaction};
use std::collections::BTreeMap;
use uuid::Uuid;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid billing input")]
    Invalid,
    #[error("billing resource not found")]
    NotFound,
    #[error("billing conflict")]
    Conflict,
    #[error("billing PostgreSQL operation failed")]
    Database(#[from] postgres::Error),
    #[error("billing data could not be decoded")]
    Data(#[from] serde_json::Error),
}

pub struct BillingPostgres {
    client: Client,
}

fn id(value: Uuid) -> Result<(), Error> {
    if value.is_nil() {
        Err(Error::Invalid)
    } else {
        Ok(())
    }
}

fn key(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 200
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:-/".contains(&b))
}

fn meter_key(meter: Meter) -> &'static str {
    match meter {
        Meter::Sites => "sites",
        Meter::Databases => "databases",
        Meter::DiskGb => "disk_gb",
        Meter::BandwidthGb => "bandwidth_gb",
        Meter::GpuHours => "gpu_hours",
        Meter::CareUnits => "care_units",
    }
}

fn meter_from_key(value: &str) -> Result<Meter, Error> {
    match value {
        "sites" => Ok(Meter::Sites),
        "databases" => Ok(Meter::Databases),
        "disk_gb" => Ok(Meter::DiskGb),
        "bandwidth_gb" => Ok(Meter::BandwidthGb),
        "gpu_hours" => Ok(Meter::GpuHours),
        "care_units" => Ok(Meter::CareUnits),
        _ => Err(Error::Invalid),
    }
}

// Serialize all writes for a tenant, including creation of previously absent
// rows. Hash collisions only cause additional serialization.
fn lock_tenant(tx: &mut Transaction<'_>, tenant: Uuid) -> Result<(), Error> {
    id(tenant)?;
    tx.query_one(
        "SELECT pg_advisory_xact_lock(476182, hashtext($1::text))",
        &[&tenant.to_string()],
    )?;
    Ok(())
}

fn audit(
    tx: &mut Transaction<'_>,
    tenant: Uuid,
    reseller: Option<Uuid>,
    action: &str,
    resource: &str,
    actor: &str,
    now: i64,
) -> Result<(), Error> {
    tx.execute(
        "INSERT INTO fp_billing_v1.audit (id,tenant,reseller,action,resource,actor,occurred)
         VALUES ($1,$2,$3,$4,$5,$6,$7)",
        &[
            &Uuid::new_v4(),
            &tenant,
            &reseller,
            &action,
            &resource,
            &actor,
            &now,
        ],
    )?;
    Ok(())
}

impl BillingPostgres {
    /// The caller owns TLS configuration, connection lifecycle and authorization.
    pub fn from_client(client: Client) -> Self {
        Self { client }
    }

    /// Explicit, transactional initial schema installation. No migrations run
    /// implicitly on connection. Execute using a migration role.
    pub fn initialize_schema(&mut self) -> Result<(), Error> {
        let mut tx = self.client.transaction()?;
        tx.query_one("SELECT pg_advisory_xact_lock(476182, 0)", &[])?;
        tx.batch_execute(include_str!("schema.sql"))?;
        tx.commit()?;
        Ok(())
    }

    /// Establish the tenant/reseller scope before subscribing. Existing status
    /// is never overwritten by a repeated registration.
    pub fn register_reseller(
        &mut self,
        tenant: Uuid,
        reseller: Uuid,
        sites: i64,
        databases: i64,
        disk_gb: i64,
    ) -> Result<(), Error> {
        id(reseller)?;
        if sites < 0 || databases < 0 || disk_gb < 0 {
            return Err(Error::Invalid);
        }
        let mut tx = self.client.transaction()?;
        lock_tenant(&mut tx, tenant)?;
        let inserted = tx.execute(
            "INSERT INTO fp_billing_v1.resellers (tenant,id,status,sites,databases,disk_gb)
             VALUES ($1,$2,'active',$3,$4,$5) ON CONFLICT DO NOTHING",
            &[&tenant, &reseller, &sites, &databases, &disk_gb],
        )?;
        if inserted == 0 {
            return Err(Error::Conflict);
        }
        tx.commit()?;
        Ok(())
    }

    /// Update the trusted usage projection without changing billing status.
    pub fn update_reseller_usage(
        &mut self,
        tenant: Uuid,
        reseller: Uuid,
        sites: i64,
        databases: i64,
        disk_gb: i64,
    ) -> Result<(), Error> {
        id(reseller)?;
        if sites < 0 || databases < 0 || disk_gb < 0 {
            return Err(Error::Invalid);
        }
        let mut tx = self.client.transaction()?;
        lock_tenant(&mut tx, tenant)?;
        if tx.execute(
            "UPDATE fp_billing_v1.resellers SET sites=$3,databases=$4,disk_gb=$5
             WHERE tenant=$1 AND id=$2",
            &[&tenant, &reseller, &sites, &databases, &disk_gb],
        )? != 1
        {
            return Err(Error::NotFound);
        }
        tx.commit()?;
        Ok(())
    }

    pub fn put_billing_plan(
        &mut self,
        tenant: Uuid,
        plan: &BillingPlan,
        actor: &str,
        now: i64,
    ) -> Result<(), Error> {
        id(plan.id)?;
        if plan.name.trim().is_empty()
            || plan.name.len() > 100
            || !matches!(plan.currency.as_str(), "USD" | "EUR" | "GBP")
            || !(0..=2_592_000).contains(&plan.grace_seconds)
            || plan.rates.is_empty()
            || plan.rates.values().any(|v| *v > i64::MAX as u64)
        {
            return Err(Error::Invalid);
        }
        let rates = serde_json::to_value(&plan.rates)?;
        let mut tx = self.client.transaction()?;
        lock_tenant(&mut tx, tenant)?;
        let used: bool = tx.query_one(
            "SELECT EXISTS(SELECT 1 FROM fp_billing_v1.subscriptions WHERE tenant=$1 AND plan=$2)",
            &[&tenant, &plan.id],
        )?.get(0);
        if used {
            let row = tx.query_one(
                "SELECT name,currency,grace_seconds,rates FROM fp_billing_v1.plans
                 WHERE tenant=$1 AND id=$2",
                &[&tenant, &plan.id],
            )?;
            if row.get::<_, String>(0) != plan.name
                || row.get::<_, String>(1) != plan.currency
                || row.get::<_, i64>(2) != plan.grace_seconds
                || row.get::<_, serde_json::Value>(3) != rates
            {
                return Err(Error::Conflict);
            }
        }
        tx.execute(
            "INSERT INTO fp_billing_v1.plans (tenant,id,name,currency,grace_seconds,rates)
             VALUES ($1,$2,$3,$4,$5,$6) ON CONFLICT (tenant,id) DO UPDATE SET
             name=EXCLUDED.name,currency=EXCLUDED.currency,grace_seconds=EXCLUDED.grace_seconds,
             rates=EXCLUDED.rates",
            &[
                &tenant,
                &plan.id,
                &plan.name,
                &plan.currency,
                &plan.grace_seconds,
                &rates,
            ],
        )?;
        audit(
            &mut tx,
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
    ) -> Result<(), Error> {
        id(reseller)?;
        id(plan)?;
        let mut tx = self.client.transaction()?;
        lock_tenant(&mut tx, tenant)?;
        let exists: bool = tx
            .query_one(
                "SELECT EXISTS(SELECT 1 FROM fp_billing_v1.resellers WHERE tenant=$1 AND id=$2)
             AND EXISTS(SELECT 1 FROM fp_billing_v1.plans WHERE tenant=$1 AND id=$3)",
                &[&tenant, &reseller, &plan],
            )?
            .get(0);
        if !exists {
            return Err(Error::NotFound);
        }
        if let Some(row) = tx.query_opt(
            "SELECT plan FROM fp_billing_v1.subscriptions WHERE tenant=$1 AND reseller=$2",
            &[&tenant, &reseller],
        )? {
            return if row.get::<_, Uuid>(0) == plan {
                Ok(())
            } else {
                Err(Error::Conflict)
            };
        }
        tx.execute(
            "INSERT INTO fp_billing_v1.subscriptions (tenant,reseller,plan,status)
             VALUES ($1,$2,$3,'active')",
            &[&tenant, &reseller, &plan],
        )?;
        audit(
            &mut tx,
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
    ) -> Result<bool, Error> {
        id(reseller)?;
        if !key(&event.source_key)
            || event.quantity > i64::MAX as u64
            || event.occurred < 0
            || event.occurred > now
        {
            return Err(Error::Invalid);
        }
        let mut tx = self.client.transaction()?;
        lock_tenant(&mut tx, tenant)?;
        let result = record_usage(&mut tx, tenant, reseller, event, actor, now)?;
        tx.commit()?;
        Ok(result)
    }

    /// Sample trusted quota counters once per UTC day. Other meters are
    /// recorded as measured deltas by their producers.
    pub fn sample_billing_usage(
        &mut self,
        tenant: Uuid,
        reseller: Uuid,
        now: i64,
        actor: &str,
    ) -> Result<(), Error> {
        id(reseller)?;
        if now < 0 {
            return Err(Error::Invalid);
        }
        let mut tx = self.client.transaction()?;
        lock_tenant(&mut tx, tenant)?;
        let row = tx
            .query_opt(
                "SELECT r.sites,r.databases,r.disk_gb,p.rates
             FROM fp_billing_v1.resellers r
             JOIN fp_billing_v1.subscriptions s ON s.tenant=r.tenant AND s.reseller=r.id
             JOIN fp_billing_v1.plans p ON p.tenant=s.tenant AND p.id=s.plan
             WHERE r.tenant=$1 AND r.id=$2",
                &[&tenant, &reseller],
            )?
            .ok_or(Error::NotFound)?;
        let rates: BTreeMap<Meter, u64> = serde_json::from_value(row.get(3))?;
        let day = now / 86400;
        for (meter, quantity) in [
            (Meter::Sites, row.get::<_, i64>(0)),
            (Meter::Databases, row.get::<_, i64>(1)),
            (Meter::DiskGb, row.get::<_, i64>(2)),
        ] {
            if !rates.contains_key(&meter) {
                continue;
            }
            let source_key = format!("daily:{day}:{}", meter_key(meter));
            let exists: bool = tx
                .query_one(
                    "SELECT EXISTS(SELECT 1 FROM fp_billing_v1.usage
                 WHERE tenant=$1 AND reseller=$2 AND source_key=$3)",
                    &[&tenant, &reseller, &source_key],
                )?
                .get(0);
            if !exists {
                let quantity = u64::try_from(quantity).map_err(|_| Error::Invalid)?;
                record_usage(
                    &mut tx,
                    tenant,
                    reseller,
                    &UsageEvent {
                        source_key,
                        meter,
                        quantity,
                        occurred: day * 86400,
                    },
                    actor,
                    now,
                )?;
            }
        }
        tx.commit()?;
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
    ) -> Result<Invoice, Error> {
        id(reseller)?;
        if start < 0 || end <= start || end > now || end - start > 31_622_400 {
            return Err(Error::Invalid);
        }
        let mut tx = self.client.transaction()?;
        lock_tenant(&mut tx, tenant)?;
        if let Some(row) = tx.query_opt(
            "SELECT id,reseller,start_at,end_at,currency,total,lines,status,grace_until
             FROM fp_billing_v1.invoices
             WHERE tenant=$1 AND reseller=$2 AND start_at=$3 AND end_at=$4",
            &[&tenant, &reseller, &start, &end],
        )? {
            return decode_invoice(&row);
        }
        let overlap: bool = tx
            .query_one(
                "SELECT EXISTS(SELECT 1 FROM fp_billing_v1.invoices
             WHERE tenant=$1 AND reseller=$2 AND start_at<$4 AND end_at>$3)",
                &[&tenant, &reseller, &start, &end],
            )?
            .get(0);
        if overlap {
            return Err(Error::Conflict);
        }
        let plan = tx
            .query_opt(
                "SELECT p.currency,p.grace_seconds,p.rates FROM fp_billing_v1.subscriptions s
             JOIN fp_billing_v1.plans p ON p.tenant=s.tenant AND p.id=s.plan
             WHERE s.tenant=$1 AND s.reseller=$2",
                &[&tenant, &reseller],
            )?
            .ok_or(Error::NotFound)?;
        let currency: String = plan.get(0);
        let grace: i64 = plan.get(1);
        let rates: BTreeMap<Meter, u64> = serde_json::from_value(plan.get(2))?;
        let rows = tx.query(
            "SELECT meter,SUM(quantity)::bigint FROM fp_billing_v1.usage
             WHERE tenant=$1 AND reseller=$2 AND occurred>=$3 AND occurred<$4
             GROUP BY meter ORDER BY meter",
            &[&tenant, &reseller, &start, &end],
        )?;
        let mut lines = Vec::new();
        let mut total = 0u64;
        for row in rows {
            let meter = meter_from_key(row.get::<_, &str>(0))?;
            let quantity = u64::try_from(row.get::<_, i64>(1)).map_err(|_| Error::Invalid)?;
            let unit_price = *rates.get(&meter).ok_or(Error::Conflict)?;
            let amount = quantity.checked_mul(unit_price).ok_or(Error::Invalid)?;
            total = total
                .checked_add(amount)
                .filter(|v| *v <= i64::MAX as u64)
                .ok_or(Error::Invalid)?;
            lines.push(InvoiceLine {
                meter,
                quantity,
                unit_price,
                amount,
            });
        }
        let invoice_id = Uuid::new_v4();
        let encoded = serde_json::to_value(&lines)?;
        tx.execute(
            "INSERT INTO fp_billing_v1.invoices
             (id,tenant,reseller,start_at,end_at,currency,total,lines,status,grace_seconds)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,'open',$9)",
            &[
                &invoice_id,
                &tenant,
                &reseller,
                &start,
                &end,
                &currency,
                &(total as i64),
                &encoded,
                &grace,
            ],
        )?;
        audit(
            &mut tx,
            tenant,
            Some(reseller),
            "invoice.created",
            &invoice_id.to_string(),
            actor,
            now,
        )?;
        tx.commit()?;
        Ok(Invoice {
            id: invoice_id,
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

    pub fn billing_invoice(&mut self, tenant: Uuid, invoice: Uuid) -> Result<Invoice, Error> {
        id(tenant)?;
        id(invoice)?;
        let row = self
            .client
            .query_opt(
                "SELECT id,reseller,start_at,end_at,currency,total,lines,status,grace_until
             FROM fp_billing_v1.invoices WHERE tenant=$1 AND id=$2",
                &[&tenant, &invoice],
            )?
            .ok_or(Error::NotFound)?;
        decode_invoice(&row)
    }

    /// Read the billing-owned reseller projection. This does not enforce
    /// suspension in the control plane until the caller integrates it.
    pub fn reseller_billing_status(
        &mut self,
        tenant: Uuid,
        reseller: Uuid,
    ) -> Result<String, Error> {
        id(tenant)?;
        id(reseller)?;
        self.client
            .query_opt(
                "SELECT status FROM fp_billing_v1.resellers WHERE tenant=$1 AND id=$2",
                &[&tenant, &reseller],
            )?
            .map(|r| r.get(0))
            .ok_or(Error::NotFound)
    }

    pub fn billing_subscription(
        &mut self,
        tenant: Uuid,
        reseller: Uuid,
    ) -> Result<Subscription, Error> {
        id(tenant)?;
        id(reseller)?;
        let row = self.client.query_opt(
            "SELECT plan,status FROM fp_billing_v1.subscriptions WHERE tenant=$1 AND reseller=$2",
            &[&tenant, &reseller],
        )?.ok_or(Error::NotFound)?;
        Ok(Subscription {
            reseller,
            plan: row.get(0),
            status: row.get(1),
        })
    }

    /// The caller must authenticate the provider event before calling.
    #[expect(
        clippy::too_many_arguments,
        reason = "Preserve the payment event contract"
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
    ) -> Result<bool, Error> {
        id(invoice_id)?;
        if !key(event_id)
            || digest.len() != 64
            || !digest.bytes().all(|b| b.is_ascii_hexdigit())
            || now < 0
        {
            return Err(Error::Invalid);
        }
        let mut tx = self.client.transaction()?;
        let scope = tx
            .query_opt(
                "SELECT tenant,reseller FROM fp_billing_v1.invoices WHERE id=$1",
                &[&invoice_id],
            )?
            .ok_or(Error::NotFound)?;
        let tenant: Uuid = scope.get(0);
        let reseller: Uuid = scope.get(1);
        lock_tenant(&mut tx, tenant)?;
        // Insert before changing the invoice to fence concurrent global event IDs.
        let inserted = tx.execute(
            "INSERT INTO fp_billing_v1.webhooks (id,digest,invoice) VALUES ($1,$2,$3)
             ON CONFLICT DO NOTHING",
            &[&event_id, &digest, &invoice_id],
        )?;
        if inserted == 0 {
            let prior = tx.query_one(
                "SELECT digest,invoice FROM fp_billing_v1.webhooks WHERE id=$1",
                &[&event_id],
            )?;
            return if prior.get::<_, String>(0) == digest && prior.get::<_, Uuid>(1) == invoice_id {
                Ok(false)
            } else {
                Err(Error::Conflict)
            };
        }
        let row = tx.query_one(
            "SELECT total,currency,status,grace_seconds FROM fp_billing_v1.invoices WHERE id=$1",
            &[&invoice_id],
        )?;
        let total: i64 = row.get(0);
        let code: String = row.get(1);
        let status: String = row.get(2);
        let grace: i64 = row.get(3);
        if total < 0 || total as u64 != amount || code != currency {
            return Err(Error::Conflict);
        }
        if paid {
            tx.execute(
                "UPDATE fp_billing_v1.invoices SET status='paid',grace_until=NULL WHERE id=$1",
                &[&invoice_id],
            )?;
        } else if status == "open" {
            let until = now.checked_add(grace).ok_or(Error::Invalid)?;
            tx.execute(
                "UPDATE fp_billing_v1.invoices SET status='failed',grace_until=$2 WHERE id=$1",
                &[&invoice_id, &until],
            )?;
        }
        reconcile(&mut tx, tenant, reseller, now)?;
        let action = if !paid && status == "paid" {
            "payment.ignored"
        } else if paid {
            "payment.paid"
        } else {
            "payment.failed"
        };
        audit(
            &mut tx,
            tenant,
            Some(reseller),
            action,
            &invoice_id.to_string(),
            "payment-provider",
            now,
        )?;
        tx.commit()?;
        Ok(paid || status != "paid")
    }

    pub fn reconcile_billing(
        &mut self,
        tenant: Uuid,
        reseller: Uuid,
        now: i64,
    ) -> Result<String, Error> {
        id(reseller)?;
        if now < 0 {
            return Err(Error::Invalid);
        }
        let mut tx = self.client.transaction()?;
        lock_tenant(&mut tx, tenant)?;
        let status = reconcile(&mut tx, tenant, reseller, now)?;
        audit(
            &mut tx,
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

    pub fn billing_sample_targets(&mut self, after: &str) -> Result<Vec<(Uuid, Uuid)>, Error> {
        let rows = self.client.query(
            "SELECT tenant,reseller FROM fp_billing_v1.subscriptions
             WHERE tenant::text || ':' || reseller::text > $1 ORDER BY tenant,reseller LIMIT 100",
            &[&after],
        )?;
        Ok(rows.iter().map(|r| (r.get(0), r.get(1))).collect())
    }

    pub fn reconcile_due_billing(&mut self, now: i64) -> Result<usize, Error> {
        if now < 0 {
            return Err(Error::Invalid);
        }
        let rows = self.client.query(
            "SELECT DISTINCT i.tenant,i.reseller FROM fp_billing_v1.invoices i
             JOIN fp_billing_v1.subscriptions s ON s.tenant=i.tenant AND s.reseller=i.reseller
             WHERE i.status='failed' AND i.grace_until<=$1 AND s.status='grace'
             ORDER BY i.tenant,i.reseller LIMIT 1000",
            &[&now],
        )?;
        for row in &rows {
            self.reconcile_billing(row.get(0), row.get(1), now)?;
        }
        Ok(rows.len())
    }

    pub fn billing_audit_entries(
        &mut self,
        tenant: Uuid,
        reseller: Uuid,
    ) -> Result<Vec<serde_json::Value>, Error> {
        id(tenant)?;
        id(reseller)?;
        let rows = self.client.query(
            "SELECT action,resource,actor,occurred FROM fp_billing_v1.audit
             WHERE tenant=$1 AND reseller=$2 ORDER BY occurred,id LIMIT 1000",
            &[&tenant, &reseller],
        )?;
        Ok(rows.iter().map(|r| serde_json::json!({"action":r.get::<_,String>(0),
            "resource":r.get::<_,String>(1),"actor":r.get::<_,String>(2),"occurred":r.get::<_,i64>(3)})).collect())
    }
}

fn record_usage(
    tx: &mut Transaction<'_>,
    tenant: Uuid,
    reseller: Uuid,
    event: &UsageEvent,
    actor: &str,
    now: i64,
) -> Result<bool, Error> {
    let subscribed: bool = tx.query_one(
        "SELECT EXISTS(SELECT 1 FROM fp_billing_v1.subscriptions WHERE tenant=$1 AND reseller=$2)",
        &[&tenant, &reseller],
    )?.get(0);
    if !subscribed {
        return Err(Error::NotFound);
    }
    if let Some(row) = tx.query_opt(
        "SELECT meter,quantity,occurred FROM fp_billing_v1.usage
         WHERE tenant=$1 AND reseller=$2 AND source_key=$3",
        &[&tenant, &reseller, &event.source_key],
    )? {
        return if row.get::<_, String>(0) == meter_key(event.meter)
            && row.get::<_, i64>(1) == event.quantity as i64
            && row.get::<_, i64>(2) == event.occurred
        {
            Ok(false)
        } else {
            Err(Error::Conflict)
        };
    }
    let closed: bool = tx
        .query_one(
            "SELECT EXISTS(SELECT 1 FROM fp_billing_v1.invoices
         WHERE tenant=$1 AND reseller=$2 AND start_at<=$3 AND end_at>$3)",
            &[&tenant, &reseller, &event.occurred],
        )?
        .get(0);
    if closed {
        return Err(Error::Conflict);
    }
    tx.execute(
        "INSERT INTO fp_billing_v1.usage (tenant,reseller,source_key,meter,quantity,occurred)
         VALUES ($1,$2,$3,$4,$5,$6)",
        &[
            &tenant,
            &reseller,
            &event.source_key,
            &meter_key(event.meter),
            &(event.quantity as i64),
            &event.occurred,
        ],
    )?;
    audit(
        tx,
        tenant,
        Some(reseller),
        "usage.recorded",
        &event.source_key,
        actor,
        now,
    )?;
    Ok(true)
}

fn decode_invoice(row: &postgres::Row) -> Result<Invoice, Error> {
    let total: i64 = row.get(5);
    Ok(Invoice {
        id: row.get(0),
        reseller: row.get(1),
        start: row.get(2),
        end: row.get(3),
        currency: row.get(4),
        total: u64::try_from(total).map_err(|_| Error::Invalid)?,
        lines: serde_json::from_value(row.get(6))?,
        status: row.get(7),
        grace_until: row.get(8),
    })
}

fn reconcile(
    tx: &mut Transaction<'_>,
    tenant: Uuid,
    reseller: Uuid,
    now: i64,
) -> Result<String, Error> {
    let row = tx.query_opt(
        "SELECT status,owns_suspension FROM fp_billing_v1.subscriptions WHERE tenant=$1 AND reseller=$2",
        &[&tenant, &reseller],
    )?.ok_or(Error::NotFound)?;
    let previous: String = row.get(0);
    let mut owns: bool = row.get(1);
    let counts = tx.query_one(
        "SELECT COUNT(*),COUNT(*) FILTER (WHERE grace_until<=$3)
         FROM fp_billing_v1.invoices WHERE tenant=$1 AND reseller=$2 AND status='failed'",
        &[&tenant, &reseller, &now],
    )?;
    let failed: i64 = counts.get(0);
    let overdue: i64 = counts.get(1);
    let status = if overdue > 0 {
        "suspended"
    } else if failed > 0 {
        "grace"
    } else {
        "active"
    };
    // Resolve the subscription first so the reactivation trigger can guard
    // manual changes to the reseller projection.
    tx.execute(
        "UPDATE fp_billing_v1.subscriptions SET status=$3
         WHERE tenant=$1 AND reseller=$2",
        &[&tenant, &reseller, &status],
    )?;
    if status == "suspended" && previous != "suspended" {
        owns = tx.execute(
            "UPDATE fp_billing_v1.resellers SET status='suspended'
             WHERE tenant=$1 AND id=$2 AND status='active'",
            &[&tenant, &reseller],
        )? == 1;
    } else if status != "suspended" && owns {
        tx.execute(
            "UPDATE fp_billing_v1.resellers SET status='active'
             WHERE tenant=$1 AND id=$2 AND status='suspended'",
            &[&tenant, &reseller],
        )?;
        owns = false;
    }
    tx.execute(
        "UPDATE fp_billing_v1.subscriptions SET owns_suspension=$3
         WHERE tenant=$1 AND reseller=$2",
        &[&tenant, &reseller, &owns],
    )?;
    if previous != status {
        let action = match status {
            "suspended" => "subscription.suspended",
            "grace" => "subscription.grace",
            _ => "subscription.reactivated",
        };
        audit(
            tx,
            tenant,
            Some(reseller),
            action,
            &reseller.to_string(),
            "billing-scheduler",
            now,
        )?;
    }
    Ok(status.into())
}

#![forbid(unsafe_code)]
//! Explicit, restartable offline cutover. Stop legacy API/worker processes first.
//! SQLite remains fenced after success. No automatic rollback or dual writes.
use super::{id, key, meter_from_key, Error};
use fusionpanel_control_store::billing::{InvoiceLine, Meter};
use postgres::{Client, Transaction};
use rusqlite::{types::ValueRef, Connection, OpenFlags, TransactionBehavior};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, path::Path, time::Duration};
use uuid::Uuid;

type Rows = Vec<Vec<Value>>;
type Snapshot = BTreeMap<String, Rows>;

// Explicit column lists keep the format independent of SQLite column order.
const TABLES: &[(&str, &str)] = &[
    ("resellers", "SELECT id,tenant_id,parent_reseller_id,name,tier,contact_email,max_sites,max_databases,disk_gb,bandwidth_gb,used_sites,used_databases,used_disk_gb,used_bandwidth_gb,status,created_at,updated_at FROM resellers ORDER BY tenant_id,id"),
    ("plans", "SELECT tenant,id,name,currency,grace_seconds,rates FROM billing_plans ORDER BY tenant,id"),
    ("subscriptions", "SELECT tenant,reseller,plan,status,owns_suspension FROM billing_subscriptions ORDER BY tenant,reseller"),
    ("usage", "SELECT tenant,reseller,source_key,meter,quantity,occurred FROM billing_usage ORDER BY tenant,reseller,source_key"),
    ("invoices", "SELECT id,tenant,reseller,start,end,currency,total,lines,status,grace_seconds,grace_until FROM billing_invoices ORDER BY id"),
    ("webhooks", "SELECT id,digest,invoice FROM billing_webhooks ORDER BY id"),
    ("audit", "SELECT id,tenant,reseller,action,resource,actor,occurred FROM billing_audit ORDER BY id"),
];

fn snapshot(tx: &rusqlite::Transaction<'_>) -> Result<Snapshot, Error> {
    let mut result = BTreeMap::new();
    let mut bytes = 0usize;
    let mut row_count = 0usize;
    for (name, sql) in TABLES {
        let mut stmt = tx.prepare(sql)?;
        let columns = stmt.column_count();
        let mut cursor = stmt.query([])?;
        let mut rows = Vec::new();
        while let Some(row) = cursor.next()? {
            row_count = row_count.checked_add(1).ok_or(Error::Invalid)?;
            if row_count > 100_000 {
                return Err(Error::Invalid);
            }
            let mut values = Vec::with_capacity(columns);
            for column in 0..columns {
                let value = row.get_ref(column)?;
                let size = match value {
                    ValueRef::Text(s) => s.len(),
                    _ => 8,
                };
                bytes = bytes.checked_add(size).ok_or(Error::Invalid)?;
                if size > 1_048_576 || bytes > 64 * 1024 * 1024 {
                    return Err(Error::Invalid);
                }
                values.push(match value {
                    ValueRef::Null => Value::Null,
                    ValueRef::Integer(n) => Value::from(n),
                    ValueRef::Text(s) => {
                        Value::String(std::str::from_utf8(s).map_err(|_| Error::Invalid)?.into())
                    }
                    _ => return Err(Error::Invalid),
                });
            }
            rows.push(values);
        }
        result.insert((*name).to_string(), rows);
    }
    Ok(result)
}

fn digest(snapshot: &Snapshot) -> Result<String, Error> {
    Ok(format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(snapshot)?)
    ))
}

fn text(row: &[Value], n: usize) -> Result<String, Error> {
    row.get(n)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or(Error::Invalid)
}
fn number(row: &[Value], n: usize) -> Result<i64, Error> {
    row.get(n).and_then(Value::as_i64).ok_or(Error::Invalid)
}
fn optional_number(row: &[Value], n: usize) -> Result<Option<i64>, Error> {
    if row.get(n).ok_or(Error::Invalid)?.is_null() {
        Ok(None)
    } else {
        number(row, n).map(Some)
    }
}
fn uuid(row: &[Value], n: usize) -> Result<Uuid, Error> {
    let value = Uuid::parse_str(&text(row, n)?).map_err(|_| Error::Invalid)?;
    id(value)?;
    Ok(value)
}
fn optional_uuid(row: &[Value], n: usize) -> Result<Option<Uuid>, Error> {
    if row.get(n).ok_or(Error::Invalid)?.is_null() {
        Ok(None)
    } else {
        uuid(row, n).map(Some)
    }
}
fn count(row: &[Value], n: usize) -> Result<i64, Error> {
    let value = number(row, n)?;
    if !(0..=u32::MAX as i64).contains(&value) {
        return Err(Error::Invalid);
    }
    Ok(value)
}

fn import(tx: &mut Transaction<'_>, snapshot: &Snapshot) -> Result<(), Error> {
    tx.batch_execute("SET CONSTRAINTS ALL DEFERRED")?;
    for r in &snapshot["resellers"] {
        let (reseller, tenant, parent) = (uuid(r, 0)?, uuid(r, 1)?, optional_uuid(r, 2)?);
        let (name, tier, email) = (text(r, 3)?, count(r, 4)?, text(r, 5)?);
        let (ms, md, disk, bw) = (count(r, 6)?, count(r, 7)?, count(r, 8)?, count(r, 9)?);
        let (us, ud, ug, ub) = (count(r, 10)?, count(r, 11)?, count(r, 12)?, count(r, 13)?);
        let (status, created, updated) = (text(r, 14)?, text(r, 15)?, text(r, 16)?);
        // Preserve all legacy suspensions as administrative suspensions.
        // An operator may reactivate after resolving billing.
        tx.execute(
            "INSERT INTO fp_billing_v1.resellers
             (tenant,id,parent,name,tier,contact_email,max_sites,max_databases,max_disk_gb,max_bandwidth_gb,
              sites,databases,disk_gb,bandwidth_gb,status,created_at,updated_at)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17)",
            &[&tenant,&reseller,&parent,&name,&tier,&email,&ms,&md,&disk,&bw,&us,&ud,&ug,&ub,&status,&created,&updated],
        )?;
    }
    for r in &snapshot["plans"] {
        let (tenant, plan, name, currency, grace) = (
            uuid(r, 0)?,
            uuid(r, 1)?,
            text(r, 2)?,
            text(r, 3)?,
            number(r, 4)?,
        );
        let rates: BTreeMap<Meter, u64> = serde_json::from_str(&text(r, 5)?)?;
        if rates.is_empty() || rates.values().any(|v| *v > i64::MAX as u64) {
            return Err(Error::Invalid);
        }
        let rates = serde_json::to_value(rates)?;
        tx.execute(
            "INSERT INTO fp_billing_v1.plans (tenant,id,name,currency,grace_seconds,rates)
            VALUES ($1,$2,$3,$4,$5,$6)",
            &[&tenant, &plan, &name, &currency, &grace, &rates],
        )?;
    }
    for r in &snapshot["subscriptions"] {
        let (tenant, reseller, plan, status) = (uuid(r, 0)?, uuid(r, 1)?, uuid(r, 2)?, text(r, 3)?);
        let owns = number(r, 4)?;
        if !matches!(owns, 0 | 1) {
            return Err(Error::Invalid);
        }
        tx.execute(
            "INSERT INTO fp_billing_v1.subscriptions (tenant,reseller,plan,status,owns_suspension)
            VALUES ($1,$2,$3,$4,false)",
            &[&tenant, &reseller, &plan, &status],
        )?;
    }
    for r in &snapshot["usage"] {
        let (tenant, reseller, source, meter, quantity, occurred) = (
            uuid(r, 0)?,
            uuid(r, 1)?,
            text(r, 2)?,
            text(r, 3)?,
            number(r, 4)?,
            number(r, 5)?,
        );
        if !key(&source) {
            return Err(Error::Invalid);
        }
        meter_from_key(&meter)?;
        tx.execute(
            "INSERT INTO fp_billing_v1.usage (tenant,reseller,source_key,meter,quantity,occurred)
            VALUES ($1,$2,$3,$4,$5,$6)",
            &[&tenant, &reseller, &source, &meter, &quantity, &occurred],
        )?;
    }
    for r in &snapshot["invoices"] {
        let (invoice, tenant, reseller, start, end) = (
            uuid(r, 0)?,
            uuid(r, 1)?,
            uuid(r, 2)?,
            number(r, 3)?,
            number(r, 4)?,
        );
        let (currency, total, status, grace, until) = (
            text(r, 5)?,
            number(r, 6)?,
            text(r, 8)?,
            number(r, 9)?,
            optional_number(r, 10)?,
        );
        let lines: Vec<InvoiceLine> = serde_json::from_str(&text(r, 7)?)?;
        let computed = lines
            .iter()
            .try_fold(0u64, |sum, l| {
                if l.quantity.checked_mul(l.unit_price) != Some(l.amount) {
                    return None;
                }
                sum.checked_add(l.amount)
            })
            .ok_or(Error::Invalid)?;
        if u64::try_from(total).ok() != Some(computed) {
            return Err(Error::Invalid);
        }
        let lines = serde_json::to_value(lines)?;
        tx.execute("INSERT INTO fp_billing_v1.invoices
            (id,tenant,reseller,start_at,end_at,currency,total,lines,status,grace_seconds,grace_until)
            VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
            &[&invoice,&tenant,&reseller,&start,&end,&currency,&total,&lines,&status,&grace,&until])?;
    }
    for r in &snapshot["webhooks"] {
        let (event, digest, invoice) = (text(r, 0)?, text(r, 1)?, uuid(r, 2)?);
        if !key(&event) || digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Error::Invalid);
        }
        tx.execute(
            "INSERT INTO fp_billing_v1.webhooks (id,digest,invoice) VALUES ($1,$2,$3)",
            &[&event, &digest, &invoice],
        )?;
    }
    for r in &snapshot["audit"] {
        let (entry, tenant, reseller, action, resource, actor, occurred) = (
            uuid(r, 0)?,
            uuid(r, 1)?,
            optional_uuid(r, 2)?,
            text(r, 3)?,
            text(r, 4)?,
            text(r, 5)?,
            number(r, 6)?,
        );
        tx.execute(
            "INSERT INTO fp_billing_v1.audit (id,tenant,reseller,action,resource,actor,occurred)
            VALUES ($1,$2,$3,$4,$5,$6,$7)",
            &[
                &entry, &tenant, &reseller, &action, &resource, &actor, &occurred,
            ],
        )?;
    }
    Ok(())
}

const SOURCE_TABLES: &[&str] = &[
    "resellers",
    "billing_plans",
    "billing_subscriptions",
    "billing_usage",
    "billing_invoices",
    "billing_webhooks",
    "billing_audit",
];

/// Startup guard for the legacy backend. A prepared source is fenced too.
/// An absent file or an unreadable database is an error.
pub fn legacy_is_fenced(source: &Path) -> Result<bool, Error> {
    let source = source.canonicalize()?;
    let sqlite = Connection::open_with_flags(source, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let exists: bool = sqlite.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='fusionpanel_billing_cutover')",
        [], |r| r.get(0),
    )?;
    if !exists {
        return Ok(false);
    }
    let fenced: bool = sqlite.query_row(
        "SELECT EXISTS(SELECT 1 FROM fusionpanel_billing_cutover WHERE singleton=1)",
        [],
        |r| r.get(0),
    )?;
    Ok(fenced)
}

/// Stop all legacy readers and writers before invoking this operation. The
/// durable SQLite triggers fence subsequent writes even if the process dies.
/// Retry with the same source and destination after interruption.
pub fn migrate_offline(client: &mut Client, source: &Path) -> Result<String, Error> {
    let source = source.canonicalize()?;
    let mut sqlite = Connection::open_with_flags(&source, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    sqlite.busy_timeout(Duration::from_secs(5))?;
    let (migration, checksum, data) = {
        let tx = sqlite.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS fusionpanel_billing_cutover (
              singleton INTEGER PRIMARY KEY CHECK(singleton=1), migration_id TEXT NOT NULL,
              digest TEXT NOT NULL, state TEXT NOT NULL CHECK(state IN ('prepared','committed'))
            );",
        )?;
        let existing: Option<(String, String, String)> = {
            use rusqlite::OptionalExtension;
            tx.query_row("SELECT migration_id,digest,state FROM fusionpanel_billing_cutover WHERE singleton=1",
                [], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?
        };
        let migration = match &existing {
            Some((value, _, _)) => Uuid::parse_str(value).map_err(|_| Error::Invalid)?,
            None => Uuid::new_v4(),
        };
        id(migration)?;
        if existing.is_none() {
            tx.execute(
                "INSERT INTO fusionpanel_billing_cutover VALUES (1,?1,'','prepared')",
                [migration.to_string()],
            )?;
        }
        // Identifiers are exclusively from fixed constants.
        for table in SOURCE_TABLES {
            for operation in ["INSERT", "UPDATE", "DELETE"] {
                let trigger = format!(
                    "fp_billing_fence_{table}_{}",
                    operation.to_ascii_lowercase()
                );
                tx.execute_batch(&format!(
                    "CREATE TRIGGER IF NOT EXISTS {trigger} BEFORE {operation} ON {table}
                     WHEN EXISTS (SELECT 1 FROM fusionpanel_billing_cutover WHERE singleton=1)
                     BEGIN SELECT RAISE(ABORT,'billing PostgreSQL cutover fenced'); END;"
                ))?;
            }
        }
        let data = snapshot(&tx)?;
        let checksum = digest(&data)?;
        if let Some((_, old, _)) = existing {
            if old != checksum {
                return Err(Error::Conflict);
            }
        } else {
            tx.execute(
                "UPDATE fusionpanel_billing_cutover SET digest=?1 WHERE singleton=1",
                [&checksum],
            )?;
        }
        tx.commit()?;
        (migration, checksum, data)
    };
    {
        let mut tx = client.transaction()?;
        tx.query_one("SELECT pg_advisory_xact_lock(476183,0)", &[])?;
        tx.batch_execute(include_str!("schema.sql"))?;
        let prior = tx.query_opt(
            "SELECT migration_id,digest FROM fp_billing_v1.migration WHERE singleton",
            &[],
        )?;
        if let Some(row) = prior {
            if row.get::<_, Uuid>(0) != migration || row.get::<_, String>(1) != checksum {
                return Err(Error::Conflict);
            }
        } else {
            // Refuse to overwrite an existing destination, including orphaned
            // rows left by any earlier/manual deployment.
            let occupied: bool = tx
                .query_one(
                    "SELECT EXISTS(SELECT 1 FROM fp_billing_v1.resellers)
                OR EXISTS(SELECT 1 FROM fp_billing_v1.plans)
                OR EXISTS(SELECT 1 FROM fp_billing_v1.subscriptions)
                OR EXISTS(SELECT 1 FROM fp_billing_v1.usage)
                OR EXISTS(SELECT 1 FROM fp_billing_v1.invoices)
                OR EXISTS(SELECT 1 FROM fp_billing_v1.webhooks)
                OR EXISTS(SELECT 1 FROM fp_billing_v1.audit)",
                    &[],
                )?
                .get(0);
            if occupied {
                return Err(Error::Conflict);
            }
            import(&mut tx, &data)?;
            tx.execute(
                "INSERT INTO fp_billing_v1.migration (singleton,migration_id,digest,state)
                VALUES (true,$1,$2,'imported')",
                &[&migration, &checksum],
            )?;
        }
        tx.commit()?;
    }
    // A crash before this commit leaves the source fenced in 'prepared'.
    {
        let tx = sqlite.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if digest(&snapshot(&tx)?)? != checksum {
            return Err(Error::Conflict);
        }
        let changed = tx.execute(
            "UPDATE fusionpanel_billing_cutover SET state='committed'
             WHERE singleton=1 AND migration_id=?1 AND digest=?2",
            rusqlite::params![migration.to_string(), &checksum],
        )?;
        if changed != 1 {
            return Err(Error::Conflict);
        }
        tx.commit()?;
    }
    // The application may use PostgreSQL only after this durable marker.
    {
        let mut tx = client.transaction()?;
        tx.query_one("SELECT pg_advisory_xact_lock(476183,0)", &[])?;
        let changed = tx.execute(
            "UPDATE fp_billing_v1.migration SET state='active'
             WHERE singleton AND migration_id=$1 AND digest=$2",
            &[&migration, &checksum],
        )?;
        if changed != 1 {
            return Err(Error::Conflict);
        }
        tx.commit()?;
    }
    Ok(checksum)
}

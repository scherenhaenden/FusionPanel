//! Source-bound, explicitly activated PostgreSQL website lifecycle storage.
#![forbid(unsafe_code)]

use super::{
    invalid, source_metadata, PostgresControlStore, Result, SqliteReplication, Transaction, Uuid,
};
use crate::websites::{
    decode_stored_website, raw_website, StoredWebsiteSnapshot, WebsiteOperation,
    WebsiteOperationReservation, WebsiteRecord, WebsiteSpec, WebsiteState,
};
use crate::StoreError;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior};
use serde_json::Value;

const FENCES: [(&str, &str, &str); 6] = [
    ("_fp_website_fence_sites_insert", "websites", "INSERT"),
    ("_fp_website_fence_sites_update", "websites", "UPDATE"),
    ("_fp_website_fence_sites_delete", "websites", "DELETE"),
    (
        "_fp_website_fence_ops_insert",
        "website_operations",
        "INSERT",
    ),
    (
        "_fp_website_fence_ops_update",
        "website_operations",
        "UPDATE",
    ),
    (
        "_fp_website_fence_ops_delete",
        "website_operations",
        "DELETE",
    ),
];

fn fence_sql(name: &str, table: &str, action: &str) -> String {
    format!("CREATE TRIGGER {name} BEFORE {action} ON {table} BEGIN SELECT RAISE(ABORT, 'website backend migrated to PostgreSQL'); END")
}

fn verify_fence(source: &Connection, expected: Uuid) -> Result<()> {
    let id: String = source.query_row(
        "SELECT source_id FROM _fp_website_fence WHERE singleton=1",
        [],
        |r| r.get(0),
    )?;
    if Uuid::parse_str(&id).ok() != Some(expected) {
        return Err(invalid("website source mismatch"));
    }
    for (name, table, action) in FENCES {
        let sql: Option<String> = source
            .query_row(
                "SELECT sql FROM sqlite_master WHERE type='trigger' AND name=?1 AND tbl_name=?2",
                [name, table],
                |r| r.get(0),
            )
            .optional()?;
        if sql.as_deref() != Some(fence_sql(name, table, action).as_str()) {
            return Err(invalid("website fence missing or changed"));
        }
    }
    Ok(())
}

fn parse_uuid(value: String) -> Result<Uuid> {
    Uuid::parse_str(&value).map_err(|_| invalid("invalid website identifier"))
}

fn get(tx: &mut Transaction<'_>, source: Uuid, id: Uuid) -> Result<Option<StoredWebsiteSnapshot>> {
    let row = tx.query_opt(
        "SELECT record,request_id,job_id FROM fp_websites WHERE source_id=$1 AND site_id=$2",
        &[&source, &id],
    )?;
    row.map(|r| {
        let record = serde_json::from_value(r.try_get(0)?)?;
        let request: Uuid = r.try_get(1)?;
        Ok(StoredWebsiteSnapshot {
            record,
            request_id: request.to_string(),
            job_id: r.try_get(2)?,
        })
    })
    .transpose()
}

fn put(tx: &mut Transaction<'_>, source: Uuid, site: &StoredWebsiteSnapshot) -> Result<()> {
    let request = parse_uuid(site.request_id.clone())?;
    let record = serde_json::to_value(&site.record)?;
    tx.execute(
        "INSERT INTO fp_websites(source_id,site_id,tenant_id,domain,record,request_id,job_id) VALUES($1,$2,$3,$4,$5,$6,$7)
         ON CONFLICT(source_id,site_id) DO UPDATE SET tenant_id=excluded.tenant_id,domain=excluded.domain,record=excluded.record,request_id=excluded.request_id,job_id=excluded.job_id",
        &[&source, &site.record.id, &site.record.tenant_id, &site.record.domain, &record, &request, &site.job_id],
    )?;
    Ok(())
}

fn replay(
    tx: &mut Transaction<'_>,
    source: Uuid,
    key: &str,
    fingerprint: &str,
    op: WebsiteOperation,
) -> Result<Option<WebsiteOperationReservation>> {
    let row = tx.query_opt("SELECT fingerprint,operation,request_id,site_snapshot,job_id FROM fp_website_operations WHERE source_id=$1 AND key=$2", &[&source, &key])?;
    let Some(row) = row else {
        return Ok(None);
    };
    let stored_fp: String = row.try_get(0)?;
    let stored_op: String = row.try_get(1)?;
    if stored_fp != fingerprint || stored_op != op.as_str() {
        return Err(StoreError::IdempotencyConflict.into());
    }
    Ok(Some(WebsiteOperationReservation {
        operation: op,
        request_id: row.try_get(2)?,
        site: serde_json::from_value(row.try_get(3)?)?,
        job_id: row.try_get(4)?,
        created: false,
    }))
}

fn save(
    tx: &mut Transaction<'_>,
    source: Uuid,
    key: &str,
    fingerprint: &str,
    reservation: &WebsiteOperationReservation,
    previous: Option<&StoredWebsiteSnapshot>,
) -> Result<()> {
    let snapshot = serde_json::to_value(&reservation.site)?;
    let previous = previous.map(serde_json::to_value).transpose()?;
    tx.execute("INSERT INTO fp_website_operations(source_id,key,fingerprint,operation,site_id,request_id,site_snapshot,job_id,previous_site_snapshot) VALUES($1,$2,$3,$4,$5,$6,$7,NULL,$8)",
        &[&source, &key, &fingerprint, &reservation.operation.as_str(), &reservation.site.id, &reservation.request_id, &snapshot, &previous])?;
    Ok(())
}

fn key_fingerprint(key: &str, fingerprint: &Value, tenant: Uuid) -> Result<(String, String)> {
    let key = key.trim();
    if key.is_empty() || key.len() > 255 {
        return Err(StoreError::IdempotencyConflict.into());
    }
    Ok((
        key.to_string(),
        serde_json::to_string(&serde_json::json!({"tenant_id":tenant,"request":fingerprint}))?,
    ))
}

impl PostgresControlStore {
    pub(crate) fn verify_website_source(&mut self, source: &Connection) -> Result<()> {
        verify_fence(source, self.source)?;
        let active = self
            .client
            .query_opt(
                "SELECT active FROM fp_website_state WHERE source_id=$1",
                &[&self.source],
            )?
            .is_some_and(|r| r.get::<_, bool>(0));
        if !active {
            return Err(invalid("website destination inactive"));
        }
        Ok(())
    }

    fn website_tx<T>(
        &mut self,
        f: impl FnOnce(&mut Transaction<'_>, Uuid) -> Result<T>,
    ) -> Result<T> {
        let source = self.source;
        let mut tx = self.client.transaction()?;
        let active = tx
            .query_opt(
                "SELECT active FROM fp_website_state WHERE source_id=$1 FOR UPDATE",
                &[&source],
            )?
            .is_some_and(|r| r.get::<_, bool>(0));
        if !active {
            return Err(invalid("website destination inactive"));
        }
        let result = f(&mut tx, source)?;
        tx.commit()?;
        Ok(result)
    }

    pub(crate) fn website_get(&mut self, id: Uuid, tenant: Option<Uuid>) -> Result<WebsiteRecord> {
        self.website_tx(|tx, source| {
            get(tx, source, id)?
                .map(|s| s.record)
                .filter(|s| tenant.is_none_or(|t| t == s.tenant_id))
                .ok_or_else(|| StoreError::WebsiteNotFound(id).into())
        })
    }

    pub(crate) fn website_list(&mut self, tenant: Option<Uuid>) -> Result<Vec<WebsiteRecord>> {
        self.website_tx(|tx, source| {
            tx.query("SELECT record FROM fp_websites WHERE source_id=$1 AND ($2::uuid IS NULL OR tenant_id=$2) ORDER BY lower(domain),site_id", &[&source, &tenant])?
                .iter().map(|r| Ok(serde_json::from_value(r.try_get(0)?)?)).collect()
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn website_create(
        &mut self,
        key: &str,
        fingerprint: &Value,
        tenant: Uuid,
        id: Uuid,
        request: Uuid,
        domain: &str,
        spec: WebsiteSpec,
        now: &str,
    ) -> Result<WebsiteOperationReservation> {
        let (key, fingerprint) = key_fingerprint(key, fingerprint, tenant)?;
        self.website_tx(|tx, source| {
            if let Some(r) = replay(tx, source, &key, &fingerprint, WebsiteOperation::Apply)? {
                return Ok(r);
            }
            let existing = tx.query_opt(
                "SELECT site_id FROM fp_websites WHERE source_id=$1 AND lower(domain)=lower($2)",
                &[&source, &domain],
            )?;
            let previous = if let Some(row) = existing {
                get(tx, source, row.try_get(0)?)?
            } else {
                None
            };
            let site = if let Some(previous) = &previous {
                let mut site = previous.record.clone();
                if site.tenant_id != tenant
                    || site.state != WebsiteState::Failed
                    || site.spec != spec
                {
                    return Err(StoreError::WebsiteConflict.into());
                }
                site.state = WebsiteState::Provisioning;
                site.last_error = None;
                site.updated_at = now.into();
                site
            } else {
                WebsiteRecord {
                    id,
                    tenant_id: tenant,
                    domain: domain.into(),
                    spec,
                    state: WebsiteState::Provisioning,
                    last_error: None,
                    created_at: now.into(),
                    updated_at: now.into(),
                }
            };
            put(
                tx,
                source,
                &StoredWebsiteSnapshot {
                    record: site.clone(),
                    request_id: request.to_string(),
                    job_id: None,
                },
            )?;
            let reservation = WebsiteOperationReservation {
                operation: WebsiteOperation::Apply,
                request_id: request,
                site,
                job_id: None,
                created: true,
            };
            save(
                tx,
                source,
                &key,
                &fingerprint,
                &reservation,
                previous.as_ref(),
            )?;
            Ok(reservation)
        })
    }

    pub(crate) fn website_delete(
        &mut self,
        key: &str,
        fingerprint: &Value,
        tenant: Uuid,
        id: Uuid,
        request: Uuid,
        now: &str,
    ) -> Result<WebsiteOperationReservation> {
        let (key, fingerprint) = key_fingerprint(key, fingerprint, tenant)?;
        self.website_tx(|tx, source| {
            if let Some(r) = replay(tx, source, &key, &fingerprint, WebsiteOperation::Delete)? {
                return Ok(r);
            }
            let previous = get(tx, source, id)?
                .filter(|s| s.record.tenant_id == tenant)
                .ok_or(StoreError::WebsiteNotFound(id))?;
            let mut site = previous.record.clone();
            if site.state == WebsiteState::Provisioning {
                return Err(StoreError::WebsiteOperationInProgress.into());
            }
            if site.state == WebsiteState::Deleting {
                return Err(StoreError::WebsiteConflict.into());
            }
            site.state = WebsiteState::Deleting;
            site.last_error = None;
            site.updated_at = now.into();
            put(
                tx,
                source,
                &StoredWebsiteSnapshot {
                    record: site.clone(),
                    request_id: request.to_string(),
                    job_id: None,
                },
            )?;
            let reservation = WebsiteOperationReservation {
                operation: WebsiteOperation::Delete,
                request_id: request,
                site,
                job_id: None,
                created: true,
            };
            save(
                tx,
                source,
                &key,
                &fingerprint,
                &reservation,
                Some(&previous),
            )?;
            Ok(reservation)
        })
    }

    pub(crate) fn website_link(&mut self, key: &str, job: &str) -> Result<()> {
        self.website_tx(|tx, source| {
            let row = tx.query_opt("SELECT site_id,request_id,job_id FROM fp_website_operations WHERE source_id=$1 AND key=$2", &[&source, &key.trim()])?
                .ok_or(StoreError::IdempotencyConflict)?;
            let id: Uuid = row.try_get(0)?;
            let request: Uuid = row.try_get(1)?;
            let old: Option<String> = row.try_get(2)?;
            if old.as_deref().is_some_and(|v| v != job) { return Err(StoreError::IdempotencyConflict.into()); }
            tx.execute("UPDATE fp_website_operations SET job_id=$3 WHERE source_id=$1 AND key=$2", &[&source, &key.trim(), &job])?;
            tx.execute("UPDATE fp_websites SET job_id=$4 WHERE source_id=$1 AND site_id=$2 AND request_id=$3", &[&source, &id, &request, &job])?;
            Ok(())
        })
    }

    pub(crate) fn website_rollback(&mut self, key: &str) -> Result<()> {
        self.website_tx(|tx, source| {
            let Some(row) = tx.query_opt("SELECT site_id,request_id,previous_site_snapshot FROM fp_website_operations WHERE source_id=$1 AND key=$2", &[&source, &key.trim()])? else { return Ok(()); };
            let id: Uuid = row.try_get(0)?;
            let request: Uuid = row.try_get(1)?;
            let previous: Option<Value> = row.try_get(2)?;
            if get(tx, source, id)?.is_some_and(|s| s.request_id == request.to_string()) {
                if let Some(previous) = previous {
                    put(tx, source, &serde_json::from_value(previous)?)?;
                } else {
                    tx.execute("DELETE FROM fp_websites WHERE source_id=$1 AND site_id=$2", &[&source, &id])?;
                }
            }
            tx.execute("DELETE FROM fp_website_operations WHERE source_id=$1 AND key=$2", &[&source, &key.trim()])?;
            Ok(())
        })
    }

    pub(crate) fn website_complete(
        &mut self,
        id: Uuid,
        request: Uuid,
        op: WebsiteOperation,
        succeeded: bool,
        error: Option<&str>,
        now: &str,
    ) -> Result<bool> {
        self.website_tx(|tx, source| {
            let Some(mut site) = get(tx, source, id)? else {
                return Ok(false);
            };
            if site.request_id != request.to_string() {
                return Ok(false);
            }
            if op == WebsiteOperation::Delete && succeeded {
                tx.execute(
                    "DELETE FROM fp_websites WHERE source_id=$1 AND site_id=$2",
                    &[&source, &id],
                )?;
            } else {
                site.record.state = if succeeded {
                    WebsiteState::Active
                } else {
                    WebsiteState::Failed
                };
                site.record.last_error = if succeeded {
                    None
                } else {
                    error.map(str::to_owned)
                };
                site.record.updated_at = now.into();
                put(tx, source, &site)?;
            }
            Ok(true)
        })
    }
}

impl SqliteReplication {
    /// Quiesce website and mobility writers before activation. Retry safely if
    /// SQLite fenced successfully but the PostgreSQL transaction rolled back.
    pub fn activate_websites(&mut self, target: &mut PostgresControlStore) -> Result<()> {
        if self.source_id != target.source {
            return Err(invalid("website source mismatch"));
        }
        target.client.batch_execute("CREATE TABLE IF NOT EXISTS fp_website_state(source_id UUID PRIMARY KEY,active BOOLEAN NOT NULL DEFAULT FALSE);
            CREATE TABLE IF NOT EXISTS fp_websites(source_id UUID NOT NULL,site_id UUID NOT NULL,tenant_id UUID NOT NULL,domain TEXT NOT NULL,record JSONB NOT NULL,request_id UUID NOT NULL,job_id TEXT,PRIMARY KEY(source_id,site_id));
            CREATE UNIQUE INDEX IF NOT EXISTS fp_website_domain ON fp_websites(source_id,lower(domain));
            CREATE TABLE IF NOT EXISTS fp_website_operations(source_id UUID NOT NULL,key TEXT NOT NULL,fingerprint TEXT NOT NULL,operation TEXT NOT NULL,site_id UUID NOT NULL,request_id UUID NOT NULL,site_snapshot JSONB NOT NULL,job_id TEXT,previous_site_snapshot JSONB,PRIMARY KEY(source_id,key));")?;
        let source_id = self.source_id;
        let source = self
            .source
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if source_metadata(&source)?.0 != source_id {
            return Err(invalid("website source identity changed"));
        }
        let mut pg = target.client.transaction()?;
        pg.query_one("SELECT pg_advisory_xact_lock(764191284303)", &[])?;
        pg.execute("INSERT INTO fp_website_state(source_id,active) VALUES($1,FALSE) ON CONFLICT DO NOTHING", &[&source_id])?;
        let active: bool = pg
            .query_one(
                "SELECT active FROM fp_website_state WHERE source_id=$1 FOR UPDATE",
                &[&source_id],
            )?
            .try_get(0)?;
        if active {
            verify_fence(&source, source_id)?;
            return Ok(());
        }
        let count: i64 = pg.query_one("SELECT (SELECT count(*) FROM fp_websites WHERE source_id=$1)+(SELECT count(*) FROM fp_website_operations WHERE source_id=$1)", &[&source_id])?.try_get(0)?;
        if count != 0 {
            return Err(invalid("inactive website destination is not empty"));
        }
        {
            let mut stmt = source.prepare("SELECT site_id,domain,spec,state,last_error,created_at,updated_at,operation_request_id,job_id,tenant_id FROM websites")?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                let site = decode_stored_website(raw_website(row)?)?;
                put(&mut pg, source_id, &site)?;
            }
        }
        {
            let mut stmt = source.prepare("SELECT idempotency_key,fingerprint,operation,site_id,request_id,site_snapshot,job_id,previous_site_snapshot FROM website_operations")?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                let key: String = row.get(0)?;
                let fingerprint: String = row.get(1)?;
                let op: String = row.get(2)?;
                if !matches!(op.as_str(), "site.apply" | "site.delete") {
                    return Err(invalid("invalid website operation"));
                }
                let id = parse_uuid(row.get(3)?)?;
                let request = parse_uuid(row.get(4)?)?;
                let snapshot: WebsiteRecord = serde_json::from_str(&row.get::<_, String>(5)?)?;
                if snapshot.id != id {
                    return Err(invalid("website snapshot ID mismatch"));
                }
                let snapshot = serde_json::to_value(snapshot)?;
                let job: Option<String> = row.get(6)?;
                let previous: Option<String> = row.get(7)?;
                let previous: Option<StoredWebsiteSnapshot> =
                    previous.map(|v| serde_json::from_str(&v)).transpose()?;
                let previous = previous.map(serde_json::to_value).transpose()?;
                pg.execute("INSERT INTO fp_website_operations(source_id,key,fingerprint,operation,site_id,request_id,site_snapshot,job_id,previous_site_snapshot) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
                    &[&source_id, &key, &fingerprint, &op, &id, &request, &snapshot, &job, &previous])?;
            }
        }
        source.execute_batch("CREATE TABLE IF NOT EXISTS _fp_website_fence(singleton INTEGER PRIMARY KEY CHECK(singleton=1),source_id TEXT NOT NULL)")?;
        source.execute(
            "INSERT OR IGNORE INTO _fp_website_fence VALUES(1,?1)",
            [source_id.to_string()],
        )?;
        for (name, table, action) in FENCES {
            source.execute_batch(&fence_sql(name, table, action).replacen(
                "CREATE TRIGGER ",
                "CREATE TRIGGER IF NOT EXISTS ",
                1,
            ))?;
        }
        verify_fence(&source, source_id)?;
        source.commit()?;
        pg.execute(
            "UPDATE fp_website_state SET active=TRUE WHERE source_id=$1",
            &[&source_id],
        )?;
        pg.commit()?;
        Ok(())
    }
}

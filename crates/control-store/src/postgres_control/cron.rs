//! PostgreSQL cron repository with an explicit, source-bound offline cutover.
#![forbid(unsafe_code)]

use super::{
    invalid, source_metadata, PostgresControlStore, Result, SqliteReplication, Transaction, Uuid,
};
use crate::cron::{
    row_to_cron_job, CronJobRecord, CronJobState, CronOpSnapshot, CronOperation,
    CronOperationReservation,
};
use crate::StoreError;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior};
use serde_json::Value;

const FENCES: [(&str, &str, &str); 6] = [
    ("_fp_cron_fence_jobs_insert", "cron_jobs", "INSERT"),
    ("_fp_cron_fence_jobs_update", "cron_jobs", "UPDATE"),
    ("_fp_cron_fence_jobs_delete", "cron_jobs", "DELETE"),
    ("_fp_cron_fence_ops_insert", "cron_operations", "INSERT"),
    ("_fp_cron_fence_ops_update", "cron_operations", "UPDATE"),
    ("_fp_cron_fence_ops_delete", "cron_operations", "DELETE"),
];
fn fence_sql(name: &str, table: &str, action: &str) -> String {
    format!("CREATE TRIGGER {name} BEFORE {action} ON {table} BEGIN SELECT RAISE(ABORT, 'cron backend migrated to PostgreSQL'); END")
}
fn verify_fence(source: &Connection, expected: Uuid) -> Result<()> {
    let id: String = source.query_row(
        "SELECT source_id FROM _fp_cron_fence WHERE singleton=1",
        [],
        |r| r.get(0),
    )?;
    if Uuid::parse_str(&id).ok() != Some(expected) {
        return Err(invalid("cron source mismatch"));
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
            return Err(invalid("cron fence missing or changed"));
        }
    }
    Ok(())
}
fn decode(value: Value) -> Result<CronJobRecord> {
    serde_json::from_value(value).map_err(Into::into)
}
fn job_json(job: &CronJobRecord) -> Result<Value> {
    Ok(serde_json::to_value(job)?)
}
fn op_snapshot(job: &CronJobRecord, jobs: &[CronJobRecord]) -> Result<Value> {
    Ok(serde_json::to_value(
        serde_json::json!({"cron_job":job,"tenant_jobs":jobs}),
    )?)
}

impl PostgresControlStore {
    pub(crate) fn verify_cron_source(&mut self, source: &Connection) -> Result<()> {
        verify_fence(source, self.source)?;
        let active = self
            .client
            .query_opt(
                "SELECT active FROM fp_cron_state WHERE source_id=$1",
                &[&self.source],
            )?
            .is_some_and(|r| r.get::<_, bool>(0));
        if !active {
            return Err(invalid("cron destination inactive"));
        }
        Ok(())
    }
    // One source-scoped lock orders reservations, retries and completions.
    fn cron_tx<T>(&mut self, f: impl FnOnce(&mut Transaction<'_>, Uuid) -> Result<T>) -> Result<T> {
        let source = self.source;
        let mut tx = self.client.transaction()?;
        let active = tx
            .query_opt(
                "SELECT active FROM fp_cron_state WHERE source_id=$1 FOR UPDATE",
                &[&source],
            )?
            .is_some_and(|r| r.get::<_, bool>(0));
        if !active {
            return Err(invalid("cron destination inactive"));
        }
        let result = f(&mut tx, source)?;
        tx.commit()?;
        Ok(result)
    }
    pub(crate) fn cron_list(&mut self, tenant: Uuid) -> Result<Vec<CronJobRecord>> {
        self.cron_tx(|tx, source| list(tx, source, tenant, false))
    }
    pub(crate) fn cron_get(&mut self, id: Uuid) -> Result<Option<CronJobRecord>> {
        self.cron_tx(|tx, source| get(tx, source, id).map(|v| v.map(|(job, _)| job)))
    }
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn cron_create(
        &mut self,
        key: &str,
        fingerprint: &str,
        tenant: Uuid,
        name: &str,
        schedule: &str,
        command: &str,
        enabled: bool,
        now: &str,
    ) -> Result<CronOperationReservation> {
        self.cron_tx(|tx, source| {
            if let Some(replay) = replay(tx,source,key,fingerprint,CronOperation::Apply)? { return Ok(replay); }
            let job = CronJobRecord { id: Uuid::new_v4(), tenant_id: tenant, name: name.into(), schedule: schedule.into(), command: command.into(), enabled, state: CronJobState::Provisioning, last_run_at: None, last_run_status: None, last_error: None, created_at: now.into(), updated_at: now.into() };
            let request = Uuid::new_v4();
            tx.execute("INSERT INTO fp_cron_jobs(source_id,cron_id,tenant_id,record,request_id) VALUES($1,$2,$3,$4,$5)", &[&source,&job.id,&tenant,&job_json(&job)?,&request])?;
            let jobs = list(tx,source,tenant,true)?;
            save(tx,source,key,fingerprint,CronOperation::Apply,request,&job,&jobs)
        })
    }
    pub(crate) fn cron_delete(
        &mut self,
        key: &str,
        fingerprint: &str,
        id: Uuid,
        now: &str,
    ) -> Result<CronOperationReservation> {
        self.cron_tx(|tx, source| {
            if let Some(replay) = replay(tx, source, key, fingerprint, CronOperation::Delete)? {
                return Ok(replay);
            }
            let (mut job, _) = get(tx, source, id)?.ok_or(StoreError::NotFound(id))?;
            let request = Uuid::new_v4();
            job.state = CronJobState::Deleting;
            job.last_error = None;
            job.updated_at = now.into();
            update(tx, source, &job, request)?;
            let mut jobs = list(tx, source, job.tenant_id, true)?;
            jobs.retain(|j| j.id != id);
            save(
                tx,
                source,
                key,
                fingerprint,
                CronOperation::Delete,
                request,
                &job,
                &jobs,
            )
        })
    }
    pub(crate) fn cron_run(
        &mut self,
        key: &str,
        fingerprint: &str,
        id: Uuid,
    ) -> Result<CronOperationReservation> {
        self.cron_tx(|tx, source| {
            if let Some(replay) = replay(tx, source, key, fingerprint, CronOperation::RunNow)? {
                return Ok(replay);
            }
            let (job, _) = get(tx, source, id)?.ok_or(StoreError::NotFound(id))?;
            let request = Uuid::new_v4();
            let jobs = list(tx, source, job.tenant_id, true)?;
            save(
                tx,
                source,
                key,
                fingerprint,
                CronOperation::RunNow,
                request,
                &job,
                &jobs,
            )?;
            tx.execute(
                "UPDATE fp_cron_jobs SET request_id=$3 WHERE source_id=$1 AND cron_id=$2",
                &[&source, &id, &request],
            )?;
            Ok(CronOperationReservation {
                cron_job: job,
                tenant_jobs: jobs,
                request_id: request,
                job_id: None,
                idempotent_replay: false,
            })
        })
    }
    pub(crate) fn cron_link(&mut self, key: &str, job: Uuid) -> Result<()> {
        self.cron_tx(|tx, source| {
            tx.execute(
                "UPDATE fp_cron_operations SET job_id=$3 WHERE source_id=$1 AND key=$2",
                &[&source, &key, &job],
            )?;
            Ok(())
        })
    }
    pub(crate) fn cron_complete(
        &mut self,
        request: Uuid,
        op: CronOperation,
        succeeded: bool,
        message: Option<&str>,
        now: &str,
    ) -> Result<bool> {
        self.cron_tx(|tx, source| {
            let row = tx.query_opt("SELECT cron_id FROM fp_cron_operations WHERE source_id=$1 AND request_id=$2 AND operation=$3", &[&source,&request,&op.as_str()])?;
            let Some(row) = row else { return Ok(false); };
            let id: Uuid = row.try_get(0)?;
            let Some((mut job, current)) = get(tx,source,id)? else { return Ok(true); };
            if current != request { return Ok(true); }
            match op {
                CronOperation::Apply => { job.state = if succeeded { CronJobState::Ready } else { CronJobState::Failed }; job.last_error = if succeeded { None } else { Some(message.unwrap_or("cron.apply failed").into()) }; },
                CronOperation::Delete if succeeded => {
                    tx.execute("DELETE FROM fp_cron_jobs WHERE source_id=$1 AND cron_id=$2", &[&source,&id])?;
                    return Ok(true);
                },
                CronOperation::Delete => { job.state = CronJobState::Failed; job.last_error = Some(message.unwrap_or("cron.delete failed").into()); },
                CronOperation::RunNow => { job.last_run_at = Some(now.into()); job.last_run_status = Some(message.unwrap_or(if succeeded {"succeeded"} else {"failed"}).into()); },
            }
            job.updated_at = now.into();
            update(tx,source,&job,request)?;
            Ok(true)
        })
    }
}
fn get(tx: &mut Transaction<'_>, source: Uuid, id: Uuid) -> Result<Option<(CronJobRecord, Uuid)>> {
    tx.query_opt(
        "SELECT record,request_id FROM fp_cron_jobs WHERE source_id=$1 AND cron_id=$2",
        &[&source, &id],
    )?
    .map(|r| Ok((decode(r.try_get(0)?)?, r.try_get(1)?)))
    .transpose()
}
fn list(
    tx: &mut Transaction<'_>,
    source: Uuid,
    tenant: Uuid,
    pending: bool,
) -> Result<Vec<CronJobRecord>> {
    let rows = tx.query(
        "SELECT record FROM fp_cron_jobs WHERE source_id=$1 AND tenant_id=$2",
        &[&source, &tenant],
    )?;
    let mut jobs: Vec<CronJobRecord> = rows
        .into_iter()
        .map(|r| decode(r.try_get(0)?))
        .collect::<Result<_>>()?;
    if pending {
        jobs.retain(|j| j.state != CronJobState::Deleting);
    }
    jobs.sort_by(|a, b| a.created_at.cmp(&b.created_at).then(a.id.cmp(&b.id)));
    if !pending {
        jobs.reverse();
    }
    Ok(jobs)
}
fn update(
    tx: &mut Transaction<'_>,
    source: Uuid,
    job: &CronJobRecord,
    request: Uuid,
) -> Result<()> {
    tx.execute(
        "UPDATE fp_cron_jobs SET record=$3,request_id=$4 WHERE source_id=$1 AND cron_id=$2",
        &[&source, &job.id, &job_json(job)?, &request],
    )?;
    Ok(())
}
fn replay(
    tx: &mut Transaction<'_>,
    source: Uuid,
    key: &str,
    fingerprint: &str,
    op: CronOperation,
) -> Result<Option<CronOperationReservation>> {
    let row = tx.query_opt("SELECT fingerprint,operation,request_id,snapshot,job_id FROM fp_cron_operations WHERE source_id=$1 AND key=$2", &[&source,&key])?;
    let Some(row) = row else {
        return Ok(None);
    };
    let fp: String = row.try_get(0)?;
    let operation: String = row.try_get(1)?;
    if fp != fingerprint || operation != op.as_str() {
        return Err(StoreError::Conflict {
            expected: 0,
            actual: 1,
        }
        .into());
    }
    let snapshot: CronOpSnapshot = serde_json::from_value(row.try_get(3)?)?;
    Ok(Some(CronOperationReservation {
        cron_job: snapshot.cron_job,
        tenant_jobs: snapshot.tenant_jobs,
        request_id: row.try_get(2)?,
        job_id: row.try_get(4)?,
        idempotent_replay: true,
    }))
}
#[allow(clippy::too_many_arguments)]
fn save(
    tx: &mut Transaction<'_>,
    source: Uuid,
    key: &str,
    fingerprint: &str,
    op: CronOperation,
    request: Uuid,
    job: &CronJobRecord,
    jobs: &[CronJobRecord],
) -> Result<CronOperationReservation> {
    tx.execute("INSERT INTO fp_cron_operations(source_id,key,fingerprint,operation,cron_id,request_id,snapshot) VALUES($1,$2,$3,$4,$5,$6,$7)", &[&source,&key,&fingerprint,&op.as_str(),&job.id,&request,&op_snapshot(job,jobs)?])?;
    Ok(CronOperationReservation {
        cron_job: job.clone(),
        tenant_jobs: jobs.to_vec(),
        request_id: request,
        job_id: None,
        idempotent_replay: false,
    })
}

impl SqliteReplication {
    /// Quiesce cron writers before calling. Fence commits before PG activation.
    pub fn activate_cron(&mut self, target: &mut PostgresControlStore) -> Result<()> {
        if self.source_id != target.source {
            return Err(invalid("cron source mismatch"));
        }
        target.client.batch_execute("CREATE TABLE IF NOT EXISTS fp_cron_state(source_id UUID PRIMARY KEY, active BOOLEAN NOT NULL DEFAULT FALSE);
            CREATE TABLE IF NOT EXISTS fp_cron_jobs(source_id UUID NOT NULL, cron_id UUID NOT NULL, tenant_id UUID NOT NULL, record JSONB NOT NULL, request_id UUID NOT NULL, PRIMARY KEY(source_id,cron_id));
            CREATE TABLE IF NOT EXISTS fp_cron_operations(source_id UUID NOT NULL, key TEXT NOT NULL, fingerprint TEXT NOT NULL, operation TEXT NOT NULL, cron_id UUID NOT NULL, request_id UUID NOT NULL, snapshot JSONB NOT NULL, job_id UUID, PRIMARY KEY(source_id,key), UNIQUE(source_id,request_id));")?;
        let source_id = self.source_id;
        let source = self
            .source
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (actual, _, _) = source_metadata(&source)?;
        if actual != source_id {
            return Err(invalid("cron source identity changed"));
        }
        let mut pg = target.client.transaction()?;
        pg.query_one("SELECT pg_advisory_xact_lock(764191284302)", &[])?;
        pg.execute(
            "INSERT INTO fp_cron_state(source_id,active) VALUES($1,FALSE) ON CONFLICT DO NOTHING",
            &[&source_id],
        )?;
        let active: bool = pg
            .query_one(
                "SELECT active FROM fp_cron_state WHERE source_id=$1 FOR UPDATE",
                &[&source_id],
            )?
            .try_get(0)?;
        if active {
            verify_fence(&source, source_id)?;
            return Ok(());
        }
        let count: i64 = pg.query_one("SELECT (SELECT count(*) FROM fp_cron_jobs WHERE source_id=$1)+(SELECT count(*) FROM fp_cron_operations WHERE source_id=$1)", &[&source_id])?.try_get(0)?;
        if count != 0 {
            return Err(invalid("inactive cron destination is not empty"));
        }
        {
            let mut stmt = source.prepare("SELECT cron_id,tenant_id,name,schedule,command,enabled,state,last_run_at,last_run_status,last_error,created_at,updated_at,operation_request_id FROM cron_jobs")?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                let job = row_to_cron_job(row)?;
                let request = Uuid::parse_str(&row.get::<_, String>(12)?)
                    .map_err(|_| invalid("invalid cron request ID"))?;
                pg.execute("INSERT INTO fp_cron_jobs(source_id,cron_id,tenant_id,record,request_id) VALUES($1,$2,$3,$4,$5)", &[&source_id,&job.id,&job.tenant_id,&job_json(&job)?,&request])?;
            }
        }
        {
            let mut stmt = source.prepare("SELECT idempotency_key,fingerprint,operation,cron_id,request_id,snapshot,job_id FROM cron_operations")?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                let key: String = row.get(0)?;
                let fp: String = row.get(1)?;
                let op: String = row.get(2)?;
                if !matches!(op.as_str(), "cron.apply" | "cron.delete" | "cron.run_now") {
                    return Err(invalid("invalid cron operation"));
                }
                let parse = |s: String| {
                    Uuid::parse_str(&s).map_err(|_| invalid("invalid cron operation ID"))
                };
                let id = parse(row.get(3)?)?;
                let request = parse(row.get(4)?)?;
                let snapshot: String = row.get(5)?;
                let snapshot: CronOpSnapshot = serde_json::from_str(&snapshot)?;
                if snapshot.cron_job.id != id {
                    return Err(invalid("cron snapshot ID mismatch"));
                }
                let snapshot = serde_json::to_value(snapshot)?;
                let job = row.get::<_, Option<String>>(6)?.map(parse).transpose()?;
                pg.execute("INSERT INTO fp_cron_operations(source_id,key,fingerprint,operation,cron_id,request_id,snapshot,job_id) VALUES($1,$2,$3,$4,$5,$6,$7,$8)", &[&source_id,&key,&fp,&op,&id,&request,&snapshot,&job])?;
            }
        }
        source.execute_batch("CREATE TABLE IF NOT EXISTS _fp_cron_fence(singleton INTEGER PRIMARY KEY CHECK(singleton=1), source_id TEXT NOT NULL);")?;
        source.execute(
            "INSERT OR IGNORE INTO _fp_cron_fence VALUES(1,?1)",
            [source_id.to_string()],
        )?;
        for (name, table, action) in FENCES {
            let sql = fence_sql(name, table, action);
            source.execute_batch(&sql.replacen(
                "CREATE TRIGGER ",
                "CREATE TRIGGER IF NOT EXISTS ",
                1,
            ))?;
        }
        verify_fence(&source, source_id)?;
        source.commit()?;
        pg.execute(
            "UPDATE fp_cron_state SET active=TRUE WHERE source_id=$1",
            &[&source_id],
        )?;
        pg.commit()?;
        Ok(())
    }
}

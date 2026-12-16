//! Explicitly activated PostgreSQL job queue. Calls are synchronous.
//! Run these methods on blocking workers when integrating with an async server.
#![forbid(unsafe_code)]

use crate::models::{
    Job, JobId, JobLogEntry, JobState, JobStoreError as Error, MAX_ERROR_TEXT_BYTES,
};
use crate::store::{JobStore, JOB_LEASE_TIMEOUT_SECONDS};
use chrono::{DateTime, Utc};
use postgres::{Client, Config, Row, Transaction};
use rusqlite::OptionalExtension;
use serde_json::Value;
use std::sync::Mutex;
use std::time::Duration;
use tokio_postgres_rustls::MakeRustlsConnect;
use uuid::Uuid;

const MAX_LOG_TEXT: usize = 4096;
const MAX_LOG_BYTES: i64 = 1024 * 1024;
const FENCE_TRIGGERS: [(&str, &str, &str); 6] = [
    ("fp_jobs_fence_insert", "INSERT", "jobs"),
    ("fp_jobs_fence_update", "UPDATE", "jobs"),
    ("fp_jobs_fence_delete", "DELETE", "jobs"),
    ("fp_job_logs_fence_insert", "INSERT", "job_logs"),
    ("fp_job_logs_fence_update", "UPDATE", "job_logs"),
    ("fp_job_logs_fence_delete", "DELETE", "job_logs"),
];

fn fence_sql(name: &str, action: &str, table: &str) -> String {
    format!("CREATE TRIGGER {name} BEFORE {action} ON {table} BEGIN SELECT RAISE(ABORT, 'job queue migrated to PostgreSQL'); END")
}

const COLUMNS: &str =
    "id,kind,payload,state,worker_id,error_text,created_at,updated_at,claim_epoch,reconciled";
type Result<T> = std::result::Result<T, Error>;

/// A separate backend. Connecting never activates it or modifies the SQLite source.
/// The client is serialized per instance; independent instances can claim concurrently.
pub struct PostgresJobStore {
    client: Mutex<Client>,
}

fn configuration(message: &str) -> Error {
    Error::PostgresConfiguration(message.into())
}

fn row_job(row: &Row) -> Result<Job> {
    let payload: String = row.try_get(2)?;
    let state: String = row.try_get(3)?;
    let epoch: i64 = row.try_get(8)?;
    Ok(Job {
        id: row.try_get(0)?,
        kind: row.try_get(1)?,
        payload: serde_json::from_str(&payload).map_err(|e| Error::MalformedData(e.to_string()))?,
        state: state
            .parse()
            .map_err(|_| Error::MalformedData("invalid job state".into()))?,
        worker_id: row.try_get(4)?,
        error_text: row.try_get(5)?,
        created_at: row.try_get(6)?,
        updated_at: row.try_get(7)?,
        claim_epoch: u64::try_from(epoch)
            .map_err(|_| Error::MalformedData("invalid claim epoch".into()))?,
        reconciled: row.try_get(9)?,
    })
}

fn validate_target(target: Option<&str>) -> Result<()> {
    if target.is_some_and(|s| {
        s.is_empty() || s.len() > 255 || s.trim() != s || s.chars().any(char::is_control)
    }) {
        return Err(Error::MalformedData("invalid target node".into()));
    }
    Ok(())
}

fn validate_error(text: Option<&str>) -> Result<()> {
    if let Some(text) = text {
        if text.len() > MAX_ERROR_TEXT_BYTES {
            return Err(Error::ErrorTextTooLong {
                max_bytes: MAX_ERROR_TEXT_BYTES,
                actual_bytes: text.len(),
            });
        }
    }
    Ok(())
}

impl PostgresJobStore {
    pub fn connect(dsn: &str) -> Result<Self> {
        Self::connect_with_ca(dsn, &[])
    }

    /// Requires certificate-verified TLS. Optional DER roots support private CAs.
    pub fn connect_with_ca(dsn: &str, ca_der: &[Vec<u8>]) -> Result<Self> {
        let mut config: Config = dsn
            .parse()
            .map_err(|_| configuration("invalid connection configuration"))?;
        config.ssl_mode(postgres::config::SslMode::Require);
        config.connect_timeout(Duration::from_secs(10));
        let mut roots = rustls::RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        for cert in ca_der {
            roots
                .add(rustls::pki_types::CertificateDer::from(cert.clone()))
                .map_err(|_| configuration("invalid CA certificate"))?;
        }
        let tls = rustls::ClientConfig::builder_with_provider(std::sync::Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .map_err(|_| configuration("invalid TLS configuration"))?
        .with_root_certificates(roots)
        .with_no_client_auth();
        let mut client = config.connect(MakeRustlsConnect::new(tls))?;
        let mut tx = client.transaction()?;
        // Serialize first-time schema creation across independent connections.
        tx.query_one("SELECT pg_advisory_xact_lock(4681729041)", &[])?;
        tx.batch_execute("
            CREATE TABLE IF NOT EXISTS fp_job_backend (
                singleton BOOLEAN PRIMARY KEY DEFAULT TRUE CHECK (singleton),
                active BOOLEAN NOT NULL DEFAULT FALSE
            );
            ALTER TABLE fp_job_backend ADD COLUMN IF NOT EXISTS migration_source TEXT;
            INSERT INTO fp_job_backend(singleton, active) VALUES (TRUE,FALSE) ON CONFLICT DO NOTHING;
            CREATE TABLE IF NOT EXISTS fp_jobs (
                id TEXT PRIMARY KEY, kind TEXT NOT NULL, payload TEXT NOT NULL,
                state TEXT NOT NULL CHECK (state IN ('queued','running','succeeded','failed','cancelled')),
                worker_id TEXT, target_node TEXT, error_text TEXT,
                idempotency_key TEXT UNIQUE, idempotency_fingerprint TEXT,
                created_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
                updated_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
                claim_epoch BIGINT NOT NULL DEFAULT 0 CHECK (claim_epoch >= 0),
                reconciled BOOLEAN NOT NULL DEFAULT FALSE
            );
            CREATE SEQUENCE IF NOT EXISTS fp_jobs_plugin_scan_seq;
            ALTER TABLE fp_jobs ADD COLUMN IF NOT EXISTS plugin_scan_id BIGINT
                NOT NULL DEFAULT nextval('fp_jobs_plugin_scan_seq');
            CREATE UNIQUE INDEX IF NOT EXISTS fp_jobs_plugin_scan_id ON fp_jobs(plugin_scan_id);
            CREATE INDEX IF NOT EXISTS fp_jobs_claim ON fp_jobs(state,created_at,id);
            CREATE TABLE IF NOT EXISTS fp_job_logs (
                job_id TEXT NOT NULL REFERENCES fp_jobs(id) ON DELETE CASCADE,
                sequence BIGINT NOT NULL CHECK (sequence > 0),
                stream TEXT NOT NULL CHECK (stream IN ('stdout','stderr','system')),
                text TEXT NOT NULL CHECK (octet_length(text) <= 4096),
                created_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
                PRIMARY KEY(job_id,sequence)
            );
        ")?;
        tx.commit()?;
        Ok(Self {
            client: Mutex::new(client),
        })
    }

    fn client(&self) -> Result<std::sync::MutexGuard<'_, Client>> {
        self.client
            .lock()
            .map_err(|_| Error::MalformedData("PostgreSQL client lock poisoned".into()))
    }

    fn transaction<T>(&self, work: impl FnOnce(&mut Transaction<'_>) -> Result<T>) -> Result<T> {
        let mut client = self.client()?;
        let mut tx = client.transaction()?;
        let active: bool = tx
            .query_one(
                "SELECT active FROM fp_job_backend WHERE singleton FOR SHARE",
                &[],
            )?
            .try_get(0)?;
        if !active {
            return Err(Error::BackendInactive);
        }
        let result = work(&mut tx)?;
        tx.commit()?;
        Ok(result)
    }

    /// Explicitly activate a new empty backend. Never call this for a migration.
    pub fn activate_empty(&self) -> Result<()> {
        let mut client = self.client()?;
        let mut tx = client.transaction()?;
        let active: bool = tx
            .query_one(
                "SELECT active FROM fp_job_backend WHERE singleton FOR UPDATE",
                &[],
            )?
            .try_get(0)?;
        let count: i64 = tx
            .query_one("SELECT count(*) FROM fp_jobs", &[])?
            .try_get(0)?;
        if active || count != 0 {
            return Err(Error::MigrationConflict);
        }
        tx.execute("UPDATE fp_job_backend SET active=TRUE WHERE singleton", &[])?;
        tx.commit()?;
        Ok(())
    }

    /// Copy a consistent SQLite snapshot into an inactive, empty PostgreSQL backend.
    /// The SQLite transaction installs a persistent write fence before PostgreSQL
    /// activation. Stop SQLite writers first. This is an offline cutover, not replication.
    pub fn migrate_quiesced_sqlite(&self, source: &mut JobStore) -> Result<()> {
        let snapshot = source
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Exclusive)?;
        let mut client = self.client()?;
        let mut tx = client.transaction()?;
        let active: bool = tx
            .query_one(
                "SELECT active FROM fp_job_backend WHERE singleton FOR UPDATE",
                &[],
            )?
            .try_get(0)?;
        let count: i64 = tx
            .query_one("SELECT count(*) FROM fp_jobs", &[])?
            .try_get(0)?;
        if active || count != 0 {
            return Err(Error::MigrationConflict);
        }
        copy_sqlite_rows(&snapshot, &mut tx, None)?;
        let source_id = install_fence(&snapshot)?;
        // Commit the source fence first. If PostgreSQL commit subsequently fails,
        // SQLite remains fenced until an operator verifies the destination.
        snapshot.commit()?;
        tx.execute(
            "UPDATE fp_job_backend SET active=TRUE,migration_source=$1 WHERE singleton",
            &[&source_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Copy while SQLite writers continue in WAL mode, then briefly lock writers
    /// to replay changed job IDs and install the persistent source fence.
    pub fn migrate_online_sqlite(&self, source: &mut JobStore) -> Result<()> {
        self.migrate_online_with_snapshot_hook(source, || {}, || Ok(()))
    }

    fn migrate_online_with_snapshot_hook(
        &self,
        source: &mut JobStore,
        after_snapshot: impl FnOnce(),
        before_activation: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let journal: String = source
            .conn
            .pragma_query_value(None, "journal_mode", |r| r.get(0))?;
        if !journal.eq_ignore_ascii_case("wal") {
            return Err(Error::PostgresConfiguration(
                "online migration requires SQLite WAL mode".into(),
            ));
        }
        let mut client = self.client()?;
        let mut tx = client.transaction()?;
        let active: bool = tx
            .query_one(
                "SELECT active FROM fp_job_backend WHERE singleton FOR UPDATE",
                &[],
            )?
            .try_get(0)?;
        let count: i64 = tx
            .query_one("SELECT count(*) FROM fp_jobs", &[])?
            .try_get(0)?;
        if active || count != 0 {
            return Err(Error::MigrationConflict);
        }

        // Capture is installed atomically before establishing the read snapshot.
        {
            let capture = source
                .conn
                .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            capture.execute_batch(
                "CREATE TABLE IF NOT EXISTS fp_job_capture (
                    seq INTEGER PRIMARY KEY AUTOINCREMENT, job_id TEXT NOT NULL
                 );",
            )?;
            for (name, sql) in capture_triggers() {
                capture.execute_batch(&sql.replacen(
                    "CREATE TRIGGER ",
                    "CREATE TRIGGER IF NOT EXISTS ",
                    1,
                ))?;
                verify_capture_trigger(&capture, &name, &sql)?;
            }
            capture.commit()?;
        }

        let snapshot = source.conn.transaction()?;
        let watermark: i64 =
            snapshot.query_row("SELECT COALESCE(MAX(seq),0) FROM fp_job_capture", [], |r| {
                r.get(0)
            })?;
        for (name, sql) in capture_triggers() {
            verify_capture_trigger(&snapshot, &name, &sql)?;
        }
        after_snapshot();
        copy_sqlite_rows(&snapshot, &mut tx, None)?;
        snapshot.commit()?;

        // BEGIN IMMEDIATE waits for the current writer and excludes new writers.
        // Delete all changed destination jobs first, so unique idempotency keys
        // can move between jobs without transient conflicts during replay.
        let cutover = source
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        for (name, sql) in capture_triggers() {
            verify_capture_trigger(&cutover, &name, &sql)?;
        }
        {
            let mut statement = cutover.prepare(
                "SELECT DISTINCT job_id FROM fp_job_capture WHERE seq>?1 ORDER BY job_id",
            )?;
            let ids = statement.query_map([watermark], |r| r.get::<_, String>(0))?;
            for id in ids {
                tx.execute("DELETE FROM fp_jobs WHERE id=$1", &[&id?])?;
            }
            let ids = statement.query_map([watermark], |r| r.get::<_, String>(0))?;
            for id in ids {
                copy_sqlite_rows(&cutover, &mut tx, Some(&id?))?;
            }
        }
        let source_id = install_fence(&cutover)?;
        // Leave the capture history for diagnosis; no more source writes are
        // allowed after this commit.
        for (name, _) in capture_triggers() {
            cutover.execute_batch(&format!("DROP TRIGGER {name}"))?;
        }
        cutover.commit()?;
        before_activation()?;
        tx.execute(
            "UPDATE fp_job_backend SET active=TRUE,migration_source=$1 WHERE singleton",
            &[&source_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Verify that this active destination was migrated from this fenced source.
    /// An independently activated empty backend does not satisfy this check.
    pub fn verify_fenced_source(&self, source: &JobStore) -> Result<()> {
        let snapshot = source.conn.unchecked_transaction()?;
        verify_triggers(&snapshot)?;
        let source_id: String = snapshot.query_row(
            "SELECT source_id FROM fp_job_migration_source WHERE singleton=1",
            [],
            |row| row.get(0),
        )?;
        if Uuid::parse_str(&source_id).is_err() {
            return Err(Error::MigrationConflict);
        }
        let mut client = self.client()?;
        let row = client.query_one(
            "SELECT active,migration_source FROM fp_job_backend WHERE singleton",
            &[],
        )?;
        let active: bool = row.try_get(0)?;
        let destination_source: Option<String> = row.try_get(1)?;
        if !active || destination_source.as_deref() != Some(source_id.as_str()) {
            return Err(Error::MigrationConflict);
        }
        snapshot.commit()?;
        Ok(())
    }

    pub fn create(&self, kind: &str, payload: &Value) -> Result<JobId> {
        self.create_targeted_optional(kind, payload, None)
    }

    pub fn create_targeted(&self, kind: &str, payload: &Value, target: &str) -> Result<JobId> {
        self.create_targeted_optional(kind, payload, Some(target))
    }

    fn create_targeted_optional(
        &self,
        kind: &str,
        payload: &Value,
        target: Option<&str>,
    ) -> Result<JobId> {
        validate_target(target)?;
        let id = Uuid::new_v4().to_string();
        let payload =
            serde_json::to_string(payload).map_err(|e| Error::MalformedData(e.to_string()))?;
        self.transaction(|tx| {
            tx.execute("INSERT INTO fp_jobs(id,kind,payload,state,target_node) VALUES($1,$2,$3,'queued',$4)",
                &[&id,&kind,&payload,&target])?;
            Ok(id)
        })
    }

    pub fn create_idempotent(
        &self,
        kind: &str,
        payload: &Value,
        key: &str,
        fingerprint: &Value,
    ) -> Result<(JobId, bool)> {
        self.create_idempotent_targeted(kind, payload, key, fingerprint, None, None)
    }

    pub fn create_targeted_idempotent(
        &self,
        kind: &str,
        payload: &Value,
        key: &str,
        fingerprint: &Value,
        target: &str,
    ) -> Result<(JobId, bool)> {
        self.create_idempotent_targeted(kind, payload, key, fingerprint, Some(target), None)
    }

    pub fn create_targeted_idempotent_with_id(
        &self,
        kind: &str,
        payload: &Value,
        key: &str,
        fingerprint: &Value,
        target: &str,
        id: &str,
    ) -> Result<(JobId, bool)> {
        if Uuid::parse_str(id).map(|u| u.to_string()).ok().as_deref() != Some(id) {
            return Err(Error::IdempotencyConflict);
        }
        self.create_idempotent_targeted(kind, payload, key, fingerprint, Some(target), Some(id))
    }

    fn create_idempotent_targeted(
        &self,
        kind: &str,
        payload: &Value,
        key: &str,
        fingerprint: &Value,
        target: Option<&str>,
        requested_id: Option<&str>,
    ) -> Result<(JobId, bool)> {
        validate_target(target)?;
        let key = key.trim();
        if key.is_empty() || key.len() > 255 {
            return Err(Error::IdempotencyConflict);
        }
        let payload =
            serde_json::to_string(payload).map_err(|e| Error::MalformedData(e.to_string()))?;
        let fingerprint =
            serde_json::to_string(fingerprint).map_err(|e| Error::MalformedData(e.to_string()))?;
        let id = requested_id
            .map(str::to_owned)
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        self.transaction(|tx| {
            let inserted = tx.execute("INSERT INTO fp_jobs(id,kind,payload,state,target_node,idempotency_key,idempotency_fingerprint)
                VALUES($1,$2,$3,'queued',$4,$5,$6) ON CONFLICT(idempotency_key) DO NOTHING",
                &[&id,&kind,&payload,&target,&key,&fingerprint])?;
            if inserted == 1 { return Ok((id,true)); }
            let row = tx.query_one("SELECT id,kind,target_node,idempotency_fingerprint FROM fp_jobs WHERE idempotency_key=$1", &[&key])?;
            let old_kind: String = row.try_get(1)?;
            let old_target: Option<String> = row.try_get(2)?;
            let old_fingerprint: Option<String> = row.try_get(3)?;
            let old_id: String = row.try_get(0)?;
            if requested_id.is_some_and(|id| id != old_id) || old_kind != kind || old_target.as_deref() != target || old_fingerprint.as_deref() != Some(fingerprint.as_str()) {
                return Err(Error::IdempotencyConflict);
            }
            Ok((row.try_get(0)?,false))
        })
    }

    pub fn get(&self, id: &JobId) -> Result<Job> {
        self.transaction(|tx| get_job(tx, id))
    }

    pub fn get_target_node(&self, id: &JobId) -> Result<Option<String>> {
        self.transaction(|tx| {
            let row = tx
                .query_opt("SELECT target_node FROM fp_jobs WHERE id=$1", &[id])?
                .ok_or_else(|| Error::NotFound(id.clone()))?;
            Ok(row.try_get(0)?)
        })
    }

    pub fn list(&self) -> Result<Vec<Job>> {
        self.transaction(|tx| {
            tx.query(
                &format!("SELECT {COLUMNS} FROM fp_jobs ORDER BY created_at,id"),
                &[],
            )?
            .iter()
            .map(row_job)
            .collect()
        })
    }

    /// Scan succeeded agent operations for durable plugin recovery. The caller
    /// wraps the cursor to zero after an empty page to revisit late completions.
    pub fn succeeded_after(&self, cursor: i64, limit: u32) -> Result<Vec<(i64, Job)>> {
        self.transaction(|tx| {
            let rows = tx.query(
                &format!("SELECT {COLUMNS},plugin_scan_id FROM fp_jobs WHERE plugin_scan_id > $1 AND state='succeeded' AND kind='agent_operation' ORDER BY plugin_scan_id LIMIT $2"),
                &[&cursor, &i64::from(limit.clamp(1, 100))],
            )?;
            rows.iter()
                .map(|row| Ok((row.try_get(9)?, row_job(row)?)))
                .collect()
        })
    }

    pub fn list_running(&self) -> Result<Vec<Job>> {
        self.transaction(|tx| {
            tx.query(
                &format!(
                    "SELECT {COLUMNS} FROM fp_jobs WHERE state='running' ORDER BY created_at,id"
                ),
                &[],
            )?
            .iter()
            .map(row_job)
            .collect()
        })
    }

    pub fn claim(&self, worker: &str) -> Result<Option<Job>> {
        validate_target(Some(worker))?;
        self.transaction(|tx| {
            let row = tx.query_opt("SELECT id FROM fp_jobs
                WHERE (state='queued' OR (state='running' AND updated_at <= clock_timestamp() - ($2::bigint * interval '1 second')))
                  AND (target_node IS NULL OR target_node=$1)
                ORDER BY CASE WHEN state='queued' THEN 0 ELSE 1 END,created_at,id
                LIMIT 1 FOR UPDATE SKIP LOCKED", &[&worker,&JOB_LEASE_TIMEOUT_SECONDS])?;
            let Some(row) = row else { return Ok(None); };
            let id: String = row.try_get(0)?;
            tx.execute("UPDATE fp_jobs SET state='running',worker_id=$2,updated_at=clock_timestamp(),claim_epoch=claim_epoch+1 WHERE id=$1", &[&id,&worker])?;
            Ok(Some(get_job(tx,&id)?))
        })
    }

    /// Worker completion always requires the exact claim epoch.
    pub fn transition_for_worker_fenced(
        &self,
        id: &JobId,
        worker: &str,
        epoch: u64,
        next: JobState,
        error: Option<String>,
    ) -> Result<()> {
        validate_error(error.as_deref())?;
        self.transaction(|tx| {
            let job = locked_job(tx,id)?;
            check_worker(&job,worker,epoch)?;
            if !matches!(next, JobState::Succeeded | JobState::Failed | JobState::Cancelled) {
                return Err(Error::InvalidTransition { from: job.state, to: next });
            }
            if job.state != JobState::Running { return Err(Error::InvalidTransition { from: job.state, to: next }); }
            tx.execute("UPDATE fp_jobs SET state=$2,error_text=$3,updated_at=clock_timestamp() WHERE id=$1",
                &[id,&next.as_str(),&error])?;
            Ok(())
        })
    }

    /// Logs are fenced as well as serialized per job to bound bytes and sequence.
    pub fn append_log_fenced(
        &self,
        id: &JobId,
        worker: &str,
        epoch: u64,
        stream: &str,
        text: &str,
    ) -> Result<()> {
        if !matches!(stream, "stdout" | "stderr" | "system") {
            return Err(Error::InvalidLogStream);
        }
        if text.len() > MAX_LOG_TEXT {
            return Err(Error::LogTextTooLong {
                max_bytes: MAX_LOG_TEXT,
                actual_bytes: text.len(),
            });
        }
        self.transaction(|tx| {
            let job = locked_job(tx,id)?;
            check_worker(&job,worker,epoch)?;
            if job.state != JobState::Running { return Err(Error::WrongWorker); }
            let row = tx.query_one("SELECT COALESCE(sum(octet_length(text)),0)::bigint,COALESCE(max(sequence),0)::bigint FROM fp_job_logs WHERE job_id=$1", &[id])?;
            let bytes: i64 = row.try_get(0)?;
            let sequence: i64 = row.try_get(1)?;
            if bytes > MAX_LOG_BYTES - text.len() as i64 {
                return Err(Error::LogLimitExceeded { max_bytes: MAX_LOG_BYTES as usize });
            }
            tx.execute("INSERT INTO fp_job_logs(job_id,sequence,stream,text) VALUES($1,$2,$3,$4)", &[id,&(sequence+1),&stream,&text])?;
            tx.execute("UPDATE fp_jobs SET updated_at=clock_timestamp() WHERE id=$1", &[id])?;
            Ok(())
        })
    }

    pub fn list_logs(&self, id: &JobId) -> Result<Vec<JobLogEntry>> {
        self.transaction(|tx| {
            get_job(tx,id)?;
            tx.query("SELECT sequence,stream,text,created_at FROM fp_job_logs WHERE job_id=$1 ORDER BY sequence", &[id])?
                .iter().map(|row| {
                    let seq: i64 = row.try_get(0)?;
                    Ok(JobLogEntry { sequence: u64::try_from(seq).map_err(|_| Error::MalformedData("invalid log sequence".into()))?,
                        stream: row.try_get(1)?, text: row.try_get(2)?, created_at: row.try_get(3)? })
                }).collect()
        })
    }

    pub fn reconcile_and_retry(&self, id: &JobId, reconciled: bool, retry: bool) -> Result<Job> {
        if retry && !reconciled {
            return Err(Error::ReconciliationRequired);
        }
        self.transaction(|tx| {
            locked_job(tx,id)?;
            if retry {
                tx.execute("UPDATE fp_jobs SET state='queued',worker_id=NULL,error_text=NULL,reconciled=TRUE,updated_at=clock_timestamp() WHERE id=$1", &[id])?;
            } else {
                tx.execute("UPDATE fp_jobs SET reconciled=$2,updated_at=clock_timestamp() WHERE id=$1", &[id,&reconciled])?;
            }
            get_job(tx,id)
        })
    }
}

fn capture_triggers() -> Vec<(String, String)> {
    let mut triggers = Vec::new();
    for (table, column) in [("jobs", "id"), ("job_logs", "job_id")] {
        for (action, references) in [
            ("INSERT", &["NEW"][..]),
            ("UPDATE", &["OLD", "NEW"][..]),
            ("DELETE", &["OLD"][..]),
        ] {
            let name = format!("fp_capture_{table}_{}", action.to_lowercase());
            let inserts = references
                .iter()
                .map(|reference| {
                    format!("INSERT INTO fp_job_capture(job_id) VALUES ({reference}.{column});")
                })
                .collect::<Vec<_>>()
                .join(" ");
            let sql =
                format!("CREATE TRIGGER {name} AFTER {action} ON {table} BEGIN {inserts} END");
            triggers.push((name, sql));
        }
    }
    triggers
}

fn verify_capture_trigger(conn: &rusqlite::Connection, name: &str, expected: &str) -> Result<()> {
    let actual: Option<String> = conn
        .query_row(
            "SELECT sql FROM sqlite_master WHERE type='trigger' AND name=?1",
            [name],
            |r| r.get(0),
        )
        .optional()?;
    if actual.as_deref() != Some(expected) {
        return Err(Error::MigrationConflict);
    }
    Ok(())
}

fn install_fence(source: &rusqlite::Connection) -> Result<String> {
    // A persistent identity binds this exact source to the destination.
    // Reuse it if a previous attempt committed the fence but not PostgreSQL.
    source.execute_batch(
        "CREATE TABLE IF NOT EXISTS fp_job_migration_source (
                singleton INTEGER PRIMARY KEY CHECK(singleton=1), source_id TEXT NOT NULL
            );",
    )?;
    let candidate = Uuid::new_v4().to_string();
    source.execute(
        "INSERT OR IGNORE INTO fp_job_migration_source(singleton,source_id) VALUES(1,?1)",
        [&candidate],
    )?;
    let source_id: String = source.query_row(
        "SELECT source_id FROM fp_job_migration_source WHERE singleton=1",
        [],
        |row| row.get(0),
    )?;
    if Uuid::parse_str(&source_id).is_err() {
        return Err(Error::MigrationConflict);
    }
    for (name, action, table) in FENCE_TRIGGERS {
        source.execute_batch(&fence_sql(name, action, table).replacen(
            "CREATE TRIGGER ",
            "CREATE TRIGGER IF NOT EXISTS ",
            1,
        ))?;
    }
    verify_triggers(source)?;
    Ok(source_id)
}

fn copy_sqlite_rows(
    source: &rusqlite::Connection,
    tx: &mut Transaction<'_>,
    only: Option<&str>,
) -> Result<()> {
    {
        let sql = match only {
            Some(_) => "SELECT id,kind,payload,state,worker_id,target_node,error_text,idempotency_key,idempotency_fingerprint,created_at,updated_at,claim_epoch,reconciled FROM jobs WHERE id=?1",
            None => "SELECT id,kind,payload,state,worker_id,target_node,error_text,idempotency_key,idempotency_fingerprint,created_at,updated_at,claim_epoch,reconciled FROM jobs WHERE ?1 IS NULL",
        };
        let mut stmt = source.prepare(sql)?;
        let rows = stmt.query_map([only], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, Option<String>>(5)?,
                r.get::<_, Option<String>>(6)?,
                r.get::<_, Option<String>>(7)?,
                r.get::<_, Option<String>>(8)?,
                r.get::<_, String>(9)?,
                r.get::<_, String>(10)?,
                r.get::<_, i64>(11)?,
                r.get::<_, i64>(12)?,
            ))
        })?;
        for row in rows {
            let (
                id,
                kind,
                payload,
                state,
                worker,
                target,
                error,
                key,
                fingerprint,
                created,
                updated,
                epoch,
                reconciled,
            ) = row?;
            let _: Value = serde_json::from_str(&payload)
                .map_err(|_| Error::MalformedData("invalid SQLite payload".into()))?;
            let _: JobState = state
                .parse()
                .map_err(|_| Error::MalformedData("invalid SQLite state".into()))?;
            let created = parse_time(&created)?;
            let updated = parse_time(&updated)?;
            tx.execute("INSERT INTO fp_jobs(id,kind,payload,state,worker_id,target_node,error_text,idempotency_key,idempotency_fingerprint,created_at,updated_at,claim_epoch,reconciled)
                    VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)",
                    &[&id,&kind,&payload,&state,&worker,&target,&error,&key,&fingerprint,&created,&updated,&epoch,&(reconciled != 0)])?;
        }
    }
    {
        let sql = match only {
            Some(_) => "SELECT job_id,sequence,stream,text,created_at FROM job_logs WHERE job_id=?1 ORDER BY sequence",
            None => "SELECT job_id,sequence,stream,text,created_at FROM job_logs WHERE ?1 IS NULL ORDER BY job_id,sequence",
        };
        let mut stmt = source.prepare(sql)?;
        let rows = stmt.query_map([only], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
            ))
        })?;
        for row in rows {
            let (id, seq, stream, text, created) = row?;
            let created = parse_time(&created)?;
            tx.execute("INSERT INTO fp_job_logs(job_id,sequence,stream,text,created_at) VALUES($1,$2,$3,$4,$5)",
                    &[&id,&seq,&stream,&text,&created])?;
        }
    }
    Ok(())
}

fn verify_triggers(conn: &rusqlite::Connection) -> Result<()> {
    for (name, action, table) in FENCE_TRIGGERS {
        let sql: Option<String> = conn
            .query_row(
                "SELECT sql FROM sqlite_master WHERE type='trigger' AND name=?1 AND tbl_name=?2",
                [name, table],
                |row| row.get(0),
            )
            .optional()?;
        if sql.as_deref() != Some(fence_sql(name, action, table).as_str()) {
            return Err(Error::MigrationConflict);
        }
    }
    Ok(())
}

fn parse_time(value: &str) -> Result<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(value)
        .map(|d| d.with_timezone(&Utc))
        .map_err(|_| Error::MalformedData("invalid SQLite timestamp".into()))
}

fn get_job(tx: &mut Transaction<'_>, id: &JobId) -> Result<Job> {
    let row = tx
        .query_opt(&format!("SELECT {COLUMNS} FROM fp_jobs WHERE id=$1"), &[id])?
        .ok_or_else(|| Error::NotFound(id.clone()))?;
    row_job(&row)
}

fn locked_job(tx: &mut Transaction<'_>, id: &JobId) -> Result<Job> {
    let row = tx
        .query_opt(
            &format!("SELECT {COLUMNS} FROM fp_jobs WHERE id=$1 FOR UPDATE"),
            &[id],
        )?
        .ok_or_else(|| Error::NotFound(id.clone()))?;
    row_job(&row)
}

fn check_worker(job: &Job, worker: &str, epoch: u64) -> Result<()> {
    if job.claim_epoch != epoch {
        return Err(Error::StaleClaimEpoch {
            expected: epoch,
            actual: job.claim_epoch,
        });
    }
    if job.worker_id.as_deref() != Some(worker) {
        return Err(Error::WrongWorker);
    }
    Ok(())
}

#[cfg(test)]
mod online_tests {
    use super::*;
    use serde_json::json;

    #[test]
    #[ignore = "requires isolated TLS PostgreSQL fixture"]
    fn online_migration_recovers_after_fenced_source() {
        let dsn = std::env::var("FP_S46_JOBS_RECOVERY_PG_DSN").expect("fixture DSN required");
        let ca = std::fs::read(std::env::var("FP_S46_JOBS_PG_CA").expect("fixture CA required"))
            .unwrap();
        struct SourceFile(std::path::PathBuf);
        impl Drop for SourceFile {
            fn drop(&mut self) {
                for suffix in ["", "-wal", "-shm"] {
                    let _ = std::fs::remove_file(format!("{}{suffix}", self.0.display()));
                }
            }
        }
        let file =
            SourceFile(std::env::temp_dir().join(format!("fp-recovery-{}.sqlite", Uuid::new_v4())));
        let mut source = JobStore::new(&file.0).unwrap();
        let raw = rusqlite::Connection::open(&file.0).unwrap();
        raw.execute_batch("PRAGMA journal_mode=WAL").unwrap();
        let id = source.create("work", &json!({"recovery":true})).unwrap();
        let pg = PostgresJobStore::connect_with_ca(&dsn, std::slice::from_ref(&ca)).unwrap();
        // Simulate process failure after SQLite commits its fence but before PG commits.
        assert!(
            pg.migrate_online_with_snapshot_hook(
                &mut source,
                || {},
                || Err(Error::MigrationConflict),
            )
            .is_err()
        );
        assert!(source.create("work", &json!({})).is_err());
        assert_eq!(source.get(&id).unwrap().payload, json!({"recovery":true}));
        assert!(matches!(pg.list(), Err(Error::BackendInactive)));
        drop(pg);

        // A new connection can retry only because PG rolled back its copy.
        let reopened = PostgresJobStore::connect_with_ca(&dsn, &[ca]).unwrap();
        reopened.migrate_online_sqlite(&mut source).unwrap();
        reopened.verify_fenced_source(&source).unwrap();
        assert_eq!(reopened.get(&id).unwrap().payload, json!({"recovery":true}));
        assert!(source.create("work", &json!({})).is_err());
    }

    #[test]
    #[ignore = "requires isolated TLS PostgreSQL fixture"]
    fn online_migration_replays_concurrent_writes() {
        let dsn = std::env::var("FP_S46_JOBS_ONLINE_PG_DSN").expect("fixture DSN required");
        let ca = std::fs::read(std::env::var("FP_S46_JOBS_PG_CA").expect("fixture CA required"))
            .unwrap();
        let pg = PostgresJobStore::connect_with_ca(&dsn, &[ca]).unwrap();
        struct SourceFile(std::path::PathBuf);
        impl Drop for SourceFile {
            fn drop(&mut self) {
                for suffix in ["", "-wal", "-shm"] {
                    let _ = std::fs::remove_file(format!("{}{suffix}", self.0.display()));
                }
            }
        }
        let file =
            SourceFile(std::env::temp_dir().join(format!("fp-online-{}.sqlite", Uuid::new_v4())));
        let mut source = JobStore::new(&file.0).unwrap();
        let raw = rusqlite::Connection::open(&file.0).unwrap();
        raw.execute_batch("PRAGMA journal_mode=WAL").unwrap();
        let changed = source.create("work", &json!({"n": 1})).unwrap();
        let deleted = source.create("work", &json!({})).unwrap();

        // Malformed source data aborts before the fence or activation.
        raw.execute("UPDATE jobs SET payload='invalid' WHERE id=?1", [&changed])
            .unwrap();
        assert!(pg.migrate_online_sqlite(&mut source).is_err());
        assert!(matches!(pg.list(), Err(Error::BackendInactive)));
        raw.execute(
            "UPDATE jobs SET payload='{\"n\":1}' WHERE id=?1",
            [&changed],
        )
        .unwrap();

        let mut inserted = None;
        pg.migrate_online_with_snapshot_hook(&mut source, || {
            // This independent writer commits after the read snapshot was taken.
            raw.execute("UPDATE jobs SET payload='{\"n\":2}' WHERE id=?1", [&changed]).unwrap();
            raw.execute("DELETE FROM jobs WHERE id=?1", [&deleted]).unwrap();
            let writer = JobStore::new(&file.0).unwrap();
            let id = writer.create("work", &json!({"n":3})).unwrap();
            raw.execute(
                "INSERT INTO job_logs(job_id,sequence,stream,text,created_at) VALUES(?1,1,'stdout','captured',?2)",
                rusqlite::params![id, Utc::now().to_rfc3339()],
            ).unwrap();
            inserted = Some(id);
        }, || Ok(())).unwrap();
        pg.verify_fenced_source(&source).unwrap();
        assert_eq!(pg.get(&changed).unwrap().payload, json!({"n":2}));
        assert!(matches!(pg.get(&deleted), Err(Error::NotFound(_))));
        let inserted = inserted.unwrap();
        assert_eq!(pg.get(&inserted).unwrap().payload, json!({"n":3}));
        assert_eq!(pg.list_logs(&inserted).unwrap()[0].text, "captured");
        assert!(source.create("work", &json!({})).is_err());
    }
}

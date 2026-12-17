//! PostgreSQL resource storage, fenced leadership, and online SQLite replication.
//! Existing feature repositories remain SQLite-specific. Replication preserves
//! SQLite rows and table DDL in a PostgreSQL archive; only resources can be
//! activated on the PostgreSQL backend through this module.
#![forbid(unsafe_code)]

use crate::{ControlStore, OwnershipMode, ResourceRecord, StoreError};
use postgres::{Client, Config, Transaction};
use rusqlite::{params, Connection, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
use std::time::Duration;
use thiserror::Error;
use tokio_postgres_rustls::MakeRustlsConnect;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum PgControlError {
    #[error(transparent)]
    Postgres(#[from] postgres::Error),
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Invalid(String),
}
type Result<T> = std::result::Result<T, PgControlError>;
fn invalid(s: impl Into<String>) -> PgControlError {
    PgControlError::Invalid(s.into())
}

/// The resource contract is shared with the existing SQLite store. Calls are
/// synchronous and must run on a blocking worker when used from Tokio.
pub trait ControlResourceBackend {
    fn create_resource(
        &mut self,
        tenant: Uuid,
        id: Uuid,
        mode: OwnershipMode,
        desired: Value,
    ) -> Result<()>;
    fn get_resource(&mut self, id: Uuid) -> Result<ResourceRecord>;
    fn list_tenant_resources(&mut self, tenant: Uuid) -> Result<Vec<ResourceRecord>>;
}
impl ControlResourceBackend for ControlStore {
    fn create_resource(
        &mut self,
        tenant: Uuid,
        id: Uuid,
        mode: OwnershipMode,
        desired: Value,
    ) -> Result<()> {
        ControlStore::create_resource(self, tenant, id, mode, desired).map_err(Into::into)
    }
    fn get_resource(&mut self, id: Uuid) -> Result<ResourceRecord> {
        ControlStore::get_resource(self, id).map_err(Into::into)
    }
    fn list_tenant_resources(&mut self, tenant: Uuid) -> Result<Vec<ResourceRecord>> {
        ControlStore::list_tenant_resources(self, tenant).map_err(Into::into)
    }
}

// postgres::Client closes its connection with a synchronous runtime in Drop.
// Move its destruction off Tokio threads, including on initialization errors.
struct BlockingClient(Option<Client>);

impl std::ops::Deref for BlockingClient {
    type Target = Client;
    fn deref(&self) -> &Client {
        self.0.as_ref().expect("client exists until drop")
    }
}

impl std::ops::DerefMut for BlockingClient {
    fn deref_mut(&mut self) -> &mut Client {
        self.0.as_mut().expect("client exists until drop")
    }
}

impl Drop for BlockingClient {
    fn drop(&mut self) {
        if let Some(client) = self.0.take() {
            if tokio::runtime::Handle::try_current().is_ok() {
                // Closing can perform I/O. Do not block the Tokio worker.
                let _ = std::thread::spawn(move || drop(client));
            } else {
                drop(client);
            }
        }
    }
}

pub struct PostgresControlStore {
    client: BlockingClient,
    source: Uuid,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeaderLease {
    pub name: String,
    pub owner: Uuid,
    pub fencing_token: i64,
}

/// Last successful fenced maintenance pass for an active resource source.
#[derive(Debug, Clone, Serialize)]
pub struct LeaderHealth {
    pub owner: Uuid,
    pub fencing_token: i64,
    pub resource_count: i64,
    pub checked_at: String,
}

impl PostgresControlStore {
    /// Require TLS with public WebPKI certificate verification.
    pub fn connect(dsn: &str, source: Uuid) -> Result<Self> {
        Self::connect_with_ca(dsn, source, &[])
    }

    /// Add operator-provided DER trust anchors for a private PostgreSQL CA.
    pub fn connect_with_ca(dsn: &str, source: Uuid, ca_der: &[Vec<u8>]) -> Result<Self> {
        if source.is_nil() {
            return Err(invalid("source ID is required"));
        }
        let mut config: Config = dsn
            .parse()
            .map_err(|_| invalid("invalid PostgreSQL connection configuration"))?;
        config.ssl_mode(postgres::config::SslMode::Require);
        config.connect_timeout(Duration::from_secs(10));
        let mut roots = rustls::RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        for cert in ca_der {
            roots
                .add(rustls::pki_types::CertificateDer::from(cert.clone()))
                .map_err(|_| invalid("invalid PostgreSQL CA certificate"))?;
        }
        let tls = rustls::ClientConfig::builder_with_provider(std::sync::Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .map_err(|_| invalid("invalid PostgreSQL TLS configuration"))?
        .with_root_certificates(roots)
        .with_no_client_auth();
        let mut client = BlockingClient(Some(config.connect(MakeRustlsConnect::new(tls))?));
        client.batch_execute("
            CREATE TABLE IF NOT EXISTS fp_replica_state (
                source_id UUID PRIMARY KEY, sequence BIGINT NOT NULL, resource_active BOOLEAN NOT NULL DEFAULT FALSE,
                schema_manifest JSONB NOT NULL
            );
            CREATE TABLE IF NOT EXISTS fp_replica_rows (
                source_id UUID NOT NULL, table_name TEXT NOT NULL, row_id BIGINT NOT NULL, data JSONB NOT NULL,
                PRIMARY KEY (source_id, table_name, row_id)
            );
            CREATE TABLE IF NOT EXISTS fp_control_resources (
                source_id UUID NOT NULL, resource_id UUID NOT NULL, tenant_id UUID NOT NULL,
                ownership_mode JSONB NOT NULL, revision BIGINT NOT NULL CHECK (revision > 0),
                desired_state JSONB NOT NULL, observed_state JSONB,
                PRIMARY KEY (source_id, resource_id)
            );
            CREATE TABLE IF NOT EXISTS fp_nodes_state (
                source_id UUID PRIMARY KEY, active BOOLEAN NOT NULL DEFAULT FALSE
            );
            CREATE TABLE IF NOT EXISTS fp_control_nodes (
                source_id UUID NOT NULL, node_id UUID NOT NULL, name TEXT NOT NULL,
                token_hash TEXT NOT NULL, created_at TEXT NOT NULL, last_heartbeat TEXT NOT NULL,
                revoked BOOLEAN NOT NULL, revoked_at TEXT, eligible BOOLEAN NOT NULL,
                scope TEXT NOT NULL, tenant_id UUID,
                PRIMARY KEY(source_id,node_id), UNIQUE(source_id,name)
            );
            CREATE INDEX IF NOT EXISTS fp_control_nodes_tenant ON fp_control_nodes(source_id,tenant_id);
            CREATE TABLE IF NOT EXISTS fp_leader_leases (
                name TEXT PRIMARY KEY, owner UUID NOT NULL, token BIGINT NOT NULL CHECK (token > 0),
                expires_at TIMESTAMPTZ NOT NULL
            );
            CREATE TABLE IF NOT EXISTS fp_leader_health (
                source_id UUID PRIMARY KEY, owner UUID NOT NULL, token BIGINT NOT NULL,
                resource_count BIGINT NOT NULL, checked_at TIMESTAMPTZ NOT NULL
            );
        ")?;
        Ok(Self { client, source })
    }
    pub fn source_id(&self) -> Uuid {
        self.source
    }
    fn active(tx: &mut Transaction<'_>, source: Uuid) -> Result<()> {
        let row = tx.query_opt(
            "SELECT resource_active FROM fp_replica_state WHERE source_id=$1 FOR SHARE",
            &[&source],
        )?;
        if !row.is_some_and(|r| r.get::<_, bool>(0)) {
            return Err(invalid("PostgreSQL resource backend is not activated"));
        }
        Ok(())
    }
    /// Read a resource only within the specified tenant.
    pub fn get_tenant_resource(&mut self, tenant: Uuid, id: Uuid) -> Result<ResourceRecord> {
        let mut tx = self.client.transaction()?;
        Self::active(&mut tx, self.source)?;
        let row = tx
            .query_opt(
                "SELECT resource_id,tenant_id,ownership_mode,revision,desired_state,observed_state
             FROM fp_control_resources WHERE source_id=$1 AND tenant_id=$2 AND resource_id=$3",
                &[&self.source, &tenant, &id],
            )?
            .ok_or(StoreError::NotFound(id))?;
        let record = resource_row(row)?;
        tx.commit()?;
        Ok(record)
    }

    /// Compare and update the desired state under a tenant-scoped row lock.
    pub fn update_tenant_desired_state(
        &mut self,
        tenant: Uuid,
        id: Uuid,
        expected: u64,
        desired: Value,
    ) -> Result<u64> {
        let mut tx = self.client.transaction()?;
        Self::active(&mut tx, self.source)?;
        let row = tx
            .query_opt(
                "SELECT revision FROM fp_control_resources
             WHERE source_id=$1 AND tenant_id=$2 AND resource_id=$3 FOR UPDATE",
                &[&self.source, &tenant, &id],
            )?
            .ok_or(StoreError::NotFound(id))?;
        let revision: i64 = row.try_get(0)?;
        let actual = u64::try_from(revision).map_err(|_| invalid("invalid resource revision"))?;
        if actual != expected {
            return Err(StoreError::Conflict { expected, actual }.into());
        }
        let next = revision
            .checked_add(1)
            .ok_or_else(|| invalid("resource revision overflow"))?;
        tx.execute(
            "UPDATE fp_control_resources SET revision=$4,desired_state=$5
             WHERE source_id=$1 AND tenant_id=$2 AND resource_id=$3",
            &[&self.source, &tenant, &id, &next, &desired],
        )?;
        tx.commit()?;
        Ok(next as u64)
    }

    /// Renew or acquire the source's maintenance lease and perform a fenced resource inventory.
    pub fn maintenance_tick(
        &mut self,
        owner: Uuid,
        previous: Option<LeaderLease>,
    ) -> Result<Option<LeaderLease>> {
        let name = format!("resource-maintenance:{}", self.source);
        let ttl = Duration::from_secs(6);
        let lease = match previous {
            Some(lease) if lease.name == name && lease.owner == owner => {
                if self.renew_leader(&lease, ttl)? {
                    Some(lease)
                } else {
                    self.acquire_leader(&name, owner, ttl)?
                }
            }
            _ => self.acquire_leader(&name, owner, ttl)?,
        };
        if let Some(ref lease) = lease {
            let source = self.source;
            self.with_leader(lease, |tx| {
                Self::active(tx, source)?;
                let count: i64 = tx.query_one(
                    "SELECT count(*) FROM fp_control_resources WHERE source_id=$1", &[&source]
                )?.get(0);
                tx.execute(
                    "INSERT INTO fp_leader_health(source_id,owner,token,resource_count,checked_at)
                     VALUES($1,$2,$3,$4,clock_timestamp())
                     ON CONFLICT(source_id) DO UPDATE SET owner=EXCLUDED.owner, token=EXCLUDED.token,
                     resource_count=EXCLUDED.resource_count, checked_at=EXCLUDED.checked_at",
                    &[&source, &lease.owner, &lease.fencing_token, &count],
                )?;
                Ok(())
            })?;
        }
        Ok(lease)
    }

    /// Return a health record only while its matching lease is current.
    pub fn leader_health(&mut self) -> Result<Option<LeaderHealth>> {
        let name = format!("resource-maintenance:{}", self.source);
        let row = self.client.query_opt(
            "SELECT h.owner,h.token,h.resource_count,h.checked_at::text
             FROM fp_leader_health h JOIN fp_leader_leases l
             ON l.name=$2 AND l.owner=h.owner AND l.token=h.token
             WHERE h.source_id=$1 AND l.expires_at>clock_timestamp()",
            &[&self.source, &name],
        )?;
        Ok(row.map(|r| LeaderHealth {
            owner: r.get(0),
            fencing_token: r.get(1),
            resource_count: r.get(2),
            checked_at: r.get(3),
        }))
    }

    /// Acquire an expired lease. Each new acquisition advances the fencing token.
    /// Protected writes must check the token in the same transaction as the write.
    pub fn acquire_leader(
        &mut self,
        name: &str,
        owner: Uuid,
        ttl: Duration,
    ) -> Result<Option<LeaderLease>> {
        let seconds = lease_seconds(name, owner, ttl)?;
        let row = self.client.query_opt(
            "INSERT INTO fp_leader_leases(name,owner,token,expires_at)
            VALUES($1,$2,1,clock_timestamp()+$3::bigint * interval '1 second')
            ON CONFLICT(name) DO UPDATE SET owner=EXCLUDED.owner, token=fp_leader_leases.token+1,
                expires_at=clock_timestamp()+$3::bigint * interval '1 second'
            WHERE fp_leader_leases.expires_at <= clock_timestamp() RETURNING token",
            &[&name, &owner, &seconds],
        )?;
        Ok(row.map(|r| LeaderLease {
            name: name.into(),
            owner,
            fencing_token: r.get(0),
        }))
    }
    pub fn renew_leader(&mut self, lease: &LeaderLease, ttl: Duration) -> Result<bool> {
        let seconds = lease_seconds(&lease.name, lease.owner, ttl)?;
        Ok(self.client.execute(
            "UPDATE fp_leader_leases SET expires_at=clock_timestamp()+$4::bigint * interval '1 second'
            WHERE name=$1 AND owner=$2 AND token=$3 AND expires_at>clock_timestamp()",
            &[&lease.name, &lease.owner, &lease.fencing_token, &seconds],
        )? == 1)
    }
    /// Execute a caller's database transaction while holding the current lease
    /// row lock. The callback must perform only PostgreSQL work in this transaction.
    pub fn with_leader<T>(
        &mut self,
        lease: &LeaderLease,
        work: impl FnOnce(&mut Transaction<'_>) -> Result<T>,
    ) -> Result<T> {
        let mut tx = self.client.transaction()?;
        let row = tx.query_opt(
            "SELECT token FROM fp_leader_leases WHERE name=$1 AND owner=$2 AND token=$3
            AND expires_at>clock_timestamp() FOR UPDATE",
            &[&lease.name, &lease.owner, &lease.fencing_token],
        )?;
        if row.is_none() {
            return Err(invalid("leader lease expired or fenced"));
        }
        let result = work(&mut tx)?;
        tx.commit()?;
        Ok(result)
    }
}
fn lease_seconds(name: &str, owner: Uuid, ttl: Duration) -> Result<i64> {
    if name.is_empty()
        || name.len() > 128
        || owner.is_nil()
        || ttl.as_secs() == 0
        || ttl.as_secs() > 300
    {
        return Err(invalid("invalid leader lease name, owner or TTL"));
    }
    Ok(ttl.as_secs() as i64)
}
fn resource_row(row: postgres::Row) -> Result<ResourceRecord> {
    let mode: Value = row.try_get(2)?;
    let revision: i64 = row.try_get(3)?;
    Ok(ResourceRecord {
        resource_id: row.try_get(0)?,
        tenant_id: row.try_get(1)?,
        ownership_mode: serde_json::from_value(mode)?,
        revision: u64::try_from(revision).map_err(|_| invalid("invalid revision"))?,
        desired_state: row.try_get(4)?,
        observed_state: row.try_get(5)?,
    })
}
impl ControlResourceBackend for PostgresControlStore {
    fn create_resource(
        &mut self,
        tenant: Uuid,
        id: Uuid,
        mode: OwnershipMode,
        desired: Value,
    ) -> Result<()> {
        let mut tx = self.client.transaction()?;
        Self::active(&mut tx, self.source)?;
        let mode = serde_json::to_value(mode)?;
        tx.execute("INSERT INTO fp_control_resources(source_id,resource_id,tenant_id,ownership_mode,revision,desired_state)
            VALUES($1,$2,$3,$4,1,$5)", &[&self.source, &id, &tenant, &mode, &desired])?;
        tx.commit()?;
        Ok(())
    }
    fn get_resource(&mut self, id: Uuid) -> Result<ResourceRecord> {
        let mut tx = self.client.transaction()?;
        Self::active(&mut tx, self.source)?;
        let row = tx
            .query_opt(
                "SELECT resource_id,tenant_id,ownership_mode,revision,desired_state,observed_state
            FROM fp_control_resources WHERE source_id=$1 AND resource_id=$2",
                &[&self.source, &id],
            )?
            .ok_or(StoreError::NotFound(id))?;
        let result = resource_row(row)?;
        tx.commit()?;
        Ok(result)
    }
    fn list_tenant_resources(&mut self, tenant: Uuid) -> Result<Vec<ResourceRecord>> {
        let mut tx = self.client.transaction()?;
        Self::active(&mut tx, self.source)?;
        let rows = tx.query(
            "SELECT resource_id,tenant_id,ownership_mode,revision,desired_state,observed_state
            FROM fp_control_resources WHERE source_id=$1 AND tenant_id=$2 ORDER BY resource_id",
            &[&self.source, &tenant],
        )?;
        let records = rows
            .into_iter()
            .map(resource_row)
            .collect::<Result<Vec<_>>>()?;
        tx.commit()?;
        Ok(records)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct TableSpec {
    name: String,
    ddl: String,
    columns: Vec<String>,
}
#[derive(Debug, Clone)]
pub struct ReplicationProgress {
    pub source_id: Uuid,
    pub sequence: i64,
    pub changes: usize,
    pub caught_up: bool,
}
pub struct SqliteReplication {
    source: Connection,
    source_id: Uuid,
}
fn ident(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}
fn literal(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}
fn manifest(conn: &Connection) -> Result<Vec<TableSpec>> {
    let mut stmt = conn.prepare("SELECT name,sql FROM sqlite_master WHERE type='table' AND substr(name,1,7)!='sqlite_' AND substr(name,1,4)!='_fp_' ORDER BY name")?;
    let tables = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let mut result = Vec::new();
    for (name, ddl) in tables {
        if ddl
            .trim_start()
            .to_ascii_uppercase()
            .starts_with("CREATE VIRTUAL")
            || ddl.to_ascii_uppercase().contains("WITHOUT ROWID")
        {
            return Err(invalid(format!("unsupported SQLite table {name}")));
        }
        let mut pragma = conn.prepare(&format!("PRAGMA table_info({})", ident(&name)))?;
        let columns = pragma
            .query_map([], |r| r.get::<_, String>(1))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        if columns.is_empty()
            || columns.len() > 120
            || columns.iter().any(|c| c.eq_ignore_ascii_case("_rowid_"))
        {
            return Err(invalid(format!("unsupported SQLite columns in {name}")));
        }
        result.push(TableSpec { name, ddl, columns });
    }
    Ok(result)
}
fn row_json(table: &TableSpec, prefix: &str) -> String {
    let cells: Vec<String> = table.columns.iter().map(|column| {
        let col = format!("{prefix}{}", ident(column));
        format!("json_array(typeof({col}),CASE WHEN typeof({col})='blob' THEN hex({col}) ELSE {col} END)")
    }).collect();
    format!("json_array({})", cells.join(","))
}
fn source_metadata(conn: &Connection) -> Result<(Uuid, Vec<TableSpec>, bool)> {
    let (id, schema, fenced): (String, String, bool) = conn.query_row(
        "SELECT source_id,manifest,resource_fenced FROM _fp_replica_meta WHERE singleton=1",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    Ok((
        Uuid::parse_str(&id).map_err(|_| invalid("invalid source ID"))?,
        serde_json::from_str(&schema)?,
        fenced,
    ))
}
fn verify_manifest(conn: &Connection, expected: &[TableSpec]) -> Result<()> {
    if manifest(conn)? != expected {
        return Err(invalid(
            "SQLite schema changed; rebuild replica before continuing",
        ));
    }
    Ok(())
}
impl SqliteReplication {
    /// Install transactional change capture. WAL permits concurrent application
    /// writes during the subsequent read snapshot. Schema changes require a rebuild.
    pub fn open(path: &Path) -> Result<Self> {
        let mut source = Connection::open(path)?;
        source.busy_timeout(Duration::from_secs(5))?;
        let mode: String = source.pragma_query_value(None, "journal_mode", |r| r.get(0))?;
        if !mode.eq_ignore_ascii_case("wal") {
            return Err(invalid("SQLite source must already use WAL mode"));
        }
        let tx = source.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch("CREATE TABLE IF NOT EXISTS _fp_replica_meta (
            singleton INTEGER PRIMARY KEY CHECK(singleton=1), source_id TEXT NOT NULL, manifest TEXT NOT NULL,
            resource_fenced INTEGER NOT NULL DEFAULT 0);
            CREATE TABLE IF NOT EXISTS _fp_replica_changes (
            seq INTEGER PRIMARY KEY AUTOINCREMENT, table_name TEXT NOT NULL, row_id INTEGER NOT NULL,
            operation TEXT NOT NULL, data TEXT NOT NULL);")?;
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM _fp_replica_meta WHERE singleton=1)",
            [],
            |r| r.get(0),
        )?;
        let source_id = if exists {
            let (id, schema, _) = source_metadata(&tx)?;
            verify_manifest(&tx, &schema)?;
            id
        } else {
            let schema = manifest(&tx)?;
            let id = Uuid::new_v4();
            for table in &schema {
                let suffix: String = table
                    .name
                    .as_bytes()
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect();
                let name = ident(&table.name);
                let table_lit = literal(&table.name);
                // Reject tables without rowid before installing any trigger.
                tx.prepare(&format!("SELECT _rowid_ FROM {name} LIMIT 0"))?;
                let new = row_json(table, "NEW.");
                let old = row_json(table, "OLD.");
                let fence = if table.name == "resources" {
                    "SELECT CASE WHEN (SELECT resource_fenced FROM _fp_replica_meta WHERE singleton=1)=1 THEN RAISE(ABORT,'resource backend fenced') END;"
                } else {
                    ""
                };
                let sql = format!("CREATE TRIGGER {ins} AFTER INSERT ON {name} BEGIN {fence}
                    INSERT INTO _fp_replica_changes(table_name,row_id,operation,data) VALUES({table_lit},NEW._rowid_,'U',{new}); END;
                    CREATE TRIGGER {upd} AFTER UPDATE ON {name} BEGIN {fence}
                    INSERT INTO _fp_replica_changes(table_name,row_id,operation,data) VALUES({table_lit},OLD._rowid_,'D',{old});
                    INSERT INTO _fp_replica_changes(table_name,row_id,operation,data) VALUES({table_lit},NEW._rowid_,'U',{new}); END;
                    CREATE TRIGGER {del} AFTER DELETE ON {name} BEGIN {fence}
                    INSERT INTO _fp_replica_changes(table_name,row_id,operation,data) VALUES({table_lit},OLD._rowid_,'D',{old}); END;",
                    ins=ident(&format!("_fp_ins_{suffix}")), upd=ident(&format!("_fp_upd_{suffix}")), del=ident(&format!("_fp_del_{suffix}")));
                tx.execute_batch(&sql)?;
            }
            tx.execute(
                "INSERT INTO _fp_replica_meta(singleton,source_id,manifest) VALUES(1,?1,?2)",
                params![id.to_string(), serde_json::to_string(&schema)?],
            )?;
            id
        };
        tx.commit()?;
        Ok(Self { source, source_id })
    }
    pub fn source_id(&self) -> Uuid {
        self.source_id
    }
    /// Copy a consistent WAL snapshot. Source writes continue and are captured
    /// in the change log. The PostgreSQL transaction commits atomically.
    pub fn snapshot(&mut self, target: &mut PostgresControlStore) -> Result<ReplicationProgress> {
        if target.source != self.source_id {
            return Err(invalid("source ID mismatch"));
        }
        let source = self.source.transaction()?;
        let (_, schema, _) = source_metadata(&source)?;
        verify_manifest(&source, &schema)?;
        let sequence: i64 = source.query_row(
            "SELECT COALESCE(MAX(seq),0) FROM _fp_replica_changes",
            [],
            |r| r.get(0),
        )?;
        let mut pg = target.client.transaction()?;
        pg.query_one("SELECT pg_advisory_xact_lock(764191284301)", &[])?;
        if pg
            .query_opt(
                "SELECT 1 FROM fp_replica_state WHERE source_id=$1",
                &[&self.source_id],
            )?
            .is_some()
        {
            return Err(invalid("replica already exists; use sync"));
        }
        for table in &schema {
            let sql = format!(
                "SELECT _rowid_,{} FROM {} ORDER BY _rowid_",
                row_json(table, ""),
                ident(&table.name)
            );
            let mut stmt = source.prepare(&sql)?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                let rowid: i64 = row.get(0)?;
                let data: String = row.get(1)?;
                let data: Value = serde_json::from_str(&data)?;
                upsert_row(&mut pg, self.source_id, table, rowid, &data)?;
            }
        }
        let schema_json = serde_json::to_value(&schema)?;
        pg.execute(
            "INSERT INTO fp_replica_state(source_id,sequence,schema_manifest) VALUES($1,$2,$3)",
            &[&self.source_id, &sequence, &schema_json],
        )?;
        pg.commit()?;
        source.commit()?;
        Ok(ReplicationProgress {
            source_id: self.source_id,
            sequence,
            changes: 0,
            caught_up: false,
        })
    }
    /// Replay at most 1000 changes per transaction. Repeating after a crash is
    /// safe because data and watermark are committed together in PostgreSQL.
    pub fn sync(&mut self, target: &mut PostgresControlStore) -> Result<ReplicationProgress> {
        if target.source != self.source_id {
            return Err(invalid("source ID mismatch"));
        }
        let mut pg = target.client.transaction()?;
        let state = pg.query_opt("SELECT sequence,schema_manifest,resource_active FROM fp_replica_state WHERE source_id=$1 FOR UPDATE", &[&self.source_id])?
            .ok_or_else(|| invalid("snapshot required"))?;
        if state.get::<_, bool>(2) {
            return Err(invalid("resource replica already activated"));
        }
        let mut sequence: i64 = state.get(0);
        let schema: Vec<TableSpec> = serde_json::from_value(state.get(1))?;
        let source = self.source.transaction()?;
        let (_, current, _) = source_metadata(&source)?;
        if current != schema {
            return Err(invalid("SQLite schema changed"));
        }
        verify_manifest(&source, &schema)?;
        let max: i64 = source.query_row(
            "SELECT COALESCE(MAX(seq),0) FROM _fp_replica_changes",
            [],
            |r| r.get(0),
        )?;
        let mut stmt = source.prepare("SELECT seq,table_name,row_id,operation,data FROM _fp_replica_changes WHERE seq>?1 ORDER BY seq LIMIT 1000")?;
        let mut rows = stmt.query([sequence])?;
        let mut count = 0;
        while let Some(row) = rows.next()? {
            let seq: i64 = row.get(0)?;
            let table_name: String = row.get(1)?;
            let rowid: i64 = row.get(2)?;
            let op: String = row.get(3)?;
            let data: String = row.get(4)?;
            let table = schema
                .iter()
                .find(|t| t.name == table_name)
                .ok_or_else(|| invalid("unknown replicated table"))?;
            let data: Value = serde_json::from_str(&data)?;
            match op.as_str() {
                "U" => upsert_row(&mut pg, self.source_id, table, rowid, &data)?,
                "D" => delete_row(&mut pg, self.source_id, table, rowid, &data)?,
                _ => return Err(invalid("invalid replication operation")),
            }
            sequence = seq;
            count += 1;
        }
        drop(rows);
        drop(stmt);
        pg.execute(
            "UPDATE fp_replica_state SET sequence=$2 WHERE source_id=$1",
            &[&self.source_id, &sequence],
        )?;
        pg.commit()?;
        source.commit()?;
        Ok(ReplicationProgress {
            source_id: self.source_id,
            sequence,
            changes: count,
            caught_up: sequence >= max,
        })
    }
    /// Fence SQLite resource writes first, replay through the fence watermark,
    /// then activate PostgreSQL resource writes. A crash leaves SQLite fenced;
    /// retry this method to reconcile. Other SQLite feature tables remain live.
    pub fn activate_resources(&mut self, target: &mut PostgresControlStore) -> Result<()> {
        if target.source != self.source_id {
            return Err(invalid("source ID mismatch"));
        }
        let active = target
            .client
            .query_opt(
                "SELECT resource_active FROM fp_replica_state WHERE source_id=$1",
                &[&self.source_id],
            )?
            .is_some_and(|r| r.get::<_, bool>(0));
        if active {
            if !source_metadata(&self.source)?.2 {
                return Err(invalid("active PostgreSQL backend without SQLite fence"));
            }
            return Ok(());
        }
        let tx = self
            .source
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (_, schema, _) = source_metadata(&tx)?;
        verify_manifest(&tx, &schema)?;
        tx.execute(
            "UPDATE _fp_replica_meta SET resource_fenced=1 WHERE singleton=1",
            [],
        )?;
        let fence: i64 = tx.query_row(
            "SELECT COALESCE(MAX(seq),0) FROM _fp_replica_changes",
            [],
            |r| r.get(0),
        )?;
        tx.commit()?;
        loop {
            let progress = self.sync(target)?;
            if progress.sequence >= fence {
                break;
            }
            if progress.changes == 0 {
                return Err(invalid("replication stopped before fence"));
            }
        }
        // REPLACE may suppress SQLite DELETE triggers on other connections.
        // Rebuild this frozen table from the authoritative source before activation.
        let source = self.source.transaction()?;
        let (_, schema, fenced) = source_metadata(&source)?;
        if !fenced {
            return Err(invalid("SQLite resource fence lost"));
        }
        verify_manifest(&source, &schema)?;
        let table = schema
            .iter()
            .find(|t| t.name == "resources")
            .ok_or_else(|| invalid("resources table missing"))?;
        let mut pg = target.client.transaction()?;
        pg.query_one(
            "SELECT resource_active FROM fp_replica_state WHERE source_id=$1 FOR UPDATE",
            &[&self.source_id],
        )?;
        pg.execute(
            "DELETE FROM fp_control_resources WHERE source_id=$1",
            &[&self.source_id],
        )?;
        pg.execute(
            "DELETE FROM fp_replica_rows WHERE source_id=$1 AND table_name='resources'",
            &[&self.source_id],
        )?;
        {
            let sql = format!(
                "SELECT _rowid_,{} FROM resources ORDER BY _rowid_",
                row_json(table, "")
            );
            let mut statement = source.prepare(&sql)?;
            let mut rows = statement.query([])?;
            while let Some(row) = rows.next()? {
                let data: Value = serde_json::from_str(&row.get::<_, String>(1)?)?;
                upsert_row(&mut pg, self.source_id, table, row.get(0)?, &data)?;
            }
        }
        pg.execute("UPDATE fp_replica_state SET resource_active=TRUE WHERE source_id=$1 AND sequence >= $2", &[&self.source_id, &fence])?;
        pg.commit()?;
        source.commit()?;
        Ok(())
    }
}
fn cell<'a>(table: &TableSpec, data: &'a Value, name: &str) -> Result<&'a Value> {
    let i = table
        .columns
        .iter()
        .position(|c| c == name)
        .ok_or_else(|| invalid(format!("missing resource column {name}")))?;
    data.get(i)
        .and_then(|v| v.get(1))
        .ok_or_else(|| invalid("invalid replicated row"))
}
fn resource_id(table: &TableSpec, data: &Value) -> Result<Uuid> {
    Uuid::parse_str(
        cell(table, data, "resource_id")?
            .as_str()
            .ok_or_else(|| invalid("invalid resource ID"))?,
    )
    .map_err(|_| invalid("invalid resource ID"))
}
fn upsert_row(
    pg: &mut Transaction<'_>,
    source: Uuid,
    table: &TableSpec,
    rowid: i64,
    data: &Value,
) -> Result<()> {
    if data
        .as_array()
        .is_none_or(|a| a.len() != table.columns.len())
    {
        return Err(invalid("invalid replicated row shape"));
    }
    pg.execute(
        "INSERT INTO fp_replica_rows(source_id,table_name,row_id,data) VALUES($1,$2,$3,$4)
        ON CONFLICT(source_id,table_name,row_id) DO UPDATE SET data=EXCLUDED.data",
        &[&source, &table.name, &rowid, data],
    )?;
    if table.name == "resources" {
        let id = resource_id(table, data)?;
        let tenant = Uuid::parse_str(
            cell(table, data, "tenant_id")?
                .as_str()
                .ok_or_else(|| invalid("invalid tenant"))?,
        )
        .map_err(|_| invalid("invalid tenant"))?;
        let json_cell = |name| -> Result<Value> {
            Ok(serde_json::from_str(
                cell(table, data, name)?
                    .as_str()
                    .ok_or_else(|| invalid("invalid resource JSON"))?,
            )?)
        };
        let mode = json_cell("ownership_mode")?;
        let desired = json_cell("desired_state")?;
        let observed = if cell(table, data, "observed_state")?.is_null() {
            None
        } else {
            Some(json_cell("observed_state")?)
        };
        let revision = cell(table, data, "revision")?
            .as_i64()
            .filter(|v| *v > 0)
            .ok_or_else(|| invalid("invalid resource revision"))?;
        pg.execute("INSERT INTO fp_control_resources(source_id,resource_id,tenant_id,ownership_mode,revision,desired_state,observed_state)
            VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT(source_id,resource_id) DO UPDATE SET tenant_id=EXCLUDED.tenant_id,
            ownership_mode=EXCLUDED.ownership_mode,revision=EXCLUDED.revision,desired_state=EXCLUDED.desired_state,observed_state=EXCLUDED.observed_state",
            &[&source,&id,&tenant,&mode,&revision,&desired,&observed])?;
    }
    Ok(())
}
fn delete_row(
    pg: &mut Transaction<'_>,
    source: Uuid,
    table: &TableSpec,
    rowid: i64,
    data: &Value,
) -> Result<()> {
    pg.execute(
        "DELETE FROM fp_replica_rows WHERE source_id=$1 AND table_name=$2 AND row_id=$3",
        &[&source, &table.name, &rowid],
    )?;
    if table.name == "resources" {
        let id = resource_id(table, data)?;
        pg.execute(
            "DELETE FROM fp_control_resources WHERE source_id=$1 AND resource_id=$2",
            &[&source, &id],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lease_bounds_are_enforced() {
        assert!(lease_seconds("api", Uuid::nil(), Duration::from_secs(5)).is_err());
        assert!(lease_seconds("api", Uuid::new_v4(), Duration::from_secs(301)).is_err());
        assert_eq!(
            lease_seconds("api", Uuid::new_v4(), Duration::from_secs(5)).unwrap(),
            5
        );
    }
    #[test]
    fn sqlite_capture_preserves_blob_and_update_history() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("source.db");
        let conn = Connection::open(&path).unwrap();
        conn.pragma_update(None, "journal_mode", "WAL").unwrap();
        conn.execute_batch("CREATE TABLE sample(id INTEGER PRIMARY KEY, data BLOB); INSERT INTO sample VALUES(1,x'00ff');").unwrap();
        let replica = SqliteReplication::open(&path).unwrap();
        conn.execute("UPDATE sample SET data=x'1234' WHERE id=1", [])
            .unwrap();
        let rows: Vec<(String, String)> = conn
            .prepare("SELECT operation,data FROM _fp_replica_changes ORDER BY seq")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<std::result::Result<_, _>>()
            .unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].0, "D");
        assert!(rows[0].1.contains("00FF"));
        assert!(!replica.source_id().is_nil());
    }
}

mod cron;
mod databases;
mod nodes;
mod restore;
mod websites;

pub(crate) use nodes::NodeUpdate;

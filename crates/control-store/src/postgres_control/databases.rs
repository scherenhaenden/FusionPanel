//! Explicit, source-bound PostgreSQL database lifecycle repository.
#![forbid(unsafe_code)]
use super::{
    invalid, source_metadata, PostgresControlStore, Result, SqliteReplication, Transaction, Uuid,
};
use crate::databases::{
    database_from_row, database_user_from_row, DatabaseEngine, DatabaseOperation,
    DatabaseOperationReservation, DatabaseRecord, DatabaseState, DatabaseUserRecord,
    DatabaseUserState,
};
use crate::StoreError;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior};
use serde_json::Value;

const FENCES: [(&str, &str, &str); 9] = [
    ("_fp_database_fence_db_insert", "databases", "INSERT"),
    ("_fp_database_fence_db_update", "databases", "UPDATE"),
    ("_fp_database_fence_db_delete", "databases", "DELETE"),
    (
        "_fp_database_fence_users_insert",
        "database_users",
        "INSERT",
    ),
    (
        "_fp_database_fence_users_update",
        "database_users",
        "UPDATE",
    ),
    (
        "_fp_database_fence_users_delete",
        "database_users",
        "DELETE",
    ),
    (
        "_fp_database_fence_ops_insert",
        "database_operations",
        "INSERT",
    ),
    (
        "_fp_database_fence_ops_update",
        "database_operations",
        "UPDATE",
    ),
    (
        "_fp_database_fence_ops_delete",
        "database_operations",
        "DELETE",
    ),
];
fn fence_sql(name: &str, table: &str, action: &str) -> String {
    format!("CREATE TRIGGER {name} BEFORE {action} ON {table} BEGIN SELECT RAISE(ABORT, 'database backend migrated to PostgreSQL'); END")
}
fn verify_fence(source: &Connection, expected: Uuid) -> Result<()> {
    let id: String = source.query_row(
        "SELECT source_id FROM _fp_database_fence WHERE singleton=1",
        [],
        |r| r.get(0),
    )?;
    if Uuid::parse_str(&id).ok() != Some(expected) {
        return Err(invalid("database source mismatch"));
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
            return Err(invalid("database fence missing or changed"));
        }
    }
    Ok(())
}
fn parse_id(s: &str) -> Result<Uuid> {
    Uuid::parse_str(s).map_err(|_| invalid("invalid database identifier"))
}
fn get(tx: &mut Transaction<'_>, source: Uuid, id: Uuid) -> Result<Option<(DatabaseRecord, Uuid)>> {
    let row = tx.query_opt(
        "SELECT record,request_id FROM fp_control_databases WHERE source_id=$1 AND database_id=$2",
        &[&source, &id],
    )?;
    row.map(|r| Ok((serde_json::from_value(r.try_get(0)?)?, r.try_get(1)?)))
        .transpose()
}
fn put(tx: &mut Transaction<'_>, source: Uuid, db: &DatabaseRecord, request: Uuid) -> Result<()> {
    tx.execute("INSERT INTO fp_control_databases(source_id,database_id,tenant_id,name,engine,record,request_id) VALUES($1,$2,$3,$4,$5,$6,$7)
        ON CONFLICT(source_id,database_id) DO UPDATE SET record=excluded.record,request_id=excluded.request_id",
        &[&source,&db.id,&db.tenant_id,&db.name,&db.engine.as_str(),&serde_json::to_value(db)?,&request])?;
    Ok(())
}
fn put_user(
    tx: &mut Transaction<'_>,
    source: Uuid,
    user: &DatabaseUserRecord,
    request: Uuid,
) -> Result<()> {
    tx.execute("INSERT INTO fp_control_database_users(source_id,user_id,database_id,tenant_id,username,record,request_id) VALUES($1,$2,$3,$4,$5,$6,$7)
        ON CONFLICT(source_id,user_id) DO UPDATE SET record=excluded.record,request_id=excluded.request_id",
        &[&source,&user.id,&user.database_id,&user.tenant_id,&user.username,&serde_json::to_value(user)?,&request])?;
    Ok(())
}
fn replay(
    tx: &mut Transaction<'_>,
    source: Uuid,
    key: &str,
    fp: &str,
    op: DatabaseOperation,
) -> Result<Option<DatabaseOperationReservation>> {
    let row = tx.query_opt("SELECT fingerprint,operation,request_id,snapshot,user_snapshot,job_id FROM fp_database_operations WHERE source_id=$1 AND key=$2", &[&source,&key])?;
    let Some(row) = row else {
        return Ok(None);
    };
    let saved: String = row.try_get(0)?;
    let operation: String = row.try_get(1)?;
    if saved != fp || operation != op.as_str() {
        return Err(StoreError::IdempotencyConflict.into());
    }
    let user: Option<Value> = row.try_get(4)?;
    Ok(Some(DatabaseOperationReservation {
        database: serde_json::from_value(row.try_get(3)?)?,
        user: user.map(serde_json::from_value).transpose()?,
        request_id: row.try_get(2)?,
        existing_job_id: row.try_get(5)?,
        already_existed: true,
    }))
}
#[allow(clippy::too_many_arguments)]
fn save(
    tx: &mut Transaction<'_>,
    source: Uuid,
    key: &str,
    fp: &str,
    op: DatabaseOperation,
    request: Uuid,
    db: DatabaseRecord,
    user: Option<DatabaseUserRecord>,
) -> Result<DatabaseOperationReservation> {
    let snapshot = serde_json::to_value(&db)?;
    let user_snapshot = user.as_ref().map(serde_json::to_value).transpose()?;
    tx.execute("INSERT INTO fp_database_operations(source_id,key,fingerprint,operation,database_id,request_id,snapshot,user_snapshot) VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
        &[&source,&key,&fp,&op.as_str(),&db.id,&request,&snapshot,&user_snapshot])?;
    Ok(DatabaseOperationReservation {
        database: db,
        user,
        request_id: request,
        existing_job_id: None,
        already_existed: false,
    })
}
impl PostgresControlStore {
    pub(crate) fn verify_database_source(&mut self, source: &Connection) -> Result<()> {
        verify_fence(source, self.source)?;
        let active = self
            .client
            .query_opt(
                "SELECT active FROM fp_database_state WHERE source_id=$1",
                &[&self.source],
            )?
            .is_some_and(|r| r.get::<_, bool>(0));
        if !active {
            return Err(invalid("database destination inactive"));
        }
        Ok(())
    }
    fn database_tx<T>(
        &mut self,
        f: impl FnOnce(&mut Transaction<'_>, Uuid) -> Result<T>,
    ) -> Result<T> {
        let source = self.source;
        let mut tx = self.client.transaction()?;
        let active = tx
            .query_opt(
                "SELECT active FROM fp_database_state WHERE source_id=$1 FOR UPDATE",
                &[&source],
            )?
            .is_some_and(|r| r.get::<_, bool>(0));
        if !active {
            return Err(invalid("database destination inactive"));
        }
        let result = f(&mut tx, source)?;
        tx.commit()?;
        Ok(result)
    }
    pub(crate) fn database_list(&mut self, tenant: Uuid) -> Result<Vec<DatabaseRecord>> {
        self.database_tx(|tx, source| {
            let rows = tx.query(
                "SELECT record FROM fp_control_databases WHERE source_id=$1 AND tenant_id=$2",
                &[&source, &tenant],
            )?;
            let mut out: Vec<DatabaseRecord> = rows
                .into_iter()
                .map(|r| Ok(serde_json::from_value(r.try_get(0)?)?))
                .collect::<Result<_>>()?;
            out.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(a.name.cmp(&b.name)));
            Ok(out)
        })
    }
    pub(crate) fn database_get(
        &mut self,
        id: Uuid,
        tenant: Uuid,
    ) -> Result<Option<DatabaseRecord>> {
        self.database_tx(|tx, source| {
            Ok(get(tx, source, id)?
                .map(|v| v.0)
                .filter(|db| db.tenant_id == tenant))
        })
    }
    pub(crate) fn database_users(
        &mut self,
        id: Uuid,
        tenant: Uuid,
    ) -> Result<Vec<DatabaseUserRecord>> {
        self.database_tx(|tx,source| {
            let rows = tx.query("SELECT record FROM fp_control_database_users WHERE source_id=$1 AND database_id=$2 AND tenant_id=$3", &[&source,&id,&tenant])?;
            let mut out: Vec<DatabaseUserRecord> = rows.into_iter().map(|r| Ok(serde_json::from_value(r.try_get(0)?)?)).collect::<Result<_>>()?;
            out.sort_by(|a,b| b.created_at.cmp(&a.created_at).then(a.username.cmp(&b.username)));
            Ok(out)
        })
    }
    pub(crate) fn database_create(
        &mut self,
        tenant: Uuid,
        name: &str,
        engine: DatabaseEngine,
        key: &str,
        fp: &str,
        now: &str,
    ) -> Result<DatabaseOperationReservation> {
        self.database_tx(|tx,source| {
            if let Some(r) = replay(tx,source,key,fp,DatabaseOperation::Apply)? {
                if r.database.tenant_id != tenant { return Err(StoreError::IdempotencyConflict.into()); }
                return Ok(r);
            }
            if tx.query_opt("SELECT 1 FROM fp_control_databases WHERE source_id=$1 AND lower(name)=lower($2) AND engine=$3", &[&source,&name,&engine.as_str()])?.is_some() {
                return Err(StoreError::DatabaseConflict(format!("database '{name}' already exists for engine '{}'",engine.as_str())).into());
            }
            let db = DatabaseRecord {id:Uuid::new_v4(),tenant_id:tenant,name:name.into(),engine,state:DatabaseState::Creating,last_error:None,created_at:now.into(),updated_at:now.into()};
            let request = Uuid::new_v4();
            put(tx,source,&db,request)?;
            save(tx,source,key,fp,DatabaseOperation::Apply,request,db,None)
        })
    }
    pub(crate) fn database_delete(
        &mut self,
        id: Uuid,
        tenant: Uuid,
        key: &str,
        fp: &str,
        now: &str,
    ) -> Result<Option<DatabaseOperationReservation>> {
        self.database_tx(|tx, source| {
            if let Some(r) = replay(tx, source, key, fp, DatabaseOperation::Delete)? {
                return Ok((r.database.tenant_id == tenant && r.database.id == id).then_some(r));
            }
            let Some((mut db, _)) = get(tx, source, id)? else {
                return Ok(None);
            };
            if db.tenant_id != tenant {
                return Ok(None);
            }
            if matches!(db.state, DatabaseState::Creating | DatabaseState::Deleting) {
                return Err(StoreError::DatabaseOperationInProgress.into());
            }
            db.state = DatabaseState::Deleting;
            db.last_error = None;
            db.updated_at = now.into();
            let request = Uuid::new_v4();
            put(tx, source, &db, request)?;
            Ok(Some(save(
                tx,
                source,
                key,
                fp,
                DatabaseOperation::Delete,
                request,
                db,
                None,
            )?))
        })
    }
    pub(crate) fn database_user_create(
        &mut self,
        id: Uuid,
        tenant: Uuid,
        username: &str,
        key: &str,
        fp: &str,
        now: &str,
    ) -> Result<Option<DatabaseOperationReservation>> {
        self.database_tx(|tx,source| {
            if let Some(r) = replay(tx,source,key,fp,DatabaseOperation::UserCreate)? {
                return Ok((r.database.tenant_id==tenant && r.database.id==id).then_some(r));
            }
            let Some((db,_))=get(tx,source,id)? else {return Ok(None)};
            if db.tenant_id!=tenant {return Ok(None)}
            if db.state!=DatabaseState::Ready {return Err(StoreError::DatabaseOperationInProgress.into())}
            if tx.query_opt("SELECT 1 FROM fp_control_database_users WHERE source_id=$1 AND database_id=$2 AND lower(username)=lower($3)", &[&source,&id,&username])?.is_some() {
                return Err(StoreError::DatabaseConflict(format!("database user '{username}' already exists for '{}'",db.name)).into());
            }
            let user=DatabaseUserRecord {id:Uuid::new_v4(),database_id:id,tenant_id:tenant,username:username.into(),state:DatabaseUserState::Creating,last_error:None,created_at:now.into(),updated_at:now.into()};
            let request=Uuid::new_v4();
            put_user(tx,source,&user,request)?;
            Ok(Some(save(tx,source,key,fp,DatabaseOperation::UserCreate,request,db,Some(user))?))
        })
    }
    pub(crate) fn database_link(&mut self, key: &str, job: Uuid) -> Result<()> {
        self.database_tx(|tx,source| {
            tx.execute("UPDATE fp_database_operations SET job_id=COALESCE(job_id,$3) WHERE source_id=$1 AND key=$2", &[&source,&key,&job])?;
            Ok(())
        })
    }
    pub(crate) fn database_complete(
        &mut self,
        op: DatabaseOperation,
        id: Uuid,
        request: Uuid,
        succeeded: bool,
        error: Option<&str>,
        now: &str,
    ) -> Result<()> {
        self.database_tx(|tx,source| {
            if op==DatabaseOperation::UserCreate {
                let row=tx.query_opt("SELECT record FROM fp_control_database_users WHERE source_id=$1 AND database_id=$2 AND request_id=$3", &[&source,&id,&request])?;
                if let Some(row)=row {
                    let mut user: DatabaseUserRecord=serde_json::from_value(row.try_get(0)?)?;
                    user.state=if succeeded {DatabaseUserState::Ready} else {DatabaseUserState::Failed};
                    user.last_error=if succeeded {None} else {error.map(str::to_owned)};
                    user.updated_at=now.into(); put_user(tx,source,&user,request)?;
                }
                return Ok(());
            }
            let Some((mut db,current))=get(tx,source,id)? else {return Ok(())};
            if current!=request {return Ok(())}
            if op==DatabaseOperation::Delete && succeeded {
                tx.execute("DELETE FROM fp_control_database_users WHERE source_id=$1 AND database_id=$2", &[&source,&id])?;
                tx.execute("DELETE FROM fp_control_databases WHERE source_id=$1 AND database_id=$2", &[&source,&id])?;
            } else {
                db.state=if succeeded {DatabaseState::Ready} else {DatabaseState::Failed};
                db.last_error=if succeeded {None} else {error.map(str::to_owned)};
                db.updated_at=now.into(); put(tx,source,&db,request)?;
            }
            Ok(())
        })
    }
}

impl SqliteReplication {
    /// Quiesce database writers before cutover. Commit the SQLite fence before
    /// enabling the destination, so an interrupted cutover cannot create two writers.
    pub fn activate_databases(&mut self, target: &mut PostgresControlStore) -> Result<()> {
        if self.source_id != target.source {
            return Err(invalid("database source mismatch"));
        }
        target.client.batch_execute("
            CREATE TABLE IF NOT EXISTS fp_database_state(source_id UUID PRIMARY KEY, active BOOLEAN NOT NULL DEFAULT FALSE);
            CREATE TABLE IF NOT EXISTS fp_control_databases(source_id UUID NOT NULL,database_id UUID NOT NULL,tenant_id UUID NOT NULL,
                name TEXT NOT NULL,engine TEXT NOT NULL,record JSONB NOT NULL,request_id UUID NOT NULL,PRIMARY KEY(source_id,database_id));
            CREATE UNIQUE INDEX IF NOT EXISTS fp_database_name ON fp_control_databases(source_id,lower(name),engine);
            CREATE TABLE IF NOT EXISTS fp_control_database_users(source_id UUID NOT NULL,user_id UUID NOT NULL,database_id UUID NOT NULL,
                tenant_id UUID NOT NULL,username TEXT NOT NULL,record JSONB NOT NULL,request_id UUID NOT NULL,PRIMARY KEY(source_id,user_id));
            CREATE UNIQUE INDEX IF NOT EXISTS fp_database_username ON fp_control_database_users(source_id,database_id,lower(username));
            CREATE TABLE IF NOT EXISTS fp_database_operations(source_id UUID NOT NULL,key TEXT NOT NULL,fingerprint TEXT NOT NULL,
                operation TEXT NOT NULL,database_id UUID NOT NULL,request_id UUID NOT NULL,snapshot JSONB NOT NULL,user_snapshot JSONB,
                job_id UUID,PRIMARY KEY(source_id,key),UNIQUE(source_id,request_id));")?;
        let source_id = self.source_id;
        let source = self
            .source
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if source_metadata(&source)?.0 != source_id {
            return Err(invalid("database source identity changed"));
        }
        let mut pg = target.client.transaction()?;
        pg.query_one("SELECT pg_advisory_xact_lock(764191284303)", &[])?;
        pg.execute("INSERT INTO fp_database_state(source_id,active) VALUES($1,FALSE) ON CONFLICT DO NOTHING", &[&source_id])?;
        let active: bool = pg
            .query_one(
                "SELECT active FROM fp_database_state WHERE source_id=$1 FOR UPDATE",
                &[&source_id],
            )?
            .try_get(0)?;
        if active {
            verify_fence(&source, source_id)?;
            return Ok(());
        }
        let count: i64 = pg.query_one("SELECT (SELECT count(*) FROM fp_control_databases WHERE source_id=$1)+
            (SELECT count(*) FROM fp_control_database_users WHERE source_id=$1)+(SELECT count(*) FROM fp_database_operations WHERE source_id=$1)", &[&source_id])?.try_get(0)?;
        if count != 0 {
            return Err(invalid("inactive database destination is not empty"));
        }
        {
            let mut stmt=source.prepare("SELECT database_id,tenant_id,name,engine,state,last_error,created_at,updated_at,operation_request_id FROM databases")?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                let db = database_from_row(row)?;
                let request = parse_id(&row.get::<_, String>(8)?)?;
                pg.execute("INSERT INTO fp_control_databases(source_id,database_id,tenant_id,name,engine,record,request_id) VALUES($1,$2,$3,$4,$5,$6,$7)",
                    &[&source_id,&db.id,&db.tenant_id,&db.name,&db.engine.as_str(),&serde_json::to_value(&db)?,&request])?;
            }
        }
        {
            let mut stmt=source.prepare("SELECT user_id,database_id,tenant_id,username,state,last_error,created_at,updated_at,operation_request_id FROM database_users")?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                let user = database_user_from_row(row)?;
                let request = parse_id(&row.get::<_, String>(8)?)?;
                let parent=pg.query_opt("SELECT tenant_id FROM fp_control_databases WHERE source_id=$1 AND database_id=$2", &[&source_id,&user.database_id])?;
                if !parent.is_some_and(|r| r.get::<_, Uuid>(0) == user.tenant_id) {
                    return Err(invalid("database user parent mismatch"));
                }
                pg.execute("INSERT INTO fp_control_database_users(source_id,user_id,database_id,tenant_id,username,record,request_id) VALUES($1,$2,$3,$4,$5,$6,$7)",
                    &[&source_id,&user.id,&user.database_id,&user.tenant_id,&user.username,&serde_json::to_value(&user)?,&request])?;
            }
        }
        {
            let mut stmt=source.prepare("SELECT idempotency_key,fingerprint,operation,database_id,request_id,snapshot,user_snapshot,job_id FROM database_operations")?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                let key: String = row.get(0)?;
                let fp: String = row.get(1)?;
                let op: String = row.get(2)?;
                if !matches!(
                    op.as_str(),
                    "database.apply" | "database.delete" | "database.user.create"
                ) {
                    return Err(invalid("invalid database operation"));
                }
                let id = parse_id(&row.get::<_, String>(3)?)?;
                let request = parse_id(&row.get::<_, String>(4)?)?;
                let snapshot: DatabaseRecord = serde_json::from_str(&row.get::<_, String>(5)?)?;
                let user: Option<DatabaseUserRecord> = row
                    .get::<_, Option<String>>(6)?
                    .map(|s| serde_json::from_str(&s))
                    .transpose()?;
                if snapshot.id != id
                    || (op == "database.user.create") != user.is_some()
                    || user
                        .as_ref()
                        .is_some_and(|u| u.database_id != id || u.tenant_id != snapshot.tenant_id)
                {
                    return Err(invalid("database operation snapshot mismatch"));
                }
                let job = row
                    .get::<_, Option<String>>(7)?
                    .map(|s| parse_id(&s))
                    .transpose()?;
                let snapshot = serde_json::to_value(snapshot)?;
                let user = user.map(serde_json::to_value).transpose()?;
                pg.execute("INSERT INTO fp_database_operations(source_id,key,fingerprint,operation,database_id,request_id,snapshot,user_snapshot,job_id) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
                    &[&source_id,&key,&fp,&op,&id,&request,&snapshot,&user,&job])?;
            }
        }
        source.execute_batch("CREATE TABLE IF NOT EXISTS _fp_database_fence(singleton INTEGER PRIMARY KEY CHECK(singleton=1), source_id TEXT NOT NULL);")?;
        source.execute(
            "INSERT OR IGNORE INTO _fp_database_fence VALUES(1,?1)",
            [source_id.to_string()],
        )?;
        for (name, table, action) in FENCES {
            source.execute_batch(&fence_sql(name, table, action).replacen(
                "CREATE TRIGGER",
                "CREATE TRIGGER IF NOT EXISTS",
                1,
            ))?;
        }
        verify_fence(&source, source_id)?;
        source.commit()?;
        pg.execute(
            "UPDATE fp_database_state SET active=TRUE WHERE source_id=$1",
            &[&source_id],
        )?;
        pg.commit()?;
        Ok(())
    }
}

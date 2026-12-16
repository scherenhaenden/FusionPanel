//! Explicitly activated PostgreSQL identity store.
//!
//! The SQLite store remains the default. Migration requires an offline cutover.
#![forbid(unsafe_code)]

use crate::{
    error::IdentityError as Error,
    rbac::{RoleBinding, Scope},
    session::Session,
    storage::SqliteIdentityStore,
    types::{SessionId, TenantId, User, UserId, UserStatus},
};
use chrono::{DateTime, Utc};
use postgres::{Client, Config, Row, Transaction};
use rusqlite::{OptionalExtension, TransactionBehavior};
use std::str::FromStr;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};
use std::time::Duration;
use tokio_postgres_rustls::MakeRustlsConnect;
use uuid::Uuid;

type Result<T> = std::result::Result<T, Error>;

fn unavailable() -> Error {
    Error::Storage {
        message: "PostgreSQL identity backend unavailable or not activated".into(),
    }
}
fn malformed() -> Error {
    Error::Storage {
        message: "Invalid persisted identity data".into(),
    }
}
fn pg<T>(result: std::result::Result<T, postgres::Error>) -> Result<T> {
    result.map_err(|_| unavailable())
}
fn sqlite<T>(result: rusqlite::Result<T>) -> Result<T> {
    result.map_err(|_| unavailable())
}
fn time(value: String) -> Result<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(&value)
        .map(|d| d.with_timezone(&Utc))
        .map_err(|_| malformed())
}

// postgres::Client closes by running a synchronous runtime. Tokio threads
// must never destroy it directly, even when schema initialization fails.
struct BlockingClient(Option<Client>);
impl Drop for BlockingClient {
    fn drop(&mut self) {
        if let Some(client) = self.0.take() {
            if tokio::runtime::Handle::try_current().is_ok() {
                let _ = std::thread::spawn(move || drop(client));
            } else {
                drop(client);
            }
        }
    }
}

/// A source-bound, explicitly activated identity database. Never falls back to SQLite.
pub struct PostgresIdentityStore {
    client: Mutex<BlockingClient>,
    verified: AtomicBool,
}

const TABLES: [&str; 4] = ["users", "sessions", "role_bindings", "revocations"];
fn fence_sql(table: &str, action: &str) -> String {
    format!("CREATE TRIGGER _fp_identity_{table}_{} BEFORE {action} ON {table} BEGIN SELECT RAISE(ABORT, 'identity backend migrated to PostgreSQL'); END", action.to_ascii_lowercase())
}
fn verify_fence(source: &SqliteIdentityStore) -> Result<String> {
    let source_id: String = sqlite(source.conn.query_row(
        "SELECT source_id FROM _fp_identity_fence WHERE singleton=1",
        [],
        |r| r.get(0),
    ))?;
    Uuid::parse_str(&source_id).map_err(|_| malformed())?;
    for table in TABLES {
        for action in ["INSERT", "UPDATE", "DELETE"] {
            let name = format!("_fp_identity_{table}_{}", action.to_ascii_lowercase());
            let actual: Option<String> = sqlite(source.conn.query_row(
                "SELECT sql FROM sqlite_master WHERE type='trigger' AND name=?1 AND tbl_name=?2",
                rusqlite::params![name,table], |r| r.get(0),
            ).optional())?;
            if actual.as_deref() != Some(fence_sql(table, action).as_str()) {
                return Err(unavailable());
            }
        }
    }
    Ok(source_id)
}

impl PostgresIdentityStore {
    /// Certificate-verified TLS is mandatory. The connection starts inactive.
    pub fn connect_with_ca(dsn: &str, ca_der: &[Vec<u8>]) -> Result<Self> {
        let mut config: Config = dsn.parse().map_err(|_| unavailable())?;
        config.ssl_mode(postgres::config::SslMode::Require);
        config.connect_timeout(Duration::from_secs(10));
        let mut roots = rustls::RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        for cert in ca_der {
            roots
                .add(rustls::pki_types::CertificateDer::from(cert.clone()))
                .map_err(|_| unavailable())?;
        }
        let tls = rustls::ClientConfig::builder_with_provider(std::sync::Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .map_err(|_| unavailable())?
        .with_root_certificates(roots)
        .with_no_client_auth();
        let mut client = BlockingClient(Some(pg(config.connect(MakeRustlsConnect::new(tls)))?));
        let c = client.0.as_mut().ok_or_else(unavailable)?;
        let mut tx = pg(c.transaction())?;
        pg(tx.query_one("SELECT pg_advisory_xact_lock(4681729042)", &[]))?;
        pg(tx.batch_execute("
            CREATE TABLE IF NOT EXISTS fp_identity_state (
                singleton BOOLEAN PRIMARY KEY CHECK(singleton), source_id TEXT, active BOOLEAN NOT NULL DEFAULT FALSE
            );
            INSERT INTO fp_identity_state(singleton,active) VALUES(TRUE,FALSE) ON CONFLICT DO NOTHING;
            CREATE TABLE IF NOT EXISTS fp_identity_users (
                id TEXT PRIMARY KEY, username TEXT UNIQUE NOT NULL, email TEXT NOT NULL, status TEXT NOT NULL,
                password_hash TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS fp_identity_sessions (
                id TEXT PRIMARY KEY, user_id TEXT NOT NULL, tenant_id TEXT NOT NULL,
                created_at TEXT NOT NULL, expires_at TEXT NOT NULL, last_accessed_at TEXT NOT NULL,
                idle_timeout_seconds BIGINT NOT NULL, revoked BOOLEAN NOT NULL, revocation_reason TEXT
            );
            CREATE INDEX IF NOT EXISTS fp_identity_sessions_tenant ON fp_identity_sessions(tenant_id);
            CREATE INDEX IF NOT EXISTS fp_identity_sessions_user ON fp_identity_sessions(user_id);
            CREATE TABLE IF NOT EXISTS fp_identity_roles (
                id BIGSERIAL PRIMARY KEY, user_id TEXT NOT NULL, role_json TEXT NOT NULL, scope_json TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS fp_identity_roles_user ON fp_identity_roles(user_id);
            CREATE TABLE IF NOT EXISTS fp_identity_revocations (
                revocation_type TEXT NOT NULL, target_id TEXT NOT NULL, revoked_at TEXT NOT NULL, reason TEXT,
                PRIMARY KEY(revocation_type,target_id)
            );
        "))?;
        pg(tx.commit())?;
        Ok(Self {
            client: Mutex::new(client),
            verified: AtomicBool::new(false),
        })
    }

    fn with_client<T>(&self, f: impl FnOnce(&mut Client) -> Result<T>) -> Result<T> {
        let run = || {
            let mut client = self.client.lock().map_err(|_| unavailable())?;
            f(client.0.as_mut().ok_or_else(unavailable)?)
        };
        match tokio::runtime::Handle::try_current() {
            Ok(handle) if handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread => {
                tokio::task::block_in_place(run)
            }
            Ok(_) => Err(unavailable()),
            Err(_) => run(),
        }
    }

    // One lock orders all identity mutations and authentication decisions.
    // This deliberately favors correctness over concurrent throughput.
    fn active<T>(&self, f: impl FnOnce(&mut Transaction<'_>) -> Result<T>) -> Result<T> {
        if !self.verified.load(Ordering::Acquire) {
            return Err(unavailable());
        }
        self.with_client(|client| {
            let mut tx = pg(client.transaction())?;
            let active: bool = pg(pg(tx.query_one(
                "SELECT active FROM fp_identity_state WHERE singleton FOR UPDATE",
                &[],
            ))?
            .try_get(0))?;
            if !active {
                return Err(unavailable());
            }
            let result = f(&mut tx)?;
            pg(tx.commit())?;
            Ok(result)
        })
    }

    /// Verify the source fence and destination identity before API integration.
    pub fn verify_fenced_source(&self, source: &SqliteIdentityStore) -> Result<()> {
        self.verified.store(false, Ordering::Release);
        let source_id = verify_fence(source)?;
        self.with_client(|client| {
            let row = pg(client.query_one(
                "SELECT active,source_id FROM fp_identity_state WHERE singleton",
                &[],
            ))?;
            let active: bool = pg(row.try_get(0))?;
            let destination: Option<String> = pg(row.try_get(1))?;
            if !active || destination.as_deref() != Some(source_id.as_str()) {
                return Err(unavailable());
            }
            Ok(())
        })?;
        self.verified.store(true, Ordering::Release);
        Ok(())
    }

    /// Copy a quiesced SQLite source, fence it, then activate the destination.
    /// On a failed or ambiguous PG commit the source remains fenced.
    pub fn migrate_quiesced_sqlite(&self, source: &SqliteIdentityStore) -> Result<()> {
        self.migrate_with_hook(source, || Ok(()))
    }

    fn migrate_with_hook(
        &self,
        source: &SqliteIdentityStore,
        before_activation: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let snapshot = sqlite(rusqlite::Transaction::new_unchecked(
            &source.conn,
            TransactionBehavior::Exclusive,
        ))?;
        self.with_client(|client| {
            let mut tx = pg(client.transaction())?;
            let active: bool = pg(pg(tx.query_one(
                "SELECT active FROM fp_identity_state WHERE singleton FOR UPDATE", &[],
            ))?.try_get(0))?;
            if active { return Err(unavailable()); }
            let count: i64 = pg(pg(tx.query_one(
                "SELECT (SELECT count(*) FROM fp_identity_users)+(SELECT count(*) FROM fp_identity_sessions)+(SELECT count(*) FROM fp_identity_roles)+(SELECT count(*) FROM fp_identity_revocations)", &[],
            ))?.try_get(0))?;
            if count != 0 { return Err(unavailable()); }
            copy_source(source, &mut tx)?;
            sqlite(snapshot.execute_batch("CREATE TABLE IF NOT EXISTS _fp_identity_fence (
                singleton INTEGER PRIMARY KEY CHECK(singleton=1), source_id TEXT NOT NULL
            );"))?;
            sqlite(snapshot.execute("INSERT OR IGNORE INTO _fp_identity_fence VALUES(1,?1)", [Uuid::new_v4().to_string()]))?;
            for table in TABLES {
                for action in ["INSERT", "UPDATE", "DELETE"] {
                    sqlite(snapshot.execute_batch(&fence_sql(table, action).replacen(
                        "CREATE TRIGGER ", "CREATE TRIGGER IF NOT EXISTS ", 1,
                    )))?;
                }
            }
            let source_id = verify_fence(source)?;
            sqlite(snapshot.commit())?;
            before_activation()?;
            pg(tx.execute("UPDATE fp_identity_state SET active=TRUE,source_id=$1 WHERE singleton", &[&source_id]))?;
            pg(tx.commit())?;
            Ok(())
        })
    }

    pub fn create_user(&self, user: &User) -> Result<()> {
        user.validate()?;
        self.active(|tx| {
            let result = tx.execute(
                "INSERT INTO fp_identity_users(id,username,email,status,password_hash,created_at,updated_at)
                 VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT DO NOTHING",
                &[&user.id().to_string(), &user.username(), &user.email(), &user.status().to_string(),
                  &user.password_hash(), &user.created_at().to_rfc3339(), &user.updated_at().to_rfc3339()],
            );
            if pg(result)? != 1 { return Err(Error::Conflict { message: "User already exists".into() }); }
            Ok(())
        })
    }

    pub fn get_user(&self, id: UserId) -> Result<Option<User>> {
        self.active(|tx| get_user(tx, "id", &id.to_string()))
    }
    pub fn get_user_by_username(&self, name: &str) -> Result<Option<User>> {
        self.active(|tx| get_user(tx, "username", name))
    }

    pub fn save_session(&self, session: &Session) -> Result<()> {
        session.validate()?;
        self.active(|tx| {
            // Session identifiers are bearer credentials. Never resurrect an
            // existing session by replacing a revoked row.
            let count = pg(tx.execute(
                "INSERT INTO fp_identity_sessions(id,user_id,tenant_id,created_at,expires_at,last_accessed_at,idle_timeout_seconds,revoked,revocation_reason)
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9) ON CONFLICT DO NOTHING",
                &[&session.id().to_string(), &session.user_id().to_string(), &session.tenant_id().to_string(),
                  &session.created_at().to_rfc3339(), &session.expires_at().to_rfc3339(),
                  &session.last_accessed_at().to_rfc3339(), &session.idle_timeout_seconds(),
                  &session.is_revoked(), &session.revocation_reason()],
            ))?;
            if count != 1 { return Err(Error::Conflict { message: "Session already exists".into() }); }
            Ok(())
        })
    }
    pub fn get_session(&self, id: SessionId) -> Result<Option<Session>> {
        self.active(|tx| get_session(tx, id))
    }
    pub fn authenticate_session(&self, id: SessionId, now: DateTime<Utc>) -> Result<Session> {
        self.active(|tx| {
            let mut session = get_session(tx, id)?.ok_or_else(|| Error::Unauthorized {
                reason: "Session unavailable".into(),
            })?;
            if revoked(tx, &session)? {
                return Err(Error::SessionRevoked {
                    reason: "Session or its owner has been revoked".into(),
                });
            }
            if !get_user(tx, "id", &session.user_id().to_string())?
                .is_some_and(|u| u.status() == UserStatus::Active)
            {
                return Err(Error::Unauthorized {
                    reason: "Session user is unavailable".into(),
                });
            }
            session.validate_and_touch(now)?;
            pg(tx.execute(
                "UPDATE fp_identity_sessions SET last_accessed_at=$2 WHERE id=$1 AND NOT revoked",
                &[&id.to_string(), &now.to_rfc3339()],
            ))?;
            Ok(session)
        })
    }
    pub fn update_session_touch(&self, id: SessionId, now: DateTime<Utc>) -> Result<()> {
        self.active(|tx| {
            let session = get_session(tx, id)?.ok_or_else(|| Error::NotFound {
                resource: "Session".into(),
                id: id.to_string(),
            })?;
            if session.is_revoked() {
                return Err(Error::SessionRevoked {
                    reason: "Session revoked".into(),
                });
            }
            pg(tx.execute(
                "UPDATE fp_identity_sessions SET last_accessed_at=$2 WHERE id=$1",
                &[&id.to_string(), &now.to_rfc3339()],
            ))?;
            Ok(())
        })
    }
    pub fn revoke_session(&self, id: SessionId, reason: &str) -> Result<()> {
        self.active(|tx| {
            pg(tx.execute(
                "UPDATE fp_identity_sessions SET revoked=TRUE,revocation_reason=$2 WHERE id=$1",
                &[&id.to_string(), &reason],
            ))?;
            Ok(())
        })
    }
    pub fn list_tenant_sessions(&self, tenant: TenantId) -> Result<Vec<Session>> {
        self.active(|tx| pg(tx.query(
            "SELECT id,user_id,tenant_id,created_at,expires_at,last_accessed_at,idle_timeout_seconds,revoked,revocation_reason
             FROM fp_identity_sessions WHERE tenant_id=$1 ORDER BY id", &[&tenant.to_string()],
        ))?.into_iter().map(session_row).collect())
    }

    pub fn save_role_binding(&self, binding: &RoleBinding) -> Result<()> {
        let role = serde_json::to_string(&binding.role).map_err(|_| malformed())?;
        let scope = serde_json::to_string(&binding.scope).map_err(|_| malformed())?;
        self.active(|tx| {
            pg(tx.execute(
                "INSERT INTO fp_identity_roles(user_id,role_json,scope_json) VALUES($1,$2,$3)",
                &[&binding.user_id.to_string(), &role, &scope],
            ))?;
            Ok(())
        })
    }
    pub fn get_user_role_bindings(&self, user: UserId) -> Result<Vec<RoleBinding>> {
        self.active(|tx| bindings(tx, user))
    }
    pub fn record_revocation(&self, kind: &str, target: &str, reason: &str) -> Result<()> {
        self.active(|tx| {
            pg(tx.execute(
                "INSERT INTO fp_identity_revocations(revocation_type,target_id,revoked_at,reason) VALUES($1,$2,$3,$4)
                 ON CONFLICT(revocation_type,target_id) DO UPDATE SET revoked_at=EXCLUDED.revoked_at,reason=EXCLUDED.reason",
                &[&kind, &target, &Utc::now().to_rfc3339(), &reason],
            ))?;
            Ok(())
        })
    }
    pub fn is_revoked(&self, session: &Session) -> Result<bool> {
        self.active(|tx| revoked(tx, session))
    }
    pub fn list_users_for_tenant(&self, tenant: TenantId) -> Result<Vec<User>> {
        self.active(|tx| {
            let rows = pg(tx.query("SELECT id,username,email,status,password_hash,created_at,updated_at FROM fp_identity_users ORDER BY created_at,username", &[]))?;
            let mut users = Vec::new();
            for row in rows {
                let user = user_row(row)?;
                if bindings(tx, user.id())?.iter().any(|binding| match binding.scope {
                    Scope::Global => true,
                    Scope::Tenant { tenant_id } | Scope::Site { tenant_id, .. } => tenant_id == tenant,
                }) { users.push(user); }
            }
            Ok(users)
        })
    }
    pub fn delete_user_for_tenant(&self, tenant: TenantId, user: UserId) -> Result<bool> {
        self.active(|tx| {
            let rows = pg(tx.query("SELECT id,scope_json FROM fp_identity_roles WHERE user_id=$1", &[&user.to_string()]))?;
            let mut deleted = false;
            for row in rows {
                let id: i64 = pg(row.try_get(0))?;
                let json: String = pg(row.try_get(1))?;
                let scope: Scope = serde_json::from_str(&json).map_err(|_| malformed())?;
                if matches!(scope, Scope::Tenant { tenant_id } | Scope::Site { tenant_id, .. } if tenant_id == tenant) {
                    pg(tx.execute("DELETE FROM fp_identity_roles WHERE id=$1", &[&id]))?;
                    deleted = true;
                }
            }
            if !deleted { return Ok(false); }
            let remaining: i64 = pg(pg(tx.query_one("SELECT count(*) FROM fp_identity_roles WHERE user_id=$1", &[&user.to_string()]))?.try_get(0))?;
            if remaining == 0 {
                pg(tx.execute("DELETE FROM fp_identity_sessions WHERE user_id=$1", &[&user.to_string()]))?;
                pg(tx.execute("DELETE FROM fp_identity_users WHERE id=$1", &[&user.to_string()]))?;
            }
            Ok(true)
        })
    }
}

fn user_row(row: Row) -> Result<User> {
    let id: String = pg(row.try_get(0))?;
    let status: String = pg(row.try_get(3))?;
    User::from_persisted(
        UserId::from_str(&id).map_err(|_| malformed())?,
        pg(row.try_get(1))?,
        pg(row.try_get(2))?,
        UserStatus::from_str(&status).map_err(|_| malformed())?,
        pg(row.try_get(4))?,
        time(pg(row.try_get(5))?)?,
        time(pg(row.try_get(6))?)?,
    )
}

fn get_user(tx: &mut Transaction<'_>, column: &str, value: &str) -> Result<Option<User>> {
    // Column names are chosen exclusively by the two public lookup methods.
    let sql = match column {
        "id" => "SELECT id,username,email,status,password_hash,created_at,updated_at FROM fp_identity_users WHERE id=$1",
        "username" => "SELECT id,username,email,status,password_hash,created_at,updated_at FROM fp_identity_users WHERE username=$1",
        _ => return Err(malformed()),
    };
    pg(tx.query_opt(sql, &[&value]))?.map(user_row).transpose()
}

fn session_row(row: Row) -> Result<Session> {
    let id: String = pg(row.try_get(0))?;
    let user: String = pg(row.try_get(1))?;
    let tenant: String = pg(row.try_get(2))?;
    Session::from_persisted(
        SessionId::from_str(&id).map_err(|_| malformed())?,
        UserId::from_str(&user).map_err(|_| malformed())?,
        TenantId::from_str(&tenant).map_err(|_| malformed())?,
        time(pg(row.try_get(3))?)?,
        time(pg(row.try_get(4))?)?,
        time(pg(row.try_get(5))?)?,
        pg(row.try_get(6))?,
        pg(row.try_get(7))?,
        pg(row.try_get(8))?,
    )
}

fn get_session(tx: &mut Transaction<'_>, id: SessionId) -> Result<Option<Session>> {
    pg(tx.query_opt(
        "SELECT id,user_id,tenant_id,created_at,expires_at,last_accessed_at,idle_timeout_seconds,revoked,revocation_reason
         FROM fp_identity_sessions WHERE id=$1", &[&id.to_string()],
    ))?.map(session_row).transpose()
}

fn bindings(tx: &mut Transaction<'_>, user: UserId) -> Result<Vec<RoleBinding>> {
    let rows = pg(tx.query(
        "SELECT role_json,scope_json FROM fp_identity_roles WHERE user_id=$1 ORDER BY id",
        &[&user.to_string()],
    ))?;
    rows.into_iter()
        .map(|row| {
            let role: String = pg(row.try_get(0))?;
            let scope: String = pg(row.try_get(1))?;
            Ok(RoleBinding {
                user_id: user,
                role: serde_json::from_str(&role).map_err(|_| malformed())?,
                scope: serde_json::from_str(&scope).map_err(|_| malformed())?,
            })
        })
        .collect()
}

fn revoked(tx: &mut Transaction<'_>, session: &Session) -> Result<bool> {
    if session.is_revoked() {
        return Ok(true);
    }
    pg(pg(tx.query_one(
        "SELECT EXISTS(SELECT 1 FROM fp_identity_revocations
          WHERE (revocation_type='session' AND target_id=$1)
             OR (revocation_type='user' AND target_id=$2)
             OR (revocation_type='tenant' AND target_id=$3))",
        &[
            &session.id().to_string(),
            &session.user_id().to_string(),
            &session.tenant_id().to_string(),
        ],
    ))?
    .try_get(0))
}

fn copy_source(source: &SqliteIdentityStore, tx: &mut Transaction<'_>) -> Result<()> {
    {
        let mut stmt = sqlite(source.conn.prepare(
            "SELECT id,username,email,status,password_hash,created_at,updated_at FROM users",
        ))?;
        let mut rows = sqlite(stmt.query([]))?;
        while let Some(row) = sqlite(rows.next())? {
            let id: String = sqlite(row.get(0))?;
            let uid = UserId::from_str(&id).map_err(|_| malformed())?;
            if source.get_user(uid)?.is_none() {
                return Err(malformed());
            }
            let values: Vec<String> = (1..7).map(|i| sqlite(row.get(i))).collect::<Result<_>>()?;
            pg(tx.execute(
                "INSERT INTO fp_identity_users(id,username,email,status,password_hash,created_at,updated_at)
                 VALUES($1,$2,$3,$4,$5,$6,$7)",
                &[&id,&values[0],&values[1],&values[2],&values[3],&values[4],&values[5]],
            ))?;
        }
    }
    {
        let mut stmt = sqlite(source.conn.prepare(
            "SELECT id,user_id,tenant_id,created_at,expires_at,last_accessed_at,idle_timeout_seconds,revoked,revocation_reason FROM sessions",
        ))?;
        let mut rows = sqlite(stmt.query([]))?;
        while let Some(row) = sqlite(rows.next())? {
            let id: String = sqlite(row.get(0))?;
            let sid = SessionId::from_str(&id).map_err(|_| malformed())?;
            if source.get_session(sid)?.is_none() {
                return Err(malformed());
            }
            let values: Vec<String> = (1..6).map(|i| sqlite(row.get(i))).collect::<Result<_>>()?;
            let idle: i64 = sqlite(row.get(6))?;
            let revoked: i64 = sqlite(row.get(7))?;
            let reason: Option<String> = sqlite(row.get(8))?;
            pg(tx.execute(
                "INSERT INTO fp_identity_sessions(id,user_id,tenant_id,created_at,expires_at,last_accessed_at,idle_timeout_seconds,revoked,revocation_reason)
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
                &[&id,&values[0],&values[1],&values[2],&values[3],&values[4],&idle,&(revoked != 0),&reason],
            ))?;
        }
    }
    {
        let mut stmt = sqlite(
            source
                .conn
                .prepare("SELECT user_id,role_json,scope_json FROM role_bindings ORDER BY rowid"),
        )?;
        let mut rows = sqlite(stmt.query([]))?;
        while let Some(row) = sqlite(rows.next())? {
            let user: String = sqlite(row.get(0))?;
            UserId::from_str(&user).map_err(|_| malformed())?;
            let role: String = sqlite(row.get(1))?;
            let scope: String = sqlite(row.get(2))?;
            let _: crate::Role = serde_json::from_str(&role).map_err(|_| malformed())?;
            let _: Scope = serde_json::from_str(&scope).map_err(|_| malformed())?;
            pg(tx.execute(
                "INSERT INTO fp_identity_roles(user_id,role_json,scope_json) VALUES($1,$2,$3)",
                &[&user, &role, &scope],
            ))?;
        }
    }
    {
        let mut stmt = sqlite(
            source
                .conn
                .prepare("SELECT revocation_type,target_id,revoked_at,reason FROM revocations"),
        )?;
        let mut rows = sqlite(stmt.query([]))?;
        while let Some(row) = sqlite(rows.next())? {
            let kind: String = sqlite(row.get(0))?;
            let target: String = sqlite(row.get(1))?;
            let at: String = sqlite(row.get(2))?;
            let reason: Option<String> = sqlite(row.get(3))?;
            time(at.clone())?;
            pg(tx.execute("INSERT INTO fp_identity_revocations(revocation_type,target_id,revoked_at,reason) VALUES($1,$2,$3,$4)",
                &[&kind,&target,&at,&reason]))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unfenced_source_is_rejected() {
        let source = SqliteIdentityStore::in_memory().unwrap();
        assert!(verify_fence(&source).is_err());
    }

    #[test]
    #[ignore = "requires isolated TLS PostgreSQL fixture"]
    fn postgres_identity_recovers_after_fence() {
        let dsn = std::env::var("FP_S46_IDENTITY_RECOVERY_DSN").unwrap();
        let ca = std::fs::read(std::env::var("FP_S46_IDENTITY_PG_CA").unwrap()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let source = SqliteIdentityStore::open(dir.path().join("identity.sqlite")).unwrap();
        let user = User::new(
            "recovery-user".into(),
            "recovery@example.test".into(),
            "synthetic-hash".into(),
        )
        .unwrap();
        source.create_user(&user).unwrap();
        let store =
            PostgresIdentityStore::connect_with_ca(&dsn, std::slice::from_ref(&ca)).unwrap();
        assert!(store
            .migrate_with_hook(&source, || Err(unavailable()))
            .is_err());
        assert!(source.get_user(user.id()).unwrap().is_some());
        assert!(source
            .create_user(
                &User::new(
                    "other".into(),
                    "other@example.test".into(),
                    "synthetic-hash".into()
                )
                .unwrap()
            )
            .is_err());
        assert!(store.get_user(user.id()).is_err());
        drop(store);
        let reopened = PostgresIdentityStore::connect_with_ca(&dsn, &[ca]).unwrap();
        reopened.migrate_quiesced_sqlite(&source).unwrap();
        reopened.verify_fenced_source(&source).unwrap();
        assert_eq!(
            reopened.get_user(user.id()).unwrap().unwrap().username(),
            "recovery-user"
        );
    }
}

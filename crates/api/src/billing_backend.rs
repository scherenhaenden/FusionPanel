#![forbid(unsafe_code)]
//! One authoritative backend for billing and the reseller directory.
use super::AppState;
use fusionpanel_billing_postgres::{BillingPostgres, Error as PgError};
use fusionpanel_control_store::{
    billing::{BillingError, BillingPlan, Invoice, Subscription, UsageEvent},
    ControlStore, NewResellerSpec, ResellerRecord, StoreError, UpdateResellerSpec,
};
use postgres::{
    config::{Host, SslMode},
    Client, Config,
};
use postgres_native_tls::MakeTlsConnector;
use serde_json::Value;
use std::{
    path::Path,
    str::FromStr,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::Semaphore;
use uuid::Uuid;

#[derive(Debug, thiserror::Error)]
pub enum RepoError {
    #[error("invalid billing input")]
    Invalid,
    #[error("billing resource not found")]
    NotFound,
    #[error("billing conflict")]
    Conflict,
    #[error("billing backend unavailable")]
    Unavailable,
}

impl From<BillingError> for RepoError {
    fn from(e: BillingError) -> Self {
        match e {
            BillingError::Invalid => Self::Invalid,
            BillingError::NotFound => Self::NotFound,
            BillingError::Conflict => Self::Conflict,
            _ => Self::Unavailable,
        }
    }
}
impl From<PgError> for RepoError {
    fn from(e: PgError) -> Self {
        match e {
            PgError::Invalid => Self::Invalid,
            PgError::NotFound => Self::NotFound,
            PgError::Conflict => Self::Conflict,
            _ => Self::Unavailable,
        }
    }
}
impl From<StoreError> for RepoError {
    fn from(e: StoreError) -> Self {
        match e {
            StoreError::NotFound(_) => Self::NotFound,
            _ => Self::Unavailable,
        }
    }
}

#[derive(Clone)]
pub enum BillingBackend {
    Sqlite,
    Postgres(Arc<PgPool>),
}

pub struct PgPool {
    config: Config,
    tls: MakeTlsConnector,
    idle: Mutex<Vec<Client>>,
    permits: Arc<Semaphore>,
    #[cfg(test)]
    plaintext_fixture: bool,
}

// The synchronous postgres client owns a Tokio runtime. Dispose of idle
// clients on a blocking thread when the last application state is dropped.
impl Drop for PgPool {
    fn drop(&mut self) {
        let idle = std::mem::take(self.idle.get_mut().unwrap_or_else(|e| e.into_inner()));
        if idle.is_empty() {
            return;
        }
        if tokio::runtime::Handle::try_current().is_ok() {
            drop(tokio::task::spawn_blocking(move || drop(idle)));
        } else {
            drop(idle);
        }
    }
}

impl PgPool {
    fn connect(&self) -> Result<Client, RepoError> {
        #[cfg(test)]
        let result = if self.plaintext_fixture {
            self.config.connect(postgres::NoTls)
        } else {
            self.config.connect(self.tls.clone())
        };
        #[cfg(not(test))]
        let result = self.config.connect(self.tls.clone());
        let mut client = result.map_err(|_| RepoError::Unavailable)?;
        client
            .batch_execute("SET statement_timeout='30s'; SET lock_timeout='5s'")
            .map_err(|_| RepoError::Unavailable)?;
        Ok(client)
    }

    fn checkout(&self) -> Result<Client, RepoError> {
        let mut idle = self.idle.lock().map_err(|_| RepoError::Unavailable)?;
        while let Some(client) = idle.pop() {
            if !client.is_closed() {
                return Ok(client);
            }
        }
        drop(idle);
        self.connect()
    }

    fn release(&self, client: Client) {
        if !client.is_closed() {
            if let Ok(mut idle) = self.idle.lock() {
                idle.push(client);
            }
        }
    }
}

impl BillingBackend {
    /// Connect and validate the active cutover before serving requests.
    /// TLS is mandatory and uses platform roots plus the optional supplied CA.
    pub fn postgres(
        connection: &str,
        ca_pem: Option<&[u8]>,
        max_connections: usize,
    ) -> Result<Self, RepoError> {
        if !(1..=16).contains(&max_connections) {
            return Err(RepoError::Invalid);
        }
        let mut config = Config::from_str(connection).map_err(|_| RepoError::Invalid)?;
        if config.get_hosts().is_empty()
            || config
                .get_hosts()
                .iter()
                .any(|h| !matches!(h, Host::Tcp(name) if !name.is_empty()))
        {
            return Err(RepoError::Invalid);
        }
        config
            .ssl_mode(SslMode::Require)
            .connect_timeout(Duration::from_secs(5));
        let mut tls = native_tls::TlsConnector::builder();
        if let Some(pem) = ca_pem {
            tls.add_root_certificate(
                native_tls::Certificate::from_pem(pem).map_err(|_| RepoError::Invalid)?,
            );
        }
        let tls = MakeTlsConnector::new(tls.build().map_err(|_| RepoError::Unavailable)?);
        let pool = Arc::new(PgPool {
            config,
            tls,
            idle: Mutex::new(Vec::new()),
            permits: Arc::new(Semaphore::new(max_connections)),
            #[cfg(test)]
            plaintext_fixture: false,
        });
        let client = pool.connect()?;
        let mut repo = BillingPostgres::from_client(client);
        repo.validate_active().map_err(RepoError::from)?;
        Ok(Self::Postgres(pool))
    }

    #[cfg(test)]
    pub(crate) fn test_postgres(port: u16) -> Result<Self, RepoError> {
        let config = Config::from_str(&format!("host=127.0.0.1 port={port} user=fixture password=fixture dbname=fixture connect_timeout=5 sslmode=disable"))
            .map_err(|_| RepoError::Invalid)?;
        let tls = MakeTlsConnector::new(
            native_tls::TlsConnector::new().map_err(|_| RepoError::Unavailable)?,
        );
        let pool = Arc::new(PgPool {
            config,
            tls,
            idle: Mutex::new(Vec::new()),
            permits: Arc::new(Semaphore::new(2)),
            plaintext_fixture: true,
        });
        let client = pool.connect()?;
        let mut repo = BillingPostgres::from_client(client);
        repo.validate_active().map_err(RepoError::from)?;
        Ok(Self::Postgres(pool))
    }
}

pub fn legacy_is_fenced(path: &Path) -> Result<bool, RepoError> {
    fusionpanel_billing_postgres::migration::legacy_is_fenced(path).map_err(RepoError::from)
}

pub enum Repository<'a> {
    Sqlite(&'a mut ControlStore),
    Postgres(&'a mut BillingPostgres),
}

macro_rules! delegate {
    ($self:expr, $method:ident($($arg:expr),* $(,)?)) => {
        match $self {
            Repository::Sqlite(store) => store.$method($($arg),*).map_err(RepoError::from),
            Repository::Postgres(store) => store.$method($($arg),*).map_err(RepoError::from),
        }
    };
}

impl Repository<'_> {
    pub fn put_billing_plan(
        &mut self,
        t: Uuid,
        p: &BillingPlan,
        a: &str,
        n: i64,
    ) -> Result<(), RepoError> {
        delegate!(self, put_billing_plan(t, p, a, n))
    }
    pub fn subscribe_billing(
        &mut self,
        t: Uuid,
        r: Uuid,
        p: Uuid,
        a: &str,
        n: i64,
    ) -> Result<(), RepoError> {
        delegate!(self, subscribe_billing(t, r, p, a, n))
    }
    pub fn record_billing_usage(
        &mut self,
        t: Uuid,
        r: Uuid,
        e: &UsageEvent,
        a: &str,
        n: i64,
    ) -> Result<bool, RepoError> {
        delegate!(self, record_billing_usage(t, r, e, a, n))
    }
    pub fn sample_billing_usage(
        &mut self,
        t: Uuid,
        r: Uuid,
        n: i64,
        a: &str,
    ) -> Result<(), RepoError> {
        delegate!(self, sample_billing_usage(t, r, n, a))
    }
    pub fn generate_billing_invoice(
        &mut self,
        t: Uuid,
        r: Uuid,
        s: i64,
        e: i64,
        a: &str,
        n: i64,
    ) -> Result<Invoice, RepoError> {
        delegate!(self, generate_billing_invoice(t, r, s, e, a, n))
    }
    pub fn billing_invoice(&mut self, t: Uuid, i: Uuid) -> Result<Invoice, RepoError> {
        delegate!(self, billing_invoice(t, i))
    }
    pub fn billing_subscription(&mut self, t: Uuid, r: Uuid) -> Result<Subscription, RepoError> {
        delegate!(self, billing_subscription(t, r))
    }
    #[allow(clippy::too_many_arguments)]
    pub fn apply_billing_payment(
        &mut self,
        e: &str,
        d: &str,
        i: Uuid,
        a: u64,
        c: &str,
        p: bool,
        n: i64,
    ) -> Result<bool, RepoError> {
        delegate!(self, apply_billing_payment(e, d, i, a, c, p, n))
    }
    pub fn billing_sample_targets(&mut self, c: &str) -> Result<Vec<(Uuid, Uuid)>, RepoError> {
        delegate!(self, billing_sample_targets(c))
    }
    pub fn reconcile_due_billing(&mut self, n: i64) -> Result<usize, RepoError> {
        delegate!(self, reconcile_due_billing(n))
    }
    pub fn billing_audit_entries(&mut self, t: Uuid, r: Uuid) -> Result<Vec<Value>, RepoError> {
        delegate!(self, billing_audit_entries(t, r))
    }
    pub fn get_reseller(&mut self, t: Uuid, r: Uuid) -> Result<Option<ResellerRecord>, RepoError> {
        delegate!(self, get_reseller(t, r))
    }
    pub fn list_resellers(&mut self, t: Uuid) -> Result<Vec<ResellerRecord>, RepoError> {
        delegate!(self, list_resellers(t))
    }
    pub fn create_reseller(
        &mut self,
        t: Uuid,
        s: &NewResellerSpec,
        n: &str,
    ) -> Result<ResellerRecord, RepoError> {
        delegate!(self, create_reseller(t, s, n))
    }
    pub fn update_reseller(
        &mut self,
        t: Uuid,
        r: Uuid,
        s: &UpdateResellerSpec,
        n: &str,
    ) -> Result<Option<ResellerRecord>, RepoError> {
        if let Repository::Sqlite(store) = self {
            if s.status == "active" {
                match store.billing_subscription(t, r) {
                    Ok(sub) if sub.status == "suspended" => return Err(RepoError::Conflict),
                    Ok(_) | Err(BillingError::NotFound) => (),
                    Err(e) => return Err(e.into()),
                }
            }
        }
        delegate!(self, update_reseller(t, r, s, n))
    }
    pub fn delete_reseller(&mut self, t: Uuid, r: Uuid) -> Result<bool, RepoError> {
        match self {
            Repository::Sqlite(store) => {
                if store.reseller_has_children(t, r)? {
                    return Err(RepoError::Conflict);
                }
                match store.billing_subscription(t, r) {
                    Ok(_) => return Err(RepoError::Conflict),
                    Err(BillingError::NotFound) => (),
                    Err(e) => return Err(e.into()),
                }
                store.delete_reseller(t, r).map_err(RepoError::from)
            }
            Repository::Postgres(store) => store.delete_reseller(t, r).map_err(RepoError::from),
        }
    }
}

impl AppState {
    pub async fn with_billing<T, F>(&self, f: F) -> Result<T, RepoError>
    where
        T: Send + 'static,
        F: FnOnce(&mut Repository<'_>) -> Result<T, RepoError> + Send + 'static,
    {
        match &self.billing_backend {
            BillingBackend::Sqlite => {
                let mut store = self.control_store.lock().await;
                f(&mut Repository::Sqlite(&mut store))
            }
            BillingBackend::Postgres(pool) => {
                let pool = Arc::clone(pool);
                let permit = Arc::clone(&pool.permits)
                    .acquire_owned()
                    .await
                    .map_err(|_| RepoError::Unavailable)?;
                tokio::task::spawn_blocking(move || {
                    let _permit = permit;
                    let client = pool.checkout()?;
                    let mut repo = BillingPostgres::from_client(client);
                    let result = f(&mut Repository::Postgres(&mut repo));
                    // Return the connection after the operation has completed.
                    pool.release(repo.into_client());
                    result
                })
                .await
                .map_err(|_| RepoError::Unavailable)?
            }
        }
    }
}

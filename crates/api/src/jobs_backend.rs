//! Runtime selection for the job queue. PostgreSQL is opt-in and never falls
//! back to SQLite after a failed connection or an incomplete cutover.
#![forbid(unsafe_code)]

use fusionpanel_jobs::{
    Job, JobId, JobLogEntry, JobState, JobStore, JobStoreError, PostgresJobStore,
};
use serde_json::Value;
use std::path::Path;

type Result<T> = std::result::Result<T, JobStoreError>;

pub(super) enum ApiJobs {
    Sqlite(JobStore),
    Postgres(Box<PostgresJobStore>),
}

// The PostgreSQL client is synchronous. Hand the Tokio worker to the runtime
// during I/O. The API uses the multi-thread runtime.
fn pg_call<T>(f: impl FnOnce() -> Result<T>) -> Result<T> {
    match tokio::runtime::Handle::try_current() {
        Ok(handle) if handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread => {
            tokio::task::block_in_place(f)
        }
        Ok(_) => Err(JobStoreError::PostgresConfiguration(
            "multi-thread runtime required".into(),
        )),
        Err(_) => f(),
    }
}

macro_rules! dispatch {
    ($self:expr, $method:ident($($arg:expr),* $(,)?)) => {
        match $self {
            ApiJobs::Sqlite(store) => store.$method($($arg),*),
            ApiJobs::Postgres(store) => pg_call(|| store.$method($($arg),*)),
        }
    };
}

impl ApiJobs {
    pub(super) fn new(path: impl AsRef<Path>) -> Result<Self> {
        JobStore::new(path).map(Self::Sqlite)
    }

    #[cfg(test)]
    pub(super) fn in_memory() -> Result<Self> {
        JobStore::in_memory().map(Self::Sqlite)
    }

    /// Called on a blocking worker during startup. The source and destination
    /// must match the completed, fenced migration.
    pub(super) fn configured(path: &Path) -> Result<Self> {
        let dsn = std::env::var("FUSIONPANEL_JOB_POSTGRES_DSN").ok();
        let ca = std::env::var_os("FUSIONPANEL_JOB_POSTGRES_CA_DER");
        if dsn.is_none() && ca.is_none() {
            return Self::new(path);
        }
        let dsn =
            dsn.ok_or_else(|| JobStoreError::PostgresConfiguration("missing job DSN".into()))?;
        let roots = match ca {
            Some(path) => {
                let meta = std::fs::metadata(&path).map_err(|_| {
                    JobStoreError::PostgresConfiguration("cannot read job CA".into())
                })?;
                if !meta.is_file() || meta.len() > 1024 * 1024 {
                    return Err(JobStoreError::PostgresConfiguration(
                        "invalid job CA".into(),
                    ));
                }
                vec![std::fs::read(path).map_err(|_| {
                    JobStoreError::PostgresConfiguration("cannot read job CA".into())
                })?]
            }
            None => Vec::new(),
        };
        let source = JobStore::new(path)?;
        let pg = PostgresJobStore::connect_with_ca(&dsn, &roots)?;
        pg.verify_fenced_source(&source)?;
        Ok(Self::Postgres(Box::new(pg)))
    }

    pub(super) fn create(&self, kind: &str, payload: &Value) -> Result<JobId> {
        dispatch!(self, create(kind, payload))
    }
    pub(super) fn create_idempotent(
        &mut self,
        kind: &str,
        payload: &Value,
        key: &str,
        fingerprint: &Value,
    ) -> Result<(JobId, bool)> {
        dispatch!(self, create_idempotent(kind, payload, key, fingerprint))
    }
    pub(super) fn create_targeted_idempotent(
        &mut self,
        kind: &str,
        payload: &Value,
        key: &str,
        fingerprint: &Value,
        target: &str,
    ) -> Result<(JobId, bool)> {
        dispatch!(
            self,
            create_targeted_idempotent(kind, payload, key, fingerprint, target)
        )
    }
    pub(super) fn create_targeted_idempotent_with_id(
        &mut self,
        kind: &str,
        payload: &Value,
        key: &str,
        fingerprint: &Value,
        target: &str,
        id: &str,
    ) -> Result<(JobId, bool)> {
        dispatch!(
            self,
            create_targeted_idempotent_with_id(kind, payload, key, fingerprint, target, id)
        )
    }
    pub(super) fn get(&self, id: &JobId) -> Result<Job> {
        dispatch!(self, get(id))
    }
    pub(super) fn list(&self) -> Result<Vec<Job>> {
        dispatch!(self, list())
    }
    pub(super) fn succeeded_after(&self, cursor: i64, limit: u32) -> Result<Vec<(i64, Job)>> {
        dispatch!(self, succeeded_after(cursor, limit))
    }
    pub(super) fn claim(&mut self, worker: &str) -> Result<Option<Job>> {
        dispatch!(self, claim(worker))
    }
    pub(super) fn transition_for_worker_fenced(
        &mut self,
        id: &JobId,
        worker: &str,
        epoch: Option<u64>,
        next: JobState,
        error: Option<String>,
    ) -> Result<()> {
        match self {
            Self::Sqlite(store) => {
                store.transition_for_worker_fenced(id, worker, epoch, next, error)
            }
            Self::Postgres(store) => {
                let epoch = epoch.ok_or(JobStoreError::ReconciliationRequired)?;
                pg_call(|| store.transition_for_worker_fenced(id, worker, epoch, next, error))
            }
        }
    }
    pub(super) fn append_log_fenced(
        &mut self,
        id: &JobId,
        worker: &str,
        epoch: Option<u64>,
        stream: &str,
        text: &str,
    ) -> Result<()> {
        match self {
            Self::Sqlite(store) => store.append_log(id, worker, stream, text),
            Self::Postgres(store) => {
                let epoch = epoch.ok_or(JobStoreError::ReconciliationRequired)?;
                pg_call(|| store.append_log_fenced(id, worker, epoch, stream, text))
            }
        }
    }
    pub(super) fn list_logs(&self, id: &JobId) -> Result<Vec<JobLogEntry>> {
        dispatch!(self, list_logs(id))
    }
    pub(super) fn get_target_node(&self, id: &JobId) -> Result<Option<String>> {
        dispatch!(self, get_target_node(id))
    }
    pub(super) fn reconcile_and_retry(
        &mut self,
        id: &JobId,
        reconciled: bool,
        retry: bool,
    ) -> Result<Job> {
        dispatch!(self, reconcile_and_retry(id, reconciled, retry))
    }
    #[cfg(test)]
    pub(super) fn transition_for_worker(
        &mut self,
        id: &JobId,
        worker: &str,
        next: JobState,
        error: Option<String>,
    ) -> Result<()> {
        match self {
            Self::Sqlite(store) => store.transition_for_worker(id, worker, next, error),
            Self::Postgres(_) => Err(JobStoreError::ReconciliationRequired),
        }
    }
}

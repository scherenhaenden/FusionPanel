//! Runtime selection for identity. Incomplete PostgreSQL configuration fails startup.
#![forbid(unsafe_code)]

use identity::{IdentityBackend, PostgresIdentityStore, SqliteIdentityStore};
use std::{ffi::OsString, path::Path, sync::Arc};
use tokio::sync::Mutex;

pub(super) fn configured(path: &Path) -> Result<Arc<Mutex<dyn IdentityBackend>>, &'static str> {
    configured_with(
        path,
        std::env::var_os("FUSIONPANEL_IDENTITY_POSTGRES_DSN"),
        std::env::var_os("FUSIONPANEL_IDENTITY_POSTGRES_CA_DER"),
    )
}

fn configured_with(
    path: &Path,
    dsn: Option<OsString>,
    ca: Option<OsString>,
) -> Result<Arc<Mutex<dyn IdentityBackend>>, &'static str> {
    if dsn.is_none() && ca.is_none() {
        let sqlite = SqliteIdentityStore::open(path).map_err(|_| "cannot open identity store")?;
        if sqlite
            .has_postgres_fence()
            .map_err(|_| "cannot inspect identity fence")?
        {
            return Err("identity source was migrated; PostgreSQL configuration is required");
        }
        return Ok(Arc::new(Mutex::new(sqlite)));
    }
    let dsn = dsn
        .ok_or("PostgreSQL identity DSN is required")?
        .into_string()
        .map_err(|_| "invalid PostgreSQL identity DSN")?;
    let ca = match ca {
        Some(path) => {
            let metadata = std::fs::metadata(&path).map_err(|_| "cannot read identity CA")?;
            if !metadata.is_file() || metadata.len() > 1024 * 1024 {
                return Err("invalid identity CA");
            }
            vec![std::fs::read(path).map_err(|_| "cannot read identity CA")?]
        }
        None => Vec::new(),
    };
    // Verify the exact original fenced source before returning an active backend.
    if !path.is_file() {
        return Err("identity source must be an existing SQLite file");
    }
    let source = SqliteIdentityStore::open(path).map_err(|_| "cannot open identity source")?;
    let postgres = PostgresIdentityStore::connect_with_ca(&dsn, &ca)
        .map_err(|_| "cannot connect to identity backend with verified TLS")?;
    postgres
        .verify_fenced_source(&source)
        .map_err(|_| "identity source is not fenced to this PostgreSQL backend")?;
    Ok(Arc::new(Mutex::new(postgres)))
}

#[cfg(test)]
mod live_tests;

#[cfg(test)]
mod configuration_tests {
    use super::*;

    #[test]
    fn sqlite_is_default_and_incomplete_postgres_configuration_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("identity.sqlite");
        assert!(configured_with(&path, None, None).is_ok());
        assert!(configured_with(&path, None, Some("missing-ca.der".into())).is_err());
        assert!(configured_with(&path, Some("invalid dsn".into()), None).is_err());
    }
}

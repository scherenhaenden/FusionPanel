//! Explicit PostgreSQL cron activation. Never fall back after a source fence.
#![forbid(unsafe_code)]
use fusionpanel_control_store::{ControlStore, PostgresControlStore};
use uuid::Uuid;

pub(super) fn configure(store: &mut ControlStore) -> Result<(), &'static str> {
    let enabled = std::env::var_os("FUSIONPANEL_POSTGRES_CRON");
    if enabled.is_none() {
        if store
            .cron_fenced()
            .map_err(|_| "cannot inspect cron fence")?
        {
            return Err("cron is fenced; PostgreSQL cron configuration is required");
        }
        return Ok(());
    }
    if enabled.as_deref() != Some(std::ffi::OsStr::new("1")) {
        return Err("FUSIONPANEL_POSTGRES_CRON must be 1 when set");
    }
    let dsn =
        std::env::var("FUSIONPANEL_CRON_POSTGRES_DSN").map_err(|_| "PostgreSQL DSN required")?;
    let source = std::env::var("FUSIONPANEL_CRON_POSTGRES_SOURCE_ID")
        .ok()
        .and_then(|s| Uuid::parse_str(&s).ok())
        .filter(|id| !id.is_nil())
        .ok_or("PostgreSQL source ID required")?;
    let ca = match std::env::var_os("FUSIONPANEL_CRON_POSTGRES_CA_DER") {
        Some(path) => {
            let meta = std::fs::metadata(&path).map_err(|_| "cannot read PostgreSQL CA")?;
            if !meta.is_file() || meta.len() > 1024 * 1024 {
                return Err("invalid PostgreSQL CA");
            }
            vec![std::fs::read(path).map_err(|_| "cannot read PostgreSQL CA")?]
        }
        None => Vec::new(),
    };
    let pg = PostgresControlStore::connect_with_ca(&dsn, source, &ca)
        .map_err(|_| "cannot connect to PostgreSQL cron backend with verified TLS")?;
    store
        .enable_postgres_cron(pg)
        .map_err(|_| "cron source is not safely activated")
}

//! Explicit offline SQLite-to-PostgreSQL job queue cutover.
#![forbid(unsafe_code)]

use fusionpanel_jobs::{JobStore, PostgresJobStore};
use std::path::PathBuf;

fn run() -> Result<(), &'static str> {
    let mut args = std::env::args_os().skip(1);
    let mut sqlite = None;
    let mut mode = None;
    while let Some(arg) = args.next() {
        if arg == "--sqlite" && sqlite.is_none() {
            sqlite = Some(PathBuf::from(args.next().ok_or("missing SQLite path")?));
        } else if arg == "--confirm-offline-cutover" && mode.is_none() {
            mode = Some(false);
        } else if arg == "--confirm-online-cutover" && mode.is_none() {
            mode = Some(true);
        } else {
            return Err("invalid arguments");
        }
    }
    let path = sqlite.ok_or("--sqlite PATH is required")?;
    let online = mode.ok_or("an explicit cutover confirmation is required")?;
    if !path.is_file() {
        return Err("SQLite source must already exist");
    }
    let dsn = std::env::var("FP_JOBS_PG_DSN").map_err(|_| "FP_JOBS_PG_DSN is required")?;
    let ca = std::env::var_os("FP_JOBS_PG_CA_DER")
        .map(std::fs::read)
        .transpose()
        .map_err(|_| "cannot read PostgreSQL CA file")?
        .into_iter()
        .collect::<Vec<_>>();
    let mut source = JobStore::new(path).map_err(|_| "cannot open SQLite source")?;
    let destination =
        PostgresJobStore::connect_with_ca(&dsn, &ca).map_err(|_| "cannot connect to PostgreSQL")?;
    let migration = if online {
        destination.migrate_online_sqlite(&mut source)
    } else {
        destination.migrate_quiesced_sqlite(&mut source)
    };
    migration.map_err(|_| "cutover failed; inspect both backends before retrying")?;
    destination
        .verify_fenced_source(&source)
        .map_err(|_| "cutover verification failed; inspect both backends")?;
    Ok(())
}

fn main() {
    match run() {
        Ok(()) => println!("Job queue cutover completed and verified."),
        Err(message) => {
            eprintln!("{message}");
            eprintln!("Usage: fusionpanel-jobs-migrate --sqlite PATH [--confirm-offline-cutover | --confirm-online-cutover]");
            std::process::exit(1);
        }
    }
}

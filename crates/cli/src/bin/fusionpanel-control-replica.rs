#![forbid(unsafe_code)]
//! Operator tool for the resource-only SQLite to PostgreSQL replica.
use clap::{Parser, Subcommand};
use fusionpanel_control_store::{PostgresControlStore, SqliteReplication};
use std::path::PathBuf;

#[derive(Parser)]
#[command(about = "Manage the control resource replica")]
struct Args {
    /// Existing SQLite control database
    #[arg(long)]
    sqlite: PathBuf,
    /// Optional private PostgreSQL CA certificate in DER format
    #[arg(long)]
    ca_der: Option<PathBuf>,
    #[command(subcommand)]
    command: Action,
}
#[derive(Subcommand)]
enum Action {
    /// Install change capture and create the initial PostgreSQL snapshot
    Snapshot,
    /// Replay one batch of up to 1000 captured changes
    Sync,
    /// Fence SQLite resource writes and activate PostgreSQL resource writes
    ActivateResources {
        #[arg(long)]
        confirm_resource_only_cutover: bool,
    },
    /// Fence SQLite website lifecycle data and activate PostgreSQL
    ActivateWebsites {
        #[arg(long)]
        confirm_websites_cutover: bool,
    },
    /// Fence SQLite cron data and activate the PostgreSQL cron repository
    ActivateCron {
        #[arg(long)]
        confirm_cron_cutover: bool,
    },
    /// Fence SQLite databases and activate the PostgreSQL database repository
    ActivateDatabases {
        #[arg(long)]
        confirm_databases_cutover: bool,
    },
    /// Fence SQLite nodes and activate the PostgreSQL node registry
    ActivateNodes {
        #[arg(long)]
        confirm_node_cutover: bool,
    },
}

fn run(args: Args) -> Result<(), &'static str> {
    if !args.sqlite.is_file() {
        return Err("existing SQLite database required");
    }
    if matches!(
        args.command,
        Action::ActivateResources {
            confirm_resource_only_cutover: false
        }
    ) {
        return Err("explicit resource-only cutover confirmation required");
    }
    if matches!(
        args.command,
        Action::ActivateDatabases {
            confirm_databases_cutover: false
        }
    ) {
        return Err("explicit databases cutover confirmation required");
    }
    if matches!(
        args.command,
        Action::ActivateNodes {
            confirm_node_cutover: false
        }
    ) {
        return Err("explicit node cutover confirmation required");
    }
    if matches!(
        args.command,
        Action::ActivateCron {
            confirm_cron_cutover: false
        }
    ) {
        return Err("explicit cron cutover confirmation required");
    }
    if matches!(
        args.command,
        Action::ActivateWebsites {
            confirm_websites_cutover: false
        }
    ) {
        return Err("explicit websites cutover confirmation required");
    }
    let dsn = std::env::var("FUSIONPANEL_POSTGRES_DSN")
        .map_err(|_| "PostgreSQL DSN environment variable required")?;
    let ca = match args.ca_der {
        Some(path) => {
            let meta = std::fs::metadata(&path).map_err(|_| "cannot read CA certificate")?;
            if !meta.is_file() || meta.len() > 1024 * 1024 {
                return Err("invalid CA certificate file");
            }
            vec![std::fs::read(path).map_err(|_| "cannot read CA certificate")?]
        }
        None => Vec::new(),
    };
    // Opening installs capture if needed. A failed target connection can leave
    // capture installed, which is safe to resume with the same source.
    let mut source = SqliteReplication::open(&args.sqlite)
        .map_err(|_| "cannot open SQLite replication source")?;
    let mut target = PostgresControlStore::connect_with_ca(&dsn, source.source_id(), &ca)
        .map_err(|_| "cannot connect to PostgreSQL with verified TLS")?;
    match args.command {
        Action::Snapshot | Action::Sync => {
            let progress = if matches!(args.command, Action::Snapshot) {
                source.snapshot(&mut target)
            } else {
                source.sync(&mut target)
            }
            .map_err(|_| "replication failed; inspect source and target state")?;
            println!(
                "source={} sequence={} changes={} caught_up={}",
                progress.source_id, progress.sequence, progress.changes, progress.caught_up
            );
        }
        Action::ActivateWebsites { .. } => {
            source.activate_websites(&mut target).map_err(|_| {
                "website activation failed; inspect the SQLite fence and PostgreSQL state"
            })?;
            println!("source={} websites activated; configure all API instances before resuming website operations", source.source_id());
        }
        Action::ActivateCron { .. } => {
            source.activate_cron(&mut target).map_err(|_| {
                "cron activation failed; inspect the SQLite fence and PostgreSQL state"
            })?;
            println!("source={} cron activated; configure all API instances before resuming cron operations", source.source_id());
        }
        Action::ActivateDatabases { .. } => {
            source.activate_databases(&mut target).map_err(|_| {
                "database activation failed; inspect the SQLite fence and PostgreSQL state"
            })?;
            println!("source={} databases activated; configure all API instances before resuming database operations", source.source_id());
        }
        Action::ActivateNodes { .. } => {
            source.activate_nodes(&mut target).map_err(|_| {
                "node activation failed; inspect the SQLite fence and PostgreSQL state"
            })?;
            println!("node registry activated; configure all API instances before resuming node operations");
        }
        Action::ActivateResources { .. } => {
            source.activate_resources(&mut target).map_err(|_| {
                "resource activation failed; inspect the SQLite fence and PostgreSQL state"
            })?;
            println!("resource backend activated; other repositories remain SQLite-only");
        }
    }
    Ok(())
}
fn main() {
    if let Err(message) = run(Args::parse()) {
        eprintln!("{message}");
        std::process::exit(1);
    }
}

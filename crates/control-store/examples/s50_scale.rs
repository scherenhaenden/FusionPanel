//! Bounded real SQLite control-store benchmark. No network or host services.
#![forbid(unsafe_code)]
use fusionpanel_control_store::{ControlStore, OwnershipMode};
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use std::time::Instant;
use uuid::Uuid;

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("fp-s50-scale-{}", Uuid::new_v4()));
        fs::create_dir(&path).expect("create isolated benchmark directory");
        Self(path)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        if let Err(e) = fs::remove_dir_all(&self.0) {
            eprintln!("benchmark cleanup failed: {e}");
        }
    }
}

fn distribution(mut micros: Vec<u64>) -> Value {
    micros.sort_unstable();
    let n = micros.len();
    json!({"samples": n, "p50_us": micros[(n - 1) / 2],
        "p95_us": micros[((n * 95).div_ceil(100) - 1).min(n - 1)],
        "max_us": micros[n - 1]})
}

fn measure(tenants: u64) -> Value {
    const PER_TENANT: u64 = 20;
    const ROUNDS: u64 = 3;
    let scratch = Scratch::new();
    let db = scratch.0.join("control.sqlite");
    let mut store = ControlStore::new(&db).expect("open control store");
    let start = Instant::now();
    for tenant in 1..=tenants {
        for resource in 1..=PER_TENANT {
            let id = Uuid::from_u128(((tenant as u128) << 64) | resource as u128);
            store
                .create_resource(
                    Uuid::from_u128(tenant as u128),
                    id,
                    OwnershipMode::TenantOwned,
                    json!({"kind":"fixture", "ordinal": resource,
                "description":"synthetic scale fixture"}),
                )
                .expect("insert resource");
        }
    }
    let insert_us = start.elapsed().as_micros().max(1) as u64;
    drop(store);
    // Reopen to verify persisted state before measuring the indexed tenant list.
    let store = ControlStore::new(&db).expect("reopen control store");
    for tenant in 1..=tenants {
        let records = store
            .list_tenant_resources(Uuid::from_u128(tenant as u128))
            .unwrap();
        assert_eq!(records.len(), PER_TENANT as usize);
        assert!(records
            .iter()
            .all(|r| r.tenant_id == Uuid::from_u128(tenant as u128)));
    }
    let mut latencies = Vec::new();
    for _ in 0..ROUNDS {
        for tenant in 1..=tenants {
            let id = Uuid::from_u128(tenant as u128);
            let start = Instant::now();
            let records = store.list_tenant_resources(id).expect("list tenant");
            let elapsed = start.elapsed().as_micros() as u64;
            assert_eq!(records.len(), PER_TENANT as usize);
            assert!(records.iter().all(|r| r.tenant_id == id));
            latencies.push(elapsed);
        }
    }
    let db_bytes = fs::metadata(&db).unwrap().len();
    drop(store);
    json!({"tenants": tenants, "resources_per_tenant": PER_TENANT,
        "resources": tenants * PER_TENANT, "insert_us": insert_us,
        "inserts_per_second": (tenants * PER_TENANT) as f64 * 1_000_000.0 / insert_us as f64,
        "list_rounds": ROUNDS, "warm_list_latency": distribution(latencies),
        "database_bytes_before_close": db_bytes, "persistence_and_scope_verified": true})
}

fn main() {
    let levels: Vec<Value> = [10, 100, 500].into_iter().map(measure).collect();
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "schema": 1, "scope": "single-process SQLite ControlStore",
            "levels": levels, "status": "pass"
        }))
        .unwrap()
    );
}

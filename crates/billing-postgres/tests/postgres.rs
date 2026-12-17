#![forbid(unsafe_code)]

use fusionpanel_billing_postgres::migration::{legacy_is_fenced, migrate_offline};
use fusionpanel_billing_postgres::{BillingPostgres, Error};
use fusionpanel_control_store::billing::{BillingPlan, Meter, UsageEvent};
use fusionpanel_control_store::{ControlStore, NewResellerSpec, UpdateResellerSpec};
use postgres::{Client, NoTls};
use std::collections::BTreeMap;
use std::sync::{Arc, Barrier};
use uuid::Uuid;

struct Scratch(std::path::PathBuf);
impl Scratch {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("fp-billing-migration-{}", Uuid::new_v4()));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// Only a disposable loopback PostgreSQL service can be reached by this test.
fn connect() -> Client {
    let port: u16 = std::env::var("FUSIONPANEL_BILLING_TEST_PORT")
        .expect("disposable PostgreSQL port required")
        .parse()
        .expect("invalid port");
    Client::connect(
        &format!("host=127.0.0.1 port={port} user=fixture password=fixture dbname=fixture connect_timeout=5"),
        NoTls,
    ).expect("disposable PostgreSQL unavailable")
}

#[test]
#[ignore = "requires disposable loopback PostgreSQL"]
fn real_ledger_concurrency_and_recovery() {
    let scratch = Scratch::new();
    let source = scratch.0.join("control.sqlite");
    let tenant = Uuid::new_v4();
    let mut legacy = ControlStore::new(&source).unwrap();
    let reseller = legacy
        .create_reseller(
            tenant,
            &NewResellerSpec {
                parent_reseller_id: None,
                name: "Fixture".into(),
                contact_email: "fixture@example.test".into(),
                max_sites: 10,
                max_databases: 10,
                disk_gb: 10,
                bandwidth_gb: 10,
            },
            "now",
        )
        .unwrap()
        .id;
    legacy
        .update_reseller(
            tenant,
            reseller,
            &UpdateResellerSpec {
                name: "Fixture".into(),
                contact_email: "fixture@example.test".into(),
                max_sites: 10,
                max_databases: 10,
                disk_gb: 10,
                bandwidth_gb: 10,
                used_sites: Some(3),
                used_databases: None,
                used_disk_gb: None,
                used_bandwidth_gb: None,
                status: "active".into(),
            },
            "now",
        )
        .unwrap();
    let plan = BillingPlan {
        id: Uuid::new_v4(),
        name: "Fixture".into(),
        currency: "EUR".into(),
        grace_seconds: 10,
        rates: BTreeMap::from([(Meter::Sites, 10)]),
    };
    legacy.put_billing_plan(tenant, &plan, "admin", 0).unwrap();
    legacy
        .subscribe_billing(tenant, reseller, plan.id, "admin", 0)
        .unwrap();
    legacy
        .record_billing_usage(
            tenant,
            reseller,
            &UsageEvent {
                source_key: "historic:1".into(),
                meter: Meter::Sites,
                quantity: 1,
                occurred: 86400,
            },
            "meter",
            86400,
        )
        .unwrap();
    let historic = legacy
        .generate_billing_invoice(tenant, reseller, 86400, 86401, "scheduler", 86401)
        .unwrap();
    let historical_digest = "b".repeat(64);
    legacy
        .apply_billing_payment(
            "historic:paid",
            &historical_digest,
            historic.id,
            10,
            "EUR",
            true,
            86401,
        )
        .unwrap();
    drop(legacy);
    let mut client = connect();
    assert!(!legacy_is_fenced(&source).unwrap());
    let checksum = migrate_offline(&mut client, &source).unwrap();
    assert_eq!(migrate_offline(&mut client, &source).unwrap(), checksum);
    assert!(legacy_is_fenced(&source).unwrap());
    let sqlite = rusqlite::Connection::open(&source).unwrap();
    assert!(sqlite
        .execute("UPDATE resellers SET status='active'", [])
        .is_err());
    assert!(sqlite
        .execute("DELETE FROM billing_subscriptions", [])
        .is_err());
    drop(sqlite);
    let mut repo = BillingPostgres::from_client(client);
    assert_eq!(
        repo.billing_invoice(tenant, historic.id).unwrap().status,
        "paid"
    );
    assert!(!repo
        .apply_billing_payment(
            "historic:paid",
            &historical_digest,
            historic.id,
            10,
            "EUR",
            true,
            86401
        )
        .unwrap());
    assert_eq!(
        repo.get_reseller(tenant, reseller).unwrap().unwrap().name,
        "Fixture"
    );
    assert!(matches!(
        repo.subscribe_billing(Uuid::new_v4(), reseller, plan.id, "admin", 0),
        Err(Error::NotFound)
    ));
    let event = UsageEvent {
        source_key: "meter:1".into(),
        meter: Meter::Sites,
        quantity: 2,
        occurred: 20,
    };
    let barrier = Arc::new(Barrier::new(2));
    let handles: Vec<_> = (0..2)
        .map(|_| {
            let barrier = Arc::clone(&barrier);
            let event = event.clone();
            std::thread::spawn(move || {
                let mut repo = BillingPostgres::from_client(connect());
                barrier.wait();
                repo.record_billing_usage(tenant, reseller, &event, "meter", 30)
                    .unwrap()
            })
        })
        .collect();
    let inserted = handles
        .into_iter()
        .map(|h| h.join().unwrap() as usize)
        .sum::<usize>();
    assert_eq!(inserted, 1);
    let mut conflicting = event.clone();
    conflicting.quantity = 9;
    assert!(matches!(
        repo.record_billing_usage(tenant, reseller, &conflicting, "meter", 30),
        Err(Error::Conflict)
    ));
    repo.sample_billing_usage(tenant, reseller, 30, "scheduler")
        .unwrap();
    repo.sample_billing_usage(tenant, reseller, 40, "scheduler")
        .unwrap();
    let invoice = repo
        .generate_billing_invoice(tenant, reseller, 0, 86400, "scheduler", 86400)
        .unwrap();
    assert_eq!(invoice.total, 50);
    assert_eq!(
        repo.generate_billing_invoice(tenant, reseller, 0, 86400, "scheduler", 86400)
            .unwrap()
            .id,
        invoice.id
    );
    assert!(matches!(
        repo.generate_billing_invoice(tenant, reseller, 1, 86400, "scheduler", 86400),
        Err(Error::Conflict)
    ));
    assert!(matches!(
        repo.billing_invoice(Uuid::new_v4(), invoice.id),
        Err(Error::NotFound)
    ));
    conflicting.source_key = "meter:2".into();
    assert!(matches!(
        repo.record_billing_usage(tenant, reseller, &conflicting, "meter", 86400),
        Err(Error::Conflict)
    ));
    let digest = "a".repeat(64);
    assert!(repo
        .apply_billing_payment("failed:1", &digest, invoice.id, 50, "EUR", false, 86400)
        .unwrap());
    assert!(!repo
        .apply_billing_payment("failed:1", &digest, invoice.id, 50, "EUR", false, 86400)
        .unwrap());
    assert_eq!(repo.reconcile_due_billing(86410).unwrap(), 1);
    assert_eq!(
        repo.get_reseller(tenant, reseller).unwrap().unwrap().status,
        "suspended"
    );
    let update = UpdateResellerSpec {
        name: "Fixture".into(),
        contact_email: "fixture@example.test".into(),
        max_sites: 10,
        max_databases: 10,
        disk_gb: 10,
        bandwidth_gb: 10,
        used_sites: None,
        used_databases: None,
        used_disk_gb: None,
        used_bandwidth_gb: None,
        status: "active".into(),
    };
    assert!(matches!(
        repo.update_reseller(tenant, reseller, &update, "now"),
        Err(Error::Conflict)
    ));
    assert!(matches!(
        repo.delete_reseller(tenant, reseller),
        Err(Error::Conflict)
    ));
    assert!(matches!(
        repo.apply_billing_payment("paid:1", &digest, invoice.id, 49, "EUR", true, 86411),
        Err(Error::Conflict)
    ));
    assert!(repo
        .apply_billing_payment("paid:1", &digest, invoice.id, 50, "EUR", true, 86411)
        .unwrap());
    drop(repo);
    let mut reopened = BillingPostgres::from_client(connect());
    assert_eq!(
        reopened.billing_invoice(tenant, invoice.id).unwrap().status,
        "paid"
    );
    assert_eq!(
        reopened
            .get_reseller(tenant, reseller)
            .unwrap()
            .unwrap()
            .status,
        "active"
    );
    assert!(!reopened
        .billing_audit_entries(tenant, reseller)
        .unwrap()
        .is_empty());
}

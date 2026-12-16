use fusionpanel_billing_postgres::{BillingPostgres, Error};
use fusionpanel_control_store::billing::{BillingPlan, Meter, UsageEvent};
use postgres::{Client, NoTls};
use std::collections::BTreeMap;
use std::sync::{Arc, Barrier};
use uuid::Uuid;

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
    let mut repo = BillingPostgres::from_client(connect());
    repo.initialize_schema().unwrap();
    let tenant = Uuid::new_v4();
    let reseller = Uuid::new_v4();
    let plan = BillingPlan {
        id: Uuid::new_v4(),
        name: "Fixture".into(),
        currency: "EUR".into(),
        grace_seconds: 10,
        rates: BTreeMap::from([(Meter::Sites, 10)]),
    };
    repo.register_reseller(tenant, reseller, 3, 0, 0).unwrap();
    repo.put_billing_plan(tenant, &plan, "admin", 0).unwrap();
    repo.subscribe_billing(tenant, reseller, plan.id, "admin", 0)
        .unwrap();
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
        repo.reseller_billing_status(tenant, reseller).unwrap(),
        "suspended"
    );
    let mut direct = connect();
    assert!(direct
        .execute(
            "UPDATE fp_billing_v1.resellers SET status='active' WHERE tenant=$1 AND id=$2",
            &[&tenant, &reseller],
        )
        .is_err());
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
        reopened.reseller_billing_status(tenant, reseller).unwrap(),
        "active"
    );
    assert!(!reopened
        .billing_audit_entries(tenant, reseller)
        .unwrap()
        .is_empty());
}

use super::*;
use axum::{body::Body, http::Request as HttpRequest};
use fusionpanel_control_store::{ControlStore, NewResellerSpec, OwnershipMode};
use fusionpanel_jobs::JobStore;
use http_body_util::BodyExt;
use identity::SqliteIdentityStore;
use std::sync::Arc;
use tokio::sync::Mutex;
use tower::ServiceExt;

const TOKEN: &str = "billing-cycle-test-admin";
const SECRET: &[u8] = b"billing-cycle-test-secret-0123456789";

fn state() -> AppState {
    AppState {
        billing_backend: crate::billing_backend::BillingBackend::Sqlite,
        admin_token: Arc::new(TOKEN.into()),
        identity_store: Arc::new(Mutex::new(SqliteIdentityStore::in_memory().unwrap())),
        control_store: Arc::new(Mutex::new(ControlStore::new_in_memory().unwrap())),
        jobs_store: Arc::new(Mutex::new(
            crate::jobs_backend::ApiJobs::in_memory().unwrap(),
        )),
        metrics_store: crate::metrics::shared_store(),
        alerts_store: crate::alerts::test_store(),
        frontend_dir: None,
    }
}

// SQLite tests use the in-process router. PostgreSQL qualification also
// traverses real loopback TCP and HTTP with the same application handlers.
enum TestClient {
    Router(Router),
    Tcp {
        address: std::net::SocketAddr,
        task: tokio::task::JoinHandle<()>,
        client: reqwest::Client,
    },
}
impl TestClient {
    async fn new(router: Router, tcp: bool) -> Self {
        if !tcp {
            return Self::Router(router);
        }
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            axum::serve(listener, router).await.unwrap();
        });
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .unwrap();
        Self::Tcp {
            address,
            task,
            client,
        }
    }

    async fn send(&self, req: HttpRequest<Body>) -> (StatusCode, serde_json::Value) {
        match self {
            Self::Router(router) => {
                let response = router.clone().oneshot(req).await.unwrap();
                let status = response.status();
                let bytes = response.into_body().collect().await.unwrap().to_bytes();
                (status, serde_json::from_slice(&bytes).unwrap())
            }
            Self::Tcp {
                address, client, ..
            } => {
                let (parts, body) = req.into_parts();
                let bytes = body.collect().await.unwrap().to_bytes();
                let response = client
                    .request(parts.method, format!("http://{address}{}", parts.uri))
                    .headers(parts.headers)
                    .body(bytes.to_vec())
                    .send()
                    .await
                    .unwrap();
                let status = response.status();
                let bytes = response.bytes().await.unwrap();
                (status, serde_json::from_slice(&bytes).unwrap())
            }
        }
    }
}
impl Drop for TestClient {
    fn drop(&mut self) {
        if let Self::Tcp { task, .. } = self {
            task.abort();
        }
    }
}

async fn request(
    app: &TestClient,
    method: &str,
    path: &str,
    tenant: Uuid,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let req = HttpRequest::builder()
        .method(method)
        .uri(path)
        .header("authorization", format!("Bearer {TOKEN}"))
        .header("x-fusionpanel-tenant-id", tenant.to_string())
        .header("content-type", "application/json")
        .body(
            body.map(|b| Body::from(b.to_string()))
                .unwrap_or_else(Body::empty),
        )
        .unwrap();
    app.send(req).await
}

async fn webhook(app: &TestClient, payload: Value, valid: bool) -> (StatusCode, Value) {
    let body = payload.to_string();
    let timestamp = Utc::now().timestamp();
    let mut mac = Hmac::<Sha256>::new_from_slice(SECRET).unwrap();
    mac.update(format!("{timestamp}.{body}").as_bytes());
    let sig = if valid {
        hex::encode(mac.finalize().into_bytes())
    } else {
        "00".repeat(32)
    };
    let req = HttpRequest::builder()
        .method("POST")
        .uri("/v1/billing/webhooks/stripe")
        .header("stripe-signature", format!("t={timestamp},v1={sig}"))
        .header("content-type", "application/json")
        .body(Body::from(body))
        .unwrap();
    app.send(req).await
}

#[tokio::test]
async fn billing_cycle_enforces_tenant_isolation_and_recovers_after_payment() {
    billing_cycle(state(), false).await;
}

#[tokio::test]
#[ignore = "requires disposable loopback PostgreSQL"]
async fn billing_postgres_http_cycle() {
    let port: u16 = std::env::var("FUSIONPANEL_BILLING_TEST_PORT")
        .expect("disposable PostgreSQL port required")
        .parse()
        .unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let source = scratch.path().join("control.sqlite");
    drop(ControlStore::new(&source).unwrap());
    let backend = tokio::task::spawn_blocking(move || {
        let mut client = postgres::Client::connect(
            &format!("host=127.0.0.1 port={port} user=fixture password=fixture dbname=fixture connect_timeout=5"),
            postgres::NoTls,
        ).unwrap();
        fusionpanel_billing_postgres::migration::migrate_offline(&mut client, &source).unwrap();
        drop(client);
        crate::billing_backend::BillingBackend::test_postgres(port).unwrap()
    }).await.unwrap();
    let mut state = state();
    state.billing_backend = backend;
    billing_cycle(state, true).await;
}

async fn billing_cycle(state: AppState, tcp: bool) {
    let tenant = Uuid::new_v4();
    let other = Uuid::new_v4();
    let plan = Uuid::new_v4();
    {
        let mut store = state.control_store.lock().await;
        for id in [tenant, other] {
            store
                .create_resource(
                    id,
                    id,
                    OwnershipMode::PlatformManaged,
                    json!({"tenant":true}),
                )
                .unwrap();
        }
    }
    let reseller = state
        .with_billing(move |store| {
            store.create_reseller(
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
                "2026-01-01T00:00:00Z",
            )
        })
        .await
        .unwrap()
        .id;
    let app = TestClient::new(crate::app(state.clone()), tcp).await;
    // Inject only the test signing key and clock. The production webhook
    // uses this same processing function with its configured key.
    let webhooks: Router = Router::new()
        .route(
            "/v1/billing/webhooks/stripe",
            post(
                |State(state): State<AppState>, headers: HeaderMap, body: Bytes| async move {
                    process_stripe(state, headers, body, SECRET, Utc::now().timestamp()).await
                },
            ),
        )
        .with_state(state.clone());
    let webhooks = TestClient::new(webhooks, tcp).await;
    let now = Utc::now().timestamp();
    let plan_body = json!({"id":plan,"name":"Fixture","currency":"EUR","grace_seconds":60,
        "rates":{"sites":125,"bandwidth_gb":20}});
    assert_eq!(
        request(
            &app,
            "PUT",
            &format!("/v1/billing/plans/{plan}"),
            tenant,
            Some(plan_body)
        )
        .await
        .0,
        StatusCode::OK
    );
    let base = format!("/v1/billing/resellers/{reseller}");
    assert_eq!(
        request(
            &app,
            "PUT",
            &format!("{base}/subscription"),
            tenant,
            Some(json!({"plan_id":plan}))
        )
        .await
        .0,
        StatusCode::OK
    );
    let event = json!({"source_key":"usage-1","meter":"sites","quantity":2,"occurred":now-120});
    let (status, response) = request(
        &app,
        "POST",
        &format!("{base}/usage"),
        tenant,
        Some(event.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(response["created"], true);
    let (_, duplicate) = request(&app, "POST", &format!("{base}/usage"), tenant, Some(event)).await;
    assert_eq!(duplicate["created"], false);
    assert_ne!(
        request(
            &app,
            "POST",
            &format!("{base}/usage"),
            other,
            Some(json!({
                "source_key":"cross-tenant","meter":"sites","quantity":1,"occurred":now-120
            }))
        )
        .await
        .0,
        StatusCode::OK
    );
    let period = json!({"start":now-180,"end":now-60});
    let (status, data) = request(
        &app,
        "POST",
        &format!("{base}/invoices"),
        tenant,
        Some(period.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let invoice = data["invoice"]["id"].as_str().unwrap();
    assert_eq!(data["invoice"]["total"], 250);
    let (_, again) = request(
        &app,
        "POST",
        &format!("{base}/invoices"),
        tenant,
        Some(period),
    )
    .await;
    assert_eq!(again["invoice"]["id"], invoice);
    let invoice_url = format!("/v1/billing/invoices/{invoice}");
    assert_eq!(
        request(&app, "GET", &invoice_url, other, None).await.0,
        StatusCode::NOT_FOUND
    );
    let make_event = |id: &str, kind: &str| {
        json!({"id":id,"type":kind,
        "data":{"object":{"amount_due":250,"currency":"eur","metadata":{"fusionpanel_invoice_id":invoice}}}})
    };
    let failure = make_event("evt-failure", "invoice.payment_failed");
    assert_eq!(
        webhook(&webhooks, failure.clone(), false).await.0,
        StatusCode::UNAUTHORIZED
    );
    let (status, applied) = webhook(&webhooks, failure.clone(), true).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(applied["applied"], true);
    assert_eq!(webhook(&webhooks, failure, true).await.1["applied"], false);
    let (_, sub) = request(&app, "GET", &format!("{base}/subscription"), tenant, None).await;
    assert_eq!(sub["subscription"]["status"], "grace");
    // Advance only the scheduler clock; no sleeps or wall-clock changes.
    let invoice_id = Uuid::parse_str(invoice).unwrap();
    let grace_until = state
        .with_billing(move |store| store.billing_invoice(tenant, invoice_id))
        .await
        .unwrap()
        .grace_until
        .unwrap();
    state
        .with_billing(move |store| store.reconcile_due_billing(grace_until + 1))
        .await
        .unwrap();
    let (_, sub) = request(&app, "GET", &format!("{base}/subscription"), tenant, None).await;
    assert_eq!(sub["subscription"]["status"], "suspended");
    assert_eq!(
        state
            .with_billing(move |store| store.get_reseller(tenant, reseller))
            .await
            .unwrap()
            .unwrap()
            .status,
        "suspended"
    );
    let (status, paid) = webhook(&webhooks, make_event("evt-paid", "invoice.paid"), true).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(paid["applied"], true);
    let (_, sub) = request(&app, "GET", &format!("{base}/subscription"), tenant, None).await;
    assert_eq!(sub["subscription"]["status"], "active");
    assert_eq!(
        state
            .with_billing(move |store| store.get_reseller(tenant, reseller))
            .await
            .unwrap()
            .unwrap()
            .status,
        "active"
    );
    let (_, invoice_record) = request(&app, "GET", &invoice_url, tenant, None).await;
    assert_eq!(invoice_record["invoice"]["status"], "paid");
    // A delayed failed notification cannot reopen a paid invoice.
    assert_eq!(
        webhook(
            &webhooks,
            make_event("evt-late", "invoice.payment_failed"),
            true
        )
        .await
        .0,
        StatusCode::OK
    );
    let (_, sub) = request(&app, "GET", &format!("{base}/subscription"), tenant, None).await;
    assert_eq!(sub["subscription"]["status"], "active");
    let (status, audit) = request(&app, "GET", &format!("{base}/audit"), tenant, None).await;
    assert_eq!(status, StatusCode::OK);
    let actions: Vec<_> = audit["audit"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|entry| entry["action"].as_str())
        .collect();
    for action in [
        "subscription.created",
        "usage.recorded",
        "invoice.created",
        "payment.failed",
        "subscription.grace",
        "subscription.suspended",
        "payment.paid",
        "subscription.reactivated",
        "payment.ignored",
    ] {
        assert!(actions.contains(&action), "missing audit action {action}");
    }
}

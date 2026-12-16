//! User-space TLS integration tests. Requires python3 and openssl on PATH.
use super::*;
use std::os::unix::fs::DirBuilderExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

struct Fixture {
    dir: PathBuf,
    child: Option<Child>,
    base: String,
    client: reqwest::Client,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        if let Some(child) = self.child.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Fixture {
    async fn start() -> Self {
        let dir = std::env::temp_dir().join(format!("fp-plugin-tls-{}", Uuid::new_v4()));
        std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let mut fixture = Self {
            dir,
            child: None,
            base: String::new(),
            client: reqwest::Client::new(),
        };
        let openssl = |args: &[&str]| {
            let status = Command::new("openssl")
                .args(args)
                .current_dir(&fixture.dir)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .expect("openssl is required for TLS acceptance");
            assert!(status.success(), "certificate generation failed");
        };
        openssl(&[
            "req",
            "-x509",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-days",
            "1",
            "-subj",
            "/CN=Fixture CA",
            "-addext",
            "basicConstraints=critical,CA:TRUE",
            "-keyout",
            "ca-key.pem",
            "-out",
            "ca.pem",
        ]);
        openssl(&[
            "req",
            "-new",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-subj",
            "/CN=localhost",
            "-keyout",
            "key.pem",
            "-out",
            "server.csr",
        ]);
        std::fs::write(fixture.dir.join("extensions"),
            "basicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature,keyEncipherment\nextendedKeyUsage=serverAuth\nsubjectAltName=DNS:localhost\n").unwrap();
        openssl(&[
            "x509",
            "-req",
            "-in",
            "server.csr",
            "-CA",
            "ca.pem",
            "-CAkey",
            "ca-key.pem",
            "-CAcreateserial",
            "-days",
            "1",
            "-extfile",
            "extensions",
            "-out",
            "cert.pem",
        ]);
        fixture.child = Some(
            Command::new("python3")
                .args(["-c", include_str!("../tests/tls_fixture.py")])
                .arg(&fixture.dir)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .spawn()
                .expect("python3 is required for TLS acceptance"),
        );
        let port_file = fixture.dir.join("port");
        for _ in 0..100 {
            if port_file.exists() {
                break;
            }
            assert!(
                fixture
                    .child
                    .as_mut()
                    .unwrap()
                    .try_wait()
                    .unwrap()
                    .is_none(),
                "TLS fixture exited"
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let port = std::fs::read_to_string(port_file).expect("TLS fixture did not start");
        fixture.base = format!("https://localhost:{port}");
        let cert = std::fs::read(fixture.dir.join("ca.pem")).unwrap();
        fixture.client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(5))
            .add_root_certificate(reqwest::Certificate::from_pem(&cert).unwrap())
            .build()
            .unwrap();
        fixture
    }
}

#[tokio::test]
async fn signed_webhook_uses_tls_and_rejects_bad_signatures_and_permissions() {
    let fixture = Fixture::start().await;
    let url = format!("{}/hook", fixture.base);
    let secret = b"fixture-only-secret-0123456789abcdef";
    let id = Uuid::new_v4();
    let hook = Hook::OnSiteCreate;
    send_webhook(
        &fixture.client,
        &url,
        secret,
        hook,
        &[hook],
        id,
        &serde_json::json!({"site":"test"}),
    )
    .await
    .unwrap();
    let denied = send_webhook(&fixture.client, &url, secret, hook, &[], id, &Value::Null).await;
    assert!(denied.is_err());
    let denied = fixture
        .client
        .post(&url)
        .header(
            "X-FusionPanel-Timestamp",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_secs(),
        )
        .header("X-FusionPanel-Delivery", id.to_string())
        .header("X-FusionPanel-Signature", "00".repeat(32))
        .body(serde_json::json!({"delivery_id":id}).to_string())
        .send()
        .await
        .unwrap();
    assert_eq!(denied.status(), 401);
    assert_eq!(
        std::fs::read_to_string(fixture.dir.join("requests"))
            .unwrap()
            .lines()
            .count(),
        2
    );
    // Production refuses loopback even when explicitly allowlisted.
    let hosts = BTreeSet::from(["127.0.0.1".to_owned()]);
    assert!(deliver_webhook(
        "https://127.0.0.1/hook",
        &hosts,
        secret,
        hook,
        &[hook],
        id,
        &Value::Null
    )
    .await
    .is_err());
}

#[tokio::test]
async fn oci_catalog_fetches_over_tls_and_rejects_changed_layers() {
    let fixture = Fixture::start().await;
    let catalog = serde_json::to_vec(&serde_json::json!([
        {"id":"sample","name":"Sample","version":"1","description":"Test catalog"}
    ]))
    .unwrap();
    let layer_digest = hex::encode(Sha256::digest(&catalog));
    let manifest = serde_json::to_vec(&serde_json::json!({
        "schemaVersion":2, "mediaType":"application/vnd.oci.image.manifest.v1+json", "layers":[{
        "mediaType":"application/vnd.fusionpanel.catalog.v1+json",
        "size":catalog.len(), "digest":format!("sha256:{layer_digest}")
    }]}))
    .unwrap();
    let manifest_digest = hex::encode(Sha256::digest(&manifest));
    std::fs::write(fixture.dir.join("catalog"), &catalog).unwrap();
    std::fs::write(fixture.dir.join("manifest"), &manifest).unwrap();
    let feed = CatalogFeed::Oci {
        registry: "registry.test".into(),
        repository: "sample".into(),
        manifest_sha256: manifest_digest,
    };
    let fetch_local = |url: String| {
        let path = reqwest::Url::parse(&url).unwrap().path().to_owned();
        let local = format!("{}{path}", fixture.base);
        let client = fixture.client.clone();
        async move { fetch_with_client(&client, &local, MAX_FEED).await }
    };
    let entries = sync_catalog_with(&feed, fetch_local).await.unwrap();
    assert_eq!(entries[0].id, "sample");
    let mut changed = catalog.clone();
    changed[0] ^= 1;
    std::fs::write(fixture.dir.join("catalog"), &changed).unwrap();
    assert!(sync_catalog_with(&feed, fetch_local).await.is_err());
    std::fs::write(fixture.dir.join("catalog"), &catalog).unwrap();
    let mut invalid: Value = serde_json::from_slice(&manifest).unwrap();
    invalid["layers"][0]["size"] = serde_json::json!(catalog.len() + 1);
    let invalid = serde_json::to_vec(&invalid).unwrap();
    std::fs::write(fixture.dir.join("manifest"), &invalid).unwrap();
    let invalid_feed = CatalogFeed::Oci {
        registry: "registry.test".into(),
        repository: "sample".into(),
        manifest_sha256: hex::encode(Sha256::digest(&invalid)),
    };
    assert!(sync_catalog_with(&invalid_feed, fetch_local).await.is_err());
    assert!(sync_catalog(&feed, &BTreeSet::new()).await.is_err());
}

#[test]
fn signed_manifest_rejects_tampering_and_unapproved_hooks() {
    use ring::rand::SystemRandom;
    use ring::signature::{Ed25519KeyPair, KeyPair};
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    let key = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
    let manifest = PluginManifest {
        id: Uuid::new_v4(),
        name: "Sample".into(),
        version: "1".into(),
        key_id: "fixture".into(),
        hooks: vec![Hook::OnSiteCreate],
        runtime: Runtime::Webhook {
            url: "https://example.org/hook".into(),
        },
        ui: vec![],
    };
    let mut plugin = SignedPlugin {
        signature_hex: hex::encode(key.sign(&serde_json::to_vec(&manifest).unwrap()).as_ref()),
        manifest,
        wasm_base64: None,
    };
    let keys = BTreeMap::from([("fixture".into(), hex::encode(key.public_key().as_ref()))]);
    let hooks = BTreeSet::from([Hook::OnSiteCreate]);
    assert!(verify_plugin(&plugin, &keys, &hooks).is_ok());
    assert!(verify_plugin(&plugin, &keys, &BTreeSet::new()).is_err());
    plugin.manifest.name = "Changed".into();
    assert!(verify_plugin(&plugin, &keys, &hooks).is_err());
}

/// Hosted-only integration against a real OCI Distribution registry over a
/// loopback TLS proxy. The test transport cannot be selected in production.
#[tokio::test]
#[ignore = "requires hosted OCI registry fixture"]
async fn hosted_oci_registry_catalog() {
    assert_eq!(std::env::var("GITHUB_ACTIONS").as_deref(), Ok("true"));
    assert_eq!(
        std::env::var("RUNNER_ENVIRONMENT").as_deref(),
        Ok("github-hosted")
    );
    let origin = std::env::var("FP_S49_OCI_TLS_ORIGIN").expect("fixture origin");
    let parsed = reqwest::Url::parse(&origin).expect("fixture URL");
    assert_eq!(parsed.scheme(), "https");
    assert_eq!(parsed.host_str(), Some("127.0.0.1"));
    let cert = std::fs::read(std::env::var("FP_S49_OCI_CA").expect("fixture CA")).unwrap();
    let client = reqwest::Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(10))
        .add_root_certificate(reqwest::Certificate::from_pem(&cert).unwrap())
        .build()
        .unwrap();
    let fetch_local = |url: String| {
        let path = url
            .strip_prefix("https://registry.fixture")
            .expect("fixture registry");
        let local = format!("{origin}{path}");
        let client = client.clone();
        async move { fetch_with_client(&client, &local, MAX_FEED).await }
    };
    let feed = |key| CatalogFeed::Oci {
        registry: "registry.fixture".into(),
        repository: "fusionpanel/catalog".into(),
        manifest_sha256: std::env::var(key).expect("fixture manifest digest"),
    };
    let valid = feed("FP_S49_OCI_VALID");
    let entries = sync_catalog_with(&valid, fetch_local).await.unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].id, "fixture-app");
    assert!(
        sync_catalog_with(&feed("FP_S49_OCI_WRONG_TYPE"), fetch_local)
            .await
            .is_err()
    );
    // The production transport must continue to reject an unapproved host.
    assert!(sync_catalog(&valid, &BTreeSet::new()).await.is_err());
}

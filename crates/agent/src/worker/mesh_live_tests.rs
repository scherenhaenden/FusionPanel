//! Test-only real mTLS worker for the hosted API restart fixture.
use super::*;
use std::path::PathBuf;

fn client(dir: &Path, certificate: &str, ca: &str) -> ApiClient {
    let base_url = Url::parse(&format!(
        "https://{}/",
        std::fs::read_to_string(dir.join("address")).unwrap().trim()
    ))
    .unwrap();
    let read = |name| std::fs::read(dir.join(name)).unwrap();
    let builder = Client::builder()
        .timeout(REQUEST_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none());
    let client = crate::mesh::configure_client_from_bytes(
        builder,
        &base_url,
        &read(ca),
        &read(&format!("{certificate}.pem")),
        &read(&format!("{certificate}.key")),
    )
    .unwrap()
    .build()
    .unwrap();
    ApiClient {
        base_url,
        client,
        is_local: true,
    }
}

#[tokio::test]
#[ignore = "requires the hosted mTLS restart fixture"]
async fn real_worker_reconnects_after_api_restart() {
    let dir = PathBuf::from(std::env::var_os("FP_S46_MTLS_DIR").expect("fixture directory"));
    let node_id = Uuid::from_u128(42).to_string();
    let node = NodeCredentials {
        node_id: node_id.clone(),
        token: "fixture-node-token".into(),
    };
    let wrong = client(&dir, "other", "ca.pem");
    assert_eq!(wrong.heartbeat(&node).await, Err(WorkerError::Transport));
    let trusted = client(&dir, "client", "ca.pem");
    // Preserve the TLS error chain in this synthetic fixture for CI diagnosis.
    let response = trusted
        .client
        .post(
            trusted
                .endpoint(&format!("v1/nodes/{node_id}/heartbeat"))
                .unwrap(),
        )
        .bearer_auth("wrong-token")
        .json(&serde_json::json!({}))
        .send()
        .await
        .unwrap_or_else(|error| panic!("enrolled fixture TLS failed: {error:?}"));
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let wrong_token = NodeCredentials {
        node_id: node_id.clone(),
        token: "wrong-token".into(),
    };
    assert_eq!(
        trusted.heartbeat(&wrong_token).await,
        Err(WorkerError::Unauthorized)
    );
    let wrong_ca = client(&dir, "client", "other-ca.pem");
    assert_eq!(wrong_ca.heartbeat(&node).await, Err(WorkerError::Transport));

    let address = std::fs::read_to_string(dir.join("address")).unwrap();
    let mut worker = AgentWorker::from_config(AgentWorkerConfig {
        api_url: format!("https://{}", address.trim()),
        admin_token: None,
        node_name: None,
        node_id: Some(node_id),
        node_token: Some("fixture-node-token".into()),
    })
    .unwrap();
    worker.api = trusted;
    worker.poll_interval = Duration::from_millis(500);
    worker.heartbeat_interval = Duration::from_secs(1);
    let stopped = async {
        while !dir.join("stop-worker").exists() {
            sleep(Duration::from_millis(100)).await;
        }
    };
    tokio::select! {
        result = worker.run() => panic!("worker stopped before fixture shutdown: {result:?}"),
        _ = stopped => {}
    }
}

#[tokio::test]
#[ignore = "requires the two-identity qualification fixture"]
async fn real_two_identity_worker() {
    let dir = PathBuf::from(std::env::var_os("FP_S46_IDENTITIES_DIR").expect("fixture directory"));
    let name = std::env::var("FP_S46_IDENTITY").expect("fixture identity");
    assert!(matches!(name.as_str(), "a" | "b"));
    let credentials: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join(format!("{name}.json"))).unwrap()).unwrap();
    let node_id = credentials["node_id"].as_str().unwrap().to_owned();
    let token = credentials["token"].as_str().unwrap().to_owned();
    let node = NodeCredentials {
        node_id: node_id.clone(),
        token: token.clone(),
    };
    let certificate = if name == "a" { "client" } else { "other" };
    let trusted = client(&dir, certificate, "ca.pem");

    // A valid certificate cannot act as the other node or use a different token.
    let other: serde_json::Value = serde_json::from_slice(
        &std::fs::read(dir.join(if name == "a" { "b.json" } else { "a.json" })).unwrap(),
    )
    .unwrap();
    let cross_identity = NodeCredentials {
        node_id: other["node_id"].as_str().unwrap().to_owned(),
        token: other["token"].as_str().unwrap().to_owned(),
    };
    assert_eq!(
        trusted.heartbeat(&cross_identity).await,
        Err(WorkerError::Unauthorized)
    );
    let wrong_token = NodeCredentials {
        node_id: node_id.clone(),
        token: "wrong-fixture-token".into(),
    };
    assert_eq!(
        trusted.heartbeat(&wrong_token).await,
        Err(WorkerError::Unauthorized)
    );
    assert_eq!(
        client(&dir, "outsider", "ca.pem").heartbeat(&node).await,
        Err(WorkerError::Transport)
    );
    assert_eq!(
        client(&dir, certificate, "other-ca.pem")
            .heartbeat(&node)
            .await,
        Err(WorkerError::Transport)
    );

    let address = std::fs::read_to_string(dir.join("address")).unwrap();
    let mut worker = AgentWorker::from_config(AgentWorkerConfig {
        api_url: format!("https://{}", address.trim()),
        admin_token: None,
        node_name: None,
        node_id: Some(node_id),
        node_token: Some(token),
    })
    .unwrap();
    worker.api = trusted;
    worker.poll_interval = Duration::from_millis(500);
    worker.heartbeat_interval = Duration::from_secs(1);
    let stopped = async {
        while !dir.join(format!("stop-{name}")).exists() {
            sleep(Duration::from_millis(100)).await;
        }
    };
    tokio::select! {
        result = worker.run() => {
            assert_eq!(name, "b", "unrevoked worker stopped");
            assert_eq!(result, Err(WorkerError::Unauthorized));
            std::fs::write(dir.join("b-rejected"), b"rejected").unwrap();
        }
        _ = stopped => assert_eq!(name, "a", "revoked worker should stop on authorization failure"),
    }
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL API failover fixture"]
async fn real_worker_fails_over() {
    let dir = PathBuf::from(std::env::var_os("FP_S46_FAILOVER_DIR").unwrap());
    let credentials: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join("node.json")).unwrap()).unwrap();
    let node_id = credentials["node_id"].as_str().unwrap().to_owned();
    let token = credentials["token"].as_str().unwrap().to_owned();
    let address = std::fs::read_to_string(dir.join("address")).unwrap();
    let mut worker = AgentWorker::from_config(AgentWorkerConfig {
        api_url: format!("https://{}", address.trim()),
        admin_token: None,
        node_name: None,
        node_id: Some(node_id),
        node_token: Some(token),
    })
    .unwrap();
    worker.api = client(&dir, "client", "ca.pem");
    worker.poll_interval = Duration::from_millis(500);
    worker.heartbeat_interval = Duration::from_secs(1);
    let stopped = async {
        while !dir.join("stop-worker").exists() {
            sleep(Duration::from_millis(100)).await;
        }
    };
    tokio::select! {
        result = worker.run() => panic!("worker stopped before fixture shutdown: {result:?}"),
        _ = stopped => {}
    }
}

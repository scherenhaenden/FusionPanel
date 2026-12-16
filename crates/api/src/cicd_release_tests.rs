#![forbid(unsafe_code)]
// Hosted qualification of the opt-in path through real HTTP, agent and Podman.
use super::{hmac_sha256, release_attestation_bytes, verify_release_attestation};
use crate::{
    app,
    telemetry::tests::{session, test_state},
};
use identity::Role;
use reqwest::{Client, StatusCode};
use serde_json::{json, Value};
use std::time::Duration;
use tokio::process::Command;
use uuid::Uuid;

async fn post(client: &Client, url: &str, token: &str, body: Value) -> (StatusCode, Value) {
    let response = client
        .post(url)
        .bearer_auth(token)
        .json(&body)
        .send()
        .await
        .unwrap();
    let status = response.status();
    let value = response.json().await.unwrap_or(Value::Null);
    (status, value)
}

async fn wait_deployed(client: &Client, base: &str, token: &str, promotion: &str) {
    for _ in 0..90 {
        let response = client
            .get(format!("{base}/v1/cicd/promotions"))
            .bearer_auth(token)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let value: Value = response.json().await.unwrap();
        let row = value["promotions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == promotion)
            .unwrap();
        match row["status"].as_str().unwrap() {
            "deployed" => return,
            "releasing" => tokio::time::sleep(Duration::from_secs(1)).await,
            status => panic!("unexpected release status {status}"),
        }
    }
    panic!("release job did not complete");
}

#[test]
fn attestation_binds_every_release_field() {
    let key = [7u8; 32];
    let ids = [
        Uuid::new_v4(),
        Uuid::new_v4(),
        Uuid::new_v4(),
        Uuid::new_v4(),
    ];
    let message = release_attestation_bytes(ids[0], ids[1], ids[2], ids[3], "commit", "image");
    let signature = format!("sha256={}", hex::encode(hmac_sha256(&key, &message)));
    assert!(verify_release_attestation(&key, &message, &signature));
    let changed =
        release_attestation_bytes(ids[0], ids[1], ids[2], Uuid::new_v4(), "commit", "image");
    assert!(!verify_release_attestation(&key, &changed, &signature));
    assert!(!verify_release_attestation(&key, b"tampered", &signature));
    assert!(!verify_release_attestation(
        &[8u8; 32], &message, &signature
    ));
    assert!(!verify_release_attestation(&key, &message, "sha256=00"));
}

#[tokio::test]
#[ignore = "requires hosted Podman, built agent, and isolated fixture"]
async fn hosted_attested_release() {
    assert_eq!(
        std::env::var("RUNNER_ENVIRONMENT").as_deref(),
        Ok("github-hosted")
    );
    assert_eq!(std::env::var("GITHUB_ACTIONS").as_deref(), Ok("true"));
    let root = std::path::PathBuf::from(std::env::var("FP_S46_ROOT").unwrap());
    let images: Value =
        serde_json::from_slice(&std::fs::read(root.join("images.json")).unwrap()).unwrap();
    let revisions: Value =
        serde_json::from_slice(&std::fs::read(root.join("revisions.json")).unwrap()).unwrap();
    let key = release_key_from_fixture();
    let state = test_state();
    let tenant = Uuid::new_v4();
    let alice = session(&state, tenant, Role::tenant_admin()).await;
    let bob = session(&state, tenant, Role::tenant_admin()).await;
    let foreign = session(&state, Uuid::new_v4(), Role::tenant_admin()).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app(state)).await.unwrap() });
    let client = Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap();
    let (status, node) = post(
        &client,
        &format!("{base}/v1/nodes/register"),
        "test-admin-token",
        json!({"name":"s46-live"}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let node_id = node["node_id"].as_str().unwrap();
    let (status, project) = post(
        &client,
        &format!("{base}/v1/deployments"),
        &alice,
        json!({"name":"release-fixture","node_id":node_id,"domain":"release.example.test",
               "container_port":8080,"health_path":"/health"}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let project_id = Uuid::parse_str(project["project"]["id"].as_str().unwrap()).unwrap();
    std::fs::write(root.join("project-id"), project_id.to_string()).unwrap();
    let mut agent = Command::new(std::env::var("FP_S46_AGENT_BIN").unwrap())
        .env("FP_S46_PROJECT", project_id.to_string())
        .env("FUSIONPANEL_AGENT_MODE", "http")
        .env("FUSIONPANEL_API_URL", &base)
        .env("FUSIONPANEL_NODE_ID", node_id)
        .env("FUSIONPANEL_NODE_TOKEN", node["token"].as_str().unwrap())
        .env_remove("FUSIONPANEL_ADMIN_TOKEN")
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let secret = "fixture-webhook-secret";
    let (status, target) = post(&client, &format!("{base}/v1/cicd/targets"), &alice,
        json!({"project_id":project_id,"name":"release-fixture","repo_url":"https://example.invalid/fixture.git",
               "branch":"main","provider":"github","build_system":"nixpacks",
               "language":"static","domain":"release.example.test","webhook_secret":secret})).await;
    assert_eq!(status, StatusCode::CREATED);
    let target_id = Uuid::parse_str(target["target"]["id"].as_str().unwrap()).unwrap();
    let proxy = std::env::var("FP_S46_PROXY_URL").unwrap();
    let mut first_revision = None;
    for label in ["a", "b"] {
        let commit = revisions[label].as_str().unwrap();
        let body = json!({"after":commit,"ref":"refs/heads/main"}).to_string();
        let webhook = format!("{base}/v1/cicd/webhooks/{target_id}");
        let denied = client
            .post(&webhook)
            .header("x-hub-signature-256", "sha256=00")
            .body(body.clone())
            .send()
            .await
            .unwrap();
        assert_eq!(denied.status(), StatusCode::UNAUTHORIZED);
        let signature = format!(
            "sha256={}",
            hex::encode(hmac_sha256(secret.as_bytes(), body.as_bytes()))
        );
        let response = client
            .post(&webhook)
            .header("x-hub-signature-256", signature)
            .body(body)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::ACCEPTED);
        let result: Value = response.json().await.unwrap();
        let build_id = Uuid::parse_str(result["build"]["id"].as_str().unwrap()).unwrap();
        let (status, promotion) = post(
            &client,
            &format!("{base}/v1/cicd/promotions"),
            &alice,
            json!({"target_id":target_id,"build_id":build_id,"target_environment":"production"}),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        let promotion_id = promotion["promotion"]["id"].as_str().unwrap();
        let image = images[label].as_str().unwrap();
        let message =
            release_attestation_bytes(tenant, target_id, build_id, project_id, commit, image);
        let attestation = format!("sha256={}", hex::encode(hmac_sha256(&key, &message)));
        let body = json!({"image_digest":image,"attestation":attestation});
        let release = format!("{base}/v1/cicd/promotions/{promotion_id}/release");
        assert_eq!(
            post(&client, &release, &alice, body.clone()).await.0,
            StatusCode::CONFLICT
        );
        assert!(matches!(
            post(&client, &release, &foreign, body.clone()).await.0,
            StatusCode::NOT_FOUND | StatusCode::FORBIDDEN
        ));
        assert_eq!(
            post(
                &client,
                &release,
                &bob,
                json!({"image_digest":image,"attestation":"sha256=00"})
            )
            .await
            .0,
            StatusCode::FORBIDDEN
        );
        let (status, accepted) = post(&client, &release, &bob, body.clone()).await;
        assert_eq!(status, StatusCode::ACCEPTED);
        let (status, replay) = post(&client, &release, &bob, body).await;
        assert_eq!(status, StatusCode::ACCEPTED);
        assert_eq!(accepted["job_id"], replay["job_id"]);
        assert_eq!(replay["replayed"], true);
        if label == "a" {
            first_revision = Some(accepted["revision_id"].clone());
        }
        wait_deployed(&client, &base, &alice, promotion_id).await;
        let response = client.get(&proxy).send().await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.text().await.unwrap(), format!("release-{label}"));
    }
    let response = client
        .post(format!("{base}/v1/deployments/{project_id}/rollback"))
        .bearer_auth(&alice)
        .header("Idempotency-Key", "fixture-rollback")
        .json(&json!({"target_revision_id":first_revision.unwrap()}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let mut restored = false;
    for _ in 0..90 {
        if let Ok(response) = client.get(&proxy).send().await {
            if response.status() == StatusCode::OK && response.text().await.unwrap() == "release-a"
            {
                restored = true;
                break;
            }
        }
        let project: Value = client
            .get(format!("{base}/v1/deployments/{project_id}"))
            .bearer_auth(&alice)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        if matches!(
            project["project"]["state"].as_str(),
            Some("failed" | "uncertain")
        ) {
            panic!("rollback failed: {}", project["project"]["last_error"]);
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    assert!(restored, "rollback did not restore A");
    let _ = agent.kill().await;
    server.abort();
    println!(
        "PASS: signed webhook, distinct approval, attested targeted release A/B, real rollback"
    );
}

fn release_key_from_fixture() -> Vec<u8> {
    let key = hex::decode(std::env::var("FUSIONPANEL_RELEASE_ATTESTATION_KEY").unwrap()).unwrap();
    assert_eq!(key.len(), 32);
    key
}

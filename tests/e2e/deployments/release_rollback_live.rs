#![forbid(unsafe_code)]
// Copied into the agent integration-test directory by the hosted qualification job.
use agent::deploy_driver::{execute_deployment_promote, execute_deployment_rollback};
use fusionpanel_agent_protocol::{
    ContainerResourceLimits, DeploymentPromotePayload, DeploymentRollbackPayload,
};
use std::collections::BTreeMap;
use std::path::PathBuf;
use uuid::Uuid;

async fn assert_response(client: &reqwest::Client, url: &str, expected: &str) {
    let response = client.get(url).send().await.expect("proxy request");
    assert_eq!(response.status(), reqwest::StatusCode::OK);
    assert_eq!(response.text().await.expect("proxy body"), expected);
}

#[tokio::test]
#[ignore = "requires hosted rootless Podman and isolated proxy fixture"]
async fn hosted_release_rollback() {
    assert_eq!(
        std::env::var("RUNNER_ENVIRONMENT").as_deref(),
        Ok("github-hosted")
    );
    assert_eq!(std::env::var("GITHUB_ACTIONS").as_deref(), Ok("true"));
    let root = PathBuf::from(std::env::var("FP_S46_ROOT").expect("fixture root"));
    let images: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root.join("images.json")).unwrap()).unwrap();
    let image = |key: &str| images[key].as_str().expect("pinned image").to_string();
    let url = std::env::var("FP_S46_PROXY_URL").expect("proxy URL");
    assert!(url.starts_with("http://127.0.0.1:"));
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_secs(3))
        .build()
        .unwrap();
    let project = Uuid::new_v4();
    let tenant = Uuid::new_v4();
    let node = Uuid::new_v4();
    let site = Uuid::new_v4();
    let a = Uuid::new_v4();
    let b = Uuid::new_v4();
    let name = |rev: &str| format!("fp-s46-{}-{rev}", project.simple());
    let limits = ContainerResourceLimits {
        cpu_millicores: 500,
        memory_bytes: 64 * 1024 * 1024,
        pids_limit: None,
    };
    let promote = |rev: u64, id: Uuid, label: &str| DeploymentPromotePayload {
        project_id: project,
        tenant_id: tenant,
        node_id: node,
        revision_id: id,
        revision_number: rev,
        project_name: "fixture".into(),
        container_name: name(label),
        image_digest: image(label),
        container_port: 8080,
        health_path: "/health".into(),
        resources: limits,
        env: BTreeMap::new(),
        site_id: Some(site),
        site_domain: Some("release.example.test".into()),
        previous_revision_number: None,
        previous_container_name: None,
    };
    let first = promote(1, a, "a");
    let second = promote(2, b, "b");
    first.validate().unwrap();
    second.validate().unwrap();
    let node_id = node.to_string();
    let r1 = execute_deployment_promote(&node_id, &first)
        .await
        .expect("promote A");
    assert!(r1.route_switched && !r1.uncertain);
    assert_response(&client, &url, "release-a").await;
    let r2 = execute_deployment_promote(&node_id, &second)
        .await
        .expect("promote B");
    assert!(r2.route_switched && r2.previous_retained && !r2.uncertain);
    assert_response(&client, &url, "release-b").await;

    let rollback = DeploymentRollbackPayload {
        project_id: project,
        tenant_id: tenant,
        node_id: node,
        target_revision_id: a,
        target_revision_number: 1,
        current_revision_number: Some(2),
        project_name: "fixture".into(),
        container_name: name("a"),
        image_digest: image("a"),
        container_port: 8080,
        health_path: "/health".into(),
        resources: limits,
        env: BTreeMap::new(),
        site_id: Some(site),
        site_domain: Some("release.example.test".into()),
    };
    rollback.validate().unwrap();
    let restored = execute_deployment_rollback(&node_id, &rollback)
        .await
        .expect("rollback A");
    assert_eq!(restored.revision_id, a);
    assert!(restored.route_switched && !restored.uncertain);
    assert_response(&client, &url, "release-a").await;

    let bad = DeploymentRollbackPayload {
        target_revision_id: Uuid::new_v4(),
        target_revision_number: 3,
        current_revision_number: Some(1),
        container_name: name("bad"),
        image_digest: image("bad"),
        ..rollback.clone()
    };
    bad.validate().unwrap();
    let failure = execute_deployment_rollback(&node_id, &bad)
        .await
        .expect_err("unhealthy rollback");
    assert!(!failure.uncertain);
    assert!(failure.message.contains("active revision preserved"));
    assert_response(&client, &url, "release-a").await;
    let state: serde_json::Value = serde_json::from_slice(
        &std::fs::read(root.join("state").join(format!("{project}.json"))).unwrap(),
    )
    .unwrap();
    assert_eq!(state["active_revision_id"], a.to_string());
    assert!(state["in_flight_container_name"].is_null());
    let duplicate = execute_deployment_rollback(&node_id, &rollback)
        .await
        .expect("duplicate rollback");
    assert_eq!(duplicate.active_host_port, restored.active_host_port);
    assert_response(&client, &url, "release-a").await;
    println!("PASS: real proxy A -> B -> A; unhealthy rollback preserved A; duplicate idempotent");
}

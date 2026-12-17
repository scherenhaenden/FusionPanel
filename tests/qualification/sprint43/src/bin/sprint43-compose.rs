#![forbid(unsafe_code)]
use agent::build_compose_host::ComposeConfig;
use std::path::PathBuf;
use uuid::Uuid;

#[tokio::main]
async fn main() {
    assert_eq!(std::env::var("GITHUB_ACTIONS").as_deref(), Ok("true"));
    assert_eq!(
        std::env::var("RUNNER_ENVIRONMENT").as_deref(),
        Ok("github-hosted")
    );
    let project_id =
        Uuid::parse_str(&std::env::var("FP_S43_PROJECT").expect("project")).expect("project UUID");
    let compose = ComposeConfig {
        file: PathBuf::from("/opt/fp-s43/compose.yml"),
        project_id,
    };
    compose.up().await.expect("Compose up");
    assert!(compose.up().await.is_err(), "duplicate up must be rejected");
    compose.sleep().await.expect("Compose sleep");
    assert!(
        compose.sleep().await.is_err(),
        "already sleeping must be rejected"
    );
    compose.wake().await.expect("Compose wake");
    compose.sleep().await.expect("second Compose sleep");
    compose.wake().await.expect("second Compose wake");
    println!("Actual Compose driver up, sleep and wake completed.");
}

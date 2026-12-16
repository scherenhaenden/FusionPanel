#![forbid(unsafe_code)]
use agent::build_compose_host::{build_git_image, BuildConfig, BuildFlavor, ComposeConfig};
use agent::migration_driver::execute_migration_stage;
use agent::migration_telemetry_host::export_network_telemetry;
use fusionpanel_agent_protocol::{BuildHostAction, BuildHostPayload, MigrationStagePayload};
use std::path::PathBuf;
use uuid::Uuid;

async fn validate_inputs() {
    // Invalid inputs must be rejected before any external command or inventory access.
    let config = BuildConfig {
        project_id: Uuid::nil(),
        git_url: String::new(),
        revision: String::new(),
        scratch: PathBuf::from("/nonexistent"),
        flavor: BuildFlavor::Nixpacks,
    };
    assert!(build_git_image(&config).await.is_err());
    let compose = ComposeConfig {
        project_id: Uuid::nil(),
        file: PathBuf::from("/nonexistent"),
    };
    assert!(compose.up().await.is_err());
    let build = BuildHostPayload {
        tenant_id: Uuid::new_v4(),
        project_id: Uuid::new_v4(),
        node_id: Uuid::new_v4(),
        build_system: None,
        traceparent: None,
        action: BuildHostAction::Build {
            revision: "--help".into(),
        },
    };
    assert!(build.validate().is_err());
    let migration = MigrationStagePayload {
        plan_id: Uuid::nil(),
        domain: "example.test".into(),
        source_archive_path: "/nonexistent".into(),
        expected_sha256: "0".repeat(64),
        target_document_root: "/srv/fusionpanel/sites/example.test/target".into(),
        target_database_name: "fixture".into(),
    };
    assert!(execute_migration_stage(&migration).await.is_err());
}

#[tokio::test]
async fn rejects_invalid_host_requests() {
    validate_inputs().await;
}

#[tokio::main]
async fn main() {
    validate_inputs().await;
    let endpoint = std::env::var("FP_OTLP").expect("missing loopback receiver");
    let trace = export_network_telemetry(
        &endpoint,
        "00-12345678901234567890123456789012-1234567890123456-01",
    )
    .await
    .expect("OTLP export");
    println!("Local OTLP export completed with child trace {trace}");
}

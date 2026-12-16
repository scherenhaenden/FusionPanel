#![forbid(unsafe_code)]
use agent::build_compose_host::{build_git_image, BuildConfig, BuildFlavor, ComposeConfig};
use agent::migration_driver::execute_migration_stage;
use agent::migration_telemetry_host::export_network_telemetry;
use fusionpanel_agent_protocol::MigrationStagePayload;
use std::path::PathBuf;
use uuid::Uuid;

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("missing {name}"))
}

#[tokio::main]
async fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("build") => {
            let config = BuildConfig {
                project_id: Uuid::new_v4(),
                git_url: env("FP_GIT_URL"),
                revision: env("FP_GIT_REVISION"),
                scratch: PathBuf::from(env("FP_SCRATCH")),
                flavor: BuildFlavor::Buildpacks {
                    builder: env("FP_BUILDER"),
                },
            };
            let image = build_git_image(&config).await.expect("real build failed");
            println!("{}", serde_json::json!({"tag":image.tag,"id":image.id}));
        }
        Some("compose") => {
            let config = ComposeConfig {
                project_id: Uuid::parse_str(&env("FP_PROJECT")).unwrap(),
                file: PathBuf::from(env("FP_COMPOSE")),
            };
            config.up().await.expect("compose up");
            assert!(
                config.up().await.is_err(),
                "existing project must be protected"
            );
            config.sleep().await.expect("compose sleep");
            config.wake().await.expect("compose wake");
            println!("Compose lifecycle verified");
        }
        Some("telemetry") => {
            let trace = export_network_telemetry(
                &env("FP_OTLP"),
                "00-12345678901234567890123456789012-1234567890123456-01",
            )
            .await
            .expect("OTLP export");
            println!("{trace}");
        }
        Some("stage") => {
            let payload: MigrationStagePayload =
                serde_json::from_slice(&std::fs::read(env("FP_STAGE_PAYLOAD")).unwrap()).unwrap();
            let result = execute_migration_stage(&payload)
                .await
                .expect("migration stage");
            assert_eq!(result.checkpoint, "source_archive_staged");
            assert_eq!(
                result.verified_sha256.as_deref(),
                Some(payload.expected_sha256.as_str())
            );
            assert!(!result.cutover_active);
            println!("Migration stage verified");
        }
        _ => panic!("unknown acceptance mode"),
    }
}

#![forbid(unsafe_code)]
use agent::build_runtime::{build_helper_with_logs, HelperInput};
use std::io::Read;
#[tokio::main]
async fn main() {
    let mut input = Vec::new();
    if std::io::stdin()
        .take(16385)
        .read_to_end(&mut input)
        .is_err()
        || input.len() > 16384
    {
        std::process::exit(1);
    }
    let Ok(config) = serde_json::from_slice::<HelperInput>(&input) else {
        std::process::exit(1)
    };
    let (sender, log_task) = if config.wants_logs() {
        let (sender, mut receiver) = tokio::sync::mpsc::channel::<agent::build_logs::BuildLog>(64);
        let task = tokio::spawn(async move {
            while let Some(log) = receiver.recv().await {
                if let Ok(frame) = serde_json::to_string(&log) {
                    eprintln!("{}{frame}", agent::build_logs::FRAME_PREFIX);
                }
            }
        });
        (Some(sender), Some(task))
    } else {
        (None, None)
    };
    let result = build_helper_with_logs(config, sender).await;
    if let Some(task) = log_task {
        let _ = task.await;
    }
    match result {
        Ok(result) => println!("{result}"),
        Err(_) => std::process::exit(1),
    }
}

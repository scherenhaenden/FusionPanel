#![forbid(unsafe_code)]
use agent::build_runtime::{build_helper, HelperInput};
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
    match build_helper(config).await {
        Ok(result) => println!("{result}"),
        Err(_) => std::process::exit(1),
    }
}

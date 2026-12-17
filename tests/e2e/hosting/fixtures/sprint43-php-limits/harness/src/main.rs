#![forbid(unsafe_code)]
// Compile the production driver directly so the qualification uses its real
// configuration write, validation, reload and rollback implementation.
#[allow(dead_code)]
#[path = "../../../../../../../crates/agent/src/host_network.rs"]
mod host_network;

fn main() {
    let path = std::env::args_os().nth(1).expect("include path required");
    let rate = std::env::args()
        .nth(2)
        .expect("rate required")
        .parse()
        .expect("invalid rate");
    match host_network::apply_nginx_rate(std::path::Path::new(&path), rate) {
        Ok(()) => println!("applied"),
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(1);
        }
    }
}

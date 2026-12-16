#![forbid(unsafe_code)]
// Include the production modules directly, without substituting command runners.
#[path = "../../../crates/agent/src/quota_driver.rs"]
mod quota_driver;
#[path = "../../../crates/agent/src/host_network.rs"]
mod host_network;
#[path = "../../../crates/agent/src/host_security.rs"]
mod host_security;
use std::path::Path;
use uuid::Uuid;

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let result: Result<(), String> = match args.get(1).map(String::as_str) {
        Some("quota-set") | Some("quota-clear") => {
            let mount = Path::new("/mnt/fp-quota");
            let limits = if args[1] == "quota-set" {
                quota_driver::QuotaLimits { block_soft: 6144, block_hard: 8192, inode_soft: 0, inode_hard: 0 }
            } else {
                quota_driver::QuotaLimits { block_soft: 0, block_hard: 0, inode_soft: 0, inode_hard: 0 }
            };
            quota_driver::apply_user_quota(&quota_driver::SystemQuotaCommand, mount, mount, 1001, limits)
        }
        Some("network-set") | Some("network-clear") => {
            let dev = host_network::DedicatedInterface::new("fp-test").expect("fixed interface");
            let limit = host_network::EgressLimit { rate_bps: 1_000_000, burst_bytes: 16_384 };
            if args[1] == "network-set" { host_network::apply_egress(&dev, limit, None) }
            else { host_network::restore_egress(&dev, limit, None) }
        }
        Some("nginx-rate") => host_network::apply_nginx_rate(Path::new("/etc/nginx/conf.d/fp-rate.conf"), 4096),
        Some("security") => {
            use host_security::{apply_host_security, apply_site_service_security, HostSecurityConfig as C, SystemSecurityCommandRunner as R};
            let root = Path::new("/");
            let site = Uuid::parse_str("11111111-1111-4111-8111-111111111111").unwrap();
            let runner = &R;
            (|| {
                apply_host_security(root, &C::ModSecurity { enforce: true, rules_file: "/etc/nginx/fp-fixture-rules.conf".into() }, runner)?;
                apply_host_security(root, &C::Fail2ban { max_retry: 5, ban_seconds: 600 }, runner)?;
                apply_host_security(root, &C::ContentSecurityPolicy { image_origins: vec![] }, runner)?;
                apply_site_service_security(root, &C::SitesSlice { memory_max_mib: 256, cpu_weight: 100 }, &[site], runner)?;
                apply_site_service_security(root, &C::AppArmorSite { site_id: site }, &[site], runner)?;
                Ok(())
            })()
        }
        Some("rollback") => {
            use host_security::{apply_host_security, HostSecurityConfig as C, SystemSecurityCommandRunner as R};
            let path = Path::new("/etc/nginx/conf.d/fusionpanel-csp.conf");
            let before = std::fs::read(path).expect("existing CSP");
            if apply_host_security(Path::new("/"), &C::ContentSecurityPolicy {
                image_origins: vec!["https://example.test".into()]
            }, &R).is_ok() { Err("invalid Nginx configuration unexpectedly accepted".into()) }
            else if std::fs::read(path).map_err(|e| e.to_string())? != before { Err("CSP rollback did not restore file".into()) }
            else { Ok(()) }
        }
        _ => Err("unknown acceptance operation".into()),
    };
    result
}
fn main() {
    if let Err(error) = run() { eprintln!("acceptance failed: {error}"); std::process::exit(1); }
}

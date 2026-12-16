#![forbid(unsafe_code)]
//! Destructive integration fixture for an explicitly disposable hosted VM only.
use agent::{dns_mail_host as dns, php_wp_host as php, restic_driver as restic};
use std::path::Path;
use std::time::Duration;
use uuid::Uuid;

const SITE: &str = "11111111-1111-4111-8111-111111111111";
const STAGE: &str = "22222222-2222-4222-8222-222222222222";
const ROOT: &str = "/srv/fusionpanel/sites/11111111-1111-4111-8111-111111111111";

#[tokio::main]
async fn main() {
    assert_eq!(
        std::env::var("FUSIONPANEL_S42_CI").as_deref(),
        Ok("1"),
        "fixture requires the disposable CI runner"
    );
    assert_eq!(std::env::var("GITHUB_ACTIONS").as_deref(), Ok("true"));
    assert_eq!(
        std::env::var("RUNNER_ENVIRONMENT").as_deref(),
        Ok("github-hosted")
    );
    let step = std::env::args().nth(1).expect("fixture step required");
    let uid: u32 = std::fs::read_to_string("/srv/fusionpanel/s42-fixture.uid")
        .expect("fixture UID")
        .trim()
        .parse()
        .expect("valid UID");
    let site = Uuid::parse_str(SITE).unwrap();
    let result: Result<(), String> = match step.as_str() {
        "bind" => dns::sign_bind_zone(
            &dns::BindSigningConfig {
                domain: "bind.fixture.test".into(),
                unsigned_zone: "/etc/bind/fusionpanel-s42/unsigned.zone".into(),
                key_dir: "/etc/bind/fusionpanel-s42/keys".into(),
                signed_zone: "/etc/bind/fusionpanel-s42/signed.zone".into(),
            },
            &dns::SystemHostCommandRunner,
        ),
        "pdns" => dns::sign_powerdns_zone(
            &dns::PowerDnsSigningConfig {
                domain: "pdns.fixture.test".into(),
                config_dir: "/etc/fusionpanel-s42/pdns".into(),
                database: "/var/lib/fusionpanel-s42/pdns.sqlite".into(),
                local_port: 15353,
                allow_service_maintenance: true,
            },
            &dns::SystemHostCommandRunner,
        ),
        "mail" => dns::sync_mail_relay(
            &dns::MailRelayConfig {
                postfix_dir: "/etc/postfix".into(),
                rspamd_proxy_include: "/etc/rspamd/local.d/worker-proxy.inc".into(),
                relay_host: "relay.fixture.test".into(),
                relay_port: 587,
                milter_port: 11332,
            },
            &dns::SystemHostCommandRunner,
        ),
        "php" => {
            let version =
                std::fs::read_to_string("/srv/fusionpanel/s42-fixture.php-version").unwrap();
            let version = version.trim();
            php::apply_php_pool(
                &php::PhpPoolTarget {
                    site_id: site,
                    user: "fpfixture".into(),
                    uid,
                    nginx_user: "www-data".into(),
                    pool_directory: format!("/etc/php/{version}/fpm/pool.d").into(),
                    nginx_include: "/etc/nginx/fusionpanel-s42.inc".into(),
                    fpm_binary: format!("/usr/sbin/php-fpm{version}").into(),
                    fpm_config: format!("/etc/php/{version}/fpm/php-fpm.conf").into(),
                    fpm_service: format!("php{version}-fpm.service"),
                },
                &php::SystemHostCommandRunner,
            )
        }
        "wordpress" => php::wordpress_action(
            "fpfixture",
            uid,
            Path::new(ROOT),
            Path::new("/usr/local/bin/wp"),
            php::WordPressAction::VerifyCoreChecksums,
            &php::SystemHostCommandRunner,
        ),
        "redis" => php::enable_isolated_redis(
            "fpfixture",
            uid,
            Path::new(ROOT),
            Path::new("/usr/local/bin/wp"),
            site,
            Path::new(&format!("/run/fusionpanel/redis/{SITE}.sock")),
            &php::SystemHostCommandRunner,
        ),
        "stage" => php::stage_wordpress_core(
            "fpfixture",
            uid,
            Path::new("/srv/fusionpanel/staging"),
            Uuid::parse_str(STAGE).unwrap(),
            Path::new("/usr/local/bin/wp"),
            "6.8.2",
            "en_US",
            &php::SystemHostCommandRunner,
        )
        .map(|_| ()),
        "restic" => {
            let driver = restic::Restic {
                repository: restic::Repository::Local("/var/lib/fusionpanel-s42/restic".into()),
                credentials: restic::Credentials {
                    password: "disposable-s42-fixture-password".into(),
                    aws_access_key: None,
                    aws_secret_key: None,
                    b2_account_id: None,
                    b2_account_key: None,
                    google_credentials_file: None,
                    ssh_auth_sock: None,
                },
                timeout: Duration::from_secs(180),
            };
            match driver.backup(Path::new(ROOT), "s42-fixture").await {
                Ok(snapshot) => {
                    driver
                        .restore_staged(
                            &snapshot.id,
                            "s42-fixture",
                            Path::new("/srv/fusionpanel/staging/restored"),
                        )
                        .await
                }
                Err(error) => Err(error),
            }
        }
        _ => Err("unknown fixture step".into()),
    };
    if let Err(error) = result {
        eprintln!("{step} failed: {error}");
        std::process::exit(1);
    }
    println!("{step} driver completed");
}

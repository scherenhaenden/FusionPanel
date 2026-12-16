//! Version 3 host service dispatch. Request identities resolve only through
//! the root-managed local inventory. No request supplies paths or secrets.
#![forbid(unsafe_code)]
use crate::{dns_mail_host as dm, php_wp_host as php, restic_driver as restic};
use fusionpanel_agent_protocol::host_v3::{HostServiceRequest, ServiceOperation, WordPressAction};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio::sync::Semaphore;
use uuid::Uuid;

static SLOTS: OnceLock<Arc<Semaphore>> = OnceLock::new();

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Inventory {
    node_id: Uuid,
    sites: Vec<Site>,
    #[serde(default)]
    zones: Vec<Zone>,
    #[serde(default)]
    mail: Vec<Mail>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Site {
    tenant_id: Uuid,
    site_id: Uuid,
    source: PathBuf,
    restore_root: PathBuf,
    repository: Option<Repository>,
    credentials: Option<Credentials>,
    php: Option<Php>,
    wordpress: Option<WordPress>,
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Repository {
    Local {
        path: PathBuf,
    },
    Sftp {
        user: String,
        host: String,
        path: String,
    },
    B2 {
        bucket: String,
        path: String,
    },
    Gcs {
        bucket: String,
        path: String,
    },
    S3 {
        endpoint: String,
        bucket: String,
        path: String,
    },
}
impl From<Repository> for restic::Repository {
    fn from(r: Repository) -> Self {
        match r {
            Repository::Local { path } => Self::Local(path),
            Repository::Sftp { user, host, path } => Self::Sftp { user, host, path },
            Repository::B2 { bucket, path } => Self::B2 { bucket, path },
            Repository::Gcs { bucket, path } => Self::Gcs { bucket, path },
            Repository::S3 {
                endpoint,
                bucket,
                path,
            } => Self::S3 {
                endpoint,
                bucket,
                path,
            },
        }
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Credentials {
    password: String,
    aws_access_key: Option<String>,
    aws_secret_key: Option<String>,
    b2_account_id: Option<String>,
    b2_account_key: Option<String>,
    google_credentials_file: Option<PathBuf>,
    ssh_auth_sock: Option<PathBuf>,
    s3_ca_file: Option<PathBuf>,
    sftp_transport: Option<SftpTransport>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SftpTransport {
    port: u16,
    identity_file: PathBuf,
    known_hosts: PathBuf,
}
impl From<Credentials> for restic::Credentials {
    fn from(c: Credentials) -> Self {
        Self {
            password: c.password,
            aws_access_key: c.aws_access_key,
            aws_secret_key: c.aws_secret_key,
            b2_account_id: c.b2_account_id,
            b2_account_key: c.b2_account_key,
            google_credentials_file: c.google_credentials_file,
            ssh_auth_sock: c.ssh_auth_sock,
            s3_ca_file: c.s3_ca_file,
            sftp_transport: c.sftp_transport.map(|t| restic::SftpTransport {
                port: t.port,
                identity_file: t.identity_file,
                known_hosts: t.known_hosts,
            }),
        }
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Php {
    user: String,
    uid: u32,
    nginx_user: String,
    pool_directory: PathBuf,
    nginx_include: PathBuf,
    fpm_binary: PathBuf,
    fpm_config: PathBuf,
    fpm_service: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WordPress {
    user: String,
    uid: u32,
    root: PathBuf,
    binary: PathBuf,
    redis_socket: Option<PathBuf>,
    stage: Option<WordPressStage>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WordPressStage {
    parent: PathBuf,
    version: String,
    locale: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Zone {
    zone_id: Uuid,
    domain: String,
    unsigned_zone: Option<PathBuf>,
    key_dir: Option<PathBuf>,
    signed_zone: Option<PathBuf>,
    powerdns: Option<PowerDns>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PowerDns {
    config_dir: PathBuf,
    database: PathBuf,
    local_port: u16,
    #[serde(default)]
    allow_service_maintenance: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Mail {
    domain_id: Uuid,
    postfix_dir: PathBuf,
    rspamd_proxy_include: PathBuf,
    relay_host: String,
    relay_port: u16,
    milter_port: u16,
}

// Prevent inventory aliases from defeating per-site PHP isolation.
fn validate_php_boundaries(sites: &[Site]) -> Result<(), String> {
    for (index, site) in sites.iter().enumerate() {
        for other in &sites[..index] {
            if (site.php.is_some() || other.php.is_some())
                && (site.source.starts_with(&other.source)
                    || other.source.starts_with(&site.source))
            {
                return Err("overlapping site roots cannot be used with PHP pools".into());
            }
            if let (Some(a), Some(b)) = (&site.php, &other.php) {
                if a.uid == b.uid
                    || a.user == b.user
                    || a.nginx_user == b.user
                    || b.nginx_user == a.user
                {
                    return Err("PHP pools require distinct site identities".into());
                }
            }
        }
    }
    Ok(())
}

fn inventory() -> Result<Inventory, String> {
    let path = PathBuf::from(
        std::env::var_os("FUSIONPANEL_SERVICE_INVENTORY")
            .ok_or("service inventory not configured")?,
    );
    if !path.is_absolute()
        || std::fs::canonicalize(&path).map_err(|_| "invalid inventory path")? != path
    {
        return Err("invalid inventory path".into());
    }
    for p in path.ancestors() {
        let m = std::fs::symlink_metadata(p).map_err(|_| "invalid inventory metadata")?;
        if m.uid() != 0
            || m.mode() & 0o022 != 0
            || (p != path && !m.is_dir())
            || (p == path && (!m.is_file() || m.mode() & 0o777 != 0o600))
        {
            return Err("inventory must be root-owned and protected with mode 0600".into());
        }
    }
    let file = std::fs::File::open(&path).map_err(|_| "cannot open inventory")?;
    let mut bytes = Vec::new();
    file.take(1_048_577)
        .read_to_end(&mut bytes)
        .map_err(|_| "cannot read inventory")?;
    if bytes.len() > 1_048_576 {
        return Err("inventory exceeds size limit".into());
    }
    let data: Inventory =
        serde_json::from_slice(&bytes).map_err(|_| "invalid service inventory")?;
    let mut sites = HashSet::new();
    let mut zones = HashSet::new();
    let mut mail = HashSet::new();
    if data.node_id.is_nil()
        || data
            .sites
            .iter()
            .any(|s| s.tenant_id.is_nil() || s.site_id.is_nil() || !sites.insert(s.site_id))
        || data
            .zones
            .iter()
            .any(|z| z.zone_id.is_nil() || !zones.insert(z.zone_id))
        || data
            .mail
            .iter()
            .any(|m| m.domain_id.is_nil() || !mail.insert(m.domain_id))
    {
        return Err("invalid or duplicate inventory identity".into());
    }
    validate_php_boundaries(&data.sites)?;
    Ok(data)
}
fn site(data: &mut Inventory, tenant: Uuid, site: Uuid) -> Result<Site, String> {
    let index = data
        .sites
        .iter()
        .position(|s| s.tenant_id == tenant && s.site_id == site)
        .ok_or("site not found in service inventory")?;
    Ok(data.sites.swap_remove(index))
}
fn tag(tenant: Uuid, site: Uuid) -> String {
    format!("fp-{tenant}-{site}")
}
fn restic_for(s: &mut Site) -> Result<restic::Restic, String> {
    Ok(restic::Restic {
        repository: s
            .repository
            .take()
            .ok_or("backup repository not configured")?
            .into(),
        credentials: s
            .credentials
            .take()
            .ok_or("backup credentials not configured")?
            .into(),
        timeout: Duration::from_secs(3600),
    })
}
fn failed(_: String) -> String {
    "host service operation failed; inspect local service state".into()
}

/// At most one service operation may run at a time. Blocking drivers keep
/// their permit even if the caller disconnects.
pub async fn dispatch(expected_node: Uuid, request: &HostServiceRequest) -> Result<Value, String> {
    request.validate().map_err(|_| "invalid service request")?;
    if expected_node.is_nil() || request.node_id != expected_node {
        return Err("node mismatch".into());
    }
    let permit = SLOTS
        .get_or_init(|| Arc::new(Semaphore::new(1)))
        .clone()
        .try_acquire_owned()
        .map_err(|_| "host service capacity exhausted")?;
    let permit = Arc::new(permit);
    let load_permit = permit.clone();
    let mut data = tokio::task::spawn_blocking(move || {
        let _permit = load_permit;
        inventory()
    })
    .await
    .map_err(|_| "inventory task failed")??;
    if data.node_id != expected_node {
        return Err("inventory node mismatch".into());
    }
    let request_id = request.request_id;
    match request.operation.clone() {
        ServiceOperation::BackupCreate { tenant_id, site_id } => {
            let mut s = site(&mut data, tenant_id, site_id)?;
            let r = restic_for(&mut s)?;
            let snapshot = r
                .backup(&s.source, &tag(tenant_id, site_id))
                .await
                .map_err(failed)?;
            Ok(json!({"snapshot_id": snapshot.id}))
        }
        ServiceOperation::BackupRestore {
            tenant_id,
            site_id,
            snapshot_id,
            restore_id,
        } => {
            let mut s = site(&mut data, tenant_id, site_id)?;
            let r = restic_for(&mut s)?;
            let destination = s.restore_root.join(restore_id.to_string());
            r.restore_staged(
                &snapshot_id,
                &tag(tenant_id, site_id),
                &s.source,
                &destination,
            )
            .await
            .map_err(failed)?;
            Ok(json!({"status":"restored", "restore_id": restore_id}))
        }
        operation => tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let _host_lock = crate::host_runtime::HOST_OPERATION_LOCK
                .lock()
                .map_err(|_| "host operation lock poisoned")?;
            match operation {
                ServiceOperation::DnsSign { zone_id } => {
                    let z = data
                        .zones
                        .into_iter()
                        .find(|z| z.zone_id == zone_id)
                        .ok_or("zone not found")?;
                    if let Some(p) = z.powerdns {
                        if z.unsigned_zone.is_some()
                            || z.key_dir.is_some()
                            || z.signed_zone.is_some()
                        {
                            return Err("ambiguous DNS backend".into());
                        }
                        let config = dm::PowerDnsSigningConfig {
                            domain: z.domain,
                            config_dir: p.config_dir,
                            database: p.database,
                            local_port: p.local_port,
                            allow_service_maintenance: p.allow_service_maintenance,
                        };
                        dm::sign_powerdns_zone(&config, &dm::SystemHostCommandRunner)
                            .map_err(failed)?;
                    } else {
                        let config = dm::BindSigningConfig {
                            domain: z.domain,
                            unsigned_zone: z
                                .unsigned_zone
                                .ok_or("BIND unsigned zone not configured")?,
                            key_dir: z.key_dir.ok_or("BIND key directory not configured")?,
                            signed_zone: z.signed_zone.ok_or("BIND signed zone not configured")?,
                        };
                        dm::sign_bind_zone(&config, &dm::SystemHostCommandRunner)
                            .map_err(failed)?;
                    }
                }
                ServiceOperation::MailRelay { domain_id } => {
                    let m = data
                        .mail
                        .into_iter()
                        .find(|m| m.domain_id == domain_id)
                        .ok_or("mail domain not found")?;
                    let config = dm::MailRelayConfig {
                        postfix_dir: m.postfix_dir,
                        rspamd_proxy_include: m.rspamd_proxy_include,
                        relay_host: m.relay_host,
                        relay_port: m.relay_port,
                        milter_port: m.milter_port,
                    };
                    dm::sync_mail_relay(&config, &dm::SystemHostCommandRunner).map_err(failed)?;
                }
                ServiceOperation::PhpPool { tenant_id, site_id } => {
                    let site = site(&mut data, tenant_id, site_id)?;
                    let p = site.php.ok_or("PHP pool not configured")?;
                    let config = php::PhpPoolTarget {
                        site_id,
                        user: p.user,
                        uid: p.uid,
                        nginx_user: p.nginx_user,
                        site_root: site.source,
                        pool_directory: p.pool_directory,
                        nginx_include: p.nginx_include,
                        fpm_binary: p.fpm_binary,
                        fpm_config: p.fpm_config,
                        fpm_service: p.fpm_service,
                    };
                    php::apply_php_pool(&config, &php::SystemHostCommandRunner).map_err(failed)?;
                }
                ServiceOperation::WordPress {
                    tenant_id,
                    site_id,
                    action,
                } => {
                    let w = site(&mut data, tenant_id, site_id)?
                        .wordpress
                        .ok_or("WordPress not configured")?;
                    if matches!(action, WordPressAction::StageCoreRepair) {
                        let stage = w.stage.ok_or("WordPress staging not configured")?;
                        php::stage_wordpress_core(
                            &w.user,
                            w.uid,
                            php::WordPressStage {
                                parent: &stage.parent,
                                id: request_id,
                                version: &stage.version,
                                locale: &stage.locale,
                            },
                            &w.binary,
                            &php::SystemHostCommandRunner,
                        )
                        .map_err(failed)?;
                        return Ok(json!({"status":"staged", "stage_id": request_id}));
                    }
                    if matches!(action, WordPressAction::RedisEnable) {
                        let socket = w
                            .redis_socket
                            .ok_or("isolated Redis socket not configured")?;
                        php::enable_isolated_redis(
                            &w.user,
                            w.uid,
                            &w.root,
                            &w.binary,
                            site_id,
                            &socket,
                            &php::SystemHostCommandRunner,
                        )
                        .map_err(failed)?;
                        return Ok(json!({"status":"completed"}));
                    }
                    let action = match action {
                        WordPressAction::VerifyCoreChecksums => {
                            php::WordPressAction::VerifyCoreChecksums
                        }
                        WordPressAction::RedisDisable => php::WordPressAction::RedisDisable,
                        WordPressAction::CacheFlush => php::WordPressAction::CacheFlush,
                        WordPressAction::StageCoreRepair | WordPressAction::RedisEnable => {
                            unreachable!()
                        }
                    };
                    php::wordpress_action(
                        &w.user,
                        w.uid,
                        &w.root,
                        &w.binary,
                        action,
                        &php::SystemHostCommandRunner,
                    )
                    .map_err(failed)?;
                }
                _ => return Err("unexpected service operation".into()),
            }
            Ok(json!({"status":"completed"}))
        })
        .await
        .map_err(|_| "host service task failed")?,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn php_site(id: u128, uid: u32, user: &str, source: &str) -> Site {
        serde_json::from_value(json!({
            "tenant_id": Uuid::from_u128(id), "site_id": Uuid::from_u128(id),
            "source": source, "restore_root": "/srv/fusionpanel/restores",
            "php": {"user": user, "uid": uid, "nginx_user": "nginx",
                "pool_directory": "/etc/php/pool.d", "nginx_include": "/etc/nginx/site.conf",
                "fpm_binary": "/usr/sbin/php-fpm", "fpm_config": "/etc/php/fpm.conf",
                "fpm_service": "php8.3-fpm.service"}
        }))
        .unwrap()
    }
    #[test]
    fn rejects_shared_php_inventory() {
        let a = php_site(1, 1001, "sitea", "/srv/fusionpanel/sites/a");
        let b = php_site(2, 1002, "siteb", "/srv/fusionpanel/sites/b");
        assert!(validate_php_boundaries(&[a, b]).is_ok());
        let a = php_site(1, 1001, "sitea", "/srv/fusionpanel/sites/a");
        let b = php_site(2, 1001, "siteb", "/srv/fusionpanel/sites/b");
        assert!(validate_php_boundaries(&[a, b]).is_err());
        let a = php_site(1, 1001, "sitea", "/srv/fusionpanel/sites/a");
        let b = php_site(2, 1002, "siteb", "/srv/fusionpanel/sites/a/nested");
        assert!(validate_php_boundaries(&[a, b]).is_err());
    }
    #[tokio::test]
    async fn rejects_wrong_node_before_loading_inventory() {
        let request = HostServiceRequest {
            version: 3,
            request_id: Uuid::new_v4(),
            node_id: Uuid::new_v4(),
            operation: ServiceOperation::DnsSign {
                zone_id: Uuid::new_v4(),
            },
        };
        assert!(dispatch(Uuid::new_v4(), &request).await.is_err());
    }
}

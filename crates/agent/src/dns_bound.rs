#![forbid(unsafe_code)]

use super::{build_dns_query, read_dns_name, render_zone_file, skip_dns_name, UuidSocketWrapper};
use fusionpanel_agent_protocol::DnsZoneApplyBoundPayload;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;
use uuid::Uuid;

const MAX_ZONE_BYTES: u64 = 1024 * 1024;

struct RemoveOnDrop(PathBuf);
impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn trusted_file(variable: &str, fallback: Option<&str>) -> Result<PathBuf, String> {
    let path = std::env::var_os(variable)
        .map(PathBuf::from)
        .or_else(|| fallback.map(PathBuf::from))
        .ok_or_else(|| format!("{variable} is required"))?;
    if !path.is_absolute() || !path.is_file() {
        return Err(format!("{variable} must be an existing absolute file"));
    }
    fs::canonicalize(path).map_err(|_| format!("invalid {variable}"))
}

fn create_file(path: &Path, data: &[u8], original: &fs::Metadata) -> Result<(), String> {
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts
        .open(path)
        .map_err(|_| "cannot create exclusive DNS file".to_string())?;
    let result = (|| {
        let meta = file
            .metadata()
            .map_err(|_| "cannot inspect DNS file".to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if meta.uid() != original.uid() || meta.gid() != original.gid() {
                return Err("DNS file ownership would change".to_string());
            }
        }
        #[cfg(not(unix))]
        return Err("bound DNS requires Unix file ownership".to_string());
        #[cfg(unix)]
        {
            file.write_all(data)
                .map_err(|_| "cannot write DNS file".to_string())?;
            file.set_permissions(original.permissions())
                .map_err(|_| "cannot preserve DNS permissions".to_string())?;
            file.sync_all()
                .map_err(|_| "cannot sync DNS file".to_string())
        }
    })();
    if result.is_err() {
        let _ = fs::remove_file(path);
    }
    result
}

async fn command(program: &Path, args: &[&std::ffi::OsStr]) -> Result<(), String> {
    let mut child = Command::new(program);
    child
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let status = tokio::time::timeout(Duration::from_secs(15), child.status())
        .await
        .map_err(|_| "DNS command timed out".to_string())?
        .map_err(|_| "DNS command could not start".to_string())?;
    if !status.success() {
        return Err("DNS command failed".to_string());
    }
    Ok(())
}

async fn serial(addr: SocketAddr, domain: &str) -> Result<u32, String> {
    let id = 0x4651;
    let query = build_dns_query(id, domain, 6)?;
    let pkt = UuidSocketWrapper::bind_and_query(&addr.to_string(), &query).await?;
    if pkt.len() < 12 {
        return Err("short SOA response".into());
    }
    let word = |p: usize| u16::from_be_bytes([pkt[p], pkt[p + 1]]);
    let flags = word(2);
    if word(0) != id
        || flags & 0x8400 != 0x8400
        || flags & 0x7a0f != 0
        || word(4) != 1
        || word(6) == 0
    {
        return Err("non-authoritative SOA response".into());
    }
    if !read_dns_name(&pkt, 12)?.eq_ignore_ascii_case(domain) {
        return Err("SOA question mismatch".into());
    }
    let mut pos = skip_dns_name(&pkt, 12)?;
    if pos + 4 > pkt.len() || word(pos) != 6 || word(pos + 2) != 1 {
        return Err("SOA question mismatch".into());
    }
    pos += 4;
    for _ in 0..word(6) {
        let owner = read_dns_name(&pkt, pos)?;
        pos = skip_dns_name(&pkt, pos)?;
        if pos + 10 > pkt.len() {
            return Err("short SOA answer".into());
        }
        let kind = word(pos);
        let class = word(pos + 2);
        let len = word(pos + 8) as usize;
        pos += 10;
        let end = pos + len;
        if end > pkt.len() {
            return Err("short SOA data".into());
        }
        if kind == 6 && class == 1 && owner.eq_ignore_ascii_case(domain) {
            let at = skip_dns_name(&pkt, skip_dns_name(&pkt, pos)?)?;
            if at + 20 != end {
                return Err("invalid SOA data".into());
            }
            return Ok(u32::from_be_bytes([
                pkt[at],
                pkt[at + 1],
                pkt[at + 2],
                pkt[at + 3],
            ]));
        }
        pos = end;
    }
    Err("SOA answer missing".into())
}

async fn wait_serial(addr: SocketAddr, domain: &str, expected: u32) -> Result<(), String> {
    for _ in 0..8 {
        if serial(addr, domain).await.ok() == Some(expected) {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    Err("authoritative SOA serial did not match".into())
}

fn sync_dir(dir: &Path) -> Result<(), String> {
    File::open(dir)
        .and_then(|f| f.sync_all())
        .map_err(|_| "cannot sync DNS directory".into())
}

/// Apply only to an existing, canonical managed zone. A durable rollback copy
/// remains on disk if recovery cannot be verified.
pub async fn execute_bound_dns_apply(
    request: &DnsZoneApplyBoundPayload,
    node: Uuid,
) -> Result<(), String> {
    request
        .validate()
        .map_err(|_| "invalid bound DNS request".to_string())?;
    if request.node_id != node {
        return Err("wrong DNS node".into());
    }
    let dir = fs::canonicalize(super::zones_dir())
        .map_err(|_| "managed DNS directory missing".to_string())?;
    if !dir.is_dir() {
        return Err("managed DNS directory missing".into());
    }
    let domain = &request.desired.domain;
    let zone = dir.join(format!("db.{domain}"));
    let lock = dir.join(format!("db.{domain}.fp-lock"));
    let backup = dir.join(format!("db.{domain}.fp-rollback"));
    let _lock_file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&lock)
        .map_err(|_| "DNS zone is locked or requires recovery".to_string())?;
    let _lock = RemoveOnDrop(lock);
    if backup.exists() {
        return Err("DNS zone requires rollback recovery".into());
    }
    let metadata = fs::symlink_metadata(&zone).map_err(|_| "managed zone missing".to_string())?;
    if !metadata.file_type().is_file() || metadata.len() > MAX_ZONE_BYTES {
        return Err("managed zone is not a bounded regular file".into());
    }
    let mut old = Vec::new();
    File::open(&zone)
        .and_then(|f| f.take(MAX_ZONE_BYTES + 1).read_to_end(&mut old))
        .map_err(|_| "cannot read managed zone".to_string())?;
    if old.len() as u64 > MAX_ZONE_BYTES || old != render_zone_file(&request.previous).as_bytes() {
        return Err("managed zone differs from the expected previous configuration".into());
    }
    let check = trusted_file(
        "FUSIONPANEL_DNS_BOUND_CHECKZONE",
        Some("/usr/sbin/named-checkzone"),
    )?;
    let rndc = trusted_file("FUSIONPANEL_DNS_BOUND_RNDC", Some("/usr/sbin/rndc"))?;
    let rndc_conf = trusted_file("FUSIONPANEL_DNS_BOUND_RNDC_CONF", None)?;
    let addr: SocketAddr = std::env::var("FUSIONPANEL_DNS_PROBE_ADDR")
        .unwrap_or_else(|_| "127.0.0.1:53".into())
        .parse()
        .map_err(|_| "invalid DNS probe address".to_string())?;
    if !addr.ip().is_loopback() {
        return Err("bound DNS requires a loopback authority".into());
    }
    if serial(addr, domain).await? != request.previous.serial {
        return Err("authoritative zone serial differs from expected".into());
    }
    let stage = dir.join(format!("db.{domain}.fp-stage-{}", Uuid::new_v4()));
    create_file(
        &stage,
        render_zone_file(&request.desired).as_bytes(),
        &metadata,
    )?;
    let _stage = RemoveOnDrop(stage.clone());
    command(&check, &[domain.as_ref(), stage.as_os_str()]).await?;
    create_file(&backup, &old, &metadata)?;
    sync_dir(&dir)?;
    fs::rename(&stage, &zone).map_err(|_| "cannot install staged DNS zone".to_string())?;
    let installed = async {
        sync_dir(&dir)?;
        command(
            &rndc,
            &[
                "-c".as_ref(),
                rndc_conf.as_os_str(),
                "reload".as_ref(),
                domain.as_ref(),
            ],
        )
        .await?;
        wait_serial(addr, domain, request.desired.serial).await
    }
    .await;
    if installed.is_ok() {
        fs::remove_file(&backup).map_err(|_| "cannot remove DNS rollback copy".to_string())?;
        sync_dir(&dir)?;
        return Ok(());
    }
    // Preserve the durable copy until the previous authoritative serial is verified.
    let restore = dir.join(format!("db.{domain}.fp-restore-{}", Uuid::new_v4()));
    create_file(&restore, &old, &metadata)?;
    let _restore = RemoveOnDrop(restore.clone());
    fs::rename(&restore, &zone).map_err(|_| "DNS rollback installation failed".to_string())?;
    sync_dir(&dir)?;
    command(
        &rndc,
        &[
            "-c".as_ref(),
            rndc_conf.as_os_str(),
            "reload".as_ref(),
            domain.as_ref(),
        ],
    )
    .await
    .map_err(|_| "DNS rollback reload failed; recovery required".to_string())?;
    wait_serial(addr, domain, request.previous.serial)
        .await
        .map_err(|_| "DNS rollback verification failed; recovery required".to_string())?;
    fs::remove_file(&backup).map_err(|_| "cannot remove verified rollback copy".to_string())?;
    sync_dir(&dir)?;
    Err("DNS apply failed; previous zone restored and verified".into())
}

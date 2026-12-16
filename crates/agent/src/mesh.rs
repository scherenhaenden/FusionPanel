//! Optional mTLS client identity and operator-initiated WireGuard enrollment.
#![forbid(unsafe_code)]
use base64::{engine::general_purpose::STANDARD, Engine};
use reqwest::{Certificate, ClientBuilder, Identity, Url};
use serde::Deserialize;
use std::{
    io::{self, Read},
    net::{IpAddr, SocketAddr},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Mutex,
    time::{Duration, Instant},
};

fn protected(path: &Path, secret: bool) -> io::Result<Vec<u8>> {
    if !path.is_absolute() || std::fs::canonicalize(path)? != path {
        return Err(io::Error::other("mesh path must be canonical"));
    }
    for p in path.ancestors() {
        let m = std::fs::symlink_metadata(p)?;
        if m.uid() != 0 || m.mode() & 0o022 != 0 {
            return Err(io::Error::other(
                "mesh path must be root-owned and protected",
            ));
        }
    }
    let m = std::fs::metadata(path)?;
    if !m.is_file() || m.len() > 1024 * 1024 || secret && m.mode() & 0o077 != 0 {
        return Err(io::Error::other("invalid mesh file permissions or size"));
    }
    std::fs::read(path)
}

/// Configure certificate validation and client authentication together.
/// Any partial configuration fails closed, including for loopback.
pub fn configure_client(builder: ClientBuilder, url: &Url) -> Result<ClientBuilder, String> {
    let names = [
        "FUSIONPANEL_MESH_CA",
        "FUSIONPANEL_MESH_CLIENT_CERT",
        "FUSIONPANEL_MESH_CLIENT_KEY",
    ];
    let paths: Vec<_> = names.iter().map(std::env::var_os).collect();
    if paths.iter().all(Option::is_none) {
        return Ok(builder);
    }
    if paths.iter().any(Option::is_none)
        || url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("mesh requires HTTPS and complete client credentials".into());
    }
    let read = |i: usize, secret| -> Result<Vec<u8>, String> {
        protected(
            &PathBuf::from(paths[i].as_ref().ok_or("missing mesh file")?),
            secret,
        )
        .map_err(|e| e.to_string())
    };
    configure_client_from_bytes(
        builder,
        url,
        &read(0, false)?,
        &read(1, false)?,
        &read(2, true)?,
    )
}

// The production entry point always validates protected files before calling this.
pub(crate) fn configure_client_from_bytes(
    mut builder: ClientBuilder,
    url: &Url,
    ca: &[u8],
    cert: &[u8],
    key: &[u8],
) -> Result<ClientBuilder, String> {
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
        return Err("mesh requires HTTPS and complete client credentials".into());
    }
    let ca = Certificate::from_pem_bundle(ca).map_err(|_| "invalid mesh CA")?;
    if ca.is_empty() {
        return Err("empty mesh CA".into());
    }
    let mut identity = cert.to_vec();
    identity.push(b'\n');
    identity.extend(key);
    let identity = Identity::from_pem(&identity).map_err(|_| "invalid mesh identity")?;
    builder = builder.tls_certs_only(ca).identity(identity).no_proxy();
    Ok(builder)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireGuardEnrollment {
    pub interface: String,
    pub peer_public_key: String,
    pub peer_endpoint: SocketAddr,
    /// Only a single host route is permitted.
    pub peer_ip: IpAddr,
}

fn public_key(s: &str) -> bool {
    STANDARD
        .decode(s)
        .is_ok_and(|bytes| bytes.len() == 32 && bytes.iter().any(|b| *b != 0))
}

fn command(program: &str, args: &[&str]) -> Result<String, String> {
    let binary = match program {
        "wg" => "/usr/bin/wg",
        "ip" => "/usr/sbin/ip",
        _ => return Err("unsupported mesh command".into()),
    };
    let mut child = Command::new(binary)
        .env_clear()
        .env("PATH", "/usr/bin:/usr/sbin:/bin:/sbin")
        .env("LC_ALL", "C")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("{program}: {e}"))?;
    let stdout = child.stdout.take().ok_or("missing command stdout")?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let result = stdout.take(65537).read_to_end(&mut bytes).map(|_| bytes);
        let _ = tx.send(result);
    });
    let bytes = match rx.recv_timeout(Duration::from_secs(10)) {
        Ok(Ok(bytes)) if bytes.len() <= 65536 => bytes,
        _ => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("{program} output exceeded limit or timed out"));
        }
    };
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(status) if status.success() => break,
            Some(status) => return Err(format!("{program} exited with {status}")),
            None if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{program} timed out"));
            }
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    }
    String::from_utf8(bytes).map_err(|_| "invalid command output".into())
}

fn contains_ip(cidr: &str, ip: IpAddr) -> Result<bool, String> {
    let (addr, prefix) = cidr.split_once('/').ok_or("invalid existing allowed IP")?;
    let addr: IpAddr = addr.parse().map_err(|_| "invalid existing allowed IP")?;
    let prefix: u32 = prefix.parse().map_err(|_| "invalid existing prefix")?;
    match (addr, ip) {
        (IpAddr::V4(a), IpAddr::V4(b)) if prefix <= 32 => {
            let mask = if prefix == 0 {
                0
            } else {
                u32::MAX << (32 - prefix)
            };
            Ok(u32::from(a) & mask == u32::from(b) & mask)
        }
        (IpAddr::V6(a), IpAddr::V6(b)) if prefix <= 128 => {
            let mask = if prefix == 0 {
                0
            } else {
                u128::MAX << (128 - prefix)
            };
            Ok(u128::from(a) & mask == u128::from(b) & mask)
        }
        (IpAddr::V4(_), IpAddr::V6(_)) if prefix <= 32 => Ok(false),
        (IpAddr::V6(_), IpAddr::V4(_)) if prefix <= 128 => Ok(false),
        _ => Err("invalid existing prefix".into()),
    }
}

/// Add a new peer on a pre-provisioned dedicated interface. The inventory and
/// OS route must already be configured by the operator. Existing peers are never
/// overwritten. This changes runtime state only and does not persist wg-quick config.
pub fn enroll_wireguard(inventory: &Path) -> Result<(), String> {
    static LOCK: Mutex<()> = Mutex::new(());
    let _guard = LOCK.lock().map_err(|_| "mesh lock poisoned")?;
    let bytes = protected(inventory, true).map_err(|e| e.to_string())?;
    let config: WireGuardEnrollment =
        serde_json::from_slice(&bytes).map_err(|_| "invalid WireGuard inventory")?;
    let iface = config.interface.as_str();
    if !iface.starts_with("fpwg")
        || iface.len() > 15
        || iface.len() <= 4
        || !iface
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        || !public_key(&config.peer_public_key)
        || config.peer_endpoint.port() == 0
        || config.peer_endpoint.ip().is_unspecified()
        || config.peer_endpoint.ip().is_multicast()
        || config.peer_ip.is_unspecified()
        || config.peer_ip.is_multicast()
    {
        return Err("invalid WireGuard enrollment".into());
    }
    let local_key = command("wg", &["show", iface, "public-key"])?;
    if !public_key(local_key.trim()) || local_key.trim() == config.peer_public_key {
        return Err("interface key missing or peer key matches local key".into());
    }
    let peers = command("wg", &["show", iface, "allowed-ips"])?;
    for line in peers.lines() {
        let mut fields = line.split_whitespace();
        let key = fields.next().ok_or("invalid WireGuard peer")?;
        if key == config.peer_public_key {
            return Err("peer already exists".into());
        }
        for cidr in fields.flat_map(|s| s.split(',')) {
            if cidr != "(none)" && !cidr.is_empty() && contains_ip(cidr, config.peer_ip)? {
                return Err("peer address overlaps an existing peer".into());
            }
        }
    }
    let ip = config.peer_ip.to_string();
    let route = command("ip", &["-j", "route", "get", &ip])?;
    let route: serde_json::Value =
        serde_json::from_str(&route).map_err(|_| "invalid route response")?;
    let routes = route.as_array().ok_or("invalid route response")?;
    if routes.len() != 1 || routes[0]["dev"].as_str() != Some(iface) {
        return Err("peer route does not use the dedicated interface".into());
    }
    let cidr = format!("{ip}/{}", if config.peer_ip.is_ipv4() { 32 } else { 128 });
    let endpoint = config.peer_endpoint.to_string();
    let apply = command(
        "wg",
        &[
            "set",
            iface,
            "peer",
            &config.peer_public_key,
            "allowed-ips",
            &cidr,
            "endpoint",
            &endpoint,
            "persistent-keepalive",
            "25",
        ],
    );
    let verification = apply.and_then(|_| {
        let observed = command("wg", &["show", iface, "allowed-ips"])?;
        if observed.lines().any(|line| {
            let mut fields = line.split_whitespace();
            fields.next() == Some(config.peer_public_key.as_str())
                && fields.next() == Some(cidr.as_str())
        }) {
            Ok(())
        } else {
            Err("WireGuard peer readback failed".into())
        }
    });
    if let Err(error) = verification {
        let rollback = command(
            "wg",
            &["set", iface, "peer", &config.peer_public_key, "remove"],
        );
        return Err(format!(
            "enrollment failed: {error}; rollback: {rollback:?}"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checks_overlap_and_keys() {
        assert!(contains_ip("10.0.0.0/8", "10.1.2.3".parse().unwrap()).unwrap());
        assert!(!contains_ip("10.0.0.0/8", "192.0.2.1".parse().unwrap()).unwrap());
        assert!(contains_ip("::/0", "2001:db8::1".parse().unwrap()).unwrap());
        assert!(contains_ip("::/129", "::1".parse().unwrap()).is_err());
        assert!(!public_key("not-a-key"));
    }
}

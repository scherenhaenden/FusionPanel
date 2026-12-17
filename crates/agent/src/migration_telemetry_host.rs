//! Read-only CloudPanel inventory extraction and OTLP/HTTP telemetry export.
#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::net::IpAddr;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::AsyncReadExt;
use tokio::process::Command;

const MAX_SSH_OUTPUT: u64 = 4 * 1024 * 1024;
const CLOUDPANEL_DB: &str = "/home/clp/htdocs/app/data/db.sq3";

#[derive(Debug, Clone)]
pub struct CloudPanelConnection {
    /// Trusted inventory, not arbitrary job parameters.
    pub host: String,
    pub port: u16,
    pub user: String,
    pub identity_file: PathBuf,
    pub known_hosts: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CloudPanelSite {
    pub domain: String,
    pub attributes: BTreeMap<String, Value>,
}

fn hostname(value: &str) -> bool {
    value.parse::<IpAddr>().is_ok()
        || (value.len() <= 253
            && !value.is_empty()
            && value.split('.').all(|label| {
                !label.is_empty()
                    && label.len() <= 63
                    && !label.starts_with('-')
                    && !label.ends_with('-')
                    && label
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            }))
}

fn protected_file(path: &Path, secret: bool) -> Result<(), String> {
    if !path.is_absolute() || std::fs::canonicalize(path).map_err(|e| e.to_string())? != path {
        return Err("SSH credential paths must be canonical and absolute".into());
    }
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.permissions().mode() & if secret { 0o077 } else { 0o022 } != 0 {
        return Err("SSH credential file permissions are unsafe".into());
    }
    for ancestor in path.ancestors().skip(1) {
        let parent = std::fs::symlink_metadata(ancestor).map_err(|e| e.to_string())?;
        if parent.mode() & 0o022 != 0 || (parent.uid() != 0 && parent.uid() != meta.uid()) {
            return Err("SSH credential parent directory is not protected".into());
        }
    }
    Ok(())
}

impl CloudPanelConnection {
    async fn query(&self, sql: &str) -> Result<Vec<u8>, String> {
        if !hostname(&self.host)
            || self.port == 0
            || self.user.is_empty()
            || self.user.len() > 32
            || !self
                .user
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            || self.user.starts_with('-')
        {
            return Err("invalid SSH destination".into());
        }
        protected_file(&self.identity_file, true)?;
        protected_file(&self.known_hosts, false)?;
        let known_hosts = self
            .known_hosts
            .to_str()
            .ok_or("invalid known_hosts path")?;
        if known_hosts.chars().any(char::is_whitespace) {
            return Err("known_hosts path contains whitespace".into());
        }
        // SQL is constructed exclusively from static queries and an allowlist.
        let remote = format!("/usr/bin/sqlite3 -readonly -json {CLOUDPANEL_DB} '{sql}'");
        let mut child = Command::new("/usr/bin/ssh")
            .args([
                "-F",
                "/dev/null",
                "-o",
                "BatchMode=yes",
                "-o",
                "StrictHostKeyChecking=yes",
                "-o",
                "IdentitiesOnly=yes",
                "-o",
                "ConnectTimeout=10",
                "-o",
                "RequestTTY=no",
                "-o",
                "GlobalKnownHostsFile=/dev/null",
                "-o",
                "IdentityAgent=none",
                "-o",
                "ClearAllForwardings=yes",
                "-o",
                "PermitLocalCommand=no",
            ])
            .arg("-o")
            .arg(format!("UserKnownHostsFile={known_hosts}"))
            .arg("-i")
            .arg(&self.identity_file)
            .arg("-p")
            .arg(self.port.to_string())
            .arg("-l")
            .arg(&self.user)
            .arg("--")
            .arg(&self.host)
            .arg(remote)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| format!("SSH start failed: {e}"))?;
        let stdout = child.stdout.take().ok_or("SSH stdout unavailable")?;
        tokio::time::timeout(Duration::from_secs(45), async move {
            let mut output = Vec::new();
            stdout
                .take(MAX_SSH_OUTPUT + 1)
                .read_to_end(&mut output)
                .await
                .map_err(|e| e.to_string())?;
            if output.len() as u64 > MAX_SSH_OUTPUT {
                return Err("SSH output exceeds limit".into());
            }
            let status = child.wait().await.map_err(|e| e.to_string())?;
            if !status.success() {
                return Err(format!("SSH SQLite query failed: {status}"));
            }
            Ok(output)
        })
        .await
        .map_err(|_| "SSH query timed out".to_string())?
    }
}

/// Query a live CloudPanel SQLite database read-only. Only non-secret,
/// allowlisted columns are selected; unsupported schemas fail explicitly.
pub async fn extract_cloudpanel_sites(
    connection: &CloudPanelConnection,
) -> Result<Vec<CloudPanelSite>, String> {
    let columns = connection.query("PRAGMA table_info(site)").await?;
    let columns: Vec<Value> =
        serde_json::from_slice(&columns).map_err(|_| "invalid CloudPanel schema response")?;
    let names: Vec<&str> = columns.iter().filter_map(|v| v["name"].as_str()).collect();
    if !names.contains(&"domain_name") {
        return Err("unsupported CloudPanel site schema".into());
    }
    let mut selected = vec!["domain_name"];
    for name in [
        "site_user",
        "root_directory",
        "site_type",
        "php_version",
        "application",
    ] {
        if names.contains(&name) {
            selected.push(name);
        }
    }
    let query = format!("SELECT {} FROM site LIMIT 1001", selected.join(","));
    let data = connection.query(&query).await?;
    // sqlite3's JSON mode emits no bytes for an empty result set.
    let rows: Vec<serde_json::Map<String, Value>> = if data.iter().all(u8::is_ascii_whitespace) {
        Vec::new()
    } else {
        serde_json::from_slice(&data).map_err(|_| "invalid CloudPanel site response")?
    };
    if rows.len() > 1000 {
        return Err("CloudPanel site count exceeds limit".into());
    }
    rows.into_iter()
        .map(|mut row| {
            let domain = row
                .remove("domain_name")
                .and_then(|v| v.as_str().map(str::to_owned))
                .filter(|s| hostname(s) && s.contains('.'))
                .ok_or("invalid CloudPanel domain")?;
            Ok(CloudPanelSite {
                domain,
                attributes: row.into_iter().collect(),
            })
        })
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NetworkCounter {
    pub interface: String,
    pub received_bytes: u64,
    pub transmitted_bytes: u64,
}

/// Parse Linux /proc/net/dev counters. Loopback is excluded by default.
pub fn parse_network_counters(text: &str) -> Result<Vec<NetworkCounter>, String> {
    let mut counters = Vec::new();
    for line in text.lines().skip(2) {
        let (name, data) = line.split_once(':').ok_or("invalid network counter row")?;
        let name = name.trim();
        if name == "lo" {
            continue;
        }
        if name.is_empty()
            || name.len() > 15
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
        {
            return Err("invalid network interface".into());
        }
        let fields: Vec<&str> = data.split_whitespace().collect();
        if fields.len() != 16 {
            return Err("invalid network counter columns".into());
        }
        counters.push(NetworkCounter {
            interface: name.to_owned(),
            received_bytes: fields[0].parse().map_err(|_| "invalid receive counter")?,
            transmitted_bytes: fields[8].parse().map_err(|_| "invalid transmit counter")?,
        });
    }
    Ok(counters)
}

pub fn read_network_counters() -> Result<Vec<NetworkCounter>, String> {
    let text = std::fs::read_to_string("/proc/net/dev").map_err(|e| e.to_string())?;
    parse_network_counters(&text)
}

#[derive(Debug, Clone)]
pub struct TraceParent {
    trace_id: String,
    parent_id: String,
    flags: String,
}

impl TraceParent {
    pub fn parse(value: &str) -> Result<Self, String> {
        let fields: Vec<&str> = value.split('-').collect();
        let valid_hex = |s: &str, len: usize| {
            s.len() == len
                && s.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        };
        if fields.len() != 4
            || fields[0] != "00"
            || !valid_hex(fields[1], 32)
            || !valid_hex(fields[2], 16)
            || !valid_hex(fields[3], 2)
            || fields[1].bytes().all(|b| b == b'0')
            || fields[2].bytes().all(|b| b == b'0')
        {
            return Err("invalid W3C traceparent".into());
        }
        Ok(Self {
            trace_id: fields[1].into(),
            parent_id: fields[2].into(),
            flags: fields[3].into(),
        })
    }
}

fn unix_nanos() -> Result<String, String> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "system clock before epoch")?
        .as_nanos()
        .to_string())
}

fn endpoint(base: &str, signal: &str) -> Result<reqwest::Url, String> {
    let mut url = reqwest::Url::parse(base).map_err(|_| "invalid OTLP endpoint")?;
    let loopback = url.host_str().is_some_and(|h| {
        h == "localhost"
            || h.trim_matches(['[', ']'])
                .parse::<IpAddr>()
                .is_ok_and(|ip| ip.is_loopback())
    });
    if !(url.scheme() == "https" || url.scheme() == "http" && loopback)
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("OTLP endpoint must be HTTPS or loopback HTTP without credentials".into());
    }
    let path = format!("{}/v1/{signal}", url.path().trim_end_matches('/'));
    url.set_path(&path);
    Ok(url)
}

async fn send_otlp(base: &str, signal: &str, traceparent: &str, body: Value) -> Result<(), String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| "OTLP client setup failed")?;
    let mut response = client
        .post(endpoint(base, signal)?)
        .header("traceparent", traceparent)
        .json(&body)
        .send()
        .await
        .map_err(|_| "OTLP request failed")?;
    if !response.status().is_success() {
        return Err(format!("OTLP rejected request: {}", response.status()));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "OTLP response failed")? {
        if bytes.len().saturating_add(chunk.len()) > 65536 {
            return Err("OTLP response exceeds limit".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    if !bytes.is_empty() {
        let reply: Value = serde_json::from_slice(&bytes).map_err(|_| "invalid OTLP response")?;
        if let Some(partial) = reply.get("partialSuccess") {
            if partial.as_object().is_some_and(|obj| {
                obj.values().any(|v| {
                    v.as_str().is_some_and(|s| s != "0" && !s.is_empty())
                        || v.as_u64().is_some_and(|n| n != 0)
                })
            }) {
                return Err("OTLP reported partial rejection".into());
            }
        }
    }
    Ok(())
}

/// Export a completed build span linked to the dispatch context.
pub async fn export_build_trace(
    base: &str,
    inbound: &str,
    started: std::time::SystemTime,
    succeeded: bool,
) -> Result<(), String> {
    let parent = TraceParent::parse(inbound)?;
    let start = started
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "invalid start time")?
        .as_nanos()
        .to_string();
    let end = unix_nanos()?;
    let span_id = uuid::Uuid::new_v4().simple().to_string()[..16].to_owned();
    let traceparent = format!("00-{}-{span_id}-{}", parent.trace_id, parent.flags);
    let body = json!({"resourceSpans":[{
        "resource":{"attributes":[{"key":"service.name","value":{"stringValue":"fusionpanel-agent"}}]},
        "scopeSpans":[{"scope":{"name":"fusionpanel.agent.build"},"spans":[{
            "traceId":parent.trace_id,"spanId":span_id,"parentSpanId":parent.parent_id,
            "name":"build.host","kind":5,"startTimeUnixNano":start,"endTimeUnixNano":end,
            "status":{"code":if succeeded {1} else {2}}
        }]}]
    }]});
    send_otlp(base, "traces", &traceparent, body).await
}

/// Export real interface counters and a child span linked to the inbound
/// traceparent. The collector endpoint is trusted operator configuration.
pub async fn export_network_telemetry(base: &str, inbound: &str) -> Result<String, String> {
    let parent = TraceParent::parse(inbound)?;
    let counters = read_network_counters()?;
    if counters
        .iter()
        .any(|c| c.received_bytes > i64::MAX as u64 || c.transmitted_bytes > i64::MAX as u64)
    {
        return Err("network counter exceeds OTLP signed integer range".into());
    }
    let now = unix_nanos()?;
    let span_id = uuid::Uuid::new_v4().simple().to_string()[..16].to_owned();
    let traceparent = format!("00-{}-{span_id}-{}", parent.trace_id, parent.flags);
    let resource =
        json!({"attributes":[{"key":"service.name","value":{"stringValue":"fusionpanel-agent"}}]});
    let scope = json!({"name":"fusionpanel.agent.network"});
    let mut metrics = Vec::new();
    for (name, receive) in [
        ("system.network.receive.bytes", true),
        ("system.network.transmit.bytes", false),
    ] {
        let points: Vec<Value> = counters.iter().map(|c| json!({
            "attributes":[{"key":"network.interface.name","value":{"stringValue":c.interface}}],
            "timeUnixNano":now, "asInt":if receive {c.received_bytes} else {c.transmitted_bytes}.to_string()
        })).collect();
        metrics.push(json!({"name":name,"unit":"By","sum":{"dataPoints":points,"aggregationTemporality":2,"isMonotonic":true}}));
    }
    send_otlp(base, "metrics", &traceparent, json!({"resourceMetrics":[{"resource":resource,"scopeMetrics":[{"scope":scope,"metrics":metrics}]}]})).await?;
    send_otlp(base, "traces", &traceparent, json!({"resourceSpans":[{"resource":resource,"scopeSpans":[{"scope":scope,"spans":[{
        "traceId":parent.trace_id,"spanId":span_id,"parentSpanId":parent.parent_id,
        "name":"network.telemetry.export","kind":1,"startTimeUnixNano":now,"endTimeUnixNano":unix_nanos()?
    }]}]}]})).await?;
    Ok(traceparent)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn build_trace_exports_a_linked_span_to_a_real_collector() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let collector = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut data = Vec::new();
            let (header_end, length) = loop {
                let mut buf = [0; 4096];
                let n = socket.read(&mut buf).await.unwrap();
                assert!(n > 0 && data.len() < 65536);
                data.extend_from_slice(&buf[..n]);
                if let Some(pos) = data.windows(4).position(|w| w == b"\r\n\r\n") {
                    let headers = String::from_utf8_lossy(&data[..pos]);
                    let length = headers
                        .lines()
                        .find_map(|line| {
                            let (name, value) = line.split_once(':')?;
                            name.eq_ignore_ascii_case("content-length")
                                .then(|| value.trim().parse::<usize>().unwrap())
                        })
                        .unwrap();
                    break (pos + 4, length);
                }
            };
            while data.len() < header_end + length {
                let mut buf = [0; 4096];
                let n = socket.read(&mut buf).await.unwrap();
                assert!(n > 0 && data.len() < 65536);
                data.extend_from_slice(&buf[..n]);
            }
            let headers = String::from_utf8_lossy(&data[..header_end]).to_string();
            let body: Value =
                serde_json::from_slice(&data[header_end..header_end + length]).unwrap();
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}")
                .await
                .unwrap();
            (headers, body)
        });
        let incoming = "00-12345678901234567890123456789012-1234567890123456-01";
        export_build_trace(
            &format!("http://{address}"),
            incoming,
            SystemTime::now(),
            true,
        )
        .await
        .unwrap();
        let (headers, body) = collector.await.unwrap();
        assert!(headers.starts_with("POST /v1/traces "));
        let span = &body["resourceSpans"][0]["scopeSpans"][0]["spans"][0];
        assert_eq!(span["traceId"], "12345678901234567890123456789012");
        assert_eq!(span["parentSpanId"], "1234567890123456");
        assert_eq!(span["name"], "build.host");
        assert_eq!(span["status"]["code"], 1);
    }
    #[test]
    fn traceparent_rejects_zero_and_malformed_ids() {
        assert!(
            TraceParent::parse("00-12345678901234567890123456789012-1234567890123456-01").is_ok()
        );
        assert!(
            TraceParent::parse("00-00000000000000000000000000000000-1234567890123456-01").is_err()
        );
    }
    #[test]
    fn network_rows_use_receive_and_transmit_columns() {
        let rows =
            parse_network_counters("header\nheader\n eth0: 12 0 0 0 0 0 0 0 34 0 0 0 0 0 0 0\n")
                .unwrap();
        assert_eq!(rows[0].received_bytes, 12);
        assert_eq!(rows[0].transmitted_bytes, 34);
    }
    #[test]
    fn endpoint_rejects_remote_cleartext_and_credentials() {
        assert!(endpoint("http://example.org", "metrics").is_err());
        assert!(endpoint("https://user:pass@example.org", "metrics").is_err());
        assert!(endpoint("http://127.0.0.1:4318", "metrics").is_ok());
    }
}

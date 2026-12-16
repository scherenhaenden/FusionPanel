//! Signed, capability-scoped plugins. The WASM ABI has no host imports.
#![forbid(unsafe_code)]

use base64::{engine::general_purpose::STANDARD, Engine as _};
use ring::{hmac, signature};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use uuid::Uuid;
use wasmi::{Config, Engine, Linker, Module, Store, StoreLimits, StoreLimitsBuilder};

const MAX_WASM: usize = 1_048_576;
const MAX_JSON: usize = 65_536;
const MAX_FEED: usize = 2_097_152;
const FUEL: u64 = 1_000_000;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Hook {
    OnSiteCreate,
    OnBackupComplete,
    OnAlertFire,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Runtime {
    Wasm { sha256: String },
    Webhook { url: String },
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum UiSlot {
    SiteDetails,
    Dashboard,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct UiExtension {
    pub slot: UiSlot,
    pub label: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PluginManifest {
    pub id: Uuid,
    pub name: String,
    pub version: String,
    pub key_id: String,
    pub hooks: Vec<Hook>,
    pub runtime: Runtime,
    pub ui: Vec<UiExtension>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignedPlugin {
    pub manifest: PluginManifest,
    pub signature_hex: String,
    pub wasm_base64: Option<String>,
}

fn short_text(s: &str, max: usize) -> bool {
    !s.is_empty() && s.len() <= max && !s.chars().any(|c| c.is_control() || matches!(c, '<' | '>'))
}
fn digest_hex(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

/// The signature covers the deterministic serialization of the manifest struct.
/// Keys are operator-provisioned Ed25519 public keys, never supplied by a plugin.
pub fn verify_plugin(
    plugin: &SignedPlugin,
    keys: &BTreeMap<String, String>,
    allowed_hooks: &BTreeSet<Hook>,
) -> Result<Option<Vec<u8>>, String> {
    let m = &plugin.manifest;
    if m.id.is_nil()
        || !short_text(&m.name, 80)
        || !short_text(&m.version, 32)
        || !short_text(&m.key_id, 80)
        || m.hooks.is_empty()
        || m.hooks.len() > 3
        || m.hooks.iter().any(|h| !allowed_hooks.contains(h))
        || m.hooks.iter().copied().collect::<BTreeSet<_>>().len() != m.hooks.len()
        || m.ui.len() > 4
        || m.ui.iter().any(|u| !short_text(&u.label, 80))
    {
        return Err("invalid or over-privileged plugin manifest".into());
    }
    let key = keys.get(&m.key_id).ok_or("untrusted plugin signing key")?;
    let key = hex::decode(key).map_err(|_| "invalid trusted key")?;
    let signature = hex::decode(&plugin.signature_hex).map_err(|_| "invalid signature")?;
    let signed = serde_json::to_vec(m).map_err(|_| "invalid manifest")?;
    signature::UnparsedPublicKey::new(&signature::ED25519, key)
        .verify(&signed, &signature)
        .map_err(|_| "plugin signature verification failed")?;
    match &m.runtime {
        Runtime::Wasm { sha256 } => {
            if !digest_hex(sha256) {
                return Err("invalid WASM digest".into());
            }
            let encoded = plugin.wasm_base64.as_ref().ok_or("missing WASM module")?;
            if encoded.len() > MAX_WASM * 4 / 3 + 8 {
                return Err("WASM module too large".into());
            }
            let wasm = STANDARD
                .decode(encoded)
                .map_err(|_| "invalid WASM encoding")?;
            if wasm.len() > MAX_WASM
                || !wasm.starts_with(b"\0asm")
                || hex::encode(Sha256::digest(&wasm)) != *sha256
            {
                return Err("WASM digest or format mismatch".into());
            }
            Ok(Some(wasm))
        }
        Runtime::Webhook { url } => {
            if plugin.wasm_base64.is_some() || url.len() > 2048 {
                return Err("invalid webhook manifest".into());
            }
            checked_url(url)?;
            Ok(None)
        }
    }
}

struct Sandbox {
    limits: StoreLimits,
}
/// ABI exports `memory`, `alloc(i32)->i32`, and `on_event(i32,i32)->i32`.
/// The event is JSON, and a zero return value indicates success. No WASI or
/// other imports are linked. Memory, tables, instances, fuel and input are bounded.
pub fn execute_wasm(
    wasm: &[u8],
    hook: Hook,
    allowed: &[Hook],
    event: &Value,
) -> Result<(), String> {
    if !allowed.contains(&hook) || wasm.len() > MAX_WASM {
        return Err("hook not permitted".into());
    }
    let input = serde_json::to_vec(&serde_json::json!({"hook":hook,"event":event}))
        .map_err(|_| "invalid event")?;
    if input.len() > MAX_JSON {
        return Err("event too large".into());
    }
    let mut config = Config::default();
    config.consume_fuel(true);
    let engine = Engine::new(&config);
    let module = Module::new(&engine, wasm).map_err(|e| format!("invalid WASM: {e}"))?;
    let limits = StoreLimitsBuilder::new()
        .memory_size(16 * 1024 * 1024)
        .table_elements(1024)
        .instances(1)
        .memories(1)
        .tables(1)
        .build();
    let mut store = Store::new(&engine, Sandbox { limits });
    store.limiter(|s| &mut s.limits);
    store.set_fuel(FUEL).map_err(|_| "fuel setup failed")?;
    let linker = Linker::<Sandbox>::new(&engine);
    let instance = linker
        .instantiate(&mut store, &module)
        .and_then(|i| i.start(&mut store))
        .map_err(|e| format!("WASM instantiation failed: {e}"))?;
    let memory = instance
        .get_memory(&store, "memory")
        .ok_or("WASM memory export missing")?;
    let alloc = instance
        .get_typed_func::<i32, i32>(&store, "alloc")
        .map_err(|_| "WASM allocator missing")?;
    let ptr = alloc
        .call(&mut store, input.len() as i32)
        .map_err(|e| format!("WASM allocation failed: {e}"))?;
    let offset = usize::try_from(ptr).map_err(|_| "invalid WASM allocation")?;
    memory
        .write(&mut store, offset, &input)
        .map_err(|_| "WASM memory bounds exceeded")?;
    let handler = instance
        .get_typed_func::<(i32, i32), i32>(&store, "on_event")
        .map_err(|_| "WASM hook export missing")?;
    let status = handler
        .call(&mut store, (ptr, input.len() as i32))
        .map_err(|e| format!("WASM hook failed: {e}"))?;
    if status != 0 {
        return Err("WASM hook returned failure".into());
    }
    Ok(())
}

fn checked_url(s: &str) -> Result<reqwest::Url, String> {
    let url = reqwest::Url::parse(s).map_err(|_| "invalid external URL")?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || url.query().is_some()
        || url.port().is_some_and(|p| p != 443)
    {
        return Err("external URL must be a credential-free HTTPS URL on port 443".into());
    }
    Ok(url)
}
fn public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            !(v.is_private()
                || v.is_loopback()
                || v.is_link_local()
                || v.is_multicast()
                || v.is_unspecified()
                || v.is_broadcast()
                || v.is_documentation()
                || v.octets()[0] == 0
                || v.octets()[0] >= 240
                || (v.octets()[0] == 100 && (64..=127).contains(&v.octets()[1]))
                || (v.octets()[0] == 198 && (18..=19).contains(&v.octets()[1])))
        }
        IpAddr::V6(v) => {
            !(v.is_loopback()
                || v.is_unspecified()
                || v.is_multicast()
                || (v.segments()[0] & 0xfe00) == 0xfc00
                || (v.segments()[0] & 0xffc0) == 0xfe80
                || v.to_ipv4().is_some()
                || (v.segments()[0] == 0x2001 && v.segments()[1] == 0x0db8))
        }
    }
}
/// Resolve and pin every connection to approved public addresses. Redirects and
/// proxies are disabled to prevent a feed or webhook from reaching local services.
async fn external_client(
    url: &reqwest::Url,
    allowed_hosts: &BTreeSet<String>,
) -> Result<reqwest::Client, String> {
    let host = url.host_str().ok_or("missing host")?;
    if !allowed_hosts.contains(host) || host.parse::<IpAddr>().is_ok() {
        return Err("external host is not approved".into());
    }
    let addresses: Vec<SocketAddr> =
        tokio::time::timeout(Duration::from_secs(5), tokio::net::lookup_host((host, 443)))
            .await
            .map_err(|_| "DNS timeout")?
            .map_err(|_| "DNS lookup failed")?
            .collect();
    if addresses.is_empty() || addresses.iter().any(|a| !public_ip(a.ip())) {
        return Err("external host resolved to a non-public address".into());
    }
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(15))
        .resolve_to_addrs(host, &addresses)
        .build()
        .map_err(|_| "client setup failed".into())
}
async fn limited(mut response: reqwest::Response, limit: usize) -> Result<Vec<u8>, String> {
    if !response.status().is_success() {
        return Err(format!("external request failed: {}", response.status()));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "external response failed")?
    {
        if bytes.len().saturating_add(chunk.len()) > limit {
            return Err("external response too large".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}
/// Deliver a signed JSON event to a separately approved webhook endpoint.
/// The receiver must verify timestamp, delivery ID and HMAC before accepting it.
pub async fn deliver_webhook(
    url: &str,
    hosts: &BTreeSet<String>,
    secret: &[u8],
    hook: Hook,
    allowed: &[Hook],
    delivery_id: Uuid,
    event: &Value,
) -> Result<(), String> {
    webhook_permission(secret, hook, allowed, delivery_id)?;
    let url = checked_url(url)?;
    let client = external_client(&url, hosts).await?;
    send_webhook(
        &client,
        url.as_str(),
        secret,
        hook,
        allowed,
        delivery_id,
        event,
    )
    .await
}

fn webhook_permission(
    secret: &[u8],
    hook: Hook,
    allowed: &[Hook],
    delivery_id: Uuid,
) -> Result<(), String> {
    if !allowed.contains(&hook) || secret.len() < 32 || delivery_id.is_nil() {
        return Err("invalid webhook permission or credentials".into());
    }
    Ok(())
}

// The caller must first enforce checked_url and external_client. Tests use a
// private loopback TLS client to exercise the same signing and HTTP path.
async fn send_webhook(
    client: &reqwest::Client,
    url: &str,
    secret: &[u8],
    hook: Hook,
    allowed: &[Hook],
    delivery_id: Uuid,
    event: &Value,
) -> Result<(), String> {
    webhook_permission(secret, hook, allowed, delivery_id)?;
    let body = serde_json::to_vec(
        &serde_json::json!({"hook":hook,"event":event,"delivery_id":delivery_id}),
    )
    .map_err(|_| "invalid event")?;
    if body.len() > MAX_JSON {
        return Err("event too large".into());
    }
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "invalid system time")?
        .as_secs();
    let mut signed = format!("{timestamp}.{delivery_id}.").into_bytes();
    signed.extend_from_slice(&body);
    let tag = hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, secret), &signed);
    let response = client
        .post(url)
        .header("content-type", "application/json")
        .header("X-FusionPanel-Timestamp", timestamp.to_string())
        .header("X-FusionPanel-Delivery", delivery_id.to_string())
        .header("X-FusionPanel-Signature", hex::encode(tag.as_ref()))
        .body(body)
        .send()
        .await
        .map_err(|_| "webhook delivery failed")?;
    limited(response, MAX_JSON).await?;
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogEntry {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum CatalogFeed {
    #[serde(rename = "github", alias = "git_hub")]
    GitHub {
        owner: String,
        repository: String,
        commit: String,
        /// Optional repository-relative path. Defaults to catalog.json.
        #[serde(default)]
        path: Option<String>,
    },
    Oci {
        registry: String,
        repository: String,
        manifest_sha256: String,
    },
}
fn segment(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 100
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
        && s != "."
        && s != ".."
}
async fn fetch(url: &str, hosts: &BTreeSet<String>, limit: usize) -> Result<Vec<u8>, String> {
    let url = checked_url(url)?;
    let client = external_client(&url, hosts).await?;
    fetch_with_client(&client, url.as_str(), limit).await
}

async fn fetch_with_client(
    client: &reqwest::Client,
    url: &str,
    limit: usize,
) -> Result<Vec<u8>, String> {
    let response = client
        .get(url)
        .header(
            "accept",
            "application/vnd.oci.image.manifest.v1+json, application/json",
        )
        .send()
        .await
        .map_err(|_| "catalog fetch failed")?;
    limited(response, limit).await
}
/// Fetch a GitHub file pinned to a full commit or an OCI artifact pinned by
/// manifest and layer digests. Private registries and redirects are unsupported.
pub async fn sync_catalog(
    feed: &CatalogFeed,
    hosts: &BTreeSet<String>,
) -> Result<Vec<CatalogEntry>, String> {
    sync_catalog_with(
        feed,
        |url| async move { fetch(&url, hosts, MAX_FEED).await },
    )
    .await
}

// Transport injection remains private. Production always resolves through
// fetch, which enforces the public address and host allowlists.
async fn sync_catalog_with<F, Fut>(
    feed: &CatalogFeed,
    fetch_url: F,
) -> Result<Vec<CatalogEntry>, String>
where
    F: Fn(String) -> Fut,
    Fut: std::future::Future<Output = Result<Vec<u8>, String>>,
{
    let bytes = match feed {
        CatalogFeed::GitHub {
            owner,
            repository,
            commit,
            path,
        } => {
            let path = path.as_deref().unwrap_or("catalog.json");
            if !segment(owner)
                || !segment(repository)
                || commit.len() != 40
                || !commit.bytes().all(|b| b.is_ascii_hexdigit())
                || path.len() > 512
                || !path.split('/').all(segment)
                || !path.ends_with(".json")
            {
                return Err("invalid Git catalog reference".into());
            }
            fetch_url(format!(
                "https://raw.githubusercontent.com/{owner}/{repository}/{commit}/{path}"
            ))
            .await?
        }
        CatalogFeed::Oci {
            registry,
            repository,
            manifest_sha256,
        } => {
            if !segment(registry)
                || !repository.split('/').all(segment)
                || !digest_hex(manifest_sha256)
            {
                return Err("invalid OCI catalog reference".into());
            }
            let manifest = fetch_url(format!(
                "https://{registry}/v2/{repository}/manifests/sha256:{manifest_sha256}"
            ))
            .await?;
            if hex::encode(Sha256::digest(&manifest)) != *manifest_sha256 {
                return Err("OCI manifest digest mismatch".into());
            }
            let value: Value =
                serde_json::from_slice(&manifest).map_err(|_| "invalid OCI manifest")?;
            if value["schemaVersion"].as_u64() != Some(2)
                || value["mediaType"].as_str() != Some("application/vnd.oci.image.manifest.v1+json")
            {
                return Err("unsupported OCI manifest".into());
            }
            let layers = value
                .get("layers")
                .and_then(Value::as_array)
                .ok_or("OCI layers missing")?;
            if layers.len() > 128 {
                return Err("too many OCI layers".into());
            }
            let matches: Vec<_> = layers
                .iter()
                .filter(|v| v["mediaType"] == "application/vnd.fusionpanel.catalog.v1+json")
                .collect();
            if matches.len() != 1 {
                return Err("expected one catalog layer".into());
            }
            let digest = matches[0]["digest"]
                .as_str()
                .and_then(|s| s.strip_prefix("sha256:"))
                .filter(|s| digest_hex(s))
                .ok_or("invalid OCI layer digest")?;
            let size = matches[0]["size"]
                .as_u64()
                .filter(|size| *size > 0 && *size <= MAX_FEED as u64)
                .ok_or("invalid OCI catalog layer size")?;
            let bytes = fetch_url(format!(
                "https://{registry}/v2/{repository}/blobs/sha256:{digest}"
            ))
            .await?;
            if bytes.len() as u64 != size {
                return Err("OCI layer size mismatch".into());
            }
            if hex::encode(Sha256::digest(&bytes)) != digest {
                return Err("OCI layer digest mismatch".into());
            }
            bytes
        }
    };
    let entries: Vec<CatalogEntry> =
        serde_json::from_slice(&bytes).map_err(|_| "invalid catalog JSON")?;
    if entries.len() > 1000
        || entries.iter().any(|e| {
            !segment(&e.id)
                || !short_text(&e.name, 80)
                || !short_text(&e.version, 32)
                || !short_text(&e.description, 512)
        })
    {
        return Err("invalid catalog entries".into());
    }
    let ids: BTreeSet<_> = entries.iter().map(|e| &e.id).collect();
    if ids.len() != entries.len() {
        return Err("duplicate catalog entry".into());
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blocks_private_networks_and_unsafe_urls() {
        for ip in [
            "127.0.0.1",
            "10.1.2.3",
            "169.254.169.254",
            "::1",
            "fc00::1",
            "::ffff:127.0.0.1",
        ] {
            assert!(!public_ip(ip.parse().unwrap()));
        }
        assert!(public_ip("8.8.8.8".parse().unwrap()));
        assert!(checked_url("http://example.org").is_err());
        assert!(checked_url("https://user:pass@example.org").is_err());
    }
    #[test]
    fn rejects_unsigned_and_unapproved_hooks() {
        let plugin = SignedPlugin {
            manifest: PluginManifest {
                id: Uuid::new_v4(),
                name: "sample".into(),
                version: "1".into(),
                key_id: "missing".into(),
                hooks: vec![Hook::OnSiteCreate],
                runtime: Runtime::Wasm {
                    sha256: "0".repeat(64),
                },
                ui: vec![],
            },
            signature_hex: String::new(),
            wasm_base64: None,
        };
        assert!(verify_plugin(&plugin, &BTreeMap::new(), &BTreeSet::new()).is_err());
    }
    #[test]
    fn wasm_rejects_missing_permission_and_invalid_module() {
        assert!(execute_wasm(b"bad", Hook::OnSiteCreate, &[], &Value::Null).is_err());
        assert!(execute_wasm(
            b"bad",
            Hook::OnSiteCreate,
            &[Hook::OnSiteCreate],
            &Value::Null
        )
        .is_err());
    }
}

#[cfg(test)]
mod loopback_tests;

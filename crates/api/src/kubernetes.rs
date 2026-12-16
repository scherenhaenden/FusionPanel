//! Optional Kubernetes target using an operator-provisioned, tenant-scoped inventory.
#![forbid(unsafe_code)]
use crate::{websites, AppState, ErrorDetail, ErrorResponse};
use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
    Json, Router,
};
use identity::Permission;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    os::unix::fs::MetadataExt,
    path::{Path as FsPath, PathBuf},
    process::Stdio,
    sync::{Arc, OnceLock},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::Command,
    sync::Semaphore,
};
use uuid::Uuid;

#[cfg(all(feature = "s48-user-acceptance", not(debug_assertions)))]
compile_error!("s48-user-acceptance is restricted to debug fixture builds");

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cluster {
    cluster_id: Uuid,
    tenant_id: Uuid,
    name: String,
    kubeconfig: PathBuf,
    context: String,
    namespace: String,
    ingress_class: String,
    cluster_issuer: Option<String>,
    allowed_images: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Deploy {
    image: String,
    port: u16,
    replicas: u32,
    tls: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Scale {
    replicas: u32,
}

// Only the opt-in debug fixture accepts runner-owned files. Production
// inventories and executables retain their root ownership requirements.
#[cfg(feature = "s48-user-acceptance")]
fn fixture_uid(path: &FsPath) -> Option<u32> {
    if std::env::var("GITHUB_ACTIONS").as_deref() != Ok("true")
        || std::env::var("RUNNER_ENVIRONMENT").as_deref() != Ok("github-hosted")
    {
        return None;
    }
    let dir = PathBuf::from(std::env::var_os("FUSIONPANEL_S48_FIXTURE_DIR")?);
    let home = PathBuf::from(std::env::var_os("HOME")?);
    if dir.parent()? != home
        || !dir.file_name()?.to_str()?.starts_with(".fp-s48-")
        || !path.starts_with(&dir)
    {
        return None;
    }
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let uid = status
        .lines()
        .find(|line| line.starts_with("Uid:"))?
        .split_whitespace()
        .nth(2)?
        .parse::<u32>()
        .ok()?;
    (uid != 0).then_some(uid)
}

fn kubectl_binary() -> Result<PathBuf, String> {
    #[cfg(feature = "s48-user-acceptance")]
    if let Some(dir) = std::env::var_os("FUSIONPANEL_S48_FIXTURE_DIR") {
        let path = PathBuf::from(dir).join("kubectl");
        if fixture_uid(&path).is_none() {
            return Err("invalid hosted fixture".into());
        }
        protected_with_limit(&path, 256 * 1024 * 1024)?;
        return Ok(path);
    }
    Ok(PathBuf::from("/usr/bin/kubectl"))
}

fn protected(path: &FsPath) -> Result<(), String> {
    protected_with_limit(path, 1024 * 1024)
}

fn protected_with_limit(path: &FsPath, max_bytes: u64) -> Result<(), String> {
    #[cfg(feature = "s48-user-acceptance")]
    let fixture_owner = fixture_uid(path);
    #[cfg(not(feature = "s48-user-acceptance"))]
    let fixture_owner: Option<u32> = None;
    if !path.is_absolute() || std::fs::canonicalize(path).map_err(|e| e.to_string())? != path {
        return Err("invalid inventory path".into());
    }
    for p in path.ancestors() {
        let m = std::fs::symlink_metadata(p).map_err(|e| e.to_string())?;
        if (m.uid() != 0 && Some(m.uid()) != fixture_owner) || m.mode() & 0o022 != 0 {
            return Err("untrusted inventory path".into());
        }
    }
    let m = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if !m.is_file() || m.mode() & 0o007 != 0 || m.len() > max_bytes {
        return Err("invalid protected file".into());
    }
    Ok(())
}
fn dns_label(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 63
        && !s.starts_with('-')
        && !s.ends_with('-')
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
fn identifier(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && !s.starts_with('-')
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}
fn domain(s: &str) -> bool {
    s.len() <= 253 && s.contains('.') && s.split('.').all(dns_label)
}
fn image(s: &str) -> bool {
    let Some((repo, digest)) = s.split_once("@sha256:") else {
        return false;
    };
    !repo.is_empty()
        && repo.len() <= 255
        && !repo.starts_with('-')
        && repo
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b".-_/:".contains(&b))
        && digest.len() == 64
        && digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn inventory() -> Result<Vec<Cluster>, String> {
    let path = PathBuf::from(
        std::env::var_os("FUSIONPANEL_K8S_INVENTORY")
            .ok_or("Kubernetes inventory not configured")?,
    );
    protected(&path)?;
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    let clusters: Vec<Cluster> =
        serde_json::from_slice(&data).map_err(|_| "invalid Kubernetes inventory")?;
    if clusters.len() > 256 {
        return Err("too many clusters".into());
    }
    let mut ids = std::collections::HashSet::new();
    let mut namespaces = std::collections::HashSet::new();
    for c in &clusters {
        if c.cluster_id.is_nil()
            || c.tenant_id.is_nil()
            || !ids.insert((c.tenant_id, c.cluster_id))
            || !namespaces.insert((c.kubeconfig.clone(), c.context.clone(), c.namespace.clone()))
            || !identifier(&c.name)
            || !identifier(&c.context)
            || !dns_label(&c.namespace)
            || !dns_label(&c.ingress_class)
            || c.cluster_issuer.as_ref().is_some_and(|s| !dns_label(s))
            || c.allowed_images.len() > 256
            || c.allowed_images.iter().any(|i| !image(i))
        {
            return Err("invalid or shared Kubernetes inventory entry".into());
        }
        protected(&c.kubeconfig)?;
    }
    Ok(clusters)
}
fn error() -> ErrorResponse {
    ErrorResponse {
        error: ErrorDetail {
            code: "bad_request",
            message: "Invalid or unavailable Kubernetes target",
        },
    }
}
fn unavailable() -> ErrorResponse {
    ErrorResponse {
        error: ErrorDetail {
            code: "unavailable",
            message: "Kubernetes operation failed; inspect target state",
        },
    }
}
fn slots() -> Arc<Semaphore> {
    static S: OnceLock<Arc<Semaphore>> = OnceLock::new();
    S.get_or_init(|| Arc::new(Semaphore::new(4))).clone()
}
async fn kubectl(c: &Cluster, args: &[&str], input: Option<&Value>) -> Result<String, String> {
    let _slot = slots()
        .try_acquire_owned()
        .map_err(|_| "Kubernetes concurrency limit")?;
    let mut cmd = Command::new(kubectl_binary()?);
    cmd.env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("LC_ALL", "C")
        .arg("--kubeconfig")
        .arg(&c.kubeconfig)
        .arg("--context")
        .arg(&c.context)
        .arg("--namespace")
        .arg(&c.namespace)
        .arg("--request-timeout=15s")
        .args(args)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let mut child = cmd.spawn().map_err(|_| "cannot start kubectl")?;
    let stdout = child.stdout.take().ok_or("missing kubectl stdout")?;
    let stdin = child.stdin.take();
    let payload = input
        .map(serde_json::to_vec)
        .transpose()
        .map_err(|_| "invalid manifest")?;
    let work = async {
        if let (Some(mut stdin), Some(payload)) = (stdin, payload) {
            if payload.len() > 65536 {
                return Err("manifest exceeds limit".to_owned());
            }
            stdin
                .write_all(&payload)
                .await
                .map_err(|_| "kubectl input failed")?;
            drop(stdin);
        }
        let mut bytes = Vec::new();
        stdout
            .take(1_048_577)
            .read_to_end(&mut bytes)
            .await
            .map_err(|_| "kubectl output failed")?;
        if bytes.len() > 1_048_576 {
            return Err("kubectl output exceeds limit".to_owned());
        }
        let status = child.wait().await.map_err(|_| "kubectl wait failed")?;
        if !status.success() {
            return Err("kubectl returned an error".to_owned());
        }
        String::from_utf8(bytes).map_err(|_| "invalid kubectl output".to_owned())
    };
    tokio::time::timeout(Duration::from_secs(60), work)
        .await
        .map_err(|_| "kubectl timed out")?
}
async fn validate_context(c: &Cluster) -> Result<(), String> {
    let raw = kubectl(c, &["config", "view", "--minify", "-o", "json"], None).await?;
    let config: Value = serde_json::from_str(&raw).map_err(|_| "invalid kubeconfig")?;
    let clusters = config["clusters"].as_array().ok_or("invalid kubeconfig")?;
    let users = config["users"].as_array().ok_or("invalid kubeconfig")?;
    if clusters.len() != 1 || users.len() != 1 {
        return Err("ambiguous kubeconfig".into());
    }
    let cluster = &clusters[0]["cluster"];
    let server = cluster["server"].as_str().ok_or("missing API server")?;
    let url = reqwest::Url::parse(server).map_err(|_| "invalid API server")?;
    #[cfg(feature = "s48-user-acceptance")]
    if fixture_uid(&c.kubeconfig).is_some() && url.host_str() != Some("127.0.0.1") {
        return Err("hosted fixture requires loopback API".into());
    }
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || cluster["insecure-skip-tls-verify"] == true
        || !cluster["proxy-url"].is_null()
        || !cluster["tls-server-name"].is_null()
        || !cluster["certificate-authority"].is_null()
    {
        return Err("unsafe Kubernetes TLS configuration".into());
    }
    if config["current-context"].as_str() != Some(c.context.as_str()) {
        return Err("unexpected Kubernetes context".into());
    }
    let user = &users[0]["user"];
    for field in [
        "exec",
        "auth-provider",
        "tokenFile",
        "client-certificate",
        "client-key",
        "username",
        "password",
    ] {
        if !user[field].is_null() {
            return Err("unsafe Kubernetes credential configuration".into());
        }
    }
    let token = user["token"].as_str().is_some_and(|s| !s.is_empty());
    let cert = user["client-certificate-data"]
        .as_str()
        .is_some_and(|s| !s.is_empty())
        && user["client-key-data"]
            .as_str()
            .is_some_and(|s| !s.is_empty());
    if !token && !cert {
        return Err("missing Kubernetes credentials".into());
    }
    Ok(())
}
fn labels(tenant: Uuid, site: Uuid) -> Value {
    json!({"app.kubernetes.io/managed-by":"fusionpanel", "fusionpanel.io/tenant":tenant.to_string(),
        "fusionpanel.io/site":site.to_string()})
}
fn name(site: Uuid) -> String {
    format!("fp-{site}")
}
fn owned(obj: &Value, tenant: Uuid, site: Uuid) -> bool {
    let expected = labels(tenant, site);
    let actual = &obj["metadata"]["labels"];
    expected
        .as_object()
        .unwrap()
        .iter()
        .all(|(k, v)| actual.get(k) == Some(v))
        && obj["metadata"]["resourceVersion"].as_str().is_some()
        && obj["metadata"]["uid"].as_str().is_some()
}
async fn existing(
    c: &Cluster,
    kind: &str,
    n: &str,
    tenant: Uuid,
    site: Uuid,
) -> Result<Option<Value>, String> {
    let raw = kubectl(
        c,
        &["get", kind, n, "--ignore-not-found", "-o", "json"],
        None,
    )
    .await?;
    if raw.trim().is_empty() {
        return Ok(None);
    }
    let obj: Value = serde_json::from_str(&raw).map_err(|_| "invalid Kubernetes object")?;
    if !owned(&obj, tenant, site) {
        return Err("refusing foreign Kubernetes object".into());
    }
    Ok(Some(obj))
}
// Preserve the observed resource version so concurrent changes fail with a
// conflict instead of overwriting another reconciliation.
fn guarded_patch(old: &Value, desired: &Value) -> Value {
    let mut patch = json!({"metadata":{"resourceVersion":old["metadata"]["resourceVersion"]},
        "spec":desired["spec"]});
    if !desired["metadata"]["annotations"].is_null() {
        patch["metadata"]["annotations"] = desired["metadata"]["annotations"].clone();
    }
    patch
}
async fn upsert(
    c: &Cluster,
    kind: &str,
    desired: Value,
    tenant: Uuid,
    site: Uuid,
) -> Result<(), String> {
    let n = name(site);
    if let Some(old) = existing(c, kind, &n, tenant, site).await? {
        let patch = guarded_patch(&old, &desired).to_string();
        kubectl(c, &["patch", kind, &n, "--type=merge", "-p", &patch], None).await?;
    } else {
        kubectl(c, &["create", "-f", "-"], Some(&desired)).await?;
    }
    Ok(())
}
fn manifests(
    c: &Cluster,
    tenant: Uuid,
    site: Uuid,
    host: &str,
    d: &Deploy,
) -> Result<Vec<(&'static str, Value)>, String> {
    if !domain(host)
        || !image(&d.image)
        || !c.allowed_images.contains(&d.image)
        || d.port < 1024
        || d.replicas > 10
        || d.tls && c.cluster_issuer.is_none()
    {
        return Err("invalid deployment configuration".into());
    }
    let n = name(site);
    let l = labels(tenant, site);
    let meta = json!({"name":n, "namespace":c.namespace, "labels":l});
    let deployment = json!({"apiVersion":"apps/v1","kind":"Deployment","metadata":meta,
        "spec":{"replicas":d.replicas,"selector":{"matchLabels":l},"template":{
            "metadata":{"labels":l},"spec":{"securityContext":{"runAsNonRoot":true,
                "seccompProfile":{"type":"RuntimeDefault"}},
                "containers":[{"name":"web","image":d.image,"ports":[{"containerPort":d.port}],
                    "securityContext":{"allowPrivilegeEscalation":false,"readOnlyRootFilesystem":true,
                        "capabilities":{"drop":["ALL"]}},
                    "resources":{"requests":{"cpu":"100m","memory":"128Mi"},"limits":{"cpu":"1","memory":"512Mi"}},
                    "volumeMounts":[{"name":"tmp","mountPath":"/tmp"}]}],
                "volumes":[{"name":"tmp","emptyDir":{"sizeLimit":"64Mi"}}]}}}});
    let service = json!({"apiVersion":"v1","kind":"Service","metadata":meta,
        "spec":{"selector":l,"ports":[{"port":80,"targetPort":d.port,"protocol":"TCP"}]}});
    let annotations = if d.tls {
        json!({"cert-manager.io/cluster-issuer":c.cluster_issuer})
    } else {
        json!({"cert-manager.io/cluster-issuer":null})
    };
    let mut ingress_meta = meta;
    ingress_meta["annotations"] = annotations;
    let tls = if d.tls {
        json!([{"hosts":[host],"secretName":format!("{n}-tls")}])
    } else {
        Value::Null
    };
    let ingress = json!({"apiVersion":"networking.k8s.io/v1","kind":"Ingress","metadata":ingress_meta,
        "spec":{"ingressClassName":c.ingress_class,"tls":tls,"rules":[{"host":host,"http":{"paths":[{
            "path":"/","pathType":"Prefix","backend":{"service":{"name":n,"port":{"number":80}}}}]}}]}});
    Ok(vec![
        ("deployment", deployment),
        ("service", service),
        ("ingress", ingress),
    ])
}

#[derive(Serialize)]
struct ClusterView {
    cluster_id: Uuid,
    name: String,
    namespace: String,
    tls_available: bool,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/kubernetes/clusters", get(list))
        .route(
            "/v1/kubernetes/clusters/{cluster}/sites/{site}",
            get(status).put(deploy).delete(remove),
        )
        .route(
            "/v1/kubernetes/clusters/{cluster}/sites/{site}/scale",
            post(scale),
        )
        .route(
            "/v1/kubernetes/clusters/{cluster}/sites/{site}/logs",
            get(logs),
        )
        .route(
            "/v1/kubernetes/clusters/{cluster}/sites/{site}/metrics",
            get(metrics),
        )
}
async fn list(
    State(app): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let ctx = websites::website_authorization_context(&app, &headers).await?;
    websites::require_website_permission(&ctx, Permission::SiteRead, None)?;
    let clusters = inventory().map_err(|_| unavailable())?;
    let items: Vec<_> = clusters
        .into_iter()
        .filter(|c| c.tenant_id == ctx.tenant_id.to_uuid())
        .map(|c| ClusterView {
            cluster_id: c.cluster_id,
            name: c.name,
            namespace: c.namespace,
            tls_available: c.cluster_issuer.is_some(),
        })
        .collect();
    Ok(Json(json!({"clusters":items})))
}
async fn target(
    app: &AppState,
    headers: &HeaderMap,
    cluster: Uuid,
    site: Uuid,
    write: bool,
) -> Result<(Cluster, Uuid, String), ErrorResponse> {
    let ctx = websites::website_authorization_context(app, headers).await?;
    let tenant = ctx.tenant_id.to_uuid();
    websites::require_website_permission(
        &ctx,
        if write {
            Permission::SiteUpdate
        } else {
            Permission::SiteRead
        },
        Some(site),
    )?;
    let record = app
        .control_store
        .lock()
        .await
        .get_website_for_tenant(site, tenant)
        .map_err(|_| error())?;
    let c = inventory()
        .map_err(|_| unavailable())?
        .into_iter()
        .find(|c| c.tenant_id == tenant && c.cluster_id == cluster)
        .ok_or_else(error)?;
    validate_context(&c).await.map_err(|_reason| {
        #[cfg(feature = "s48-user-acceptance")]
        if std::env::var_os("FUSIONPANEL_S48_FIXTURE_DIR").is_some() {
            eprintln!("S48_FIXTURE: context validation: {_reason}");
        }
        unavailable()
    })?;
    Ok((c, tenant, record.domain))
}
// ingress-shim creates the Certificate asynchronously after the Ingress is
// accepted. A named kubectl wait fails immediately if it does not exist yet.
fn certificate_ready(cert: &Value, secret: &str, host: &str, issuer: &str) -> bool {
    if cert["spec"]["secretName"].as_str() != Some(secret)
        || cert["spec"]["issuerRef"]["name"].as_str() != Some(issuer)
        || cert["spec"]["issuerRef"]["kind"].as_str() != Some("ClusterIssuer")
        || !cert["spec"]["dnsNames"]
            .as_array()
            .is_some_and(|names| names.iter().any(|name| name.as_str() == Some(host)))
    {
        return false;
    }
    let generation = cert["metadata"]["generation"].as_i64();
    cert["status"]["conditions"]
        .as_array()
        .is_some_and(|conditions| {
            conditions.iter().any(|condition| {
                condition["type"].as_str() == Some("Ready")
                    && condition["status"].as_str() == Some("True")
                    && condition["observedGeneration"]
                        .as_i64()
                        .is_none_or(|observed| {
                            generation.is_some_and(|current| observed >= current)
                        })
            })
        })
}

async fn wait_for_certificate(c: &Cluster, name: &str, host: &str) -> Result<(), String> {
    let secret = format!("{name}-tls");
    let issuer = c
        .cluster_issuer
        .as_deref()
        .ok_or("missing cluster issuer")?;
    let work = async {
        loop {
            let raw = kubectl(
                c,
                &[
                    "get",
                    "certificate",
                    &secret,
                    "--ignore-not-found",
                    "-o",
                    "json",
                ],
                None,
            )
            .await?;
            if !raw.trim().is_empty() {
                let cert: Value = serde_json::from_str(&raw).map_err(|_| "invalid certificate")?;
                if certificate_ready(&cert, &secret, host, issuer) {
                    return Ok(());
                }
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(45), work)
        .await
        .map_err(|_| "certificate readiness timed out")?
}

async fn deploy(
    State(app): State<AppState>,
    Path((cluster, site)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(body): Json<Deploy>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let (c, tenant, host) = target(&app, &headers, cluster, site, true).await?;
    let objects = manifests(&c, tenant, site, &host, &body).map_err(|_| error())?;
    for (kind, obj) in objects {
        upsert(&c, kind, obj, tenant, site)
            .await
            .map_err(|_reason| {
                #[cfg(feature = "s48-user-acceptance")]
                if std::env::var_os("FUSIONPANEL_S48_FIXTURE_DIR").is_some() {
                    eprintln!("S48_FIXTURE: upsert {kind}: {_reason}");
                }
                unavailable()
            })?;
    }
    let n = name(site);
    if body.replicas > 0 {
        kubectl(
            &c,
            &[
                "rollout",
                "status",
                &format!("deployment/{n}"),
                "--timeout=45s",
            ],
            None,
        )
        .await
        .map_err(|_| unavailable())?;
    }
    if body.tls {
        wait_for_certificate(&c, &n, &host)
            .await
            .map_err(|_| unavailable())?;
    }
    Ok((
        StatusCode::OK,
        Json(json!({"site_id":site,"deployment":n,"replicas":body.replicas})),
    ))
}
async fn scale(
    State(app): State<AppState>,
    Path((cluster, site)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(body): Json<Scale>,
) -> Result<Json<Value>, ErrorResponse> {
    if body.replicas > 10 {
        return Err(error());
    }
    let (c, tenant, _) = target(&app, &headers, cluster, site, true).await?;
    let n = name(site);
    let old = existing(&c, "deployment", &n, tenant, site)
        .await
        .map_err(|_| unavailable())?
        .ok_or_else(error)?;
    let patch = json!({"metadata":{"resourceVersion":old["metadata"]["resourceVersion"]},"spec":{"replicas":body.replicas}}).to_string();
    kubectl(
        &c,
        &["patch", "deployment", &n, "--type=merge", "-p", &patch],
        None,
    )
    .await
    .map_err(|_| unavailable())?;
    Ok(Json(
        json!({"site_id":site,"requested_replicas":body.replicas}),
    ))
}
async fn status(
    State(app): State<AppState>,
    Path((cluster, site)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let (c, tenant, _) = target(&app, &headers, cluster, site, false).await?;
    let n = name(site);
    let mut objects = Vec::new();
    for kind in ["deployment", "service", "ingress"] {
        if let Some(obj) = existing(&c, kind, &n, tenant, site)
            .await
            .map_err(|_| unavailable())?
        {
            objects.push(json!({"kind":kind,"status":obj["status"],"spec":obj["spec"]}));
        }
    }
    Ok(Json(json!({"site_id":site,"objects":objects})))
}
async fn remove(
    State(app): State<AppState>,
    Path((cluster, site)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let (c, tenant, _) = target(&app, &headers, cluster, site, true).await?;
    let n = name(site);
    for (kind, base) in [
        ("ingress", "/apis/networking.k8s.io/v1"),
        ("service", "/api/v1"),
        ("deployment", "/apis/apps/v1"),
    ] {
        if let Some(obj) = existing(&c, kind, &n, tenant, site)
            .await
            .map_err(|_| unavailable())?
        {
            let resource = match kind {
                "ingress" => "ingresses",
                "service" => "services",
                _ => "deployments",
            };
            let uri = format!("{base}/namespaces/{}/{resource}/{n}", c.namespace);
            let options = json!({"apiVersion":"v1","kind":"DeleteOptions","preconditions":{
                "uid":obj["metadata"]["uid"],"resourceVersion":obj["metadata"]["resourceVersion"]}});
            kubectl(&c, &["delete", "--raw", &uri, "-f", "-"], Some(&options))
                .await
                .map_err(|_| unavailable())?;
        }
    }
    Ok(Json(json!({"site_id":site,"status":"deletion_requested"})))
}
async fn logs(
    State(app): State<AppState>,
    Path((cluster, site)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let (c, tenant, _) = target(&app, &headers, cluster, site, false).await?;
    let n = name(site);
    existing(&c, "deployment", &n, tenant, site)
        .await
        .map_err(|_| unavailable())?
        .ok_or_else(error)?;
    let text = kubectl(
        &c,
        &[
            "logs",
            &format!("deployment/{n}"),
            "--all-containers=true",
            "--tail=200",
            "--limit-bytes=65536",
        ],
        None,
    )
    .await
    .map_err(|_| unavailable())?;
    Ok(Json(json!({"site_id":site,"logs":text})))
}
async fn metrics(
    State(app): State<AppState>,
    Path((cluster, site)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let (c, tenant, _) = target(&app, &headers, cluster, site, false).await?;
    existing(&c, "deployment", &name(site), tenant, site)
        .await
        .map_err(|_| unavailable())?
        .ok_or_else(error)?;
    let uri = format!("/apis/metrics.k8s.io/v1beta1/namespaces/{}/pods?labelSelector=fusionpanel.io%2Fsite%3D{site}",c.namespace);
    let raw = kubectl(&c, &["get", "--raw", &uri], None)
        .await
        .map_err(|_| unavailable())?;
    let value: Value = serde_json::from_str(&raw).map_err(|_| unavailable())?;
    Ok(Json(json!({"site_id":site,"metrics":value})))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn certificate_must_match_current_site_and_generation() {
        let mut cert = json!({
            "metadata": {"generation": 2},
            "spec": {"secretName": "fp-site-tls", "dnsNames": ["site.example"],
                "issuerRef": {"name": "issuer", "kind": "ClusterIssuer"}},
            "status": {"conditions": [{"type": "Ready", "status": "True", "observedGeneration": 2}]}
        });
        assert!(certificate_ready(
            &cert,
            "fp-site-tls",
            "site.example",
            "issuer"
        ));
        assert!(!certificate_ready(
            &cert,
            "other-tls",
            "site.example",
            "issuer"
        ));
        assert!(!certificate_ready(
            &cert,
            "fp-site-tls",
            "other.example",
            "issuer"
        ));
        assert!(!certificate_ready(
            &cert,
            "fp-site-tls",
            "site.example",
            "other"
        ));
        cert["status"]["conditions"][0]["observedGeneration"] = json!(1);
        assert!(!certificate_ready(
            &cert,
            "fp-site-tls",
            "site.example",
            "issuer"
        ));
        cert["status"]["conditions"][0]["observedGeneration"] = json!(2);
        cert["status"]["conditions"][0]["status"] = json!("False");
        assert!(!certificate_ready(
            &cert,
            "fp-site-tls",
            "site.example",
            "issuer"
        ));
    }

    #[test]
    fn rejects_unpinned_images_and_invalid_domains() {
        assert!(!image("nginx:latest"));
        assert!(!image(
            "bad;command@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
        ));
        assert!(image(&format!(
            "registry.example/app@sha256:{}",
            "a".repeat(64)
        )));
        assert!(!domain("bad.example;foo"));
    }
    #[test]
    fn refuses_foreign_objects() {
        let tenant = Uuid::new_v4();
        let site = Uuid::new_v4();
        let obj =
            json!({"metadata":{"labels":labels(tenant,site),"uid":"abc","resourceVersion":"1"}});
        assert!(owned(&obj, tenant, site));
        assert!(!owned(&obj, Uuid::new_v4(), site));
    }
    fn test_cluster() -> Cluster {
        Cluster {
            cluster_id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            name: "test".into(),
            kubeconfig: PathBuf::from("/etc/fusionpanel/test-config"),
            context: "test".into(),
            namespace: "tenant-test".into(),
            ingress_class: "nginx".into(),
            cluster_issuer: Some("test-issuer".into()),
            allowed_images: vec![format!("registry.example/app@sha256:{}", "a".repeat(64))],
        }
    }

    fn deployment(c: &Cluster) -> Deploy {
        Deploy {
            image: c.allowed_images[0].clone(),
            port: 8080,
            replicas: 2,
            tls: true,
        }
    }

    #[test]
    fn reconciliation_patch_carries_observed_version_and_clears_tls_annotation() {
        let c = test_cluster();
        let tenant = c.tenant_id;
        let site = Uuid::new_v4();
        let mut d = deployment(&c);
        d.tls = false;
        let objects = manifests(&c, tenant, site, "site.example", &d).unwrap();
        let ingress = &objects
            .iter()
            .find(|(kind, _)| *kind == "ingress")
            .unwrap()
            .1;
        let old = json!({"metadata":{"uid":"existing", "resourceVersion":"42"}});
        let patch = guarded_patch(&old, ingress);
        assert_eq!(patch["metadata"]["resourceVersion"], "42");
        assert!(patch["metadata"]["annotations"]
            .get("cert-manager.io/cluster-issuer")
            .unwrap()
            .is_null());
        assert!(patch["spec"]["tls"].is_null());
    }

    #[test]
    fn deployment_rejects_outside_inventory_and_invalid_limits() {
        let mut c = test_cluster();
        let site = Uuid::new_v4();
        let mut d = deployment(&c);
        assert!(manifests(&c, c.tenant_id, site, "site.example", &d).is_ok());
        d.replicas = 11;
        assert!(manifests(&c, c.tenant_id, site, "site.example", &d).is_err());
        d.replicas = 2;
        d.port = 80;
        assert!(manifests(&c, c.tenant_id, site, "site.example", &d).is_err());
        d.port = 8080;
        d.image = format!("other.example/app@sha256:{}", "b".repeat(64));
        assert!(manifests(&c, c.tenant_id, site, "site.example", &d).is_err());
        d.image = c.allowed_images[0].clone();
        c.cluster_issuer = None;
        assert!(manifests(&c, c.tenant_id, site, "site.example", &d).is_err());
    }

    #[test]
    fn generated_workload_is_restricted_and_selectors_match() {
        let c = test_cluster();
        let site = Uuid::new_v4();
        let objects = manifests(&c, c.tenant_id, site, "site.example", &deployment(&c)).unwrap();
        let deployment = &objects[0].1;
        let service = &objects[1].1;
        assert_eq!(
            deployment["spec"]["selector"]["matchLabels"],
            service["spec"]["selector"]
        );
        assert_eq!(
            deployment["spec"]["template"]["metadata"]["labels"],
            service["spec"]["selector"]
        );
        let security = &deployment["spec"]["template"]["spec"]["containers"][0]["securityContext"];
        assert_eq!(security["allowPrivilegeEscalation"], false);
        assert_eq!(security["readOnlyRootFilesystem"], true);
        assert_eq!(security["capabilities"]["drop"], json!(["ALL"]));
    }
}

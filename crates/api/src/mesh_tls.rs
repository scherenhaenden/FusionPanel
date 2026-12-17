//! Optional mutually authenticated mesh listener. Only node endpoints are exposed.
#![forbid(unsafe_code)]
use axum::{
    extract::Request,
    http::{header::AUTHORIZATION, StatusCode},
    middleware::{self, Next},
    response::IntoResponse,
    Router,
};
use hyper_util::{rt::TokioIo, server::conn::auto::Builder, service::TowerToHyperService};
use rustls::{
    pki_types::{pem::PemObject, CertificateDer, PrivateKeyDer},
    server::WebPkiClientVerifier,
    RootCertStore, ServerConfig,
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use subtle::ConstantTimeEq;
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Enrollment {
    node_id: Uuid,
    certificate_sha256: String,
    token_sha256: String,
}

fn protected_file(path: &Path, secret: bool) -> io::Result<Vec<u8>> {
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

fn env_file(name: &str, secret: bool) -> io::Result<Vec<u8>> {
    let path =
        std::env::var_os(name).ok_or_else(|| io::Error::other("missing mesh configuration"))?;
    protected_file(&PathBuf::from(path), secret)
}

fn digest(s: &str) -> Option<[u8; 32]> {
    let mut bytes = [0; 32];
    hex::decode_to_slice(s, &mut bytes).ok()?;
    Some(bytes)
}

type MeshBindings = HashMap<[u8; 32], (Uuid, [u8; 32])>;

fn load() -> io::Result<(Arc<ServerConfig>, MeshBindings)> {
    let ca = env_file("FUSIONPANEL_MESH_CA", false)?;
    let cert = env_file("FUSIONPANEL_MESH_SERVER_CERT", false)?;
    let key = env_file("FUSIONPANEL_MESH_SERVER_KEY", true)?;
    let inventory = env_file("FUSIONPANEL_MESH_ENROLLMENTS", true)?;
    load_bytes(&ca, &cert, &key, &inventory)
}

fn load_bytes(
    ca: &[u8],
    cert: &[u8],
    key: &[u8],
    inventory: &[u8],
) -> io::Result<(Arc<ServerConfig>, MeshBindings)> {
    let entries: Vec<Enrollment> = serde_json::from_slice(inventory).map_err(io::Error::other)?;
    if entries.is_empty() || entries.len() > 4096 {
        return Err(io::Error::other("invalid mesh inventory"));
    }
    let mut bindings = HashMap::new();
    let mut nodes = std::collections::HashSet::new();
    let mut tokens = std::collections::HashSet::new();
    for entry in entries {
        let cert = digest(&entry.certificate_sha256)
            .ok_or_else(|| io::Error::other("invalid certificate fingerprint"))?;
        let token = digest(&entry.token_sha256)
            .ok_or_else(|| io::Error::other("invalid token fingerprint"))?;
        if entry.node_id.is_nil()
            || !nodes.insert(entry.node_id)
            || !tokens.insert(token)
            || bindings.insert(cert, (entry.node_id, token)).is_some()
        {
            return Err(io::Error::other("duplicate mesh enrollment"));
        }
    }
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut roots = RootCertStore::empty();
    for cert in CertificateDer::pem_slice_iter(ca) {
        roots
            .add(cert.map_err(io::Error::other)?)
            .map_err(io::Error::other)?;
    }
    if roots.is_empty() {
        return Err(io::Error::other("empty mesh CA"));
    }
    let verifier = WebPkiClientVerifier::builder_with_provider(Arc::new(roots), provider.clone())
        .build()
        .map_err(io::Error::other)?;
    let certs = CertificateDer::pem_slice_iter(cert)
        .collect::<Result<Vec<_>, _>>()
        .map_err(io::Error::other)?;
    let key = PrivateKeyDer::from_pem_slice(key).map_err(io::Error::other)?;
    let config = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(io::Error::other)?
        .with_client_cert_verifier(verifier)
        .with_single_cert(certs, key)
        .map_err(io::Error::other)?;
    Ok((Arc::new(config), bindings))
}

fn allowed_path(req: &Request, node: Uuid) -> bool {
    if req.method() != axum::http::Method::POST {
        return false;
    }
    let parts: Vec<_> = req.uri().path().split('/').collect();
    match parts.as_slice() {
        ["", "v1", "nodes", id, "heartbeat" | "metrics"] => Uuid::parse_str(id).ok() == Some(node),
        ["", "v1", "jobs", "claim"] => true,
        ["", "v1", "jobs", id, action] => {
            Uuid::parse_str(id).is_ok() && matches!(*action, "logs" | "complete")
        }
        _ => false,
    }
}

/// TLS mode never falls back to plaintext. Enrollments are bound to both the
/// client certificate and the existing node bearer token.
pub async fn serve(
    listener: TcpListener,
    app: Router,
    shutdown: impl std::future::Future<Output = ()>,
) -> io::Result<()> {
    serve_configured(listener, app, shutdown, load()?).await
}

async fn serve_configured(
    listener: TcpListener,
    app: Router,
    shutdown: impl std::future::Future<Output = ()>,
    (config, bindings): (Arc<ServerConfig>, MeshBindings),
) -> io::Result<()> {
    let acceptor = TlsAcceptor::from(config);
    let bindings = Arc::new(bindings);
    let slots = Arc::new(tokio::sync::Semaphore::new(64));
    tokio::pin!(shutdown);
    loop {
        tokio::select! {
            _ = &mut shutdown => return Ok(()),
            accepted = listener.accept() => {
                let (socket, _) = accepted?;
                let Ok(permit) = slots.clone().try_acquire_owned() else { continue; };
                let acceptor = acceptor.clone();
                let bindings = bindings.clone();
                let app = app.clone();
                tokio::spawn(async move {
                    let _permit = permit;
                    let tls = match tokio::time::timeout(Duration::from_secs(10), acceptor.accept(socket)).await {
                        Ok(Ok(tls)) => tls,
                        Ok(Err(_error)) => {
                            #[cfg(test)]
                            eprintln!("fixture TLS handshake failed: {_error}");
                            return;
                        }
                        Err(_) => return,
                    };
                    let Some(cert) = tls.get_ref().1.peer_certificates().and_then(|c| c.first()) else { return; };
                    let fingerprint: [u8;32] = Sha256::digest(cert.as_ref()).into();
                    let Some(&(node, expected)) = bindings.get(&fingerprint) else {
                        #[cfg(test)]
                        eprintln!("fixture peer certificate not enrolled");
                        return;
                    };
                    let guarded = app.layer(middleware::from_fn(move |req: Request, next: Next| async move {
                        let token = req.headers().get(AUTHORIZATION).and_then(|h| h.to_str().ok())
                            .and_then(|h| h.strip_prefix("Bearer "));
                        let valid = token.is_some_and(|t| {
                            let hash: [u8;32] = Sha256::digest(t.as_bytes()).into();
                            bool::from(hash.ct_eq(&expected))
                        });
                        if !valid || !allowed_path(&req, node) {
                            return StatusCode::UNAUTHORIZED.into_response();
                        }
                        next.run(req).await
                    }));
                    let service = TowerToHyperService::new(guarded);
                    let builder = Builder::new(hyper_util::rt::TokioExecutor::new());
                    let _ = tokio::time::timeout(Duration::from_secs(600),
                        builder.serve_connection(TokioIo::new(tls), service)).await;
                });
            }
        }
    }
}

#[cfg(test)]
mod live_tests;

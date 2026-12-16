//! Administrator-managed signed plugins and external catalog synchronization.
use super::{node_jobs, websites::website_authorization_context, AppState, ErrorResponse};
use axum::{
    extract::{Path, State},
    http::HeaderMap,
    routing::{get, post},
    Json, Router,
};
use fusionpanel_control_store::{OwnershipMode, StoreError};
use fusionpanel_plugin_runtime::{
    self as runtime, CatalogFeed, Hook, Runtime, SignedPlugin, UiSlot,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/plugins", get(list).post(install))
        .route("/v1/plugins/{id}/invoke", post(invoke))
        .route("/v1/catalog/{id}/sync", post(sync))
}
fn bad() -> ErrorResponse {
    node_jobs::bad_request()
}
async fn tenant(state: &AppState, headers: &HeaderMap) -> Result<Uuid, ErrorResponse> {
    if !node_jobs::authorized_admin(state, headers) {
        return Err(node_jobs::unauthorized());
    }
    Ok(website_authorization_context(state, headers)
        .await?
        .tenant_id
        .to_uuid())
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct KeyPolicy {
    public_key_hex: String,
    hooks: BTreeSet<Hook>,
    ui_slots: BTreeSet<UiSlot>,
}
fn policy(
    plugin: &SignedPlugin,
) -> Result<(BTreeMap<String, String>, BTreeSet<Hook>), ErrorResponse> {
    let raw = std::env::var("FUSIONPANEL_PLUGIN_TRUSTED_KEYS").map_err(|_| bad())?;
    if raw.len() > 65536 {
        return Err(bad());
    }
    let keys: BTreeMap<String, KeyPolicy> = serde_json::from_str(&raw).map_err(|_| bad())?;
    let p = keys.get(&plugin.manifest.key_id).ok_or_else(bad)?;
    if plugin
        .manifest
        .ui
        .iter()
        .any(|u| !p.ui_slots.contains(&u.slot))
    {
        return Err(bad());
    }
    Ok((
        keys.iter()
            .map(|(id, p)| (id.clone(), p.public_key_hex.clone()))
            .collect(),
        p.hooks.clone(),
    ))
}
fn hosts() -> BTreeSet<String> {
    std::env::var("FUSIONPANEL_EXTERNAL_HOSTS")
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase)
        .collect()
}
async fn install(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(plugin): Json<SignedPlugin>,
) -> Result<Json<Value>, ErrorResponse> {
    let tenant = tenant(&state, &headers).await?;
    let (keys, hooks) = policy(&plugin)?;
    runtime::verify_plugin(&plugin, &keys, &hooks).map_err(|_| bad())?;
    let id = plugin.manifest.id;
    let manifest = plugin.manifest.clone();
    let stored = json!({"kind":"signed_plugin", "bundle":plugin});
    state
        .control_store
        .lock()
        .await
        .create_resource(tenant, id, OwnershipMode::PlatformManaged, stored)
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({"plugin":manifest, "state":"installed"})))
}
async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let tenant = tenant(&state, &headers).await?;
    let records = state
        .control_store
        .lock()
        .await
        .list_tenant_resources(tenant)
        .map_err(|_| node_jobs::internal_error())?;
    let plugins: Vec<_> = records
        .iter()
        .filter(|r| r.desired_state["kind"] == "signed_plugin")
        .map(|r| r.desired_state["bundle"]["manifest"].clone())
        .collect();
    Ok(Json(json!({"plugins":plugins})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Invoke {
    hook: Hook,
    delivery_id: Uuid,
    event: Value,
}
async fn invoke(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(req): Json<Invoke>,
) -> Result<Json<Value>, ErrorResponse> {
    let tenant = tenant(&state, &headers).await?;
    if req.delivery_id.is_nil() {
        return Err(bad());
    }
    let resource = state
        .control_store
        .lock()
        .await
        .get_tenant_resource(tenant, id)
        .map_err(|e| match e {
            StoreError::NotFound(_) => bad(),
            _ => node_jobs::internal_error(),
        })?;
    if resource.desired_state["kind"] != "signed_plugin" {
        return Err(bad());
    }
    let plugin: SignedPlugin = serde_json::from_value(resource.desired_state["bundle"].clone())
        .map_err(|_| node_jobs::internal_error())?;
    let (keys, hooks) = policy(&plugin)?;
    let wasm = runtime::verify_plugin(&plugin, &keys, &hooks).map_err(|_| bad())?;
    if !plugin.manifest.hooks.contains(&req.hook) {
        return Err(bad());
    }
    let event = json!({"tenant_id":tenant,"data":req.event,"delivery_id":req.delivery_id});
    match plugin.manifest.runtime {
        Runtime::Wasm { .. } => {
            let wasm = wasm.ok_or_else(bad)?;
            let allowed = plugin.manifest.hooks;
            tokio::task::spawn_blocking(move || {
                runtime::execute_wasm(&wasm, req.hook, &allowed, &event)
            })
            .await
            .map_err(|_| node_jobs::internal_error())?
            .map_err(|_| bad())?;
        }
        Runtime::Webhook { url } => {
            // Secrets are provisioned per plugin, never included in the manifest.
            let raw = std::env::var("FUSIONPANEL_WEBHOOK_SECRETS").map_err(|_| bad())?;
            let secrets: BTreeMap<Uuid, String> = serde_json::from_str(&raw).map_err(|_| bad())?;
            let secret = hex::decode(secrets.get(&id).ok_or_else(bad)?).map_err(|_| bad())?;
            runtime::deliver_webhook(
                &url,
                &hosts(),
                &secret,
                req.hook,
                &plugin.manifest.hooks,
                req.delivery_id,
                &event,
            )
            .await
            .map_err(|_| bad())?;
        }
    }
    Ok(Json(
        json!({"plugin_id":id,"delivery_id":req.delivery_id,"state":"completed"}),
    ))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SyncRequest {
    feed: CatalogFeed,
    expected_revision: Option<u64>,
}
async fn sync(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(req): Json<SyncRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let tenant = tenant(&state, &headers).await?;
    if id.is_nil() {
        return Err(bad());
    }
    let entries = runtime::sync_catalog(&req.feed, &hosts())
        .await
        .map_err(|_| bad())?;
    let data = json!({"kind":"external_catalog", "feed":req.feed, "entries":entries});
    let mut store = state.control_store.lock().await;
    let revision = match req.expected_revision {
        Some(revision) => {
            let old = store.get_tenant_resource(tenant, id).map_err(|_| bad())?;
            if old.desired_state["kind"] != "external_catalog" {
                return Err(bad());
            }
            store
                .update_tenant_desired_state(tenant, id, revision, data.clone())
                .map_err(|_| bad())?
        }
        None => {
            store
                .create_resource(tenant, id, OwnershipMode::PlatformManaged, data.clone())
                .map_err(|_| bad())?;
            1
        }
    };
    Ok(Json(
        json!({"catalog_id":id,"revision":revision,"entries":data["entries"]}),
    ))
}

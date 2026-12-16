//! Administrator-managed signed plugins and external catalog synchronization.
use super::{
    node_jobs,
    websites::{require_website_permission, website_authorization_context},
    AppState, ErrorResponse,
};
use axum::{
    extract::{Path, Query, State},
    http::HeaderMap,
    routing::{get, post},
    Json, Router,
};
use chrono::{DateTime, Utc};
use fusionpanel_control_store::{OwnershipMode, PluginDelivery, PluginEvent, StoreError};
use fusionpanel_plugin_runtime::{
    self as runtime, CatalogFeed, Hook, Runtime, SignedPlugin, UiSlot,
};
use identity::Permission;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/plugins", get(list).post(install))
        .route("/v1/plugins/{id}/invoke", post(invoke))
        .route("/v1/plugin-extensions", get(extensions))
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
    let stored =
        json!({"kind":"signed_plugin", "bundle":plugin, "activated_at":Utc::now().to_rfc3339()});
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
struct ExtensionQuery {
    slot: UiSlot,
    site_id: Option<Uuid>,
}

/// Return only signed, currently trusted display labels. No bundle, code,
/// credentials or arbitrary markup is exposed to the browser.
async fn extensions(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ExtensionQuery>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    match (query.slot, query.site_id) {
        (UiSlot::SiteDetails, Some(site_id)) if !site_id.is_nil() => {
            require_website_permission(&context, Permission::SiteRead, Some(site_id))?;
            state
                .control_store
                .lock()
                .await
                .get_website_for_tenant(site_id, context.tenant_id.to_uuid())
                .map_err(|_| bad())?;
        }
        (UiSlot::Dashboard, None) => {
            require_website_permission(&context, Permission::TenantRead, None)?;
        }
        _ => return Err(bad()),
    }
    let records = state
        .control_store
        .lock()
        .await
        .list_tenant_resources(context.tenant_id.to_uuid())
        .map_err(|_| node_jobs::internal_error())?;
    let mut result = Vec::new();
    for record in records {
        if result.len() >= 100 {
            break;
        }
        if record.desired_state["kind"] != "signed_plugin" {
            continue;
        }
        let Ok(plugin) =
            serde_json::from_value::<SignedPlugin>(record.desired_state["bundle"].clone())
        else {
            continue;
        };
        let Ok((keys, hooks)) = policy(&plugin) else {
            continue;
        };
        if runtime::verify_plugin(&plugin, &keys, &hooks).is_err() {
            continue;
        }
        for item in &plugin.manifest.ui {
            if item.slot == query.slot && result.len() < 100 {
                result.push(json!({"plugin_id":record.resource_id,"plugin_name":plugin.manifest.name,"slot":item.slot,"label":item.label}));
            }
        }
    }
    Ok(Json(json!({"extensions":result})))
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
    let event = json!({"tenant_id":tenant,"data":req.event,"delivery_id":req.delivery_id});
    execute_plugin(&state, tenant, id, req.hook, req.delivery_id, event).await?;
    Ok(Json(
        json!({"plugin_id":id,"delivery_id":req.delivery_id,"state":"completed"}),
    ))
}
async fn execute_plugin(
    state: &AppState,
    tenant: Uuid,
    id: Uuid,
    hook: Hook,
    delivery_id: Uuid,
    event: Value,
) -> Result<(), ErrorResponse> {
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
    if !plugin.manifest.hooks.contains(&hook) {
        return Err(bad());
    }
    match plugin.manifest.runtime {
        Runtime::Wasm { .. } => {
            let wasm = wasm.ok_or_else(bad)?;
            let allowed = plugin.manifest.hooks;
            tokio::task::spawn_blocking(move || {
                runtime::execute_wasm(&wasm, hook, &allowed, &event)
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
                hook,
                &plugin.manifest.hooks,
                delivery_id,
                &event,
            )
            .await
            .map_err(|_| bad())?;
        }
    }
    Ok(())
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

/// Global alert rules have no tenant field. Only explicitly mapped rules may
/// emit a tenant-scoped plugin event. An absent or invalid mapping emits none.
pub(super) fn alert_tenant(rule: &str) -> Option<Uuid> {
    let raw = std::env::var("FUSIONPANEL_ALERT_PLUGIN_TENANTS").ok()?;
    if raw.len() > 65536 {
        return None;
    }
    let mapping: BTreeMap<String, Uuid> = serde_json::from_str(&raw).ok()?;
    mapping.get(rule).copied().filter(|id| !id.is_nil())
}
fn hook_name(hook: Hook) -> &'static str {
    match hook {
        Hook::OnSiteCreate => "on_site_create",
        Hook::OnBackupComplete => "on_backup_complete",
        Hook::OnAlertFire => "on_alert_fire",
    }
}
fn delivery_id(event: &str, plugin: Uuid) -> Uuid {
    let mut digest = Sha256::new();
    digest.update(b"fusionpanel-plugin-delivery-v1\0");
    digest.update(event.as_bytes());
    digest.update(plugin.as_bytes());
    let hash = digest.finalize();
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&hash[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x80;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Uuid::from_bytes(bytes)
}
fn parse_hook(name: &str) -> Option<Hook> {
    match name {
        "on_site_create" => Some(Hook::OnSiteCreate),
        "on_backup_complete" => Some(Hook::OnBackupComplete),
        "on_alert_fire" => Some(Hook::OnAlertFire),
        _ => None,
    }
}
fn active_at(record: &fusionpanel_control_store::ResourceRecord, time: &str, hook: Hook) -> bool {
    if record.desired_state["kind"] != "signed_plugin" {
        return false;
    }
    let Some(activated) = record.desired_state["activated_at"].as_str() else {
        return false;
    };
    let (Ok(activated), Ok(time)) = (
        DateTime::parse_from_rfc3339(activated),
        DateTime::parse_from_rfc3339(time),
    ) else {
        return false;
    };
    if activated > time {
        return false;
    }
    serde_json::from_value::<SignedPlugin>(record.desired_state["bundle"].clone())
        .is_ok_and(|p| p.manifest.hooks.contains(&hook))
}
async fn recover_job(state: &AppState, job: &fusionpanel_jobs::Job) -> Result<(), ()> {
    use fusionpanel_agent_protocol::{Operation, Request};
    let Ok(req) = serde_json::from_value::<Request>(job.payload.clone()) else {
        return Ok(());
    };
    let mut store = state.control_store.lock().await;
    let (tenant, hook, event) = match req.operation {
        Operation::SiteApply(p) => {
            let Ok(site) = store.get_website(p.site_id) else {
                return Ok(());
            };
            (
                site.tenant_id,
                Hook::OnSiteCreate,
                json!({"site_id":p.site_id,"request_id":req.request_id}),
            )
        }
        Operation::BackupCreate(p) => {
            if store
                .get_backup_for_tenant(p.backup_id, p.tenant_id)
                .map_err(|_| ())?
                .is_none()
            {
                return Ok(());
            }
            (
                p.tenant_id,
                Hook::OnBackupComplete,
                json!({"backup_id":p.backup_id,"request_id":req.request_id}),
            )
        }
        _ => return Ok(()),
    };
    store
        .enqueue_plugin_event(&PluginEvent {
            id: format!("job:{}", job.id),
            tenant_id: tenant,
            hook: hook_name(hook).into(),
            event,
            occurred_at: job.updated_at.to_rfc3339(),
        })
        .map_err(|_| ())
}
async fn tick(state: &AppState, cursor: &mut i64) -> Result<(), ()> {
    // Revisit old row IDs on each pass because queued jobs can finish out of
    // order. Event IDs make recovery idempotent across restarts and replicas.
    let jobs = state
        .jobs_store
        .lock()
        .await
        .succeeded_after(*cursor, 100)
        .map_err(|_| ())?;
    if jobs.is_empty() {
        *cursor = 0;
    }
    for (row, job) in jobs {
        recover_job(state, &job).await?;
        *cursor = row;
    }
    let events = state
        .control_store
        .lock()
        .await
        .pending_plugin_events()
        .map_err(|_| ())?;
    for event in events {
        let Some(hook) = parse_hook(&event.hook) else {
            continue;
        };
        let mut store = state.control_store.lock().await;
        let records = store
            .list_tenant_resources(event.tenant_id)
            .map_err(|_| ())?;
        let deliveries: Vec<_> = records
            .iter()
            .filter(|r| active_at(r, &event.occurred_at, hook))
            .map(|r| (delivery_id(&event.id, r.resource_id), r.resource_id))
            .collect();
        store
            .expand_plugin_event(&event, &deliveries)
            .map_err(|_| ())?;
    }
    // One bounded delivery at a time per process. A lease fences concurrent
    // replicas; retries reuse the same signed delivery ID.
    for _ in 0..8 {
        let now = Utc::now().timestamp();
        let delivery = state
            .control_store
            .lock()
            .await
            .claim_plugin_delivery(now)
            .map_err(|_| ())?;
        let Some(delivery) = delivery else {
            break;
        };
        let success = deliver(state, &delivery).await.is_ok();
        state
            .control_store
            .lock()
            .await
            .finish_plugin_delivery(&delivery, success, Utc::now().timestamp())
            .map_err(|_| ())?;
    }
    Ok(())
}
async fn deliver(state: &AppState, d: &PluginDelivery) -> Result<(), ErrorResponse> {
    let hook = parse_hook(&d.hook).ok_or_else(bad)?;
    let event = json!({"tenant_id":d.tenant_id,"data":d.event,"delivery_id":d.id});
    execute_plugin(state, d.tenant_id, d.plugin_id, hook, d.id, event).await
}
pub(super) fn spawn_dispatcher(state: AppState) {
    tokio::spawn(async move {
        let mut cursor = 0;
        loop {
            let _ = tick(&state, &mut cursor).await;
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        }
    });
}

#[cfg(test)]
mod outbox_tests {
    use super::*;
    #[test]
    fn stable_delivery_ids_are_scoped() {
        let plugin = Uuid::new_v4();
        assert_eq!(delivery_id("job:1", plugin), delivery_id("job:1", plugin));
        assert_ne!(delivery_id("job:1", plugin), delivery_id("job:2", plugin));
        assert_ne!(
            delivery_id("job:1", plugin),
            delivery_id("job:1", Uuid::new_v4())
        );
    }
}

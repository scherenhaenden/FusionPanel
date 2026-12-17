//! Tenant-scoped resource operations, backed by SQLite or an activated PostgreSQL source.
//! Other panel repositories remain SQLite-only until their separate migration.
#![forbid(unsafe_code)]

use super::{
    node_jobs, websites::website_authorization_context, AppState, ErrorDetail, ErrorResponse,
};
use axum::{
    extract::{Extension, Path, State},
    http::HeaderMap,
    routing::get,
    Json, Router,
};
use fusionpanel_control_store::{
    ControlResourceBackend, LeaderHealth, LeaderLease, OwnershipMode, PgControlError,
    PostgresControlStore, ResourceRecord, StoreError,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

#[derive(Clone)]
pub(super) struct PostgresResources(Arc<Mutex<PostgresControlStore>>);

impl PostgresResources {
    /// An incomplete configuration fails startup instead of falling back to SQLite.
    pub(super) fn from_env() -> Result<Option<Self>, &'static str> {
        let dsn = std::env::var("FUSIONPANEL_POSTGRES_DSN").ok();
        let source = std::env::var("FUSIONPANEL_POSTGRES_SOURCE_ID").ok();
        let ca = std::env::var_os("FUSIONPANEL_POSTGRES_CA_DER");
        if dsn.is_none() && source.is_none() && ca.is_none() {
            return Ok(None);
        }
        let dsn = dsn.ok_or("PostgreSQL resource DSN is required")?;
        let source = source
            .and_then(|s| Uuid::parse_str(&s).ok())
            .filter(|id| !id.is_nil())
            .ok_or("PostgreSQL resource source ID is required")?;
        let ca = match ca {
            Some(path) => {
                let meta = std::fs::metadata(&path).map_err(|_| "cannot read PostgreSQL CA")?;
                if !meta.is_file() || meta.len() > 1024 * 1024 {
                    return Err("invalid PostgreSQL CA");
                }
                vec![std::fs::read(path).map_err(|_| "cannot read PostgreSQL CA")?]
            }
            None => Vec::new(),
        };
        let store = PostgresControlStore::connect_with_ca(&dsn, source, &ca)
            .map_err(|_| "cannot connect to PostgreSQL resource backend with verified TLS")?;
        Ok(Some(Self(Arc::new(Mutex::new(store)))))
    }

    /// Each replica competes for the same source-scoped maintenance lease.
    pub(super) fn spawn_maintenance(&self) {
        let pg = self.clone();
        let owner = Uuid::new_v4();
        tokio::spawn(async move {
            let mut lease: Option<LeaderLease> = None;
            loop {
                let previous = lease.take();
                match pg
                    .clone()
                    .run(move |store| store.maintenance_tick(owner, previous))
                    .await
                {
                    Ok(next) => lease = next,
                    Err(_) => eprintln!("PostgreSQL maintenance lease unavailable"),
                }
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            }
        });
    }

    pub(super) async fn run<T: Send + 'static>(
        self,
        f: impl FnOnce(&mut PostgresControlStore) -> Result<T, PgControlError> + Send + 'static,
    ) -> Result<T, ErrorResponse> {
        tokio::task::spawn_blocking(move || {
            let mut store = self.0.lock().map_err(|_| node_jobs::internal_error())?;
            f(&mut store).map_err(pg_error)
        })
        .await
        .map_err(|_| node_jobs::internal_error())?
    }
}

fn store_error(error: StoreError) -> ErrorResponse {
    match error {
        StoreError::NotFound(_) => ErrorResponse {
            error: ErrorDetail {
                code: "not_found",
                message: "Resource not found",
            },
        },
        StoreError::Conflict { .. } => ErrorResponse {
            error: ErrorDetail {
                code: "conflict",
                message: "Resource revision changed",
            },
        },
        _ => node_jobs::internal_error(),
    }
}

fn pg_error(error: PgControlError) -> ErrorResponse {
    match error {
        PgControlError::Store(error) => store_error(error),
        _ => node_jobs::internal_error(),
    }
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/control/leader", get(leader))
        .route("/v1/control/resources", get(list).post(create))
        .route("/v1/control/resources/{id}", get(read).put(update))
}

async fn leader(
    State(state): State<AppState>,
    headers: HeaderMap,
    pg: Option<Extension<PostgresResources>>,
) -> Result<Json<Option<LeaderHealth>>, ErrorResponse> {
    if !node_jobs::authorized_admin(&state, &headers) {
        return Err(node_jobs::unauthorized());
    }
    let Some(Extension(pg)) = pg else {
        return Err(node_jobs::bad_request());
    };
    Ok(Json(pg.run(|store| store.leader_health()).await?))
}

async fn tenant(state: &AppState, headers: &HeaderMap) -> Result<Uuid, ErrorResponse> {
    // This administrative API handles arbitrary desired state. Require the
    // operator token and the same tenant context validation as other admin APIs.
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
struct Create {
    id: Uuid,
    ownership_mode: OwnershipMode,
    desired_state: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Update {
    expected_revision: u64,
    desired_state: Value,
}

async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    pg: Option<Extension<PostgresResources>>,
) -> Result<Json<Vec<ResourceRecord>>, ErrorResponse> {
    let tenant = tenant(&state, &headers).await?;
    let records = match pg {
        Some(Extension(pg)) => pg.run(move |s| s.list_tenant_resources(tenant)).await?,
        None => state
            .control_store
            .lock()
            .await
            .list_tenant_resources(tenant)
            .map_err(store_error)?,
    };
    Ok(Json(records))
}

async fn read(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    pg: Option<Extension<PostgresResources>>,
) -> Result<Json<ResourceRecord>, ErrorResponse> {
    let tenant = tenant(&state, &headers).await?;
    let record = match pg {
        Some(Extension(pg)) => pg.run(move |s| s.get_tenant_resource(tenant, id)).await?,
        None => state
            .control_store
            .lock()
            .await
            .get_tenant_resource(tenant, id)
            .map_err(store_error)?,
    };
    Ok(Json(record))
}

async fn create(
    State(state): State<AppState>,
    headers: HeaderMap,
    pg: Option<Extension<PostgresResources>>,
    Json(req): Json<Create>,
) -> Result<Json<Value>, ErrorResponse> {
    let tenant = tenant(&state, &headers).await?;
    if req.id.is_nil() || !req.desired_state.is_object() {
        return Err(node_jobs::bad_request());
    }
    let id = req.id;
    match pg {
        Some(Extension(pg)) => {
            pg.run(move |s| s.create_resource(tenant, id, req.ownership_mode, req.desired_state))
                .await?
        }
        None => state
            .control_store
            .lock()
            .await
            .create_resource(tenant, id, req.ownership_mode, req.desired_state)
            .map_err(store_error)?,
    }
    Ok(Json(json!({"id": id, "revision": 1})))
}

async fn update(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    pg: Option<Extension<PostgresResources>>,
    Json(req): Json<Update>,
) -> Result<Json<Value>, ErrorResponse> {
    let tenant = tenant(&state, &headers).await?;
    if !req.desired_state.is_object() || req.expected_revision == 0 {
        return Err(node_jobs::bad_request());
    }
    let revision = match pg {
        Some(Extension(pg)) => {
            pg.run(move |s| {
                s.update_tenant_desired_state(tenant, id, req.expected_revision, req.desired_state)
            })
            .await?
        }
        None => state
            .control_store
            .lock()
            .await
            .update_tenant_desired_state(tenant, id, req.expected_revision, req.desired_state)
            .map_err(store_error)?,
    };
    Ok(Json(json!({"id": id, "revision": revision})))
}

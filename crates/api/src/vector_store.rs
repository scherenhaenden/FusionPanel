#![forbid(unsafe_code)]

use super::{
    node_jobs,
    websites::{require_website_permission, website_authorization_context},
    AppState, ErrorDetail, ErrorResponse,
};
use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
    Json, Router,
};
use chrono::Utc;
use fusionpanel_control_store::{NewVectorCollectionSpec, StoreError, VectorEngine};
use identity::Permission;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateVectorCollectionRequest {
    name: String,
    engine: VectorEngine,
    dimensions: u32,
    #[serde(default = "default_distance_metric")]
    distance_metric: String,
    #[serde(default = "default_replicas")]
    replicas: u32,
    #[serde(default = "default_hnsw_ef_construct")]
    hnsw_ef_construct: u32,
}

fn default_distance_metric() -> String {
    "cosine".to_string()
}

fn default_replicas() -> u32 {
    1
}

fn default_hnsw_ef_construct() -> u32 {
    128
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RagIngestRequest {
    source_uri: String,
    chunks_ingested: u64,
    p99_latency_ms: u32,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/v1/vector/collections",
            get(list_collections).post(create_collection),
        )
        .route(
            "/v1/vector/collections/{id}/ingest",
            post(ingest_collection),
        )
}

fn bad_request(message: &'static str) -> ErrorResponse {
    ErrorResponse {
        error: ErrorDetail {
            code: "bad_request",
            message,
        },
    }
}

fn not_found() -> ErrorResponse {
    ErrorResponse {
        error: ErrorDetail {
            code: "not_found",
            message: "Vector collection not found",
        },
    }
}

fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::Parse(_) => bad_request("Invalid vector store request"),
        StoreError::NotFound(_) => not_found(),
        _ => node_jobs::internal_error(),
    }
}

async fn list_collections(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::DatabaseManage, None)?;
    let tenant = context.tenant_id.to_uuid();
    let collections = state
        .control_store
        .lock()
        .await
        .list_vector_collections(tenant)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "collections": collections })))
}

async fn create_collection(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<CreateVectorCollectionRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::DatabaseManage, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let collection = state
        .control_store
        .lock()
        .await
        .create_vector_collection(
            NewVectorCollectionSpec {
                tenant_id: tenant,
                name: body.name,
                engine: body.engine,
                dimensions: body.dimensions,
                distance_metric: body.distance_metric,
                replicas: body.replicas,
                hnsw_ef_construct: body.hnsw_ef_construct,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "collection": collection })),
    ))
}

async fn ingest_collection(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<RagIngestRequest>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::DatabaseManage, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let (job, collection) = state
        .control_store
        .lock()
        .await
        .record_rag_ingest(
            tenant,
            id,
            &body.source_uri,
            body.chunks_ingested,
            body.p99_latency_ms,
            &now,
        )
        .map_err(map_store_error)?;
    Ok(Json(json!({ "job": job, "collection": collection })))
}

#[cfg(test)]
mod tests {
    use crate::app;
    use crate::jobs_backend::ApiJobs as JobStore;
    use crate::AppState;
    use axum::{
        body::Body,
        http::{header, Request, StatusCode},
    };
    use fusionpanel_control_store::ControlStore;
    use identity::{Role, RoleBinding, Scope, Session, SqliteIdentityStore, TenantId, User};
    use serde_json::{json, Value};
    use std::sync::Arc;
    use tokio::sync::Mutex;
    use tower::ServiceExt;
    use uuid::Uuid;

    fn test_state() -> AppState {
        AppState {
            billing_backend: crate::billing_backend::BillingBackend::Sqlite,
            admin_token: Arc::new("test-admin-token".to_string()),
            identity_store: Arc::new(Mutex::new(SqliteIdentityStore::in_memory().unwrap())),
            control_store: Arc::new(Mutex::new(ControlStore::new_in_memory().unwrap())),
            jobs_store: Arc::new(Mutex::new(JobStore::in_memory().unwrap())),
            frontend_dir: None,
            metrics_store: crate::metrics::shared_store(),
            alerts_store: crate::alerts::test_store(),
        }
    }

    async fn create_session(state: &AppState, tenant_id: Uuid, role: Role) -> String {
        let user = User::new(
            format!("vector-test-{}", Uuid::new_v4()),
            format!("{}@example.test", Uuid::new_v4()),
            "synthetic-password-hash".to_string(),
        )
        .unwrap();
        let tid = TenantId::from(tenant_id);
        let session = Session::new(user.id(), tid, 3600, 1800).unwrap();
        let token = session.id().to_string();
        let store = state.identity_store.lock().await;
        store.create_user(&user).unwrap();
        store
            .save_role_binding(&RoleBinding {
                user_id: user.id(),
                role,
                scope: Scope::Tenant { tenant_id: tid },
            })
            .unwrap();
        store.save_session(&session).unwrap();
        token
    }

    #[tokio::test]
    async fn vector_store_routes_create_list_and_ingest_rag_chunks() {
        let state = test_state();
        let tenant_id = Uuid::new_v4();
        let session_id = create_session(&state, tenant_id, Role::tenant_admin()).await;
        let router = app(state);

        let create_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/vector/collections")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "name": "knowledge-base",
                            "engine": "qdrant_ha",
                            "dimensions": 1536,
                            "distance_metric": "cosine",
                            "replicas": 3,
                            "hnsw_ef_construct": 128
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(create_res.status(), StatusCode::CREATED);
        let c_bytes = axum::body::to_bytes(create_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let c_json: Value = serde_json::from_slice(&c_bytes).unwrap();
        let col_id = c_json["collection"]["id"].as_str().unwrap();

        let list_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/v1/vector/collections")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(list_res.status(), StatusCode::OK);
        let l_bytes = axum::body::to_bytes(list_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let l_json: Value = serde_json::from_slice(&l_bytes).unwrap();
        assert_eq!(l_json["collections"].as_array().unwrap().len(), 1);

        let ingest_res = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/vector/collections/{col_id}/ingest"))
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "source_uri": "s3://rag-corpus/runbooks.jsonl",
                            "chunks_ingested": 512,
                            "p99_latency_ms": 12
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ingest_res.status(), StatusCode::OK);
        let i_bytes = axum::body::to_bytes(ingest_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let i_json: Value = serde_json::from_slice(&i_bytes).unwrap();
        assert_eq!(i_json["job"]["status"], "completed");
        assert_eq!(i_json["collection"]["vector_count"], 512);
        assert_eq!(i_json["collection"]["p99_query_latency_ms"], 12);
    }
}

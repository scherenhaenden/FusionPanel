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
use fusionpanel_control_store::{InterconnectFabric, NewDistributedTrainJobSpec, StoreError};
use identity::Permission;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SubmitTrainJobRequest {
    name: String,
    nodes_required: u32,
    #[serde(default)]
    available_nodes: Option<u32>,
    gpus_per_node: u32,
    fabric: InterconnectFabric,
    #[serde(default = "default_nccl_topology")]
    nccl_topology: String,
    #[serde(default)]
    s3_checkpoint_uri: Option<String>,
}

fn default_nccl_topology() -> String {
    "ring".to_string()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecordCheckpointRequest {
    step: u64,
    s3_checkpoint_uri: String,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/v1/ai/train-jobs",
            get(list_train_jobs).post(submit_train_job),
        )
        .route("/v1/ai/train-jobs/{id}/checkpoint", post(record_checkpoint))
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
            message: "Distributed training job not found",
        },
    }
}

fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::Parse(_) => bad_request("Invalid distributed training job request"),
        StoreError::NotFound(_) => not_found(),
        _ => node_jobs::internal_error(),
    }
}

async fn list_train_jobs(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let jobs = state
        .control_store
        .lock()
        .await
        .list_distributed_train_jobs(tenant)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "jobs": jobs })))
}

async fn submit_train_job(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<SubmitTrainJobRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let available_nodes = body.available_nodes.unwrap_or(body.nodes_required);
    let job = state
        .control_store
        .lock()
        .await
        .submit_distributed_train_job(
            NewDistributedTrainJobSpec {
                tenant_id: tenant,
                name: body.name,
                nodes_required: body.nodes_required,
                available_nodes,
                gpus_per_node: body.gpus_per_node,
                fabric: body.fabric,
                nccl_topology: body.nccl_topology,
                s3_checkpoint_uri: body.s3_checkpoint_uri,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "job": job }))))
}

async fn record_checkpoint(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<RecordCheckpointRequest>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let job = state
        .control_store
        .lock()
        .await
        .record_train_checkpoint(tenant, id, body.step, &body.s3_checkpoint_uri, &now)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "job": job })))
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
            format!("dist-gpu-test-{}", Uuid::new_v4()),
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
    async fn distributed_train_job_routes_submit_checkpoint_and_list() {
        let state = test_state();
        let tenant_id = Uuid::new_v4();
        let session_id = create_session(&state, tenant_id, Role::tenant_admin()).await;
        let router = app(state);

        let create_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/ai/train-jobs")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "name": "mixtral-8x7b-sft",
                            "nodes_required": 4,
                            "available_nodes": 4,
                            "gpus_per_node": 8,
                            "fabric": "infiniband_rdma",
                            "nccl_topology": "tree"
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
        let job_id = c_json["job"]["id"].as_str().unwrap();
        assert_eq!(c_json["job"]["total_gpus"], 32);
        assert_eq!(c_json["job"]["gang_scheduled"], true);

        let ckpt_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/ai/train-jobs/{job_id}/checkpoint"))
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "step": 1200,
                            "s3_checkpoint_uri": "s3://training-ckpts/mixtral/step-1200"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ckpt_res.status(), StatusCode::OK);
        let ck_bytes = axum::body::to_bytes(ckpt_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let ck_json: Value = serde_json::from_slice(&ck_bytes).unwrap();
        assert_eq!(ck_json["job"]["checkpoint_step"], 1200);
        assert_eq!(
            ck_json["job"]["s3_checkpoint_uri"],
            "s3://training-ckpts/mixtral/step-1200"
        );
        assert_eq!(ck_json["job"]["status"], "checkpointed");

        let list_res = router
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/v1/ai/train-jobs")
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
        assert_eq!(l_json["jobs"].as_array().unwrap().len(), 1);
    }
}

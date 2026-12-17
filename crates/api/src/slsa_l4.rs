#![forbid(unsafe_code)]

use super::{
    node_jobs,
    websites::{require_website_permission, website_authorization_context},
    AppState, ErrorDetail, ErrorResponse,
};
use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    routing::post,
    Json, Router,
};
use chrono::Utc;
use fusionpanel_control_store::{StoreError, VexTriageStatus};
use identity::Permission;
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecordSlsaL4Request {
    artifact_digest: String,
    builder_id: String,
    source_uri: String,
    #[serde(default = "default_predicate_type")]
    in_toto_predicate_type: String,
    hermetic: bool,
    reproducible: bool,
    two_person_reviewed: bool,
}

fn default_predicate_type() -> String {
    "https://slsa.dev/provenance/v1".to_string()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecordVexRequest {
    artifact_digest: String,
    cve_id: String,
    status: VexTriageStatus,
    #[serde(default)]
    justification: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VerifySupplyChainRequest {
    artifact_digest: String,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/supply-chain/slsa-l4", post(record_slsa_l4))
        .route("/v1/supply-chain/vex", post(record_vex))
        .route("/v1/supply-chain/verify", post(verify_supply_chain))
}

fn bad_request(message: &'static str) -> ErrorResponse {
    ErrorResponse {
        error: ErrorDetail {
            code: "bad_request",
            message,
        },
    }
}

fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::Parse(_) => bad_request("Invalid supply-chain attestation or VEX request"),
        _ => node_jobs::internal_error(),
    }
}

async fn record_slsa_l4(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<RecordSlsaL4Request>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let attestation = state
        .control_store
        .lock()
        .await
        .record_slsa_l4_attestation(
            tenant,
            &body.artifact_digest,
            &body.builder_id,
            &body.source_uri,
            &body.in_toto_predicate_type,
            body.hermetic,
            body.reproducible,
            body.two_person_reviewed,
            &now,
        )
        .map_err(map_store_error)?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "attestation": attestation })),
    ))
}

async fn record_vex(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<RecordVexRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let advisory = state
        .control_store
        .lock()
        .await
        .record_vex_advisory(
            tenant,
            &body.artifact_digest,
            &body.cve_id,
            body.status,
            &body.justification,
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "advisory": advisory }))))
}

async fn verify_supply_chain(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<VerifySupplyChainRequest>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let decision = state
        .control_store
        .lock()
        .await
        .verify_supply_chain_gate(tenant, &body.artifact_digest)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "decision": decision })))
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
            format!("slsa-test-{}", Uuid::new_v4()),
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
    async fn supply_chain_routes_enforce_slsa_l4_and_vex_triage() {
        let state = test_state();
        let tenant_id = Uuid::new_v4();
        let session_id = create_session(&state, tenant_id, Role::tenant_admin()).await;
        let router = app(state);
        let digest = "sha256:cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";

        let att_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/supply-chain/slsa-l4")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "artifact_digest": digest,
                            "builder_id": "https://github.com/slsa-framework/slsa-github-generator",
                            "source_uri": "https://git.example.net/platform/api",
                            "hermetic": true,
                            "reproducible": true,
                            "two_person_reviewed": true
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(att_res.status(), StatusCode::CREATED);
        let a_bytes = axum::body::to_bytes(att_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let a_json: Value = serde_json::from_slice(&a_bytes).unwrap();
        assert_eq!(a_json["attestation"]["slsa_level"], 4);

        let vex_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/supply-chain/vex")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "artifact_digest": digest,
                            "cve_id": "CVE-2026-4242",
                            "status": "affected",
                            "justification": "vulnerable dependency"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(vex_res.status(), StatusCode::CREATED);

        let verify_blocked = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/supply-chain/verify")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(json!({ "artifact_digest": digest }).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(verify_blocked.status(), StatusCode::OK);
        let vb_bytes = axum::body::to_bytes(verify_blocked.into_body(), 1024 * 64)
            .await
            .unwrap();
        let vb_json: Value = serde_json::from_slice(&vb_bytes).unwrap();
        assert_eq!(vb_json["decision"]["allowed"], false);
        assert_eq!(vb_json["decision"]["slsa_l4_verified"], true);
        assert_eq!(
            vb_json["decision"]["blocking_cves"],
            json!(["CVE-2026-4242"])
        );

        let vex_fix = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/supply-chain/vex")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "artifact_digest": digest,
                            "cve_id": "CVE-2026-4242",
                            "status": "fixed",
                            "justification": "upgraded dependency"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(vex_fix.status(), StatusCode::CREATED);

        let verify_ok = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/supply-chain/verify")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(json!({ "artifact_digest": digest }).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(verify_ok.status(), StatusCode::OK);
        let vo_bytes = axum::body::to_bytes(verify_ok.into_body(), 1024 * 64)
            .await
            .unwrap();
        let vo_json: Value = serde_json::from_slice(&vo_bytes).unwrap();
        assert_eq!(vo_json["decision"]["allowed"], true);
        assert_eq!(vo_json["decision"]["blocking_cves"], json!([]));
    }
}

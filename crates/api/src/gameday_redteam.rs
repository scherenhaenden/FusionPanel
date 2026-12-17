#![forbid(unsafe_code)]

use super::{
    node_jobs,
    websites::{require_website_permission, website_authorization_context},
    AppState, ErrorDetail, ErrorResponse,
};
use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    routing::{get, post},
    Json, Router,
};
use chrono::Utc;
use fusionpanel_control_store::{NewChaosGameDayV2Spec, NewRedTeamExerciseSpec, StoreError};
use identity::Permission;
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecordGameDayV2Request {
    scenario_name: String,
    scenario_type: String,
    target_regions: Vec<String>,
    rto_seconds: u32,
    rpo_seconds: u32,
    #[serde(default)]
    data_loss_detected: bool,
    #[serde(default = "default_true")]
    auto_recovered: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecordRedTeamRequest {
    exercise_name: String,
    domain: String,
    attack_vector: String,
    #[serde(default)]
    critical_cves_found: u32,
    #[serde(default)]
    high_cves_found: u32,
    #[serde(default)]
    medium_cves_found: u32,
    #[serde(default)]
    low_cves_found: u32,
    #[serde(default)]
    remediated: bool,
    findings_summary: String,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/hardening/gameday-v2", post(record_gameday_v2))
        .route("/v1/hardening/redteam", post(record_redteam))
        .route("/v1/hardening/v4-gate", get(get_v4_gate))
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
        StoreError::Parse(_) => bad_request("Invalid hardening exercise request"),
        _ => node_jobs::internal_error(),
    }
}

async fn record_gameday_v2(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<RecordGameDayV2Request>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let gameday = state
        .control_store
        .lock()
        .await
        .record_chaos_gameday_v2(
            NewChaosGameDayV2Spec {
                tenant_id: tenant,
                scenario_name: body.scenario_name,
                scenario_type: body.scenario_type,
                target_regions: body.target_regions,
                rto_seconds: body.rto_seconds,
                rpo_seconds: body.rpo_seconds,
                data_loss_detected: body.data_loss_detected,
                auto_recovered: body.auto_recovered,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "gameday": gameday }))))
}

async fn record_redteam(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<RecordRedTeamRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let exercise = state
        .control_store
        .lock()
        .await
        .record_redteam_exercise(
            NewRedTeamExerciseSpec {
                tenant_id: tenant,
                exercise_name: body.exercise_name,
                domain: body.domain,
                attack_vector: body.attack_vector,
                critical_cves_found: body.critical_cves_found,
                high_cves_found: body.high_cves_found,
                medium_cves_found: body.medium_cves_found,
                low_cves_found: body.low_cves_found,
                remediated: body.remediated,
                findings_summary: body.findings_summary,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "exercise": exercise }))))
}

async fn get_v4_gate(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let report = state
        .control_store
        .lock()
        .await
        .evaluate_v4_hardening_gate(tenant, &now)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "gate": report })))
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
            format!("hardening-test-{}", Uuid::new_v4()),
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
    async fn hardening_routes_enforce_gameday_v2_redteam_and_v4_gate() {
        let state = test_state();
        let tenant_id = Uuid::new_v4();
        let session_id = create_session(&state, tenant_id, Role::tenant_admin()).await;
        let router = app(state);

        let gd_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/hardening/gameday-v2")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "scenario_name": "active-active-region-loss",
                            "scenario_type": "active_active_failover",
                            "target_regions": ["eu-central-1", "us-east-1"],
                            "rto_seconds": 40,
                            "rpo_seconds": 0,
                            "data_loss_detected": false,
                            "auto_recovered": true
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(gd_res.status(), StatusCode::CREATED);

        let ai_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/hardening/redteam")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "exercise_name": "ai-prompt-exfil-test",
                            "domain": "adversarial_ai",
                            "attack_vector": "indirect_prompt_injection",
                            "critical_cves_found": 0,
                            "high_cves_found": 0,
                            "medium_cves_found": 1,
                            "low_cves_found": 0,
                            "remediated": true,
                            "findings_summary": "Tenant isolation and prompt guardrails verified"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ai_res.status(), StatusCode::CREATED);

        let ebpf_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/hardening/redteam")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "exercise_name": "ebpf-cgroup-escape-test",
                            "domain": "ebpf_kernel",
                            "attack_vector": "bpf_map_oob",
                            "critical_cves_found": 0,
                            "high_cves_found": 0,
                            "medium_cves_found": 0,
                            "low_cves_found": 0,
                            "remediated": true,
                            "findings_summary": "Kernel eBPF verifier and seccomp policies verified"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ebpf_res.status(), StatusCode::CREATED);

        let gate_res = router
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/v1/hardening/v4-gate")
                    .header(header::AUTHORIZATION, format!("Bearer {session_id}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(gate_res.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(gate_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let body: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["gate"]["v4_gate_passed"], true);
        assert_eq!(body["gate"]["zero_cve_hardened"], true);
        assert_eq!(body["gate"]["adversarial_ai_closed"], true);
        assert_eq!(body["gate"]["ebpf_exercise_closed"], true);
    }
}

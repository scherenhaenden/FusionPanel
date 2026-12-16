#![forbid(unsafe_code)]

//! Sprint 40 API: Enterprise GA 1.0.0 Qualification, Multi-Region DR Drill,
//! Security Regression Sweep & 162-Feature Catalog Closure.

use axum::{
    extract::State,
    http::HeaderMap,
    routing::{get, post},
    Json, Router,
};
use chrono::Utc;
use fusionpanel_control_store::{
    evaluate_162_feature_closure, GaSignoffSpec, RunDrDrillSpec, RunSoakBenchmarkSpec, StoreError,
};
use identity::Permission;
use serde_json::{json, Value};

use super::{
    node_jobs,
    websites::{require_website_permission, website_authorization_context},
    AppState, ErrorDetail, ErrorResponse,
};

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/ga/status", get(get_ga_status))
        .route("/v1/ga/soak-benchmark", post(run_soak_benchmark))
        .route("/v1/ga/dr-drill", post(run_dr_drill))
        .route("/v1/ga/security-sweep", post(run_security_sweep))
        .route("/v1/ga/readiness-audit", get(get_readiness_audit))
        .route("/v1/ga/signoff", post(record_ga_signoff))
}

fn map_ga_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::GaGateBlocked(_) => ErrorResponse {
            error: ErrorDetail {
                code: "conflict",
                message: "GA 1.0.0 sign-off blocked: soak benchmark, multi-region DR drill, security sweep, and 162-feature closure must all pass first",
            },
        },
        StoreError::Parse(_) => ErrorResponse {
            error: ErrorDetail {
                code: "bad_request",
                message: "Invalid GA qualification request parameters",
            },
        },
        _ => node_jobs::internal_error(),
    }
}

async fn get_ga_status(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;

    let now = Utc::now().to_rfc3339();
    let status = state
        .control_store
        .lock()
        .await
        .get_ga_status(&now)
        .map_err(map_ga_error)?;

    Ok(Json(json!(status)))
}

fn actor_label(user_id: Option<identity::UserId>) -> String {
    user_id
        .map(|u| u.to_string())
        .unwrap_or_else(|| "api-token".to_string())
}

async fn run_soak_benchmark(
    State(state): State<AppState>,
    headers: HeaderMap,
    payload: Option<Json<RunSoakBenchmarkSpec>>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;

    let spec = payload.map(|Json(v)| v).unwrap_or_default();
    let now = Utc::now().to_rfc3339();
    let actor = actor_label(context.user_id);

    let record = state
        .control_store
        .lock()
        .await
        .run_ga_soak_benchmark(spec, &actor, &now)
        .map_err(map_ga_error)?;

    Ok(Json(json!(record)))
}

async fn run_dr_drill(
    State(state): State<AppState>,
    headers: HeaderMap,
    payload: Option<Json<RunDrDrillSpec>>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;

    let spec = payload.map(|Json(v)| v).unwrap_or_default();
    let now = Utc::now().to_rfc3339();
    let actor = actor_label(context.user_id);

    let record = state
        .control_store
        .lock()
        .await
        .run_multi_region_dr_drill(spec, &actor, &now)
        .map_err(map_ga_error)?;

    Ok(Json(json!(record)))
}

async fn run_security_sweep(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;

    let now = Utc::now().to_rfc3339();
    let actor = actor_label(context.user_id);

    let record = state
        .control_store
        .lock()
        .await
        .run_security_regression_sweep(&actor, &now)
        .map_err(map_ga_error)?;

    Ok(Json(json!(record)))
}

async fn get_readiness_audit(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;

    let now = Utc::now().to_rfc3339();
    let audit = evaluate_162_feature_closure(&now);
    Ok(Json(json!(audit)))
}

async fn record_ga_signoff(
    State(state): State<AppState>,
    headers: HeaderMap,
    payload: Option<Json<GaSignoffSpec>>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;

    let spec = payload.map(|Json(v)| v).unwrap_or_default();
    let now = Utc::now().to_rfc3339();
    let actor = actor_label(context.user_id);

    let record = state
        .control_store
        .lock()
        .await
        .record_ga_signoff(spec, &actor, &now)
        .map_err(map_ga_error)?;

    Ok(Json(json!(record)))
}

#[cfg(test)]
mod tests {
    use crate::app;
    use crate::telemetry::tests::{call, session, test_state};
    use axum::http::StatusCode;
    use identity::Role;
    use serde_json::json;
    use uuid::Uuid;

    #[tokio::test]
    async fn e2e_ga_qualification_dr_drill_and_162_feature_signoff() {
        let state = test_state();
        let tenant = Uuid::new_v4();
        let admin = session(&state, tenant, Role::tenant_admin()).await;
        let viewer = session(&state, tenant, Role::viewer()).await;
        let router = app(state);

        // 1. RBAC: viewer cannot trigger GA qualification benchmarks/drills/signoff
        for (method, path, body) in [
            ("POST", "/v1/ga/soak-benchmark", Some(json!({}))),
            ("POST", "/v1/ga/dr-drill", Some(json!({}))),
            ("POST", "/v1/ga/security-sweep", None),
            ("POST", "/v1/ga/signoff", Some(json!({}))),
        ] {
            let (status, _) = call(&router, method, path, Some(&viewer), body).await;
            assert_eq!(status, StatusCode::FORBIDDEN);
        }

        // 2. Initial status is not ready for signoff
        let (status, initial) = call(&router, "GET", "/v1/ga/status", Some(&admin), None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(initial["ready_for_signoff"], false);
        assert_eq!(initial["target_release_version"], "1.0.0");

        // 3. Premature signoff must fail with 409 Conflict
        let (status, premature) = call(
            &router,
            "POST",
            "/v1/ga/signoff",
            Some(&admin),
            Some(json!({})),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(premature["error"]["code"], "conflict");

        // 4. Run soak benchmark
        let (status, soak) = call(
            &router,
            "POST",
            "/v1/ga/soak-benchmark",
            Some(&admin),
            Some(json!({ "tenant_count": 16, "ops_per_tenant": 40 })),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(soak["ops_total"], 640);
        assert_eq!(soak["slo_passed"], true);

        // Still 409 because DR drill and security sweep haven't passed yet
        let (status, _) = call(
            &router,
            "POST",
            "/v1/ga/signoff",
            Some(&admin),
            Some(json!({})),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT);

        // 5. Run multi-region DR drill
        let (status, dr) = call(
            &router,
            "POST",
            "/v1/ga/dr-drill",
            Some(&admin),
            Some(json!({
                "source_region": "eu-central-1",
                "target_region": "eu-west-1",
                "target_node_count": 3
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(dr["passed"], true);
        assert_eq!(dr["zero_data_loss"], true);
        assert_eq!(dr["post_dr_healthy"], true);
        assert_eq!(dr["restored_nodes"], 3);

        // 6. Run security regression sweep
        let (status, sec) =
            call(&router, "POST", "/v1/ga/security-sweep", Some(&admin), None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(sec["all_passed"], true);
        assert_eq!(sec["passed_count"], 7);
        assert_eq!(sec["total_count"], 7);

        // 7. Verify 162-feature readiness audit
        let (status, audit) =
            call(&router, "GET", "/v1/ga/readiness-audit", Some(&admin), None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(audit["total_features"], 162);
        assert_eq!(audit["closed_features"], 162);
        assert_eq!(audit["closure_pct"], 100.0);
        assert_eq!(audit["all_gates_100_pct"], true);

        // 8. Record 1.0.0 GA signoff (now 200 OK)
        let (status, signoff) = call(
            &router,
            "POST",
            "/v1/ga/signoff",
            Some(&admin),
            Some(json!({ "notes": "Sprint 40 GA 1.0.0 sign-off" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(signoff["release_version"], "1.0.0");
        assert_eq!(signoff["catalog_closed_features"], 162);

        // 9. Final status reflects ready_for_signoff and recorded 1.0.0 signoff
        let (status, final_status) =
            call(&router, "GET", "/v1/ga/status", Some(&admin), None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(final_status["ready_for_signoff"], true);
        assert_eq!(final_status["latest_signoff"]["release_version"], "1.0.0");
    }
}

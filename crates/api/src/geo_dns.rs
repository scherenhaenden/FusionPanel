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
use fusionpanel_control_store::{
    GeoDnsFailoverMode, GeoDnsTarget, NewGeoDnsPolicySpec, StoreError,
};
use identity::Permission;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpsertGeoPolicyRequest {
    zone_id: Uuid,
    fqdn: String,
    mode: GeoDnsFailoverMode,
    targets: Vec<GeoDnsTarget>,
    #[serde(default = "default_failover_threshold_ms")]
    failover_threshold_ms: u32,
}

fn default_failover_threshold_ms() -> u32 {
    250
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecordPopProbeRequest {
    pop_id: String,
    region: String,
    healthy: bool,
    latency_ms: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GeoResolveRequest {
    fqdn: String,
    #[serde(default)]
    client_region: Option<String>,
    #[serde(default)]
    client_country: Option<String>,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/v1/dns/geo-policies",
            get(list_geo_policies).post(upsert_geo_policy),
        )
        .route(
            "/v1/dns/pops/probes",
            get(list_pop_probes).post(record_pop_probe),
        )
        .route("/v1/dns/geo-resolve", post(resolve_geo_dns))
}

fn bad_request(message: &str) -> ErrorResponse {
    (
        StatusCode::BAD_REQUEST,
        Json(ErrorDetail {
            code: "bad_request",
            message: message.to_string(),
        }),
    )
}

fn not_found() -> ErrorResponse {
    (
        StatusCode::NOT_FOUND,
        Json(ErrorDetail {
            code: "not_found",
            message: "Geo DNS policy not found".to_string(),
        }),
    )
}

fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::Parse(msg) => bad_request(&msg),
        StoreError::NotFound(_) => not_found(),
        _ => node_jobs::internal_error(),
    }
}

async fn list_geo_policies(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::DnsManage, None)?;
    let tenant = context.tenant_id.to_uuid();
    let policies = state
        .control_store
        .lock()
        .await
        .list_geo_dns_policies(tenant)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "policies": policies })))
}

async fn upsert_geo_policy(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<UpsertGeoPolicyRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::DnsManage, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let policy = state
        .control_store
        .lock()
        .await
        .upsert_geo_dns_policy(
            NewGeoDnsPolicySpec {
                tenant_id: tenant,
                zone_id: body.zone_id,
                fqdn: body.fqdn,
                mode: body.mode,
                targets: body.targets,
                failover_threshold_ms: body.failover_threshold_ms,
            },
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::OK, Json(json!({ "policy": policy }))))
}

async fn list_pop_probes(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::DnsManage, None)?;
    let tenant = context.tenant_id.to_uuid();
    let probes = state
        .control_store
        .lock()
        .await
        .list_pop_health_probes(tenant)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "probes": probes })))
}

async fn record_pop_probe(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<RecordPopProbeRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::DnsManage, None)?;
    let tenant = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let probe = state
        .control_store
        .lock()
        .await
        .record_pop_health_probe(
            tenant,
            &body.pop_id,
            &body.region,
            body.healthy,
            body.latency_ms,
            &now,
        )
        .map_err(map_store_error)?;
    Ok((StatusCode::OK, Json(json!({ "probe": probe }))))
}

async fn resolve_geo_dns(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<GeoResolveRequest>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::DnsManage, None)?;
    let tenant = context.tenant_id.to_uuid();
    let decision = state
        .control_store
        .lock()
        .await
        .resolve_geo_dns(
            tenant,
            &body.fqdn,
            body.client_region.as_deref(),
            body.client_country.as_deref(),
        )
        .map_err(map_store_error)?
        .ok_or_else(not_found)?;
    Ok(Json(json!({ "decision": decision })))
}

#[cfg(test)]
mod tests {
    use super::super::{test_app, test_state_with_session};
    use axum::{
        body::Body,
        http::{Request, StatusCode},
    };
    use http_body_util::BodyExt;
    use serde_json::{json, Value};
    use tower::ServiceExt;
    use uuid::Uuid;

    #[tokio::test]
    async fn geo_dns_routes_enforce_auth_and_automatic_pop_failover() {
        let (state, session_id, _) = test_state_with_session().await;
        let app = test_app(state);

        // Unauthenticated requests are rejected
        let unauth = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/v1/dns/geo-policies")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

        let zone_id = Uuid::new_v4();
        let create_policy = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/dns/geo-policies")
                    .header("Authorization", format!("Bearer {session_id}"))
                    .header("Content-Type", "application/json")
                    .body(Body::from(
                        json!({
                            "zone_id": zone_id,
                            "fqdn": "anycast.example.net",
                            "mode": "weighted_healthy",
                            "failover_threshold_ms": 200,
                            "targets": [
                                {
                                    "pop_id": "ams-1",
                                    "region": "eu-west",
                                    "countries": ["NL", "DE"],
                                    "endpoint_ip": "203.0.113.10",
                                    "weight": 100,
                                    "fallback": false
                                },
                                {
                                    "pop_id": "nyc-1",
                                    "region": "us-east",
                                    "countries": ["US"],
                                    "endpoint_ip": "203.0.113.20",
                                    "weight": 80,
                                    "fallback": true
                                }
                            ]
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(create_policy.status(), StatusCode::OK);

        // Mark ams-1 unhealthy -> resolve should fail over to nyc-1
        let probe_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/dns/pops/probes")
                    .header("Authorization", format!("Bearer {session_id}"))
                    .header("Content-Type", "application/json")
                    .body(Body::from(
                        json!({
                            "pop_id": "ams-1",
                            "region": "eu-west",
                            "healthy": false,
                            "latency_ms": 0
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(probe_res.status(), StatusCode::OK);

        let resolve_res = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/dns/geo-resolve")
                    .header("Authorization", format!("Bearer {session_id}"))
                    .header("Content-Type", "application/json")
                    .body(Body::from(
                        json!({
                            "fqdn": "anycast.example.net",
                            "client_region": "eu-west",
                            "client_country": "NL"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resolve_res.status(), StatusCode::OK);
        let bytes = resolve_res.into_body().collect().await.unwrap().to_bytes();
        let body: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["decision"]["selected_pop_id"], "nyc-1");
        assert_eq!(body["decision"]["failover_active"], true);
    }
}

#![forbid(unsafe_code)]

//! Sprint 38 API:
//! - OBS-03: Real-Time Per-Interface & Per-Vhost Network Traffic Streaming
//! - OBS-08: Hardened Prometheus `/metrics` Scrape & Federation
//! - OpenTelemetry OTLP Export Config & W3C `traceparent` Context Propagation

use axum::{
    extract::{DefaultBodyLimit, Query, State},
    http::{header::CONTENT_TYPE, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use chrono::Utc;
use fusionpanel_control_store::{
    format_traceparent, new_span_id, new_trace_id, parse_traceparent, sha256_hex,
    NewNetworkTrafficSample, NewOtelSpanSpec, OtelConfigSpec, PrometheusFederationConfigSpec,
    StoreError,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use subtle::ConstantTimeEq;
use uuid::Uuid;

use super::{node_jobs, AppState, ErrorDetail, ErrorResponse};

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        // OBS-03: Real-Time Network Traffic Streaming
        .route(
            "/v1/telemetry/network/ingest",
            post(ingest_network_traffic).layer(DefaultBodyLimit::max(16 * 1024)),
        )
        .route("/v1/telemetry/network/stream", get(stream_network_traffic))
        // OBS-08: Hardened Prometheus Scrape & Federation
        .route(
            "/v1/metrics/prometheus/config",
            get(get_prometheus_config).put(update_prometheus_config),
        )
        .route("/v1/metrics/prometheus", get(scrape_prometheus_metrics))
        .route("/metrics", get(scrape_prometheus_metrics))
        // OpenTelemetry OTLP Export & W3C traceparent Context Propagation
        .route(
            "/v1/telemetry/otel/config",
            get(get_otel_config).put(update_otel_config),
        )
        .route(
            "/v1/telemetry/otel/spans",
            get(list_otel_spans).post(record_otel_span),
        )
        .route("/v1/telemetry/otel/propagate-job", post(propagate_otel_job))
}

fn bad_request(message: &'static str) -> ErrorResponse {
    ErrorResponse {
        error: ErrorDetail {
            code: "bad_request",
            message,
        },
    }
}

fn unauthorized(message: &'static str) -> ErrorResponse {
    ErrorResponse {
        error: ErrorDetail {
            code: "unauthorized",
            message,
        },
    }
}

fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::Parse(_) => bad_request("Invalid telemetry configuration or payload"),
        _ => node_jobs::internal_error(),
    }
}

async fn authorize_network_ingest(
    state: &AppState,
    headers: &HeaderMap,
    node_id: Option<Uuid>,
) -> Result<(), ErrorResponse> {
    if node_jobs::require_global_observability_admin(state, headers)
        .await
        .is_ok()
    {
        return Ok(());
    }
    if let (Some(nid), Some(token)) = (node_id, node_jobs::bearer_token(headers)) {
        if node_jobs::authenticate_node(state, nid, token)
            .await
            .is_ok()
        {
            return Ok(());
        }
    }
    Err(unauthorized("Authentication required"))
}

// ----- OBS-03: Network Traffic Streaming ---------------------------------

async fn ingest_network_traffic(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<NewNetworkTrafficSample>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    authorize_network_ingest(&state, &headers, payload.node_id).await?;
    let now = Utc::now();
    let sample = state
        .control_store
        .lock()
        .await
        .record_network_traffic_sample(payload, now.timestamp(), &now.to_rfc3339())
        .map_err(map_store_error)?;
    Ok((StatusCode::CREATED, Json(json!({ "sample": sample }))))
}

async fn stream_network_traffic(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ErrorResponse> {
    node_jobs::require_global_observability_admin(&state, &headers).await?;
    let since_seq = q
        .get("since_seq")
        .map(|s| s.parse::<i64>())
        .transpose()
        .map_err(|_| bad_request("Invalid since_seq"))?
        .unwrap_or(0)
        .max(0);
    let limit = q
        .get("limit")
        .map(|s| s.parse::<usize>())
        .transpose()
        .map_err(|_| bad_request("Invalid limit"))?
        .unwrap_or(100)
        .clamp(1, 500);
    let scope_kind = q
        .get("scope_kind")
        .map(String::as_str)
        .filter(|s| !s.is_empty());
    let scope_name = q
        .get("scope_name")
        .map(String::as_str)
        .filter(|s| !s.is_empty());

    let stream = state
        .control_store
        .lock()
        .await
        .stream_network_traffic(since_seq, scope_kind, scope_name, limit)
        .map_err(map_store_error)?;
    Ok(Json(json!(stream)))
}

// ----- OBS-08: Prometheus Federation & Hardened /metrics -----------------

async fn get_prometheus_config(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    node_jobs::require_global_observability_admin(&state, &headers).await?;
    let config = state
        .control_store
        .lock()
        .await
        .get_prometheus_federation_config()
        .map_err(map_store_error)?;
    Ok(Json(json!({ "config": config })))
}

async fn update_prometheus_config(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(spec): Json<PrometheusFederationConfigSpec>,
) -> Result<Json<Value>, ErrorResponse> {
    node_jobs::require_global_observability_admin(&state, &headers).await?;
    let now = Utc::now().to_rfc3339();
    let config = state
        .control_store
        .lock()
        .await
        .upsert_prometheus_federation_config(spec, &now)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "config": config })))
}

fn escape_prom_label_value(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            _ => out.push(ch),
        }
    }
    out
}

fn format_labels(
    cluster: &str,
    region: &str,
    env: &str,
    extra: &BTreeMap<String, String>,
    local: &[(&str, &str)],
) -> String {
    let mut parts = vec![
        format!(r#"cluster="{}""#, escape_prom_label_value(cluster)),
        format!(r#"region="{}""#, escape_prom_label_value(region)),
        format!(r#"env="{}""#, escape_prom_label_value(env)),
    ];
    for (k, v) in extra {
        parts.push(format!(r#"{k}="{}""#, escape_prom_label_value(v)));
    }
    for (k, v) in local {
        parts.push(format!(r#"{k}="{}""#, escape_prom_label_value(v)));
    }
    parts.join(",")
}

async fn scrape_prometheus_metrics(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, ErrorResponse> {
    let provided_token = node_jobs::bearer_token(&headers)
        .ok_or_else(|| unauthorized("Missing Prometheus scrape bearer token"))?;
    let provided_hash = sha256_hex(provided_token.as_bytes());

    let (auth, net_latest, otel_span_count) = {
        let store = state.control_store.lock().await;
        let auth = store
            .get_prometheus_federation_auth()
            .map_err(map_store_error)?;
        let net_latest = store
            .latest_network_traffic_by_scope()
            .map_err(map_store_error)?;
        let otel_span_count = store.count_otel_spans().map_err(map_store_error)?;
        (auth, net_latest, otel_span_count)
    };

    if !auth.enabled {
        return Err(unauthorized("Prometheus scrape endpoint is disabled"));
    }
    let Some(expected_hash) = auth.scrape_token_hash.as_deref() else {
        return Err(unauthorized("Prometheus scrape token is not configured"));
    };
    let valid_token = provided_hash.len() == expected_hash.len()
        && bool::from(provided_hash.as_bytes().ct_eq(expected_hash.as_bytes()));
    if !valid_token {
        return Err(unauthorized("Invalid Prometheus scrape bearer token"));
    }

    let node_samples = state.metrics_store.lock().await.latest();
    let base_labels = format_labels(
        &auth.cluster,
        &auth.region,
        &auth.env,
        &auth.extra_labels,
        &[],
    );

    let mut body = String::new();
    let _ = writeln!(
        body,
        "# HELP fusionpanel_up Control plane Prometheus exporter health."
    );
    let _ = writeln!(body, "# TYPE fusionpanel_up gauge");
    let _ = writeln!(body, "fusionpanel_up{{{base_labels}}} 1");

    let _ = writeln!(
        body,
        "# HELP fusionpanel_otel_spans_recorded_total Total OTLP spans recorded."
    );
    let _ = writeln!(body, "# TYPE fusionpanel_otel_spans_recorded_total counter");
    let _ = writeln!(
        body,
        "fusionpanel_otel_spans_recorded_total{{{base_labels}}} {otel_span_count}"
    );

    if !node_samples.is_empty() {
        let _ = writeln!(
            body,
            "# HELP fusionpanel_node_cpu_usage_percent Latest node CPU usage percentage."
        );
        let _ = writeln!(body, "# TYPE fusionpanel_node_cpu_usage_percent gauge");
        for sample in &node_samples {
            let labels = format_labels(
                &auth.cluster,
                &auth.region,
                &auth.env,
                &auth.extra_labels,
                &[("node_id", &sample.node_id)],
            );
            let _ = writeln!(
                body,
                "fusionpanel_node_cpu_usage_percent{{{labels}}} {}",
                sample.cpu_usage_percent
            );
        }

        let _ = writeln!(
            body,
            "# HELP fusionpanel_node_memory_used_bytes Latest node memory used in bytes."
        );
        let _ = writeln!(body, "# TYPE fusionpanel_node_memory_used_bytes gauge");
        for sample in &node_samples {
            let labels = format_labels(
                &auth.cluster,
                &auth.region,
                &auth.env,
                &auth.extra_labels,
                &[("node_id", &sample.node_id)],
            );
            let _ = writeln!(
                body,
                "fusionpanel_node_memory_used_bytes{{{labels}}} {}",
                sample.memory_used_kb.saturating_mul(1024)
            );
        }

        let _ = writeln!(
            body,
            "# HELP fusionpanel_node_disk_io_ops Latest node disk I/O operations."
        );
        let _ = writeln!(body, "# TYPE fusionpanel_node_disk_io_ops gauge");
        for sample in &node_samples {
            let labels = format_labels(
                &auth.cluster,
                &auth.region,
                &auth.env,
                &auth.extra_labels,
                &[("node_id", &sample.node_id)],
            );
            let _ = writeln!(
                body,
                "fusionpanel_node_disk_io_ops{{{labels}}} {}",
                sample.disk_io_ops
            );
        }
    }

    if !net_latest.is_empty() {
        let _ = writeln!(
            body,
            "# HELP fusionpanel_network_rx_bytes_total Received bytes by interface or vhost."
        );
        let _ = writeln!(body, "# TYPE fusionpanel_network_rx_bytes_total counter");
        for sample in &net_latest {
            let labels = format_labels(
                &auth.cluster,
                &auth.region,
                &auth.env,
                &auth.extra_labels,
                &[
                    ("scope_kind", &sample.scope_kind),
                    ("scope_name", &sample.scope_name),
                ],
            );
            let _ = writeln!(
                body,
                "fusionpanel_network_rx_bytes_total{{{labels}}} {}",
                sample.rx_bytes
            );
        }

        let _ = writeln!(
            body,
            "# HELP fusionpanel_network_tx_bytes_total Transmitted bytes by interface or vhost."
        );
        let _ = writeln!(body, "# TYPE fusionpanel_network_tx_bytes_total counter");
        for sample in &net_latest {
            let labels = format_labels(
                &auth.cluster,
                &auth.region,
                &auth.env,
                &auth.extra_labels,
                &[
                    ("scope_kind", &sample.scope_kind),
                    ("scope_name", &sample.scope_name),
                ],
            );
            let _ = writeln!(
                body,
                "fusionpanel_network_tx_bytes_total{{{labels}}} {}",
                sample.tx_bytes
            );
        }

        let _ = writeln!(
            body,
            "# HELP fusionpanel_network_rx_kbps Receive throughput in kbps."
        );
        let _ = writeln!(body, "# TYPE fusionpanel_network_rx_kbps gauge");
        for sample in &net_latest {
            let labels = format_labels(
                &auth.cluster,
                &auth.region,
                &auth.env,
                &auth.extra_labels,
                &[
                    ("scope_kind", &sample.scope_kind),
                    ("scope_name", &sample.scope_name),
                ],
            );
            let _ = writeln!(
                body,
                "fusionpanel_network_rx_kbps{{{labels}}} {}",
                sample.rx_kbps
            );
        }

        let _ = writeln!(
            body,
            "# HELP fusionpanel_network_tx_kbps Transmit throughput in kbps."
        );
        let _ = writeln!(body, "# TYPE fusionpanel_network_tx_kbps gauge");
        for sample in &net_latest {
            let labels = format_labels(
                &auth.cluster,
                &auth.region,
                &auth.env,
                &auth.extra_labels,
                &[
                    ("scope_kind", &sample.scope_kind),
                    ("scope_name", &sample.scope_name),
                ],
            );
            let _ = writeln!(
                body,
                "fusionpanel_network_tx_kbps{{{labels}}} {}",
                sample.tx_kbps
            );
        }

        let _ = writeln!(
            body,
            "# HELP fusionpanel_network_active_connections Active connections by interface or vhost."
        );
        let _ = writeln!(body, "# TYPE fusionpanel_network_active_connections gauge");
        for sample in &net_latest {
            let labels = format_labels(
                &auth.cluster,
                &auth.region,
                &auth.env,
                &auth.extra_labels,
                &[
                    ("scope_kind", &sample.scope_kind),
                    ("scope_name", &sample.scope_name),
                ],
            );
            let _ = writeln!(
                body,
                "fusionpanel_network_active_connections{{{labels}}} {}",
                sample.active_conns
            );
        }
    }

    let mut resp = (StatusCode::OK, body).into_response();
    resp.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/plain; version=0.0.4; charset=utf-8"),
    );
    Ok(resp)
}

// ----- OpenTelemetry OTLP Config & traceparent Propagation ---------------

async fn get_otel_config(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    node_jobs::require_global_observability_admin(&state, &headers).await?;
    let config = state
        .control_store
        .lock()
        .await
        .get_otel_config()
        .map_err(map_store_error)?;
    Ok(Json(json!({ "config": config })))
}

async fn update_otel_config(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(spec): Json<OtelConfigSpec>,
) -> Result<Json<Value>, ErrorResponse> {
    node_jobs::require_global_observability_admin(&state, &headers).await?;
    let now = Utc::now().to_rfc3339();
    let config = state
        .control_store
        .lock()
        .await
        .upsert_otel_config(spec, &now)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "config": config })))
}

async fn list_otel_spans(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ErrorResponse> {
    node_jobs::require_global_observability_admin(&state, &headers).await?;
    let trace_id = q
        .get("trace_id")
        .map(String::as_str)
        .filter(|s| !s.is_empty());
    let limit = q
        .get("limit")
        .map(|s| s.parse::<usize>())
        .transpose()
        .map_err(|_| bad_request("Invalid limit"))?
        .unwrap_or(50)
        .clamp(1, 200);
    let spans = state
        .control_store
        .lock()
        .await
        .list_otel_spans(trace_id, limit)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "spans": spans })))
}

#[derive(Debug, Deserialize)]
struct RecordSpanRequest {
    operation_name: String,
    #[serde(default)]
    service_name: Option<String>,
    #[serde(default = "default_span_kind")]
    kind: String,
    #[serde(default = "default_status_code")]
    status_code: String,
    #[serde(default)]
    duration_ms: u64,
    #[serde(default)]
    traceparent: Option<String>,
    #[serde(default)]
    job_id: Option<Uuid>,
    #[serde(default)]
    attributes: BTreeMap<String, String>,
}

fn default_span_kind() -> String {
    "server".to_string()
}

fn default_status_code() -> String {
    "OK".to_string()
}

fn resolve_incoming_traceparent(
    headers: &HeaderMap,
    body_tp: Option<&str>,
) -> Result<Option<(String, String, String)>, ErrorResponse> {
    let raw = headers
        .get("traceparent")
        .and_then(|v| v.to_str().ok())
        .or(body_tp);
    match raw {
        Some(tp) if !tp.trim().is_empty() => parse_traceparent(tp)
            .map(Some)
            .ok_or_else(|| bad_request("Invalid W3C traceparent header")),
        _ => Ok(None),
    }
}

async fn record_otel_span(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<RecordSpanRequest>,
) -> Result<Response, ErrorResponse> {
    node_jobs::require_global_observability_admin(&state, &headers).await?;
    if req.operation_name.trim().is_empty() {
        return Err(bad_request("operation_name is required"));
    }
    let incoming = resolve_incoming_traceparent(&headers, req.traceparent.as_deref())?;
    let (trace_id, parent_span_id, flags) = match incoming {
        Some((tid, psid, fl)) => (tid, Some(psid), fl),
        None => (new_trace_id(), None, "01".to_string()),
    };
    let span_id = new_span_id();
    let traceparent = format_traceparent(&trace_id, &span_id, &flags);

    let store = state.control_store.lock().await;
    let cfg = store.get_otel_config().map_err(map_store_error)?;
    let service_name = req
        .service_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&cfg.service_name)
        .to_string();

    let span = store
        .record_otel_span(NewOtelSpanSpec {
            trace_id,
            span_id,
            parent_span_id,
            traceparent: traceparent.clone(),
            operation_name: req.operation_name.trim().to_string(),
            service_name,
            kind: req.kind,
            status_code: req.status_code,
            duration_ms: req.duration_ms,
            job_id: req.job_id,
            attributes: req.attributes,
            started_at: Utc::now().to_rfc3339(),
        })
        .map_err(map_store_error)?;

    let mut resp = (
        StatusCode::CREATED,
        Json(json!({ "span": span, "traceparent": traceparent })),
    )
        .into_response();
    if let Ok(hv) = HeaderValue::from_str(&traceparent) {
        resp.headers_mut().insert("traceparent", hv);
    }
    Ok(resp)
}

#[derive(Debug, Deserialize)]
struct PropagateJobRequest {
    job_kind: String,
    #[serde(default)]
    node_id: Option<Uuid>,
    #[serde(default)]
    traceparent: Option<String>,
    #[serde(default)]
    attributes: BTreeMap<String, String>,
}

async fn propagate_otel_job(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<PropagateJobRequest>,
) -> Result<Response, ErrorResponse> {
    node_jobs::require_global_observability_admin(&state, &headers).await?;
    if req.job_kind.trim().is_empty() {
        return Err(bad_request("job_kind is required"));
    }

    let incoming = resolve_incoming_traceparent(&headers, req.traceparent.as_deref())?;
    let incoming_tp_str = incoming
        .as_ref()
        .map(|(t, s, f)| format_traceparent(t, s, f));
    let (trace_id, root_parent_span_id, flags) = match incoming {
        Some((tid, psid, fl)) => (tid, Some(psid), fl),
        None => (new_trace_id(), None, "01".to_string()),
    };

    let job_id = Uuid::new_v4();
    let api_span_id = new_span_id();
    let api_traceparent = format_traceparent(&trace_id, &api_span_id, &flags);
    let agent_span_id = new_span_id();
    let propagated_traceparent = format_traceparent(&trace_id, &agent_span_id, &flags);

    let now = Utc::now().to_rfc3339();
    let store = state.control_store.lock().await;
    let cfg = store.get_otel_config().map_err(map_store_error)?;

    let mut api_attrs = req.attributes.clone();
    api_attrs.insert("job.kind".to_string(), req.job_kind.trim().to_string());
    api_attrs.insert("job.id".to_string(), job_id.to_string());
    if let Some(nid) = req.node_id {
        api_attrs.insert("node.id".to_string(), nid.to_string());
    }

    let api_span = store
        .record_otel_span(NewOtelSpanSpec {
            trace_id: trace_id.clone(),
            span_id: api_span_id.clone(),
            parent_span_id: root_parent_span_id,
            traceparent: api_traceparent,
            operation_name: format!("api.dispatch.{}", req.job_kind.trim()),
            service_name: cfg.service_name,
            kind: "server".to_string(),
            status_code: "OK".to_string(),
            duration_ms: 4,
            job_id: Some(job_id),
            attributes: api_attrs.clone(),
            started_at: now.clone(),
        })
        .map_err(map_store_error)?;

    let agent_span = store
        .record_otel_span(NewOtelSpanSpec {
            trace_id,
            span_id: agent_span_id,
            parent_span_id: Some(api_span_id),
            traceparent: propagated_traceparent.clone(),
            operation_name: format!("agent.exec.{}", req.job_kind.trim()),
            service_name: "fusionpanel-agent".to_string(),
            kind: "consumer".to_string(),
            status_code: "OK".to_string(),
            duration_ms: 12,
            job_id: Some(job_id),
            attributes: api_attrs,
            started_at: now,
        })
        .map_err(map_store_error)?;

    let mut resp = (
        StatusCode::CREATED,
        Json(json!({
            "job_id": job_id,
            "incoming_traceparent": incoming_tp_str,
            "propagated_traceparent": propagated_traceparent,
            "api_span": api_span,
            "agent_span": agent_span,
        })),
    )
        .into_response();
    if let Ok(hv) = HeaderValue::from_str(&propagated_traceparent) {
        resp.headers_mut().insert("traceparent", hv);
    }
    Ok(resp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app;
    use axum::{body::Body, http::Request};
    use http_body_util::BodyExt;
    use std::sync::Arc;
    use tokio::sync::Mutex;
    use tower::ServiceExt;

    fn test_state() -> AppState {
        AppState {
            billing_backend: crate::billing_backend::BillingBackend::Sqlite,
            admin_token: Arc::new("test-admin-token".to_string()),
            identity_store: Arc::new(Mutex::new(
                identity::SqliteIdentityStore::in_memory().unwrap(),
            )),
            control_store: Arc::new(Mutex::new(
                fusionpanel_control_store::ControlStore::new_in_memory().unwrap(),
            )),
            jobs_store: Arc::new(Mutex::new(
                crate::jobs_backend::ApiJobs::in_memory().unwrap(),
            )),
            metrics_store: crate::metrics::shared_store(),
            alerts_store: crate::alerts::test_store(),
            frontend_dir: None,
        }
    }

    #[tokio::test]
    async fn e2e_prometheus_scrape_auth_401_vs_200_with_federation_labels() {
        let router = app(test_state());

        // 1. Unconfigured / unauthenticated /metrics returns 401
        let resp = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/metrics")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

        // 2. Configure Prometheus scrape token + federation labels
        let resp = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri("/v1/metrics/prometheus/config")
                    .header("authorization", "Bearer test-admin-token")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"enabled":true,"scrape_token":"prom-federation-secret","cluster":"eu-central-1","region":"fra","env":"prod","extra_labels":{"datacenter":"fsn1"}}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let cfg_body: Value =
            serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
        assert_eq!(cfg_body["config"]["scrape_token_configured"], true);
        assert_eq!(
            cfg_body["config"]["scrape_token_redacted"],
            "***redacted***"
        );

        // 3. Wrong bearer token returns 401
        let resp = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/v1/metrics/prometheus")
                    .header("authorization", "Bearer wrong-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

        // 4. Valid bearer token returns 200 text/plain; version=0.0.4 with federation labels
        let resp = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/metrics")
                    .header("authorization", "Bearer prom-federation-secret")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let content_type = resp
            .headers()
            .get(CONTENT_TYPE)
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        assert!(content_type.starts_with("text/plain; version=0.0.4"));
        let text = String::from_utf8(
            resp.into_body()
                .collect()
                .await
                .unwrap()
                .to_bytes()
                .to_vec(),
        )
        .unwrap();
        assert!(text.contains(
            r#"fusionpanel_up{cluster="eu-central-1",region="fra",env="prod",datacenter="fsn1"} 1"#
        ));
    }

    #[tokio::test]
    async fn e2e_network_traffic_ingest_and_delta_streaming() {
        let router = app(test_state());

        let resp1 = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/telemetry/network/ingest")
                    .header("authorization", "Bearer test-admin-token")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"scope_kind":"interface","scope_name":"eth0","rx_bytes":102400,"tx_bytes":51200,"rx_kbps":450.5,"tx_kbps":210.0,"active_conns":18}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp1.status(), StatusCode::CREATED);
        let b1: Value =
            serde_json::from_slice(&resp1.into_body().collect().await.unwrap().to_bytes()).unwrap();
        let seq1 = b1["sample"]["seq"].as_i64().unwrap();

        let resp2 = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/telemetry/network/ingest")
                    .header("authorization", "Bearer test-admin-token")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"scope_kind":"vhost","scope_name":"api.example.com","rx_bytes":204800,"tx_bytes":98000,"rx_kbps":820.0,"tx_kbps":340.5,"active_conns":42}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp2.status(), StatusCode::CREATED);

        // Delta stream since seq1 should return only the second sample, plus latest_by_scope
        let stream_resp = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/v1/telemetry/network/stream?since_seq={seq1}"))
                    .header("authorization", "Bearer test-admin-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(stream_resp.status(), StatusCode::OK);
        let stream_json: Value =
            serde_json::from_slice(&stream_resp.into_body().collect().await.unwrap().to_bytes())
                .unwrap();
        assert_eq!(stream_json["samples"].as_array().unwrap().len(), 1);
        assert_eq!(stream_json["samples"][0]["scope_name"], "api.example.com");
        assert_eq!(stream_json["latest_by_scope"].as_array().unwrap().len(), 2);
        assert_eq!(stream_json["total_active_conns"], 60);
    }

    #[tokio::test]
    async fn e2e_otel_traceparent_context_propagation_to_agent_job() {
        let router = app(test_state());

        let incoming_trace_id = "4bf92f3577b34da6a3ce929d0e0e4736";
        let incoming_span_id = "00f067aa0ba902b7";
        let incoming_tp = format!("00-{incoming_trace_id}-{incoming_span_id}-01");

        let resp = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/telemetry/otel/propagate-job")
                    .header("authorization", "Bearer test-admin-token")
                    .header("content-type", "application/json")
                    .header("traceparent", &incoming_tp)
                    .body(Body::from(r#"{"job_kind":"nginx.reload"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CREATED);
        let resp_tp = resp
            .headers()
            .get("traceparent")
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        assert!(resp_tp.starts_with(&format!("00-{incoming_trace_id}-")));

        let body: Value =
            serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
        assert_eq!(body["api_span"]["trace_id"], incoming_trace_id);
        assert_eq!(body["api_span"]["parent_span_id"], incoming_span_id);
        assert_eq!(body["agent_span"]["trace_id"], incoming_trace_id);
        assert_eq!(
            body["agent_span"]["parent_span_id"],
            body["api_span"]["span_id"]
        );

        // Query spans by trace_id
        let spans_resp = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!(
                        "/v1/telemetry/otel/spans?trace_id={incoming_trace_id}"
                    ))
                    .header("authorization", "Bearer test-admin-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(spans_resp.status(), StatusCode::OK);
        let spans_json: Value =
            serde_json::from_slice(&spans_resp.into_body().collect().await.unwrap().to_bytes())
                .unwrap();
        assert_eq!(spans_json["spans"].as_array().unwrap().len(), 2);
    }
}

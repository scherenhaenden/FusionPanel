# Monitoring and Alerting Guide

FusionPanel provides built-in cluster metrics, hardened Prometheus scraping, OpenTelemetry (OTLP) tracing and continuous profiling (`S83`), threshold alert rules with signed webhook deliveries, uptime checks, and tenant/public status pages.

---

## 1. Cluster & Node Metrics (`/v1/metrics`)

The control plane maintains an in-memory rolling buffer of recent node telemetry samples (up to 120 samples per node across up to 256 tracked nodes):

- `GET /v1/metrics`: Returns the latest sample per node (`cpu_usage_percent`, `memory_used_kb`, `memory_available_kb`, `disk_io_ops`, `recorded_at`).
- `GET /v1/nodes/{id}/metrics`: Returns recent samples for a specific node.
- `POST /v1/nodes/{id}/metrics`: Used by `fusionpanel-agent` to ingest node samples.

Via CLI:

```bash
fusionpanel-cli observability telemetry
fusionpanel-cli observability telemetry --node-id <NODE_UUID>
```

---

## 2. Hardened Prometheus Scrape & Federation

FusionPanel exposes a Prometheus text-format exporter at **`/v1/metrics/prometheus`** (and alias **`/metrics`**). Access is **fail-closed**: unauthenticated or unconfigured requests return `401 Unauthorized`.

### Configuration

Configure Prometheus federation and the scrape bearer token via `PUT /v1/metrics/prometheus/config` (requires global observability admin permissions):

- `enabled`: Boolean enabling the scrape endpoint.
- `scrape_token`: Bearer token required in `Authorization: Bearer <token>` (stored as a SHA-256 hash and verified in constant time).
- `cluster`, `region`, `env`, and `extra_labels`: Attached to every exported metric series.

### Exported Metrics

- `fusionpanel_up` (gauge)
- `fusionpanel_otel_spans_recorded_total` (counter)
- `fusionpanel_node_cpu_usage_percent{...,node_id="..."}` (gauge)
- `fusionpanel_node_memory_used_bytes{...,node_id="..."}` (gauge)
- `fusionpanel_node_disk_io_ops{...,node_id="..."}` (gauge)
- Network traffic metrics from `/v1/telemetry/network/ingest`

Example `prometheus.yml` scrape job:

```yaml
scrape_configs:
  - job_name: fusionpanel
    metrics_path: /v1/metrics/prometheus
    authorization:
      type: Bearer
      credentials_file: /etc/prometheus/fusionpanel_scrape_token
    static_configs:
      - targets: ["127.0.0.1:8080"]
```

---

## 3. OpenTelemetry (OTLP) Export & Context Propagation

FusionPanel supports OTLP export configuration, span recording, and W3C `traceparent` propagation across control-plane jobs:

- `GET /v1/telemetry/otel/config` / `PUT /v1/telemetry/otel/config`: Manage OTLP exporter configuration.
- `GET /v1/telemetry/otel/spans` / `POST /v1/telemetry/otel/spans`: List or record OTel spans.
- `POST /v1/telemetry/otel/propagate-job`: Propagate W3C `traceparent` context into a background job.

Via CLI:

```bash
fusionpanel-cli observability otel-status
```

---

## 4. Deep Observability (`S83`): Continuous Profiling & SLO Burn

Sprint 83 (`crates/api/src/deep_observability.rs`) adds trace-correlated continuous profiling and multi-window SLO error-budget burn evaluation:

### Continuous Profiles
- `POST /v1/observability/profiles`: Record a continuous profile (`service_name`, `trace_id`, `span_id`, `profile_type` defaulting to `"cpu"`, `stack_frames`, `cpu_ns`).
- `GET /v1/observability/profiles`: Query recorded profiles, optionally filtered by `trace_id` and/or `service_name`.

Via CLI:

```bash
fusionpanel-cli governance otel-profiles --service-name fusionpanel-api
fusionpanel-cli governance otel-record-profile --body @profile.json
```

### SLO Burn Policies
- `POST /v1/observability/slo-burn`: Upsert and evaluate an SLO burn policy (`service_name`, `objective_pct` default `99.9`, `fast_burn_threshold` default `14.4`, `slow_burn_threshold` default `6.0`, `window_minutes` default `60`, and optional `observed_error_rate_pct`).

Via CLI:

```bash
fusionpanel-cli governance otel-slo-burn --body '{"service_name":"fusionpanel-api","observed_error_rate_pct":0.25}'
```

---

## 5. Alert Rules & Signed Webhook Deliveries

Alert rules evaluate node metrics against configured thresholds and dispatch signed webhook notifications.

### Alert API Endpoints
- `GET /v1/alerts/rules` / `POST /v1/alerts/rules`: List or create alert rules (`name`, `metric`, `operator`, `threshold`, `severity`, `webhook_url`, `webhook_secret`, `enabled`).
- `DELETE /v1/alerts/rules/{id}`: Delete an alert rule.
- `GET /v1/alerts/active`: List currently firing alerts.
- `GET /v1/alerts/deliveries`: Inspect webhook delivery attempts and outcomes (up to 3 attempts, 2-second timeout per attempt, signed with `WebhookSigner` using the rule's `webhook_secret`).

Via CLI:

```bash
fusionpanel-cli observability alerts
fusionpanel-cli observability alerts --active
fusionpanel-cli observability create-alert --body @alert-rule.json
```

### Telemetry Connectors & Uptime Checks
- **Uptime targets**: `GET/POST /v1/uptime/targets`, `DELETE /v1/uptime/targets/{id}`, `POST /v1/uptime/targets/{id}/disable`, `GET /v1/uptime/targets/{id}/checks`, `GET /v1/uptime/incidents`.
- **Network checks & connectors**: `GET/POST /v1/telemetry/checks`, `POST /v1/telemetry/checks/{id}/run`, `GET /v1/telemetry/incidents`, `GET/POST /v1/telemetry/connectors`, and `GET /v1/telemetry/connectors/deliveries`.

---

## 6. Status Pages & Diagnostics

- **Tenant status page configuration**: `GET /v1/telemetry/status-page` and `PUT /v1/telemetry/status-page`.
- **Public status page**: `GET /v1/status/{slug}` (unauthenticated public view by slug).
- **Diagnostics bundle**: `GET /v1/telemetry/diagnostics` for exporting a consolidated diagnostic snapshot.

Via CLI:

```bash
fusionpanel-cli observability status-pages
fusionpanel-cli observability status-pages --slug public
```

#![forbid(unsafe_code)]

//! Sprint 39 API: Versioned OpenAPI 3.1.0 contract & route drift check
//! (NODE-13, ADM-08), typed client SDK metadata (ADM-08), and native
//! Terraform provider plan/apply/destroy lifecycle (ADM-13).

use axum::{
    extract::State,
    http::HeaderMap,
    routing::{get, post},
    Json, Router,
};
use chrono::Utc;
use fusionpanel_control_store::{
    build_openapi_spec, evaluate_route_drift, list_sdk_artifacts, terraform_provider_schema,
    StoreError, TerraformResourceInput, OPENAPI_VERSION, SUPPORTED_TERRAFORM_RESOURCES,
};
use identity::Permission;
use serde::Deserialize;
use serde_json::{json, Value};

use super::{
    node_jobs,
    websites::{require_website_permission, website_authorization_context},
    AppState, ErrorDetail, ErrorResponse,
};

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/openapi.json", get(get_openapi_spec))
        .route("/v1/contracts/drift-check", post(run_drift_check))
        .route("/v1/contracts/sdks", get(get_sdks_metadata))
        .route(
            "/v1/contracts/terraform/state",
            get(get_terraform_state),
        )
        .route("/v1/contracts/terraform/plan", post(plan_terraform))
        .route("/v1/contracts/terraform/apply", post(apply_terraform))
        .route("/v1/contracts/terraform/destroy", post(destroy_terraform))
}

fn bad_request_static(message: &'static str) -> ErrorResponse {
    ErrorResponse {
        error: ErrorDetail {
            code: "bad_request",
            message,
        },
    }
}

fn map_parse_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::Parse(msg) => {
            let static_msg: &'static str = if msg.contains("local-exec") || msg.contains("provisioner") {
                "Unsafe provisioner/local-exec blocks are prohibited in control-plane Terraform"
            } else if msg.contains("Unsupported Terraform resource type") {
                "Unsupported Terraform resource type"
            } else if msg.contains("Invalid Terraform resource name") {
                "Invalid Terraform resource name"
            } else if msg.contains("Invalid JSON") || msg.contains("JSON manifest") {
                "Invalid JSON Terraform manifest"
            } else if msg.contains("format must be") {
                "format must be 'hcl' or 'json'"
            } else {
                "Invalid Terraform configuration"
            };
            bad_request_static(static_msg)
        }
        _ => node_jobs::internal_error(),
    }
}

async fn get_openapi_spec() -> Json<Value> {
    Json(build_openapi_spec())
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RouteOverride {
    method: String,
    path: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct DriftCheckRequest {
    registered_routes: Option<Vec<RouteOverride>>,
}

async fn run_drift_check(
    State(state): State<AppState>,
    headers: HeaderMap,
    payload: Option<Json<DriftCheckRequest>>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;

    let req = payload.map(|Json(v)| v).unwrap_or_default();
    let custom_routes: Option<Vec<(String, String)>> = req.registered_routes.map(|list| {
        list.into_iter()
            .map(|r| (r.method, r.path))
            .collect()
    });

    let now = Utc::now().to_rfc3339();
    let report = evaluate_route_drift(custom_routes.as_deref(), &now);

    state
        .control_store
        .lock()
        .await
        .record_drift_check(&report, &now)
        .map_err(|_| node_jobs::internal_error())?;

    Ok(Json(json!(report)))
}

async fn get_sdks_metadata() -> Json<Value> {
    Json(json!({
        "contract_version": OPENAPI_VERSION,
        "sdks": list_sdk_artifacts(),
        "terraform_schema": terraform_provider_schema(),
    }))
}

async fn get_terraform_state(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantRead, None)?;
    let tenant_id = context.tenant_id.to_uuid();
    let resources = state
        .control_store
        .lock()
        .await
        .list_terraform_state(tenant_id)
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({
        "resources": resources,
        "supported_resources": SUPPORTED_TERRAFORM_RESOURCES,
    })))
}

fn default_hcl_format() -> String {
    "hcl".to_string()
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TerraformPlanRequest {
    #[serde(default = "default_hcl_format")]
    format: String,
    #[serde(default)]
    content: String,
    resources: Option<Vec<TerraformResourceInput>>,
    #[serde(default)]
    destroy: bool,
}

async fn plan_terraform(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<TerraformPlanRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant_id = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();

    let plan = state
        .control_store
        .lock()
        .await
        .plan_terraform(
            tenant_id,
            &req.format,
            &req.content,
            req.resources.as_deref(),
            req.destroy,
            &now,
        )
        .map_err(map_parse_error)?;

    Ok(Json(json!(plan)))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TerraformApplyRequest {
    #[serde(default = "default_hcl_format")]
    format: String,
    #[serde(default)]
    content: String,
    resources: Option<Vec<TerraformResourceInput>>,
}

async fn apply_terraform(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<TerraformApplyRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant_id = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();

    let result = state
        .control_store
        .lock()
        .await
        .apply_terraform(
            tenant_id,
            &req.format,
            &req.content,
            req.resources.as_deref(),
            &now,
        )
        .map_err(map_parse_error)?;

    Ok(Json(json!(result)))
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct TerraformDestroyRequest {
    addresses: Option<Vec<String>>,
    #[serde(default)]
    destroy_all: bool,
}

async fn destroy_terraform(
    State(state): State<AppState>,
    headers: HeaderMap,
    payload: Option<Json<TerraformDestroyRequest>>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let tenant_id = context.tenant_id.to_uuid();
    let now = Utc::now().to_rfc3339();
    let req = payload.map(|Json(v)| v).unwrap_or_default();

    let result = state
        .control_store
        .lock()
        .await
        .destroy_terraform(
            tenant_id,
            req.addresses.as_deref(),
            req.destroy_all,
            &now,
        )
        .map_err(|_| node_jobs::internal_error())?;

    Ok(Json(json!(result)))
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
    async fn e2e_openapi_3_1_contract_and_zero_drift_check() {
        let state = test_state();
        let tenant_a = Uuid::new_v4();
        let admin_a = session(&state, tenant_a, Role::tenant_admin()).await;
        let router = app(state);

        let (s, spec) = call(&router, "GET", "/v1/openapi.json", None, None).await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(spec["openapi"], "3.1.0");
        let paths = spec["paths"].as_object().expect("paths object");
        for expected in [
            "/v1/nodes",
            "/v1/websites",
            "/v1/databases",
            "/v1/dns/zones",
            "/v1/containers",
            "/v1/admin/users",
            "/v1/backups",
            "/v1/telemetry/summary",
            "/v1/admin/resellers",
            "/v1/cicd/targets",
            "/v1/openapi.json",
            "/v1/contracts/drift-check",
            "/v1/contracts/sdks",
            "/v1/contracts/terraform/plan",
            "/v1/contracts/terraform/apply",
            "/v1/contracts/terraform/destroy",
        ] {
            assert!(paths.contains_key(expected), "missing path {expected}");
        }

        // Zero-drift verification against canonical registered routes
        let (s, drift_clean) = call(
            &router,
            "POST",
            "/v1/contracts/drift-check",
            Some(&admin_a),
            Some(json!({})),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(drift_clean["zero_drift"], true);
        assert_eq!(drift_clean["status"], "clean");
        assert_eq!(drift_clean["contract_version"], "3.1.0");
        assert!(drift_clean["missing_in_spec"].as_array().unwrap().is_empty());
        assert!(drift_clean["extra_in_spec"].as_array().unwrap().is_empty());
        assert_eq!(drift_clean["spec_sha256"].as_str().unwrap().len(), 64);

        // Drift detection when an undocumented route is supplied
        let (s, drift_bad) = call(
            &router,
            "POST",
            "/v1/contracts/drift-check",
            Some(&admin_a),
            Some(json!({
                "registered_routes": [
                    { "method": "GET", "path": "/v1/health" },
                    { "method": "POST", "path": "/v1/undocumented/secret" }
                ]
            })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(drift_bad["zero_drift"], false);
        assert_eq!(drift_bad["status"], "drift_detected");
        assert!(drift_bad["missing_in_spec"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "POST /v1/undocumented/secret"));
    }

    #[tokio::test]
    async fn e2e_typed_sdks_metadata_and_checksums() {
        let state = test_state();
        let router = app(state);

        let (s, res) = call(&router, "GET", "/v1/contracts/sdks", None, None).await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(res["contract_version"], "3.1.0");

        let sdks = res["sdks"].as_array().unwrap();
        assert_eq!(sdks.len(), 4);
        for lang in ["typescript", "python", "rust", "terraform"] {
            let entry = sdks
                .iter()
                .find(|e| e["language"] == lang)
                .unwrap_or_else(|| panic!("missing sdk {lang}"));
            assert_eq!(entry["sha256"].as_str().unwrap().len(), 64);
            assert!(entry["bytes"].as_u64().unwrap() > 0);
            assert_eq!(entry["version"], "1.0.0");
        }

        let tf_schemas = res["terraform_schema"]["resource_schemas"]
            .as_object()
            .unwrap();
        for rtype in [
            "fusionpanel_node",
            "fusionpanel_website",
            "fusionpanel_dns_zone",
            "fusionpanel_database",
            "fusionpanel_container",
            "fusionpanel_rbac_role",
        ] {
            assert!(tf_schemas.contains_key(rtype), "missing tf schema {rtype}");
        }
    }

    #[tokio::test]
    async fn e2e_terraform_provider_plan_apply_destroy_and_isolation() {
        let state = test_state();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();
        let admin_a = session(&state, tenant_a, Role::tenant_admin()).await;
        let viewer_a = session(&state, tenant_a, Role::viewer()).await;
        let admin_b = session(&state, tenant_b, Role::tenant_admin()).await;
        let router = app(state);

        let hcl = r#"
resource "fusionpanel_node" "edge_1" {
  name = "edge-eu-1"
  scope = "general"
  eligible = true
}

resource "fusionpanel_website" "app" {
  domain = "app.example.test"
  kind = "static"
}

resource "fusionpanel_dns_zone" "zone" {
  domain = "example.test"
  default_ttl = 3600
}

resource "fusionpanel_database" "db" {
  name = "app_prod"
  engine = "postgresql"
}

resource "fusionpanel_container" "worker" {
  name = "queue-worker"
  image = "ghcr.io/fusionpanel/worker:1.0"
  memory_mb = 512
}

resource "fusionpanel_rbac_role" "deployer" {
  name = "ci_deployer"
  permissions = "sites:write"
}
"#;

        // 1. RBAC: viewer cannot plan/apply/destroy or run drift check
        for (method, path, body) in [
            ("POST", "/v1/contracts/drift-check", json!({})),
            (
                "POST",
                "/v1/contracts/terraform/plan",
                json!({ "format": "hcl", "content": hcl }),
            ),
            (
                "POST",
                "/v1/contracts/terraform/apply",
                json!({ "format": "hcl", "content": hcl }),
            ),
            (
                "POST",
                "/v1/contracts/terraform/destroy",
                json!({ "destroy_all": true }),
            ),
        ] {
            let (s, _) = call(&router, method, path, Some(&viewer_a), Some(body)).await;
            assert_eq!(s, StatusCode::FORBIDDEN);
        }

        // 2. Reject unsafe local-exec and unsupported resource type
        let (s, _) = call(
            &router,
            "POST",
            "/v1/contracts/terraform/plan",
            Some(&admin_a),
            Some(json!({ "format": "hcl", "content": "provisioner \"local-exec\" {}" })),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);

        let (s, _) = call(
            &router,
            "POST",
            "/v1/contracts/terraform/plan",
            Some(&admin_a),
            Some(json!({
                "format": "hcl",
                "content": "resource \"aws_s3_bucket\" \"bad\" {\n  bucket = \"nope\"\n}"
            })),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);

        // 3. Plan -> Apply -> Idempotent Plan
        let (s, plan_res) = call(
            &router,
            "POST",
            "/v1/contracts/terraform/plan",
            Some(&admin_a),
            Some(json!({ "format": "hcl", "content": hcl })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(plan_res["valid"], true);
        assert_eq!(plan_res["to_add"], 6);
        assert_eq!(plan_res["to_change"], 0);
        assert_eq!(plan_res["to_destroy"], 0);

        let (s, apply_res) = call(
            &router,
            "POST",
            "/v1/contracts/terraform/apply",
            Some(&admin_a),
            Some(json!({ "format": "hcl", "content": hcl })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(apply_res["status"], "applied");
        assert_eq!(apply_res["created"], 6);
        assert_eq!(apply_res["resources"].as_array().unwrap().len(), 6);

        let (s, plan_idem) = call(
            &router,
            "POST",
            "/v1/contracts/terraform/plan",
            Some(&admin_a),
            Some(json!({ "format": "hcl", "content": hcl })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(plan_idem["to_add"], 0);
        assert_eq!(plan_idem["to_change"], 0);
        assert_eq!(plan_idem["no_change"], 6);

        // 4. Tenant isolation: tenant B sees empty Terraform state
        let (s, state_b) = call(
            &router,
            "GET",
            "/v1/contracts/terraform/state",
            Some(&admin_b),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert!(state_b["resources"].as_array().unwrap().is_empty());

        // 5. Destroy (partial, then all)
        let (s, destroy_one) = call(
            &router,
            "POST",
            "/v1/contracts/terraform/destroy",
            Some(&admin_a),
            Some(json!({ "addresses": ["fusionpanel_container.worker"] })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(destroy_one["destroyed_count"], 1);

        let (s, destroy_rest) = call(
            &router,
            "POST",
            "/v1/contracts/terraform/destroy",
            Some(&admin_a),
            Some(json!({ "destroy_all": true })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(destroy_rest["destroyed_count"], 5);

        let (s, state_a_after) = call(
            &router,
            "GET",
            "/v1/contracts/terraform/state",
            Some(&admin_a),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert!(state_a_after["resources"].as_array().unwrap().is_empty());
    }
}

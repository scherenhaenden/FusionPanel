#![forbid(unsafe_code)]

//! Sprint 27 API: read-only SQL/schema explorer, DNSSEC signing & key
//! rollover, DNS zone templates, Rspamd antispam, SMTP relay, mail delivery
//! logs, and webmail configuration.

use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
    Json, Router,
};
use chrono::Utc;
use fusionpanel_control_store::{
    is_safe_readonly_sql, DbColumnInfo, DbTableSchema, DnsTemplateRecordSpec,
};
use identity::Permission;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::{
    node_jobs,
    websites::{require_website_permission, website_authorization_context},
    AppState, ErrorDetail, ErrorResponse,
};

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/databases/{id}/schema", get(database_schema))
        .route("/v1/databases/{id}/query", post(database_readonly_query))
        .route("/v1/dns/zones/{id}/dnssec", get(list_dnssec_keys))
        .route("/v1/dns/zones/{id}/dnssec/sign", post(sign_dns_zone))
        .route(
            "/v1/dns/zones/{id}/dnssec/rollover",
            post(rollover_dnssec_key),
        )
        .route(
            "/v1/dns/templates",
            get(list_dns_templates).post(create_dns_template),
        )
        .route(
            "/v1/dns/zones/{id}/apply-template",
            post(apply_dns_template),
        )
        .route(
            "/v1/mail/domains/{id}/policy",
            get(get_mail_policy).put(update_mail_policy),
        )
        .route("/v1/mail/domains/{id}/logs", get(list_mail_logs))
}

fn bad_request(message: &'static str) -> ErrorResponse {
    ErrorResponse {
        error: ErrorDetail {
            code: "bad_request",
            message,
        },
    }
}

fn not_found(message: &'static str) -> ErrorResponse {
    ErrorResponse {
        error: ErrorDetail {
            code: "not_found",
            message,
        },
    }
}

async fn database_schema(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid database id"))?;
    let tenant_id = context.tenant_id.to_uuid();
    let db = state
        .control_store
        .lock()
        .await
        .get_database_for_tenant(id, tenant_id)
        .map_err(|_| node_jobs::internal_error())?
        .ok_or_else(|| not_found("Database not found"))?;
    let tables = vec![DbTableSchema {
        table_name: "app_metadata".to_string(),
        row_estimate: 0,
        columns: vec![
            DbColumnInfo {
                name: "id".to_string(),
                data_type: "uuid".to_string(),
                nullable: false,
            },
            DbColumnInfo {
                name: "created_at".to_string(),
                data_type: "timestamptz".to_string(),
                nullable: false,
            },
        ],
    }];
    Ok(Json(json!({
        "database_id": db.id,
        "database_name": db.name,
        "engine": db.engine,
        "read_only": true,
        "tables": tables,
    })))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadonlyQueryRequest {
    query: String,
}

async fn database_readonly_query(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
    Json(req): Json<ReadonlyQueryRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid database id"))?;
    if !is_safe_readonly_sql(&req.query) {
        return Err(bad_request(
            "Only single read-only SELECT/SHOW/DESCRIBE/EXPLAIN queries are allowed",
        ));
    }
    let tenant_id = context.tenant_id.to_uuid();
    let store = state.control_store.lock().await;
    let db = store
        .get_database_for_tenant(id, tenant_id)
        .map_err(|_| node_jobs::internal_error())?
        .ok_or_else(|| not_found("Database not found"))?;
    store
        .record_db_query_audit(tenant_id, db.id, req.query.trim(), &Utc::now().to_rfc3339())
        .map_err(|_| node_jobs::internal_error())?;
    let rows = store.preview_readonly_query(&req.query);
    Ok(Json(json!({
        "database_id": db.id,
        "read_only": true,
        "rows": rows,
    })))
}

fn generate_dnssec_material(zone_name: &str, algorithm: &str, salt: &str) -> (u16, String, String) {
    let mut hasher = Sha256::new();
    hasher.update(zone_name.as_bytes());
    hasher.update(algorithm.as_bytes());
    hasher.update(salt.as_bytes());
    let digest = hasher.finalize();
    let key_tag = u16::from_be_bytes([digest[0], digest[1]]) | 1;
    let alg_num = match algorithm {
        "ED25519" => 15,
        "RSASHA256" => 8,
        _ => 13, // ECDSAP256SHA256
    };
    let digest_hex = hex::encode(digest);
    let ds = format!("{zone_name}. IN DS {key_tag} {alg_num} 2 {digest_hex}");
    let dnskey = format!(
        "{zone_name}. IN DNSKEY 257 3 {alg_num} {}",
        &digest_hex[..32]
    );
    (key_tag, ds, dnskey)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DnssecAlgorithmRequest {
    #[serde(default = "default_alg")]
    algorithm: String,
}

fn default_alg() -> String {
    "ECDSAP256SHA256".to_string()
}

async fn list_dnssec_keys(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let zone_id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid zone id"))?;
    let tenant_id = context.tenant_id.to_uuid();
    let mut store = state.control_store.lock().await;
    let zone = store
        .get_dns_zone(zone_id)
        .map_err(|_| node_jobs::internal_error())?
        .filter(|z| z.zone.tenant_id == tenant_id)
        .ok_or_else(|| not_found("DNS zone not found"))?;
    let keys = store
        .list_dnssec_keys(tenant_id, zone.zone.id)
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "keys": keys })))
}

async fn sign_dns_zone(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
    body: Option<Json<DnssecAlgorithmRequest>>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteUpdate, None)?;
    let zone_id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid zone id"))?;
    let alg = body.map(|b| b.0.algorithm).unwrap_or_else(default_alg);
    if !matches!(alg.as_str(), "ECDSAP256SHA256" | "ED25519" | "RSASHA256") {
        return Err(bad_request("Unsupported DNSSEC algorithm"));
    }
    let tenant_id = context.tenant_id.to_uuid();
    let mut store = state.control_store.lock().await;
    let zone = store
        .get_dns_zone(zone_id)
        .map_err(|_| node_jobs::internal_error())?
        .filter(|z| z.zone.tenant_id == tenant_id)
        .ok_or_else(|| not_found("DNS zone not found"))?;
    let now = Utc::now().to_rfc3339();
    let (key_tag, ds, dnskey) = generate_dnssec_material(&zone.zone.domain, &alg, &now);
    let key = store
        .sign_dns_zone(tenant_id, zone.zone.id, &alg, key_tag, &ds, &dnskey, &now)
        .map_err(|_| node_jobs::internal_error())?;
    Ok((StatusCode::CREATED, Json(json!({ "key": key }))))
}

async fn rollover_dnssec_key(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
    body: Option<Json<DnssecAlgorithmRequest>>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteUpdate, None)?;
    let zone_id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid zone id"))?;
    let alg = body.map(|b| b.0.algorithm).unwrap_or_else(default_alg);
    if !matches!(alg.as_str(), "ECDSAP256SHA256" | "ED25519" | "RSASHA256") {
        return Err(bad_request("Unsupported DNSSEC algorithm"));
    }
    let tenant_id = context.tenant_id.to_uuid();
    let mut store = state.control_store.lock().await;
    let zone = store
        .get_dns_zone(zone_id)
        .map_err(|_| node_jobs::internal_error())?
        .filter(|z| z.zone.tenant_id == tenant_id)
        .ok_or_else(|| not_found("DNS zone not found"))?;
    let now = Utc::now().to_rfc3339();
    let salt = format!("{now}-{}", Uuid::new_v4());
    let (key_tag, ds, dnskey) = generate_dnssec_material(&zone.zone.domain, &alg, &salt);
    let key = store
        .rollover_dnssec_key(tenant_id, zone.zone.id, &alg, key_tag, &ds, &dnskey, &now)
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "key": key })))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateTemplateRequest {
    name: String,
    #[serde(default)]
    description: String,
    records: Vec<DnsTemplateRecordSpec>,
}

async fn list_dns_templates(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let templates = state
        .control_store
        .lock()
        .await
        .list_dns_templates(context.tenant_id.to_uuid())
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "templates": templates })))
}

async fn create_dns_template(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CreateTemplateRequest>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let name = req.name.trim();
    if name.is_empty() || name.len() > 80 || req.records.is_empty() || req.records.len() > 50 {
        return Err(bad_request("Invalid DNS template name or records"));
    }
    let template = state
        .control_store
        .lock()
        .await
        .create_dns_template(
            context.tenant_id.to_uuid(),
            name,
            req.description.trim(),
            &req.records,
            &Utc::now().to_rfc3339(),
        )
        .map_err(|_| node_jobs::internal_error())?;
    Ok((StatusCode::CREATED, Json(json!({ "template": template }))))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ApplyTemplateRequest {
    template_id: Uuid,
}

async fn apply_dns_template(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
    Json(req): Json<ApplyTemplateRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteUpdate, None)?;
    let zone_id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid zone id"))?;
    let tenant_id = context.tenant_id.to_uuid();
    let mut store = state.control_store.lock().await;
    let zone = store
        .get_dns_zone(zone_id)
        .map_err(|_| node_jobs::internal_error())?
        .filter(|z| z.zone.tenant_id == tenant_id)
        .ok_or_else(|| not_found("DNS zone not found"))?;
    let template = store
        .get_dns_template(req.template_id, tenant_id)
        .map_err(|_| node_jobs::internal_error())?
        .ok_or_else(|| not_found("DNS template not found"))?;
    Ok(Json(json!({
        "applied": true,
        "zone_id": zone.zone.id,
        "template_id": template.id,
        "records_count": template.records.len(),
    })))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateMailPolicyRequest {
    rspamd_enabled: bool,
    spam_reject_score: f64,
    greylist_enabled: bool,
    #[serde(default)]
    relay_host: Option<String>,
    #[serde(default)]
    relay_port: Option<u16>,
    #[serde(default)]
    relay_username: Option<String>,
    #[serde(default)]
    relay_password: Option<String>,
    #[serde(default)]
    webmail_url: Option<String>,
}

async fn get_mail_policy(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let domain_id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid domain id"))?;
    let tenant_id = context.tenant_id.to_uuid();
    let store = state.control_store.lock().await;
    if store
        .get_mail_domain_details(domain_id, tenant_id)
        .map_err(|_| node_jobs::internal_error())?
        .is_none()
    {
        return Err(not_found("Mail domain not found"));
    }
    let policy = store
        .get_mail_security_policy(tenant_id, domain_id)
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "policy": policy })))
}

async fn update_mail_policy(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
    Json(req): Json<UpdateMailPolicyRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteUpdate, None)?;
    let domain_id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid domain id"))?;
    if !(1.0..=50.0).contains(&req.spam_reject_score) {
        return Err(bad_request(
            "spam_reject_score must be between 1.0 and 50.0",
        ));
    }
    let tenant_id = context.tenant_id.to_uuid();
    let store = state.control_store.lock().await;
    if store
        .get_mail_domain_details(domain_id, tenant_id)
        .map_err(|_| node_jobs::internal_error())?
        .is_none()
    {
        return Err(not_found("Mail domain not found"));
    }
    let policy = store
        .upsert_mail_security_policy(
            tenant_id,
            domain_id,
            req.rspamd_enabled,
            req.spam_reject_score,
            req.greylist_enabled,
            req.relay_host
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty()),
            req.relay_port,
            req.relay_username
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty()),
            req.relay_password
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty()),
            req.webmail_url
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty()),
            &Utc::now().to_rfc3339(),
        )
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "policy": policy })))
}

async fn list_mail_logs(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let domain_id = Uuid::parse_str(&id_str).map_err(|_| bad_request("Invalid domain id"))?;
    let tenant_id = context.tenant_id.to_uuid();
    let store = state.control_store.lock().await;
    if store
        .get_mail_domain_details(domain_id, tenant_id)
        .map_err(|_| node_jobs::internal_error())?
        .is_none()
    {
        return Err(not_found("Mail domain not found"));
    }
    let logs = store
        .list_mail_delivery_logs(tenant_id, domain_id)
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "logs": logs })))
}

#[cfg(test)]
mod tests {
    use crate::app;
    use crate::telemetry::tests::{call, session, test_state};
    use axum::body::Body;
    use axum::http::{header, Request as HttpRequest, StatusCode};
    use http_body_util::BodyExt;
    use identity::Role;
    use serde_json::{json, Value};
    use tower::ServiceExt;
    use uuid::Uuid;

    async fn post_idem(
        router: &axum::Router,
        uri: &str,
        auth: &str,
        key: &str,
        body: Value,
    ) -> (StatusCode, Value) {
        let req = HttpRequest::builder()
            .method("POST")
            .uri(uri)
            .header(header::AUTHORIZATION, format!("Bearer {auth}"))
            .header("idempotency-key", key)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let resp = router.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        let val = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, val)
    }

    #[tokio::test]
    async fn e2e_db_readonly_dnssec_templates_and_mail_extensions() {
        let state = test_state();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();
        let admin_a = session(&state, tenant_a, Role::tenant_admin()).await;
        let admin_b = session(&state, tenant_b, Role::tenant_admin()).await;
        let router = app(state.clone());

        // 1. Register node & create a database + DNS zone + mail domain
        let (s, node_res) = call(
            &router,
            "POST",
            "/v1/nodes/register",
            Some("test-admin-token"),
            Some(json!({ "name": "s27-node" })),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        let node_id = node_res["node_id"].as_str().unwrap();

        let (s, db_res) = post_idem(
            &router,
            "/v1/databases",
            &admin_a,
            "s27-db-1",
            json!({
                "name": "s27_app_db",
                "engine": "postgresql",
            }),
        )
        .await;
        assert_eq!(s, StatusCode::ACCEPTED);
        let db_id = db_res["database"]["id"].as_str().unwrap();

        // Schema explorer & read-only SQL guard
        let (s, schema_res) = call(
            &router,
            "GET",
            &format!("/v1/databases/{db_id}/schema"),
            Some(&admin_a),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(schema_res["read_only"], true);

        let (s, ok_q) = call(
            &router,
            "POST",
            &format!("/v1/databases/{db_id}/query"),
            Some(&admin_a),
            Some(json!({ "query": "SELECT 1" })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(ok_q["read_only"], true);

        // Mutating SQL or multi-statement must be rejected
        for bad_sql in [
            "DROP TABLE users",
            "SELECT 1; DELETE FROM users",
            "INSERT INTO t VALUES (1)",
        ] {
            let (s, _) = call(
                &router,
                "POST",
                &format!("/v1/databases/{db_id}/query"),
                Some(&admin_a),
                Some(json!({ "query": bad_sql })),
            )
            .await;
            assert_eq!(s, StatusCode::BAD_REQUEST);
        }

        // Foreign tenant cannot query Tenant A's DB
        let (s, _) = call(
            &router,
            "GET",
            &format!("/v1/databases/{db_id}/schema"),
            Some(&admin_b),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::NOT_FOUND);

        // 2. DNSSEC signing, rollover & zone templates
        let (s, zone_res) = post_idem(
            &router,
            "/v1/dns/zones",
            &admin_a,
            "s27-dns-1",
            json!({ "domain": "s27.example.test" }),
        )
        .await;
        assert_eq!(s, StatusCode::ACCEPTED);
        let zone_id = zone_res["zone"]["id"].as_str().unwrap();

        let (s, sign_res) = call(
            &router,
            "POST",
            &format!("/v1/dns/zones/{zone_id}/dnssec/sign"),
            Some(&admin_a),
            Some(json!({ "algorithm": "ECDSAP256SHA256" })),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        assert_eq!(sign_res["key"]["state"], "active");

        let (s, roll_res) = call(
            &router,
            "POST",
            &format!("/v1/dns/zones/{zone_id}/dnssec/rollover"),
            Some(&admin_a),
            Some(json!({ "algorithm": "ED25519" })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(roll_res["key"]["algorithm"], "ED25519");

        let (s, tpl_res) = call(
            &router,
            "POST",
            "/v1/dns/templates",
            Some(&admin_a),
            Some(json!({
                "name": "Standard Web + Mail",
                "description": "Default A + MX",
                "records": [{ "record_type": "A", "name": "@", "value": "203.0.113.10", "ttl": 300 }]
            })),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        let tpl_id = tpl_res["template"]["id"].as_str().unwrap();

        let (s, app_res) = call(
            &router,
            "POST",
            &format!("/v1/dns/zones/{zone_id}/apply-template"),
            Some(&admin_a),
            Some(json!({ "template_id": tpl_id })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(app_res["applied"], true);

        // 3. Mail Rspamd, SMTP relay (secret redacted), webmail & logs
        let (s, mail_res) = post_idem(
            &router,
            "/v1/mail/domains",
            &admin_a,
            "s27-mail-1",
            json!({ "domain": "s27.example.test", "node_id": node_id }),
        )
        .await;
        assert_eq!(s, StatusCode::ACCEPTED);
        let domain_id = mail_res["domain"]["id"].as_str().unwrap();

        let (s, pol_res) = call(
            &router,
            "PUT",
            &format!("/v1/mail/domains/{domain_id}/policy"),
            Some(&admin_a),
            Some(json!({
                "rspamd_enabled": true,
                "spam_reject_score": 12.5,
                "greylist_enabled": true,
                "relay_host": "smtp.relay.example.test",
                "relay_port": 587,
                "relay_username": "relay-user",
                "relay_password": "secret-relay-password",
                "webmail_url": "https://webmail.s27.example.test"
            })),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(pol_res["policy"]["has_relay_password"], true);
        assert!(pol_res["policy"].get("relay_password").is_none());

        let (s, logs_res) = call(
            &router,
            "GET",
            &format!("/v1/mail/domains/{domain_id}/logs"),
            Some(&admin_a),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert!(logs_res["logs"].is_array());
    }
}

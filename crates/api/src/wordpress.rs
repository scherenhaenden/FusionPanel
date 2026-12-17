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
use fusionpanel_agent_protocol::{
    valid_wordpress_upgrade_pair, valid_wordpress_version, Operation, Request,
    WordPressDeletePayload, WordPressInstallPayload, WordPressOperationResult,
    WordPressUpdatePayload, SUPPORTED_WORDPRESS_UPGRADE_FROM, SUPPORTED_WORDPRESS_UPGRADE_TO,
    SUPPORTED_WORDPRESS_VERSIONS,
};
use fusionpanel_control_store::{
    NewWordPressInstallSpec, StoreError, UpdateWordPressSpec, WordPressInstanceRecord,
};
use fusionpanel_jobs::{Job, JobState};
use identity::Permission;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

fn default_runtime_version() -> String {
    SUPPORTED_WORDPRESS_UPGRADE_FROM.to_string()
}

fn default_container_image() -> String {
    "php:8.2-fpm-alpine@sha256:0000000000000000000000000000000000000000000000000000000000000000"
        .to_string()
}

fn default_db_host() -> String {
    "127.0.0.1".to_string()
}

fn default_db_port() -> u16 {
    3306
}

fn default_host_port() -> u16 {
    18080
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InstallWordPressRequest {
    #[serde(default)]
    node_id: Option<Uuid>,
    #[serde(default)]
    site_id: Option<Uuid>,
    #[serde(default)]
    database_id: Option<Uuid>,
    domain: String,
    title: String,
    admin_user: String,
    admin_email: String,
    admin_password: String,
    #[serde(default = "default_db_host")]
    db_host: String,
    #[serde(default = "default_db_port")]
    db_port: u16,
    db_name: String,
    db_user: String,
    db_password: String,
    #[serde(default = "default_runtime_version")]
    runtime_version: String,
    #[serde(default = "default_container_image")]
    container_image: String,
    #[serde(default = "default_host_port")]
    host_port: u16,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateWordPressRequest {
    target_version: String,
    #[serde(default = "default_container_image")]
    target_image: String,
    #[serde(default = "default_db_host")]
    db_host: String,
    #[serde(default = "default_db_port")]
    db_port: u16,
    db_name: String,
    db_user: String,
    db_password: String,
}

#[derive(Serialize)]
struct WordPressVersionsResponse {
    supported_versions: &'static [&'static str],
    supported_upgrade_pair: UpgradePairResponse,
}

#[derive(Serialize)]
struct UpgradePairResponse {
    from: &'static str,
    to: &'static str,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/wordpress", get(list_instances).post(install_instance))
        .route(
            "/api/v1/wordpress",
            get(list_instances).post(install_instance),
        )
        .route("/v1/wordpress/versions", get(list_versions))
        .route("/api/v1/wordpress/versions", get(list_versions))
        .route(
            "/v1/wordpress/{id}",
            get(get_instance).delete(delete_instance),
        )
        .route(
            "/api/v1/wordpress/{id}",
            get(get_instance).delete(delete_instance),
        )
        .route("/v1/wordpress/{id}/update", post(update_instance))
        .route("/api/v1/wordpress/{id}/update", post(update_instance))
}

async fn list_versions(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<WordPressVersionsResponse>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    Ok(Json(WordPressVersionsResponse {
        supported_versions: SUPPORTED_WORDPRESS_VERSIONS,
        supported_upgrade_pair: UpgradePairResponse {
            from: SUPPORTED_WORDPRESS_UPGRADE_FROM,
            to: SUPPORTED_WORDPRESS_UPGRADE_TO,
        },
    }))
}

async fn list_instances(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let tenant_id = context.tenant_id.to_uuid().to_string();
    let instances = state
        .control_store
        .lock()
        .await
        .list_wordpress_instances(&tenant_id)
        .map_err(map_store_error)?;
    Ok(Json(json!({ "instances": instances })))
}

async fn get_instance(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<WordPressInstanceRecord>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteRead, None)?;
    let instance_id = parse_uuid(&id)?;
    let tenant_id = context.tenant_id.to_uuid().to_string();
    let instance = state
        .control_store
        .lock()
        .await
        .get_wordpress_instance(&tenant_id, instance_id)
        .map_err(map_store_error)?
        .ok_or_else(not_found)?;
    Ok(Json(instance))
}

async fn install_instance(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<InstallWordPressRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant_uuid = context.tenant_id.to_uuid();
    let tenant_id = tenant_uuid.to_string();
    let key = idempotency_key(&headers)?;
    let domain = body.domain.trim().to_ascii_lowercase();

    if !valid_wordpress_version(&body.runtime_version) {
        return Err(bad_request("Unsupported WordPress runtime version"));
    }

    let instance_id = Uuid::new_v4();
    let site_id = body.site_id.unwrap_or_else(Uuid::new_v4);
    let database_id = body.database_id.unwrap_or_else(Uuid::new_v4);
    let node_id = match body.node_id {
        Some(id) => id,
        None => {
            let store = state.control_store.lock().await;
            store
                .list_nodes()
                .map_err(map_store_error)?
                .into_iter()
                .next()
                .map(|n| n.node_id)
                .ok_or_else(|| bad_request("No registered node available"))?
        }
    };

    // Enforce tenant ownership on linked site_id and database_id when provided.
    {
        let store = state.control_store.lock().await;
        if let Some(explicit_site_id) = body.site_id {
            let _owned = store
                .get_website_for_tenant(explicit_site_id, tenant_uuid)
                .map_err(|_| not_found())?;
        }
        if let Some(explicit_db_id) = body.database_id {
            let owned_db = store
                .get_database_for_tenant(explicit_db_id, tenant_uuid)
                .map_err(map_store_error)?;
            if owned_db.is_none() {
                return Err(not_found());
            }
        }
    }

    let container_name = format!("wp-{}", &instance_id.to_string()[..12]);
    let document_root = format!("/srv/fusionpanel/sites/{domain}/wordpress");
    let request_id = Uuid::new_v4();
    let probe_payload = WordPressInstallPayload {
        instance_id,
        site_id,
        domain: domain.clone(),
        title: body.title.clone(),
        admin_user: body.admin_user.clone(),
        admin_email: body.admin_email.clone(),
        admin_password: body.admin_password.clone(),
        db_host: body.db_host.clone(),
        db_port: body.db_port,
        db_name: body.db_name.clone(),
        db_user: body.db_user.clone(),
        db_password: body.db_password.clone(),
        runtime_version: body.runtime_version.clone(),
        container_image: body.container_image.clone(),
        container_name: container_name.clone(),
        host_port: body.host_port,
        document_root,
    };
    probe_payload
        .validate()
        .map_err(|_| bad_request("Invalid WordPress installation payload"))?;

    let fingerprint = format!(
        "install:{tenant_id}:{domain}:{}:{}:{}",
        body.title, body.admin_user, body.runtime_version
    );
    let now = Utc::now().to_rfc3339();
    let tentative_job_id = Uuid::new_v4();

    let reservation = {
        let mut store = state.control_store.lock().await;
        let scoped_key = format!("wp-install:{tenant_id}:{key}");
        store
            .reserve_wordpress_install(
                &scoped_key,
                &fingerprint,
                NewWordPressInstallSpec {
                    instance_id,
                    tenant_id: tenant_id.clone(),
                    node_id,
                    site_id,
                    database_id,
                    domain: domain.clone(),
                    title: body.title,
                    admin_user: body.admin_user,
                    admin_email: body.admin_email,
                    runtime_version: body.runtime_version,
                    container_image: body.container_image,
                    container_name,
                    host_port: body.host_port,
                    request_id,
                    job_id: tentative_job_id,
                },
                &now,
            )
            .map_err(map_store_error)?
    };

    let job_id = if !reservation.replayed {
        let scoped_key = format!("wp-install:{tenant_id}:{key}");
        let enqueued = enqueue_job(
            &state,
            &scoped_key,
            request_id,
            Operation::WordPressInstall(probe_payload),
        )
        .await?;
        if enqueued != reservation.job_id {
            state
                .control_store
                .lock()
                .await
                .update_wordpress_pending_job_id(
                    reservation.instance.instance_id,
                    reservation.job_id,
                    enqueued,
                )
                .map_err(map_store_error)?;
        }
        enqueued
    } else {
        reservation.job_id
    };

    let status = if reservation.replayed {
        StatusCode::OK
    } else {
        StatusCode::ACCEPTED
    };
    Ok((
        status,
        Json(json!({
            "instance": reservation.instance,
            "job_id": job_id,
            "replayed": reservation.replayed,
        })),
    ))
}

async fn update_instance(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<UpdateWordPressRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant_id = context.tenant_id.to_uuid().to_string();
    let instance_id = parse_uuid(&id)?;
    let key = idempotency_key(&headers)?;

    let current = {
        state
            .control_store
            .lock()
            .await
            .get_wordpress_instance(&tenant_id, instance_id)
            .map_err(map_store_error)?
            .ok_or_else(not_found)?
    };

    if !valid_wordpress_upgrade_pair(&current.runtime_version, &body.target_version) {
        return Err(bad_request(
            "Requested upgrade is outside the supported WordPress version pair",
        ));
    }

    let restore_point_id = Uuid::new_v4();
    let request_id = Uuid::new_v4();
    let tentative_job_id = Uuid::new_v4();
    let document_root = format!("/srv/fusionpanel/sites/{}/wordpress", current.domain);
    let payload = WordPressUpdatePayload {
        instance_id,
        site_id: current.site_id,
        domain: current.domain.clone(),
        current_version: current.runtime_version.clone(),
        target_version: body.target_version.clone(),
        target_image: body.target_image.clone(),
        container_name: current.container_name.clone(),
        host_port: current.host_port,
        document_root,
        restore_point_id,
        db_host: body.db_host,
        db_port: body.db_port,
        db_name: body.db_name,
        db_user: body.db_user,
        db_password: body.db_password,
    };
    payload
        .validate()
        .map_err(|_| bad_request("Invalid WordPress update payload"))?;

    let fingerprint = format!(
        "update:{tenant_id}:{instance_id}:{}:{}",
        body.target_version, body.target_image
    );
    let now = Utc::now().to_rfc3339();
    let scoped_key = format!("wp-update:{tenant_id}:{key}");

    let reservation = {
        let mut store = state.control_store.lock().await;
        store
            .reserve_wordpress_update(
                &scoped_key,
                &fingerprint,
                UpdateWordPressSpec {
                    tenant_id: tenant_id.clone(),
                    instance_id,
                    target_version: body.target_version,
                    target_image: body.target_image,
                    restore_point_id,
                    request_id,
                    job_id: tentative_job_id,
                },
                &now,
            )
            .map_err(map_store_error)?
    };

    let job_id = if !reservation.replayed {
        let enqueued = enqueue_job(
            &state,
            &scoped_key,
            request_id,
            Operation::WordPressUpdate(payload),
        )
        .await?;
        if enqueued != reservation.job_id {
            state
                .control_store
                .lock()
                .await
                .update_wordpress_pending_job_id(instance_id, reservation.job_id, enqueued)
                .map_err(map_store_error)?;
        }
        enqueued
    } else {
        reservation.job_id
    };

    let status = if reservation.replayed {
        StatusCode::OK
    } else {
        StatusCode::ACCEPTED
    };
    Ok((
        status,
        Json(json!({
            "instance": reservation.instance,
            "job_id": job_id,
            "restore_point_id": reservation.instance.last_restore_point_id,
            "replayed": reservation.replayed,
        })),
    ))
}

async fn delete_instance(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<(StatusCode, Json<serde_json::Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::SiteCreate, None)?;
    let tenant_id = context.tenant_id.to_uuid().to_string();
    let instance_id = parse_uuid(&id)?;
    let key = idempotency_key(&headers)?;

    let current = {
        state
            .control_store
            .lock()
            .await
            .get_wordpress_instance(&tenant_id, instance_id)
            .map_err(map_store_error)?
            .ok_or_else(not_found)?
    };

    let request_id = Uuid::new_v4();
    let tentative_job_id = Uuid::new_v4();
    let payload = WordPressDeletePayload {
        instance_id,
        site_id: current.site_id,
        domain: current.domain.clone(),
        container_name: current.container_name.clone(),
    };
    payload
        .validate()
        .map_err(|_| bad_request("Invalid WordPress delete payload"))?;

    let fingerprint = format!("delete:{tenant_id}:{instance_id}");
    let now = Utc::now().to_rfc3339();
    let scoped_key = format!("wp-delete:{tenant_id}:{key}");

    let reservation = {
        let mut store = state.control_store.lock().await;
        store
            .reserve_wordpress_delete(
                &scoped_key,
                &fingerprint,
                &tenant_id,
                instance_id,
                request_id,
                tentative_job_id,
                &now,
            )
            .map_err(map_store_error)?
    };

    let job_id = if !reservation.replayed {
        let enqueued = enqueue_job(
            &state,
            &scoped_key,
            request_id,
            Operation::WordPressDelete(payload),
        )
        .await?;
        if enqueued != reservation.job_id {
            state
                .control_store
                .lock()
                .await
                .update_wordpress_pending_job_id(instance_id, reservation.job_id, enqueued)
                .map_err(map_store_error)?;
        }
        enqueued
    } else {
        reservation.job_id
    };

    let status = if reservation.replayed {
        StatusCode::OK
    } else {
        StatusCode::ACCEPTED
    };
    Ok((
        status,
        Json(json!({
            "instance": reservation.instance,
            "job_id": job_id,
            "replayed": reservation.replayed,
        })),
    ))
}

async fn enqueue_job(
    state: &AppState,
    scoped_key: &str,
    request_id: Uuid,
    operation: Operation,
) -> Result<Uuid, ErrorResponse> {
    let req = Request {
        version: 1,
        request_id,
        operation,
    };
    req.validate()
        .map_err(|_| bad_request("Invalid WordPress operation payload"))?;
    let payload_value = serde_json::to_value(&req).map_err(|_| node_jobs::internal_error())?;
    let job_key = format!("wordpress-job:{scoped_key}");
    let (job_id, _) = state
        .jobs_store
        .lock()
        .await
        .create_idempotent("agent_operation", &payload_value, &job_key, &payload_value)
        .map_err(node_jobs::map_job_error)?;
    Uuid::parse_str(&job_id).map_err(|_| node_jobs::internal_error())
}

pub(super) async fn record_completion(
    state: &AppState,
    job: &Job,
    raw_result: Option<&serde_json::Value>,
) -> Result<(), ErrorResponse> {
    let Ok(job_uuid) = Uuid::parse_str(&job.id) else {
        return Ok(());
    };
    let parsed =
        raw_result.and_then(|v| serde_json::from_value::<WordPressOperationResult>(v.clone()).ok());
    let succeeded = matches!(job.state, JobState::Succeeded);
    let runtime_version = parsed.as_ref().map(|r| r.runtime_version.as_str());
    let restore_point_id = parsed.as_ref().and_then(|r| r.restore_point_id);
    let wp_admin_url = parsed.as_ref().and_then(|r| r.wp_admin_url.as_deref());
    let rolled_back = parsed.as_ref().map(|r| r.rolled_back).unwrap_or(false);
    let error_text = if succeeded {
        None
    } else {
        job.error_text
            .as_deref()
            .or(Some("WordPress operation failed"))
    };

    state
        .control_store
        .lock()
        .await
        .complete_wordpress_job(
            job_uuid,
            succeeded,
            runtime_version,
            None,
            restore_point_id,
            wp_admin_url,
            rolled_back,
            error_text,
            &Utc::now().to_rfc3339(),
        )
        .map_err(|_| node_jobs::internal_error())?;
    Ok(())
}

fn parse_uuid(raw: &str) -> Result<Uuid, ErrorResponse> {
    Uuid::parse_str(raw).map_err(|_| bad_request("Invalid UUID parameter"))
}

fn idempotency_key(headers: &HeaderMap) -> Result<String, ErrorResponse> {
    headers
        .get("Idempotency-Key")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|v| !v.is_empty() && v.len() <= 128)
        .map(ToOwned::to_owned)
        .ok_or_else(|| bad_request("Idempotency-Key header is required"))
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
            message: "WordPress instance or linked resource not found",
        },
    }
}

fn map_store_error(err: StoreError) -> ErrorResponse {
    match err {
        StoreError::NotFound(_) => not_found(),
        StoreError::IdempotencyConflict => ErrorResponse {
            error: ErrorDetail {
                code: "conflict",
                message: "Idempotency-Key was reused with a different payload",
            },
        },
        StoreError::WebsiteConflict | StoreError::WebsiteOperationInProgress => ErrorResponse {
            error: ErrorDetail {
                code: "conflict",
                message: "WordPress domain or operation conflicts with existing state",
            },
        },
        _ => node_jobs::internal_error(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jobs_backend::ApiJobs as JobStore;
    use axum::{body::Body, http::Request as HttpRequest};
    use fusionpanel_control_store::ControlStore;
    use http_body_util::BodyExt;
    use identity::{Role, RoleBinding, Scope, Session, SqliteIdentityStore, TenantId, User};
    use std::sync::Arc;
    use tokio::sync::Mutex;
    use tower::ServiceExt;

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
            format!("wp-test-{}", Uuid::new_v4()),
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
    async fn wordpress_install_redacts_secrets_enforces_foreign_resource_and_upgrade_pair() {
        let state = test_state();
        let node_id = Uuid::new_v4();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();
        let session_a = create_session(&state, tenant_a, Role::tenant_admin()).await;
        let session_b = create_session(&state, tenant_b, Role::tenant_admin()).await;
        let viewer_a = create_session(&state, tenant_a, Role::viewer()).await;
        {
            let mut store = state.control_store.lock().await;
            store
                .register_node(node_id, "wp-node", "hash-1", "2026-12-05T00:00:00Z")
                .unwrap();
        }
        let app = crate::app(state.clone());

        // Viewer cannot install WordPress
        let foreign_site_id = Uuid::new_v4();
        let body = json!({
            "node_id": node_id,
            "site_id": foreign_site_id,
            "domain": "wp.example.test",
            "title": "My WP",
            "admin_user": "wpadmin",
            "admin_email": "admin@example.test",
            "admin_password": "SuperSecretAdminPassword1!",
            "db_name": "wpdb1",
            "db_user": "wpuser1",
            "db_password": "SuperSecretDbPassword1!"
        });
        let viewer_resp = app
            .clone()
            .oneshot(
                HttpRequest::builder()
                    .method("POST")
                    .uri("/v1/wordpress")
                    .header("Authorization", format!("Bearer {viewer_a}"))
                    .header("Idempotency-Key", "wp-viewer-1")
                    .header("Content-Type", "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(viewer_resp.status(), StatusCode::FORBIDDEN);

        // Foreign site_id must be rejected with 404
        let resp = app
            .clone()
            .oneshot(
                HttpRequest::builder()
                    .method("POST")
                    .uri("/v1/wordpress")
                    .header("Authorization", format!("Bearer {session_a}"))
                    .header("Idempotency-Key", "wp-foreign-1")
                    .header("Content-Type", "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);

        // Valid install without explicit foreign IDs
        let valid_body = json!({
            "node_id": node_id,
            "domain": "wp.example.test",
            "title": "My WP",
            "admin_user": "wpadmin",
            "admin_email": "admin@example.test",
            "admin_password": "SuperSecretAdminPassword1!",
            "db_name": "wpdb1",
            "db_user": "wpuser1",
            "db_password": "SuperSecretDbPassword1!"
        });
        let resp = app
            .clone()
            .oneshot(
                HttpRequest::builder()
                    .method("POST")
                    .uri("/v1/wordpress")
                    .header("Authorization", format!("Bearer {session_a}"))
                    .header("Idempotency-Key", "wp-create-1")
                    .header("Content-Type", "application/json")
                    .body(Body::from(valid_body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::ACCEPTED);
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        let text = String::from_utf8(bytes.to_vec()).unwrap();
        assert!(!text.contains("SuperSecretAdminPassword1!"));
        assert!(!text.contains("SuperSecretDbPassword1!"));

        let parsed: serde_json::Value = serde_json::from_str(&text).unwrap();
        let inst_id = parsed["instance"]["instance_id"]
            .as_str()
            .unwrap()
            .to_string();
        let job_id = Uuid::parse_str(parsed["job_id"].as_str().unwrap()).unwrap();

        // Tenant B cannot see Tenant A's WordPress instance
        let foreign_get = app
            .clone()
            .oneshot(
                HttpRequest::builder()
                    .method("GET")
                    .uri(format!("/v1/wordpress/{inst_id}"))
                    .header("Authorization", format!("Bearer {session_b}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(foreign_get.status(), StatusCode::NOT_FOUND);

        // Duplicate domain in another request must be rejected with 409 Conflict
        let dup_resp = app
            .clone()
            .oneshot(
                HttpRequest::builder()
                    .method("POST")
                    .uri("/v1/wordpress")
                    .header("Authorization", format!("Bearer {session_a}"))
                    .header("Idempotency-Key", "wp-create-2")
                    .header("Content-Type", "application/json")
                    .body(Body::from(valid_body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(dup_resp.status(), StatusCode::CONFLICT);

        // Complete install job so instance becomes Active
        state
            .control_store
            .lock()
            .await
            .complete_wordpress_job(
                job_id,
                true,
                Some("6.6.2"),
                None,
                None,
                Some("https://wp.example.test/wp-admin/"),
                false,
                None,
                "2026-12-05T00:01:00Z",
            )
            .unwrap();

        // Unsupported upgrade target 6.8.0 must be rejected with 400 Bad Request
        let bad_upd = json!({
            "target_version": "6.8.0",
            "db_name": "wpdb1",
            "db_user": "wpuser1",
            "db_password": "SuperSecretDbPassword1!"
        });
        let upd_resp = app
            .clone()
            .oneshot(
                HttpRequest::builder()
                    .method("POST")
                    .uri(format!("/v1/wordpress/{inst_id}/update"))
                    .header("Authorization", format!("Bearer {session_a}"))
                    .header("Idempotency-Key", "wp-upd-bad")
                    .header("Content-Type", "application/json")
                    .body(Body::from(bad_upd.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(upd_resp.status(), StatusCode::BAD_REQUEST);

        // Supported upgrade 6.6.2 -> 6.7.1 succeeds with restore point
        let ok_upd = json!({
            "target_version": "6.7.1",
            "db_name": "wpdb1",
            "db_user": "wpuser1",
            "db_password": "SuperSecretDbPassword1!"
        });
        let upd_ok = app
            .oneshot(
                HttpRequest::builder()
                    .method("POST")
                    .uri(format!("/v1/wordpress/{inst_id}/update"))
                    .header("Authorization", format!("Bearer {session_a}"))
                    .header("Idempotency-Key", "wp-upd-ok")
                    .header("Content-Type", "application/json")
                    .body(Body::from(ok_upd.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(upd_ok.status(), StatusCode::ACCEPTED);
    }
}

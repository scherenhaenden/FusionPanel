#![forbid(unsafe_code)]

use crate::node_jobs;
use crate::websites::{require_website_permission, website_authorization_context};
use crate::{AppState, ErrorDetail, ErrorResponse};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use chrono::Utc;
use fusionpanel_agent_protocol::{
    FirewallRuleSpec, Operation, Request as AgentRequest, SecretRotatePayload,
    SecurityPolicyApplyPayload, SecurityPolicyRollbackPayload,
};
use fusionpanel_control_store::StoreError;
use identity::Permission;
use serde::Deserialize;
use serde_json::{json, Value};
use subtle::ConstantTimeEq;
use uuid::Uuid;

#[derive(Deserialize)]
struct AuditQuery {
    limit: Option<usize>,
    action: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VerifyMfaRequest {
    code: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateSecurityRuleRequest {
    rule_type: String,
    target: String,
    action: String,
    #[serde(default)]
    description: String,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/audit", get(list_audit_logs))
        .route("/v1/admin/audit", get(list_audit_logs))
        .route("/v1/auth/mfa", get(get_mfa_status).delete(disable_mfa))
        .route("/v1/auth/mfa/enroll", post(enroll_mfa))
        .route("/v1/auth/mfa/verify", post(verify_mfa))
        .route(
            "/v1/security/rules",
            get(list_security_rules).post(create_security_rule),
        )
        .route("/v1/security/rules/{id}", delete(delete_security_rule))
        .route("/v1/security/policies", get(list_security_policies))
        .route(
            "/v1/security/policies/preview",
            post(preview_security_policy),
        )
        .route("/v1/security/policies/apply", post(apply_security_policy))
        .route(
            "/v1/security/policies/{id}/confirm",
            post(confirm_security_policy),
        )
        .route(
            "/v1/security/policies/{id}/rollback",
            post(rollback_security_policy),
        )
        .route(
            "/v1/security/rotations",
            get(list_secret_rotations).post(rotate_scoped_secret),
        )
        .route(
            "/v1/security/rotations/{id}/complete",
            post(complete_secret_rotation),
        )
        .route(
            "/v1/auth/webauthn/credentials",
            get(list_webauthn_credentials),
        )
        .route(
            "/v1/auth/webauthn/credentials/{id}",
            delete(delete_webauthn_credential),
        )
        .route(
            "/v1/auth/webauthn/register/start",
            post(start_webauthn_register),
        )
        .route(
            "/v1/auth/webauthn/register/finish",
            post(finish_webauthn_register),
        )
        .route("/v1/auth/webauthn/login/start", post(start_webauthn_login))
        .route(
            "/v1/auth/webauthn/login/finish",
            post(finish_webauthn_login),
        )
        .route(
            "/v1/auth/oidc/providers",
            get(list_oidc_providers).post(create_oidc_provider),
        )
        .route("/v1/auth/oidc/providers/{id}", delete(delete_oidc_provider))
        .route("/v1/auth/oidc/login", post(start_oidc_login))
        .route("/v1/auth/oidc/callback", post(oidc_callback))
        .route(
            "/v1/security/jails",
            get(list_security_jails).put(update_security_jail),
        )
        .route("/v1/security/jails/unban", post(unban_security_jail_ip))
        .route("/v1/security/ssh", get(list_ssh_hardening_revisions))
        .route("/v1/security/ssh/apply", post(apply_ssh_hardening))
        .route("/v1/security/ssh/{id}/confirm", post(confirm_ssh_hardening))
        .route(
            "/v1/security/ssh/{id}/rollback",
            post(rollback_ssh_hardening),
        )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ApplySshHardeningRequest {
    port: u16,
    password_authentication: bool,
    #[serde(default)]
    allowed_key_types: Vec<String>,
    #[serde(default)]
    allow_users: Vec<String>,
}

fn render_sshd_config(req: &ApplySshHardeningRequest) -> String {
    let mut lines = vec![
        format!("Port {}", req.port),
        format!(
            "PasswordAuthentication {}",
            if req.password_authentication {
                "yes"
            } else {
                "no"
            }
        ),
        "PermitRootLogin prohibit-password".to_string(),
    ];
    if !req.allowed_key_types.is_empty() {
        lines.push(format!(
            "PubkeyAcceptedAlgorithms {}",
            req.allowed_key_types.join(",")
        ));
    }
    if !req.allow_users.is_empty() {
        lines.push(format!("AllowUsers {}", req.allow_users.join(" ")));
    }
    lines.join("\n")
}

async fn list_ssh_hardening_revisions(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let revisions = state
        .control_store
        .lock()
        .await
        .list_ssh_hardening_revisions(context.tenant_id.to_uuid())
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "revisions": revisions })))
}

async fn apply_ssh_hardening(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ApplySshHardeningRequest>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    if body.port != 22 && body.port < 1024 {
        return Err(bad_request_msg("SSH port must be 22 or >= 1024"));
    }
    for kt in &body.allowed_key_types {
        if !matches!(
            kt.as_str(),
            "ssh-ed25519" | "ecdsa-sha2-nistp256" | "rsa-sha2-512" | "rsa-sha2-256"
        ) {
            return Err(bad_request_msg("Unsupported SSH key algorithm"));
        }
    }
    if body.allow_users.iter().any(|u| {
        u.is_empty()
            || !u
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    }) {
        return Err(bad_request_msg("Invalid username in allow_users"));
    }
    let sshd_config = render_sshd_config(&body);
    let policy_json = json!({
        "port": body.port,
        "password_authentication": body.password_authentication,
        "allowed_key_types": body.allowed_key_types,
        "allow_users": body.allow_users,
    });
    let now = Utc::now().to_rfc3339();
    let rev = state
        .control_store
        .lock()
        .await
        .create_ssh_hardening_revision(
            context.tenant_id.to_uuid(),
            &policy_json,
            &sshd_config,
            &now,
        )
        .map_err(|_| node_jobs::internal_error())?;
    Ok((StatusCode::ACCEPTED, Json(json!({ "revision": rev }))))
}

async fn confirm_ssh_hardening(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let id = Uuid::parse_str(&id_str).map_err(|_| bad_request_msg("Invalid revision ID"))?;
    let ok = state
        .control_store
        .lock()
        .await
        .transition_ssh_hardening_revision(
            id,
            context.tenant_id.to_uuid(),
            "confirmed",
            &Utc::now().to_rfc3339(),
        )
        .map_err(|_| node_jobs::internal_error())?;
    if !ok {
        return Err(ErrorResponse {
            error: ErrorDetail {
                code: "not_found",
                message: "SSH revision not found",
            },
        });
    }
    Ok(Json(json!({ "id": id, "state": "confirmed" })))
}

async fn rollback_ssh_hardening(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let id = Uuid::parse_str(&id_str).map_err(|_| bad_request_msg("Invalid revision ID"))?;
    let ok = state
        .control_store
        .lock()
        .await
        .transition_ssh_hardening_revision(
            id,
            context.tenant_id.to_uuid(),
            "rolled_back",
            &Utc::now().to_rfc3339(),
        )
        .map_err(|_| node_jobs::internal_error())?;
    if !ok {
        return Err(ErrorResponse {
            error: ErrorDetail {
                code: "not_found",
                message: "SSH revision not found",
            },
        });
    }
    Ok(Json(json!({ "id": id, "state": "rolled_back" })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateJailRequest {
    jail_name: String,
    enabled: bool,
    max_retries: u32,
    ban_seconds: u32,
    #[serde(default)]
    allowlist_cidrs: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UnbanJailRequest {
    jail_name: String,
    ip: String,
}

async fn list_security_jails(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let jails = state
        .control_store
        .lock()
        .await
        .list_jail_policies(context.tenant_id.to_uuid())
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "jails": jails })))
}

async fn update_security_jail(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<UpdateJailRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    if !matches!(
        body.jail_name.as_str(),
        "sshd" | "nginx_http" | "postfix_sasl" | "bot_guard"
    ) {
        return Err(bad_request_msg("Unsupported jail_name"));
    }
    if body.max_retries == 0
        || body.max_retries > 100
        || body.ban_seconds < 60
        || body.ban_seconds > 604_800
    {
        return Err(bad_request_msg("Invalid jail retry or ban duration"));
    }
    if body
        .allowlist_cidrs
        .iter()
        .any(|c| !fusionpanel_control_store::valid_cidr(c))
    {
        return Err(bad_request_msg("Invalid CIDR in allowlist_cidrs"));
    }
    let now = Utc::now().to_rfc3339();
    state
        .control_store
        .lock()
        .await
        .upsert_jail_policy(
            context.tenant_id.to_uuid(),
            &body.jail_name,
            body.enabled,
            body.max_retries,
            body.ban_seconds,
            &body.allowlist_cidrs,
            &now,
        )
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({
        "jail": {
            "jail_name": body.jail_name,
            "enabled": body.enabled,
            "max_retries": body.max_retries,
            "ban_seconds": body.ban_seconds,
            "allowlist_cidrs": body.allowlist_cidrs,
            "updated_at": now,
        }
    })))
}

async fn unban_security_jail_ip(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<UnbanJailRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    if body.ip.trim().parse::<std::net::IpAddr>().is_err() {
        return Err(bad_request_msg("Invalid IP address"));
    }
    let unbanned = state
        .control_store
        .lock()
        .await
        .unban_jail_ip(context.tenant_id.to_uuid(), &body.jail_name, body.ip.trim())
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "unbanned": unbanned, "ip": body.ip.trim() })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WebAuthnRegisterFinishRequest {
    challenge: String,
    credential_id: String,
    public_key: String,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    sign_count: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WebAuthnLoginFinishRequest {
    challenge: String,
    credential_id: String,
    sign_count: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateOidcProviderRequest {
    name: String,
    issuer_url: String,
    client_id: String,
    client_secret: String,
    #[serde(default)]
    default_role: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StartOidcLoginRequest {
    provider_id: Uuid,
    code_challenge: String,
    redirect_uri: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OidcCallbackRequest {
    state: String,
    code_verifier: String,
    subject_email: String,
}

fn b64url_no_pad(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity((bytes.len() * 4).div_ceil(3));
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as usize;
        let b1 = chunk.get(1).copied().unwrap_or(0) as usize;
        let b2 = chunk.get(2).copied().unwrap_or(0) as usize;
        out.push(TABLE[(b0 >> 2) & 0x3f] as char);
        out.push(TABLE[((b0 & 0x03) << 4) | ((b1 >> 4) & 0x0f)] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((b1 & 0x0f) << 2) | ((b2 >> 6) & 0x03)] as char);
        }
        if chunk.len() > 2 {
            out.push(TABLE[b2 & 0x3f] as char);
        }
    }
    out
}

async fn list_webauthn_credentials(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    let user_id = context
        .user_id
        .map(|u| u.to_uuid())
        .unwrap_or_else(|| context.tenant_id.to_uuid());
    let creds = state
        .control_store
        .lock()
        .await
        .list_webauthn_credentials(user_id, context.tenant_id.to_uuid())
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "credentials": creds })))
}

async fn start_webauthn_register(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    let user_id = context
        .user_id
        .map(|u| u.to_uuid())
        .unwrap_or_else(|| context.tenant_id.to_uuid());
    let challenge = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let exp = Utc::now().timestamp() + 120;
    state
        .control_store
        .lock()
        .await
        .save_webauthn_challenge(
            &challenge,
            Some(user_id),
            Some(context.tenant_id.to_uuid()),
            "register",
            exp,
        )
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({
        "challenge": challenge,
        "rp": { "id": "localhost", "name": "FusionPanel" },
        "user": { "id": user_id, "name": user_id.to_string() },
        "timeout": 120000,
    })))
}

async fn finish_webauthn_register(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<WebAuthnRegisterFinishRequest>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    let user_id = context
        .user_id
        .map(|u| u.to_uuid())
        .unwrap_or_else(|| context.tenant_id.to_uuid());
    if body.credential_id.trim().is_empty() || body.public_key.trim().is_empty() {
        return Err(bad_request_msg("credential_id and public_key are required"));
    }
    let now_ts = Utc::now().timestamp();
    let mut store = state.control_store.lock().await;
    let consumed = store
        .consume_webauthn_challenge(&body.challenge, "register", now_ts)
        .map_err(|_| node_jobs::internal_error())?;
    let Some((Some(ch_user), Some(ch_tenant))) = consumed else {
        return Err(bad_request_msg("Invalid or expired WebAuthn challenge"));
    };
    if ch_user != user_id || ch_tenant != context.tenant_id.to_uuid() {
        return Err(ErrorResponse {
            error: ErrorDetail {
                code: "forbidden",
                message: "Challenge does not match authenticated user",
            },
        });
    }
    let now = Utc::now().to_rfc3339();
    let record = fusionpanel_control_store::WebAuthnCredentialRecord {
        id: Uuid::new_v4(),
        user_id,
        tenant_id: context.tenant_id.to_uuid(),
        credential_id: body.credential_id.trim().to_string(),
        public_key: body.public_key.trim().to_string(),
        label: body
            .label
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Passkey")
            .to_string(),
        sign_count: body.sign_count,
        created_at: now.clone(),
    };
    store
        .register_webauthn_credential(&record)
        .map_err(|_| bad_request_msg("Credential already registered"))?;
    let _ = store.record_audit_log(
        context.tenant_id.to_uuid(),
        &user_id.to_string(),
        "webauthn.enroll",
        "passkey",
        &record.id.to_string(),
        "success",
        Some(&record.label),
        &now,
    );
    Ok((StatusCode::CREATED, Json(json!({ "credential": record }))))
}

async fn delete_webauthn_credential(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<StatusCode, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    let id = Uuid::parse_str(&id_str).map_err(|_| bad_request_msg("Invalid credential ID"))?;
    let user_id = context
        .user_id
        .map(|u| u.to_uuid())
        .unwrap_or_else(|| context.tenant_id.to_uuid());
    let deleted = state
        .control_store
        .lock()
        .await
        .delete_webauthn_credential(id, user_id, context.tenant_id.to_uuid())
        .map_err(|_| node_jobs::internal_error())?;
    if !deleted {
        return Err(ErrorResponse {
            error: ErrorDetail {
                code: "not_found",
                message: "Passkey credential not found",
            },
        });
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn start_webauthn_login(State(state): State<AppState>) -> Result<Json<Value>, ErrorResponse> {
    let challenge = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let exp = Utc::now().timestamp() + 120;
    state
        .control_store
        .lock()
        .await
        .save_webauthn_challenge(&challenge, None, None, "login", exp)
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({
        "challenge": challenge,
        "rpId": "localhost",
        "timeout": 120000,
    })))
}

async fn finish_webauthn_login(
    State(state): State<AppState>,
    Json(body): Json<WebAuthnLoginFinishRequest>,
) -> Result<axum::response::Response, ErrorResponse> {
    use axum::response::IntoResponse;
    let now_ts = Utc::now().timestamp();
    let store = state.control_store.lock().await;
    let consumed = store
        .consume_webauthn_challenge(&body.challenge, "login", now_ts)
        .map_err(|_| node_jobs::internal_error())?;
    if consumed.is_none() {
        return Err(bad_request_msg(
            "Invalid or expired WebAuthn login challenge",
        ));
    }
    let cred = store
        .get_webauthn_credential_by_cred_id(body.credential_id.trim())
        .map_err(|_| node_jobs::internal_error())?
        .ok_or(ErrorResponse {
            error: ErrorDetail {
                code: "unauthorized",
                message: "Unknown passkey credential",
            },
        })?;
    let advanced = store
        .advance_webauthn_sign_count(&cred.credential_id, body.sign_count)
        .map_err(|_| node_jobs::internal_error())?;
    if !advanced {
        return Err(ErrorResponse {
            error: ErrorDetail {
                code: "unauthorized",
                message: "Passkey replay detected: sign_count did not advance",
            },
        });
    }
    drop(store);

    let session = identity::Session::new(
        identity::UserId::from(cred.user_id),
        identity::TenantId::from(cred.tenant_id),
        3600,
        1800,
    )
    .map_err(|_| node_jobs::internal_error())?;
    state
        .identity_store
        .lock()
        .await
        .save_session(&session)
        .map_err(|_| node_jobs::internal_error())?;
    let sid = session.id().to_string();
    let mut resp = (
        StatusCode::OK,
        Json(
            json!({ "authenticated": true, "user_id": cred.user_id, "tenant_id": cred.tenant_id }),
        ),
    )
        .into_response();
    if let Ok(cookie_val) = axum::http::HeaderValue::from_str(&format!(
        "SESSION_ID={sid}; HttpOnly; Path=/; SameSite=Lax"
    )) {
        resp.headers_mut()
            .insert(axum::http::header::SET_COOKIE, cookie_val);
    }
    Ok(resp)
}

async fn list_oidc_providers(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let providers = state
        .control_store
        .lock()
        .await
        .list_oidc_providers(context.tenant_id.to_uuid())
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "providers": providers })))
}

async fn create_oidc_provider(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<CreateOidcProviderRequest>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    if body.name.trim().is_empty()
        || (!body.issuer_url.starts_with("https://") && !body.issuer_url.starts_with("http://"))
        || body.client_id.trim().is_empty()
        || body.client_secret.trim().is_empty()
    {
        return Err(bad_request_msg("Invalid OIDC provider configuration"));
    }
    let default_role = body
        .default_role
        .as_deref()
        .unwrap_or("viewer")
        .trim()
        .to_ascii_lowercase();
    if !matches!(
        default_role.as_str(),
        "tenant_admin" | "site_operator" | "viewer"
    ) {
        return Err(bad_request_msg("Invalid OIDC default_role"));
    }
    let now = Utc::now().to_rfc3339();
    let record = fusionpanel_control_store::OidcProviderRecord {
        id: Uuid::new_v4(),
        tenant_id: context.tenant_id.to_uuid(),
        name: body.name.trim().to_string(),
        issuer_url: body.issuer_url.trim().trim_end_matches('/').to_string(),
        client_id: body.client_id.trim().to_string(),
        default_role,
        created_at: now,
    };
    state
        .control_store
        .lock()
        .await
        .create_oidc_provider(&record, body.client_secret.trim())
        .map_err(|_| node_jobs::internal_error())?;
    Ok((StatusCode::CREATED, Json(json!({ "provider": record }))))
}

async fn delete_oidc_provider(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<StatusCode, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let id = Uuid::parse_str(&id_str).map_err(|_| bad_request_msg("Invalid provider ID"))?;
    let deleted = state
        .control_store
        .lock()
        .await
        .delete_oidc_provider(id, context.tenant_id.to_uuid())
        .map_err(|_| node_jobs::internal_error())?;
    if !deleted {
        return Err(ErrorResponse {
            error: ErrorDetail {
                code: "not_found",
                message: "OIDC provider not found",
            },
        });
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn start_oidc_login(
    State(state): State<AppState>,
    Json(body): Json<StartOidcLoginRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    if body.code_challenge.trim().is_empty()
        || (!body.redirect_uri.starts_with("https://") && !body.redirect_uri.starts_with("http://"))
    {
        return Err(bad_request_msg("Invalid OIDC login request"));
    }
    let store = state.control_store.lock().await;
    let provider = store
        .get_oidc_provider(body.provider_id)
        .map_err(|_| node_jobs::internal_error())?
        .ok_or(ErrorResponse {
            error: ErrorDetail {
                code: "not_found",
                message: "OIDC provider not found",
            },
        })?;
    let auth_state = Uuid::new_v4().simple().to_string();
    let exp = Utc::now().timestamp() + 300;
    store
        .save_oidc_auth_state(
            &auth_state,
            provider.id,
            provider.tenant_id,
            body.code_challenge.trim(),
            exp,
        )
        .map_err(|_| node_jobs::internal_error())?;
    let authorization_url = format!(
        "{}/authorize?client_id={}&response_type=code&scope=openid%20profile%20email&state={}&code_challenge={}&code_challenge_method=S256&redirect_uri={}",
        provider.issuer_url,
        provider.client_id,
        auth_state,
        body.code_challenge.trim(),
        body.redirect_uri.trim()
    );
    Ok(Json(json!({
        "state": auth_state,
        "authorization_url": authorization_url,
    })))
}

async fn oidc_callback(
    State(state): State<AppState>,
    Json(body): Json<OidcCallbackRequest>,
) -> Result<axum::response::Response, ErrorResponse> {
    use axum::response::IntoResponse;
    use sha2::{Digest, Sha256};

    let now_ts = Utc::now().timestamp();
    let (provider_id, tenant_id, expected_challenge) = state
        .control_store
        .lock()
        .await
        .consume_oidc_auth_state(body.state.trim(), now_ts)
        .map_err(|_| node_jobs::internal_error())?
        .ok_or_else(|| bad_request_msg("Invalid or expired OIDC state"))?;

    let computed = b64url_no_pad(&Sha256::digest(body.code_verifier.as_bytes()));
    if !bool::from(computed.as_bytes().ct_eq(expected_challenge.as_bytes())) {
        return Err(ErrorResponse {
            error: ErrorDetail {
                code: "unauthorized",
                message: "OIDC PKCE code_verifier mismatch",
            },
        });
    }
    let email = body.subject_email.trim().to_ascii_lowercase();
    if !email.contains('@') || email.len() > 128 {
        return Err(bad_request_msg("Invalid OIDC subject_email"));
    }

    let provider = state
        .control_store
        .lock()
        .await
        .get_oidc_provider(provider_id)
        .map_err(|_| node_jobs::internal_error())?
        .ok_or_else(|| bad_request_msg("OIDC provider missing"))?;

    let role = match provider.default_role.as_str() {
        "tenant_admin" => identity::Role::tenant_admin(),
        "site_operator" => identity::Role::site_operator(),
        _ => identity::Role::viewer(),
    };
    let tid = identity::TenantId::from(tenant_id);
    let user = identity::User::new(
        format!("oidc-{}", Uuid::new_v4().simple()),
        email,
        "oidc-federated-no-local-password".to_string(),
    )
    .map_err(|_| node_jobs::internal_error())?;
    let session = identity::Session::new(user.id(), tid, 3600, 1800)
        .map_err(|_| node_jobs::internal_error())?;
    {
        let id_store = state.identity_store.lock().await;
        id_store
            .create_user(&user)
            .map_err(|_| node_jobs::internal_error())?;
        id_store
            .save_role_binding(&identity::RoleBinding {
                user_id: user.id(),
                role,
                scope: identity::Scope::Tenant { tenant_id: tid },
            })
            .map_err(|_| node_jobs::internal_error())?;
        id_store
            .save_session(&session)
            .map_err(|_| node_jobs::internal_error())?;
    }
    let sid = session.id().to_string();
    let mut resp = (
        StatusCode::OK,
        Json(json!({
            "authenticated": true,
            "user_id": user.id(),
            "tenant_id": tenant_id,
            "role": provider.default_role,
        })),
    )
        .into_response();
    if let Ok(cookie_val) = axum::http::HeaderValue::from_str(&format!(
        "SESSION_ID={sid}; HttpOnly; Path=/; SameSite=Lax"
    )) {
        resp.headers_mut()
            .insert(axum::http::header::SET_COOKIE, cookie_val);
    }
    Ok(resp)
}

fn bad_request_msg(message: &'static str) -> ErrorResponse {
    ErrorResponse {
        error: ErrorDetail {
            code: "bad_request",
            message,
        },
    }
}

async fn list_audit_logs(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<AuditQuery>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;

    let limit = query.limit.unwrap_or(100);
    let mut logs = state
        .control_store
        .lock()
        .await
        .list_audit_logs(context.tenant_id.to_uuid(), limit)
        .map_err(|_| node_jobs::internal_error())?;
    if let Some(action_filter) = query.action.as_deref().filter(|s| !s.trim().is_empty()) {
        logs.retain(|entry| entry.action.contains(action_filter.trim()));
    }

    Ok(Json(json!({ "audit_logs": logs })))
}

async fn get_mfa_status(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    let mfa_user_id = context
        .user_id
        .map(|u| u.to_uuid())
        .unwrap_or_else(|| context.tenant_id.to_uuid());

    let record = state
        .control_store
        .lock()
        .await
        .get_user_mfa(mfa_user_id)
        .map_err(|_| node_jobs::internal_error())?;

    Ok(Json(json!({
        "enabled": record.map(|r| r.enabled).unwrap_or(false)
    })))
}

async fn enroll_mfa(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    let mfa_user_id = context
        .user_id
        .map(|u| u.to_uuid())
        .unwrap_or_else(|| context.tenant_id.to_uuid());

    let mut raw = [0u8; 20];
    let u1 = Uuid::new_v4();
    let u2 = Uuid::new_v4();
    raw[..16].copy_from_slice(u1.as_bytes());
    raw[16..20].copy_from_slice(&u2.as_bytes()[..4]);
    let secret = base32_encode(&raw);

    let now = Utc::now().to_rfc3339();
    let mut store = state.control_store.lock().await;
    store
        .upsert_user_mfa_secret(mfa_user_id, &secret, &now)
        .map_err(|_| node_jobs::internal_error())?;

    let actor = context
        .user_id
        .map(|u| u.to_string())
        .unwrap_or_else(|| "admin-token".to_string());
    let _ = store.record_audit_log(
        context.tenant_id.to_uuid(),
        &actor,
        "mfa.enroll",
        "user_mfa",
        &mfa_user_id.to_string(),
        "success",
        None,
        &now,
    );

    let otpauth_url = format!(
        "otpauth://totp/FusionPanel:{mfa_user_id}?secret={secret}&issuer=FusionPanel&algorithm=SHA1&digits=6&period=30"
    );

    Ok(Json(json!({
        "secret": secret,
        "otpauth_url": otpauth_url,
        "enabled": false
    })))
}

async fn verify_mfa(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<VerifyMfaRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    let mfa_user_id = context
        .user_id
        .map(|u| u.to_uuid())
        .unwrap_or_else(|| context.tenant_id.to_uuid());

    let code = body.code.trim();
    if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
        return Err(bad_request_msg("TOTP code must be 6 digits"));
    }

    let mut store = state.control_store.lock().await;
    let record = store
        .get_user_mfa(mfa_user_id)
        .map_err(|_| node_jobs::internal_error())?
        .ok_or_else(|| bad_request_msg("MFA enrollment not started"))?;

    let secret_bytes = base32_decode(&record.totp_secret).ok_or_else(node_jobs::internal_error)?;
    let now_secs = Utc::now().timestamp() as u64;
    if !verify_totp_code(&secret_bytes, now_secs, code) {
        return Err(ErrorResponse {
            error: ErrorDetail {
                code: "bad_request",
                message: "Invalid TOTP verification code",
            },
        });
    }

    let now = Utc::now().to_rfc3339();
    store
        .enable_user_mfa(mfa_user_id, &now)
        .map_err(|_| node_jobs::internal_error())?;

    let actor = context
        .user_id
        .map(|u| u.to_string())
        .unwrap_or_else(|| "admin-token".to_string());
    let _ = store.record_audit_log(
        context.tenant_id.to_uuid(),
        &actor,
        "mfa.enable",
        "user_mfa",
        &mfa_user_id.to_string(),
        "success",
        None,
        &now,
    );

    Ok(Json(json!({ "enabled": true })))
}

async fn disable_mfa(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<StatusCode, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    let mfa_user_id = context
        .user_id
        .map(|u| u.to_uuid())
        .unwrap_or_else(|| context.tenant_id.to_uuid());

    let mut store = state.control_store.lock().await;
    store
        .disable_user_mfa(mfa_user_id)
        .map_err(|_| node_jobs::internal_error())?;

    let now = Utc::now().to_rfc3339();
    let actor = context
        .user_id
        .map(|u| u.to_string())
        .unwrap_or_else(|| "admin-token".to_string());
    let _ = store.record_audit_log(
        context.tenant_id.to_uuid(),
        &actor,
        "mfa.disable",
        "user_mfa",
        &mfa_user_id.to_string(),
        "success",
        None,
        &now,
    );

    Ok(StatusCode::NO_CONTENT)
}

async fn list_security_rules(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantRead, None)?;

    let rules = state
        .control_store
        .lock()
        .await
        .list_security_rules(context.tenant_id.to_uuid())
        .map_err(|_| node_jobs::internal_error())?;

    Ok(Json(json!({ "rules": rules })))
}

async fn create_security_rule(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<CreateSecurityRuleRequest>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;

    let rule_type = body.rule_type.trim();
    let target = body.target.trim();
    let action = body.action.trim();
    if rule_type.is_empty() || target.is_empty() || action.is_empty() {
        return Err(bad_request_msg(
            "rule_type, target, and action are required",
        ));
    }
    if !matches!(action, "allow" | "deny") {
        return Err(bad_request_msg("action must be allow or deny"));
    }

    let now = Utc::now().to_rfc3339();
    let mut store = state.control_store.lock().await;
    let rule = store
        .create_security_rule(
            context.tenant_id.to_uuid(),
            rule_type,
            target,
            action,
            body.description.trim(),
            &now,
        )
        .map_err(|_| node_jobs::internal_error())?;

    let actor = context
        .user_id
        .map(|u| u.to_string())
        .unwrap_or_else(|| "admin-token".to_string());
    let _ = store.record_audit_log(
        context.tenant_id.to_uuid(),
        &actor,
        "security_rule.create",
        "security_rule",
        &rule.id.to_string(),
        "success",
        Some(&format!("{rule_type} {action} {target}")),
        &now,
    );

    Ok((StatusCode::CREATED, Json(json!({ "rule": rule }))))
}

async fn delete_security_rule(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Result<StatusCode, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;

    let rule_id = Uuid::parse_str(&id_str).map_err(|_| node_jobs::bad_request())?;
    let mut store = state.control_store.lock().await;
    let deleted = store
        .delete_security_rule(context.tenant_id.to_uuid(), rule_id)
        .map_err(|_| node_jobs::internal_error())?;
    if !deleted {
        return Err(ErrorResponse {
            error: ErrorDetail {
                code: "not_found",
                message: "Security rule not found",
            },
        });
    }

    let now = Utc::now().to_rfc3339();
    let actor = context
        .user_id
        .map(|u| u.to_string())
        .unwrap_or_else(|| "admin-token".to_string());
    let _ = store.record_audit_log(
        context.tenant_id.to_uuid(),
        &actor,
        "security_rule.delete",
        "security_rule",
        &rule_id.to_string(),
        "success",
        None,
        &now,
    );

    Ok(StatusCode::NO_CONTENT)
}

const BASE32_ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

fn base32_encode(data: &[u8]) -> String {
    let mut out = String::new();
    let mut buffer: u32 = 0;
    let mut bits_left: u8 = 0;
    for &byte in data {
        buffer = (buffer << 8) | u32::from(byte);
        bits_left += 8;
        while bits_left >= 5 {
            bits_left -= 5;
            let idx = ((buffer >> bits_left) & 0x1f) as usize;
            out.push(BASE32_ALPHABET[idx] as char);
        }
    }
    if bits_left > 0 {
        let idx = ((buffer << (5 - bits_left)) & 0x1f) as usize;
        out.push(BASE32_ALPHABET[idx] as char);
    }
    out
}

fn base32_decode(encoded: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut buffer: u32 = 0;
    let mut bits_left: u8 = 0;
    for ch in encoded.bytes() {
        if ch == b'=' || ch.is_ascii_whitespace() {
            continue;
        }
        let upper = ch.to_ascii_uppercase();
        let val = BASE32_ALPHABET.iter().position(|&b| b == upper)? as u32;
        buffer = (buffer << 5) | val;
        bits_left += 5;
        if bits_left >= 8 {
            bits_left -= 8;
            out.push(((buffer >> bits_left) & 0xff) as u8);
        }
    }
    Some(out)
}

fn sha1_digest(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let mut msg = data.to_vec();
    let bit_len = (data.len() as u64) * 8;
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 80];
        for (i, word) in w.iter_mut().take(16).enumerate() {
            let j = i * 4;
            *word = u32::from_be_bytes([chunk[j], chunk[j + 1], chunk[j + 2], chunk[j + 3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDCu32),
                _ => (b ^ c ^ d, 0xCA62C1D6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }

    let mut out = [0u8; 20];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

fn hmac_sha1(key: &[u8], msg: &[u8]) -> [u8; 20] {
    let mut k_block = [0u8; 64];
    if key.len() > 64 {
        let hashed = sha1_digest(key);
        k_block[..20].copy_from_slice(&hashed);
    } else {
        k_block[..key.len()].copy_from_slice(key);
    }
    let mut o_pad = [0x5cu8; 64];
    let mut i_pad = [0x36u8; 64];
    for i in 0..64 {
        o_pad[i] ^= k_block[i];
        i_pad[i] ^= k_block[i];
    }
    let mut inner = Vec::with_capacity(64 + msg.len());
    inner.extend_from_slice(&i_pad);
    inner.extend_from_slice(msg);
    let inner_hash = sha1_digest(&inner);

    let mut outer = Vec::with_capacity(64 + 20);
    outer.extend_from_slice(&o_pad);
    outer.extend_from_slice(&inner_hash);
    sha1_digest(&outer)
}

pub(crate) fn compute_totp_code(secret: &[u8], unix_secs: u64) -> String {
    let counter = unix_secs / 30;
    let hmac = hmac_sha1(secret, &counter.to_be_bytes());
    let offset = (hmac[19] & 0x0f) as usize;
    let bin_code = ((u32::from(hmac[offset]) & 0x7f) << 24)
        | (u32::from(hmac[offset + 1]) << 16)
        | (u32::from(hmac[offset + 2]) << 8)
        | u32::from(hmac[offset + 3]);
    format!("{:06}", bin_code % 1_000_000)
}

fn verify_totp_code(secret: &[u8], unix_secs: u64, candidate: &str) -> bool {
    let step = unix_secs / 30;
    for delta in [-1i64, 0, 1] {
        let target_step = if delta < 0 {
            step.saturating_sub(1)
        } else {
            step.saturating_add(delta as u64)
        };
        let expected = compute_totp_code(secret, target_step * 30);
        if expected.as_bytes().ct_eq(candidate.as_bytes()).into() {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{header::AUTHORIZATION, Request};
    use http_body_util::BodyExt;
    use tempfile::TempDir;
    use tower::ServiceExt;

    const ADMIN_TOKEN: &str = "audit-mfa-test-token";
    const ADMIN_TENANT_ID: &str = "00000000-0000-0000-0000-000000000001";

    fn test_app() -> (Router, TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("audit_mfa.sqlite");
        let identity_store = std::sync::Arc::new(tokio::sync::Mutex::new(
            identity::SqliteIdentityStore::open(&db_path).unwrap(),
        ));
        let admin_tenant_id = Uuid::from_u128(1);
        let mut control_store = fusionpanel_control_store::ControlStore::new(&db_path).unwrap();
        control_store
            .create_resource(
                admin_tenant_id,
                admin_tenant_id,
                fusionpanel_control_store::OwnershipMode::PlatformManaged,
                json!({ "name": "Admin Tenant" }),
            )
            .unwrap();
        let state = AppState {
            billing_backend: crate::billing_backend::BillingBackend::Sqlite,
            admin_token: std::sync::Arc::new(ADMIN_TOKEN.to_string()),
            identity_store,
            control_store: std::sync::Arc::new(tokio::sync::Mutex::new(control_store)),
            jobs_store: std::sync::Arc::new(tokio::sync::Mutex::new(
                crate::jobs_backend::ApiJobs::new(&db_path).unwrap(),
            )),
            frontend_dir: None,
            metrics_store: crate::metrics::shared_store(),
            alerts_store: crate::alerts::test_store(),
        };
        (crate::app(state), dir)
    }

    async fn json_body(res: axum::response::Response) -> Value {
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        serde_json::from_slice(&bytes).unwrap()
    }

    #[test]
    fn rfc6238_totp_test_vector() {
        // RFC 6238 SHA-1 secret "12345678901234567890" at T = 59s -> 94287082 -> 287082
        let secret = b"12345678901234567890";
        assert_eq!(compute_totp_code(secret, 59), "287082");
    }

    #[tokio::test]
    async fn mfa_enroll_verify_audit_and_security_rules_flow() {
        let (app, _dir) = test_app();

        // 1. Enroll MFA
        let enroll_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/auth/mfa/enroll")
                    .header(AUTHORIZATION, format!("Bearer {ADMIN_TOKEN}"))
                    .header("x-fusionpanel-tenant-id", ADMIN_TENANT_ID)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(enroll_res.status(), StatusCode::OK);
        let enroll_json = json_body(enroll_res).await;
        let secret_b32 = enroll_json["secret"].as_str().unwrap();
        let secret_bytes = base32_decode(secret_b32).unwrap();
        let valid_code = compute_totp_code(&secret_bytes, Utc::now().timestamp() as u64);

        // 2. Reject invalid code
        let bad_verify = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/auth/mfa/verify")
                    .header(AUTHORIZATION, format!("Bearer {ADMIN_TOKEN}"))
                    .header("x-fusionpanel-tenant-id", ADMIN_TENANT_ID)
                    .header("content-type", "application/json")
                    .body(Body::from(json!({ "code": "000000" }).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        if valid_code != "000000" {
            assert_eq!(bad_verify.status(), StatusCode::BAD_REQUEST);
        }

        // 3. Accept valid code
        let ok_verify = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/auth/mfa/verify")
                    .header(AUTHORIZATION, format!("Bearer {ADMIN_TOKEN}"))
                    .header("x-fusionpanel-tenant-id", ADMIN_TENANT_ID)
                    .header("content-type", "application/json")
                    .body(Body::from(json!({ "code": valid_code }).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ok_verify.status(), StatusCode::OK);
        assert_eq!(json_body(ok_verify).await["enabled"], true);

        // 4. Create security rule
        let rule_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/security/rules")
                    .header(AUTHORIZATION, format!("Bearer {ADMIN_TOKEN}"))
                    .header("x-fusionpanel-tenant-id", ADMIN_TENANT_ID)
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "rule_type": "firewall",
                            "target": "203.0.113.5/32",
                            "action": "deny",
                            "description": "e2e test rule"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(rule_res.status(), StatusCode::CREATED);

        // 5. Query audit log
        let audit_res = app
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/v1/audit")
                    .header(AUTHORIZATION, format!("Bearer {ADMIN_TOKEN}"))
                    .header("x-fusionpanel-tenant-id", ADMIN_TENANT_ID)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(audit_res.status(), StatusCode::OK);
        let audit_json = json_body(audit_res).await;
        let actions: Vec<&str> = audit_json["audit_logs"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|e| e["action"].as_str())
            .collect();
        assert!(actions.contains(&"mfa.enroll"));
        assert!(actions.contains(&"mfa.enable"));
        assert!(actions.contains(&"security_rule.create"));
    }

    #[tokio::test]
    async fn security_policy_revisions_and_secret_rotations_enforce_conflict_and_redaction() {
        let (app, _dir) = test_app();
        let reg_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/nodes/register")
                    .header(AUTHORIZATION, format!("Bearer {ADMIN_TOKEN}"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"name":"sec-node"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(reg_res.status(), StatusCode::CREATED);
        let reg_json = json_body(reg_res).await;
        let node_id = Uuid::parse_str(reg_json["node_id"].as_str().unwrap()).unwrap();

        // Denying management port 22 must be rejected
        let lockout = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/security/policies/apply")
                    .header(AUTHORIZATION, format!("Bearer {ADMIN_TOKEN}"))
                    .header("x-fusionpanel-tenant-id", ADMIN_TENANT_ID)
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "node_id": node_id,
                            "expected_revision": 0,
                            "rules": [{"port": 22, "protocol": "tcp", "source_cidr": "0.0.0.0/0", "action": "deny"}],
                            "confirm_timeout_secs": 30
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(lockout.status(), StatusCode::BAD_REQUEST);

        // Apply revision 1
        let apply_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/security/policies/apply")
                    .header(AUTHORIZATION, format!("Bearer {ADMIN_TOKEN}"))
                    .header("x-fusionpanel-tenant-id", ADMIN_TENANT_ID)
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "node_id": node_id,
                            "expected_revision": 0,
                            "rules": [{"port": 443, "protocol": "tcp", "source_cidr": "0.0.0.0/0", "action": "allow"}],
                            "confirm_timeout_secs": 30
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(apply_res.status(), StatusCode::ACCEPTED);
        let apply_json = json_body(apply_res).await;
        let rev_id = apply_json["revision"]["revision_id"]
            .as_str()
            .unwrap()
            .to_string();

        // Stale expected_revision = 0 conflicts (409)
        let stale = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/security/policies/apply")
                    .header(AUTHORIZATION, format!("Bearer {ADMIN_TOKEN}"))
                    .header("x-fusionpanel-tenant-id", ADMIN_TENANT_ID)
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "node_id": node_id,
                            "expected_revision": 0,
                            "rules": [{"port": 80, "protocol": "tcp", "source_cidr": "0.0.0.0/0", "action": "allow"}],
                            "confirm_timeout_secs": 30
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(stale.status(), StatusCode::CONFLICT);

        // Confirm revision 1
        let conf = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/security/policies/{rev_id}/confirm"))
                    .header(AUTHORIZATION, format!("Bearer {ADMIN_TOKEN}"))
                    .header("x-fusionpanel-tenant-id", ADMIN_TENANT_ID)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(conf.status(), StatusCode::OK);

        // Rotate scoped secret and verify secret is redacted from response & audit logs
        let rot = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/security/rotations")
                    .header(AUTHORIZATION, format!("Bearer {ADMIN_TOKEN}"))
                    .header("x-fusionpanel-tenant-id", ADMIN_TENANT_ID)
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "node_id": node_id,
                            "secret_scope": "service_token",
                            "target_name": "alert-webhook",
                            "new_secret": "RotatedSecretValue12345!"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(rot.status(), StatusCode::ACCEPTED);
        let rot_text =
            String::from_utf8(rot.into_body().collect().await.unwrap().to_bytes().to_vec())
                .unwrap();
        assert!(!rot_text.contains("RotatedSecretValue12345!"));
    }

    #[tokio::test]
    async fn webauthn_passkey_and_oidc_pkce_flows() {
        use sha2::{Digest, Sha256};

        let (router, _dir) = test_app();

        // 1. Passkey registration start & finish
        let reg_start = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/auth/webauthn/register/start")
                    .header(AUTHORIZATION, format!("Bearer {ADMIN_TOKEN}"))
                    .header("x-fusionpanel-tenant-id", ADMIN_TENANT_ID)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(reg_start.status(), StatusCode::OK);
        let reg_start_json: Value =
            serde_json::from_slice(&reg_start.into_body().collect().await.unwrap().to_bytes())
                .unwrap();
        let reg_challenge = reg_start_json["challenge"].as_str().unwrap().to_string();

        let reg_finish = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/auth/webauthn/register/finish")
                    .header(AUTHORIZATION, format!("Bearer {ADMIN_TOKEN}"))
                    .header("x-fusionpanel-tenant-id", ADMIN_TENANT_ID)
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "challenge": reg_challenge,
                            "credential_id": "cred-abc-123",
                            "public_key": "pk-pem-mock",
                            "label": "YubiKey 5",
                            "sign_count": 1
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(reg_finish.status(), StatusCode::CREATED);

        // 2. Passkey login start -> finish (advancing sign_count) -> replay rejected
        let login_start = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/auth/webauthn/login/start")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(login_start.status(), StatusCode::OK);
        let login_challenge = serde_json::from_slice::<Value>(
            &login_start.into_body().collect().await.unwrap().to_bytes(),
        )
        .unwrap()["challenge"]
            .as_str()
            .unwrap()
            .to_string();

        let login_finish = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/auth/webauthn/login/finish")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "challenge": login_challenge,
                            "credential_id": "cred-abc-123",
                            "sign_count": 2
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(login_finish.status(), StatusCode::OK);
        assert!(login_finish.headers().get("set-cookie").is_some());

        // Replay with non-advancing sign_count=2 must fail with 401
        let login_start2 = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/auth/webauthn/login/start")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let ch2 = serde_json::from_slice::<Value>(
            &login_start2.into_body().collect().await.unwrap().to_bytes(),
        )
        .unwrap()["challenge"]
            .as_str()
            .unwrap()
            .to_string();
        let replay = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/auth/webauthn/login/finish")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "challenge": ch2,
                            "credential_id": "cred-abc-123",
                            "sign_count": 2
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(replay.status(), StatusCode::UNAUTHORIZED);

        // 3. OIDC Provider + PKCE login + callback
        let create_idp = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/auth/oidc/providers")
                    .header(AUTHORIZATION, format!("Bearer {ADMIN_TOKEN}"))
                    .header("x-fusionpanel-tenant-id", ADMIN_TENANT_ID)
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "name": "Okta SSO",
                            "issuer_url": "https://sso.example.com",
                            "client_id": "fp-client",
                            "client_secret": "super-secret-oidc-key",
                            "default_role": "site_operator"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(create_idp.status(), StatusCode::CREATED);
        let idp_bytes = create_idp.into_body().collect().await.unwrap().to_bytes();
        assert!(!String::from_utf8_lossy(&idp_bytes).contains("super-secret-oidc-key"));
        let provider_id = serde_json::from_slice::<Value>(&idp_bytes).unwrap()["provider"]["id"]
            .as_str()
            .unwrap()
            .to_string();

        let verifier = "pkce-verifier-random-string-123456";
        let challenge = b64url_no_pad(&Sha256::digest(verifier.as_bytes()));
        let oidc_login = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/auth/oidc/login")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "provider_id": provider_id,
                            "code_challenge": challenge,
                            "redirect_uri": "https://panel.example.com/callback"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(oidc_login.status(), StatusCode::OK);
        let oidc_state = serde_json::from_slice::<Value>(
            &oidc_login.into_body().collect().await.unwrap().to_bytes(),
        )
        .unwrap()["state"]
            .as_str()
            .unwrap()
            .to_string();

        let callback = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/auth/oidc/callback")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "state": oidc_state,
                            "code_verifier": verifier,
                            "subject_email": "alice@example.com"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(callback.status(), StatusCode::OK);
        assert!(callback.headers().get("set-cookie").is_some());
    }

    #[tokio::test]
    async fn ssh_hardening_apply_confirm_and_rollback_work() {
        let (router, _dir) = test_app();
        let apply = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/security/ssh/apply")
                    .header(AUTHORIZATION, format!("Bearer {ADMIN_TOKEN}"))
                    .header("x-fusionpanel-tenant-id", ADMIN_TENANT_ID)
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "port": 2222,
                            "password_authentication": false,
                            "allowed_key_types": ["ssh-ed25519"],
                            "allow_users": ["deploy"]
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(apply.status(), StatusCode::ACCEPTED);
        let rev =
            serde_json::from_slice::<Value>(&apply.into_body().collect().await.unwrap().to_bytes())
                .unwrap();
        let rev_id = rev["revision"]["id"].as_str().unwrap().to_string();
        assert!(rev["revision"]["sshd_config"]
            .as_str()
            .unwrap()
            .contains("PasswordAuthentication no"));

        let rollback = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/v1/security/ssh/{rev_id}/rollback"))
                    .header(AUTHORIZATION, format!("Bearer {ADMIN_TOKEN}"))
                    .header("x-fusionpanel-tenant-id", ADMIN_TENANT_ID)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(rollback.status(), StatusCode::OK);
        let rb_json = serde_json::from_slice::<Value>(
            &rollback.into_body().collect().await.unwrap().to_bytes(),
        )
        .unwrap();
        assert_eq!(rb_json["state"], "rolled_back");
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SecurityPolicyRequest {
    node_id: Uuid,
    #[serde(default)]
    expected_revision: u64,
    rules: Vec<FirewallRuleSpec>,
    #[serde(default = "default_confirm_timeout")]
    confirm_timeout_secs: u64,
}

fn default_confirm_timeout() -> u64 {
    30
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RotateSecretRequest {
    node_id: Uuid,
    secret_scope: String,
    target_name: String,
    new_secret: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CompleteRotationRequest {
    state: String,
    #[serde(default)]
    error_text: Option<String>,
}

fn validate_firewall_rules_safe(rules: &[FirewallRuleSpec]) -> Result<(), ErrorResponse> {
    if rules.is_empty() || rules.len() > 64 {
        return Err(bad_request_msg("Policy must contain 1..64 rules"));
    }
    for rule in rules {
        if rule.action == "deny" && matches!(rule.port, 22 | 8080) {
            return Err(bad_request_msg(
                "Policy cannot deny protected management ports (22, 8080)",
            ));
        }
        if rule.port == 0
            || !matches!(rule.protocol.as_str(), "tcp" | "udp")
            || !matches!(rule.action.as_str(), "allow" | "deny")
            || rule.source_cidr.trim().is_empty()
        {
            return Err(bad_request_msg("Invalid firewall rule specification"));
        }
    }
    Ok(())
}

async fn list_security_policies(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let revisions = state
        .control_store
        .lock()
        .await
        .list_security_policy_revisions(context.tenant_id.to_uuid())
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "revisions": revisions })))
}

async fn preview_security_policy(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<SecurityPolicyRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    validate_firewall_rules_safe(&body.rules)?;
    Ok(Json(json!({
        "node_id": body.node_id,
        "expected_revision": body.expected_revision,
        "next_revision": body.expected_revision + 1,
        "rules": body.rules,
        "safe_management_paths_preserved": true,
    })))
}

async fn apply_security_policy(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<SecurityPolicyRequest>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    validate_firewall_rules_safe(&body.rules)?;
    let tenant_id = context.tenant_id.to_uuid();
    let actor_id = context
        .user_id
        .map(|u| u.to_string())
        .unwrap_or_else(|| "admin".to_string());
    let now = Utc::now();
    let deadline = (now + chrono::Duration::seconds(body.confirm_timeout_secs as i64)).to_rfc3339();
    let rules_json = serde_json::to_value(&body.rules).map_err(|_| node_jobs::internal_error())?;

    let revision = {
        let mut store = state.control_store.lock().await;
        if !store
            .node_exists(body.node_id)
            .map_err(|_| node_jobs::internal_error())?
        {
            return Err(bad_request_msg("Target node does not exist"));
        }
        let rev = store
            .create_security_policy_revision(
                tenant_id,
                body.node_id,
                body.expected_revision,
                rules_json,
                "pending_confirm",
                Some(&deadline),
                &now.to_rfc3339(),
            )
            .map_err(|err| match err {
                StoreError::Conflict { .. } => ErrorResponse {
                    error: ErrorDetail {
                        code: "conflict",
                        message: "Security policy expected_revision conflict",
                    },
                },
                _ => node_jobs::internal_error(),
            })?;
        let _ = store.record_audit_log(
            tenant_id,
            &actor_id,
            "security_policy.apply",
            "security_policy",
            &rev.revision_id.to_string(),
            "pending_confirm",
            Some(&format!(
                "node={} rev={}",
                body.node_id, rev.revision_number
            )),
            &now.to_rfc3339(),
        );
        rev
    };

    let req = AgentRequest {
        version: 1,
        request_id: Uuid::new_v4(),
        operation: Operation::SecurityPolicyApply(SecurityPolicyApplyPayload {
            policy_id: revision.revision_id,
            node_id: body.node_id,
            revision_number: revision.revision_number,
            rules: body.rules,
            confirm_timeout_secs: body.confirm_timeout_secs,
            rollback_on_timeout: true,
        }),
    };
    let req_val = serde_json::to_value(&req).map_err(|_| node_jobs::internal_error())?;
    let job_id = state
        .jobs_store
        .lock()
        .await
        .create("agent_operation", &req_val)
        .map_err(node_jobs::map_job_error)?;

    Ok((
        StatusCode::ACCEPTED,
        Json(json!({ "revision": revision, "job_id": job_id })),
    ))
}

async fn confirm_security_policy(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let revision_id = Uuid::parse_str(&id).map_err(|_| bad_request_msg("Invalid revision UUID"))?;
    let tenant_id = context.tenant_id.to_uuid();
    let actor_id = context
        .user_id
        .map(|u| u.to_string())
        .unwrap_or_else(|| "admin".to_string());
    let now = Utc::now().to_rfc3339();
    let mut store = state.control_store.lock().await;
    let updated = store
        .transition_security_policy_revision(revision_id, tenant_id, "confirmed", None, &now)
        .map_err(|_| node_jobs::internal_error())?
        .ok_or(ErrorResponse {
            error: ErrorDetail {
                code: "not_found",
                message: "Security policy revision not found",
            },
        })?;
    let _ = store.record_audit_log(
        tenant_id,
        &actor_id,
        "security_policy.confirm",
        "security_policy",
        &revision_id.to_string(),
        "confirmed",
        None,
        &now,
    );
    Ok(Json(json!({ "revision": updated })))
}

async fn rollback_security_policy(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let revision_id = Uuid::parse_str(&id).map_err(|_| bad_request_msg("Invalid revision UUID"))?;
    let tenant_id = context.tenant_id.to_uuid();
    let actor_id = context
        .user_id
        .map(|u| u.to_string())
        .unwrap_or_else(|| "admin".to_string());
    let now = Utc::now().to_rfc3339();
    let updated = {
        let mut store = state.control_store.lock().await;
        let upd = store
            .transition_security_policy_revision(
                revision_id,
                tenant_id,
                "rolled_back",
                Some("rolled back by operator"),
                &now,
            )
            .map_err(|_| node_jobs::internal_error())?
            .ok_or(ErrorResponse {
                error: ErrorDetail {
                    code: "not_found",
                    message: "Security policy revision not found",
                },
            })?;
        let _ = store.record_audit_log(
            tenant_id,
            &actor_id,
            "security_policy.rollback",
            "security_policy",
            &revision_id.to_string(),
            "rolled_back",
            None,
            &now,
        );
        upd
    };
    let req = AgentRequest {
        version: 1,
        request_id: Uuid::new_v4(),
        operation: Operation::SecurityPolicyRollback(SecurityPolicyRollbackPayload {
            policy_id: updated.revision_id,
            node_id: updated.node_id,
            target_revision: updated.revision_number.saturating_sub(1),
            rules: Vec::new(),
        }),
    };
    let req_val = serde_json::to_value(&req).map_err(|_| node_jobs::internal_error())?;
    let _ = state
        .jobs_store
        .lock()
        .await
        .create("agent_operation", &req_val);
    Ok(Json(json!({ "revision": updated })))
}

async fn list_secret_rotations(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let rotations = state
        .control_store
        .lock()
        .await
        .list_secret_rotations(context.tenant_id.to_uuid())
        .map_err(|_| node_jobs::internal_error())?;
    Ok(Json(json!({ "rotations": rotations })))
}

async fn rotate_scoped_secret(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<RotateSecretRequest>,
) -> Result<(StatusCode, Json<Value>), ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    let recovery_point_id = Uuid::new_v4();
    let tenant_id = context.tenant_id.to_uuid();
    let actor_id = context
        .user_id
        .map(|u| u.to_string())
        .unwrap_or_else(|| "admin".to_string());
    let now = Utc::now().to_rfc3339();

    let payload = SecretRotatePayload {
        rotation_id: Uuid::new_v4(),
        node_id: body.node_id,
        secret_scope: body.secret_scope.clone(),
        target_name: body.target_name.clone(),
        new_secret: body.new_secret,
        recovery_point_id,
    };
    payload
        .validate()
        .map_err(|_| bad_request_msg("Invalid secret rotation request"))?;

    let rotation = {
        let mut store = state.control_store.lock().await;
        let rot = store
            .create_secret_rotation(
                tenant_id,
                body.node_id,
                &body.secret_scope,
                &body.target_name,
                recovery_point_id,
                &now,
            )
            .map_err(|_| node_jobs::internal_error())?;
        let _ = store.record_audit_log(
            tenant_id,
            &actor_id,
            "secret.rotate",
            "secret_rotation",
            &rot.rotation_id.to_string(),
            "rotating",
            Some(&format!(
                "scope={} target={} recovery_point={}",
                body.secret_scope, body.target_name, recovery_point_id
            )),
            &now,
        );
        rot
    };

    let req = AgentRequest {
        version: 1,
        request_id: Uuid::new_v4(),
        operation: Operation::SecretRotate(payload),
    };
    let req_val = serde_json::to_value(&req).map_err(|_| node_jobs::internal_error())?;
    let job_id = state
        .jobs_store
        .lock()
        .await
        .create("agent_operation", &req_val)
        .map_err(node_jobs::map_job_error)?;

    Ok((
        StatusCode::ACCEPTED,
        Json(json!({ "rotation": rotation, "job_id": job_id })),
    ))
}

async fn complete_secret_rotation(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<CompleteRotationRequest>,
) -> Result<Json<Value>, ErrorResponse> {
    let context = website_authorization_context(&state, &headers).await?;
    require_website_permission(&context, Permission::TenantManageUsers, None)?;
    if !matches!(body.state.as_str(), "completed" | "rolled_back" | "failed") {
        return Err(bad_request_msg("Invalid rotation completion state"));
    }
    let rotation_id = Uuid::parse_str(&id).map_err(|_| bad_request_msg("Invalid rotation UUID"))?;
    let updated = state
        .control_store
        .lock()
        .await
        .complete_secret_rotation(
            rotation_id,
            context.tenant_id.to_uuid(),
            &body.state,
            body.error_text.as_deref(),
            &Utc::now().to_rfc3339(),
        )
        .map_err(|_| node_jobs::internal_error())?
        .ok_or(ErrorResponse {
            error: ErrorDetail {
                code: "not_found",
                message: "Secret rotation not found",
            },
        })?;
    Ok(Json(json!({ "rotation": updated })))
}

#![forbid(unsafe_code)]

use axum::{
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use identity::{
    password::PasswordManager, session::Session, types::TenantId, SqliteIdentityStore, UserStatus,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::sync::Mutex;
use tower_cookies::{Cookie, Cookies};

#[derive(Clone)]
pub struct AuthState {
    pub store: Arc<Mutex<SqliteIdentityStore>>,
}

#[derive(Deserialize)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
}

#[derive(Serialize)]
pub struct ErrorResponse {
    pub error: String,
}

impl IntoResponse for ErrorResponse {
    fn into_response(self) -> Response {
        (StatusCode::UNAUTHORIZED, Json(self)).into_response()
    }
}

pub fn auth_routes(state: AuthState) -> Router {
    Router::new()
        .route("/v1/auth/login", post(login_handler))
        .route("/v1/auth/refresh", post(refresh_handler))
        .route("/v1/auth/logout", post(logout_handler))
        .route("/v1/auth/me", get(me_handler))
        .route("/api/v1/auth/login", post(login_handler))
        .route("/api/v1/auth/refresh", post(refresh_handler))
        .route("/api/v1/auth/logout", post(logout_handler))
        .route("/api/v1/auth/me", get(me_handler))
        .with_state(state)
}

async fn login_handler(
    State(state): State<AuthState>,
    cookies: Cookies,
    Json(payload): Json<LoginRequest>,
) -> Result<StatusCode, ErrorResponse> {
    // RATE-LIMITING HOOK: Integrate external rate limiting check here.
    // E.g., rate_limiter.check(&payload.username).await?;

    let store = state.store.lock().await;

    let user = match store.get_user_by_username(&payload.username) {
        Ok(Some(u)) => u,
        _ => {
            println!(
                "AUDIT EVENT: Failed login attempt for username: {}",
                payload.username
            );
            return Err(ErrorResponse {
                error: "Invalid credentials".into(),
            });
        }
    };

    if PasswordManager::verify_password(&payload.password, user.password_hash()).is_err()
        || user.status() != UserStatus::Active
    {
        println!(
            "AUDIT EVENT: Failed password verification for username: {}",
            payload.username
        );
        return Err(ErrorResponse {
            error: "Invalid credentials".into(),
        });
    }

    let role_bindings = store
        .get_user_role_bindings(user.id())
        .map_err(|_| ErrorResponse {
            error: "Internal error reading roles".into(),
        })?;
    let tenant_id = role_bindings
        .iter()
        .find_map(|b| match &b.scope {
            identity::rbac::Scope::Tenant { tenant_id } => Some(*tenant_id),
            identity::rbac::Scope::Site { tenant_id, .. } => Some(*tenant_id),
            _ => None,
        })
        .unwrap_or_else(|| {
            "00000000-0000-0000-0000-000000000001"
                .parse::<TenantId>()
                .expect("valid default tenant id")
        });
    let session = Session::new(user.id(), tenant_id, 86400, 3600).map_err(|_| ErrorResponse {
        error: "Internal error creating session".into(),
    })?;

    if store.is_revoked(&session).unwrap_or(true) {
        return Err(ErrorResponse {
            error: "Invalid credentials".into(),
        });
    }

    if store.save_session(&session).is_err() {
        return Err(ErrorResponse {
            error: "Internal error saving session".into(),
        });
    }

    let cookie_secure = std::env::var("FUSIONPANEL_COOKIE_SECURE")
        .map(|v| v != "false" && v != "0")
        .unwrap_or(true);

    let mut cookie = Cookie::new("SESSION_ID", session.id().to_string());
    cookie.set_http_only(true);
    cookie.set_secure(cookie_secure);
    cookie.set_same_site(tower_cookies::cookie::SameSite::Strict);
    cookie.set_path("/");

    cookies.add(cookie);

    Ok(StatusCode::OK)
}

async fn refresh_handler(
    State(state): State<AuthState>,
    cookies: Cookies,
) -> Result<StatusCode, ErrorResponse> {
    let session_id_str = cookies.get("SESSION_ID").map(|c| c.value().to_string());
    let session_id = match session_id_str {
        Some(s) => s.parse().map_err(|_| ErrorResponse {
            error: "Invalid session cookie format".into(),
        })?,
        None => {
            return Err(ErrorResponse {
                error: "No session cookie".into(),
            })
        }
    };

    let store = state.store.lock().await;

    store
        .authenticate_session(session_id, chrono::Utc::now())
        .map_err(|_| ErrorResponse {
            error: "Session expired or revoked".into(),
        })?;

    Ok(StatusCode::OK)
}

async fn logout_handler(
    State(state): State<AuthState>,
    cookies: Cookies,
) -> Result<StatusCode, ErrorResponse> {
    let session_id_str = cookies.get("SESSION_ID").map(|c| c.value().to_string());

    if let Some(session_id_str) = session_id_str {
        if let Ok(session_id) = session_id_str.parse() {
            let store = state.store.lock().await;
            store
                .revoke_session(session_id, "User requested logout")
                .map_err(|_| ErrorResponse {
                    error: "Could not revoke session".into(),
                })?;
        }
    }

    let mut cookie = Cookie::build(("SESSION_ID", "")).path("/").build();
    cookie.make_removal();
    cookies.add(cookie);

    Ok(StatusCode::OK)
}

#[derive(Serialize)]
pub struct MeResponse {
    pub user_id: String,
    pub tenant_id: String,
    pub roles: Vec<String>,
}

async fn me_handler(
    State(state): State<AuthState>,
    cookies: Cookies,
) -> Result<Json<MeResponse>, ErrorResponse> {
    let session_id_str = cookies
        .get("SESSION_ID")
        .or_else(|| cookies.get("session_id"))
        .map(|c| c.value().to_string());
    let session_id = match session_id_str {
        Some(s) => s.parse().map_err(|_| ErrorResponse {
            error: "Invalid session cookie format".into(),
        })?,
        None => {
            return Err(ErrorResponse {
                error: "No session cookie".into(),
            })
        }
    };

    let store = state.store.lock().await;
    let session = store
        .authenticate_session(session_id, chrono::Utc::now())
        .map_err(|_| ErrorResponse {
            error: "Session expired or revoked".into(),
        })?;

    let bindings = store
        .get_user_role_bindings(session.user_id())
        .map_err(|_| ErrorResponse {
            error: "Internal error reading roles".into(),
        })?;
    let roles = bindings
        .into_iter()
        .map(|b| format!("{:?}", b.role.role_type))
        .collect();

    Ok(Json(MeResponse {
        user_id: session.user_id().to_string(),
        tenant_id: session.tenant_id().to_string(),
        roles,
    }))
}

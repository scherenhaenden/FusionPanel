#![forbid(unsafe_code)]

#[path = "../src/routes.rs"]
mod routes;

use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use identity::password::PasswordManager;
use identity::{types::User, SqliteIdentityStore};
use routes::{auth_routes, AuthState};
use std::sync::Arc;
use tokio::sync::Mutex;
use tower::ServiceExt;
use tower_cookies::CookieManagerLayer;

fn setup_store() -> Arc<Mutex<SqliteIdentityStore>> {
    let store = SqliteIdentityStore::in_memory().unwrap();
    // Insert test user
    let hash = PasswordManager::hash_password("password123").unwrap();
    let user = User::new("testuser".to_string(), "test@test.com".to_string(), hash).unwrap();
    store.create_user(&user).unwrap();

    Arc::new(Mutex::new(store))
}

fn setup_app(store: Arc<Mutex<SqliteIdentityStore>>) -> axum::Router {
    let state = AuthState { store };
    auth_routes(state).layer(CookieManagerLayer::new())
}

#[tokio::test]
async fn test_login_success() {
    let store = setup_store();
    let app = setup_app(store);

    let body = serde_json::json!({
        "username": "testuser",
        "password": "password123"
    });

    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/auth/login")
        .header("Content-Type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();

    let response = app.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::OK);

    // Verify cookie
    let set_cookie = response
        .headers()
        .get("set-cookie")
        .unwrap()
        .to_str()
        .unwrap();
    assert!(set_cookie.contains("SESSION_ID="));
    assert!(set_cookie.contains("HttpOnly"));
    assert!(set_cookie.contains("Secure"));
    assert!(set_cookie.contains("SameSite=Strict"));
}

#[tokio::test]
async fn test_login_bad_credentials() {
    let store = setup_store();
    let app = setup_app(store);

    let body = serde_json::json!({
        "username": "testuser",
        "password": "wrongpassword"
    });

    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/auth/login")
        .header("Content-Type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();

    let response = app.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn test_session_invalidation() {
    let store = setup_store();
    let app = setup_app(store.clone());

    // Login first
    let body = serde_json::json!({
        "username": "testuser",
        "password": "password123"
    });

    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/auth/login")
        .header("Content-Type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();

    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    let set_cookie = response
        .headers()
        .get("set-cookie")
        .unwrap()
        .to_str()
        .unwrap();
    let cookie_val = set_cookie.split(";").next().unwrap(); // e.g., SESSION_ID=...

    // Refresh should work
    let request_refresh = Request::builder()
        .method("POST")
        .uri("/api/v1/auth/refresh")
        .header("Cookie", cookie_val)
        .body(Body::empty())
        .unwrap();
    let response_refresh = app.clone().oneshot(request_refresh).await.unwrap();
    assert_eq!(response_refresh.status(), StatusCode::OK);

    // Logout
    let request_logout = Request::builder()
        .method("POST")
        .uri("/api/v1/auth/logout")
        .header("Cookie", cookie_val)
        .body(Body::empty())
        .unwrap();
    let response_logout = app.clone().oneshot(request_logout).await.unwrap();
    assert_eq!(response_logout.status(), StatusCode::OK);

    // Verify cookie removal format
    let set_cookie_logout = response_logout
        .headers()
        .get("set-cookie")
        .unwrap()
        .to_str()
        .unwrap();
    assert!(set_cookie_logout.contains("Max-Age=0") || set_cookie_logout.contains("Expires="));

    // Refresh should now fail because session was revoked in store
    let request_refresh2 = Request::builder()
        .method("POST")
        .uri("/api/v1/auth/refresh")
        .header("Cookie", cookie_val) // sending old cookie manually
        .body(Body::empty())
        .unwrap();
    let response_refresh2 = app.clone().oneshot(request_refresh2).await.unwrap();
    assert_eq!(response_refresh2.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn test_frontend_contract_routes() {
    let store = setup_store();
    let app = setup_app(store.clone());

    let body = serde_json::json!({
        "username": "testuser",
        "password": "password123"
    });

    let request = Request::builder()
        .method("POST")
        .uri("/v1/auth/login")
        .header("Content-Type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();

    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    let set_cookie = response
        .headers()
        .get("set-cookie")
        .unwrap()
        .to_str()
        .unwrap();
    let cookie_val = set_cookie.split(";").next().unwrap();

    let request_logout = Request::builder()
        .method("POST")
        .uri("/v1/auth/logout")
        .header("Cookie", cookie_val)
        .body(Body::empty())
        .unwrap();
    let response_logout = app.clone().oneshot(request_logout).await.unwrap();
    assert_eq!(response_logout.status(), StatusCode::OK);
}

#[tokio::test]
async fn test_auth_me_endpoint() {
    let store = setup_store();
    let app = setup_app(store.clone());

    // Unauthenticated /v1/auth/me -> 401
    let unauth_req = Request::builder()
        .method("GET")
        .uri("/v1/auth/me")
        .body(Body::empty())
        .unwrap();
    let unauth_resp = app.clone().oneshot(unauth_req).await.unwrap();
    assert_eq!(unauth_resp.status(), StatusCode::UNAUTHORIZED);

    // Login
    let body = serde_json::json!({
        "username": "testuser",
        "password": "password123"
    });
    let login_req = Request::builder()
        .method("POST")
        .uri("/v1/auth/login")
        .header("Content-Type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let login_resp = app.clone().oneshot(login_req).await.unwrap();
    assert_eq!(login_resp.status(), StatusCode::OK);

    let set_cookie = login_resp
        .headers()
        .get("set-cookie")
        .unwrap()
        .to_str()
        .unwrap();
    let cookie_val = set_cookie.split(';').next().unwrap();

    // Authenticated /v1/auth/me -> 200 with user_id, tenant_id, roles
    let me_req = Request::builder()
        .method("GET")
        .uri("/v1/auth/me")
        .header("Cookie", cookie_val)
        .body(Body::empty())
        .unwrap();
    let me_resp = app.clone().oneshot(me_req).await.unwrap();
    assert_eq!(me_resp.status(), StatusCode::OK);

    // Logout
    let logout_req = Request::builder()
        .method("POST")
        .uri("/v1/auth/logout")
        .header("Cookie", cookie_val)
        .body(Body::empty())
        .unwrap();
    let logout_resp = app.clone().oneshot(logout_req).await.unwrap();
    assert_eq!(logout_resp.status(), StatusCode::OK);

    // Revoked session -> /v1/auth/me returns 401
    let me_revoked_req = Request::builder()
        .method("GET")
        .uri("/v1/auth/me")
        .header("Cookie", cookie_val)
        .body(Body::empty())
        .unwrap();
    let me_revoked_resp = app.clone().oneshot(me_revoked_req).await.unwrap();
    assert_eq!(me_revoked_resp.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn refresh_and_me_reject_bulk_revocation() {
    let store = setup_store();
    let app = setup_app(store.clone());
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/auth/login")
                .header("content-type", "application/json")
                .body(Body::from(
                    r#"{"username":"testuser","password":"password123"}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let cookie = response
        .headers()
        .get("set-cookie")
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();
    let locked = store.lock().await;
    let user = locked.get_user_by_username("testuser").unwrap().unwrap();
    locked
        .record_revocation("user", &user.id().to_string(), "test")
        .unwrap();
    drop(locked);
    for (method, path) in [("POST", "/v1/auth/refresh"), ("GET", "/v1/auth/me")] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(path)
                    .header("cookie", &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
}

#[tokio::test]
async fn refresh_cannot_revive_expired_session() {
    let store = setup_store();
    let locked = store.lock().await;
    let user = locked.get_user_by_username("testuser").unwrap().unwrap();
    let now = chrono::Utc::now();
    let session = identity::Session::from_persisted(
        identity::SessionId::new_v4(),
        user.id(),
        identity::TenantId::new_v4(),
        now - chrono::Duration::hours(2),
        now - chrono::Duration::hours(1),
        now - chrono::Duration::hours(2),
        1800,
        false,
        None,
    )
    .unwrap();
    locked.save_session(&session).unwrap();
    drop(locked);
    let response = setup_app(store)
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/auth/refresh")
                .header("cookie", format!("SESSION_ID={}", session.id()))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn suspended_user_cannot_log_in() {
    let store = SqliteIdentityStore::in_memory().unwrap();
    let mut user = User::new(
        "suspended".into(),
        "suspended@example.test".into(),
        PasswordManager::hash_password("password123").unwrap(),
    )
    .unwrap();
    user.set_status(identity::UserStatus::Suspended);
    store.create_user(&user).unwrap();
    let app = setup_app(Arc::new(Mutex::new(store)));
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/auth/login")
                .header("content-type", "application/json")
                .body(Body::from(
                    r#"{"username":"suspended","password":"password123"}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert!(response.headers().get("set-cookie").is_none());
}

#[tokio::test]
async fn bulk_revoked_user_cannot_create_a_new_session() {
    let store = setup_store();
    let locked = store.lock().await;
    let user = locked.get_user_by_username("testuser").unwrap().unwrap();
    locked
        .record_revocation("user", &user.id().to_string(), "test")
        .unwrap();
    drop(locked);
    let response = setup_app(store)
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/auth/login")
                .header("content-type", "application/json")
                .body(Body::from(
                    r#"{"username":"testuser","password":"password123"}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert!(response.headers().get("set-cookie").is_none());
}

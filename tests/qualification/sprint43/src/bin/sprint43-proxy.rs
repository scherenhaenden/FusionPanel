#![forbid(unsafe_code)]
use agent::build_compose_host::{serve_wake_proxy, ComposeConfig, WakeProxyConfig};
use std::{path::PathBuf, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::watch,
};
use uuid::Uuid;

const TRACE: &str = "00-12345678901234567890123456789012-1234567890123456-01";

async fn request(port: u16, token: &str, trace: &str) -> String {
    tokio::time::timeout(Duration::from_secs(180), async {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).await.expect("proxy connect");
        let req = format!("GET / HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {token}\r\ntraceparent: {trace}\r\nConnection: close\r\n\r\n");
        stream.write_all(req.as_bytes()).await.expect("proxy request");
        let mut response = Vec::new();
        stream.take(65536).read_to_end(&mut response).await.expect("proxy response");
        String::from_utf8(response).expect("UTF-8 response")
    }).await.expect("proxy timeout")
}

#[tokio::main]
async fn main() {
    assert_eq!(std::env::var("GITHUB_ACTIONS").as_deref(), Ok("true"));
    assert_eq!(
        std::env::var("RUNNER_ENVIRONMENT").as_deref(),
        Ok("github-hosted")
    );
    let project_id =
        Uuid::parse_str(&std::env::var("FP_S43_PROJECT").expect("project")).expect("UUID");
    let token = std::env::var("FP_S43_PROXY_TOKEN").expect("proxy token");
    let compose = Arc::new(ComposeConfig {
        file: PathBuf::from("/opt/fp-s43/compose.yml"),
        project_id,
    });
    compose.up().await.expect("Compose up");
    compose.sleep().await.expect("Compose sleep");
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("proxy listener");
    let port = listener.local_addr().unwrap().port();
    let (shutdown, rx) = watch::channel(false);
    let server = tokio::spawn(serve_wake_proxy(
        listener,
        WakeProxyConfig {
            upstream_port: 18080,
            bearer_token: token.clone(),
            idle_timeout: Duration::from_secs(5),
            max_connections: 2,
        },
        compose.clone(),
        rx,
    ));
    assert!(request(port, "invalid", TRACE)
        .await
        .starts_with("HTTP/1.1 403"));
    assert!(request(port, &token, "invalid")
        .await
        .starts_with("HTTP/1.1 403"));
    for attempt in 0..2 {
        let response = request(port, &token, TRACE).await;
        assert!(
            response.starts_with("HTTP/1.0 200") || response.starts_with("HTTP/1.1 200"),
            "{response}"
        );
        let body = response.split_once("\r\n\r\n").expect("response headers").1;
        let json: serde_json::Value = serde_json::from_str(body).expect("upstream JSON");
        assert_eq!(json["traceparent"], TRACE);
        assert!(json["authorization"].is_null(), "proxy credential leaked");
        if attempt == 0 {
            // The proxy checks idle state every five seconds.
            tokio::time::sleep(Duration::from_secs(12)).await;
            assert!(
                compose.sleep().await.is_err(),
                "proxy did not sleep the project"
            );
        }
    }
    shutdown.send(true).expect("shutdown");
    server.await.expect("proxy task").expect("proxy shutdown");
    println!("Actual Compose wake proxy, idle sleep, re-wake and traceparent forwarding verified.");
}

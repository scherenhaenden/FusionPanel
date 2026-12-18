//! Shared HTTP client and generic `/v1/*` API call execution for `fusionpanel-cli`.
#![forbid(unsafe_code)]

use clap::ValueEnum;
use reqwest::{Client, Method, StatusCode};
use serde_json::Value;
use std::fmt;
use std::fs::File;
use std::io::Read;

/// Maximum request body file size (4 MiB) when loading via `@<file_path>`.
const MAX_BODY_FILE_BYTES: u64 = 4 * 1024 * 1024;

/// Supported HTTP methods for the generic `api` command and modular CLI helpers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum HttpMethod {
    Get,
    Post,
    Put,
    Delete,
    Patch,
}

impl From<HttpMethod> for Method {
    fn from(method: HttpMethod) -> Self {
        match method {
            HttpMethod::Get => Method::GET,
            HttpMethod::Post => Method::POST,
            HttpMethod::Put => Method::PUT,
            HttpMethod::Delete => Method::DELETE,
            HttpMethod::Patch => Method::PATCH,
        }
    }
}

impl fmt::Display for HttpMethod {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            HttpMethod::Get => "GET",
            HttpMethod::Post => "POST",
            HttpMethod::Put => "PUT",
            HttpMethod::Delete => "DELETE",
            HttpMethod::Patch => "PATCH",
        };
        f.write_str(s)
    }
}

/// Structured specification of an API call to the FusionPanel control plane.
#[derive(Clone, Debug, PartialEq)]
pub struct ApiCall {
    pub method: HttpMethod,
    pub path: String,
    pub body: Option<Value>,
    pub idempotency_key: Option<String>,
    pub tenant_id: Option<String>,
}

/// Parse a CLI `--body` argument supporting either `@<file_path>` or an inline JSON string.
pub fn parse_body_arg(raw: &str) -> Result<Value, String> {
    if let Some(file_path) = raw.strip_prefix('@') {
        if file_path.is_empty() {
            return Err("Body file path after '@' cannot be empty".to_string());
        }
        let file = File::open(file_path)
            .map_err(|e| format!("Failed to open body file '{file_path}': {e}"))?;
        let mut bytes = Vec::new();
        file.take(MAX_BODY_FILE_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| format!("Failed to read body file '{file_path}': {e}"))?;
        if bytes.len() as u64 > MAX_BODY_FILE_BYTES {
            return Err(format!(
                "Body file '{file_path}' exceeds maximum size of {MAX_BODY_FILE_BYTES} bytes"
            ));
        }
        serde_json::from_slice(&bytes)
            .map_err(|e| format!("Invalid JSON in body file '{file_path}': {e}"))
    } else {
        serde_json::from_str(raw).map_err(|e| format!("Invalid inline JSON body: {e}"))
    }
}

/// Validate that an API path starts with `/v1/` and contains no traversal or injection sequences.
pub fn validate_api_path(path: &str) -> Result<String, String> {
    if path.is_empty() {
        return Err("API path cannot be empty".to_string());
    }
    if path.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("API path contains invalid whitespace or control characters".to_string());
    }
    if !path.starts_with("/v1/") {
        return Err("API path must start with '/v1/'".to_string());
    }
    if path.contains('\\') || path.contains("//") || path.contains('#') {
        return Err("API path contains disallowed characters".to_string());
    }

    let (path_part, _query_part) = match path.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (path, None),
    };

    let lower_path = path_part.to_ascii_lowercase();
    if lower_path.contains("%2e") || lower_path.contains("%2f") || lower_path.contains("%5c") {
        return Err("API path contains disallowed percent-encoded traversal sequences".to_string());
    }

    for segment in path_part.split('/') {
        if segment == ".." || segment == "." {
            return Err("API path must not contain '.' or '..' segments".to_string());
        }
    }

    Ok(path.to_string())
}

/// Execute an [`ApiCall`] against `server` using the provided [`Client`] and optional bearer token.
pub async fn execute_api_call(
    client: &Client,
    server: &str,
    token: Option<&str>,
    call: ApiCall,
) -> Result<Value, String> {
    let validated_path = validate_api_path(&call.path)?;
    let base = server.trim_end_matches('/');
    if base.is_empty() || (!base.starts_with("http://") && !base.starts_with("https://")) {
        return Err("Server URL must start with http:// or https://".to_string());
    }

    let url = format!("{base}{validated_path}");
    let mut request = client.request(call.method.into(), &url);

    if let Some(t) = token.map(str::trim).filter(|s| !s.is_empty()) {
        request = request.bearer_auth(t);
    }
    if let Some(tenant) = call
        .tenant_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        request = request.header("X-FusionPanel-Tenant-ID", tenant);
    }
    if let Some(idem) = call
        .idempotency_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        request = request.header("Idempotency-Key", idem);
    }
    if let Some(body) = call.body {
        request = request.json(&body);
    }

    let response = request
        .send()
        .await
        .map_err(|e| format!("Request failed: {e}"))?;
    let status = response.status();
    let bytes = response
        .bytes()
        .await
        .map_err(|e| format!("Failed to read response body: {e}"))?;

    if !status.is_success() {
        let detail = if let Ok(val) = serde_json::from_slice::<Value>(&bytes) {
            if let (Some(code), Some(msg)) = (
                val.get("error")
                    .and_then(|e| e.get("code"))
                    .and_then(Value::as_str),
                val.get("error")
                    .and_then(|e| e.get("message"))
                    .and_then(Value::as_str),
            ) {
                format!("{code}: {msg}")
            } else {
                val.to_string()
            }
        } else {
            let text = String::from_utf8_lossy(&bytes).trim().to_string();
            if text.is_empty() {
                status.to_string()
            } else {
                text
            }
        };
        return Err(format!("API error ({status}): {detail}"));
    }

    if status == StatusCode::NO_CONTENT || bytes.is_empty() {
        return Ok(Value::Null);
    }

    serde_json::from_slice(&bytes).map_err(|e| format!("Failed to parse JSON response: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Write;
    use tempfile::NamedTempFile;
    use wiremock::matchers::{bearer_token, body_json, header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[test]
    fn validate_api_path_accepts_valid_paths() {
        assert_eq!(validate_api_path("/v1/health").unwrap(), "/v1/health");
        assert_eq!(
            validate_api_path("/v1/websites/123?limit=10&offset=0").unwrap(),
            "/v1/websites/123?limit=10&offset=0"
        );
    }

    #[test]
    fn validate_api_path_rejects_invalid_and_traversal_paths() {
        assert!(validate_api_path("").is_err());
        assert!(validate_api_path("v1/health").is_err());
        assert!(validate_api_path("/health").is_err());
        assert!(validate_api_path("/v1/../admin").is_err());
        assert!(validate_api_path("/v1/./admin").is_err());
        assert!(validate_api_path("/v1/%2e%2e/admin").is_err());
        assert!(validate_api_path("//evil.com/v1/health").is_err());
        assert!(validate_api_path("/v1/health\\admin").is_err());
        assert!(validate_api_path("/v1/health#frag").is_err());
        assert!(validate_api_path("/v1/health\r\nX-Test: 1").is_err());
        assert!(validate_api_path("/v1/health check").is_err());
    }

    #[test]
    fn parse_body_arg_supports_inline_and_file() {
        let inline = parse_body_arg(r#"{"domain":"example.com"}"#).unwrap();
        assert_eq!(inline, json!({"domain": "example.com"}));

        let mut tmp = NamedTempFile::new().unwrap();
        write!(tmp, r#"{{"name":"site-1","replicas":2}}"#).unwrap();
        let file_arg = format!("@{}", tmp.path().display());
        let from_file = parse_body_arg(&file_arg).unwrap();
        assert_eq!(from_file, json!({"name": "site-1", "replicas": 2}));
    }

    #[test]
    fn parse_body_arg_rejects_bad_inputs() {
        assert!(parse_body_arg("{not-json}").is_err());
        assert!(parse_body_arg("@").is_err());
        assert!(parse_body_arg("@/nonexistent/path/to/file.json").is_err());

        let mut tmp = NamedTempFile::new().unwrap();
        write!(tmp, "not json").unwrap();
        let file_arg = format!("@{}", tmp.path().display());
        assert!(parse_body_arg(&file_arg).is_err());
    }

    #[tokio::test]
    async fn execute_api_call_supports_get_post_put_patch_delete() {
        let server = MockServer::start().await;
        let client = Client::new();
        let token = "secret-test-token";
        let tenant = "11111111-1111-1111-1111-111111111111";

        Mock::given(method("GET"))
            .and(path("/v1/websites"))
            .and(bearer_token(token))
            .and(header("X-FusionPanel-Tenant-ID", tenant))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"items": []})))
            .expect(1)
            .mount(&server)
            .await;

        let get_res = execute_api_call(
            &client,
            &server.uri(),
            Some(token),
            ApiCall {
                method: HttpMethod::Get,
                path: "/v1/websites".to_string(),
                body: None,
                idempotency_key: None,
                tenant_id: Some(tenant.to_string()),
            },
        )
        .await
        .unwrap();
        assert_eq!(get_res, json!({"items": []}));

        Mock::given(method("POST"))
            .and(path("/v1/websites"))
            .and(bearer_token(token))
            .and(header("Idempotency-Key", "idem-123"))
            .and(body_json(json!({"domain": "example.org"})))
            .respond_with(ResponseTemplate::new(201).set_body_json(json!({"id": "w1"})))
            .expect(1)
            .mount(&server)
            .await;

        let post_res = execute_api_call(
            &client,
            &server.uri(),
            Some(token),
            ApiCall {
                method: HttpMethod::Post,
                path: "/v1/websites".to_string(),
                body: Some(json!({"domain": "example.org"})),
                idempotency_key: Some("idem-123".to_string()),
                tenant_id: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(post_res, json!({"id": "w1"}));

        Mock::given(method("PUT"))
            .and(path("/v1/websites/w1"))
            .and(body_json(json!({"enabled": true})))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"updated": true})))
            .expect(1)
            .mount(&server)
            .await;

        let put_res = execute_api_call(
            &client,
            &server.uri(),
            Some(token),
            ApiCall {
                method: HttpMethod::Put,
                path: "/v1/websites/w1".to_string(),
                body: Some(json!({"enabled": true})),
                idempotency_key: None,
                tenant_id: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(put_res, json!({"updated": true}));

        Mock::given(method("PATCH"))
            .and(path("/v1/websites/w1"))
            .and(body_json(json!({"tier": "pro"})))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"patched": true})))
            .expect(1)
            .mount(&server)
            .await;

        let patch_res = execute_api_call(
            &client,
            &server.uri(),
            Some(token),
            ApiCall {
                method: HttpMethod::Patch,
                path: "/v1/websites/w1".to_string(),
                body: Some(json!({"tier": "pro"})),
                idempotency_key: None,
                tenant_id: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(patch_res, json!({"patched": true}));

        Mock::given(method("DELETE"))
            .and(path("/v1/websites/w1"))
            .respond_with(ResponseTemplate::new(204))
            .expect(1)
            .mount(&server)
            .await;

        let del_res = execute_api_call(
            &client,
            &server.uri(),
            Some(token),
            ApiCall {
                method: HttpMethod::Delete,
                path: "/v1/websites/w1".to_string(),
                body: None,
                idempotency_key: None,
                tenant_id: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(del_res, Value::Null);
    }

    #[tokio::test]
    async fn execute_api_call_formats_errors_without_leaking_token() {
        let server = MockServer::start().await;
        let client = Client::new();
        let token = "very-secret-token";

        Mock::given(method("GET"))
            .and(path("/v1/secret"))
            .respond_with(ResponseTemplate::new(401).set_body_json(json!({
                "error": {
                    "code": "unauthorized",
                    "message": "Authentication required"
                }
            })))
            .mount(&server)
            .await;

        let err = execute_api_call(
            &client,
            &server.uri(),
            Some(token),
            ApiCall {
                method: HttpMethod::Get,
                path: "/v1/secret".to_string(),
                body: None,
                idempotency_key: None,
                tenant_id: None,
            },
        )
        .await
        .unwrap_err();

        assert!(err.contains("401"));
        assert!(err.contains("unauthorized: Authentication required"));
        assert!(!err.contains(token));
    }
}

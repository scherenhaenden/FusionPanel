//! Operator commands use explicit API routes. Complex request bodies are read
//! from a local JSON file or stdin, keeping credentials out of shell arguments.
#![forbid(unsafe_code)]

use crate::CliError;
use clap::{Subcommand, ValueEnum};
use reqwest::{Client, Method, Url};
use serde_json::{json, Value};
use std::io::Read;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Subcommand, Debug)]
pub enum Sites {
    List,
    Get {
        id: String,
    },
    Create {
        #[arg(long)]
        body: PathBuf,
    },
    Delete {
        id: String,
    },
}
#[derive(Subcommand, Debug)]
pub enum Backups {
    List,
    Get {
        id: String,
    },
    Create {
        #[arg(long)]
        body: PathBuf,
    },
    Restore {
        id: String,
        #[arg(long)]
        body: Option<PathBuf>,
    },
}
#[derive(Subcommand, Debug)]
pub enum Ha {
    Peers,
    UpsertPeer {
        #[arg(long)]
        body: PathBuf,
    },
    Heartbeat {
        id: String,
        #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
        healthy: bool,
    },
    Failover {
        #[arg(long)]
        body: PathBuf,
    },
}
#[derive(Subcommand, Debug)]
pub enum Migrations {
    List,
    Create {
        #[arg(long)]
        body: PathBuf,
    },
    Approve {
        id: String,
        #[arg(long)]
        revision: u64,
    },
    Stage {
        id: String,
        #[arg(long)]
        revision: u64,
        #[arg(long)]
        source_archive: String,
    },
    Cutover {
        id: String,
        #[arg(long)]
        revision: u64,
    },
    Rollback {
        id: String,
        #[arg(long)]
        revision: u64,
    },
}
#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum ExportFormat {
    Hcl,
    Json,
}

pub enum Action {
    Sites(Sites),
    Backups(Backups),
    Ha(Ha),
    Migrations(Migrations),
    AuditVerify,
    GaDrill { body: Option<PathBuf> },
    IacExport { format: ExportFormat },
}

struct Call {
    method: Method,
    path: String,
    body: Option<Value>,
    idempotent: bool,
}
fn id(value: &str) -> Result<&str, CliError> {
    let b = value.as_bytes();
    if b.len() != 36
        || !b.iter().enumerate().all(|(i, c)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                *c == b'-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
    {
        return Err(CliError::InvalidArguments("Expected a UUID".into()));
    }
    Ok(value)
}
fn body(path: PathBuf) -> Result<Value, CliError> {
    const LIMIT: u64 = 1_048_576;
    let input: Box<dyn Read> = if path.as_os_str() == "-" {
        Box::new(std::io::stdin())
    } else {
        Box::new(
            std::fs::File::open(path)
                .map_err(|e| CliError::InvalidArguments(format!("Cannot open JSON body: {e}")))?,
        )
    };
    let mut bytes = Vec::new();
    input
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| CliError::InvalidArguments(format!("Cannot read JSON body: {e}")))?;
    if bytes.len() as u64 > LIMIT {
        return Err(CliError::InvalidArguments("JSON body exceeds 1 MiB".into()));
    }
    let value: Value = serde_json::from_slice(&bytes)
        .map_err(|_| CliError::InvalidArguments("Invalid JSON body".into()))?;
    if !value.is_object() {
        return Err(CliError::InvalidArguments(
            "JSON body must be an object".into(),
        ));
    }
    Ok(value)
}
fn get(path: impl Into<String>) -> Call {
    Call {
        method: Method::GET,
        path: path.into(),
        body: None,
        idempotent: false,
    }
}
fn post(path: impl Into<String>, body: Option<Value>, idempotent: bool) -> Call {
    Call {
        method: Method::POST,
        path: path.into(),
        body,
        idempotent,
    }
}
fn call(action: Action) -> Result<Call, CliError> {
    Ok(match action {
        Action::Sites(c) => match c {
            Sites::List => get("/v1/websites"),
            Sites::Get { id: v } => get(format!("/v1/websites/{}", id(&v)?)),
            Sites::Create { body: p } => post("/v1/websites", Some(body(p)?), true),
            Sites::Delete { id: v } => Call {
                method: Method::DELETE,
                path: format!("/v1/websites/{}", id(&v)?),
                body: None,
                idempotent: true,
            },
        },
        Action::Backups(c) => match c {
            Backups::List => get("/v1/backups"),
            Backups::Get { id: v } => get(format!("/v1/backups/{}", id(&v)?)),
            Backups::Create { body: p } => post("/v1/backups", Some(body(p)?), true),
            Backups::Restore { id: v, body: p } => post(
                format!("/v1/backups/{}/restore", id(&v)?),
                Some(p.map(body).transpose()?.unwrap_or_else(|| json!({}))),
                true,
            ),
        },
        Action::Ha(c) => match c {
            Ha::Peers => get("/v1/ha/peers"),
            Ha::UpsertPeer { body: p } => post("/v1/ha/peers", Some(body(p)?), false),
            Ha::Heartbeat { id: v, healthy } => post(
                format!("/v1/ha/peers/{}/heartbeat", id(&v)?),
                Some(json!({"healthy":healthy})),
                false,
            ),
            Ha::Failover { body: p } => post("/v1/ha/failover", Some(body(p)?), false),
        },
        Action::Migrations(c) => match c {
            Migrations::List => get("/v1/migrations"),
            Migrations::Create { body: p } => post("/v1/migrations", Some(body(p)?), false),
            Migrations::Approve { id: v, revision } => post(
                format!("/v1/migrations/{}/approve", id(&v)?),
                Some(json!({"expected_revision":revision})),
                false,
            ),
            Migrations::Stage {
                id: v,
                revision,
                source_archive,
            } => post(
                format!("/v1/migrations/{}/stage", id(&v)?),
                Some(json!({"expected_revision":revision,"source_archive_path":source_archive})),
                false,
            ),
            Migrations::Cutover { id: v, revision } => post(
                format!("/v1/migrations/{}/cutover", id(&v)?),
                Some(json!({"expected_revision":revision})),
                false,
            ),
            Migrations::Rollback { id: v, revision } => post(
                format!("/v1/migrations/{}/rollback", id(&v)?),
                Some(json!({"expected_revision":revision})),
                false,
            ),
        },
        Action::AuditVerify => post("/v1/security/audit-chain/verify", None, false),
        Action::GaDrill { body: p } => post("/v1/ga/dr-drill", p.map(body).transpose()?, false),
        Action::IacExport { format } => get(format!(
            "/v1/admin/iac/export?format={}",
            match format {
                ExportFormat::Hcl => "hcl",
                ExportFormat::Json => "json",
            }
        )),
    })
}

pub async fn run(
    action: Action,
    server: &str,
    token: Option<String>,
    tenant: Option<String>,
    key: Option<String>,
    json_output: bool,
    output: &mut impl std::io::Write,
) -> Result<(), CliError> {
    let call = call(action)?;
    let token = token
        .filter(|v| !v.trim().is_empty())
        .ok_or(CliError::MissingToken)?;
    let base =
        Url::parse(server).map_err(|_| CliError::InvalidArguments("Invalid server URL".into()))?;
    let loopback = base.host_str().is_some_and(|h| {
        h == "localhost"
            || h.trim_matches(['[', ']'])
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| ip.is_loopback())
    });
    if !(base.scheme() == "https" || base.scheme() == "http" && loopback)
        || base.host_str().is_none()
        || !base.username().is_empty()
        || base.password().is_some()
        || base.query().is_some()
        || base.fragment().is_some()
        || base.path() != "/"
    {
        return Err(CliError::InvalidArguments(
            "Server must be an HTTPS origin or loopback HTTP origin".into(),
        ));
    }
    if call.idempotent
        && !key
            .as_ref()
            .is_some_and(|s| !s.trim().is_empty() && s.len() <= 255)
    {
        return Err(CliError::InvalidArguments(
            "This operation requires --idempotency-key".into(),
        ));
    }
    if let Some(t) = &tenant {
        id(t)?;
    }
    let client = Client::builder()
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    let url = base
        .join(&call.path)
        .map_err(|_| CliError::InvalidArguments("Invalid API path".into()))?;
    let mut request = client.request(call.method, url).bearer_auth(token);
    if let Some(t) = tenant {
        request = request.header("X-FusionPanel-Tenant-ID", t);
    }
    if call.idempotent {
        request = request.header("Idempotency-Key", key.unwrap());
    }
    if let Some(body) = call.body {
        request = request.json(&body);
    }
    let response = request.send().await?;
    let status = response.status();
    if !status.is_success() {
        let error = response
            .json::<crate::ErrorResponse>()
            .await
            .ok()
            .map(|e| format!("{}: {}", e.error.code, e.error.message))
            .unwrap_or_else(|| status.to_string());
        return Err(CliError::ApiError(status, error));
    }
    let value: Value = response.json().await?;
    let text = if json_output {
        serde_json::to_string(&value)
    } else {
        serde_json::to_string_pretty(&value)
    }
    .map_err(|e| CliError::InvalidArguments(e.to_string()))?;
    writeln!(output, "{text}").map_err(|e| CliError::InvalidArguments(e.to_string()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn migration_routes_include_revision_and_reject_path_injection() {
        let uuid = "12345678-1234-1234-1234-123456789abc";
        let request = call(Action::Migrations(Migrations::Stage {
            id: uuid.into(),
            revision: 3,
            source_archive: "/srv/source.tar.gz".into(),
        }))
        .unwrap();
        assert_eq!(request.path, format!("/v1/migrations/{uuid}/stage"));
        assert_eq!(request.body.unwrap()["expected_revision"], 3);
        assert!(id("../admin").is_err());
    }
    #[tokio::test]
    async fn audit_verify_sends_authenticated_post() {
        use wiremock::matchers::{bearer_token, method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/security/audit-chain/verify"))
            .and(bearer_token("test-token"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"valid":true})))
            .expect(1)
            .mount(&server)
            .await;
        let mut out = Vec::new();
        run(
            Action::AuditVerify,
            &server.uri(),
            Some("test-token".into()),
            None,
            None,
            true,
            &mut out,
        )
        .await
        .unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&out).unwrap()["valid"],
            true
        );
    }
}

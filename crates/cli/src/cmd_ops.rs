//! Security, observability, and administration CLI subcommands mapped to `/v1/*` routes.
#![forbid(unsafe_code)]

use crate::http::{parse_body_arg, validate_api_path, ApiCall, HttpMethod};
use clap::Subcommand;

/// Security policy, secret rotation, and tenant isolation commands.
#[derive(Subcommand, Debug)]
pub enum Security {
    /// List security policies for the active tenant.
    ListPolicies,
    /// Apply a security policy (tenant-wide, or node-scoped with `--node-id`).
    ApplyPolicy {
        #[arg(long)]
        node_id: Option<String>,
        #[arg(long)]
        body: String,
    },
    /// Roll back a security policy revision by ID.
    RollbackPolicy { id: String },
    /// Rotate a scoped secret.
    RotateSecret {
        #[arg(long)]
        body: String,
    },
    /// Inspect tenant isolation profile status.
    IsolationStatus,
}

/// Telemetry, alerting, status page, and OpenTelemetry commands.
#[derive(Subcommand, Debug)]
pub enum Observability {
    /// Fetch latest cluster metrics or node-specific metrics with `--node-id`.
    Telemetry {
        #[arg(long)]
        node_id: Option<String>,
    },
    /// List alert rules (or active firing alerts with `--active`).
    Alerts {
        #[arg(long)]
        active: bool,
    },
    /// Create a new alert rule from a JSON body (`@file` or inline JSON).
    CreateAlert {
        #[arg(long)]
        body: String,
    },
    /// Fetch tenant status page configuration or a public status page by `--slug`.
    StatusPages {
        #[arg(long)]
        slug: Option<String>,
    },
    /// Fetch OpenTelemetry export configuration and status.
    OtelStatus,
}

/// User, token, billing, and tenant administration commands.
#[derive(Subcommand, Debug)]
pub enum Admin {
    /// List users in the active tenant.
    Users,
    /// Create a user from a JSON body (`@file` or inline JSON).
    CreateUser {
        #[arg(long)]
        body: String,
    },
    /// List API tokens in the active tenant.
    Tokens,
    /// Create an API token from a JSON body (`@file` or inline JSON).
    CreateToken {
        #[arg(long)]
        body: String,
    },
    /// Fetch billing summary (or reseller subscription details with `--reseller-id`).
    BillingSummary {
        #[arg(long)]
        reseller_id: Option<String>,
    },
    /// List tenants / resellers.
    Tenants,
}

fn validate_path_segment<'a>(value: &'a str, field_name: &str) -> Result<&'a str, String> {
    if value.is_empty() {
        return Err(format!("{field_name} cannot be empty"));
    }
    if value
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '/' | '\\' | '?' | '#'))
    {
        return Err(format!("{field_name} contains invalid characters"));
    }
    if value == "." || value == ".." {
        return Err(format!("{field_name} cannot be '.' or '..'"));
    }
    let lower = value.to_ascii_lowercase();
    if lower.contains("%2e") || lower.contains("%2f") || lower.contains("%5c") {
        return Err(format!(
            "{field_name} contains disallowed percent-encoded sequences"
        ));
    }
    Ok(value)
}

fn build_call(
    method: HttpMethod,
    path: String,
    body_arg: Option<&str>,
    tenant_id: Option<String>,
    idempotency_key: Option<String>,
) -> Result<ApiCall, String> {
    let validated_path = validate_api_path(&path)?;
    let body = body_arg.map(parse_body_arg).transpose()?;
    Ok(ApiCall {
        method,
        path: validated_path,
        body,
        idempotency_key,
        tenant_id,
    })
}

impl Security {
    /// Convert a `Security` subcommand into a validated [`ApiCall`].
    pub fn to_api_call(
        &self,
        tenant_id: Option<String>,
        idempotency_key: Option<String>,
    ) -> Result<ApiCall, String> {
        match self {
            Self::ListPolicies => build_call(
                HttpMethod::Get,
                "/v1/security/policies".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::ApplyPolicy { node_id, body } => {
                let path = match node_id.as_deref() {
                    Some(nid) => {
                        let nid = validate_path_segment(nid, "node_id")?;
                        format!("/v1/host/nodes/{nid}/security/apply")
                    }
                    None => "/v1/security/policies/apply".to_string(),
                };
                build_call(
                    HttpMethod::Post,
                    path,
                    Some(body),
                    tenant_id,
                    idempotency_key,
                )
            }
            Self::RollbackPolicy { id } => {
                let id = validate_path_segment(id, "id")?;
                build_call(
                    HttpMethod::Post,
                    format!("/v1/security/policies/{id}/rollback"),
                    None,
                    tenant_id,
                    idempotency_key,
                )
            }
            Self::RotateSecret { body } => build_call(
                HttpMethod::Post,
                "/v1/security/rotations".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::IsolationStatus => build_call(
                HttpMethod::Get,
                "/v1/security/isolation/profile".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
        }
    }
}

impl Observability {
    /// Convert an `Observability` subcommand into a validated [`ApiCall`].
    pub fn to_api_call(
        &self,
        tenant_id: Option<String>,
        idempotency_key: Option<String>,
    ) -> Result<ApiCall, String> {
        match self {
            Self::Telemetry { node_id } => {
                let path = match node_id.as_deref() {
                    Some(nid) => {
                        let nid = validate_path_segment(nid, "node_id")?;
                        format!("/v1/nodes/{nid}/metrics")
                    }
                    None => "/v1/metrics".to_string(),
                };
                build_call(HttpMethod::Get, path, None, tenant_id, idempotency_key)
            }
            Self::Alerts { active } => {
                let path = if *active {
                    "/v1/alerts/active"
                } else {
                    "/v1/alerts/rules"
                };
                build_call(
                    HttpMethod::Get,
                    path.to_string(),
                    None,
                    tenant_id,
                    idempotency_key,
                )
            }
            Self::CreateAlert { body } => build_call(
                HttpMethod::Post,
                "/v1/alerts/rules".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::StatusPages { slug } => {
                let path = match slug.as_deref() {
                    Some(s) => {
                        let s = validate_path_segment(s, "slug")?;
                        format!("/v1/status/{s}")
                    }
                    None => "/v1/telemetry/status-page".to_string(),
                };
                build_call(HttpMethod::Get, path, None, tenant_id, idempotency_key)
            }
            Self::OtelStatus => build_call(
                HttpMethod::Get,
                "/v1/telemetry/otel/config".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
        }
    }
}

impl Admin {
    /// Convert an `Admin` subcommand into a validated [`ApiCall`].
    pub fn to_api_call(
        &self,
        tenant_id: Option<String>,
        idempotency_key: Option<String>,
    ) -> Result<ApiCall, String> {
        match self {
            Self::Users => build_call(
                HttpMethod::Get,
                "/v1/admin/users".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::CreateUser { body } => build_call(
                HttpMethod::Post,
                "/v1/admin/users".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::Tokens => build_call(
                HttpMethod::Get,
                "/v1/admin/tokens".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::CreateToken { body } => build_call(
                HttpMethod::Post,
                "/v1/admin/tokens".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::BillingSummary { reseller_id } => {
                let path = match reseller_id.as_deref() {
                    Some(rid) => {
                        let rid = validate_path_segment(rid, "reseller_id")?;
                        format!("/v1/billing/resellers/{rid}/subscription")
                    }
                    None => "/v1/billing-v2/rate".to_string(),
                };
                build_call(HttpMethod::Get, path, None, tenant_id, idempotency_key)
            }
            Self::Tenants => build_call(
                HttpMethod::Get,
                "/v1/admin/resellers".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_security_route_mapping() {
        let list_call = Security::ListPolicies.to_api_call(None, None).unwrap();
        assert_eq!(list_call.method, HttpMethod::Get);
        assert_eq!(list_call.path, "/v1/security/policies");
        assert!(list_call.body.is_none());

        let apply_global = Security::ApplyPolicy {
            node_id: None,
            body: r#"{"rules":[]}"#.to_string(),
        }
        .to_api_call(Some("t1".into()), Some("k1".into()))
        .unwrap();
        assert_eq!(apply_global.method, HttpMethod::Post);
        assert_eq!(apply_global.path, "/v1/security/policies/apply");
        assert_eq!(apply_global.body, Some(json!({"rules": []})));
        assert_eq!(apply_global.tenant_id.as_deref(), Some("t1"));
        assert_eq!(apply_global.idempotency_key.as_deref(), Some("k1"));

        let apply_node = Security::ApplyPolicy {
            node_id: Some("node-123".to_string()),
            body: r#"{"config":{}}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(apply_node.method, HttpMethod::Post);
        assert_eq!(apply_node.path, "/v1/host/nodes/node-123/security/apply");

        let rollback = Security::RollbackPolicy {
            id: "rev-42".to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(rollback.method, HttpMethod::Post);
        assert_eq!(rollback.path, "/v1/security/policies/rev-42/rollback");

        let rotate = Security::RotateSecret {
            body: r#"{"secret_scope":"db"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(rotate.method, HttpMethod::Post);
        assert_eq!(rotate.path, "/v1/security/rotations");

        let iso = Security::IsolationStatus.to_api_call(None, None).unwrap();
        assert_eq!(iso.method, HttpMethod::Get);
        assert_eq!(iso.path, "/v1/security/isolation/profile");
    }

    #[test]
    fn test_observability_route_mapping() {
        let metrics = Observability::Telemetry { node_id: None }
            .to_api_call(None, None)
            .unwrap();
        assert_eq!(metrics.method, HttpMethod::Get);
        assert_eq!(metrics.path, "/v1/metrics");

        let node_metrics = Observability::Telemetry {
            node_id: Some("n-1".to_string()),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(node_metrics.path, "/v1/nodes/n-1/metrics");

        let rules = Observability::Alerts { active: false }
            .to_api_call(None, None)
            .unwrap();
        assert_eq!(rules.method, HttpMethod::Get);
        assert_eq!(rules.path, "/v1/alerts/rules");

        let active = Observability::Alerts { active: true }
            .to_api_call(None, None)
            .unwrap();
        assert_eq!(active.method, HttpMethod::Get);
        assert_eq!(active.path, "/v1/alerts/active");

        let create_alert = Observability::CreateAlert {
            body: r#"{"name":"cpu-high"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(create_alert.method, HttpMethod::Post);
        assert_eq!(create_alert.path, "/v1/alerts/rules");
        assert_eq!(create_alert.body, Some(json!({"name": "cpu-high"})));

        let status_cfg = Observability::StatusPages { slug: None }
            .to_api_call(None, None)
            .unwrap();
        assert_eq!(status_cfg.method, HttpMethod::Get);
        assert_eq!(status_cfg.path, "/v1/telemetry/status-page");

        let status_pub = Observability::StatusPages {
            slug: Some("acme".to_string()),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(status_pub.path, "/v1/status/acme");

        let otel = Observability::OtelStatus.to_api_call(None, None).unwrap();
        assert_eq!(otel.method, HttpMethod::Get);
        assert_eq!(otel.path, "/v1/telemetry/otel/config");
    }

    #[test]
    fn test_admin_route_mapping() {
        let users = Admin::Users.to_api_call(None, None).unwrap();
        assert_eq!(users.method, HttpMethod::Get);
        assert_eq!(users.path, "/v1/admin/users");

        let create_user = Admin::CreateUser {
            body: r#"{"username":"alice"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(create_user.method, HttpMethod::Post);
        assert_eq!(create_user.path, "/v1/admin/users");

        let tokens = Admin::Tokens.to_api_call(None, None).unwrap();
        assert_eq!(tokens.method, HttpMethod::Get);
        assert_eq!(tokens.path, "/v1/admin/tokens");

        let create_token = Admin::CreateToken {
            body: r#"{"name":"ci"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(create_token.method, HttpMethod::Post);
        assert_eq!(create_token.path, "/v1/admin/tokens");

        let billing = Admin::BillingSummary { reseller_id: None }
            .to_api_call(None, None)
            .unwrap();
        assert_eq!(billing.method, HttpMethod::Get);
        assert_eq!(billing.path, "/v1/billing-v2/rate");

        let reseller_sub = Admin::BillingSummary {
            reseller_id: Some("res-1".to_string()),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(
            reseller_sub.path,
            "/v1/billing/resellers/res-1/subscription"
        );

        let tenants = Admin::Tenants.to_api_call(None, None).unwrap();
        assert_eq!(tenants.method, HttpMethod::Get);
        assert_eq!(tenants.path, "/v1/admin/resellers");
    }

    #[test]
    fn test_ops_argument_validation() {
        assert!(Security::RollbackPolicy { id: "".to_string() }
            .to_api_call(None, None)
            .is_err());
        assert!(Security::RollbackPolicy {
            id: "../etc".to_string()
        }
        .to_api_call(None, None)
        .is_err());
        assert!(Security::ApplyPolicy {
            node_id: Some("a/b".to_string()),
            body: "{}".to_string(),
        }
        .to_api_call(None, None)
        .is_err());
        assert!(Observability::StatusPages {
            slug: Some("%2e%2e".to_string())
        }
        .to_api_call(None, None)
        .is_err());
        assert!(Admin::CreateUser {
            body: "not-json".to_string(),
        }
        .to_api_call(None, None)
        .is_err());
        assert!(Admin::BillingSummary {
            reseller_id: Some("bad id".to_string()),
        }
        .to_api_call(None, None)
        .is_err());
    }
}

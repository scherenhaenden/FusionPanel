//! Containers, CI/CD deployments, and WordPress CLI subcommands.
#![forbid(unsafe_code)]

use crate::http::{parse_body_arg, validate_api_path, ApiCall, HttpMethod};
use clap::Subcommand;

/// Container lifecycle and catalog management commands.
#[derive(Subcommand, Debug)]
pub enum Containers {
    /// List deployed containers.
    List,
    /// List curated container catalog templates.
    Catalog,
    /// Deploy a container from a catalog template.
    Deploy {
        /// JSON request body or `@<file_path>`.
        #[arg(long)]
        body: String,
    },
    /// Start a container by ID.
    Start {
        /// Container ID.
        id: String,
    },
    /// Stop a container by ID.
    Stop {
        /// Container ID.
        id: String,
    },
    /// Restart a container by ID.
    Restart {
        /// Container ID.
        id: String,
    },
    /// Delete a container by ID.
    Delete {
        /// Container ID.
        id: String,
    },
}

/// CI/CD targets, builds, and deployment promotion/rollback commands.
#[derive(Subcommand, Debug)]
pub enum Deployments {
    /// List configured CI/CD Git targets.
    ListTargets,
    /// Create a CI/CD Git target.
    CreateTarget {
        /// JSON request body or `@<file_path>`.
        #[arg(long)]
        body: String,
    },
    /// Deliver or test a signed webhook event for a Git target.
    BindWebhook {
        /// Git target ID.
        id: String,
        /// JSON webhook payload or `@<file_path>`.
        #[arg(long)]
        body: String,
    },
    /// Trigger a build for a Git target.
    TriggerBuild {
        /// Git target ID.
        id: String,
        /// JSON build request or `@<file_path>`.
        #[arg(long)]
        body: String,
    },
    /// List CI/CD builds, optionally filtered by target ID.
    ListBuilds {
        /// Optional Git target ID filter.
        #[arg(long)]
        target_id: Option<String>,
    },
    /// Promote a deployment revision.
    Promote {
        /// Deployment project ID.
        id: String,
        /// JSON promotion request or `@<file_path>`.
        #[arg(long)]
        body: String,
    },
    /// Roll back a deployment to a previous or target revision.
    Rollback {
        /// Deployment project ID.
        id: String,
        /// Optional JSON rollback request or `@<file_path>`.
        #[arg(long)]
        body: Option<String>,
    },
}

/// WordPress instance and fleet management commands.
#[derive(Subcommand, Debug)]
pub enum Wordpress {
    /// List WordPress instances.
    List,
    /// Install a new WordPress instance.
    Install {
        /// JSON install request or `@<file_path>`.
        #[arg(long)]
        body: String,
    },
    /// Update a WordPress instance to a target version.
    Update {
        /// WordPress instance ID.
        id: String,
        /// JSON update request or `@<file_path>`.
        #[arg(long)]
        body: String,
    },
    /// Delete a WordPress instance by ID.
    Delete {
        /// WordPress instance ID.
        id: String,
    },
    /// Retrieve WordPress fleet status summary.
    FleetStatus,
}

fn validate_id(value: &str) -> Result<&str, String> {
    if value.is_empty() {
        return Err("ID cannot be empty".to_string());
    }
    if value.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("ID contains invalid whitespace or control characters".to_string());
    }
    if value.contains('/') || value.contains('\\') || value.contains('?') || value.contains('#') {
        return Err("ID contains disallowed path characters".to_string());
    }
    if value == "." || value == ".." {
        return Err("ID must not be '.' or '..'".to_string());
    }
    let lower = value.to_ascii_lowercase();
    if lower.contains("%2e") || lower.contains("%2f") || lower.contains("%5c") {
        return Err("ID contains disallowed percent-encoded traversal sequences".to_string());
    }
    Ok(value)
}

fn build_call(
    method: HttpMethod,
    path: String,
    body: Option<&str>,
    tenant_id: Option<String>,
    idempotency_key: Option<String>,
) -> Result<ApiCall, String> {
    let validated_path = validate_api_path(&path)?;
    let parsed_body = body.map(parse_body_arg).transpose()?;
    Ok(ApiCall {
        method,
        path: validated_path,
        body: parsed_body,
        idempotency_key,
        tenant_id,
    })
}

impl Containers {
    /// Convert a [`Containers`] subcommand into a validated [`ApiCall`].
    pub fn to_api_call(
        &self,
        tenant_id: Option<String>,
        idempotency_key: Option<String>,
    ) -> Result<ApiCall, String> {
        match self {
            Self::List => build_call(
                HttpMethod::Get,
                "/v1/containers".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::Catalog => build_call(
                HttpMethod::Get,
                "/v1/containers/catalog".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::Deploy { body } => build_call(
                HttpMethod::Post,
                "/v1/catalog/deployments".to_string(),
                Some(body.as_str()),
                tenant_id,
                idempotency_key,
            ),
            Self::Start { id } => build_call(
                HttpMethod::Post,
                format!("/v1/containers/{}/start", validate_id(id)?),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::Stop { id } => build_call(
                HttpMethod::Post,
                format!("/v1/containers/{}/stop", validate_id(id)?),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::Restart { id } => build_call(
                HttpMethod::Post,
                format!("/v1/containers/{}/restart", validate_id(id)?),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::Delete { id } => build_call(
                HttpMethod::Delete,
                format!("/v1/containers/{}", validate_id(id)?),
                None,
                tenant_id,
                idempotency_key,
            ),
        }
    }
}

impl Deployments {
    /// Convert a [`Deployments`] subcommand into a validated [`ApiCall`].
    pub fn to_api_call(
        &self,
        tenant_id: Option<String>,
        idempotency_key: Option<String>,
    ) -> Result<ApiCall, String> {
        match self {
            Self::ListTargets => build_call(
                HttpMethod::Get,
                "/v1/cicd/targets".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::CreateTarget { body } => build_call(
                HttpMethod::Post,
                "/v1/cicd/targets".to_string(),
                Some(body.as_str()),
                tenant_id,
                idempotency_key,
            ),
            Self::BindWebhook { id, body } => build_call(
                HttpMethod::Post,
                format!("/v1/cicd/webhooks/{}", validate_id(id)?),
                Some(body.as_str()),
                tenant_id,
                idempotency_key,
            ),
            Self::TriggerBuild { id, body } => build_call(
                HttpMethod::Post,
                format!("/v1/cicd/targets/{}/builds", validate_id(id)?),
                Some(body.as_str()),
                tenant_id,
                idempotency_key,
            ),
            Self::ListBuilds { target_id } => {
                let path = match target_id.as_deref() {
                    Some(tid) => format!("/v1/cicd/builds?target_id={}", validate_id(tid)?),
                    None => "/v1/cicd/builds".to_string(),
                };
                build_call(HttpMethod::Get, path, None, tenant_id, idempotency_key)
            }
            Self::Promote { id, body } => build_call(
                HttpMethod::Post,
                format!("/v1/deployments/{}/promote", validate_id(id)?),
                Some(body.as_str()),
                tenant_id,
                idempotency_key,
            ),
            Self::Rollback { id, body } => build_call(
                HttpMethod::Post,
                format!("/v1/deployments/{}/rollback", validate_id(id)?),
                body.as_deref(),
                tenant_id,
                idempotency_key,
            ),
        }
    }
}

impl Wordpress {
    /// Convert a [`Wordpress`] subcommand into a validated [`ApiCall`].
    pub fn to_api_call(
        &self,
        tenant_id: Option<String>,
        idempotency_key: Option<String>,
    ) -> Result<ApiCall, String> {
        match self {
            Self::List => build_call(
                HttpMethod::Get,
                "/v1/wordpress".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::Install { body } => build_call(
                HttpMethod::Post,
                "/v1/wordpress".to_string(),
                Some(body.as_str()),
                tenant_id,
                idempotency_key,
            ),
            Self::Update { id, body } => build_call(
                HttpMethod::Post,
                format!("/v1/wordpress/{}/update", validate_id(id)?),
                Some(body.as_str()),
                tenant_id,
                idempotency_key,
            ),
            Self::Delete { id } => build_call(
                HttpMethod::Delete,
                format!("/v1/wordpress/{}", validate_id(id)?),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::FleetStatus => build_call(
                HttpMethod::Get,
                "/v1/wordpress/fleet".to_string(),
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

    const SAMPLE_ID: &str = "12345678-1234-1234-1234-123456789abc";

    #[test]
    fn containers_route_mapping() {
        let list = Containers::List.to_api_call(None, None).unwrap();
        assert_eq!(list.method, HttpMethod::Get);
        assert_eq!(list.path, "/v1/containers");
        assert!(list.body.is_none());

        let catalog = Containers::Catalog.to_api_call(None, None).unwrap();
        assert_eq!(catalog.method, HttpMethod::Get);
        assert_eq!(catalog.path, "/v1/containers/catalog");

        let deploy = Containers::Deploy {
            body: r#"{"template_id":"redis","name":"cache"}"#.to_string(),
        }
        .to_api_call(Some("tenant-1".to_string()), Some("idem-1".to_string()))
        .unwrap();
        assert_eq!(deploy.method, HttpMethod::Post);
        assert_eq!(deploy.path, "/v1/catalog/deployments");
        assert_eq!(
            deploy.body,
            Some(json!({"template_id": "redis", "name": "cache"}))
        );
        assert_eq!(deploy.tenant_id.as_deref(), Some("tenant-1"));
        assert_eq!(deploy.idempotency_key.as_deref(), Some("idem-1"));

        let start = Containers::Start {
            id: SAMPLE_ID.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(start.method, HttpMethod::Post);
        assert_eq!(start.path, format!("/v1/containers/{SAMPLE_ID}/start"));

        let stop = Containers::Stop {
            id: SAMPLE_ID.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(stop.method, HttpMethod::Post);
        assert_eq!(stop.path, format!("/v1/containers/{SAMPLE_ID}/stop"));

        let restart = Containers::Restart {
            id: SAMPLE_ID.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(restart.method, HttpMethod::Post);
        assert_eq!(restart.path, format!("/v1/containers/{SAMPLE_ID}/restart"));

        let delete = Containers::Delete {
            id: SAMPLE_ID.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(delete.method, HttpMethod::Delete);
        assert_eq!(delete.path, format!("/v1/containers/{SAMPLE_ID}"));
    }

    #[test]
    fn deployments_route_mapping() {
        let list_targets = Deployments::ListTargets.to_api_call(None, None).unwrap();
        assert_eq!(list_targets.method, HttpMethod::Get);
        assert_eq!(list_targets.path, "/v1/cicd/targets");

        let create_target = Deployments::CreateTarget {
            body: r#"{"name":"web"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(create_target.method, HttpMethod::Post);
        assert_eq!(create_target.path, "/v1/cicd/targets");
        assert_eq!(create_target.body, Some(json!({"name": "web"})));

        let bind_webhook = Deployments::BindWebhook {
            id: SAMPLE_ID.to_string(),
            body: r#"{"after":"abcdef1"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(bind_webhook.method, HttpMethod::Post);
        assert_eq!(bind_webhook.path, format!("/v1/cicd/webhooks/{SAMPLE_ID}"));

        let trigger_build = Deployments::TriggerBuild {
            id: SAMPLE_ID.to_string(),
            body: r#"{"commit_sha":"abcdef1"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(trigger_build.method, HttpMethod::Post);
        assert_eq!(
            trigger_build.path,
            format!("/v1/cicd/targets/{SAMPLE_ID}/builds")
        );

        let list_builds = Deployments::ListBuilds { target_id: None }
            .to_api_call(None, None)
            .unwrap();
        assert_eq!(list_builds.method, HttpMethod::Get);
        assert_eq!(list_builds.path, "/v1/cicd/builds");

        let list_builds_filtered = Deployments::ListBuilds {
            target_id: Some(SAMPLE_ID.to_string()),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(list_builds_filtered.method, HttpMethod::Get);
        assert_eq!(
            list_builds_filtered.path,
            format!("/v1/cicd/builds?target_id={SAMPLE_ID}")
        );

        let promote = Deployments::Promote {
            id: SAMPLE_ID.to_string(),
            body: r#"{"image_digest":"ghcr.io/org/app@sha256:0000"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(promote.method, HttpMethod::Post);
        assert_eq!(promote.path, format!("/v1/deployments/{SAMPLE_ID}/promote"));

        let rollback_empty = Deployments::Rollback {
            id: SAMPLE_ID.to_string(),
            body: None,
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(rollback_empty.method, HttpMethod::Post);
        assert_eq!(
            rollback_empty.path,
            format!("/v1/deployments/{SAMPLE_ID}/rollback")
        );
        assert!(rollback_empty.body.is_none());

        let rollback_with_body = Deployments::Rollback {
            id: SAMPLE_ID.to_string(),
            body: Some(r#"{"target_revision_id":"12345678-1234-1234-1234-123456789abc"}"#.into()),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(
            rollback_with_body.body,
            Some(json!({"target_revision_id": SAMPLE_ID}))
        );
    }

    #[test]
    fn wordpress_route_mapping() {
        let list = Wordpress::List.to_api_call(None, None).unwrap();
        assert_eq!(list.method, HttpMethod::Get);
        assert_eq!(list.path, "/v1/wordpress");

        let install = Wordpress::Install {
            body: r#"{"domain":"blog.example.com"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(install.method, HttpMethod::Post);
        assert_eq!(install.path, "/v1/wordpress");
        assert_eq!(install.body, Some(json!({"domain": "blog.example.com"})));

        let update = Wordpress::Update {
            id: SAMPLE_ID.to_string(),
            body: r#"{"target_version":"6.7.2"}"#.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(update.method, HttpMethod::Post);
        assert_eq!(update.path, format!("/v1/wordpress/{SAMPLE_ID}/update"));

        let delete = Wordpress::Delete {
            id: SAMPLE_ID.to_string(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(delete.method, HttpMethod::Delete);
        assert_eq!(delete.path, format!("/v1/wordpress/{SAMPLE_ID}"));

        let fleet = Wordpress::FleetStatus.to_api_call(None, None).unwrap();
        assert_eq!(fleet.method, HttpMethod::Get);
        assert_eq!(fleet.path, "/v1/wordpress/fleet");
    }

    #[test]
    fn rejects_invalid_ids_and_bodies() {
        for bad_id in ["", "../etc", "..", ".", "a/b", "a?b=1", "a b", "%2e%2e"] {
            assert!(
                Containers::Start {
                    id: bad_id.to_string()
                }
                .to_api_call(None, None)
                .is_err(),
                "expected error for container id {bad_id:?}"
            );
            assert!(
                Deployments::ListBuilds {
                    target_id: Some(bad_id.to_string())
                }
                .to_api_call(None, None)
                .is_err(),
                "expected error for target_id {bad_id:?}"
            );
            assert!(
                Wordpress::Delete {
                    id: bad_id.to_string()
                }
                .to_api_call(None, None)
                .is_err(),
                "expected error for wordpress id {bad_id:?}"
            );
        }

        let bad_json = Containers::Deploy {
            body: "{not-json}".to_string(),
        }
        .to_api_call(None, None);
        assert!(bad_json.is_err());

        let missing_file = Wordpress::Install {
            body: "@/nonexistent/path/to/payload.json".to_string(),
        }
        .to_api_call(None, None);
        assert!(missing_file.is_err());
    }
}

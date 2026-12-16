#![forbid(unsafe_code)]

//! FusionPanel Rust SDK (v1.0.0)
//! Generated deterministically from OpenAPI 3.1.0 contract.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientConfig {
    pub base_url: String,
    pub bearer_token: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeSummary {
    pub node_id: String,
    pub name: String,
    pub scope: String,
    pub eligible: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebsiteSummary {
    pub id: String,
    pub domain: String,
    pub kind: String,
    pub state: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriftCheckSummary {
    pub zero_drift: bool,
    pub contract_version: String,
    pub checked_routes: usize,
    pub documented_routes: usize,
    pub spec_sha256: String,
}

#[derive(Debug, Clone)]
pub struct FusionPanelClient {
    config: ClientConfig,
}

impl FusionPanelClient {
    pub fn new(base_url: impl Into<String>, bearer_token: Option<String>) -> Self {
        Self {
            config: ClientConfig {
                base_url: base_url.into().trim_end_matches('/').to_string(),
                bearer_token,
            },
        }
    }

    pub fn base_url(&self) -> &str {
        &self.config.base_url
    }

    pub fn endpoint_url(&self, path: &str) -> String {
        format!("{}{}", self.config.base_url, path)
    }

    pub fn openapi_url(&self) -> String {
        self.endpoint_url("/v1/openapi.json")
    }

    pub fn drift_check_url(&self) -> String {
        self.endpoint_url("/v1/contracts/drift-check")
    }

    pub fn terraform_plan_url(&self) -> String {
        self.endpoint_url("/v1/contracts/terraform/plan")
    }
}

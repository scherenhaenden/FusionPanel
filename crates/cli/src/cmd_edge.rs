//! Edge Cloud and Managed PaaS CLI subcommands mapped to `/v1/*` routes.
#![forbid(unsafe_code)]

use crate::http::{parse_body_arg, validate_api_path, ApiCall, HttpMethod};
use clap::Subcommand;

/// Edge Cloud subcommands covering Geo-DNS, Zero-Trust, Object Storage,
/// Compliance Automation, Bare-Metal, and Sovereign Edge POPs.
#[derive(Subcommand, Debug)]
pub enum EdgeCloud {
    /// Geo-DNS policies, POP probes, and geo-resolution.
    GeoDns {
        #[command(subcommand)]
        command: GeoDnsCommand,
    },
    /// Zero-Trust identities, hardware policies, and bastion sessions.
    ZeroTrust {
        #[command(subcommand)]
        command: ZeroTrustCommand,
    },
    /// S3-compatible object storage buckets, lifecycle rules, and access keys.
    Storage {
        #[command(subcommand)]
        command: ObjectStorageCommand,
    },
    /// Automated compliance control evaluations and evidence bundles.
    Compliance {
        #[command(subcommand)]
        command: ComplianceAutoCommand,
    },
    /// Bare-metal provisioning profiles, cloud-init generation, and enrollment.
    Baremetal {
        #[command(subcommand)]
        command: BaremetalCommand,
    },
    /// Sovereign edge POP registration, partition simulation, and resync.
    SovereignEdge {
        #[command(subcommand)]
        command: SovereignEdgeCommand,
    },
}

/// Geo-DNS subcommands.
#[derive(Subcommand, Debug)]
pub enum GeoDnsCommand {
    /// List Geo-DNS routing policies.
    ListPolicies,
    /// Create or update a Geo-DNS routing policy (`@file` or inline JSON).
    UpsertPolicy {
        #[arg(long)]
        body: String,
    },
    /// List POP health probe observations.
    ListProbes,
    /// Record a POP health probe observation (`@file` or inline JSON).
    RecordProbe {
        #[arg(long)]
        body: String,
    },
    /// Resolve a Geo-DNS query for an FQDN and optional client location (`@file` or inline JSON).
    Resolve {
        #[arg(long)]
        body: String,
    },
}

/// Zero-Trust security subcommands.
#[derive(Subcommand, Debug)]
pub enum ZeroTrustCommand {
    /// List Zero-Trust workload/operator identities.
    ListIdentities,
    /// Register a Zero-Trust identity (`@file` or inline JSON).
    RegisterIdentity {
        #[arg(long)]
        body: String,
    },
    /// Revoke a Zero-Trust identity by ID.
    RevokeIdentity { id: String },
    /// Fetch the active Zero-Trust hardware attestation policy.
    GetHardwarePolicy,
    /// Create or update the Zero-Trust hardware attestation policy (`@file` or inline JSON).
    UpsertHardwarePolicy {
        #[arg(long)]
        body: String,
    },
    /// List bastion sessions.
    ListBastionSessions,
    /// Issue a new ephemeral bastion session (`@file` or inline JSON).
    IssueBastionSession {
        #[arg(long)]
        body: String,
    },
    /// Revoke an active bastion session by ID.
    RevokeBastionSession { id: String },
}

/// Object storage subcommands.
#[derive(Subcommand, Debug)]
pub enum ObjectStorageCommand {
    /// List object storage buckets.
    ListBuckets,
    /// Create an object storage bucket (`@file` or inline JSON).
    CreateBucket {
        #[arg(long)]
        body: String,
    },
    /// Update lifecycle rules on a bucket by ID (`@file` or inline JSON).
    UpdateLifecycle {
        id: String,
        #[arg(long)]
        body: String,
    },
    /// List access keys for a bucket by ID.
    ListKeys { id: String },
    /// Issue an access key for a bucket by ID (`@file` or inline JSON).
    IssueKey {
        id: String,
        #[arg(long)]
        body: String,
    },
    /// Revoke an object storage access key by key ID.
    RevokeKey { id: String },
}

/// Compliance automation subcommands.
#[derive(Subcommand, Debug)]
pub enum ComplianceAutoCommand {
    /// List compliance control evaluations.
    ListControls,
    /// Record a compliance control evaluation (`@file` or inline JSON).
    RecordControl {
        #[arg(long)]
        body: String,
    },
    /// List generated compliance evidence bundles.
    ListBundles,
    /// Generate a compliance evidence bundle (`@file` or inline JSON).
    GenerateBundle {
        #[arg(long)]
        body: String,
    },
}

/// Bare-metal provisioning subcommands.
#[derive(Subcommand, Debug)]
pub enum BaremetalCommand {
    /// List bare-metal provisioning profiles.
    ListProfiles,
    /// Create a bare-metal provisioning profile (`@file` or inline JSON).
    CreateProfile {
        #[arg(long)]
        body: String,
    },
    /// Roll back a bare-metal provisioning profile by ID.
    RollbackProfile { id: String },
    /// Generate a cloud-init payload (`@file` or inline JSON).
    CloudInit {
        #[arg(long)]
        body: String,
    },
    /// Complete bare-metal node enrollment by enrollment ID (`@file` or inline JSON).
    CompleteEnroll {
        id: String,
        #[arg(long)]
        body: String,
    },
}

/// Sovereign edge POP subcommands.
#[derive(Subcommand, Debug)]
pub enum SovereignEdgeCommand {
    /// List sovereign edge POPs.
    ListPops,
    /// Register a sovereign edge POP (`@file` or inline JSON).
    RegisterPop {
        #[arg(long)]
        body: String,
    },
    /// Mark or simulate a network partition on a sovereign edge POP (`@file` or inline JSON).
    PartitionPop {
        id: String,
        #[arg(long)]
        body: String,
    },
    /// Resync a sovereign edge POP after partition recovery (`@file` or inline JSON).
    ResyncPop {
        id: String,
        #[arg(long)]
        body: String,
    },
}

/// Managed PaaS subcommands covering HA DB Clusters, Brokers, Edge Functions & KV,
/// OCI Registry, and GitOps.
#[derive(Subcommand, Debug)]
pub enum ManagedPaas {
    /// High-availability database clusters, replicas, failover, and PITR restore.
    DbClusters {
        #[command(subcommand)]
        command: HaDbClustersCommand,
    },
    /// Managed message/cache brokers, ACLs, and telemetry.
    Brokers {
        #[command(subcommand)]
        command: BrokersCommand,
    },
    /// Edge KV namespaces/entries and serverless edge functions.
    EdgeFunctions {
        #[command(subcommand)]
        command: EdgeFunctionsCommand,
    },
    /// OCI container registry repositories, artifacts, and admission checks.
    Registry {
        #[command(subcommand)]
        command: OciRegistryCommand,
    },
    /// GitOps applications and reconciliation.
    Gitops {
        #[command(subcommand)]
        command: GitopsCommand,
    },
}

/// HA database cluster subcommands.
#[derive(Subcommand, Debug)]
pub enum HaDbClustersCommand {
    /// List HA database clusters.
    List,
    /// Create a new HA database cluster (`@file` or inline JSON).
    Create {
        #[arg(long)]
        body: String,
    },
    /// Add a read replica to a cluster by ID (`@file` or inline JSON).
    AddReplica {
        id: String,
        #[arg(long)]
        body: String,
    },
    /// Trigger failover on a cluster by ID (`@file` or inline JSON).
    Failover {
        id: String,
        #[arg(long)]
        body: String,
    },
    /// Perform a point-in-time recovery restore on a cluster by ID (`@file` or inline JSON).
    PitrRestore {
        id: String,
        #[arg(long)]
        body: String,
    },
}

/// Managed broker subcommands.
#[derive(Subcommand, Debug)]
pub enum BrokersCommand {
    /// List managed brokers.
    List,
    /// Create a managed broker (`@file` or inline JSON).
    Create {
        #[arg(long)]
        body: String,
    },
    /// Create a broker ACL by broker ID (`@file` or inline JSON).
    CreateAcl {
        id: String,
        #[arg(long)]
        body: String,
    },
    /// Record broker telemetry by broker ID (`@file` or inline JSON).
    RecordTelemetry {
        id: String,
        #[arg(long)]
        body: String,
    },
}

/// Edge functions and KV subcommands.
#[derive(Subcommand, Debug)]
pub enum EdgeFunctionsCommand {
    /// Create an edge KV namespace (`@file` or inline JSON).
    CreateKvNamespace {
        #[arg(long)]
        body: String,
    },
    /// Put an entry into an edge KV namespace (`@file` or inline JSON).
    PutKv {
        namespace_id: String,
        key: String,
        #[arg(long)]
        body: String,
    },
    /// Get an entry from an edge KV namespace.
    GetKv { namespace_id: String, key: String },
    /// List deployed edge functions.
    List,
    /// Deploy an edge function (`@file` or inline JSON).
    Deploy {
        #[arg(long)]
        body: String,
    },
    /// Invoke an edge function by ID (`@file` or inline JSON).
    Invoke {
        id: String,
        #[arg(long)]
        body: String,
    },
}

/// OCI registry subcommands.
#[derive(Subcommand, Debug)]
pub enum OciRegistryCommand {
    /// List OCI registry repositories.
    ListRepos,
    /// Create an OCI registry repository (`@file` or inline JSON).
    CreateRepo {
        #[arg(long)]
        body: String,
    },
    /// Push an artifact manifest/metadata to a repository by ID (`@file` or inline JSON).
    PushArtifact {
        id: String,
        #[arg(long)]
        body: String,
    },
    /// Run an admission check for an artifact digest in a repository by ID (`@file` or inline JSON).
    AdmissionCheck {
        id: String,
        #[arg(long)]
        body: String,
    },
}

/// GitOps subcommands.
#[derive(Subcommand, Debug)]
pub enum GitopsCommand {
    /// List GitOps applications.
    ListApps,
    /// Create a GitOps application (`@file` or inline JSON).
    CreateApp {
        #[arg(long)]
        body: String,
    },
    /// Reconcile a GitOps application by ID (`@file` or inline JSON).
    Reconcile {
        id: String,
        #[arg(long)]
        body: String,
    },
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

impl EdgeCloud {
    /// Convert an `EdgeCloud` subcommand into a validated [`ApiCall`].
    pub fn to_api_call(
        &self,
        tenant_id: Option<String>,
        idempotency_key: Option<String>,
    ) -> Result<ApiCall, String> {
        match self {
            Self::GeoDns { command } => command.to_api_call(tenant_id, idempotency_key),
            Self::ZeroTrust { command } => command.to_api_call(tenant_id, idempotency_key),
            Self::Storage { command } => command.to_api_call(tenant_id, idempotency_key),
            Self::Compliance { command } => command.to_api_call(tenant_id, idempotency_key),
            Self::Baremetal { command } => command.to_api_call(tenant_id, idempotency_key),
            Self::SovereignEdge { command } => command.to_api_call(tenant_id, idempotency_key),
        }
    }
}

impl GeoDnsCommand {
    fn to_api_call(
        &self,
        tenant_id: Option<String>,
        idempotency_key: Option<String>,
    ) -> Result<ApiCall, String> {
        match self {
            Self::ListPolicies => build_call(
                HttpMethod::Get,
                "/v1/dns/geo-policies".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::UpsertPolicy { body } => build_call(
                HttpMethod::Post,
                "/v1/dns/geo-policies".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::ListProbes => build_call(
                HttpMethod::Get,
                "/v1/dns/pops/probes".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::RecordProbe { body } => build_call(
                HttpMethod::Post,
                "/v1/dns/pops/probes".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::Resolve { body } => build_call(
                HttpMethod::Post,
                "/v1/dns/geo-resolve".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
        }
    }
}

impl ZeroTrustCommand {
    fn to_api_call(
        &self,
        tenant_id: Option<String>,
        idempotency_key: Option<String>,
    ) -> Result<ApiCall, String> {
        match self {
            Self::ListIdentities => build_call(
                HttpMethod::Get,
                "/v1/zero-trust/identities".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::RegisterIdentity { body } => build_call(
                HttpMethod::Post,
                "/v1/zero-trust/identities".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::RevokeIdentity { id } => {
                let id = validate_path_segment(id, "id")?;
                build_call(
                    HttpMethod::Post,
                    format!("/v1/zero-trust/identities/{id}/revoke"),
                    None,
                    tenant_id,
                    idempotency_key,
                )
            }
            Self::GetHardwarePolicy => build_call(
                HttpMethod::Get,
                "/v1/zero-trust/hardware-policy".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::UpsertHardwarePolicy { body } => build_call(
                HttpMethod::Put,
                "/v1/zero-trust/hardware-policy".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::ListBastionSessions => build_call(
                HttpMethod::Get,
                "/v1/zero-trust/bastion/sessions".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::IssueBastionSession { body } => build_call(
                HttpMethod::Post,
                "/v1/zero-trust/bastion/sessions".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::RevokeBastionSession { id } => {
                let id = validate_path_segment(id, "id")?;
                build_call(
                    HttpMethod::Post,
                    format!("/v1/zero-trust/bastion/sessions/{id}/revoke"),
                    None,
                    tenant_id,
                    idempotency_key,
                )
            }
        }
    }
}

impl ObjectStorageCommand {
    fn to_api_call(
        &self,
        tenant_id: Option<String>,
        idempotency_key: Option<String>,
    ) -> Result<ApiCall, String> {
        match self {
            Self::ListBuckets => build_call(
                HttpMethod::Get,
                "/v1/storage/buckets".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::CreateBucket { body } => build_call(
                HttpMethod::Post,
                "/v1/storage/buckets".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::UpdateLifecycle { id, body } => {
                let id = validate_path_segment(id, "id")?;
                build_call(
                    HttpMethod::Put,
                    format!("/v1/storage/buckets/{id}/lifecycle"),
                    Some(body),
                    tenant_id,
                    idempotency_key,
                )
            }
            Self::ListKeys { id } => {
                let id = validate_path_segment(id, "id")?;
                build_call(
                    HttpMethod::Get,
                    format!("/v1/storage/buckets/{id}/keys"),
                    None,
                    tenant_id,
                    idempotency_key,
                )
            }
            Self::IssueKey { id, body } => {
                let id = validate_path_segment(id, "id")?;
                build_call(
                    HttpMethod::Post,
                    format!("/v1/storage/buckets/{id}/keys"),
                    Some(body),
                    tenant_id,
                    idempotency_key,
                )
            }
            Self::RevokeKey { id } => {
                let id = validate_path_segment(id, "id")?;
                build_call(
                    HttpMethod::Post,
                    format!("/v1/storage/keys/{id}/revoke"),
                    None,
                    tenant_id,
                    idempotency_key,
                )
            }
        }
    }
}

impl ComplianceAutoCommand {
    fn to_api_call(
        &self,
        tenant_id: Option<String>,
        idempotency_key: Option<String>,
    ) -> Result<ApiCall, String> {
        match self {
            Self::ListControls => build_call(
                HttpMethod::Get,
                "/v1/compliance-auto/controls".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::RecordControl { body } => build_call(
                HttpMethod::Post,
                "/v1/compliance-auto/controls".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::ListBundles => build_call(
                HttpMethod::Get,
                "/v1/compliance-auto/bundles".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::GenerateBundle { body } => build_call(
                HttpMethod::Post,
                "/v1/compliance-auto/bundles".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
        }
    }
}

impl BaremetalCommand {
    fn to_api_call(
        &self,
        tenant_id: Option<String>,
        idempotency_key: Option<String>,
    ) -> Result<ApiCall, String> {
        match self {
            Self::ListProfiles => build_call(
                HttpMethod::Get,
                "/v1/baremetal/profiles".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::CreateProfile { body } => build_call(
                HttpMethod::Post,
                "/v1/baremetal/profiles".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::RollbackProfile { id } => {
                let id = validate_path_segment(id, "id")?;
                build_call(
                    HttpMethod::Post,
                    format!("/v1/baremetal/profiles/{id}/rollback"),
                    None,
                    tenant_id,
                    idempotency_key,
                )
            }
            Self::CloudInit { body } => build_call(
                HttpMethod::Post,
                "/v1/baremetal/cloud-init".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::CompleteEnroll { id, body } => {
                let id = validate_path_segment(id, "id")?;
                build_call(
                    HttpMethod::Post,
                    format!("/v1/baremetal/enroll/{id}/complete"),
                    Some(body),
                    tenant_id,
                    idempotency_key,
                )
            }
        }
    }
}

impl SovereignEdgeCommand {
    fn to_api_call(
        &self,
        tenant_id: Option<String>,
        idempotency_key: Option<String>,
    ) -> Result<ApiCall, String> {
        match self {
            Self::ListPops => build_call(
                HttpMethod::Get,
                "/v1/sovereign-edge/pops".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::RegisterPop { body } => build_call(
                HttpMethod::Post,
                "/v1/sovereign-edge/pops".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::PartitionPop { id, body } => {
                let id = validate_path_segment(id, "id")?;
                build_call(
                    HttpMethod::Post,
                    format!("/v1/sovereign-edge/pops/{id}/partition"),
                    Some(body),
                    tenant_id,
                    idempotency_key,
                )
            }
            Self::ResyncPop { id, body } => {
                let id = validate_path_segment(id, "id")?;
                build_call(
                    HttpMethod::Post,
                    format!("/v1/sovereign-edge/pops/{id}/resync"),
                    Some(body),
                    tenant_id,
                    idempotency_key,
                )
            }
        }
    }
}

impl ManagedPaas {
    /// Convert a `ManagedPaas` subcommand into a validated [`ApiCall`].
    pub fn to_api_call(
        &self,
        tenant_id: Option<String>,
        idempotency_key: Option<String>,
    ) -> Result<ApiCall, String> {
        match self {
            Self::DbClusters { command } => command.to_api_call(tenant_id, idempotency_key),
            Self::Brokers { command } => command.to_api_call(tenant_id, idempotency_key),
            Self::EdgeFunctions { command } => command.to_api_call(tenant_id, idempotency_key),
            Self::Registry { command } => command.to_api_call(tenant_id, idempotency_key),
            Self::Gitops { command } => command.to_api_call(tenant_id, idempotency_key),
        }
    }
}

impl HaDbClustersCommand {
    fn to_api_call(
        &self,
        tenant_id: Option<String>,
        idempotency_key: Option<String>,
    ) -> Result<ApiCall, String> {
        match self {
            Self::List => build_call(
                HttpMethod::Get,
                "/v1/db-clusters".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::Create { body } => build_call(
                HttpMethod::Post,
                "/v1/db-clusters".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::AddReplica { id, body } => {
                let id = validate_path_segment(id, "id")?;
                build_call(
                    HttpMethod::Post,
                    format!("/v1/db-clusters/{id}/replicas"),
                    Some(body),
                    tenant_id,
                    idempotency_key,
                )
            }
            Self::Failover { id, body } => {
                let id = validate_path_segment(id, "id")?;
                build_call(
                    HttpMethod::Post,
                    format!("/v1/db-clusters/{id}/failover"),
                    Some(body),
                    tenant_id,
                    idempotency_key,
                )
            }
            Self::PitrRestore { id, body } => {
                let id = validate_path_segment(id, "id")?;
                build_call(
                    HttpMethod::Post,
                    format!("/v1/db-clusters/{id}/pitr-restore"),
                    Some(body),
                    tenant_id,
                    idempotency_key,
                )
            }
        }
    }
}

impl BrokersCommand {
    fn to_api_call(
        &self,
        tenant_id: Option<String>,
        idempotency_key: Option<String>,
    ) -> Result<ApiCall, String> {
        match self {
            Self::List => build_call(
                HttpMethod::Get,
                "/v1/brokers".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::Create { body } => build_call(
                HttpMethod::Post,
                "/v1/brokers".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::CreateAcl { id, body } => {
                let id = validate_path_segment(id, "id")?;
                build_call(
                    HttpMethod::Post,
                    format!("/v1/brokers/{id}/acls"),
                    Some(body),
                    tenant_id,
                    idempotency_key,
                )
            }
            Self::RecordTelemetry { id, body } => {
                let id = validate_path_segment(id, "id")?;
                build_call(
                    HttpMethod::Post,
                    format!("/v1/brokers/{id}/telemetry"),
                    Some(body),
                    tenant_id,
                    idempotency_key,
                )
            }
        }
    }
}

impl EdgeFunctionsCommand {
    fn to_api_call(
        &self,
        tenant_id: Option<String>,
        idempotency_key: Option<String>,
    ) -> Result<ApiCall, String> {
        match self {
            Self::CreateKvNamespace { body } => build_call(
                HttpMethod::Post,
                "/v1/edge/kv".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::PutKv {
                namespace_id,
                key,
                body,
            } => {
                let namespace_id = validate_path_segment(namespace_id, "namespace_id")?;
                let key = validate_path_segment(key, "key")?;
                build_call(
                    HttpMethod::Put,
                    format!("/v1/edge/kv/{namespace_id}/{key}"),
                    Some(body),
                    tenant_id,
                    idempotency_key,
                )
            }
            Self::GetKv { namespace_id, key } => {
                let namespace_id = validate_path_segment(namespace_id, "namespace_id")?;
                let key = validate_path_segment(key, "key")?;
                build_call(
                    HttpMethod::Get,
                    format!("/v1/edge/kv/{namespace_id}/{key}"),
                    None,
                    tenant_id,
                    idempotency_key,
                )
            }
            Self::List => build_call(
                HttpMethod::Get,
                "/v1/edge/functions".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::Deploy { body } => build_call(
                HttpMethod::Post,
                "/v1/edge/functions".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::Invoke { id, body } => {
                let id = validate_path_segment(id, "id")?;
                build_call(
                    HttpMethod::Post,
                    format!("/v1/edge/functions/{id}/invoke"),
                    Some(body),
                    tenant_id,
                    idempotency_key,
                )
            }
        }
    }
}

impl OciRegistryCommand {
    fn to_api_call(
        &self,
        tenant_id: Option<String>,
        idempotency_key: Option<String>,
    ) -> Result<ApiCall, String> {
        match self {
            Self::ListRepos => build_call(
                HttpMethod::Get,
                "/v1/registry/repos".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::CreateRepo { body } => build_call(
                HttpMethod::Post,
                "/v1/registry/repos".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::PushArtifact { id, body } => {
                let id = validate_path_segment(id, "id")?;
                build_call(
                    HttpMethod::Post,
                    format!("/v1/registry/repos/{id}/artifacts"),
                    Some(body),
                    tenant_id,
                    idempotency_key,
                )
            }
            Self::AdmissionCheck { id, body } => {
                let id = validate_path_segment(id, "id")?;
                build_call(
                    HttpMethod::Post,
                    format!("/v1/registry/repos/{id}/admission-check"),
                    Some(body),
                    tenant_id,
                    idempotency_key,
                )
            }
        }
    }
}

impl GitopsCommand {
    fn to_api_call(
        &self,
        tenant_id: Option<String>,
        idempotency_key: Option<String>,
    ) -> Result<ApiCall, String> {
        match self {
            Self::ListApps => build_call(
                HttpMethod::Get,
                "/v1/gitops/apps".to_string(),
                None,
                tenant_id,
                idempotency_key,
            ),
            Self::CreateApp { body } => build_call(
                HttpMethod::Post,
                "/v1/gitops/apps".to_string(),
                Some(body),
                tenant_id,
                idempotency_key,
            ),
            Self::Reconcile { id, body } => {
                let id = validate_path_segment(id, "id")?;
                build_call(
                    HttpMethod::Post,
                    format!("/v1/gitops/apps/{id}/reconcile"),
                    Some(body),
                    tenant_id,
                    idempotency_key,
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_edge_cloud_geo_dns_and_zero_trust_routes() {
        let list_policies = EdgeCloud::GeoDns {
            command: GeoDnsCommand::ListPolicies,
        }
        .to_api_call(Some("t-1".to_string()), None)
        .unwrap();
        assert_eq!(list_policies.method, HttpMethod::Get);
        assert_eq!(list_policies.path, "/v1/dns/geo-policies");
        assert_eq!(list_policies.tenant_id.as_deref(), Some("t-1"));

        let upsert_policy = EdgeCloud::GeoDns {
            command: GeoDnsCommand::UpsertPolicy {
                body: r#"{"fqdn":"app.example.com"}"#.to_string(),
            },
        }
        .to_api_call(None, Some("idem-1".to_string()))
        .unwrap();
        assert_eq!(upsert_policy.method, HttpMethod::Post);
        assert_eq!(upsert_policy.path, "/v1/dns/geo-policies");
        assert_eq!(upsert_policy.idempotency_key.as_deref(), Some("idem-1"));

        let probes = EdgeCloud::GeoDns {
            command: GeoDnsCommand::ListProbes,
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(probes.method, HttpMethod::Get);
        assert_eq!(probes.path, "/v1/dns/pops/probes");

        let record_probe = EdgeCloud::GeoDns {
            command: GeoDnsCommand::RecordProbe {
                body: r#"{"pop":"fra-1"}"#.to_string(),
            },
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(record_probe.method, HttpMethod::Post);
        assert_eq!(record_probe.path, "/v1/dns/pops/probes");

        let resolve = EdgeCloud::GeoDns {
            command: GeoDnsCommand::Resolve {
                body: r#"{"fqdn":"app.example.com"}"#.to_string(),
            },
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(resolve.method, HttpMethod::Post);
        assert_eq!(resolve.path, "/v1/dns/geo-resolve");

        let list_id = EdgeCloud::ZeroTrust {
            command: ZeroTrustCommand::ListIdentities,
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(list_id.method, HttpMethod::Get);
        assert_eq!(list_id.path, "/v1/zero-trust/identities");

        let reg_id = EdgeCloud::ZeroTrust {
            command: ZeroTrustCommand::RegisterIdentity {
                body: r#"{"subject":"svc-a"}"#.to_string(),
            },
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(reg_id.method, HttpMethod::Post);
        assert_eq!(reg_id.path, "/v1/zero-trust/identities");

        let rev_id = EdgeCloud::ZeroTrust {
            command: ZeroTrustCommand::RevokeIdentity {
                id: "id-1".to_string(),
            },
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(rev_id.method, HttpMethod::Post);
        assert_eq!(rev_id.path, "/v1/zero-trust/identities/id-1/revoke");

        let get_hw = EdgeCloud::ZeroTrust {
            command: ZeroTrustCommand::GetHardwarePolicy,
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(get_hw.method, HttpMethod::Get);
        assert_eq!(get_hw.path, "/v1/zero-trust/hardware-policy");

        let put_hw = EdgeCloud::ZeroTrust {
            command: ZeroTrustCommand::UpsertHardwarePolicy {
                body: r#"{"require_tpm":true}"#.to_string(),
            },
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(put_hw.method, HttpMethod::Put);
        assert_eq!(put_hw.path, "/v1/zero-trust/hardware-policy");

        let list_bastion = EdgeCloud::ZeroTrust {
            command: ZeroTrustCommand::ListBastionSessions,
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(list_bastion.method, HttpMethod::Get);
        assert_eq!(list_bastion.path, "/v1/zero-trust/bastion/sessions");

        let issue_bastion = EdgeCloud::ZeroTrust {
            command: ZeroTrustCommand::IssueBastionSession {
                body: r#"{"operator_id":"op-1"}"#.to_string(),
            },
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(issue_bastion.method, HttpMethod::Post);
        assert_eq!(issue_bastion.path, "/v1/zero-trust/bastion/sessions");

        let rev_bastion = EdgeCloud::ZeroTrust {
            command: ZeroTrustCommand::RevokeBastionSession {
                id: "sess-1".to_string(),
            },
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(rev_bastion.method, HttpMethod::Post);
        assert_eq!(
            rev_bastion.path,
            "/v1/zero-trust/bastion/sessions/sess-1/revoke"
        );
    }

    #[test]
    fn test_edge_cloud_storage_compliance_baremetal_sovereign_routes() {
        let list_buckets = EdgeCloud::Storage {
            command: ObjectStorageCommand::ListBuckets,
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(list_buckets.method, HttpMethod::Get);
        assert_eq!(list_buckets.path, "/v1/storage/buckets");

        let create_bucket = EdgeCloud::Storage {
            command: ObjectStorageCommand::CreateBucket {
                body: r#"{"name":"assets"}"#.to_string(),
            },
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(create_bucket.method, HttpMethod::Post);
        assert_eq!(create_bucket.path, "/v1/storage/buckets");

        let lifecycle = EdgeCloud::Storage {
            command: ObjectStorageCommand::UpdateLifecycle {
                id: "b-1".to_string(),
                body: r#"{"expire_days":30}"#.to_string(),
            },
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(lifecycle.method, HttpMethod::Put);
        assert_eq!(lifecycle.path, "/v1/storage/buckets/b-1/lifecycle");

        let list_keys = EdgeCloud::Storage {
            command: ObjectStorageCommand::ListKeys {
                id: "b-1".to_string(),
            },
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(list_keys.method, HttpMethod::Get);
        assert_eq!(list_keys.path, "/v1/storage/buckets/b-1/keys");

        let issue_key = EdgeCloud::Storage {
            command: ObjectStorageCommand::IssueKey {
                id: "b-1".to_string(),
                body: r#"{"label":"ci"}"#.to_string(),
            },
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(issue_key.method, HttpMethod::Post);
        assert_eq!(issue_key.path, "/v1/storage/buckets/b-1/keys");

        let revoke_key = EdgeCloud::Storage {
            command: ObjectStorageCommand::RevokeKey {
                id: "k-1".to_string(),
            },
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(revoke_key.method, HttpMethod::Post);
        assert_eq!(revoke_key.path, "/v1/storage/keys/k-1/revoke");

        let controls = EdgeCloud::Compliance {
            command: ComplianceAutoCommand::ListControls,
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(controls.method, HttpMethod::Get);
        assert_eq!(controls.path, "/v1/compliance-auto/controls");

        let rec_control = EdgeCloud::Compliance {
            command: ComplianceAutoCommand::RecordControl {
                body: r#"{"control_id":"CC6.1"}"#.to_string(),
            },
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(rec_control.method, HttpMethod::Post);
        assert_eq!(rec_control.path, "/v1/compliance-auto/controls");

        let bundles = EdgeCloud::Compliance {
            command: ComplianceAutoCommand::ListBundles,
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(bundles.method, HttpMethod::Get);
        assert_eq!(bundles.path, "/v1/compliance-auto/bundles");

        let gen_bundle = EdgeCloud::Compliance {
            command: ComplianceAutoCommand::GenerateBundle {
                body: r#"{"framework":"soc2"}"#.to_string(),
            },
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(gen_bundle.method, HttpMethod::Post);
        assert_eq!(gen_bundle.path, "/v1/compliance-auto/bundles");

        let profiles = EdgeCloud::Baremetal {
            command: BaremetalCommand::ListProfiles,
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(profiles.method, HttpMethod::Get);
        assert_eq!(profiles.path, "/v1/baremetal/profiles");

        let create_profile = EdgeCloud::Baremetal {
            command: BaremetalCommand::CreateProfile {
                body: r#"{"name":"ubuntu-24"}"#.to_string(),
            },
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(create_profile.method, HttpMethod::Post);
        assert_eq!(create_profile.path, "/v1/baremetal/profiles");

        let rollback = EdgeCloud::Baremetal {
            command: BaremetalCommand::RollbackProfile {
                id: "prof-1".to_string(),
            },
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(rollback.method, HttpMethod::Post);
        assert_eq!(rollback.path, "/v1/baremetal/profiles/prof-1/rollback");

        let cloud_init = EdgeCloud::Baremetal {
            command: BaremetalCommand::CloudInit {
                body: r#"{"mac_address":"00:11:22:33:44:55"}"#.to_string(),
            },
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(cloud_init.method, HttpMethod::Post);
        assert_eq!(cloud_init.path, "/v1/baremetal/cloud-init");

        let enroll = EdgeCloud::Baremetal {
            command: BaremetalCommand::CompleteEnroll {
                id: "enr-1".to_string(),
                body: r#"{"node_id":"00000000-0000-0000-0000-000000000001"}"#.to_string(),
            },
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(enroll.method, HttpMethod::Post);
        assert_eq!(enroll.path, "/v1/baremetal/enroll/enr-1/complete");

        let pops = EdgeCloud::SovereignEdge {
            command: SovereignEdgeCommand::ListPops,
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(pops.method, HttpMethod::Get);
        assert_eq!(pops.path, "/v1/sovereign-edge/pops");

        let reg_pop = EdgeCloud::SovereignEdge {
            command: SovereignEdgeCommand::RegisterPop {
                body: r#"{"region":"eu-central"}"#.to_string(),
            },
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(reg_pop.method, HttpMethod::Post);
        assert_eq!(reg_pop.path, "/v1/sovereign-edge/pops");

        let part_pop = EdgeCloud::SovereignEdge {
            command: SovereignEdgeCommand::PartitionPop {
                id: "pop-1".to_string(),
                body: r#"{"partitioned":true}"#.to_string(),
            },
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(part_pop.method, HttpMethod::Post);
        assert_eq!(part_pop.path, "/v1/sovereign-edge/pops/pop-1/partition");

        let resync_pop = EdgeCloud::SovereignEdge {
            command: SovereignEdgeCommand::ResyncPop {
                id: "pop-1".to_string(),
                body: r#"{"target_revision":2,"deterministic_digest":"abc"}"#.to_string(),
            },
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(resync_pop.method, HttpMethod::Post);
        assert_eq!(resync_pop.path, "/v1/sovereign-edge/pops/pop-1/resync");
    }

    #[test]
    fn test_managed_paas_routes() {
        let list_db = ManagedPaas::DbClusters {
            command: HaDbClustersCommand::List,
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(list_db.method, HttpMethod::Get);
        assert_eq!(list_db.path, "/v1/db-clusters");

        let create_db = ManagedPaas::DbClusters {
            command: HaDbClustersCommand::Create {
                body: r#"{"name":"pg-main"}"#.to_string(),
            },
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(create_db.method, HttpMethod::Post);
        assert_eq!(create_db.path, "/v1/db-clusters");

        let add_rep = ManagedPaas::DbClusters {
            command: HaDbClustersCommand::AddReplica {
                id: "db-1".to_string(),
                body: r#"{"region":"us-east"}"#.to_string(),
            },
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(add_rep.method, HttpMethod::Post);
        assert_eq!(add_rep.path, "/v1/db-clusters/db-1/replicas");

        let failover = ManagedPaas::DbClusters {
            command: HaDbClustersCommand::Failover {
                id: "db-1".to_string(),
                body: r#"{"expected_epoch":3}"#.to_string(),
            },
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(failover.method, HttpMethod::Post);
        assert_eq!(failover.path, "/v1/db-clusters/db-1/failover");

        let pitr = ManagedPaas::DbClusters {
            command: HaDbClustersCommand::PitrRestore {
                id: "db-1".to_string(),
                body: r#"{"target_timestamp":"2026-01-01T00:00:00Z"}"#.to_string(),
            },
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(pitr.method, HttpMethod::Post);
        assert_eq!(pitr.path, "/v1/db-clusters/db-1/pitr-restore");

        let list_brokers = ManagedPaas::Brokers {
            command: BrokersCommand::List,
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(list_brokers.method, HttpMethod::Get);
        assert_eq!(list_brokers.path, "/v1/brokers");

        let create_broker = ManagedPaas::Brokers {
            command: BrokersCommand::Create {
                body: r#"{"engine":"nats"}"#.to_string(),
            },
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(create_broker.method, HttpMethod::Post);
        assert_eq!(create_broker.path, "/v1/brokers");

        let acl = ManagedPaas::Brokers {
            command: BrokersCommand::CreateAcl {
                id: "br-1".to_string(),
                body: r#"{"username":"worker"}"#.to_string(),
            },
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(acl.method, HttpMethod::Post);
        assert_eq!(acl.path, "/v1/brokers/br-1/acls");

        let telemetry = ManagedPaas::Brokers {
            command: BrokersCommand::RecordTelemetry {
                id: "br-1".to_string(),
                body: r#"{"memory_used_pct":40}"#.to_string(),
            },
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(telemetry.method, HttpMethod::Post);
        assert_eq!(telemetry.path, "/v1/brokers/br-1/telemetry");

        let create_kv = ManagedPaas::EdgeFunctions {
            command: EdgeFunctionsCommand::CreateKvNamespace {
                body: r#"{"name":"flags"}"#.to_string(),
            },
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(create_kv.method, HttpMethod::Post);
        assert_eq!(create_kv.path, "/v1/edge/kv");

        let put_kv = ManagedPaas::EdgeFunctions {
            command: EdgeFunctionsCommand::PutKv {
                namespace_id: "ns-1".to_string(),
                key: "dark_mode".to_string(),
                body: r#"{"value":"true"}"#.to_string(),
            },
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(put_kv.method, HttpMethod::Put);
        assert_eq!(put_kv.path, "/v1/edge/kv/ns-1/dark_mode");

        let get_kv = ManagedPaas::EdgeFunctions {
            command: EdgeFunctionsCommand::GetKv {
                namespace_id: "ns-1".to_string(),
                key: "dark_mode".to_string(),
            },
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(get_kv.method, HttpMethod::Get);
        assert_eq!(get_kv.path, "/v1/edge/kv/ns-1/dark_mode");

        let list_fn = ManagedPaas::EdgeFunctions {
            command: EdgeFunctionsCommand::List,
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(list_fn.method, HttpMethod::Get);
        assert_eq!(list_fn.path, "/v1/edge/functions");

        let deploy_fn = ManagedPaas::EdgeFunctions {
            command: EdgeFunctionsCommand::Deploy {
                body: r#"{"name":"auth-edge"}"#.to_string(),
            },
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(deploy_fn.method, HttpMethod::Post);
        assert_eq!(deploy_fn.path, "/v1/edge/functions");

        let invoke_fn = ManagedPaas::EdgeFunctions {
            command: EdgeFunctionsCommand::Invoke {
                id: "fn-1".to_string(),
                body: r#"{"cold_start_ms":10,"duration_ms":5}"#.to_string(),
            },
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(invoke_fn.method, HttpMethod::Post);
        assert_eq!(invoke_fn.path, "/v1/edge/functions/fn-1/invoke");

        let list_repos = ManagedPaas::Registry {
            command: OciRegistryCommand::ListRepos,
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(list_repos.method, HttpMethod::Get);
        assert_eq!(list_repos.path, "/v1/registry/repos");

        let create_repo = ManagedPaas::Registry {
            command: OciRegistryCommand::CreateRepo {
                body: r#"{"name":"web"}"#.to_string(),
            },
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(create_repo.method, HttpMethod::Post);
        assert_eq!(create_repo.path, "/v1/registry/repos");

        let push_art = ManagedPaas::Registry {
            command: OciRegistryCommand::PushArtifact {
                id: "repo-1".to_string(),
                body: r#"{"digest_sha256":"abc"}"#.to_string(),
            },
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(push_art.method, HttpMethod::Post);
        assert_eq!(push_art.path, "/v1/registry/repos/repo-1/artifacts");

        let admission = ManagedPaas::Registry {
            command: OciRegistryCommand::AdmissionCheck {
                id: "repo-1".to_string(),
                body: r#"{"digest_sha256":"abc"}"#.to_string(),
            },
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(admission.method, HttpMethod::Post);
        assert_eq!(admission.path, "/v1/registry/repos/repo-1/admission-check");

        let list_apps = ManagedPaas::Gitops {
            command: GitopsCommand::ListApps,
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(list_apps.method, HttpMethod::Get);
        assert_eq!(list_apps.path, "/v1/gitops/apps");

        let create_app = ManagedPaas::Gitops {
            command: GitopsCommand::CreateApp {
                body: r#"{"name":"api"}"#.to_string(),
            },
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(create_app.method, HttpMethod::Post);
        assert_eq!(create_app.path, "/v1/gitops/apps");

        let reconcile = ManagedPaas::Gitops {
            command: GitopsCommand::Reconcile {
                id: "app-1".to_string(),
                body: r#"{"observed_revision":"rev1","observed_5xx_rate_pct":0}"#.to_string(),
            },
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(reconcile.method, HttpMethod::Post);
        assert_eq!(reconcile.path, "/v1/gitops/apps/app-1/reconcile");
    }

    #[test]
    fn test_edge_and_paas_argument_validation() {
        assert!(EdgeCloud::ZeroTrust {
            command: ZeroTrustCommand::RevokeIdentity { id: "".to_string() },
        }
        .to_api_call(None, None)
        .is_err());

        assert!(EdgeCloud::Storage {
            command: ObjectStorageCommand::ListKeys {
                id: "../secret".to_string(),
            },
        }
        .to_api_call(None, None)
        .is_err());

        assert!(ManagedPaas::EdgeFunctions {
            command: EdgeFunctionsCommand::GetKv {
                namespace_id: "ns-1".to_string(),
                key: "bad/key".to_string(),
            },
        }
        .to_api_call(None, None)
        .is_err());

        assert!(ManagedPaas::EdgeFunctions {
            command: EdgeFunctionsCommand::GetKv {
                namespace_id: "%2e%2e".to_string(),
                key: "k".to_string(),
            },
        }
        .to_api_call(None, None)
        .is_err());

        assert!(ManagedPaas::Gitops {
            command: GitopsCommand::CreateApp {
                body: "not-json".to_string(),
            },
        }
        .to_api_call(None, None)
        .is_err());
    }
}

#![forbid(unsafe_code)]

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::Path;
use thiserror::Error;
use uuid::Uuid;

mod active_active;
mod admin_ext;
mod agent_sandbox;
mod aiops;
mod airgap_sync;
mod backup_destinations;
mod backups;
mod baremetal;
pub mod billing;
mod billing_v2;
mod brokers;
mod capacity_market;
mod carbon_aware;
mod cellular;
mod chaos_pentest;
mod cicd_ext;
mod cloudpanel_ext;
mod compliance_auto;
mod compliance_ext;
mod compose_runtime;
mod confidential_tee;
mod containers;
mod containers_adv_ext;
mod contracts_ext;
mod cron;
mod databases;
mod deep_observability;
mod deployments;
mod dev_portal;
mod distributed_gpu;
mod dns;
mod ebpf_guard;
mod edge_functions;
mod federation;
mod finops;
mod ga_ext;
mod ga_v3;
mod ga_v4;
mod gameday_redteam;
mod geo_dns;
mod gitops;
mod gpu_inference;
mod ha_db_clusters;
mod ha_mig_ext;
mod iac_parity;
mod limits_ext;
mod live_migration;
mod livepatch;
mod mail;
mod mesh_50k;
mod migrations;
mod mobility_ext;
mod net_db_ext;
mod object_storage;
mod oci_registry;
mod otel_ext;
mod php_ext;
mod plugin_outbox;
mod policy_engine;
mod postgres_control;
mod pq_crypto;
mod security;
mod siem_forensics;
mod slsa_l4;
mod sovereign_edge;
mod telemetry;
mod tls;
mod vector_store;
mod websites;
mod wordpress;
mod wp_fleet_ext;
mod zero_trust;

pub use active_active::{ActiveRegionPeer, ConsensusWriteFence, NewActiveRegionPeerSpec};
pub use admin_ext::{
    is_allowed_restricted_ssh_command, is_allowed_systemd_unit, CarePlanRecord,
    MonthlyClientReportRecord, NewResellerSpec, OsUpdateJobRecord, OsUpdatePackageRecord,
    ResellerRecord, SshCommandAuditRecord, SystemdActionAuditRecord, SystemdServiceRecord,
    UpdateResellerSpec, WebSshSessionRecord, WhiteLabelProfile,
};
pub use agent_sandbox::{
    AgentSandboxPolicy, McpToolCallSpec, McpToolExecution, NewAgentSandboxSpec, SandboxIsolation,
};
pub use aiops::{
    AiopsAnomalyRecord, CapacityForecast, NewAiopsAnomalySpec, NewCapacityForecastSpec,
    SelfHealingExecution, SelfHealingRequest,
};
pub use airgap_sync::{AirgapBundle, NewAirgapBundleSpec, OfflineSyncReceipt};
pub use backup_destinations::{
    BackupConfidenceSummary, BackupDestinationRecord, NewBackupDestination, ResticSnapshotRecord,
    RestoreVerificationRecord,
};
pub use backups::{
    BackupOperation, BackupOperationReservation, BackupOverlapPolicy, BackupRecord,
    BackupScheduleRecord, BackupScheduleRunRecord, BackupScheduleRunStatus, BackupState,
    NewBackupScheduleSpec, TriggerScheduleSlotResult,
};
pub use baremetal::{
    BareMetalEnrollRecord, ImmutableOsProfile, NewImmutableOsProfileSpec, OsProvisionFormat,
};
pub use billing_v2::{
    compute_tiered_discount_pct, BillingCommitment, NewBillingCommitmentSpec, NewUsageRatingSpec,
    UsageMetricKind, UsageRatingInvoice,
};
pub use brokers::{
    BrokerAclRule, BrokerEngine, BrokerTelemetrySample, ManagedBroker, NewManagedBrokerSpec,
};
pub use capacity_market::{CapacityListing, CapacityReservationBid, NewCapacityListingSpec};
pub use carbon_aware::{
    CarbonScheduleRequestSpec, GreenPlacementDecision, GridCarbonTelemetry,
    NewGridCarbonTelemetrySpec,
};
pub use cellular::{
    CellDirectoryEntry, CellScaleSimResult, ControlPlaneCell, NewControlPlaneCellSpec,
};
pub use chaos_pentest::{
    ChaosCertificationDrill, FindingSeverity, NewChaosCertificationSpec, NewPentestFindingSpec,
    PentestFinding, SecuritySignoffReport,
};
pub use cicd_ext::{
    is_supported_build_language, is_supported_build_system, simulate_build_execution,
    BuildFailureDiagnostic, CicdArtifactRecord, CicdBuildRecord, CicdDeployWindowRecord,
    CicdGitTargetRecord, CicdOidcBindingRecord, CicdPreviewRecord, CicdPromotionRecord,
    NewCicdGitTargetSpec, SimulatedBuildOutcome, WebhookBuildIntent, SUPPORTED_BUILD_LANGUAGES,
    SUPPORTED_BUILD_SYSTEMS,
};
pub use cloudpanel_ext::{
    discover_cloudpanel_from_json, discover_cloudpanel_from_sqlite,
    write_cloudpanel_sqlite_fixture, CloudPanelCronJobSpec, CloudPanelCutoverRecord,
    CloudPanelCutoverSpec, CloudPanelDatabaseSpec, CloudPanelDiffCron, CloudPanelDiffDatabase,
    CloudPanelDiffSite, CloudPanelDiscoveryResult, CloudPanelDryRunDiff, CloudPanelImportRecord,
    CloudPanelSiteSpec, CloudPanelTlsCertSpec, CutoverStepResult,
};
pub use compliance_auto::{
    ComplianceControlEvaluation, ComplianceEvidenceBundle, ComplianceFramework, ControlEvalStatus,
    NewComplianceControlEvalSpec,
};
pub use compliance_ext::{
    is_valid_sha256_hex, render_csp_header, sha256_hex, validate_csp_directive,
    AgplComplianceBundleRecord, AgplDependencyNotice, AuditChainVerifyResult,
    AuditExportBatchResult, AuditExportConfigSpec, AuditExportConfigView, AuditHashChainEntry,
    GenerateAgplBundleSpec, ProvenancePreflightOutcome, RegisterReleaseProvenanceSpec,
    ReleaseProvenanceRecord, SiteCspPolicyRecord, SiteCspPolicySpec, SiteCspRenderedConfig,
    SiteCspReportRecord, SiteCspReportSpec, GENESIS_HASH, SUPPORTED_SYSLOG_FORMATS,
};
pub use confidential_tee::{
    ConfidentialEnclave, NewConfidentialEnclaveSpec, TeeArchitecture, TeeAttestationReport,
};
pub use containers::{
    ContainerOperation, ContainerOperationReservation, ContainerPortSpec, ContainerRecord,
    ContainerResourceSpec, ContainerState, NewContainerSpec,
};
pub use containers_adv_ext::{
    compose_isolated_network_name, validate_and_parse_compose_yaml, ComposeServiceSpec,
    ComposeStackRecord, ContainerSleepPolicyRecord, ContainerSleepPolicySpec, ContainerWakeOutcome,
    CreateComposeStackSpec, GpuPassthroughRecord, HostGpuRecord, ParsedComposeStack,
    RegisterHostGpuSpec, SleepCheckOutcome,
};
pub use contracts_ext::{
    build_openapi_spec, canonical_registered_routes, evaluate_route_drift, list_sdk_artifacts,
    parse_terraform_input, terraform_provider_schema, DriftCheckReport, SdkArtifactMetadata,
    TerraformApplyResult, TerraformDestroyResult, TerraformPlanResult, TerraformPlannedChange,
    TerraformResourceInput, TerraformResourceRecord, CONTRACT_SPEC_VERSION, OPENAPI_VERSION,
    SUPPORTED_TERRAFORM_RESOURCES,
};
pub use cron::{CronJobRecord, CronJobState, CronOperation, CronOperationReservation};
pub use deep_observability::{
    ContinuousProfileSample, NewContinuousProfileSpec, NewSloBurnPolicySpec, SloBurnEvaluation,
    SloBurnPolicy,
};
pub use dev_portal::{
    NewPortalMarketplaceItemSpec, NewPushSubscriptionSpec, PortalMarketplaceItem,
    PushNotificationSub, PwaManifestConfig, UpsertPwaManifestSpec,
};
pub use distributed_gpu::{DistributedTrainJob, InterconnectFabric, NewDistributedTrainJobSpec};
pub use ebpf_guard::{
    EbpfBlockedEvent, EbpfPolicyMode, EbpfRuntimePolicy, EbpfSyscallEventSpec,
    NewEbpfRuntimePolicySpec,
};
pub use edge_functions::{
    EdgeFunction, EdgeInvocationRecord, EdgeKvEntry, EdgeKvNamespace, IsolateRuntime,
    NewEdgeFunctionSpec,
};
pub use federation::{
    ConsolidatedOrgInvoice, CrossOrgResourceLink, NewConsolidatedOrgInvoiceSpec,
    NewCrossOrgResourceLinkSpec, NewOrgRbacDelegationSpec, OrgRbacDelegation,
};
pub use finops::{
    FinOpsCostEntry, NewFinOpsCostSpec, NewSpotPlacementSpec, RightsizingAdvice, RightsizingInput,
    SpotPlacementHook,
};
pub use ga_ext::{
    evaluate_162_feature_closure, DrDrillStep, GaDomainClosureSummary, GaDrDrillRecord,
    GaReadinessAuditRecord, GaSecuritySweepRecord, GaSignoffRecord, GaSignoffSpec,
    GaSoakBenchmarkRecord, GaStatusSummary, RunDrDrillSpec, RunSoakBenchmarkSpec,
    SecuritySweepCheck, CATALOG_TOTAL_FEATURES, GA_RELEASE_VERSION,
};
pub use ga_v3::{
    GaV3ContinentDrDrill, GaV3ReleaseSignoff, GaV3ScaleBenchmark, GaV3StatusSummary,
    GA_V3_TARGET_VERSION,
};
pub use ga_v4::{GaV4PlanetBenchmark, GaV4ReleaseSignoff, GaV4StatusSummary, GA_V4_TARGET_VERSION};
pub use gameday_redteam::{
    ChaosGameDayV2, NewChaosGameDayV2Spec, NewRedTeamExerciseSpec, RedTeamExercise,
    V4HardeningGateReport,
};
pub use geo_dns::{
    GeoDnsFailoverMode, GeoDnsPolicy, GeoDnsTarget, GeoResolveCandidate, GeoResolveDecision,
    NewGeoDnsPolicySpec, PopHealthProbe,
};
pub use gitops::{GitOpsApp, GitOpsReconcileRun, NewGitOpsAppSpec};
pub use gpu_inference::{
    GpuPartitionMode, GpuSlice, InferenceEndpoint, InferenceEngine, InferenceTokenUsage,
    NewGpuSliceSpec, NewInferenceEndpointSpec,
};
pub use ha_db_clusters::{
    HaDbCluster, HaDbEngine, HaDbPitrRestore, HaDbReplica, HaDbReplicationMode, NewHaDbClusterSpec,
};
pub use ha_mig_ext::{
    is_valid_domain, parse_panel_manifest, ContainerAutoscaleEvent, ContainerAutoscalePolicy,
    HaFailoverEventRecord, HaPeerRecord, ImportedDnsRecord, ImportedDomainSpec,
    MigrationMailDnsMapping, MigrationManifestRecord, ParsedPanelManifest, RedactedTransportConfig,
};
pub use iac_parity::{IacDriftCheck, IacEngine, IacResourceState, NewIacResourceSpec};
pub use limits_ext::{
    compute_bandwidth_state, compute_quota_state, is_valid_apparmor_profile,
    is_valid_safe_abs_path, is_valid_systemd_slice, is_valid_unix_identifier,
    render_bandwidth_config, render_disk_quota_config, render_edge_optimization_config,
    render_isolation_config, BandwidthLimitRecord, BandwidthLimitSpec, BandwidthRenderedConfig,
    DiskQuotaRecord, DiskQuotaRenderedConfig, DiskQuotaSpec, EdgeOptimizationRecord,
    EdgeOptimizationRenderedConfig, EdgeOptimizationSpec, IsolationRenderedConfig,
    TenantIsolationRecord, TenantIsolationSpec, SUPPORTED_BANDWIDTH_DRIVERS,
    SUPPORTED_QUOTA_DRIVERS,
};
pub use live_migration::{
    LiveVolumeMigration, NewLiveVolumeMigrationSpec, ReplicationMirrorDriver,
};
pub use livepatch::{
    KernelLivepatchRecord, NewKernelLivepatchSpec, NodeDrainOperation, StartNodeDrainSpec,
};
pub use mail::{
    MailAliasRecord, MailDkimRecord, MailDomainDetails, MailDomainRecord, MailOperation,
    MailOperationReservation, MailResourceState, MailboxRecord,
};
pub use mesh_50k::{
    ContinentalSuperCell, GossipSyncBenchmark, NewContinentalSuperCellSpec, Run50kBenchmarkSpec,
    MAX_GOSSIP_CONVERGENCE_MS, MAX_P99_SYNC_LATENCY_MS, MIN_MESH_50K_NODES, MIN_MESH_50K_SITES,
};
pub use migrations::{MigrationPlanRecord, NewMigrationPlanSpec};
pub use mobility_ext::{
    AtomicProvisionOutcome, AtomicProvisionSpec, CompensationTraceEntry, NodeCapacityProfile,
    PlacementCandidate, PlacementScoreBreakdown, PlacementWeights, ProvisioningTransactionRecord,
    TransferStageStep, TxStepRecord, WorkloadPlacementRecord, WorkloadTransferOutcome,
    WorkloadTransferRecord, WorkloadTransferSpec,
};
pub use net_db_ext::{
    is_safe_readonly_sql, DbColumnInfo, DbTableSchema, DnsTemplateRecordSpec, DnsZoneTemplate,
    DnssecKeyRecord, MailDeliveryLog, MailSecurityPolicy,
};
pub use object_storage::{
    NewObjectBucketSpec, ObjectBucket, ObjectBucketKey, ObjectDriver, ObjectKeyPermission,
};
pub use oci_registry::{
    NewOciArtifactSpec, NewOciRepositorySpec, OciAdmissionDecision, OciArtifactManifest,
    OciRepository,
};
pub use otel_ext::{
    format_traceparent, is_valid_network_scope_kind, is_valid_otel_protocol,
    is_valid_prom_label_name, is_valid_scope_name, is_valid_span_kind, new_span_id, new_trace_id,
    parse_traceparent, NetworkTrafficSample, NetworkTrafficStreamResult, NewNetworkTrafficSample,
    NewOtelSpanSpec, OtelConfigSpec, OtelConfigView, OtelSpanRecord,
    PrometheusFederationAuthRecord, PrometheusFederationConfigSpec, PrometheusFederationConfigView,
    SUPPORTED_OTEL_PROTOCOLS, SUPPORTED_SPAN_KINDS,
};
pub use php_ext::{
    is_supported_php_version, render_php_fpm_pool_config, site_socket_path, tenant_pool_user,
    validate_php_extensions, validate_php_fpm_pool_spec, FpmProfilerSnapshot, FpmSlowLogEntry,
    PhpFpmPoolRecord, PhpFpmPoolSpec, PhpFpmRenderedConfig, PhpMyAdminAuditEntry,
    PhpMyAdminSessionRecord, PhpVersionInfo, SUPPORTED_PHP_EXTENSIONS, SUPPORTED_PHP_VERSIONS,
    SUPPORTED_PM_MODES,
};
pub use policy_engine::{
    AdmissionPolicy, NewAdmissionPolicySpec, PolicyEnforcement, PolicyEvaluationResult,
    PolicyLanguage,
};
pub use postgres_control::{
    ControlResourceBackend, LeaderHealth, LeaderLease, PgControlError, PostgresControlStore,
    ReplicationProgress, SqliteReplication,
};
pub use pq_crypto::{PqKemAlgorithm, PqSpiffeCertRotation, PqTlsPolicy};
pub use security::{
    ip_matches_cidr, valid_cidr, ApiTokenGovernanceVerdict, ApiTokenRecord, AuditLogEntry,
    OidcProviderRecord, SecretRotationRecord, SecurityPolicyRevisionRecord, SecurityRuleRecord,
    UserMfaRecord, WebAuthnCredentialRecord,
};
pub use siem_forensics::{
    ForensicsSnapshot, NewForensicsSnapshotSpec, NewSiemConnectorSpec, SiemConnector, SiemPlatform,
};
pub use slsa_l4::{SlsaAttestationL4, SupplyChainGateDecision, VexAdvisory, VexTriageStatus};
pub use sovereign_edge::{
    EdgeMeshPopState, EdgePartitionResync, NewSovereignEdgePopSpec, SovereignEdgePop,
};
pub use vector_store::{NewVectorCollectionSpec, RagIngestJob, VectorCollection, VectorEngine};
pub use zero_trust::{
    BastionSession, HardwareAuthPolicy, NewBastionSessionSpec, NewSpiffeIdentitySpec,
    SpiffeWorkloadIdentity,
};

pub use databases::{
    DatabaseEngine, DatabaseOperation, DatabaseOperationReservation, DatabaseRecord, DatabaseState,
    DatabaseUserRecord, DatabaseUserState,
};
pub use deployments::{
    DeploymentOperation, DeploymentOperationReservation, DeploymentProjectRecord,
    DeploymentProjectState, DeploymentRevisionRecord, DeploymentRevisionState,
    NewDeploymentProjectSpec, PromoteDeploymentSpec,
};
pub use dns::{
    BoundDnsApplyReservation, DnsOperation, DnsOperationReservation, DnsRecordEntry,
    DnsRecordMutation, DnsZoneRecord, DnsZoneState, DnsZoneWithRecords,
};
pub use telemetry::{
    CheckTransition, ConnectorDelivery, ConnectorForDispatch, ConnectorRecord, IncidentRecord,
    MetricHistoryPoint, NetworkCheck, NewNetworkCheck, ResourceSample, StatusPageConfig,
};
pub use tls::{
    WebsiteTlsMode, WebsiteTlsOperation, WebsiteTlsOperationReservation, WebsiteTlsRecord,
    WebsiteTlsState,
};
pub use websites::{
    WebsiteEdgePolicy, WebsiteOperation, WebsiteOperationReservation, WebsiteRecord, WebsiteSpec,
    WebsiteState, WebsiteWafPolicy,
};
pub use wordpress::{
    NewWordPressInstallSpec, UpdateWordPressSpec, WordPressInstanceRecord, WordPressOperation,
    WordPressReservation, WordPressState,
};
pub use wp_fleet_ext::{
    UpsertWpExtensionSpec, WpAutoUpdateRunRecord, WpChecksumRepairRecord, WpCveFinding,
    WpCveScanRecord, WpExtensionKind, WpExtensionRecord, WpFleetSiteSummary, WpFleetSummary,
    WpInstanceConfigRecord, WpStagingCloneRecord, WpUrlRewriteRecord,
};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum OwnershipMode {
    TenantOwned,
    PlatformManaged,
    ExternallyManaged,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ResourceRecord {
    pub tenant_id: Uuid,
    pub resource_id: Uuid,
    pub ownership_mode: OwnershipMode,
    pub revision: u64,
    pub desired_state: serde_json::Value,
    pub observed_state: Option<serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeRecord {
    pub node_id: Uuid,
    pub name: String,
    pub created_at: String,
    pub last_heartbeat: String,
    pub revoked: bool,
    pub revoked_at: Option<String>,
    pub eligible: bool,
    pub scope: String,
}

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("Database error: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("Conflict: expected revision {expected}, but found {actual}")]
    Conflict { expected: u64, actual: u64 },
    #[error("Resource not found: {0}")]
    NotFound(Uuid),
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Parse error: {0}")]
    Parse(String),
    #[error("Website not found: {0}")]
    WebsiteNotFound(Uuid),
    #[error("Website request conflicts with existing state")]
    WebsiteConflict,
    #[error("Website operation is still in progress")]
    WebsiteOperationInProgress,
    #[error("Idempotency key was reused for a different operation")]
    IdempotencyConflict,
    #[error("Database request conflicts with existing state: {0}")]
    DatabaseConflict(String),
    #[error("Database operation is still in progress")]
    DatabaseOperationInProgress,
    #[error("Container not found: {0}")]
    ContainerNotFound(Uuid),
    #[error("Container request conflicts with existing state: {0}")]
    ContainerConflict(String),
    #[error("Container operation is still in progress")]
    ContainerOperationInProgress,
    #[error("Mail request conflicts with existing state: {0}")]
    MailConflict(String),
    #[error("Mail operation is still in progress")]
    MailOperationInProgress,
    #[error("GA qualification gate blocked: {0}")]
    GaGateBlocked(String),

    #[error("Node backend unavailable or not safely activated")]
    NodeBackend,
    #[error("Cron backend unavailable or not safely activated")]
    CronBackend,
    #[error("Database backend unavailable or not safely activated")]
    DatabaseBackend,
    #[error("Website backend unavailable or not safely activated")]
    WebsiteBackend,
}

pub struct ControlStore {
    conn: Connection,
    node_backend: Option<std::sync::Mutex<PostgresControlStore>>,
    cron_backend: Option<std::sync::Mutex<PostgresControlStore>>,
    website_backend: Option<std::sync::Mutex<PostgresControlStore>>,
    database_backend: Option<std::sync::Mutex<PostgresControlStore>>,
}

impl ControlStore {
    pub fn new<P: AsRef<Path>>(path: P) -> Result<Self, StoreError> {
        let mut conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        Self::run_migrations(&mut conn)?;
        let store = Self {
            conn,
            node_backend: None,
            cron_backend: None,
            website_backend: None,
            database_backend: None,
        };
        store.ensure_admin_ext_tables()?;
        store.conn.execute_batch(include_str!("billing.sql"))?;
        Ok(store)
    }

    pub fn new_in_memory() -> Result<Self, StoreError> {
        let mut conn = Connection::open_in_memory()?;
        Self::run_migrations(&mut conn)?;
        let store = Self {
            conn,
            node_backend: None,
            cron_backend: None,
            website_backend: None,
            database_backend: None,
        };
        store.ensure_admin_ext_tables()?;
        store.conn.execute_batch(include_str!("billing.sql"))?;
        Ok(store)
    }

    fn run_migrations(conn: &mut Connection) -> Result<(), StoreError> {
        let tx = conn.transaction()?;
        let user_version: u32 = tx.pragma_query_value(None, "user_version", |row| row.get(0))?;

        if user_version < 1 {
            tx.execute(
                r#"
                CREATE TABLE resources (
                    resource_id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    ownership_mode TEXT NOT NULL,
                    revision INTEGER NOT NULL,
                    desired_state TEXT NOT NULL,
                    observed_state TEXT
                );
                "#,
                [],
            )?;
            tx.execute(
                "CREATE INDEX idx_resources_tenant_id ON resources (tenant_id);",
                [],
            )?;
            tx.pragma_update(None, "user_version", 1)?;
        }

        if user_version < 2 {
            tx.execute_batch(
                r#"
                CREATE TABLE nodes (
                    node_id TEXT PRIMARY KEY,
                    name TEXT NOT NULL,
                    token_hash TEXT NOT NULL,
                    created_at TEXT NOT NULL,
                    last_heartbeat TEXT NOT NULL
                );
                CREATE INDEX idx_nodes_name ON nodes (name);
                "#,
            )?;
            tx.pragma_update(None, "user_version", 2)?;
        }

        if user_version < 3 {
            tx.execute_batch(
                r#"
                CREATE TABLE websites (
                    site_id TEXT PRIMARY KEY,
                    domain TEXT NOT NULL COLLATE NOCASE UNIQUE,
                    spec TEXT NOT NULL,
                    state TEXT NOT NULL CHECK (state IN ('provisioning', 'active', 'failed', 'deleting')),
                    last_error TEXT,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    operation_request_id TEXT NOT NULL,
                    job_id TEXT,
                    tenant_id TEXT NOT NULL
                );
                CREATE INDEX idx_websites_state ON websites (state);
                CREATE INDEX idx_websites_tenant_id ON websites (tenant_id);
                CREATE TABLE website_operations (
                    idempotency_key TEXT PRIMARY KEY,
                    fingerprint TEXT NOT NULL,
                    operation TEXT NOT NULL CHECK (operation IN ('site.apply', 'site.delete')),
                    site_id TEXT NOT NULL,
                    request_id TEXT NOT NULL,
                    site_snapshot TEXT NOT NULL,
                    job_id TEXT,
                    previous_site_snapshot TEXT
                );
                CREATE INDEX idx_website_operations_site_id ON website_operations (site_id);
                "#,
            )?;
            tx.pragma_update(None, "user_version", 3)?;
        }

        if user_version < 4 {
            let has_tenant_id = {
                let mut statement = tx.prepare("PRAGMA table_info(websites)")?;
                let rows = statement.query_map([], |row| row.get::<_, String>(1))?;
                rows.collect::<Result<Vec<_>, _>>()?
                    .iter()
                    .any(|name| name == "tenant_id")
            };
            if !has_tenant_id {
                let website_count: i64 =
                    tx.query_row("SELECT COUNT(*) FROM websites", [], |row| row.get(0))?;
                let operation_count: i64 =
                    tx.query_row("SELECT COUNT(*) FROM website_operations", [], |row| {
                        row.get(0)
                    })?;
                if website_count > 0 || operation_count > 0 {
                    return Err(StoreError::Parse(
                        "website data exists without tenant ownership; migration stopped without changing it"
                            .to_string(),
                    ));
                }
                tx.execute_batch(
                    "ALTER TABLE websites ADD COLUMN tenant_id TEXT NOT NULL DEFAULT '';",
                )?;
            }
            tx.execute_batch(
                "CREATE INDEX IF NOT EXISTS idx_websites_tenant_id ON websites (tenant_id);",
            )?;
            tx.pragma_update(None, "user_version", 4)?;
        }

        if user_version < 5 {
            tx.execute_batch(
                r#"
                CREATE TABLE website_tls (
                    site_id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    mode TEXT NOT NULL CHECK (mode IN ('custom_pem', 'acme_http01')),
                    state TEXT NOT NULL CHECK (state IN ('disabled', 'provisioning', 'active', 'failed', 'deleting')),
                    acme_directory_url TEXT,
                    contact_email TEXT,
                    last_error TEXT,
                    last_operation TEXT,
                    last_request_id TEXT,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );
                CREATE INDEX idx_website_tls_tenant_id ON website_tls (tenant_id);
                CREATE TABLE website_tls_operations (
                    idempotency_key TEXT PRIMARY KEY,
                    fingerprint TEXT NOT NULL,
                    operation TEXT NOT NULL CHECK (operation IN ('tls.apply', 'tls.delete')),
                    site_id TEXT NOT NULL,
                    request_id TEXT NOT NULL,
                    tls_snapshot TEXT NOT NULL,
                    job_id TEXT,
                    previous_tls_snapshot TEXT
                );
                CREATE INDEX idx_website_tls_operations_site_id ON website_tls_operations (site_id);
                "#,
            )?;
            tx.pragma_update(None, "user_version", 5)?;
        }

        if user_version < 6 {
            tx.execute_batch(
                r#"
                CREATE TABLE databases (
                    database_id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    name TEXT NOT NULL,
                    engine TEXT NOT NULL CHECK (engine IN ('postgresql', 'mariadb')),
                    state TEXT NOT NULL CHECK (state IN ('creating', 'ready', 'failed', 'deleting')),
                    last_error TEXT,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    operation_request_id TEXT NOT NULL
                );
                CREATE UNIQUE INDEX idx_databases_name_engine ON databases (LOWER(name), engine);
                CREATE INDEX idx_databases_tenant_id ON databases (tenant_id);
                CREATE TABLE database_users (
                    user_id TEXT PRIMARY KEY,
                    database_id TEXT NOT NULL,
                    tenant_id TEXT NOT NULL,
                    username TEXT NOT NULL,
                    state TEXT NOT NULL CHECK (state IN ('creating', 'ready', 'failed')),
                    last_error TEXT,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    operation_request_id TEXT NOT NULL
                );
                CREATE UNIQUE INDEX idx_database_users_db_username ON database_users (database_id, LOWER(username));
                CREATE TABLE database_operations (
                    idempotency_key TEXT PRIMARY KEY,
                    fingerprint TEXT NOT NULL,
                    operation TEXT NOT NULL CHECK (operation IN ('database.apply', 'database.delete', 'database.user.create')),
                    database_id TEXT NOT NULL,
                    request_id TEXT NOT NULL,
                    snapshot TEXT NOT NULL,
                    user_snapshot TEXT,
                    job_id TEXT
                );
                "#,
            )?;
            tx.pragma_update(None, "user_version", 6)?;
        }

        if user_version < 7 {
            tx.execute_batch(
                r#"
                CREATE TABLE backups (
                    backup_id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    archive_key TEXT NOT NULL,
                    target_json TEXT NOT NULL,
                    destination_kind TEXT NOT NULL CHECK (destination_kind IN ('local', 's3')),
                    destination_summary TEXT NOT NULL,
                    state TEXT NOT NULL CHECK (state IN ('creating', 'ready', 'restoring', 'failed')),
                    manifest_sha256 TEXT,
                    last_error TEXT,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    operation_request_id TEXT NOT NULL
                );
                CREATE INDEX idx_backups_tenant_id ON backups (tenant_id);
                CREATE TABLE backup_operations (
                    idempotency_key TEXT PRIMARY KEY,
                    fingerprint TEXT NOT NULL,
                    operation TEXT NOT NULL CHECK (operation IN ('backup.create', 'backup.restore')),
                    backup_id TEXT NOT NULL,
                    request_id TEXT NOT NULL,
                    snapshot TEXT NOT NULL,
                    job_id TEXT
                );
                "#,
            )?;
            tx.pragma_update(None, "user_version", 7)?;
        }

        if user_version < 8 {
            tx.execute_batch(
                r#"
                CREATE TABLE dns_zones (
                    zone_id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    domain TEXT NOT NULL COLLATE NOCASE UNIQUE,
                    serial INTEGER NOT NULL,
                    default_ttl INTEGER NOT NULL,
                    state TEXT NOT NULL CHECK (state IN ('provisioning', 'ready', 'failed', 'deleting')),
                    last_error TEXT,
                    last_probe_result TEXT,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    operation_request_id TEXT NOT NULL
                );
                CREATE INDEX idx_dns_zones_tenant_id ON dns_zones (tenant_id);
                CREATE TABLE dns_records (
                    record_id TEXT PRIMARY KEY,
                    zone_id TEXT NOT NULL,
                    tenant_id TEXT NOT NULL,
                    name TEXT NOT NULL,
                    record_type TEXT NOT NULL CHECK (record_type IN ('A', 'AAAA', 'CNAME', 'MX', 'TXT')),
                    value TEXT NOT NULL,
                    ttl INTEGER NOT NULL,
                    priority INTEGER,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );
                CREATE INDEX idx_dns_records_zone_id ON dns_records (zone_id);
                CREATE TABLE dns_operations (
                    idempotency_key TEXT PRIMARY KEY,
                    fingerprint TEXT NOT NULL,
                    operation TEXT NOT NULL CHECK (operation IN ('dns.zone.apply', 'dns.zone.delete', 'dns.probe')),
                    zone_id TEXT NOT NULL,
                    request_id TEXT NOT NULL,
                    snapshot TEXT NOT NULL,
                    job_id TEXT
                );
                "#,
            )?;
            tx.pragma_update(None, "user_version", 8)?;
        }

        if user_version < 9 {
            tx.execute_batch(
                r#"
                CREATE TABLE cron_jobs (
                    cron_id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    name TEXT NOT NULL,
                    schedule TEXT NOT NULL,
                    command TEXT NOT NULL,
                    enabled INTEGER NOT NULL,
                    state TEXT NOT NULL CHECK (state IN ('provisioning', 'ready', 'failed', 'deleting')),
                    last_run_at TEXT,
                    last_run_status TEXT,
                    last_error TEXT,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    operation_request_id TEXT NOT NULL
                );
                CREATE INDEX idx_cron_jobs_tenant_id ON cron_jobs (tenant_id);
                CREATE TABLE cron_operations (
                    idempotency_key TEXT PRIMARY KEY,
                    fingerprint TEXT NOT NULL,
                    operation TEXT NOT NULL CHECK (operation IN ('cron.apply', 'cron.delete', 'cron.run_now')),
                    cron_id TEXT NOT NULL,
                    request_id TEXT NOT NULL,
                    snapshot TEXT NOT NULL,
                    job_id TEXT
                );
                "#,
            )?;
            tx.pragma_update(None, "user_version", 9)?;
        }

        if user_version < 10 {
            tx.execute_batch(
                r#"
                CREATE TABLE api_tokens (
                    token_id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    user_id TEXT NOT NULL,
                    name TEXT NOT NULL,
                    token_hash TEXT NOT NULL UNIQUE,
                    scopes_json TEXT NOT NULL,
                    created_at TEXT NOT NULL,
                    revoked_at TEXT
                );
                CREATE INDEX idx_api_tokens_tenant_id ON api_tokens (tenant_id);
                CREATE TABLE audit_logs (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    actor_id TEXT NOT NULL,
                    action TEXT NOT NULL,
                    resource_type TEXT NOT NULL,
                    resource_id TEXT NOT NULL,
                    outcome TEXT NOT NULL,
                    detail TEXT,
                    created_at TEXT NOT NULL
                );
                CREATE INDEX idx_audit_logs_tenant_id ON audit_logs (tenant_id);
                CREATE TABLE user_mfa (
                    user_id TEXT PRIMARY KEY,
                    totp_secret TEXT NOT NULL,
                    enabled INTEGER NOT NULL DEFAULT 0,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );
                CREATE TABLE security_rules (
                    rule_id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    rule_type TEXT NOT NULL,
                    target TEXT NOT NULL,
                    action TEXT NOT NULL,
                    description TEXT NOT NULL,
                    created_at TEXT NOT NULL
                );
                CREATE INDEX idx_security_rules_tenant_id ON security_rules (tenant_id);
                "#,
            )?;
            tx.pragma_update(None, "user_version", 10)?;
        }

        if user_version < 11 {
            let has_nodes_table: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'nodes')",
                [],
                |row| row.get(0),
            )?;
            if has_nodes_table {
                let has_nodes_tenant_id: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM pragma_table_info('nodes') WHERE name = 'tenant_id')",
                    [],
                    |row| row.get(0),
                )?;
                if !has_nodes_tenant_id {
                    tx.execute("ALTER TABLE nodes ADD COLUMN tenant_id TEXT", [])?;
                }
            }
            tx.execute_batch(
                r#"
                CREATE TABLE mail_domains (
                    domain_id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    node_id TEXT NOT NULL,
                    domain TEXT NOT NULL UNIQUE,
                    dns_zone_id TEXT,
                    active INTEGER NOT NULL DEFAULT 1,
                    state TEXT NOT NULL CHECK (state IN ('provisioning', 'ready', 'failed', 'deleting')),
                    desired_revision INTEGER NOT NULL DEFAULT 1,
                    queued_revision INTEGER,
                    applied_revision INTEGER,
                    failed_revision INTEGER,
                    pending_job_id TEXT,
                    last_error TEXT,
                    operation_request_id TEXT NOT NULL,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );
                CREATE INDEX idx_mail_domains_tenant_id ON mail_domains (tenant_id);
                CREATE INDEX idx_mail_domains_node_id ON mail_domains (node_id);

                CREATE TABLE mail_mailboxes (
                    mailbox_id TEXT PRIMARY KEY,
                    domain_id TEXT NOT NULL,
                    tenant_id TEXT NOT NULL,
                    address TEXT NOT NULL UNIQUE,
                    local_part TEXT NOT NULL,
                    quota_bytes INTEGER NOT NULL,
                    active INTEGER NOT NULL DEFAULT 1,
                    password_hash TEXT NOT NULL,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );
                CREATE INDEX idx_mail_mailboxes_domain_id ON mail_mailboxes (domain_id);
                CREATE INDEX idx_mail_mailboxes_tenant_id ON mail_mailboxes (tenant_id);

                CREATE TABLE mail_aliases (
                    alias_id TEXT PRIMARY KEY,
                    domain_id TEXT NOT NULL,
                    tenant_id TEXT NOT NULL,
                    source TEXT NOT NULL UNIQUE,
                    destinations_json TEXT NOT NULL,
                    active INTEGER NOT NULL DEFAULT 1,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );
                CREATE INDEX idx_mail_aliases_domain_id ON mail_aliases (domain_id);
                CREATE INDEX idx_mail_aliases_tenant_id ON mail_aliases (tenant_id);

                CREATE TABLE mail_dkim_keys (
                    domain_id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    selector TEXT NOT NULL,
                    enabled INTEGER NOT NULL DEFAULT 1,
                    dns_zone_id TEXT,
                    public_key_pem TEXT,
                    txt_record TEXT,
                    state TEXT NOT NULL CHECK (state IN ('provisioning', 'ready', 'failed', 'deleting')),
                    queued_revision INTEGER,
                    applied_revision INTEGER,
                    failed_revision INTEGER,
                    pending_job_id TEXT,
                    last_error TEXT,
                    operation_request_id TEXT NOT NULL,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );
                CREATE INDEX idx_mail_dkim_keys_tenant_id ON mail_dkim_keys (tenant_id);

                CREATE TABLE mail_operations (
                    idempotency_key TEXT PRIMARY KEY,
                    fingerprint TEXT NOT NULL,
                    operation TEXT NOT NULL CHECK (operation IN ('mail.domain.apply', 'mail.domain.delete', 'mail.dkim.apply')),
                    domain_id TEXT NOT NULL,
                    request_id TEXT NOT NULL,
                    revision INTEGER NOT NULL,
                    snapshot TEXT NOT NULL,
                    job_id TEXT
                );
                CREATE INDEX idx_mail_operations_request_id ON mail_operations (request_id);
                "#,
            )?;
            tx.pragma_update(None, "user_version", 11)?;
        }

        if user_version < 12 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS containers (
                    container_id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    node_id TEXT,
                    name TEXT NOT NULL,
                    image TEXT NOT NULL,
                    ports TEXT NOT NULL,
                    resources TEXT NOT NULL,
                    env TEXT NOT NULL,
                    command TEXT NOT NULL,
                    restart_policy TEXT NOT NULL,
                    state TEXT NOT NULL CHECK (state IN ('provisioning', 'starting', 'running', 'stopping', 'stopped', 'restarting', 'deleting', 'failed')),
                    last_error TEXT,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    operation_request_id TEXT NOT NULL,
                    UNIQUE (tenant_id, name)
                );
                CREATE INDEX IF NOT EXISTS idx_containers_tenant ON containers (tenant_id);
                CREATE INDEX IF NOT EXISTS idx_containers_state ON containers (state);
                CREATE TABLE IF NOT EXISTS container_operations (
                    idempotency_key TEXT PRIMARY KEY,
                    fingerprint TEXT NOT NULL,
                    operation TEXT NOT NULL,
                    container_id TEXT NOT NULL,
                    request_id TEXT NOT NULL UNIQUE,
                    job_id TEXT,
                    snapshot TEXT NOT NULL
                );
                "#,
            )?;
            tx.pragma_update(None, "user_version", 12)?;
        }

        if user_version < 13 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS deployment_projects (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    node_id TEXT NOT NULL,
                    name TEXT NOT NULL,
                    site_id TEXT,
                    domain TEXT,
                    container_port INTEGER NOT NULL,
                    health_path TEXT NOT NULL,
                    active_revision_id TEXT,
                    active_revision_number INTEGER,
                    active_host_port INTEGER,
                    previous_revision_id TEXT,
                    previous_revision_number INTEGER,
                    state TEXT NOT NULL CHECK (state IN ('idle', 'promoting', 'rolling_back', 'ready', 'failed', 'uncertain')),
                    pending_job_id TEXT,
                    last_error TEXT,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    UNIQUE (tenant_id, name)
                );
                CREATE INDEX IF NOT EXISTS idx_deployment_projects_tenant ON deployment_projects (tenant_id);
                CREATE TABLE IF NOT EXISTS deployment_revisions (
                    id TEXT PRIMARY KEY,
                    project_id TEXT NOT NULL,
                    tenant_id TEXT NOT NULL,
                    revision_number INTEGER NOT NULL,
                    image_digest TEXT NOT NULL,
                    source_ref TEXT,
                    source_commit TEXT,
                    env_json TEXT NOT NULL,
                    cpu_millicores INTEGER NOT NULL,
                    memory_bytes INTEGER NOT NULL,
                    host_port INTEGER,
                    container_name TEXT NOT NULL,
                    state TEXT NOT NULL CHECK (state IN ('queued', 'staging', 'active', 'retained', 'failed', 'rolled_back', 'uncertain')),
                    job_id TEXT,
                    error_text TEXT,
                    created_at TEXT NOT NULL,
                    promoted_at TEXT,
                    UNIQUE (project_id, revision_number)
                );
                CREATE INDEX IF NOT EXISTS idx_deployment_revisions_project ON deployment_revisions (project_id);
                CREATE TABLE IF NOT EXISTS deployment_operations (
                    idempotency_key TEXT PRIMARY KEY,
                    fingerprint TEXT NOT NULL,
                    tenant_id TEXT NOT NULL,
                    project_id TEXT NOT NULL,
                    revision_id TEXT NOT NULL,
                    operation TEXT NOT NULL,
                    job_id TEXT NOT NULL UNIQUE,
                    created_at TEXT NOT NULL
                );
                "#,
            )?;
            tx.pragma_update(None, "user_version", 13)?;
        }
        if user_version < 14 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS wordpress_instances (
                    instance_id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    node_id TEXT NOT NULL,
                    site_id TEXT NOT NULL,
                    database_id TEXT NOT NULL,
                    domain TEXT NOT NULL COLLATE NOCASE,
                    title TEXT NOT NULL,
                    admin_user TEXT NOT NULL,
                    admin_email TEXT NOT NULL,
                    runtime_version TEXT NOT NULL,
                    container_image TEXT NOT NULL,
                    container_name TEXT NOT NULL,
                    host_port INTEGER NOT NULL,
                    state TEXT NOT NULL CHECK (state IN ('provisioning', 'active', 'updating', 'restoring', 'failed', 'deleted')),
                    last_restore_point_id TEXT,
                    wp_admin_url TEXT,
                    last_error TEXT,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    operation_request_id TEXT NOT NULL,
                    job_id TEXT
                );
                CREATE INDEX IF NOT EXISTS idx_wordpress_instances_tenant ON wordpress_instances (tenant_id);
                CREATE INDEX IF NOT EXISTS idx_wordpress_instances_domain ON wordpress_instances (domain);
                CREATE TABLE IF NOT EXISTS wordpress_operations (
                    idempotency_key TEXT PRIMARY KEY,
                    fingerprint TEXT NOT NULL,
                    tenant_id TEXT NOT NULL,
                    instance_id TEXT NOT NULL,
                    operation TEXT NOT NULL CHECK (operation IN ('install', 'update', 'delete')),
                    job_id TEXT NOT NULL UNIQUE,
                    created_at TEXT NOT NULL
                );
                "#,
            )?;
            tx.pragma_update(None, "user_version", 14)?;
        }
        if user_version < 15 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS backup_schedules (
                    schedule_id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    name TEXT NOT NULL,
                    cron_expr TEXT NOT NULL,
                    timezone TEXT NOT NULL,
                    target_json TEXT NOT NULL,
                    destination_kind TEXT NOT NULL,
                    destination_summary TEXT NOT NULL,
                    retention_count INTEGER NOT NULL,
                    overlap_policy TEXT NOT NULL CHECK (overlap_policy IN ('skip', 'queue', 'cancel_previous')),
                    enabled INTEGER NOT NULL DEFAULT 1,
                    last_run_at TEXT,
                    next_run_at TEXT,
                    last_status TEXT NOT NULL DEFAULT 'idle' CHECK (last_status IN ('idle', 'running', 'succeeded', 'failed', 'skipped', 'cancelled')),
                    last_error TEXT,
                    active_job_id TEXT,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_backup_schedules_tenant ON backup_schedules (tenant_id);
                CREATE TABLE IF NOT EXISTS backup_schedule_runs (
                    run_id TEXT PRIMARY KEY,
                    schedule_id TEXT NOT NULL,
                    tenant_id TEXT NOT NULL,
                    slot_key TEXT NOT NULL,
                    backup_id TEXT,
                    job_id TEXT,
                    status TEXT NOT NULL CHECK (status IN ('running', 'succeeded', 'failed', 'skipped', 'cancelled')),
                    started_at TEXT NOT NULL,
                    finished_at TEXT,
                    error_text TEXT,
                    UNIQUE (schedule_id, slot_key)
                );
                CREATE INDEX IF NOT EXISTS idx_backup_schedule_runs_schedule ON backup_schedule_runs (schedule_id);
                "#,
            )?;
            tx.pragma_update(None, "user_version", 15)?;
        }
        if user_version < 16 {
            let has_nodes: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'nodes')",
                [],
                |row| row.get(0),
            )?;
            if has_nodes {
                tx.execute_batch(
                    r#"
                    ALTER TABLE nodes ADD COLUMN revoked INTEGER NOT NULL DEFAULT 0;
                    ALTER TABLE nodes ADD COLUMN revoked_at TEXT;
                    ALTER TABLE nodes ADD COLUMN eligible INTEGER NOT NULL DEFAULT 1;
                    ALTER TABLE nodes ADD COLUMN scope TEXT NOT NULL DEFAULT 'general';
                    "#,
                )?;
            }
            tx.pragma_update(None, "user_version", 16)?;
        }
        if user_version < 17 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS security_policy_revisions (
                    revision_id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    node_id TEXT NOT NULL,
                    revision_number INTEGER NOT NULL,
                    rules_json TEXT NOT NULL,
                    state TEXT NOT NULL CHECK (state IN ('preview', 'pending_confirm', 'confirmed', 'rolled_back', 'failed')),
                    confirm_deadline TEXT,
                    last_error TEXT,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    UNIQUE (tenant_id, node_id, revision_number)
                );
                CREATE INDEX IF NOT EXISTS idx_sec_policy_tenant_node ON security_policy_revisions (tenant_id, node_id);
                CREATE TABLE IF NOT EXISTS secret_rotations (
                    rotation_id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    node_id TEXT NOT NULL,
                    secret_scope TEXT NOT NULL,
                    target_name TEXT NOT NULL,
                    recovery_point_id TEXT NOT NULL,
                    state TEXT NOT NULL CHECK (state IN ('rotating', 'completed', 'rolled_back', 'failed')),
                    last_error TEXT,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_secret_rotations_tenant ON secret_rotations (tenant_id);
                "#,
            )?;
            tx.pragma_update(None, "user_version", 17)?;
        }
        if user_version < 18 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS migration_plans (
                    plan_id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    node_id TEXT NOT NULL,
                    source_profile TEXT NOT NULL,
                    domain TEXT NOT NULL,
                    database_name TEXT NOT NULL,
                    expected_sha256 TEXT NOT NULL,
                    preflight_json TEXT NOT NULL,
                    unsupported_count INTEGER NOT NULL DEFAULT 0,
                    approved INTEGER NOT NULL DEFAULT 0,
                    plan_revision INTEGER NOT NULL DEFAULT 1,
                    state TEXT NOT NULL CHECK (state IN ('draft', 'approved', 'staging', 'staged', 'cutting_over', 'active', 'rolled_back', 'failed')),
                    checkpoint TEXT NOT NULL,
                    last_error TEXT,
                    job_id TEXT,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_migration_plans_tenant ON migration_plans (tenant_id);
                "#,
            )?;
            tx.pragma_update(None, "user_version", 18)?;
        }
        if user_version < 19 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS terraform_resources (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    address TEXT NOT NULL,
                    resource_type TEXT NOT NULL,
                    resource_name TEXT NOT NULL,
                    attributes_json TEXT NOT NULL,
                    state_serial INTEGER NOT NULL,
                    status TEXT NOT NULL,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    UNIQUE (tenant_id, address)
                );
                CREATE INDEX IF NOT EXISTS idx_terraform_resources_tenant ON terraform_resources (tenant_id);
                CREATE TABLE IF NOT EXISTS terraform_runs (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    action TEXT NOT NULL CHECK (action IN ('plan', 'apply', 'destroy')),
                    summary TEXT NOT NULL,
                    to_add INTEGER NOT NULL DEFAULT 0,
                    to_change INTEGER NOT NULL DEFAULT 0,
                    to_destroy INTEGER NOT NULL DEFAULT 0,
                    state_serial INTEGER NOT NULL,
                    created_at TEXT NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_terraform_runs_tenant ON terraform_runs (tenant_id);
                CREATE TABLE IF NOT EXISTS contract_drift_checks (
                    id TEXT PRIMARY KEY,
                    contract_version TEXT NOT NULL,
                    zero_drift INTEGER NOT NULL,
                    checked_routes INTEGER NOT NULL,
                    documented_routes INTEGER NOT NULL,
                    missing_in_spec_json TEXT NOT NULL,
                    extra_in_spec_json TEXT NOT NULL,
                    spec_sha256 TEXT NOT NULL,
                    checked_at TEXT NOT NULL
                );
                "#,
            )?;
            tx.pragma_update(None, "user_version", 19)?;
        }
        if user_version < 20 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS ga_soak_benchmarks (
                    id TEXT PRIMARY KEY,
                    tenant_count INTEGER NOT NULL,
                    ops_total INTEGER NOT NULL,
                    websites_ops INTEGER NOT NULL,
                    databases_ops INTEGER NOT NULL,
                    containers_ops INTEGER NOT NULL,
                    telemetry_ops INTEGER NOT NULL,
                    p95_ms REAL NOT NULL,
                    p99_ms REAL NOT NULL,
                    error_rate_pct REAL NOT NULL,
                    slo_passed INTEGER NOT NULL,
                    executed_by TEXT NOT NULL,
                    executed_at TEXT NOT NULL
                );
                CREATE TABLE IF NOT EXISTS ga_dr_drills (
                    id TEXT PRIMARY KEY,
                    source_region TEXT NOT NULL,
                    target_region TEXT NOT NULL,
                    backup_manifest_sha256 TEXT NOT NULL,
                    restored_nodes INTEGER NOT NULL,
                    promoted_leader_id TEXT NOT NULL,
                    zero_data_loss INTEGER NOT NULL,
                    post_dr_healthy INTEGER NOT NULL,
                    rto_seconds REAL NOT NULL,
                    rpo_seconds REAL NOT NULL,
                    passed INTEGER NOT NULL,
                    steps_json TEXT NOT NULL,
                    executed_by TEXT NOT NULL,
                    executed_at TEXT NOT NULL
                );
                CREATE TABLE IF NOT EXISTS ga_security_sweeps (
                    id TEXT PRIMARY KEY,
                    checks_json TEXT NOT NULL,
                    passed_count INTEGER NOT NULL,
                    total_count INTEGER NOT NULL,
                    all_passed INTEGER NOT NULL,
                    executed_by TEXT NOT NULL,
                    executed_at TEXT NOT NULL
                );
                CREATE TABLE IF NOT EXISTS ga_signoffs (
                    id TEXT PRIMARY KEY,
                    release_version TEXT NOT NULL,
                    soak_benchmark_id TEXT NOT NULL,
                    dr_drill_id TEXT NOT NULL,
                    security_sweep_id TEXT NOT NULL,
                    catalog_total_features INTEGER NOT NULL,
                    catalog_closed_features INTEGER NOT NULL,
                    catalog_closure_pct REAL NOT NULL,
                    signed_off_by TEXT NOT NULL,
                    notes TEXT NOT NULL,
                    signed_off_at TEXT NOT NULL
                );
                "#,
            )?;
            tx.pragma_update(None, "user_version", 20)?;
        }

        if user_version < 21 {
            tx.execute_batch(
                "CREATE TABLE IF NOT EXISTS node_heartbeat_nonces (
                    node_id TEXT NOT NULL,
                    nonce TEXT NOT NULL,
                    expires_at INTEGER NOT NULL,
                    PRIMARY KEY (node_id, nonce)
                );
                CREATE INDEX IF NOT EXISTS idx_node_heartbeat_nonce_expiry
                ON node_heartbeat_nonces (expires_at);",
            )?;
            tx.pragma_update(None, "user_version", 21)?;
        }

        if user_version < 22 {
            tx.execute_batch(
                "ALTER TABLE backup_schedules ADD COLUMN bound_node_id TEXT;
                 CREATE INDEX IF NOT EXISTS idx_backup_schedules_due
                 ON backup_schedules (enabled, next_run_at) WHERE bound_node_id IS NOT NULL;",
            )?;
            tx.pragma_update(None, "user_version", 22)?;
        }

        if user_version < 23 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS geo_dns_policies (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    zone_id TEXT NOT NULL,
                    fqdn TEXT NOT NULL,
                    mode TEXT NOT NULL,
                    targets_json TEXT NOT NULL,
                    failover_threshold_ms INTEGER NOT NULL,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    UNIQUE (tenant_id, fqdn)
                );
                CREATE INDEX IF NOT EXISTS idx_geo_dns_policies_tenant
                ON geo_dns_policies (tenant_id, fqdn);
                CREATE TABLE IF NOT EXISTS pop_health_probes (
                    tenant_id TEXT NOT NULL,
                    pop_id TEXT NOT NULL,
                    region TEXT NOT NULL,
                    healthy INTEGER NOT NULL,
                    latency_ms INTEGER NOT NULL,
                    checked_at TEXT NOT NULL,
                    PRIMARY KEY (tenant_id, pop_id)
                );
                "#,
            )?;
            tx.pragma_update(None, "user_version", 23)?;
        }

        if user_version < 24 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS spiffe_identities (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    spiffe_id TEXT NOT NULL,
                    trust_domain TEXT NOT NULL,
                    mtls_enforced INTEGER NOT NULL,
                    cert_serial TEXT NOT NULL,
                    expires_at TEXT NOT NULL,
                    revoked INTEGER NOT NULL DEFAULT 0,
                    created_at TEXT NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_spiffe_identities_tenant
                ON spiffe_identities (tenant_id, created_at);
                CREATE TABLE IF NOT EXISTS hardware_auth_policies (
                    tenant_id TEXT PRIMARY KEY,
                    require_fido2_for_root INTEGER NOT NULL,
                    require_pkcs11_hsm INTEGER NOT NULL,
                    allowed_aaguids_json TEXT NOT NULL,
                    max_session_ttl_seconds INTEGER NOT NULL,
                    updated_at TEXT NOT NULL
                );
                CREATE TABLE IF NOT EXISTS bastion_sessions (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    operator_id TEXT NOT NULL,
                    target_node_id TEXT NOT NULL,
                    reason TEXT NOT NULL,
                    ttl_seconds INTEGER NOT NULL,
                    hardware_verified INTEGER NOT NULL,
                    expires_at TEXT NOT NULL,
                    revoked INTEGER NOT NULL DEFAULT 0,
                    created_at TEXT NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_bastion_sessions_tenant
                ON bastion_sessions (tenant_id, created_at);
                "#,
            )?;
            tx.pragma_update(None, "user_version", 24)?;
        }

        if user_version < 25 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS object_buckets (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    name TEXT NOT NULL,
                    driver TEXT NOT NULL,
                    region TEXT NOT NULL,
                    worm_retention_days INTEGER NOT NULL DEFAULT 0,
                    lifecycle_expire_days INTEGER,
                    replication_target_region TEXT,
                    versioning_enabled INTEGER NOT NULL DEFAULT 1,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    UNIQUE (tenant_id, name)
                );
                CREATE INDEX IF NOT EXISTS idx_object_buckets_tenant
                ON object_buckets (tenant_id, name);
                CREATE TABLE IF NOT EXISTS object_bucket_keys (
                    id TEXT PRIMARY KEY,
                    bucket_id TEXT NOT NULL,
                    tenant_id TEXT NOT NULL,
                    label TEXT NOT NULL,
                    access_key TEXT NOT NULL UNIQUE,
                    secret_hash TEXT NOT NULL,
                    permission TEXT NOT NULL,
                    revoked INTEGER NOT NULL DEFAULT 0,
                    created_at TEXT NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_object_bucket_keys_bucket
                ON object_bucket_keys (tenant_id, bucket_id);
                "#,
            )?;
            tx.pragma_update(None, "user_version", 25)?;
        }

        if user_version < 26 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS compliance_control_evals (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    framework TEXT NOT NULL,
                    control_code TEXT NOT NULL,
                    title TEXT NOT NULL,
                    status TEXT NOT NULL,
                    drift_detected INTEGER NOT NULL DEFAULT 0,
                    evidence_summary TEXT NOT NULL,
                    evaluated_at TEXT NOT NULL,
                    UNIQUE (tenant_id, framework, control_code)
                );
                CREATE INDEX IF NOT EXISTS idx_compliance_evals_tenant
                ON compliance_control_evals (tenant_id, framework);
                CREATE TABLE IF NOT EXISTS compliance_evidence_bundles (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    framework TEXT NOT NULL,
                    control_count INTEGER NOT NULL,
                    passing_count INTEGER NOT NULL,
                    drift_count INTEGER NOT NULL,
                    bundle_sha256 TEXT NOT NULL,
                    manifest_json TEXT NOT NULL,
                    signed_at TEXT NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_compliance_bundles_tenant
                ON compliance_evidence_bundles (tenant_id, signed_at);
                "#,
            )?;
            tx.pragma_update(None, "user_version", 26)?;
        }

        if user_version < 27 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS immutable_os_profiles (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    name TEXT NOT NULL,
                    image_uri TEXT NOT NULL,
                    sha256 TEXT NOT NULL,
                    provision_format TEXT NOT NULL,
                    active_slot TEXT NOT NULL,
                    rollback_slot TEXT,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    UNIQUE (tenant_id, name)
                );
                CREATE INDEX IF NOT EXISTS idx_immutable_os_profiles_tenant
                ON immutable_os_profiles (tenant_id, name);
                CREATE TABLE IF NOT EXISTS baremetal_enrollments (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    profile_id TEXT NOT NULL,
                    hostname TEXT NOT NULL,
                    mac_address TEXT NOT NULL,
                    rendered_userdata TEXT NOT NULL,
                    enrolled INTEGER NOT NULL DEFAULT 0,
                    enrolled_node_id TEXT,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_baremetal_enrollments_tenant
                ON baremetal_enrollments (tenant_id, created_at);
                "#,
            )?;
            tx.pragma_update(None, "user_version", 27)?;
        }

        if user_version < 28 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS ha_db_clusters (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    name TEXT NOT NULL,
                    engine TEXT NOT NULL,
                    primary_node_id TEXT NOT NULL,
                    wal_archiving_enabled INTEGER NOT NULL DEFAULT 1,
                    failover_epoch INTEGER NOT NULL DEFAULT 1,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    UNIQUE (tenant_id, name)
                );
                CREATE INDEX IF NOT EXISTS idx_ha_db_clusters_tenant
                ON ha_db_clusters (tenant_id, name);
                CREATE TABLE IF NOT EXISTS ha_db_replicas (
                    id TEXT PRIMARY KEY,
                    cluster_id TEXT NOT NULL,
                    tenant_id TEXT NOT NULL,
                    node_id TEXT NOT NULL,
                    region TEXT NOT NULL,
                    replication_mode TEXT NOT NULL,
                    lag_bytes INTEGER NOT NULL DEFAULT 0,
                    promoted INTEGER NOT NULL DEFAULT 0,
                    created_at TEXT NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_ha_db_replicas_cluster
                ON ha_db_replicas (tenant_id, cluster_id);
                CREATE TABLE IF NOT EXISTS ha_db_pitr_restores (
                    id TEXT PRIMARY KEY,
                    cluster_id TEXT NOT NULL,
                    tenant_id TEXT NOT NULL,
                    target_timestamp TEXT NOT NULL,
                    restored_cluster_name TEXT NOT NULL,
                    status TEXT NOT NULL,
                    created_at TEXT NOT NULL
                );
                "#,
            )?;
            tx.pragma_update(None, "user_version", 28)?;
        }

        if user_version < 29 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS managed_brokers (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    name TEXT NOT NULL,
                    engine TEXT NOT NULL,
                    sentinel_quorum INTEGER NOT NULL,
                    tls_enforced INTEGER NOT NULL DEFAULT 1,
                    max_memory_mb INTEGER NOT NULL,
                    eviction_alert_pct INTEGER NOT NULL,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    UNIQUE (tenant_id, name)
                );
                CREATE INDEX IF NOT EXISTS idx_managed_brokers_tenant
                ON managed_brokers (tenant_id, name);
                CREATE TABLE IF NOT EXISTS broker_acl_rules (
                    id TEXT PRIMARY KEY,
                    broker_id TEXT NOT NULL,
                    tenant_id TEXT NOT NULL,
                    username TEXT NOT NULL,
                    permissions TEXT NOT NULL,
                    token_hash TEXT NOT NULL,
                    revoked INTEGER NOT NULL DEFAULT 0,
                    created_at TEXT NOT NULL
                );
                CREATE TABLE IF NOT EXISTS broker_telemetry_samples (
                    id TEXT PRIMARY KEY,
                    broker_id TEXT NOT NULL,
                    tenant_id TEXT NOT NULL,
                    memory_used_pct INTEGER NOT NULL,
                    queue_depth INTEGER NOT NULL,
                    evictions_per_sec INTEGER NOT NULL,
                    eviction_alert_triggered INTEGER NOT NULL DEFAULT 0,
                    sampled_at TEXT NOT NULL
                );
                "#,
            )?;
            tx.pragma_update(None, "user_version", 29)?;
        }

        if user_version < 30 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS edge_kv_namespaces (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    name TEXT NOT NULL,
                    created_at TEXT NOT NULL,
                    UNIQUE (tenant_id, name)
                );
                CREATE TABLE IF NOT EXISTS edge_kv_entries (
                    namespace_id TEXT NOT NULL,
                    tenant_id TEXT NOT NULL,
                    key_name TEXT NOT NULL,
                    value_text TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    PRIMARY KEY (namespace_id, key_name)
                );
                CREATE TABLE IF NOT EXISTS edge_functions (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    name TEXT NOT NULL,
                    runtime TEXT NOT NULL,
                    module_sha256 TEXT NOT NULL,
                    http_route TEXT,
                    cron_schedule TEXT,
                    kv_namespace_id TEXT,
                    memory_limit_mb INTEGER NOT NULL,
                    invocation_count INTEGER NOT NULL DEFAULT 0,
                    last_cold_start_ms INTEGER NOT NULL DEFAULT 0,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    UNIQUE (tenant_id, name)
                );
                CREATE TABLE IF NOT EXISTS edge_invocations (
                    id TEXT PRIMARY KEY,
                    function_id TEXT NOT NULL,
                    tenant_id TEXT NOT NULL,
                    cold_start_ms INTEGER NOT NULL,
                    duration_ms INTEGER NOT NULL,
                    status_code INTEGER NOT NULL,
                    invoked_at TEXT NOT NULL
                );
                "#,
            )?;
            tx.pragma_update(None, "user_version", 30)?;
        }

        if user_version < 31 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS oci_repositories (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    name TEXT NOT NULL,
                    pull_through_upstream TEXT,
                    require_cosign INTEGER NOT NULL DEFAULT 1,
                    block_critical_cves INTEGER NOT NULL DEFAULT 1,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    UNIQUE (tenant_id, name)
                );
                CREATE TABLE IF NOT EXISTS oci_artifact_manifests (
                    id TEXT PRIMARY KEY,
                    repository_id TEXT NOT NULL,
                    tenant_id TEXT NOT NULL,
                    tag TEXT NOT NULL,
                    digest_sha256 TEXT NOT NULL,
                    cosign_signed INTEGER NOT NULL DEFAULT 0,
                    cosign_key_id TEXT,
                    critical_cves INTEGER NOT NULL DEFAULT 0,
                    high_cves INTEGER NOT NULL DEFAULT 0,
                    created_at TEXT NOT NULL
                );
                "#,
            )?;
            tx.pragma_update(None, "user_version", 31)?;
        }

        if user_version < 32 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS gitops_apps (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    name TEXT NOT NULL,
                    repo_url TEXT NOT NULL,
                    target_revision TEXT NOT NULL,
                    synced_revision TEXT NOT NULL,
                    auto_heal INTEGER NOT NULL DEFAULT 1,
                    canary_weight_pct INTEGER NOT NULL DEFAULT 0,
                    max_5xx_rate_pct INTEGER NOT NULL DEFAULT 2,
                    rolled_back INTEGER NOT NULL DEFAULT 0,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    UNIQUE (tenant_id, name)
                );
                CREATE TABLE IF NOT EXISTS gitops_reconcile_runs (
                    id TEXT PRIMARY KEY,
                    app_id TEXT NOT NULL,
                    tenant_id TEXT NOT NULL,
                    drift_detected INTEGER NOT NULL,
                    auto_healed INTEGER NOT NULL,
                    observed_5xx_rate_pct INTEGER NOT NULL,
                    canary_rolled_back INTEGER NOT NULL,
                    resulting_canary_weight_pct INTEGER NOT NULL,
                    reconciled_at TEXT NOT NULL
                );
                "#,
            )?;
            tx.pragma_update(None, "user_version", 32)?;
        }

        if user_version < 33 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS gpu_slices (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    node_id TEXT NOT NULL,
                    gpu_model TEXT NOT NULL,
                    partition_mode TEXT NOT NULL,
                    mig_profile TEXT,
                    vram_gb INTEGER NOT NULL,
                    compute_units INTEGER NOT NULL,
                    allocated_at TEXT NOT NULL
                );
                CREATE TABLE IF NOT EXISTS inference_endpoints (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    slice_id TEXT NOT NULL,
                    name TEXT NOT NULL,
                    engine TEXT NOT NULL,
                    model_id TEXT NOT NULL,
                    openai_compat_path TEXT NOT NULL,
                    max_context_tokens INTEGER NOT NULL,
                    prompt_tokens_total INTEGER NOT NULL DEFAULT 0,
                    completion_tokens_total INTEGER NOT NULL DEFAULT 0,
                    total_tokens INTEGER NOT NULL DEFAULT 0,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    UNIQUE (tenant_id, name)
                );
                CREATE TABLE IF NOT EXISTS inference_token_usage (
                    id TEXT PRIMARY KEY,
                    endpoint_id TEXT NOT NULL,
                    tenant_id TEXT NOT NULL,
                    request_id TEXT NOT NULL,
                    prompt_tokens INTEGER NOT NULL,
                    completion_tokens INTEGER NOT NULL,
                    total_tokens INTEGER NOT NULL,
                    latency_ms INTEGER NOT NULL,
                    recorded_at TEXT NOT NULL
                );
                "#,
            )?;
            tx.pragma_update(None, "user_version", 33)?;
        }

        if user_version < 34 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS finops_cost_entries (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    project_name TEXT NOT NULL,
                    resource_kind TEXT NOT NULL,
                    resource_id TEXT NOT NULL,
                    provider TEXT NOT NULL,
                    cost_cents INTEGER NOT NULL,
                    currency TEXT NOT NULL DEFAULT 'USD',
                    period_start TEXT NOT NULL,
                    period_end TEXT NOT NULL,
                    recorded_at TEXT NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_finops_cost_tenant
                    ON finops_cost_entries (tenant_id, recorded_at DESC);
                CREATE TABLE IF NOT EXISTS spot_placements (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    workload_name TEXT NOT NULL,
                    primary_provider TEXT NOT NULL,
                    primary_region TEXT NOT NULL,
                    on_demand_cents_per_hour INTEGER NOT NULL,
                    spot_provider TEXT NOT NULL,
                    spot_region TEXT NOT NULL,
                    spot_cents_per_hour INTEGER NOT NULL,
                    arbitrage_savings_pct INTEGER NOT NULL,
                    arbitrage_triggered INTEGER NOT NULL,
                    min_savings_pct INTEGER NOT NULL,
                    created_at TEXT NOT NULL
                );
                CREATE TABLE IF NOT EXISTS rightsizing_advice (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    workload_name TEXT NOT NULL,
                    current_instance_type TEXT NOT NULL,
                    recommended_instance_type TEXT NOT NULL,
                    cpu_utilization_pct INTEGER NOT NULL,
                    memory_utilization_pct INTEGER NOT NULL,
                    current_monthly_cents INTEGER NOT NULL,
                    projected_monthly_cents INTEGER NOT NULL,
                    estimated_monthly_savings_cents INTEGER NOT NULL,
                    recommendation_kind TEXT NOT NULL,
                    generated_at TEXT NOT NULL
                );
                "#,
            )?;
            tx.pragma_update(None, "user_version", 34)?;
        }

        if user_version < 35 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS aiops_anomalies (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    target_id TEXT NOT NULL,
                    metric_name TEXT NOT NULL,
                    baseline_mean REAL NOT NULL,
                    baseline_stddev REAL NOT NULL,
                    observed_value REAL NOT NULL,
                    z_score REAL NOT NULL,
                    is_anomalous INTEGER NOT NULL,
                    severity TEXT NOT NULL,
                    recorded_at TEXT NOT NULL
                );
                CREATE TABLE IF NOT EXISTS capacity_forecasts (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    target_id TEXT NOT NULL,
                    resource_kind TEXT NOT NULL,
                    current_utilization_pct REAL NOT NULL,
                    growth_rate_pct_per_hour REAL NOT NULL,
                    threshold_pct REAL NOT NULL,
                    hours_to_exhaustion REAL,
                    exhaustion_imminent INTEGER NOT NULL,
                    forecasted_at TEXT NOT NULL
                );
                CREATE TABLE IF NOT EXISTS self_healing_executions (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    target_id TEXT NOT NULL,
                    playbook TEXT NOT NULL,
                    cooldown_seconds INTEGER NOT NULL,
                    executed INTEGER NOT NULL,
                    guardrail_reason TEXT,
                    executed_at TEXT NOT NULL
                );
                "#,
            )?;
            tx.pragma_update(None, "user_version", 35)?;
        }

        if user_version < 36 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS portal_marketplace_items (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    slug TEXT NOT NULL,
                    title TEXT NOT NULL,
                    category TEXT NOT NULL,
                    version TEXT NOT NULL,
                    manifest_url TEXT NOT NULL,
                    published INTEGER NOT NULL DEFAULT 1,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    UNIQUE (tenant_id, slug)
                );
                CREATE TABLE IF NOT EXISTS pwa_manifests (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    domain TEXT NOT NULL,
                    app_name TEXT NOT NULL,
                    short_name TEXT NOT NULL,
                    theme_color TEXT NOT NULL,
                    background_color TEXT NOT NULL,
                    offline_cache_enabled INTEGER NOT NULL DEFAULT 1,
                    service_worker_scope TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    UNIQUE (tenant_id, domain)
                );
                CREATE TABLE IF NOT EXISTS push_subscriptions (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    user_id TEXT NOT NULL,
                    endpoint TEXT NOT NULL,
                    p256dh_key TEXT NOT NULL,
                    auth_secret TEXT NOT NULL,
                    active INTEGER NOT NULL DEFAULT 1,
                    created_at TEXT NOT NULL,
                    UNIQUE (tenant_id, endpoint)
                );
                "#,
            )?;
            tx.pragma_update(None, "user_version", 36)?;
        }

        if user_version < 37 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS org_delegations (
                    id TEXT PRIMARY KEY,
                    parent_org_id TEXT NOT NULL,
                    child_org_id TEXT NOT NULL,
                    role TEXT NOT NULL,
                    active INTEGER NOT NULL DEFAULT 1,
                    created_at TEXT NOT NULL,
                    revoked_at TEXT
                );
                CREATE TABLE IF NOT EXISTS cross_org_links (
                    id TEXT PRIMARY KEY,
                    owner_org_id TEXT NOT NULL,
                    target_org_id TEXT NOT NULL,
                    resource_kind TEXT NOT NULL,
                    resource_id TEXT NOT NULL,
                    access_mode TEXT NOT NULL,
                    active INTEGER NOT NULL DEFAULT 1,
                    created_at TEXT NOT NULL
                );
                CREATE TABLE IF NOT EXISTS consolidated_invoices (
                    id TEXT PRIMARY KEY,
                    parent_org_id TEXT NOT NULL,
                    billing_period TEXT NOT NULL,
                    child_org_ids_json TEXT NOT NULL,
                    total_amount_cents INTEGER NOT NULL,
                    currency TEXT NOT NULL,
                    status TEXT NOT NULL,
                    issued_at TEXT NOT NULL
                );
                "#,
            )?;
            tx.pragma_update(None, "user_version", 37)?;
        }

        if user_version < 38 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS control_plane_cells (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    cell_name TEXT NOT NULL,
                    region TEXT NOT NULL,
                    endpoint_url TEXT NOT NULL,
                    max_node_capacity INTEGER NOT NULL,
                    active_nodes INTEGER NOT NULL DEFAULT 0,
                    blast_radius_pct INTEGER NOT NULL,
                    healthy INTEGER NOT NULL DEFAULT 1,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    UNIQUE (tenant_id, cell_name)
                );
                CREATE TABLE IF NOT EXISTS cell_directory_entries (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    resource_key TEXT NOT NULL,
                    preferred_region TEXT NOT NULL,
                    assigned_cell_id TEXT NOT NULL,
                    assigned_region TEXT NOT NULL,
                    sync_epoch INTEGER NOT NULL DEFAULT 1,
                    updated_at TEXT NOT NULL,
                    UNIQUE (tenant_id, resource_key)
                );
                CREATE TABLE IF NOT EXISTS cell_scale_sims (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    total_nodes INTEGER NOT NULL,
                    cell_count INTEGER NOT NULL,
                    max_nodes_per_cell INTEGER NOT NULL,
                    max_blast_radius_pct INTEGER NOT NULL,
                    all_cells_within_capacity INTEGER NOT NULL,
                    all_cells_within_blast_radius INTEGER NOT NULL,
                    p99_routing_latency_ms INTEGER NOT NULL,
                    simulated_at TEXT NOT NULL
                );
                "#,
            )?;
            tx.pragma_update(None, "user_version", 38)?;
        }

        if user_version < 39 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS kernel_livepatches (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    node_name TEXT NOT NULL,
                    kernel_version TEXT NOT NULL,
                    patch_id TEXT NOT NULL,
                    cve_ids_json TEXT NOT NULL,
                    reboot_required INTEGER NOT NULL DEFAULT 0,
                    status TEXT NOT NULL,
                    applied_at TEXT NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_kernel_livepatches_tenant_node
                    ON kernel_livepatches (tenant_id, node_name, applied_at);
                CREATE TABLE IF NOT EXISTS node_drain_operations (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    node_name TEXT NOT NULL,
                    reason TEXT NOT NULL,
                    workloads_evacuated INTEGER NOT NULL DEFAULT 0,
                    status TEXT NOT NULL,
                    health_gate_passed INTEGER,
                    undrained INTEGER NOT NULL DEFAULT 0,
                    health_check_summary TEXT,
                    started_at TEXT NOT NULL,
                    completed_at TEXT
                );
                CREATE INDEX IF NOT EXISTS idx_node_drain_operations_tenant_node
                    ON node_drain_operations (tenant_id, node_name, started_at);
                "#,
            )?;
            tx.pragma_update(None, "user_version", 39)?;
        }

        if user_version < 40 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS siem_connectors (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    name TEXT NOT NULL,
                    platform TEXT NOT NULL,
                    endpoint_url TEXT NOT NULL,
                    ocsf_version TEXT NOT NULL,
                    token_sha256 TEXT NOT NULL,
                    token_redacted TEXT NOT NULL,
                    enabled INTEGER NOT NULL DEFAULT 1,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    UNIQUE (tenant_id, name)
                );
                CREATE TABLE IF NOT EXISTS forensics_snapshots (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    workload_id TEXT NOT NULL,
                    incident_ref TEXT NOT NULL,
                    memory_sha256 TEXT NOT NULL,
                    disk_sha256 TEXT NOT NULL,
                    bundle_sha256 TEXT NOT NULL,
                    memory_bytes INTEGER NOT NULL,
                    disk_bytes INTEGER NOT NULL,
                    immutable_locked INTEGER NOT NULL DEFAULT 1,
                    legal_hold_until TEXT NOT NULL,
                    locked_at TEXT NOT NULL,
                    UNIQUE (tenant_id, workload_id, incident_ref)
                );
                "#,
            )?;
            tx.pragma_update(None, "user_version", 40)?;
        }

        if user_version < 41 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS chaos_certifications (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    drill_name TEXT NOT NULL,
                    target_cells_json TEXT NOT NULL,
                    fault_injected TEXT NOT NULL,
                    rto_seconds INTEGER NOT NULL,
                    max_allowed_rto_seconds INTEGER NOT NULL,
                    passed INTEGER NOT NULL,
                    certified_at TEXT NOT NULL
                );
                CREATE TABLE IF NOT EXISTS pentest_findings (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    cve_id TEXT NOT NULL,
                    title TEXT NOT NULL,
                    component TEXT NOT NULL,
                    severity TEXT NOT NULL,
                    remediated INTEGER NOT NULL DEFAULT 0,
                    remediation_note TEXT,
                    reported_at TEXT NOT NULL,
                    remediated_at TEXT
                );
                "#,
            )?;
            tx.pragma_update(None, "user_version", 41)?;
        }

        if user_version < 42 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS ga_v3_benchmarks (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    nodes_simulated INTEGER NOT NULL,
                    sites_simulated INTEGER NOT NULL,
                    p99_latency_ms INTEGER NOT NULL,
                    passed INTEGER NOT NULL,
                    recorded_at TEXT NOT NULL
                );
                CREATE TABLE IF NOT EXISTS ga_v3_dr_drills (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    continents_json TEXT NOT NULL,
                    rto_seconds INTEGER NOT NULL,
                    rpo_seconds INTEGER NOT NULL,
                    data_loss_detected INTEGER NOT NULL,
                    passed INTEGER NOT NULL,
                    executed_at TEXT NOT NULL
                );
                CREATE TABLE IF NOT EXISTS ga_v3_signoffs (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    version TEXT NOT NULL,
                    signed_by TEXT NOT NULL,
                    pentest_remediated INTEGER NOT NULL,
                    benchmark_id TEXT NOT NULL,
                    dr_drill_id TEXT NOT NULL,
                    signed_at TEXT NOT NULL
                );
                "#,
            )?;
            tx.pragma_update(None, "user_version", 42)?;
        }

        if user_version < 43 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS pq_tls_policies (
                    tenant_id TEXT PRIMARY KEY,
                    kem_algorithm TEXT NOT NULL,
                    require_hybrid_pq INTEGER NOT NULL,
                    allow_classical_fallback INTEGER NOT NULL,
                    min_tls_version TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );
                CREATE TABLE IF NOT EXISTS pq_spiffe_rotations (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    spiffe_id TEXT NOT NULL,
                    kem_algorithm TEXT NOT NULL,
                    previous_serial TEXT NOT NULL,
                    new_serial TEXT NOT NULL,
                    hybrid_enforced INTEGER NOT NULL,
                    rotated_at TEXT NOT NULL
                );
                "#,
            )?;
            tx.pragma_update(None, "user_version", 43)?;
        }

        if user_version < 44 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS confidential_enclaves (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    name TEXT NOT NULL,
                    architecture TEXT NOT NULL,
                    expected_measurement TEXT NOT NULL,
                    sealed_secret_ref TEXT NOT NULL,
                    attested INTEGER NOT NULL,
                    last_tcb_version TEXT,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    UNIQUE(tenant_id, name)
                );
                CREATE TABLE IF NOT EXISTS tee_attestations (
                    id TEXT PRIMARY KEY,
                    enclave_id TEXT NOT NULL,
                    tenant_id TEXT NOT NULL,
                    architecture TEXT NOT NULL,
                    observed_measurement TEXT NOT NULL,
                    quote_signature_valid INTEGER NOT NULL,
                    tcb_version TEXT NOT NULL,
                    verified INTEGER NOT NULL,
                    secret_unsealed INTEGER NOT NULL,
                    failure_reason TEXT,
                    attested_at TEXT NOT NULL
                );
                "#,
            )?;
            tx.pragma_update(None, "user_version", 44)?;
        }

        if user_version < 45 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS airgap_bundles (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    bundle_name TEXT NOT NULL,
                    source_cluster TEXT NOT NULL,
                    target_cluster TEXT NOT NULL,
                    payload_json TEXT NOT NULL,
                    payload_sha256 TEXT NOT NULL,
                    signing_key_id TEXT NOT NULL,
                    signature_sha256 TEXT NOT NULL,
                    imported INTEGER NOT NULL,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );
                CREATE TABLE IF NOT EXISTS offline_sync_receipts (
                    id TEXT PRIMARY KEY,
                    bundle_id TEXT NOT NULL,
                    tenant_id TEXT NOT NULL,
                    verified_payload_sha256 TEXT NOT NULL,
                    verified_signature_sha256 TEXT NOT NULL,
                    status TEXT NOT NULL,
                    imported_by_node TEXT NOT NULL,
                    imported_at TEXT NOT NULL
                );
                "#,
            )?;
            tx.pragma_update(None, "user_version", 45)?;
        }

        if user_version < 46 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS ebpf_runtime_policies (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    workload_id TEXT NOT NULL,
                    mode TEXT NOT NULL,
                    blocked_syscalls_json TEXT NOT NULL,
                    allowed_spiffe_ids_json TEXT NOT NULL,
                    l7_allowed_methods_json TEXT NOT NULL,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    UNIQUE(tenant_id, workload_id)
                );
                CREATE TABLE IF NOT EXISTS ebpf_blocked_events (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    policy_id TEXT NOT NULL,
                    workload_id TEXT NOT NULL,
                    syscall_name TEXT NOT NULL,
                    peer_spiffe_id TEXT,
                    l7_method TEXT,
                    mode TEXT NOT NULL,
                    blocked INTEGER NOT NULL,
                    reason TEXT NOT NULL,
                    recorded_at TEXT NOT NULL
                );
                "#,
            )?;
            tx.pragma_update(None, "user_version", 46)?;
        }

        if user_version < 47 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS sovereign_edge_pops (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    pop_code TEXT NOT NULL,
                    region TEXT NOT NULL,
                    state TEXT NOT NULL,
                    cache_capacity_mb INTEGER NOT NULL,
                    autonomous_ttl_seconds INTEGER NOT NULL,
                    cached_entries INTEGER NOT NULL,
                    pending_mutations INTEGER NOT NULL,
                    last_synced_revision INTEGER NOT NULL,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    UNIQUE(tenant_id, pop_code)
                );
                CREATE TABLE IF NOT EXISTS edge_partition_resyncs (
                    id TEXT PRIMARY KEY,
                    pop_id TEXT NOT NULL,
                    tenant_id TEXT NOT NULL,
                    replayed_mutations INTEGER NOT NULL,
                    conflict_count INTEGER NOT NULL,
                    target_revision INTEGER NOT NULL,
                    deterministic_digest TEXT NOT NULL,
                    completed_at TEXT NOT NULL
                );
                "#,
            )?;
            tx.pragma_update(None, "user_version", 47)?;
        }

        if user_version < 48 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS distributed_train_jobs (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    name TEXT NOT NULL,
                    nodes_required INTEGER NOT NULL,
                    gpus_per_node INTEGER NOT NULL,
                    total_gpus INTEGER NOT NULL,
                    fabric TEXT NOT NULL,
                    nccl_topology TEXT NOT NULL,
                    gang_scheduled INTEGER NOT NULL,
                    s3_checkpoint_uri TEXT,
                    checkpoint_step INTEGER NOT NULL,
                    status TEXT NOT NULL,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    UNIQUE(tenant_id, name)
                );
                "#,
            )?;
            tx.pragma_update(None, "user_version", 48)?;
        }

        if user_version < 49 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS vector_collections (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    name TEXT NOT NULL,
                    engine TEXT NOT NULL,
                    dimensions INTEGER NOT NULL,
                    distance_metric TEXT NOT NULL,
                    replicas INTEGER NOT NULL,
                    hnsw_ef_construct INTEGER NOT NULL,
                    vector_count INTEGER NOT NULL,
                    p99_query_latency_ms INTEGER NOT NULL,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    UNIQUE(tenant_id, name)
                );
                CREATE TABLE IF NOT EXISTS rag_ingest_jobs (
                    id TEXT PRIMARY KEY,
                    collection_id TEXT NOT NULL,
                    tenant_id TEXT NOT NULL,
                    source_uri TEXT NOT NULL,
                    chunks_ingested INTEGER NOT NULL,
                    p99_latency_ms INTEGER NOT NULL,
                    status TEXT NOT NULL,
                    ingested_at TEXT NOT NULL
                );
                "#,
            )?;
            tx.pragma_update(None, "user_version", 49)?;
        }

        if user_version < 50 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS agent_sandboxes (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    name TEXT NOT NULL,
                    isolation TEXT NOT NULL,
                    allowed_egress_hosts_json TEXT NOT NULL,
                    token_budget_limit INTEGER NOT NULL,
                    tokens_used INTEGER NOT NULL DEFAULT 0,
                    require_human_approval INTEGER NOT NULL,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );
                CREATE TABLE IF NOT EXISTS mcp_tool_executions (
                    id TEXT PRIMARY KEY,
                    sandbox_id TEXT NOT NULL,
                    tenant_id TEXT NOT NULL,
                    tool_name TEXT NOT NULL,
                    target_host TEXT NOT NULL,
                    estimated_tokens INTEGER NOT NULL,
                    human_approved INTEGER NOT NULL,
                    allowed INTEGER NOT NULL,
                    denial_reason TEXT,
                    executed_at TEXT NOT NULL
                );
                "#,
            )?;
            tx.pragma_update(None, "user_version", 50)?;
        }

        if user_version < 51 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS grid_carbon_telemetry (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    region TEXT NOT NULL,
                    gco2_per_kwh INTEGER NOT NULL,
                    renewable_pct INTEGER NOT NULL,
                    green_window_available_at TEXT,
                    recorded_at TEXT NOT NULL
                );
                CREATE TABLE IF NOT EXISTS carbon_placement_decisions (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    workload_name TEXT NOT NULL,
                    selected_region TEXT NOT NULL,
                    gco2_per_kwh INTEGER NOT NULL,
                    renewable_pct INTEGER NOT NULL,
                    deferred INTEGER NOT NULL,
                    scheduled_for TEXT NOT NULL,
                    decided_at TEXT NOT NULL
                );
                "#,
            )?;
            tx.pragma_update(None, "user_version", 51)?;
        }

        if user_version < 52 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS capacity_listings (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    node_id TEXT NOT NULL,
                    gpu_model TEXT NOT NULL,
                    total_units INTEGER NOT NULL,
                    available_units INTEGER NOT NULL,
                    price_cents_per_unit_hour INTEGER NOT NULL,
                    region TEXT NOT NULL,
                    status TEXT NOT NULL,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );
                CREATE TABLE IF NOT EXISTS capacity_bids (
                    id TEXT PRIMARY KEY,
                    listing_id TEXT NOT NULL,
                    tenant_id TEXT NOT NULL,
                    requested_units INTEGER NOT NULL,
                    max_price_cents_per_unit_hour INTEGER NOT NULL,
                    matched_price_cents_per_unit_hour INTEGER NOT NULL,
                    total_cost_cents_per_hour INTEGER NOT NULL,
                    status TEXT NOT NULL,
                    created_at TEXT NOT NULL
                );
                "#,
            )?;
            tx.pragma_update(None, "user_version", 52)?;
        }

        if user_version < 53 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS iac_resources_v3 (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    engine TEXT NOT NULL,
                    resource_kind TEXT NOT NULL,
                    resource_name TEXT NOT NULL,
                    api_version TEXT NOT NULL,
                    desired_spec_hash TEXT NOT NULL,
                    live_spec_hash TEXT NOT NULL,
                    auto_reconcile INTEGER NOT NULL,
                    parity_v3_covered INTEGER NOT NULL,
                    drifted INTEGER NOT NULL,
                    generation INTEGER NOT NULL,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_iac_resources_v3_tenant
                    ON iac_resources_v3 (tenant_id, engine, resource_kind, resource_name);
                "#,
            )?;
            tx.pragma_update(None, "user_version", 53)?;
        }

        if user_version < 54 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS admission_policies (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    name TEXT NOT NULL,
                    language TEXT NOT NULL,
                    enforcement TEXT NOT NULL,
                    target_surface TEXT NOT NULL,
                    expression TEXT NOT NULL,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    UNIQUE (tenant_id, name)
                );
                CREATE TABLE IF NOT EXISTS policy_evaluations (
                    id TEXT PRIMARY KEY,
                    policy_id TEXT NOT NULL,
                    tenant_id TEXT NOT NULL,
                    surface TEXT NOT NULL,
                    allowed INTEGER NOT NULL,
                    violated INTEGER NOT NULL,
                    enforcement TEXT NOT NULL,
                    reason TEXT NOT NULL,
                    evaluated_at TEXT NOT NULL
                );
                "#,
            )?;
            tx.pragma_update(None, "user_version", 54)?;
        }

        if user_version < 55 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS continuous_profiles (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    service_name TEXT NOT NULL,
                    trace_id TEXT NOT NULL,
                    span_id TEXT NOT NULL,
                    profile_type TEXT NOT NULL,
                    stack_frames TEXT NOT NULL,
                    cpu_ns INTEGER NOT NULL,
                    recorded_at TEXT NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_continuous_profiles_tenant_trace
                    ON continuous_profiles (tenant_id, trace_id);
                CREATE INDEX IF NOT EXISTS idx_continuous_profiles_tenant_service
                    ON continuous_profiles (tenant_id, service_name);
                CREATE TABLE IF NOT EXISTS slo_burn_policies (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    service_name TEXT NOT NULL,
                    objective_pct REAL NOT NULL,
                    fast_burn_threshold REAL NOT NULL,
                    slow_burn_threshold REAL NOT NULL,
                    window_minutes INTEGER NOT NULL,
                    updated_at TEXT NOT NULL,
                    UNIQUE (tenant_id, service_name)
                );
                "#,
            )?;
            tx.pragma_update(None, "user_version", 55)?;
        }

        if user_version < 56 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS live_volume_migrations (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    workload_name TEXT NOT NULL,
                    volume_name TEXT NOT NULL,
                    source_region TEXT NOT NULL,
                    target_region TEXT NOT NULL,
                    driver TEXT NOT NULL,
                    volume_size_gb INTEGER NOT NULL,
                    mirror_in_sync INTEGER NOT NULL,
                    mirror_lag_bytes INTEGER NOT NULL,
                    status TEXT NOT NULL,
                    downtime_ms INTEGER NOT NULL,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_live_volume_migrations_tenant
                    ON live_volume_migrations (tenant_id, created_at);
                "#,
            )?;
            tx.pragma_update(None, "user_version", 56)?;
        }

        if user_version < 57 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS billing_commitments_v2 (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    plan_name TEXT NOT NULL,
                    committed_cents INTEGER NOT NULL,
                    remaining_cents INTEGER NOT NULL,
                    tier_discount_pct INTEGER NOT NULL,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_billing_commitments_v2_tenant
                    ON billing_commitments_v2(tenant_id, created_at);
                CREATE TABLE IF NOT EXISTS billing_usage_invoices_v2 (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    commitment_id TEXT,
                    metric_kind TEXT NOT NULL,
                    quantity INTEGER NOT NULL,
                    unit_price_cents INTEGER NOT NULL,
                    gross_cents INTEGER NOT NULL,
                    applied_discount_pct INTEGER NOT NULL,
                    discount_cents INTEGER NOT NULL,
                    net_cents INTEGER NOT NULL,
                    commitment_drawn_cents INTEGER NOT NULL,
                    payable_cents INTEGER NOT NULL,
                    rated_at TEXT NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_billing_usage_invoices_v2_tenant
                    ON billing_usage_invoices_v2(tenant_id, rated_at);
                "#,
            )?;
            tx.pragma_update(None, "user_version", 57)?;
        }

        if user_version < 58 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS continental_super_cells (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    name TEXT NOT NULL,
                    continent TEXT NOT NULL,
                    region_cells INTEGER NOT NULL,
                    node_capacity INTEGER NOT NULL,
                    site_capacity INTEGER NOT NULL,
                    gossip_fanout INTEGER NOT NULL,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    UNIQUE(tenant_id, name)
                );
                CREATE TABLE IF NOT EXISTS mesh_50k_benchmarks (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    super_cell_count INTEGER NOT NULL,
                    nodes_simulated INTEGER NOT NULL,
                    sites_simulated INTEGER NOT NULL,
                    gossip_rounds INTEGER NOT NULL,
                    convergence_ms INTEGER NOT NULL,
                    p99_sync_latency_ms INTEGER NOT NULL,
                    converged INTEGER NOT NULL,
                    passed INTEGER NOT NULL,
                    recorded_at TEXT NOT NULL
                );
                "#,
            )?;
            tx.pragma_update(None, "user_version", 58)?;
        }

        if user_version < 59 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS slsa_l4_attestations (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    artifact_digest TEXT NOT NULL,
                    builder_id TEXT NOT NULL,
                    source_uri TEXT NOT NULL,
                    in_toto_predicate_type TEXT NOT NULL,
                    hermetic INTEGER NOT NULL,
                    reproducible INTEGER NOT NULL,
                    two_person_reviewed INTEGER NOT NULL,
                    slsa_level INTEGER NOT NULL,
                    attested_at TEXT NOT NULL
                );
                CREATE TABLE IF NOT EXISTS vex_advisories (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    artifact_digest TEXT NOT NULL,
                    cve_id TEXT NOT NULL,
                    status TEXT NOT NULL,
                    justification TEXT NOT NULL,
                    triaged_at TEXT NOT NULL,
                    UNIQUE(tenant_id, artifact_digest, cve_id)
                );
                "#,
            )?;
            tx.pragma_update(None, "user_version", 59)?;
        }

        if user_version < 60 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS active_region_peers (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    region_code TEXT NOT NULL,
                    endpoint_url TEXT NOT NULL,
                    raft_term INTEGER NOT NULL DEFAULT 1,
                    is_leader INTEGER NOT NULL DEFAULT 0,
                    fenced INTEGER NOT NULL DEFAULT 0,
                    fence_reason TEXT,
                    last_heartbeat_at TEXT NOT NULL,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    UNIQUE(tenant_id, region_code)
                );
                CREATE TABLE IF NOT EXISTS active_consensus_writes (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    region_id TEXT NOT NULL,
                    resource_key TEXT NOT NULL,
                    payload_hash TEXT NOT NULL,
                    raft_term INTEGER NOT NULL,
                    quorum_acks INTEGER NOT NULL,
                    quorum_required INTEGER NOT NULL,
                    fenced_rejected INTEGER NOT NULL DEFAULT 0,
                    committed_at TEXT NOT NULL
                );
                "#,
            )?;
            tx.pragma_update(None, "user_version", 60)?;
        }

        if user_version < 61 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS chaos_gamedays_v2 (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    scenario_name TEXT NOT NULL,
                    scenario_type TEXT NOT NULL,
                    target_regions_json TEXT NOT NULL,
                    rto_seconds INTEGER NOT NULL,
                    rpo_seconds INTEGER NOT NULL,
                    data_loss_detected INTEGER NOT NULL,
                    auto_recovered INTEGER NOT NULL,
                    passed INTEGER NOT NULL,
                    executed_at TEXT NOT NULL
                );
                CREATE TABLE IF NOT EXISTS redteam_exercises (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    exercise_name TEXT NOT NULL,
                    domain TEXT NOT NULL,
                    attack_vector TEXT NOT NULL,
                    critical_cves_found INTEGER NOT NULL,
                    high_cves_found INTEGER NOT NULL,
                    medium_cves_found INTEGER NOT NULL,
                    low_cves_found INTEGER NOT NULL,
                    remediated INTEGER NOT NULL,
                    findings_summary TEXT NOT NULL,
                    executed_at TEXT NOT NULL
                );
                "#,
            )?;
            tx.pragma_update(None, "user_version", 61)?;
        }

        if user_version < 62 {
            tx.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS ga_v4_benchmarks (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    nodes_simulated INTEGER NOT NULL,
                    sites_simulated INTEGER NOT NULL,
                    p99_latency_ms INTEGER NOT NULL,
                    active_active_dr_verified INTEGER NOT NULL,
                    passed INTEGER NOT NULL,
                    recorded_at TEXT NOT NULL
                );
                CREATE TABLE IF NOT EXISTS ga_v4_signoffs (
                    id TEXT PRIMARY KEY,
                    tenant_id TEXT NOT NULL,
                    version TEXT NOT NULL,
                    signed_by TEXT NOT NULL,
                    active_active_dr_verified INTEGER NOT NULL,
                    benchmark_id TEXT NOT NULL,
                    signed_at TEXT NOT NULL
                );
                "#,
            )?;
            tx.pragma_update(None, "user_version", 62)?;
        }

        tx.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS dns_bound_write_snapshots (
                request_id TEXT PRIMARY KEY, previous_json TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS dns_zone_node_bindings (
                zone_id TEXT PRIMARY KEY, tenant_id TEXT NOT NULL, node_id TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS plugin_events (
                id TEXT PRIMARY KEY, tenant_id TEXT NOT NULL, hook TEXT NOT NULL,
                event_json TEXT NOT NULL, occurred_at TEXT NOT NULL, expanded INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE IF NOT EXISTS plugin_deliveries (
                id TEXT PRIMARY KEY, tenant_id TEXT NOT NULL, plugin_id TEXT NOT NULL,
                hook TEXT NOT NULL, event_json TEXT NOT NULL, attempts INTEGER NOT NULL DEFAULT 0,
                next_at INTEGER NOT NULL DEFAULT 0, lease_until INTEGER NOT NULL DEFAULT 0,
                lease_token TEXT, status TEXT NOT NULL DEFAULT 'pending'
            );
            CREATE INDEX IF NOT EXISTS idx_plugin_delivery_ready ON plugin_deliveries(status, next_at, lease_until);
            "#,
        )?;

        tx.commit()?;
        Ok(())
    }

    /// Enable only for the matching, fenced SQLite website source.
    pub fn enable_postgres_websites(
        &mut self,
        mut pg: PostgresControlStore,
    ) -> Result<(), StoreError> {
        pg.verify_website_source(&self.conn)
            .map_err(|_| StoreError::WebsiteBackend)?;
        self.website_backend = Some(std::sync::Mutex::new(pg));
        Ok(())
    }

    pub fn websites_fenced(&self) -> Result<bool, StoreError> {
        Ok(self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='_fp_website_fence' OR substr(name,1,18)='_fp_website_fence_')",
            [], |r| r.get(0),
        )?)
    }

    fn require_sqlite_websites(&self) -> Result<(), StoreError> {
        if self.websites_fenced()? {
            Err(StoreError::WebsiteBackend)
        } else {
            Ok(())
        }
    }

    fn with_pg_websites<T>(
        &self,
        f: impl FnOnce(&mut PostgresControlStore) -> Result<T, PgControlError>,
    ) -> Result<T, StoreError> {
        let run = || {
            let mut pg = self
                .website_backend
                .as_ref()
                .ok_or(StoreError::WebsiteBackend)?
                .lock()
                .map_err(|_| StoreError::WebsiteBackend)?;
            f(&mut pg).map_err(|error| match error {
                PgControlError::Store(error) => error,
                _ => StoreError::WebsiteBackend,
            })
        };
        match tokio::runtime::Handle::try_current() {
            Ok(handle) if handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread => {
                tokio::task::block_in_place(run)
            }
            Ok(_) => Err(StoreError::WebsiteBackend),
            Err(_) => run(),
        }
    }

    /// Enable only for the matching, fenced SQLite database repository.
    pub fn enable_postgres_databases(
        &mut self,
        mut pg: PostgresControlStore,
    ) -> Result<(), StoreError> {
        pg.verify_database_source(&self.conn)
            .map_err(|_| StoreError::DatabaseBackend)?;
        self.database_backend = Some(std::sync::Mutex::new(pg));
        Ok(())
    }

    pub fn databases_fenced(&self) -> Result<bool, StoreError> {
        Ok(self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='_fp_database_fence' OR substr(name,1,19)='_fp_database_fence_')",
            [], |r| r.get(0),
        )?)
    }

    fn require_sqlite_databases(&self) -> Result<(), StoreError> {
        if self.databases_fenced()? {
            Err(StoreError::DatabaseBackend)
        } else {
            Ok(())
        }
    }

    fn with_pg_databases<T>(
        &self,
        f: impl FnOnce(&mut PostgresControlStore) -> Result<T, PgControlError>,
    ) -> Result<T, StoreError> {
        let run = || {
            let mut pg = self
                .database_backend
                .as_ref()
                .ok_or(StoreError::DatabaseBackend)?
                .lock()
                .map_err(|_| StoreError::DatabaseBackend)?;
            pg.verify_database_source(&self.conn)
                .map_err(|_| StoreError::DatabaseBackend)?;
            f(&mut pg).map_err(|error| match error {
                PgControlError::Store(error) => error,
                _ => StoreError::DatabaseBackend,
            })
        };
        match tokio::runtime::Handle::try_current() {
            Ok(handle) if handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread => {
                tokio::task::block_in_place(run)
            }
            Ok(_) => Err(StoreError::DatabaseBackend),
            Err(_) => run(),
        }
    }

    /// Enable only for the matching, fenced SQLite cron source.
    pub fn enable_postgres_cron(&mut self, mut pg: PostgresControlStore) -> Result<(), StoreError> {
        pg.verify_cron_source(&self.conn)
            .map_err(|_| StoreError::CronBackend)?;
        self.cron_backend = Some(std::sync::Mutex::new(pg));
        Ok(())
    }

    pub fn cron_fenced(&self) -> Result<bool, StoreError> {
        Ok(self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='_fp_cron_fence' OR substr(name,1,15)='_fp_cron_fence_')",
            [], |r| r.get(0),
        )?)
    }

    fn with_pg_cron<T>(
        &self,
        f: impl FnOnce(&mut PostgresControlStore) -> Result<T, PgControlError>,
    ) -> Result<T, StoreError> {
        let run = || {
            let mut pg = self
                .cron_backend
                .as_ref()
                .ok_or(StoreError::CronBackend)?
                .lock()
                .map_err(|_| StoreError::CronBackend)?;
            f(&mut pg).map_err(|error| match error {
                PgControlError::Store(error) => error,
                _ => StoreError::CronBackend,
            })
        };
        match tokio::runtime::Handle::try_current() {
            Ok(handle) if handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread => {
                tokio::task::block_in_place(run)
            }
            Ok(_) => Err(StoreError::CronBackend),
            Err(_) => run(),
        }
    }

    fn require_sqlite_cron(&self) -> Result<(), StoreError> {
        if self.cron_fenced()? {
            Err(StoreError::CronBackend)
        } else {
            Ok(())
        }
    }

    /// Enable only after verifying the persistent SQLite fence and PG source identity.
    pub fn enable_postgres_nodes(
        &mut self,
        mut pg: PostgresControlStore,
    ) -> Result<(), StoreError> {
        pg.verify_nodes_source(&self.conn)
            .map_err(|_| StoreError::NodeBackend)?;
        self.node_backend = Some(std::sync::Mutex::new(pg));
        Ok(())
    }

    /// A fenced source must never silently resume using SQLite node reads.
    pub fn nodes_fenced(&self) -> Result<bool, StoreError> {
        Ok(self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='_fp_nodes_fence')",
            [], |r| r.get(0),
        )?)
    }

    fn with_pg_nodes<T>(
        &self,
        f: impl FnOnce(&mut PostgresControlStore) -> Result<T, PgControlError>,
    ) -> Result<T, StoreError> {
        let run = || {
            let mut pg = self
                .node_backend
                .as_ref()
                .ok_or(StoreError::NodeBackend)?
                .lock()
                .map_err(|_| StoreError::NodeBackend)?;
            f(&mut pg).map_err(|error| match error {
                PgControlError::Store(error) => error,
                _ => StoreError::NodeBackend,
            })
        };
        match tokio::runtime::Handle::try_current() {
            Ok(handle) if handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread => {
                tokio::task::block_in_place(run)
            }
            Ok(_) => Err(StoreError::NodeBackend),
            Err(_) => run(),
        }
    }

    /// Resolve tenant existence against the active resource repository.
    pub fn node_tenant_exists(&self, tenant: Uuid) -> Result<bool, StoreError> {
        if self.node_backend.is_some() {
            if let Some(exists) = self.with_pg_nodes(|pg| pg.node_tenant_known(tenant))? {
                return Ok(exists);
            }
        }
        self.tenant_exists(tenant)
    }

    /// Update heartbeat only if the presented credential is still current.
    pub fn touch_node_authenticated(
        &mut self,
        id: Uuid,
        hash: &str,
        now: &str,
    ) -> Result<bool, StoreError> {
        if self.node_backend.is_some() {
            return self.with_pg_nodes(|pg| {
                pg.node_update(
                    id,
                    postgres_control::NodeUpdate::AuthenticatedTouch(hash, now),
                )
            });
        }
        Ok(self.conn.execute(
            "UPDATE nodes SET last_heartbeat=?3 WHERE node_id=?1 AND token_hash=?2 AND revoked=0",
            params![id.to_string(), hash, now],
        )? == 1)
    }

    pub fn register_node(
        &mut self,
        proposed_node_id: Uuid,
        name: &str,
        token_hash: &str,
        now: &str,
    ) -> Result<Uuid, StoreError> {
        self.register_node_with_scope(proposed_node_id, name, token_hash, "general", now)
    }

    pub fn register_node_with_scope(
        &mut self,
        proposed_node_id: Uuid,
        name: &str,
        token_hash: &str,
        scope: &str,
        now: &str,
    ) -> Result<Uuid, StoreError> {
        self.register_node_for_tenant(proposed_node_id, name, token_hash, scope, now, None)
    }

    /// Register or rotate a node without changing its tenant ownership.
    pub fn register_node_for_tenant(
        &mut self,
        proposed_node_id: Uuid,
        name: &str,
        token_hash: &str,
        scope: &str,
        now: &str,
        tenant: Option<Uuid>,
    ) -> Result<Uuid, StoreError> {
        if self.node_backend.is_some() {
            return self.with_pg_nodes(|pg| {
                pg.node_register(proposed_node_id, name, token_hash, scope, now, tenant)
            });
        }
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let existing: Option<(String, i64, Option<String>)> = tx.query_row(
            "SELECT node_id,revoked,tenant_id FROM nodes WHERE name=?1 ORDER BY created_at,node_id LIMIT 1",
            [name], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?)),
        ).optional()?;
        if let Some((existing_id, revoked, owner)) = existing {
            if revoked != 0 || owner != tenant.map(|id| id.to_string()) {
                return Err(StoreError::WebsiteConflict);
            }
            let id = Uuid::parse_str(&existing_id).map_err(|e| StoreError::Parse(e.to_string()))?;
            tx.execute(
                "UPDATE nodes SET token_hash=?1,last_heartbeat=?2,scope=?3 WHERE node_id=?4",
                params![token_hash, now, scope, id.to_string()],
            )?;
            tx.commit()?;
            return Ok(id);
        }
        tx.execute(
            "INSERT INTO nodes(node_id,name,token_hash,created_at,last_heartbeat,revoked,revoked_at,eligible,scope,tenant_id)
             VALUES(?1,?2,?3,?4,?4,0,NULL,1,?5,?6)",
            params![proposed_node_id.to_string(),name,token_hash,now,scope,tenant.map(|id| id.to_string())],
        )?;
        tx.commit()?;
        Ok(proposed_node_id)
    }

    pub fn list_nodes(&self) -> Result<Vec<NodeRecord>, StoreError> {
        if self.node_backend.is_some() {
            return self.with_pg_nodes(|pg| pg.node_list(None));
        }
        let mut statement = self.conn.prepare(
            "SELECT node_id, name, created_at, last_heartbeat, revoked, revoked_at, eligible, scope
             FROM nodes ORDER BY created_at, node_id",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get::<_, i64>(6)?,
                row.get::<_, String>(7)?,
            ))
        })?;

        let mut nodes = Vec::new();
        for row in rows {
            let (id, name, created_at, last_heartbeat, revoked, revoked_at, eligible, scope) = row?;
            nodes.push(NodeRecord {
                node_id: Uuid::parse_str(&id)
                    .map_err(|error| StoreError::Parse(error.to_string()))?,
                name,
                created_at,
                last_heartbeat,
                revoked: revoked != 0,
                revoked_at,
                eligible: eligible != 0,
                scope,
            });
        }
        Ok(nodes)
    }

    pub fn list_nodes_for_tenant(&self, tenant: Uuid) -> Result<Vec<NodeRecord>, StoreError> {
        if self.node_backend.is_some() {
            return self.with_pg_nodes(|pg| pg.node_list(Some(tenant)));
        }
        let mut result = Vec::new();
        for node in self.list_nodes()? {
            if self.get_node_tenant(node.node_id)? == Some(Some(tenant)) {
                result.push(node);
            }
        }
        Ok(result)
    }

    pub fn node_token_hash(&self, node_id: Uuid) -> Result<Option<String>, StoreError> {
        if self.node_backend.is_some() {
            return self.with_pg_nodes(|pg| pg.node_hash(node_id));
        }
        Ok(self
            .conn
            .query_row(
                "SELECT token_hash FROM nodes WHERE node_id = ?1 AND revoked = 0",
                [node_id.to_string()],
                |row| row.get(0),
            )
            .optional()?)
    }

    pub fn revoke_node(&mut self, node_id: Uuid, now: &str) -> Result<bool, StoreError> {
        if self.node_backend.is_some() {
            return self.with_pg_nodes(|pg| {
                pg.node_update(node_id, postgres_control::NodeUpdate::Revoke(now))
            });
        }
        let changed = self.conn.execute(
            "UPDATE nodes SET revoked = 1, revoked_at = ?1, eligible = 0 WHERE node_id = ?2",
            params![now, node_id.to_string()],
        )?;
        Ok(changed == 1)
    }

    pub fn set_node_eligibility(
        &mut self,
        node_id: Uuid,
        eligible: bool,
        scope: Option<&str>,
    ) -> Result<bool, StoreError> {
        if self.node_backend.is_some() {
            return self.with_pg_nodes(|pg| {
                pg.node_update(
                    node_id,
                    postgres_control::NodeUpdate::Eligibility(eligible, scope),
                )
            });
        }
        let changed = self.conn.execute(
            "UPDATE nodes SET eligible = ?1, scope = COALESCE(?2, scope) WHERE node_id = ?3 AND revoked = 0",
            params![if eligible { 1 } else { 0 }, scope, node_id.to_string()],
        )?;
        Ok(changed == 1)
    }

    pub fn node_exists(&self, node_id: Uuid) -> Result<bool, StoreError> {
        if self.node_backend.is_some() {
            return Ok(self.with_pg_nodes(|pg| pg.node_tenant(node_id))?.is_some());
        }
        Ok(self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM nodes WHERE node_id = ?1)",
            [node_id.to_string()],
            |row| row.get(0),
        )?)
    }

    /// Atomically checks the current credential and consumes a signed heartbeat nonce.
    /// The caller verifies the HMAC before invoking this method.
    pub fn accept_signed_heartbeat(
        &mut self,
        node_id: Uuid,
        token_hash: &str,
        nonce: Uuid,
        now_seconds: i64,
        now: &str,
    ) -> Result<bool, StoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        tx.execute(
            "DELETE FROM node_heartbeat_nonces WHERE expires_at < ?1",
            [now_seconds],
        )?;
        let count: u32 = tx.query_row(
            "SELECT COUNT(*) FROM node_heartbeat_nonces WHERE node_id = ?1",
            [node_id.to_string()],
            |row| row.get(0),
        )?;
        if count >= 256 {
            return Ok(false);
        }
        let inserted = tx.execute(
            "INSERT OR IGNORE INTO node_heartbeat_nonces (node_id, nonce, expires_at)
             SELECT node_id, ?3, ?4 FROM nodes
             WHERE node_id = ?1 AND token_hash = ?2 AND revoked = 0",
            params![
                node_id.to_string(),
                token_hash,
                nonce.to_string(),
                now_seconds.saturating_add(120)
            ],
        )?;
        if inserted != 1 {
            return Ok(false);
        }
        tx.execute(
            "UPDATE nodes SET last_heartbeat = ?2 WHERE node_id = ?1 AND revoked = 0",
            params![node_id.to_string(), now],
        )?;
        tx.commit()?;
        Ok(true)
    }

    pub fn touch_node(&mut self, node_id: Uuid, now: &str) -> Result<bool, StoreError> {
        if self.node_backend.is_some() {
            return self.with_pg_nodes(|pg| {
                pg.node_update(node_id, postgres_control::NodeUpdate::Touch(now))
            });
        }
        let changed = self.conn.execute(
            "UPDATE nodes SET last_heartbeat = ?1 WHERE node_id = ?2",
            params![now, node_id.to_string()],
        )?;
        Ok(changed == 1)
    }

    /// Returns `None` if the node does not exist, `Some(None)` if global/shared,
    /// or `Some(Some(tenant_id))` if bound to a specific tenant.
    pub fn get_node_tenant(&self, node_id: Uuid) -> Result<Option<Option<Uuid>>, StoreError> {
        if self.node_backend.is_some() {
            return self.with_pg_nodes(|pg| pg.node_tenant(node_id));
        }
        let row: Option<Option<String>> = self
            .conn
            .query_row(
                "SELECT tenant_id FROM nodes WHERE node_id = ?1",
                [node_id.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        match row {
            None => Ok(None),
            Some(None) => Ok(Some(None)),
            Some(Some(tid)) => {
                let parsed =
                    Uuid::parse_str(&tid).map_err(|error| StoreError::Parse(error.to_string()))?;
                Ok(Some(Some(parsed)))
            }
        }
    }

    /// Assign once, with the ownership check enforced in the update itself.
    pub fn assign_unowned_node_tenant(&self, node: Uuid, tenant: Uuid) -> Result<bool, StoreError> {
        let changed = self.conn.execute(
            "UPDATE nodes SET tenant_id = ?1 WHERE node_id = ?2 AND revoked = 0 AND (tenant_id IS NULL OR tenant_id = ?1)",
            params![tenant.to_string(), node.to_string()],
        )?;
        Ok(changed == 1)
    }

    pub fn set_node_tenant(
        &mut self,
        node_id: Uuid,
        tenant_id: Option<Uuid>,
    ) -> Result<bool, StoreError> {
        if self.node_backend.is_some() {
            return self.with_pg_nodes(|pg| {
                pg.node_update(node_id, postgres_control::NodeUpdate::Tenant(tenant_id))
            });
        }
        let changed = self.conn.execute(
            "UPDATE nodes SET tenant_id = ?1 WHERE node_id = ?2
             AND NOT EXISTS (SELECT 1 FROM dns_zone_node_bindings WHERE node_id = ?2
                             AND tenant_id IS NOT ?1)",
            params![tenant_id.map(|t| t.to_string()), node_id.to_string()],
        )?;
        Ok(changed == 1)
    }

    pub fn create_resource(
        &mut self,
        tenant_id: Uuid,
        resource_id: Uuid,
        ownership_mode: OwnershipMode,
        desired_state: serde_json::Value,
    ) -> Result<(), StoreError> {
        let mode_str = serde_json::to_string(&ownership_mode)?;
        let desired_str = serde_json::to_string(&desired_state)?;

        self.conn.execute(
            r#"
            INSERT INTO resources (resource_id, tenant_id, ownership_mode, revision, desired_state, observed_state)
            VALUES (?1, ?2, ?3, 1, ?4, NULL)
            "#,
            params![
                resource_id.to_string(),
                tenant_id.to_string(),
                mode_str,
                desired_str,
            ],
        )?;

        Ok(())
    }

    pub fn get_resource(&self, resource_id: Uuid) -> Result<ResourceRecord, StoreError> {
        let mut stmt = self.conn.prepare(
            r#"
            SELECT tenant_id, ownership_mode, revision, desired_state, observed_state
            FROM resources
            WHERE resource_id = ?1
            "#,
        )?;

        let row = stmt
            .query_row(params![resource_id.to_string()], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, u64>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, Option<String>>(4)?,
                ))
            })
            .optional()?
            .ok_or(StoreError::NotFound(resource_id))?;

        let tenant_id = Uuid::parse_str(&row.0).map_err(|e| StoreError::Parse(e.to_string()))?;
        let ownership_mode = serde_json::from_str(&row.1)?;
        let desired_state = serde_json::from_str(&row.3)?;
        let observed_state = row.4.map(|s| serde_json::from_str(&s)).transpose()?;

        Ok(ResourceRecord {
            tenant_id,
            resource_id,
            ownership_mode,
            revision: row.2,
            desired_state,
            observed_state,
        })
    }

    pub fn tenant_exists(&self, tenant_id: Uuid) -> Result<bool, StoreError> {
        self.conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM resources WHERE tenant_id = ?1)",
                [tenant_id.to_string()],
                |row| row.get(0),
            )
            .map_err(StoreError::from)
    }

    pub fn list_tenant_resources(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<ResourceRecord>, StoreError> {
        let mut stmt = self.conn.prepare(
            r#"
            SELECT resource_id, ownership_mode, revision, desired_state, observed_state
            FROM resources
            WHERE tenant_id = ?1
            "#,
        )?;

        let rows = stmt.query_map(params![tenant_id.to_string()], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, u64>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, Option<String>>(4)?,
            ))
        })?;

        let mut resources = Vec::new();
        for row_result in rows {
            let row = row_result?;
            let resource_id =
                Uuid::parse_str(&row.0).map_err(|e| StoreError::Parse(e.to_string()))?;
            let ownership_mode = serde_json::from_str(&row.1)?;
            let desired_state = serde_json::from_str(&row.3)?;
            let observed_state = row.4.map(|s| serde_json::from_str(&s)).transpose()?;

            resources.push(ResourceRecord {
                tenant_id,
                resource_id,
                ownership_mode,
                revision: row.2,
                desired_state,
                observed_state,
            });
        }

        Ok(resources)
    }

    pub fn update_desired_state(
        &mut self,
        resource_id: Uuid,
        expected_revision: u64,
        new_state: serde_json::Value,
    ) -> Result<u64, StoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;

        let current_revision: u64 = tx
            .query_row(
                "SELECT revision FROM resources WHERE resource_id = ?1",
                params![resource_id.to_string()],
                |row| row.get(0),
            )
            .optional()?
            .ok_or(StoreError::NotFound(resource_id))?;

        if current_revision != expected_revision {
            return Err(StoreError::Conflict {
                expected: expected_revision,
                actual: current_revision,
            });
        }

        let new_revision = current_revision + 1;
        let new_state_str = serde_json::to_string(&new_state)?;

        tx.execute(
            r#"
            UPDATE resources
            SET revision = ?1, desired_state = ?2
            WHERE resource_id = ?3
            "#,
            params![new_revision, new_state_str, resource_id.to_string()],
        )?;

        tx.commit()?;
        Ok(new_revision)
    }

    pub fn update_observed_state(
        &mut self,
        resource_id: Uuid,
        expected_revision: u64,
        new_observed_state: serde_json::Value,
    ) -> Result<u64, StoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;

        let current_revision: u64 = tx
            .query_row(
                "SELECT revision FROM resources WHERE resource_id = ?1",
                params![resource_id.to_string()],
                |row| row.get(0),
            )
            .optional()?
            .ok_or(StoreError::NotFound(resource_id))?;

        if current_revision != expected_revision {
            return Err(StoreError::Conflict {
                expected: expected_revision,
                actual: current_revision,
            });
        }

        let new_revision = current_revision + 1;
        let new_state_str = serde_json::to_string(&new_observed_state)?;

        tx.execute(
            r#"
            UPDATE resources
            SET revision = ?1, observed_state = ?2
            WHERE resource_id = ?3
            "#,
            params![new_revision, new_state_str, resource_id.to_string()],
        )?;

        tx.commit()?;
        Ok(new_revision)
    }

    pub fn get_tenant_resource(
        &self,
        tenant_id: Uuid,
        resource_id: Uuid,
    ) -> Result<ResourceRecord, StoreError> {
        let mut stmt = self.conn.prepare(
            r#"
            SELECT tenant_id, ownership_mode, revision, desired_state, observed_state
            FROM resources
            WHERE resource_id = ?1 AND tenant_id = ?2
            "#,
        )?;

        let row = stmt
            .query_row(
                params![resource_id.to_string(), tenant_id.to_string()],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, u64>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, Option<String>>(4)?,
                    ))
                },
            )
            .optional()?
            .ok_or(StoreError::NotFound(resource_id))?;

        let tenant_id = Uuid::parse_str(&row.0).map_err(|e| StoreError::Parse(e.to_string()))?;
        let ownership_mode = serde_json::from_str(&row.1)?;
        let desired_state = serde_json::from_str(&row.3)?;
        let observed_state = row.4.map(|s| serde_json::from_str(&s)).transpose()?;

        Ok(ResourceRecord {
            tenant_id,
            resource_id,
            ownership_mode,
            revision: row.2,
            desired_state,
            observed_state,
        })
    }

    pub fn update_tenant_desired_state(
        &mut self,
        tenant_id: Uuid,
        resource_id: Uuid,
        expected_revision: u64,
        new_state: serde_json::Value,
    ) -> Result<u64, StoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;

        let current_revision: u64 = tx
            .query_row(
                "SELECT revision FROM resources WHERE resource_id = ?1 AND tenant_id = ?2",
                params![resource_id.to_string(), tenant_id.to_string()],
                |row| row.get(0),
            )
            .optional()?
            .ok_or(StoreError::NotFound(resource_id))?;

        if current_revision != expected_revision {
            return Err(StoreError::Conflict {
                expected: expected_revision,
                actual: current_revision,
            });
        }

        let new_revision = current_revision + 1;
        let new_state_str = serde_json::to_string(&new_state)?;

        tx.execute(
            r#"
            UPDATE resources
            SET revision = ?1, desired_state = ?2
            WHERE resource_id = ?3 AND tenant_id = ?4
            "#,
            params![
                new_revision,
                new_state_str,
                resource_id.to_string(),
                tenant_id.to_string()
            ],
        )?;

        tx.commit()?;
        Ok(new_revision)
    }

    pub fn delete_tenant_resource(
        &mut self,
        tenant_id: Uuid,
        resource_id: Uuid,
    ) -> Result<(), StoreError> {
        let rows = self.conn.execute(
            "DELETE FROM resources WHERE resource_id = ?1 AND tenant_id = ?2",
            params![resource_id.to_string(), tenant_id.to_string()],
        )?;
        if rows == 0 {
            Err(StoreError::NotFound(resource_id))
        } else {
            Ok(())
        }
    }
}

pub use plugin_outbox::{PluginDelivery, PluginEvent};

#[cfg(test)]
mod tests {
    #[test]
    fn signed_heartbeat_nonce_is_single_use_and_revocation_is_atomic() {
        let directory = TempDir::new();
        let path = directory.path().join("signed.db");
        let node = uuid::Uuid::new_v4();
        let nonce = uuid::Uuid::new_v4();
        {
            let mut store = super::ControlStore::new(&path).unwrap();
            store
                .register_node(node, "signed-test", "hash", "2026-01-01T00:00:00Z")
                .unwrap();
            assert!(store
                .accept_signed_heartbeat(node, "hash", nonce, 1000, "now")
                .unwrap());
        }
        let mut store = super::ControlStore::new(&path).unwrap();
        assert!(!store
            .accept_signed_heartbeat(node, "hash", nonce, 1001, "now")
            .unwrap());
        assert!(!store
            .accept_signed_heartbeat(node, "wrong", uuid::Uuid::new_v4(), 1001, "now")
            .unwrap());
        store.revoke_node(node, "now").unwrap();
        assert!(!store
            .accept_signed_heartbeat(node, "hash", uuid::Uuid::new_v4(), 1002, "now")
            .unwrap());
    }

    use super::*;
    use serde_json::json;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::thread;
    use std::time::SystemTime;

    static TEMP_COUNTER: AtomicUsize = AtomicUsize::new(0);

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new() -> Self {
            let timestamp = SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let count = TEMP_COUNTER.fetch_add(1, Ordering::SeqCst);
            let target_dir = std::env::current_dir().unwrap().join("target");
            let _ = fs::create_dir_all(&target_dir);
            let path = target_dir.join(format!("test_dir_{}_{}", timestamp, count));
            fs::create_dir(&path).unwrap();
            let mut perms = fs::metadata(&path).unwrap().permissions();
            perms.set_mode(0o700);
            fs::set_permissions(&path, perms).unwrap();
            Self { path }
        }

        fn path(&self) -> &std::path::Path {
            &self.path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn test_store_creation_and_reopen() {
        let temp_dir = TempDir::new();
        let db_path = temp_dir.path().join("store.db");

        let tenant_id = Uuid::new_v4();
        let resource_id = Uuid::new_v4();
        let desired = json!({"status": "active"});

        {
            let mut store = ControlStore::new(&db_path).unwrap();
            store
                .create_resource(
                    tenant_id,
                    resource_id,
                    OwnershipMode::TenantOwned,
                    desired.clone(),
                )
                .unwrap();
        }

        {
            let store = ControlStore::new(&db_path).unwrap();
            let record = store.get_resource(resource_id).unwrap();
            assert_eq!(record.tenant_id, tenant_id);
            assert_eq!(record.desired_state, desired);
            assert_eq!(record.revision, 1);
        }
    }

    #[test]
    fn test_revision_conflict() {
        let mut store = ControlStore::new_in_memory().unwrap();
        let tenant_id = Uuid::new_v4();
        let resource_id = Uuid::new_v4();

        store
            .create_resource(
                tenant_id,
                resource_id,
                OwnershipMode::PlatformManaged,
                json!({}),
            )
            .unwrap();

        // Update with correct revision
        let new_rev = store
            .update_desired_state(resource_id, 1, json!({"status": "pending"}))
            .unwrap();
        assert_eq!(new_rev, 2);

        // Update with wrong revision
        let err = store
            .update_desired_state(resource_id, 1, json!({"status": "active"}))
            .unwrap_err();
        match err {
            StoreError::Conflict { expected, actual } => {
                assert_eq!(expected, 1);
                assert_eq!(actual, 2);
            }
            _ => panic!("Expected Conflict error"),
        }
    }

    #[test]
    fn test_ownership_filters() {
        let mut store = ControlStore::new_in_memory().unwrap();
        let tenant1 = Uuid::new_v4();
        let tenant2 = Uuid::new_v4();

        let r1 = Uuid::new_v4();
        let r2 = Uuid::new_v4();
        let r3 = Uuid::new_v4();

        store
            .create_resource(tenant1, r1, OwnershipMode::TenantOwned, json!({}))
            .unwrap();
        store
            .create_resource(tenant1, r2, OwnershipMode::PlatformManaged, json!({}))
            .unwrap();
        store
            .create_resource(tenant2, r3, OwnershipMode::ExternallyManaged, json!({}))
            .unwrap();

        let t1_resources = store.list_tenant_resources(tenant1).unwrap();
        assert_eq!(t1_resources.len(), 2);
        assert!(t1_resources.iter().any(|r| r.resource_id == r1));
        assert!(t1_resources.iter().any(|r| r.resource_id == r2));

        let t2_resources = store.list_tenant_resources(tenant2).unwrap();
        assert_eq!(t2_resources.len(), 1);
        assert_eq!(t2_resources[0].resource_id, r3);
    }

    #[test]
    fn test_concurrent_transactions() {
        let temp_dir = TempDir::new();
        let db_path = temp_dir.path().join("store.db");
        let tenant_id = Uuid::new_v4();
        let resource_id = Uuid::new_v4();

        {
            let mut store = ControlStore::new(&db_path).unwrap();
            store
                .create_resource(
                    tenant_id,
                    resource_id,
                    OwnershipMode::TenantOwned,
                    json!({}),
                )
                .unwrap();
        }

        let path1 = db_path.clone();
        let t1 = thread::spawn(move || {
            let mut store = ControlStore::new(&path1).unwrap();
            let mut record = store.get_resource(resource_id).unwrap();
            let mut retries = 0;
            while retries < 10 {
                match store.update_desired_state(resource_id, record.revision, json!({"a": 1})) {
                    Ok(_) => break,
                    Err(StoreError::Conflict { .. }) => {
                        record = store.get_resource(resource_id).unwrap();
                    }
                    Err(StoreError::Database(e))
                        if e.to_string().contains("database is locked") =>
                    {
                        thread::sleep(std::time::Duration::from_millis(50));
                        retries += 1;
                    }
                    Err(e) => panic!("Unexpected error: {:?}", e),
                }
            }
        });

        let path2 = db_path.clone();
        let t2 = thread::spawn(move || {
            let mut store = ControlStore::new(&path2).unwrap();
            let mut record = store.get_resource(resource_id).unwrap();
            let mut retries = 0;
            while retries < 10 {
                match store.update_observed_state(resource_id, record.revision, json!({"b": 2})) {
                    Ok(_) => break,
                    Err(StoreError::Conflict { .. }) => {
                        record = store.get_resource(resource_id).unwrap();
                    }
                    Err(StoreError::Database(e))
                        if e.to_string().contains("database is locked") =>
                    {
                        thread::sleep(std::time::Duration::from_millis(50));
                        retries += 1;
                    }
                    Err(e) => panic!("Unexpected error: {:?}", e),
                }
            }
        });

        t1.join().unwrap();
        t2.join().unwrap();

        let store = ControlStore::new(&db_path).unwrap();
        let record = store.get_resource(resource_id).unwrap();
        assert_eq!(record.revision, 3); // 1 + 1 for each thread
        assert_eq!(record.desired_state, json!({"a": 1}));
        assert_eq!(record.observed_state, Some(json!({"b": 2})));
    }

    #[test]
    fn test_crash_safe_migrations() {
        let temp_dir = TempDir::new();
        let db_path = temp_dir.path().join("store.db");

        // First pass: apply migrations
        {
            let mut conn = Connection::open(&db_path).unwrap();
            ControlStore::run_migrations(&mut conn).unwrap();
        }

        // Second pass: should be a no-op / safe to rerun
        {
            let store = ControlStore::new(&db_path).unwrap();
            let conn = store.conn;
            let user_version: u32 = conn
                .query_row("PRAGMA user_version", [], |row| row.get(0))
                .unwrap();
            assert_eq!(user_version, 62);
            let website_tables: u32 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name IN ('websites', 'website_operations')",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(website_tables, 2);
            let has_tenant_id: bool = conn
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM pragma_table_info('websites') WHERE name = 'tenant_id')",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            assert!(has_tenant_id);
        }
    }

    fn create_legacy_v3_website_schema(conn: &Connection) {
        conn.execute_batch(
            r#"
            CREATE TABLE websites (
                site_id TEXT PRIMARY KEY,
                domain TEXT NOT NULL COLLATE NOCASE UNIQUE,
                spec TEXT NOT NULL,
                state TEXT NOT NULL,
                last_error TEXT,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                operation_request_id TEXT NOT NULL,
                job_id TEXT
            );
            CREATE TABLE website_operations (
                idempotency_key TEXT PRIMARY KEY,
                fingerprint TEXT NOT NULL,
                operation TEXT NOT NULL,
                site_id TEXT NOT NULL,
                request_id TEXT NOT NULL,
                site_snapshot TEXT NOT NULL,
                job_id TEXT,
                previous_site_snapshot TEXT
            );
            PRAGMA user_version = 3;
            "#,
        )
        .unwrap();
    }

    #[test]
    fn tenant_migration_adds_column_to_empty_pre_release_schema() {
        let mut conn = Connection::open_in_memory().unwrap();
        create_legacy_v3_website_schema(&conn);

        ControlStore::run_migrations(&mut conn).unwrap();

        let user_version: u32 = conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(user_version, 62);
        let has_tenant_id: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM pragma_table_info('websites') WHERE name = 'tenant_id')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(has_tenant_id);
    }

    #[test]
    fn tenant_migration_refuses_to_guess_ownership_of_legacy_sites() {
        let mut conn = Connection::open_in_memory().unwrap();
        create_legacy_v3_website_schema(&conn);
        conn.execute(
            "INSERT INTO websites (site_id, domain, spec, state, created_at, updated_at, operation_request_id) VALUES (?1, ?2, ?3, ?4, ?5, ?5, ?6)",
            params![
                Uuid::new_v4().to_string(),
                "legacy.example.test",
                r#"{"kind":"static","document_root":"/srv/fusionpanel/sites/legacy.example.test"}"#,
                "active",
                "2026-11-16T00:00:00Z",
                Uuid::new_v4().to_string(),
            ],
        )
        .unwrap();

        let result = ControlStore::run_migrations(&mut conn);
        assert!(
            matches!(result, Err(StoreError::Parse(message)) if message.contains("without tenant ownership"))
        );

        let website_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM websites", [], |row| row.get(0))
            .unwrap();
        assert_eq!(website_count, 1);
        let user_version: u32 = conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(user_version, 62);
    }

    #[test]
    fn tenant_migration_refuses_to_guess_ownership_of_legacy_operation_snapshots() {
        let mut conn = Connection::open_in_memory().unwrap();
        create_legacy_v3_website_schema(&conn);
        conn.execute(
            "INSERT INTO website_operations (idempotency_key, fingerprint, operation, site_id, request_id, site_snapshot) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                "legacy-create",
                "{}",
                "site.apply",
                Uuid::new_v4().to_string(),
                Uuid::new_v4().to_string(),
                r#"{"record":{"id":"legacy","domain":"legacy.example.test","kind":"static","document_root":"/srv/fusionpanel/sites/legacy.example.test","state":"active","last_error":null,"created_at":"2026-11-16T00:00:00Z","updated_at":"2026-11-16T00:00:00Z"},"request_id":"legacy","job_id":null}"#,
            ],
        )
        .unwrap();

        let result = ControlStore::run_migrations(&mut conn);
        assert!(
            matches!(result, Err(StoreError::Parse(message)) if message.contains("without tenant ownership"))
        );

        let operation_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM website_operations", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(operation_count, 1);
        let user_version: u32 = conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(user_version, 62);
    }

    #[test]
    fn test_tenant_isolation_boundary() {
        let mut store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();
        let resource_id = Uuid::new_v4();

        store
            .create_resource(
                tenant_a,
                resource_id,
                OwnershipMode::TenantOwned,
                json!({"config": "secret_a"}),
            )
            .unwrap();

        // Tenant A can access and update
        let res_a = store.get_tenant_resource(tenant_a, resource_id).unwrap();
        assert_eq!(res_a.desired_state, json!({"config": "secret_a"}));

        // Tenant B CANNOT read resource_id
        let err_read = store
            .get_tenant_resource(tenant_b, resource_id)
            .unwrap_err();
        assert!(matches!(err_read, StoreError::NotFound(_)));

        // Tenant B CANNOT update resource_id
        let err_update = store
            .update_tenant_desired_state(tenant_b, resource_id, 1, json!({"config": "hacked"}))
            .unwrap_err();
        assert!(matches!(err_update, StoreError::NotFound(_)));

        // Tenant B CANNOT delete resource_id
        let err_delete = store
            .delete_tenant_resource(tenant_b, resource_id)
            .unwrap_err();
        assert!(matches!(err_delete, StoreError::NotFound(_)));

        // State for Tenant A is completely untouched
        let res_a_after = store.get_tenant_resource(tenant_a, resource_id).unwrap();
        assert_eq!(res_a_after.revision, 1);
        assert_eq!(res_a_after.desired_state, json!({"config": "secret_a"}));

        // Tenant A deletes successfully
        store.delete_tenant_resource(tenant_a, resource_id).unwrap();
        assert!(store.get_tenant_resource(tenant_a, resource_id).is_err());
    }

    #[test]
    fn test_node_registration_and_heartbeat_persist_without_listing_token_hash() {
        let temp_dir = TempDir::new();
        let db_path = temp_dir.path().join("nodes.db");
        let node_id = Uuid::new_v4();
        {
            let mut store = ControlStore::new(&db_path).unwrap();
            assert_eq!(
                store
                    .register_node(node_id, "worker-1", "stored-hash", "2026-11-15T12:00:00Z")
                    .unwrap(),
                node_id
            );
            assert_eq!(
                store.node_token_hash(node_id).unwrap().as_deref(),
                Some("stored-hash")
            );
            assert!(store.touch_node(node_id, "2026-11-15T12:00:02Z").unwrap());
        }
        let store = ControlStore::new(&db_path).unwrap();
        let nodes = store.list_nodes().unwrap();
        assert_eq!(nodes.len(), 1);
        assert_eq!(nodes[0].node_id, node_id);
        assert_eq!(nodes[0].last_heartbeat, "2026-11-15T12:00:02Z");
    }

    #[test]
    fn test_node_reregistration_keeps_identity_and_rotates_token_hash() {
        let mut store = ControlStore::new_in_memory().unwrap();
        let original_id = Uuid::new_v4();
        let proposed_id = Uuid::new_v4();

        assert_eq!(
            store
                .register_node(
                    original_id,
                    "worker-1",
                    "first-hash",
                    "2026-11-15T12:00:00Z"
                )
                .unwrap(),
            original_id
        );
        assert_eq!(
            store
                .register_node(
                    proposed_id,
                    "worker-1",
                    "second-hash",
                    "2026-11-15T12:01:00Z"
                )
                .unwrap(),
            original_id
        );
        assert_eq!(
            store.node_token_hash(original_id).unwrap().as_deref(),
            Some("second-hash")
        );
        assert_eq!(store.list_nodes().unwrap().len(), 1);
    }
}

#[cfg(test)]
mod s50_disk_full_tests;

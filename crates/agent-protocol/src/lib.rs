#![forbid(unsafe_code)]

pub mod compose_v1;
pub mod host_v3;
pub mod node_auth;
pub mod v3v4;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub version: u32,
    pub request_id: Uuid,
    #[serde(flatten)]
    pub operation: Operation,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "operation", content = "payload", deny_unknown_fields)]
pub enum Operation {
    #[serde(rename = "system.info")]
    SystemInfo(SystemInfoPayload),
    #[serde(rename = "build.host")]
    BuildHost(BuildHostPayload),
    #[serde(rename = "site.validate")]
    SiteValidate(SiteValidatePayload),
    #[serde(rename = "site.apply")]
    SiteApply(SiteApplyPayload),
    #[serde(rename = "site.delete")]
    SiteDelete(SiteDeletePayload),
    #[serde(rename = "tls.apply")]
    TlsApply(TlsApplyPayload),
    #[serde(rename = "tls.delete")]
    TlsDelete(TlsDeletePayload),
    #[serde(rename = "database.apply")]
    DatabaseApply(DatabaseApplyPayload),
    #[serde(rename = "database.delete")]
    DatabaseDelete(DatabaseDeletePayload),
    #[serde(rename = "database.user.create")]
    DatabaseUserCreate(DatabaseUserCreatePayload),
    #[serde(rename = "backup.create")]
    BackupCreate(BackupCreatePayload),
    #[serde(rename = "backup.restore")]
    BackupRestore(BackupRestorePayload),
    #[serde(rename = "dns.zone.apply")]
    DnsZoneApply(DnsZoneApplyPayload),
    #[serde(rename = "dns.zone.apply_bound")]
    DnsZoneApplyBound(DnsZoneApplyBoundPayload),
    #[serde(rename = "dns.zone.delete")]
    DnsZoneDelete(DnsZoneDeletePayload),
    #[serde(rename = "dns.probe")]
    DnsProbe(DnsProbePayload),
    #[serde(rename = "cron.apply")]
    CronApply(CronApplyPayload),
    #[serde(rename = "cron.delete")]
    CronDelete(CronDeletePayload),
    #[serde(rename = "cron.run_now")]
    CronRunNow(CronRunNowPayload),
    #[serde(rename = "compose.apply")]
    ComposeApply(compose_v1::ComposePayload),
    #[serde(rename = "container.apply")]
    ContainerApply(ContainerApplyPayload),
    #[serde(rename = "container.start")]
    ContainerStart(ContainerLifecyclePayload),
    #[serde(rename = "container.stop")]
    ContainerStop(ContainerLifecyclePayload),
    #[serde(rename = "container.restart")]
    ContainerRestart(ContainerLifecyclePayload),
    #[serde(rename = "container.delete")]
    ContainerDelete(ContainerDeletePayload),
    #[serde(rename = "mail.domain.apply")]
    MailDomainApply(MailDomainApplyPayload),
    #[serde(rename = "mail.domain.delete")]
    MailDomainDelete(MailDomainDeletePayload),
    #[serde(rename = "mail.dkim.apply")]
    MailDkimApply(MailDkimApplyPayload),
    #[serde(rename = "deployment.promote")]
    DeploymentPromote(DeploymentPromotePayload),
    #[serde(rename = "deployment.rollback")]
    DeploymentRollback(DeploymentRollbackPayload),
    #[serde(rename = "wordpress.install")]
    WordPressInstall(WordPressInstallPayload),
    #[serde(rename = "wordpress.update")]
    WordPressUpdate(WordPressUpdatePayload),
    #[serde(rename = "wordpress.delete")]
    WordPressDelete(WordPressDeletePayload),
    #[serde(rename = "security.policy.apply")]
    SecurityPolicyApply(SecurityPolicyApplyPayload),
    #[serde(rename = "security.policy.rollback")]
    SecurityPolicyRollback(SecurityPolicyRollbackPayload),
    #[serde(rename = "secret.rotate")]
    SecretRotate(SecretRotatePayload),
    #[serde(rename = "migration.stage")]
    MigrationStage(MigrationStagePayload),
    #[serde(rename = "migration.cutover")]
    MigrationCutover(MigrationCutoverPayload),
    #[serde(rename = "migration.rollback")]
    MigrationRollback(MigrationRollbackPayload),
}

/// Inventory-resolved host operations. Paths and credentials never cross the queue.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct BuildHostPayload {
    pub tenant_id: Uuid,
    /// CI/CD target ID, used as the protected inventory project key.
    pub project_id: Uuid,
    pub node_id: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build_system: Option<String>,
    /// Optional W3C context forwarded from the authenticated dispatch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub traceparent: Option<String>,
    pub action: BuildHostAction,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum BuildHostAction {
    Build { revision: String },
    BuildPreview { revision: String, preview_id: Uuid },
    PreviewDown { preview_id: Uuid },
    ComposeUp,
    ComposeSleep,
    ComposeWake,
    GpuProbe,
}
fn valid_traceparent(s: &str) -> bool {
    let parts: Vec<_> = s.split('-').collect();
    let hex = |v: &str, n: usize| {
        v.len() == n
            && v.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    };
    parts.len() == 4
        && parts[0] == "00"
        && hex(parts[1], 32)
        && hex(parts[2], 16)
        && hex(parts[3], 2)
        && parts[1].bytes().any(|b| b != b'0')
        && parts[2].bytes().any(|b| b != b'0')
}
impl BuildHostPayload {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self
            .traceparent
            .as_ref()
            .is_some_and(|s| !valid_traceparent(s))
        {
            return Err(ValidationError::InvalidBuildOperation);
        }
        if self
            .build_system
            .as_deref()
            .is_some_and(|s| !matches!(s, "nixpacks" | "buildpacks" | "podman-dockerfile"))
        {
            return Err(ValidationError::InvalidBuildOperation);
        }
        if self.tenant_id.is_nil() || self.project_id.is_nil() || self.node_id.is_nil() {
            return Err(ValidationError::InvalidBuildOperation);
        }
        if matches!(&self.action, BuildHostAction::BuildPreview { preview_id, .. } | BuildHostAction::PreviewDown { preview_id } if preview_id.is_nil())
        {
            return Err(ValidationError::InvalidBuildOperation);
        }
        if let BuildHostAction::Build { revision }
        | BuildHostAction::BuildPreview { revision, .. } = &self.action
        {
            if !matches!(revision.len(), 40 | 64)
                || !revision.bytes().all(|b| b.is_ascii_hexdigit())
            {
                return Err(ValidationError::InvalidBuildOperation);
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SystemInfoPayload {}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SiteValidatePayload {
    pub domain: String,
    pub document_root: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SiteApplyPayload {
    pub site_id: Uuid,
    pub domain: String,
    pub spec: SiteSpec,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ManagedRuntimeKind {
    Nodejs,
    Python,
}

impl ManagedRuntimeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Nodejs => "nodejs",
            Self::Python => "python",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", deny_unknown_fields)]
pub enum SiteSpec {
    #[serde(rename = "static")]
    Static { document_root: String },
    #[serde(rename = "reverse_proxy")]
    ReverseProxy { upstream_url: String },
    #[serde(rename = "managed_runtime")]
    ManagedRuntime {
        runtime: ManagedRuntimeKind,
        runtime_version: String,
        entrypoint: String,
        port: u16,
        image: String,
        #[serde(default)]
        healthcheck_path: Option<String>,
        #[serde(default)]
        env: BTreeMap<String, String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SiteDeletePayload {
    pub site_id: Uuid,
    pub domain: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "mode", deny_unknown_fields)]
pub enum TlsCertificateSource {
    #[serde(rename = "custom_pem")]
    CustomPem {
        certificate_pem: String,
        private_key_pem: String,
    },
    #[serde(rename = "acme_http01")]
    AcmeHttp01 {
        acme_directory_url: String,
        #[serde(default)]
        contact_email: Option<String>,
    },
    #[serde(rename = "acme_dns01")]
    AcmeDns01 {
        acme_directory_url: String,
        dns_provider: String,
        #[serde(default)]
        contact_email: Option<String>,
        #[serde(default)]
        wildcard_san: bool,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TlsApplyPayload {
    pub site_id: Uuid,
    pub domain: String,
    pub spec: SiteSpec,
    pub source: TlsCertificateSource,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TlsDeletePayload {
    pub site_id: Uuid,
    pub domain: String,
    pub spec: SiteSpec,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DatabaseEngineKind {
    Postgresql,
    Mariadb,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DatabaseApplyPayload {
    pub database_id: Uuid,
    pub name: String,
    pub engine: DatabaseEngineKind,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DatabaseDeletePayload {
    pub database_id: Uuid,
    pub name: String,
    pub engine: DatabaseEngineKind,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DatabaseUserCreatePayload {
    pub database_id: Uuid,
    pub database_name: String,
    pub engine: DatabaseEngineKind,
    pub username: String,
    pub password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum BackupTarget {
    Site {
        site_id: Uuid,
        domain: String,
        document_root: String,
    },
    Database {
        database_id: Uuid,
        name: String,
        engine: DatabaseEngineKind,
    },
    Bundle {
        site_id: Uuid,
        domain: String,
        document_root: String,
        database_id: Uuid,
        database_name: String,
        engine: DatabaseEngineKind,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum BackupDestination {
    Local {
        base_dir: String,
    },
    S3 {
        endpoint: String,
        bucket: String,
        region: String,
        access_key: String,
        secret_key: String,
        #[serde(default)]
        prefix: Option<String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct BackupCreatePayload {
    pub backup_id: Uuid,
    pub tenant_id: Uuid,
    pub archive_key: String,
    pub target: BackupTarget,
    pub destination: BackupDestination,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct BackupRestorePayload {
    pub backup_id: Uuid,
    pub tenant_id: Uuid,
    pub archive_key: String,
    pub target: BackupTarget,
    pub destination: BackupDestination,
    #[serde(default)]
    pub expected_sha256: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "UPPERCASE")]
pub enum DnsRecordType {
    A,
    #[serde(rename = "AAAA")]
    Aaaa,
    #[serde(rename = "CNAME")]
    Cname,
    #[serde(rename = "MX")]
    Mx,
    #[serde(rename = "TXT")]
    Txt,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DnsRecordSpec {
    pub name: String,
    pub record_type: DnsRecordType,
    pub value: String,
    pub ttl: u32,
    #[serde(default)]
    pub priority: Option<u16>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DnsZoneApplyPayload {
    pub zone_id: Uuid,
    pub domain: String,
    pub serial: u32,
    pub default_ttl: u32,
    pub records: Vec<DnsRecordSpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DnsZoneApplyBoundPayload {
    pub tenant_id: Uuid,
    pub node_id: Uuid,
    pub previous: DnsZoneApplyPayload,
    pub desired: DnsZoneApplyPayload,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DnsZoneDeletePayload {
    pub zone_id: Uuid,
    pub domain: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DnsProbePayload {
    pub zone_id: Uuid,
    pub domain: String,
    pub record_name: String,
    pub record_type: DnsRecordType,
    #[serde(default)]
    pub expected_substring: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CronJobSpec {
    pub cron_id: Uuid,
    pub name: String,
    pub schedule: String,
    pub command: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CronApplyPayload {
    pub tenant_id: Uuid,
    pub cron_id: Uuid,
    pub jobs: Vec<CronJobSpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CronDeletePayload {
    pub tenant_id: Uuid,
    pub cron_id: Uuid,
    pub jobs: Vec<CronJobSpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CronRunNowPayload {
    pub tenant_id: Uuid,
    pub cron_id: Uuid,
    pub command: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Default)]
#[serde(rename_all = "snake_case")]
pub enum ContainerPortProtocol {
    #[default]
    Tcp,
    Udp,
}

impl ContainerPortProtocol {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Tcp => "tcp",
            Self::Udp => "udp",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(deny_unknown_fields)]
pub struct ContainerPortMapping {
    pub host_port: u16,
    pub container_port: u16,
    #[serde(default)]
    pub protocol: ContainerPortProtocol,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ContainerResourceLimits {
    pub cpu_millicores: u32,
    pub memory_bytes: u64,
    #[serde(default)]
    pub pids_limit: Option<u32>,
}

impl ContainerResourceLimits {
    pub const MIN_CPU_MILLICORES: u32 = 50;
    pub const MAX_CPU_MILLICORES: u32 = 64_000;
    pub const MIN_MEMORY_BYTES: u64 = 4 * 1024 * 1024; // 4 MiB
    pub const MAX_MEMORY_BYTES: u64 = 256 * 1024 * 1024 * 1024; // 256 GiB
    pub const MAX_PIDS_LIMIT: u32 = 32_768;

    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.cpu_millicores < Self::MIN_CPU_MILLICORES
            || self.cpu_millicores > Self::MAX_CPU_MILLICORES
        {
            return Err(ValidationError::InvalidContainerResources);
        }
        if self.memory_bytes < Self::MIN_MEMORY_BYTES || self.memory_bytes > Self::MAX_MEMORY_BYTES
        {
            return Err(ValidationError::InvalidContainerResources);
        }
        if let Some(pids) = self.pids_limit {
            if pids == 0 || pids > Self::MAX_PIDS_LIMIT {
                return Err(ValidationError::InvalidContainerResources);
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ContainerRestartPolicy {
    No,
    Always,
    OnFailure,
    #[default]
    UnlessStopped,
}

impl ContainerRestartPolicy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::No => "no",
            Self::Always => "always",
            Self::OnFailure => "on_failure",
            Self::UnlessStopped => "unless_stopped",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "no" => Some(Self::No),
            "always" => Some(Self::Always),
            "on_failure" => Some(Self::OnFailure),
            "unless_stopped" => Some(Self::UnlessStopped),
            _ => None,
        }
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MailMailboxSpec {
    pub mailbox_id: Uuid,
    pub address: String,
    pub local_part: String,
    pub quota_bytes: u64,
    pub active: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password_hash: Option<String>,
}

impl std::fmt::Debug for MailMailboxSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MailMailboxSpec")
            .field("mailbox_id", &self.mailbox_id)
            .field("address", &self.address)
            .field("local_part", &self.local_part)
            .field("quota_bytes", &self.quota_bytes)
            .field("active", &self.active)
            .field(
                "password_hash",
                &self.password_hash.as_ref().map(|_| "[REDACTED]"),
            )
            .finish()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ContainerApplyPayload {
    pub container_id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub image: String,
    #[serde(default)]
    pub ports: Vec<ContainerPortMapping>,
    pub resources: ContainerResourceLimits,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub command: Vec<String>,
    #[serde(default)]
    pub restart_policy: ContainerRestartPolicy,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MailAliasSpec {
    pub alias_id: Uuid,
    pub source: String,
    pub destinations: Vec<String>,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MailDkimSpec {
    pub selector: String,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dns_zone_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub txt_record: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MailDomainApplyPayload {
    pub domain_id: Uuid,
    pub tenant_id: Uuid,
    pub node_id: Uuid,
    pub domain: String,
    pub revision: u64,
    pub active: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dns_zone_id: Option<Uuid>,
    #[serde(default)]
    pub mailboxes: Vec<MailMailboxSpec>,
    #[serde(default)]
    pub aliases: Vec<MailAliasSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dkim: Option<MailDkimSpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ContainerLifecyclePayload {
    pub container_id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MailDomainDeletePayload {
    pub domain_id: Uuid,
    pub tenant_id: Uuid,
    pub node_id: Uuid,
    pub domain: String,
    pub revision: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ContainerDeletePayload {
    pub container_id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MailDkimApplyPayload {
    pub domain_id: Uuid,
    pub tenant_id: Uuid,
    pub node_id: Uuid,
    pub domain: String,
    pub revision: u64,
    pub selector: String,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dns_zone_id: Option<Uuid>,
    #[serde(default)]
    pub rotate: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ContainerOperationResult {
    pub container_id: Uuid,
    #[serde(default)]
    pub runtime_id: Option<String>,
    pub state: String,
    #[serde(default)]
    pub image_digest: Option<String>,
    #[serde(default)]
    pub ports: Vec<ContainerPortMapping>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MailDkimResult {
    pub selector: String,
    pub txt_record: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub public_key_pem: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MailOperationResult {
    pub domain_id: Uuid,
    pub revision: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dkim: Option<MailDkimResult>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DeploymentPromotePayload {
    pub project_id: Uuid,
    pub tenant_id: Uuid,
    pub node_id: Uuid,
    pub revision_id: Uuid,
    pub revision_number: u64,
    pub project_name: String,
    pub container_name: String,
    pub image_digest: String,
    pub container_port: u16,
    #[serde(default = "default_health_path")]
    pub health_path: String,
    pub resources: ContainerResourceLimits,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site_domain: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_revision_number: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_container_name: Option<String>,
}

fn default_health_path() -> String {
    "/".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DeploymentRollbackPayload {
    pub project_id: Uuid,
    pub tenant_id: Uuid,
    pub node_id: Uuid,
    pub target_revision_id: Uuid,
    pub target_revision_number: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_revision_number: Option<u64>,
    pub project_name: String,
    pub container_name: String,
    pub image_digest: String,
    pub container_port: u16,
    #[serde(default = "default_health_path")]
    pub health_path: String,
    pub resources: ContainerResourceLimits,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site_domain: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DeploymentOperationResult {
    pub project_id: Uuid,
    pub revision_id: Uuid,
    pub revision_number: u64,
    pub active_container_name: String,
    pub active_host_port: u16,
    pub image_digest: String,
    pub route_switched: bool,
    pub previous_retained: bool,
    #[serde(default)]
    pub uncertain: bool,
}

fn validate_deployment_fields(
    image_digest: &str,
    container_port: u16,
    container_name: &str,
    health_path: &str,
) -> Result<(), ValidationError> {
    if !valid_pinned_image_ref(image_digest) {
        return Err(ValidationError::InvalidContainerImage);
    }
    if container_port == 0 {
        return Err(ValidationError::InvalidContainerPorts);
    }
    if container_name.is_empty() || container_name.len() > 63 {
        return Err(ValidationError::InvalidContainerName);
    }
    if !health_path.starts_with('/') || health_path.contains(' ') {
        return Err(ValidationError::InvalidUpstreamUrl);
    }
    Ok(())
}

impl DeploymentPromotePayload {
    pub fn validate(&self) -> Result<(), ValidationError> {
        validate_deployment_fields(
            &self.image_digest,
            self.container_port,
            &self.container_name,
            &self.health_path,
        )
    }
}

impl DeploymentRollbackPayload {
    pub fn validate(&self) -> Result<(), ValidationError> {
        validate_deployment_fields(
            &self.image_digest,
            self.container_port,
            &self.container_name,
            &self.health_path,
        )
    }
}

pub const SUPPORTED_WORDPRESS_VERSIONS: &[&str] = &["6.6.2", "6.7.1"];
pub const SUPPORTED_WORDPRESS_UPGRADE_FROM: &str = "6.6.2";
pub const SUPPORTED_WORDPRESS_UPGRADE_TO: &str = "6.7.1";

pub fn valid_wordpress_version(version: &str) -> bool {
    SUPPORTED_WORDPRESS_VERSIONS.contains(&version)
}

pub fn valid_wordpress_upgrade_pair(from_version: &str, to_version: &str) -> bool {
    from_version == SUPPORTED_WORDPRESS_UPGRADE_FROM && to_version == SUPPORTED_WORDPRESS_UPGRADE_TO
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct WordPressInstallPayload {
    pub instance_id: Uuid,
    pub site_id: Uuid,
    pub domain: String,
    pub title: String,
    pub admin_user: String,
    pub admin_email: String,
    pub admin_password: String,
    pub db_host: String,
    pub db_port: u16,
    pub db_name: String,
    pub db_user: String,
    pub db_password: String,
    pub runtime_version: String,
    pub container_image: String,
    pub container_name: String,
    pub host_port: u16,
    pub document_root: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct WordPressUpdatePayload {
    pub instance_id: Uuid,
    pub site_id: Uuid,
    pub domain: String,
    pub current_version: String,
    pub target_version: String,
    pub target_image: String,
    pub container_name: String,
    pub host_port: u16,
    pub document_root: String,
    pub restore_point_id: Uuid,
    pub db_host: String,
    pub db_port: u16,
    pub db_name: String,
    pub db_user: String,
    pub db_password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct WordPressDeletePayload {
    pub instance_id: Uuid,
    pub site_id: Uuid,
    pub domain: String,
    pub container_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct WordPressOperationResult {
    pub instance_id: Uuid,
    pub runtime_version: String,
    pub container_name: String,
    pub host_port: u16,
    #[serde(default)]
    pub restore_point_id: Option<Uuid>,
    #[serde(default)]
    pub wp_admin_url: Option<String>,
    #[serde(default)]
    pub rolled_back: bool,
}

impl WordPressInstallPayload {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.instance_id.is_nil() {
            return Err(ValidationError::InvalidWordPressInstanceId);
        }
        if self.site_id.is_nil() {
            return Err(ValidationError::InvalidSiteId);
        }
        if !valid_domain(&self.domain) || self.domain != self.domain.to_ascii_lowercase() {
            return Err(ValidationError::InvalidDomain);
        }
        if self.title.trim().is_empty() || self.title.len() > 120 {
            return Err(ValidationError::InvalidWordPressTitle);
        }
        if self.admin_user.trim().is_empty()
            || self.admin_user.len() > 60
            || !self
                .admin_user
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
        {
            return Err(ValidationError::InvalidWordPressUser);
        }
        if !valid_contact_email(&self.admin_email) {
            return Err(ValidationError::InvalidContactEmail);
        }
        if self.admin_password.len() < 8 || self.db_password.len() < 8 {
            return Err(ValidationError::InvalidDatabasePassword);
        }
        if !valid_database_identifier(&self.db_name) || !valid_database_identifier(&self.db_user) {
            return Err(ValidationError::InvalidDatabaseIdentifier);
        }
        if self.db_host.trim().is_empty() || self.db_port == 0 {
            return Err(ValidationError::InvalidDatabaseIdentifier);
        }
        if !valid_wordpress_version(&self.runtime_version) {
            return Err(ValidationError::InvalidWordPressVersion);
        }
        if !valid_pinned_image_ref(&self.container_image) {
            return Err(ValidationError::InvalidContainerImage);
        }
        if self.container_name.is_empty() || self.container_name.len() > 63 {
            return Err(ValidationError::InvalidContainerName);
        }
        if self.host_port == 0 {
            return Err(ValidationError::InvalidContainerPorts);
        }
        if !valid_document_root_for_domain(&self.domain, &self.document_root) {
            return Err(ValidationError::InvalidDocumentRoot);
        }
        Ok(())
    }
}

impl WordPressUpdatePayload {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.instance_id.is_nil() {
            return Err(ValidationError::InvalidWordPressInstanceId);
        }
        if self.site_id.is_nil() {
            return Err(ValidationError::InvalidSiteId);
        }
        if !valid_domain(&self.domain) || self.domain != self.domain.to_ascii_lowercase() {
            return Err(ValidationError::InvalidDomain);
        }
        if !valid_wordpress_upgrade_pair(&self.current_version, &self.target_version) {
            return Err(ValidationError::InvalidWordPressVersion);
        }
        if !valid_pinned_image_ref(&self.target_image) {
            return Err(ValidationError::InvalidContainerImage);
        }
        if self.container_name.is_empty() || self.container_name.len() > 63 {
            return Err(ValidationError::InvalidContainerName);
        }
        if self.host_port == 0 {
            return Err(ValidationError::InvalidContainerPorts);
        }
        if !valid_document_root_for_domain(&self.domain, &self.document_root) {
            return Err(ValidationError::InvalidDocumentRoot);
        }
        if self.restore_point_id.is_nil() {
            return Err(ValidationError::InvalidBackupId);
        }
        if !valid_database_identifier(&self.db_name) || !valid_database_identifier(&self.db_user) {
            return Err(ValidationError::InvalidDatabaseIdentifier);
        }
        if self.db_host.trim().is_empty() || self.db_port == 0 || self.db_password.len() < 8 {
            return Err(ValidationError::InvalidDatabasePassword);
        }
        Ok(())
    }
}

impl WordPressDeletePayload {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.instance_id.is_nil() {
            return Err(ValidationError::InvalidWordPressInstanceId);
        }
        if self.site_id.is_nil() {
            return Err(ValidationError::InvalidSiteId);
        }
        if !valid_domain(&self.domain) || self.domain != self.domain.to_ascii_lowercase() {
            return Err(ValidationError::InvalidDomain);
        }
        if self.container_name.is_empty() || self.container_name.len() > 63 {
            return Err(ValidationError::InvalidContainerName);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct FirewallRuleSpec {
    pub port: u16,
    pub protocol: String,
    pub source_cidr: String,
    pub action: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SecurityPolicyApplyPayload {
    pub policy_id: Uuid,
    pub node_id: Uuid,
    pub revision_number: u64,
    pub rules: Vec<FirewallRuleSpec>,
    pub confirm_timeout_secs: u64,
    pub rollback_on_timeout: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SecurityPolicyRollbackPayload {
    pub policy_id: Uuid,
    pub node_id: Uuid,
    pub target_revision: u64,
    pub rules: Vec<FirewallRuleSpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SecretRotatePayload {
    pub rotation_id: Uuid,
    pub node_id: Uuid,
    pub secret_scope: String,
    pub target_name: String,
    pub new_secret: String,
    pub recovery_point_id: Uuid,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SecurityOperationResult {
    pub id: Uuid,
    pub status: String,
    #[serde(default)]
    pub revision_number: Option<u64>,
    #[serde(default)]
    pub recovery_point_id: Option<Uuid>,
}

impl SecurityPolicyApplyPayload {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.policy_id.is_nil() || self.node_id.is_nil() {
            return Err(ValidationError::InvalidSecurityRule);
        }
        if self.confirm_timeout_secs < 5 || self.confirm_timeout_secs > 120 {
            return Err(ValidationError::InvalidSecurityRule);
        }
        if self.rules.is_empty() || self.rules.len() > 64 {
            return Err(ValidationError::InvalidSecurityRule);
        }
        for rule in &self.rules {
            if rule.port == 0
                || !matches!(rule.protocol.as_str(), "tcp" | "udp")
                || !matches!(rule.action.as_str(), "allow" | "deny")
                || rule.source_cidr.trim().is_empty()
                || rule.source_cidr.len() > 64
            {
                return Err(ValidationError::InvalidSecurityRule);
            }
        }
        Ok(())
    }
}

impl SecurityPolicyRollbackPayload {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.policy_id.is_nil() || self.node_id.is_nil() {
            return Err(ValidationError::InvalidSecurityRule);
        }
        Ok(())
    }
}

impl SecretRotatePayload {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.rotation_id.is_nil() || self.node_id.is_nil() || self.recovery_point_id.is_nil() {
            return Err(ValidationError::InvalidSecurityRule);
        }
        if !matches!(
            self.secret_scope.as_str(),
            "service_token" | "db_credential" | "webhook_secret"
        ) {
            return Err(ValidationError::InvalidSecurityRule);
        }
        if self.target_name.trim().is_empty()
            || self.target_name.len() > 64
            || self.new_secret.len() < 12
        {
            return Err(ValidationError::InvalidSecurityRule);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MigrationStagePayload {
    pub plan_id: Uuid,
    pub domain: String,
    pub source_archive_path: String,
    pub expected_sha256: String,
    pub target_document_root: String,
    pub target_database_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MigrationCutoverPayload {
    pub plan_id: Uuid,
    pub domain: String,
    pub target_document_root: String,
    pub previous_document_root: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MigrationRollbackPayload {
    pub plan_id: Uuid,
    pub domain: String,
    pub previous_document_root: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MigrationOperationResult {
    pub plan_id: Uuid,
    pub checkpoint: String,
    #[serde(default)]
    pub verified_sha256: Option<String>,
    #[serde(default)]
    pub cutover_active: bool,
    #[serde(default)]
    pub rolled_back: bool,
}

impl MigrationStagePayload {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.plan_id.is_nil() {
            return Err(ValidationError::InvalidSiteId);
        }
        if !valid_domain(&self.domain) {
            return Err(ValidationError::InvalidDomain);
        }
        if self.expected_sha256.len() != 64
            || !self.expected_sha256.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(ValidationError::InvalidBackupArchiveKey);
        }
        if self.source_archive_path.contains("..")
            || !valid_document_root_for_domain(&self.domain, &self.target_document_root)
        {
            return Err(ValidationError::InvalidDocumentRoot);
        }
        if !valid_database_identifier(&self.target_database_name) {
            return Err(ValidationError::InvalidDatabaseIdentifier);
        }
        Ok(())
    }
}

impl MigrationCutoverPayload {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.plan_id.is_nil() {
            return Err(ValidationError::InvalidSiteId);
        }
        if !valid_domain(&self.domain) {
            return Err(ValidationError::InvalidDomain);
        }
        if !valid_document_root_for_domain(&self.domain, &self.target_document_root)
            || self.previous_document_root.contains("..")
        {
            return Err(ValidationError::InvalidDocumentRoot);
        }
        Ok(())
    }
}

impl MigrationRollbackPayload {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.plan_id.is_nil() {
            return Err(ValidationError::InvalidSiteId);
        }
        if !valid_domain(&self.domain) {
            return Err(ValidationError::InvalidDomain);
        }
        if self.previous_document_root.contains("..") {
            return Err(ValidationError::InvalidDocumentRoot);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Response {
    pub version: u32,
    pub request_id: Uuid,
    #[serde(flatten)]
    pub result: ResponseResult,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ResponseResult {
    Result(Value),
    Error(ResponseError),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ResponseError {
    pub code: String,
    pub message: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ValidationError {
    UnsupportedVersion,
    InvalidDomain,
    InvalidDocumentRoot,
    InvalidUpstreamUrl,
    InvalidSiteId,
    InvalidCertificatePem,
    InvalidPrivateKeyPem,
    InvalidAcmeUrl,
    InvalidContactEmail,
    InvalidDatabaseId,
    InvalidDatabaseIdentifier,
    InvalidDatabasePassword,
    InvalidBackupId,
    InvalidBackupArchiveKey,
    InvalidBackupDestination,
    InvalidDnsZoneId,
    InvalidDnsRecord,
    InvalidDnsSerial,
    InvalidDnsTtl,
    InvalidCronJobId,
    InvalidCronSchedule,
    InvalidCronCommand,
    InvalidContainerId,
    InvalidTenantId,
    InvalidContainerName,
    InvalidContainerImage,
    InvalidContainerPorts,
    InvalidContainerResources,
    InvalidContainerEnv,
    InvalidContainerCommand,
    InvalidMailDomainId,
    InvalidMailNodeId,
    InvalidMailRevision,
    InvalidMailAddress,
    InvalidMailAlias,
    InvalidDkimSelector,
    InvalidDkimRecord,
    InvalidWordPressInstanceId,
    InvalidWordPressVersion,
    InvalidWordPressTitle,
    InvalidWordPressUser,
    InvalidSecurityRule,
    InvalidManagedRuntime,
    InvalidBuildOperation,
}

impl Request {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.version != 1 {
            return Err(ValidationError::UnsupportedVersion);
        }
        match &self.operation {
            Operation::SystemInfo(_) => Ok(()),
            Operation::BuildHost(payload) => payload.validate(),
            Operation::SiteValidate(payload) => payload.validate(),
            Operation::SiteApply(payload) => payload.validate(),
            Operation::SiteDelete(payload) => payload.validate(),
            Operation::TlsApply(payload) => payload.validate(),
            Operation::TlsDelete(payload) => payload.validate(),
            Operation::DatabaseApply(payload) => payload.validate(),
            Operation::DatabaseDelete(payload) => payload.validate(),
            Operation::DatabaseUserCreate(payload) => payload.validate(),
            Operation::BackupCreate(payload) => payload.validate(),
            Operation::BackupRestore(payload) => payload.validate(),
            Operation::DnsZoneApply(payload) => payload.validate(),
            Operation::DnsZoneApplyBound(payload) => payload.validate(),
            Operation::DnsZoneDelete(payload) => payload.validate(),
            Operation::DnsProbe(payload) => payload.validate(),
            Operation::CronApply(payload) => payload.validate(),
            Operation::CronDelete(payload) => payload.validate(),
            Operation::CronRunNow(payload) => payload.validate(),
            Operation::ComposeApply(payload) => payload.validate(),
            Operation::ContainerApply(payload) => payload.validate(),
            Operation::ContainerStart(payload)
            | Operation::ContainerStop(payload)
            | Operation::ContainerRestart(payload) => payload.validate(),
            Operation::ContainerDelete(payload) => payload.validate(),
            Operation::MailDomainApply(payload) => payload.validate(),
            Operation::MailDomainDelete(payload) => payload.validate(),
            Operation::MailDkimApply(payload) => payload.validate(),
            Operation::DeploymentPromote(payload) => payload.validate(),
            Operation::DeploymentRollback(payload) => payload.validate(),
            Operation::WordPressInstall(payload) => payload.validate(),
            Operation::WordPressUpdate(payload) => payload.validate(),
            Operation::WordPressDelete(payload) => payload.validate(),
            Operation::SecurityPolicyApply(payload) => payload.validate(),
            Operation::SecurityPolicyRollback(payload) => payload.validate(),
            Operation::SecretRotate(payload) => payload.validate(),
            Operation::MigrationStage(payload) => payload.validate(),
            Operation::MigrationCutover(payload) => payload.validate(),
            Operation::MigrationRollback(payload) => payload.validate(),
        }
    }
}

impl SiteValidatePayload {
    pub fn validate(&self) -> Result<(), ValidationError> {
        // Validate an ASCII DNS name rather than just excluding path separators.
        // Unicode/IDNA must be handled explicitly before constructing this protocol.
        if !valid_domain(&self.domain) {
            return Err(ValidationError::InvalidDomain);
        }

        // Validate document root
        if !self.document_root.starts_with("/srv/fusionpanel/sites/") {
            return Err(ValidationError::InvalidDocumentRoot);
        }

        if self.document_root.contains('\0') || self.document_root.contains("..") {
            return Err(ValidationError::InvalidDocumentRoot);
        }

        Ok(())
    }
}

impl SiteApplyPayload {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.site_id.is_nil() {
            return Err(ValidationError::InvalidSiteId);
        }
        if !valid_domain(&self.domain) || self.domain != self.domain.to_ascii_lowercase() {
            return Err(ValidationError::InvalidDomain);
        }

        match &self.spec {
            SiteSpec::Static { document_root } => {
                if !valid_document_root_for_domain(&self.domain, document_root) {
                    return Err(ValidationError::InvalidDocumentRoot);
                }
            }
            SiteSpec::ReverseProxy { upstream_url } => {
                if !valid_http_upstream_url(upstream_url) {
                    return Err(ValidationError::InvalidUpstreamUrl);
                }
            }
            SiteSpec::ManagedRuntime {
                runtime_version,
                entrypoint,
                port,
                image,
                healthcheck_path,
                env,
                ..
            } => {
                if !valid_managed_runtime(
                    runtime_version,
                    entrypoint,
                    *port,
                    image,
                    healthcheck_path.as_deref(),
                    env,
                ) {
                    return Err(ValidationError::InvalidManagedRuntime);
                }
            }
        }
        Ok(())
    }
}

impl SiteDeletePayload {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.site_id.is_nil() {
            return Err(ValidationError::InvalidSiteId);
        }
        if !valid_domain(&self.domain) || self.domain != self.domain.to_ascii_lowercase() {
            return Err(ValidationError::InvalidDomain);
        }
        Ok(())
    }
}

impl TlsApplyPayload {
    pub fn validate(&self) -> Result<(), ValidationError> {
        SiteApplyPayload {
            site_id: self.site_id,
            domain: self.domain.clone(),
            spec: self.spec.clone(),
        }
        .validate()?;

        match &self.source {
            TlsCertificateSource::CustomPem {
                certificate_pem,
                private_key_pem,
            } => {
                if !valid_certificate_pem(certificate_pem) {
                    return Err(ValidationError::InvalidCertificatePem);
                }
                if !valid_private_key_pem(private_key_pem) {
                    return Err(ValidationError::InvalidPrivateKeyPem);
                }
            }
            TlsCertificateSource::AcmeHttp01 {
                acme_directory_url,
                contact_email,
            } => {
                if !valid_http_upstream_url(acme_directory_url) {
                    return Err(ValidationError::InvalidAcmeUrl);
                }
                if let Some(email) = contact_email {
                    if !valid_contact_email(email) {
                        return Err(ValidationError::InvalidContactEmail);
                    }
                }
            }
            TlsCertificateSource::AcmeDns01 {
                acme_directory_url,
                dns_provider,
                contact_email,
                ..
            } => {
                if !valid_http_upstream_url(acme_directory_url) {
                    return Err(ValidationError::InvalidAcmeUrl);
                }
                if !matches!(
                    dns_provider.as_str(),
                    "local_dns" | "bind9" | "powerdns" | "webhook"
                ) {
                    return Err(ValidationError::InvalidAcmeUrl);
                }
                if let Some(email) = contact_email {
                    if !valid_contact_email(email) {
                        return Err(ValidationError::InvalidContactEmail);
                    }
                }
            }
        }
        Ok(())
    }
}

impl TlsDeletePayload {
    pub fn validate(&self) -> Result<(), ValidationError> {
        SiteApplyPayload {
            site_id: self.site_id,
            domain: self.domain.clone(),
            spec: self.spec.clone(),
        }
        .validate()
    }
}

impl DatabaseApplyPayload {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.database_id.is_nil() {
            return Err(ValidationError::InvalidDatabaseId);
        }
        if !valid_database_identifier(&self.name) {
            return Err(ValidationError::InvalidDatabaseIdentifier);
        }
        Ok(())
    }
}

impl DatabaseDeletePayload {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.database_id.is_nil() {
            return Err(ValidationError::InvalidDatabaseId);
        }
        if !valid_database_identifier(&self.name) {
            return Err(ValidationError::InvalidDatabaseIdentifier);
        }
        Ok(())
    }
}

impl DatabaseUserCreatePayload {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.database_id.is_nil() {
            return Err(ValidationError::InvalidDatabaseId);
        }
        if !valid_database_identifier(&self.database_name)
            || !valid_database_identifier(&self.username)
        {
            return Err(ValidationError::InvalidDatabaseIdentifier);
        }
        if self.password.is_empty()
            || self.password.len() > 256
            || self.password.chars().any(|c| c.is_control())
        {
            return Err(ValidationError::InvalidDatabasePassword);
        }
        Ok(())
    }
}

pub fn valid_database_identifier(value: &str) -> bool {
    if value.is_empty() || value.len() > 63 {
        return false;
    }
    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return false;
    }
    !matches!(
        value.to_ascii_lowercase().as_str(),
        "postgres"
            | "template0"
            | "template1"
            | "mysql"
            | "information_schema"
            | "performance_schema"
            | "sys"
            | "root"
            | "fusionpanel"
            | "rdsadmin"
    )
}

impl BackupTarget {
    pub fn validate(&self) -> Result<(), ValidationError> {
        match self {
            Self::Site {
                site_id,
                domain,
                document_root,
            } => SiteApplyPayload {
                site_id: *site_id,
                domain: domain.clone(),
                spec: SiteSpec::Static {
                    document_root: document_root.clone(),
                },
            }
            .validate(),
            Self::Database {
                database_id,
                name,
                engine,
            } => DatabaseApplyPayload {
                database_id: *database_id,
                name: name.clone(),
                engine: *engine,
            }
            .validate(),
            Self::Bundle {
                site_id,
                domain,
                document_root,
                database_id,
                database_name,
                engine,
            } => {
                SiteApplyPayload {
                    site_id: *site_id,
                    domain: domain.clone(),
                    spec: SiteSpec::Static {
                        document_root: document_root.clone(),
                    },
                }
                .validate()?;
                DatabaseApplyPayload {
                    database_id: *database_id,
                    name: database_name.clone(),
                    engine: *engine,
                }
                .validate()
            }
        }
    }
}

impl BackupDestination {
    pub fn validate(&self) -> Result<(), ValidationError> {
        match self {
            Self::Local { base_dir } => {
                if base_dir.contains('\0')
                    || base_dir.contains("..")
                    || (!base_dir.starts_with("/var/backups/fusionpanel")
                        && !base_dir.starts_with("/srv/fusionpanel/backups")
                        && !base_dir.starts_with("/tmp/fusionpanel-backups"))
                {
                    return Err(ValidationError::InvalidBackupDestination);
                }
                Ok(())
            }
            Self::S3 {
                endpoint,
                bucket,
                region,
                access_key,
                secret_key,
                prefix,
            } => {
                if !valid_http_upstream_url(endpoint)
                    || bucket.trim().is_empty()
                    || bucket.contains('/')
                    || bucket.contains("..")
                    || region.trim().is_empty()
                    || access_key.trim().is_empty()
                    || secret_key.trim().is_empty()
                {
                    return Err(ValidationError::InvalidBackupDestination);
                }
                if let Some(prefix) = prefix {
                    if prefix.contains('\0') || prefix.contains("..") {
                        return Err(ValidationError::InvalidBackupDestination);
                    }
                }
                Ok(())
            }
        }
    }
}

fn valid_archive_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 255
        && !key.starts_with('/')
        && !key.contains('\0')
        && !key.contains("..")
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_' | '.'))
}

impl BackupCreatePayload {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.backup_id.is_nil() || self.tenant_id.is_nil() {
            return Err(ValidationError::InvalidBackupId);
        }
        if !valid_archive_key(&self.archive_key) {
            return Err(ValidationError::InvalidBackupArchiveKey);
        }
        self.target.validate()?;
        self.destination.validate()
    }
}

fn valid_dns_owner_name(name: &str) -> bool {
    if name == "@" {
        return true;
    }
    if name.is_empty()
        || name.len() > 253
        || name.starts_with('.')
        || name.ends_with('.')
        || name.contains("..")
    {
        return false;
    }
    let labels: Vec<&str> = name.split('.').collect();
    for (idx, label) in labels.iter().enumerate() {
        if label.is_empty() || label.len() > 63 {
            return false;
        }
        if *label == "*" {
            if idx != 0 {
                return false;
            }
            continue;
        }
        if label.starts_with('-') || label.ends_with('-') {
            return false;
        }
        if !label
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return false;
        }
    }
    true
}

impl DnsRecordSpec {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if !valid_dns_owner_name(&self.name) {
            return Err(ValidationError::InvalidDnsRecord);
        }
        if self.ttl < 30 || self.ttl > 604_800 {
            return Err(ValidationError::InvalidDnsTtl);
        }
        match self.record_type {
            DnsRecordType::A => {
                if self.priority.is_some() || self.value.parse::<std::net::Ipv4Addr>().is_err() {
                    return Err(ValidationError::InvalidDnsRecord);
                }
            }
            DnsRecordType::Aaaa => {
                if self.priority.is_some() || self.value.parse::<std::net::Ipv6Addr>().is_err() {
                    return Err(ValidationError::InvalidDnsRecord);
                }
            }
            DnsRecordType::Cname => {
                let target = self.value.strip_suffix('.').unwrap_or(&self.value);
                if self.priority.is_some() || !valid_domain(target) {
                    return Err(ValidationError::InvalidDnsRecord);
                }
            }
            DnsRecordType::Mx => {
                let target = self.value.strip_suffix('.').unwrap_or(&self.value);
                if self.priority.is_none() || !valid_domain(target) {
                    return Err(ValidationError::InvalidDnsRecord);
                }
            }
            DnsRecordType::Txt => {
                if self.priority.is_some()
                    || self.value.is_empty()
                    || self.value.len() > 2048
                    || self
                        .value
                        .bytes()
                        .any(|b| b < 0x20 || b == 0x7f || b == b'\r' || b == b'\n')
                {
                    return Err(ValidationError::InvalidDnsRecord);
                }
            }
        }
        Ok(())
    }
}

impl DnsZoneApplyPayload {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.zone_id.is_nil() {
            return Err(ValidationError::InvalidDnsZoneId);
        }
        if !valid_domain(&self.domain) || self.domain != self.domain.to_ascii_lowercase() {
            return Err(ValidationError::InvalidDomain);
        }
        if self.serial == 0 {
            return Err(ValidationError::InvalidDnsSerial);
        }
        if self.default_ttl < 30 || self.default_ttl > 604_800 {
            return Err(ValidationError::InvalidDnsTtl);
        }
        for record in &self.records {
            record.validate()?;
        }
        Ok(())
    }
}

/// Validate the complete managed record set before reserving a bound write.
pub fn validate_bound_dns_records(records: &[DnsRecordSpec]) -> Result<(), ValidationError> {
    if records.len() > 200 {
        return Err(ValidationError::InvalidDnsRecord);
    }
    let mut owners: BTreeMap<String, Vec<&DnsRecordSpec>> = BTreeMap::new();
    for record in records {
        record.validate()?;
        if record.name != record.name.to_ascii_lowercase()
            || (record.record_type == DnsRecordType::Txt && !record.value.is_ascii())
            || (record.record_type == DnsRecordType::Cname
                && matches!(record.name.as_str(), "@" | "ns1"))
        {
            return Err(ValidationError::InvalidDnsRecord);
        }
        let existing = owners.entry(record.name.clone()).or_default();
        if existing.iter().any(|other| {
            other.record_type == DnsRecordType::Cname
                || record.record_type == DnsRecordType::Cname
                || (other.record_type == record.record_type
                    && other.value == record.value
                    && other.priority == record.priority)
        }) {
            return Err(ValidationError::InvalidDnsRecord);
        }
        existing.push(record);
    }
    Ok(())
}

impl DnsZoneApplyBoundPayload {
    pub fn validate(&self) -> Result<(), ValidationError> {
        self.previous.validate()?;
        self.desired.validate()?;
        validate_bound_dns_records(&self.previous.records)?;
        validate_bound_dns_records(&self.desired.records)?;
        if self.tenant_id.is_nil()
            || self.node_id.is_nil()
            || self.previous.zone_id != self.desired.zone_id
            || self.previous.domain != self.desired.domain
            || self.previous.default_ttl != self.desired.default_ttl
            || self.previous.serial.checked_add(1) != Some(self.desired.serial)
            || self.previous.records.len() > 200
            || self.desired.records.len() > 200
        {
            return Err(ValidationError::InvalidDnsZoneId);
        }
        Ok(())
    }
}

impl DnsZoneDeletePayload {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.zone_id.is_nil() {
            return Err(ValidationError::InvalidDnsZoneId);
        }
        if !valid_domain(&self.domain) || self.domain != self.domain.to_ascii_lowercase() {
            return Err(ValidationError::InvalidDomain);
        }
        Ok(())
    }
}

impl DnsProbePayload {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.zone_id.is_nil() {
            return Err(ValidationError::InvalidDnsZoneId);
        }
        if !valid_domain(&self.domain) || self.domain != self.domain.to_ascii_lowercase() {
            return Err(ValidationError::InvalidDomain);
        }
        if !valid_dns_owner_name(&self.record_name) {
            return Err(ValidationError::InvalidDnsRecord);
        }
        if let Some(substr) = &self.expected_substring {
            if substr.is_empty()
                || substr.len() > 512
                || substr.bytes().any(|b| b < 0x20 || b == 0x7f)
            {
                return Err(ValidationError::InvalidDnsRecord);
            }
        }
        Ok(())
    }
}

fn valid_cron_schedule(schedule: &str) -> bool {
    let fields: Vec<&str> = schedule.split_whitespace().collect();
    if fields.len() != 5 {
        return false;
    }
    fields.iter().all(|field| {
        !field.is_empty()
            && field.len() <= 32
            && field
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'*' | b'/' | b'-' | b','))
    })
}

fn valid_cron_command(command: &str) -> bool {
    let trimmed = command.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 512
        && !trimmed
            .bytes()
            .any(|b| b < 0x20 || b == 0x7f || b == b'\r' || b == b'\n')
}

impl CronJobSpec {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.cron_id.is_nil() {
            return Err(ValidationError::InvalidCronJobId);
        }
        if self.name.trim().is_empty()
            || self.name.len() > 64
            || !self
                .name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b' '))
        {
            return Err(ValidationError::InvalidCronCommand);
        }
        if !valid_cron_schedule(&self.schedule) {
            return Err(ValidationError::InvalidCronSchedule);
        }
        if !valid_cron_command(&self.command) {
            return Err(ValidationError::InvalidCronCommand);
        }
        Ok(())
    }
}

impl CronApplyPayload {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.tenant_id.is_nil() || self.cron_id.is_nil() {
            return Err(ValidationError::InvalidCronJobId);
        }
        for job in &self.jobs {
            job.validate()?;
        }
        Ok(())
    }
}

impl CronDeletePayload {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.tenant_id.is_nil() || self.cron_id.is_nil() {
            return Err(ValidationError::InvalidCronJobId);
        }
        for job in &self.jobs {
            job.validate()?;
        }
        Ok(())
    }
}

impl CronRunNowPayload {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.tenant_id.is_nil() || self.cron_id.is_nil() {
            return Err(ValidationError::InvalidCronJobId);
        }
        if !valid_cron_command(&self.command) {
            return Err(ValidationError::InvalidCronCommand);
        }
        Ok(())
    }
}

pub fn valid_mail_domain(domain: &str) -> bool {
    if domain.is_empty()
        || domain.len() > 253
        || domain.ends_with('.')
        || !domain.is_ascii()
        || domain != domain.to_ascii_lowercase()
        || domain.parse::<std::net::IpAddr>().is_ok()
    {
        return false;
    }
    let labels: Vec<&str> = domain.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    labels.iter().all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    })
}

pub fn valid_mail_local_part(local_part: &str) -> bool {
    if local_part.is_empty()
        || local_part.len() > 64
        || !local_part.is_ascii()
        || local_part.starts_with('.')
        || local_part.ends_with('.')
        || local_part.contains("..")
    {
        return false;
    }
    local_part.bytes().all(|b| {
        b.is_ascii_alphanumeric()
            || matches!(
                b,
                b'.' | b'-'
                    | b'_'
                    | b'+'
                    | b'='
                    | b'!'
                    | b'#'
                    | b'$'
                    | b'%'
                    | b'&'
                    | b'\''
                    | b'*'
                    | b'?'
                    | b'^'
                    | b'`'
                    | b'{'
                    | b'|'
                    | b'}'
                    | b'~'
            )
    })
}

pub fn valid_mail_address(address: &str) -> bool {
    let Some((local_part, domain)) = address.split_once('@') else {
        return false;
    };
    if domain.contains('@') {
        return false;
    }
    if address != address.to_ascii_lowercase() {
        return false;
    }
    valid_mail_local_part(local_part) && valid_mail_domain(domain)
}

pub fn valid_dkim_selector(selector: &str) -> bool {
    !selector.is_empty()
        && selector.len() <= 63
        && selector == selector.to_ascii_lowercase()
        && !selector.starts_with('-')
        && !selector.ends_with('-')
        && selector
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

pub fn valid_dkim_txt_record(txt: &str) -> bool {
    !txt.is_empty()
        && txt.len() <= 2048
        && !txt
            .bytes()
            .any(|b| b < 0x20 || b == 0x7f || b == b'\r' || b == b'\n')
        && txt.contains("v=DKIM1")
}

impl MailMailboxSpec {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.mailbox_id.is_nil()
            || !valid_mail_address(&self.address)
            || !valid_mail_local_part(&self.local_part)
        {
            return Err(ValidationError::InvalidMailAddress);
        }
        if let Some((local, _)) = self.address.split_once('@') {
            if local != self.local_part {
                return Err(ValidationError::InvalidMailAddress);
            }
        }
        if let Some(hash) = &self.password_hash {
            if hash.is_empty() || hash.bytes().any(|b| b == 0 || b == b'\r' || b == b'\n') {
                return Err(ValidationError::InvalidMailAddress);
            }
        }
        Ok(())
    }
}

impl MailAliasSpec {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.alias_id.is_nil() || !valid_mail_address(&self.source) {
            return Err(ValidationError::InvalidMailAlias);
        }
        if self.destinations.is_empty()
            || self
                .destinations
                .iter()
                .any(|dest| !valid_mail_address(dest) || dest == &self.source)
        {
            return Err(ValidationError::InvalidMailAlias);
        }
        Ok(())
    }
}

impl MailDkimSpec {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if !valid_dkim_selector(&self.selector) {
            return Err(ValidationError::InvalidDkimSelector);
        }
        if let Some(txt) = &self.txt_record {
            if !valid_dkim_txt_record(txt) {
                return Err(ValidationError::InvalidDkimRecord);
            }
        }
        Ok(())
    }
}

impl MailDomainApplyPayload {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.domain_id.is_nil() || self.tenant_id.is_nil() {
            return Err(ValidationError::InvalidMailDomainId);
        }
        if self.node_id.is_nil() {
            return Err(ValidationError::InvalidMailNodeId);
        }
        if self.revision == 0 {
            return Err(ValidationError::InvalidMailRevision);
        }
        if !valid_mail_domain(&self.domain) {
            return Err(ValidationError::InvalidDomain);
        }
        for mailbox in &self.mailboxes {
            mailbox.validate()?;
            if mailbox.address.split_once('@').map(|(_, d)| d) != Some(self.domain.as_str()) {
                return Err(ValidationError::InvalidMailAddress);
            }
        }
        for alias in &self.aliases {
            alias.validate()?;
            if alias.source.split_once('@').map(|(_, d)| d) != Some(self.domain.as_str()) {
                return Err(ValidationError::InvalidMailAlias);
            }
        }
        if let Some(dkim) = &self.dkim {
            dkim.validate()?;
        }
        Ok(())
    }
}

impl MailDomainDeletePayload {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.domain_id.is_nil() || self.tenant_id.is_nil() {
            return Err(ValidationError::InvalidMailDomainId);
        }
        if self.node_id.is_nil() {
            return Err(ValidationError::InvalidMailNodeId);
        }
        if self.revision == 0 {
            return Err(ValidationError::InvalidMailRevision);
        }
        if !valid_mail_domain(&self.domain) {
            return Err(ValidationError::InvalidDomain);
        }
        Ok(())
    }
}

impl MailDkimApplyPayload {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.domain_id.is_nil() || self.tenant_id.is_nil() {
            return Err(ValidationError::InvalidMailDomainId);
        }
        if self.node_id.is_nil() {
            return Err(ValidationError::InvalidMailNodeId);
        }
        if self.revision == 0 {
            return Err(ValidationError::InvalidMailRevision);
        }
        if !valid_mail_domain(&self.domain) {
            return Err(ValidationError::InvalidDomain);
        }
        if !valid_dkim_selector(&self.selector) {
            return Err(ValidationError::InvalidDkimSelector);
        }
        Ok(())
    }
}

impl BackupRestorePayload {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.backup_id.is_nil() || self.tenant_id.is_nil() {
            return Err(ValidationError::InvalidBackupId);
        }
        if !valid_archive_key(&self.archive_key) {
            return Err(ValidationError::InvalidBackupArchiveKey);
        }
        if let Some(sha) = &self.expected_sha256 {
            if sha.len() != 64 || !sha.chars().all(|c| c.is_ascii_hexdigit()) {
                return Err(ValidationError::InvalidBackupArchiveKey);
            }
        }
        self.target.validate()?;
        self.destination.validate()
    }
}

fn valid_certificate_pem(pem: &str) -> bool {
    let trimmed = pem.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 64 * 1024
        && trimmed.contains("-----BEGIN CERTIFICATE-----")
        && trimmed.contains("-----END CERTIFICATE-----")
}

fn valid_private_key_pem(pem: &str) -> bool {
    let trimmed = pem.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 32 * 1024
        && trimmed.contains("-----BEGIN ")
        && trimmed.contains("PRIVATE KEY-----")
        && trimmed.contains("-----END ")
}

fn valid_contact_email(email: &str) -> bool {
    let trimmed = email.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 254
        && !trimmed.chars().any(|c| c.is_whitespace() || c.is_control())
        && matches!(trimmed.split_once('@'), Some((local, domain)) if !local.is_empty() && domain.contains('.'))
}

fn valid_document_root_for_domain(domain: &str, document_root: &str) -> bool {
    if document_root.len() > 4096
        || document_root.contains('\\')
        || document_root.chars().any(char::is_control)
        || !document_root.starts_with("/srv/fusionpanel/sites/")
        || !document_root
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'.' | b'_' | b'-'))
    {
        return false;
    }

    let mut parts = document_root.split('/');
    if parts.next() != Some("")
        || parts.next() != Some("srv")
        || parts.next() != Some("fusionpanel")
        || parts.next() != Some("sites")
        || parts.next() != Some(domain)
    {
        return false;
    }
    parts.all(|part| !part.is_empty() && part != "." && part != "..")
}

fn valid_http_upstream_url(raw_url: &str) -> bool {
    if raw_url.is_empty()
        || raw_url.len() > 2048
        || raw_url.chars().any(|character| {
            character.is_whitespace()
                || character.is_control()
                || matches!(
                    character,
                    '\\' | '"' | '\'' | ';' | '{' | '}' | '$' | '`' | '?' | '#'
                )
        })
    {
        return false;
    }

    let Some((scheme, remainder)) = raw_url.split_once("://") else {
        return false;
    };
    if !matches!(scheme, "http" | "https") || remainder.is_empty() {
        return false;
    }

    let authority = remainder.split('/').next().unwrap_or_default();
    if authority.is_empty() || authority.contains('@') {
        return false;
    }

    let (host, port) = if let Some(bracketed) = authority.strip_prefix('[') {
        let Some((host, suffix)) = bracketed.split_once(']') else {
            return false;
        };
        if host.parse::<std::net::Ipv6Addr>().is_err() {
            return false;
        }
        let port = if suffix.is_empty() {
            None
        } else if let Some(port) = suffix.strip_prefix(':') {
            Some(port)
        } else {
            return false;
        };
        (Some(host), port)
    } else {
        if authority.contains('[') || authority.contains(']') {
            return false;
        }
        match authority.rsplit_once(':') {
            Some((host, port)) if !host.contains(':') => (Some(host), Some(port)),
            Some(_) => return false,
            None => (Some(authority), None),
        }
    };

    let Some(host) = host else {
        return false;
    };
    if host.is_empty() || (host.parse::<std::net::IpAddr>().is_err() && !valid_domain(host)) {
        return false;
    }
    if let Some(port) = port {
        if port.is_empty()
            || !port.bytes().all(|byte| byte.is_ascii_digit())
            || !port.parse::<u16>().is_ok_and(|value| value != 0)
        {
            return false;
        }
    }

    let path_start = authority.len();
    let path = &remainder[path_start..];
    if path.is_empty() {
        return true;
    }
    if !path.starts_with('/')
        || Path::new(path)
            .components()
            .any(|component| matches!(component, std::path::Component::ParentDir))
    {
        return false;
    }

    let bytes = path.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte == b'%' {
            if index + 2 >= bytes.len()
                || !bytes[index + 1].is_ascii_hexdigit()
                || !bytes[index + 2].is_ascii_hexdigit()
            {
                return false;
            }
            index += 3;
            continue;
        }
        if !(byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'/' | b'-'
                    | b'.'
                    | b'_'
                    | b'~'
                    | b'!'
                    | b'&'
                    | b'('
                    | b')'
                    | b'*'
                    | b'+'
                    | b','
                    | b'='
                    | b':'
                    | b'@'
            ))
        {
            return false;
        }
        index += 1;
    }
    true
}

fn valid_domain(domain: &str) -> bool {
    if domain.is_empty()
        || domain.len() > 253
        || !domain.is_ascii()
        || domain.parse::<std::net::IpAddr>().is_ok()
    {
        return false;
    }

    domain.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    })
}

pub const MAX_CONTAINER_PORTS: usize = 32;
pub const MAX_CONTAINER_ENV_VARS: usize = 64;
pub const MAX_CONTAINER_COMMAND_ARGS: usize = 64;

pub fn valid_container_name(name: &str) -> bool {
    if name.is_empty() || name.len() > 63 || !name.is_ascii() {
        return false;
    }
    let bytes = name.as_bytes();
    if !(bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit()) {
        return false;
    }
    if !(bytes[bytes.len() - 1].is_ascii_lowercase() || bytes[bytes.len() - 1].is_ascii_digit()) {
        return false;
    }
    bytes
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
}

pub fn valid_pinned_image_ref(image: &str) -> bool {
    if image.is_empty()
        || image.len() > 512
        || !image.is_ascii()
        || image
            .bytes()
            .any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
        || image.contains("..")
        || image.contains("//")
    {
        return false;
    }

    let Some((repo_and_tag, digest)) = image.split_once("@sha256:") else {
        return false;
    };
    if digest.len() != 64
        || !digest
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return false;
    }
    if repo_and_tag.is_empty() || repo_and_tag.contains('@') {
        return false;
    }

    let mut segments = repo_and_tag.split('/');
    let Some(first) = segments.next() else {
        return false;
    };
    if first.is_empty() {
        return false;
    }

    // Validate all path segments; only the first segment may carry a registry :port,
    // and only the last segment may carry a :tag.
    let all_segments: Vec<&str> = std::iter::once(first).chain(segments).collect();
    for (idx, seg) in all_segments.iter().enumerate() {
        if seg.is_empty() {
            return false;
        }
        let is_first = idx == 0;
        let is_last = idx + 1 == all_segments.len();
        if let Some((left, right)) = seg.split_once(':') {
            if left.is_empty() || right.is_empty() || right.contains(':') {
                return false;
            }
            if !valid_image_name_segment(left) {
                return false;
            }
            if is_last && !is_first {
                if !valid_image_tag(right) {
                    return false;
                }
            } else if is_first && !is_last {
                // Registry port (digits) or tag if single-segment
                if !right.bytes().all(|b| b.is_ascii_digit()) {
                    return false;
                }
            } else if is_first && is_last {
                if !valid_image_tag(right) {
                    return false;
                }
            } else {
                return false;
            }
        } else if !valid_image_name_segment(seg) {
            return false;
        }
    }

    true
}

fn valid_image_name_segment(seg: &str) -> bool {
    !seg.is_empty()
        && !seg.starts_with('.')
        && !seg.starts_with('-')
        && !seg.ends_with('.')
        && !seg.ends_with('-')
        && seg.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-')
        })
}

fn valid_image_tag(tag: &str) -> bool {
    !tag.is_empty()
        && tag.len() <= 128
        && !tag.starts_with('.')
        && !tag.starts_with('-')
        && tag
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

pub fn normalize_container_ports(
    ports: &[ContainerPortMapping],
) -> Result<Vec<ContainerPortMapping>, ValidationError> {
    if ports.len() > MAX_CONTAINER_PORTS {
        return Err(ValidationError::InvalidContainerPorts);
    }
    let mut seen_host_bindings = BTreeSet::new();
    let mut normalized = Vec::with_capacity(ports.len());
    for port in ports {
        if port.host_port == 0 || port.container_port == 0 {
            return Err(ValidationError::InvalidContainerPorts);
        }
        if !seen_host_bindings.insert((port.host_port, port.protocol)) {
            return Err(ValidationError::InvalidContainerPorts);
        }
        normalized.push(*port);
    }
    normalized.sort();
    Ok(normalized)
}

fn valid_env_map(env: &BTreeMap<String, String>) -> bool {
    if env.len() > MAX_CONTAINER_ENV_VARS {
        return false;
    }
    for (k, v) in env {
        if k.is_empty()
            || k.len() > 128
            || !k.is_ascii()
            || k.bytes()
                .any(|b| b == b'\0' || b == b'\n' || b == b'\r' || b == b'=')
            || v.len() > 4096
            || v.contains('\0')
        {
            return false;
        }
        let mut chars = k.bytes();
        let Some(first) = chars.next() else {
            return false;
        };
        if !(first.is_ascii_alphabetic() || first == b'_')
            || !chars.all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            return false;
        }
    }
    true
}

fn valid_managed_runtime(
    runtime_version: &str,
    entrypoint: &str,
    port: u16,
    image: &str,
    healthcheck_path: Option<&str>,
    env: &BTreeMap<String, String>,
) -> bool {
    if runtime_version.is_empty()
        || runtime_version.len() > 32
        || !runtime_version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
    {
        return false;
    }
    if entrypoint.is_empty()
        || entrypoint.len() > 256
        || entrypoint.contains("..")
        || entrypoint.bytes().any(|b| {
            b == b'\0' || b == b'\n' || b == b'\r' || matches!(b, b';' | b'&' | b'|' | b'`' | b'$')
        })
    {
        return false;
    }
    if port < 1024 {
        return false;
    }
    if !valid_pinned_image_ref(image) {
        return false;
    }
    if let Some(path) = healthcheck_path {
        if !path.starts_with('/')
            || path.len() > 256
            || path.contains("..")
            || path
                .bytes()
                .any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
        {
            return false;
        }
    }
    valid_env_map(env)
}

impl ContainerApplyPayload {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.container_id.is_nil() {
            return Err(ValidationError::InvalidContainerId);
        }
        if self.tenant_id.is_nil() {
            return Err(ValidationError::InvalidTenantId);
        }
        if !valid_container_name(&self.name) {
            return Err(ValidationError::InvalidContainerName);
        }
        if !valid_pinned_image_ref(&self.image) {
            return Err(ValidationError::InvalidContainerImage);
        }
        normalize_container_ports(&self.ports)?;
        self.resources.validate()?;
        if !valid_env_map(&self.env) {
            return Err(ValidationError::InvalidContainerEnv);
        }
        if self.command.len() > MAX_CONTAINER_COMMAND_ARGS {
            return Err(ValidationError::InvalidContainerCommand);
        }
        for arg in &self.command {
            if arg.is_empty() || arg.len() > 1024 || arg.contains('\0') {
                return Err(ValidationError::InvalidContainerCommand);
            }
        }
        Ok(())
    }
}

impl ContainerLifecyclePayload {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.container_id.is_nil() {
            return Err(ValidationError::InvalidContainerId);
        }
        if self.tenant_id.is_nil() {
            return Err(ValidationError::InvalidTenantId);
        }
        if !valid_container_name(&self.name) {
            return Err(ValidationError::InvalidContainerName);
        }
        Ok(())
    }
}

impl ContainerDeletePayload {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.container_id.is_nil() {
            return Err(ValidationError::InvalidContainerId);
        }
        if self.tenant_id.is_nil() {
            return Err(ValidationError::InvalidTenantId);
        }
        if !valid_container_name(&self.name) {
            return Err(ValidationError::InvalidContainerName);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_system_info_roundtrip() {
        let req_json = json!({
            "version": 1,
            "request_id": "00000000-0000-0000-0000-000000000000",
            "operation": "system.info",
            "payload": {}
        });

        let req: Request = serde_json::from_value(req_json.clone()).unwrap();
        assert_eq!(req.version, 1);
        assert!(matches!(req.operation, Operation::SystemInfo(_)));

        assert_eq!(serde_json::to_value(&req).unwrap(), req_json);
    }

    #[test]
    fn test_site_validate_roundtrip() {
        let req_json = json!({
            "version": 1,
            "request_id": "00000000-0000-0000-0000-000000000000",
            "operation": "site.validate",
            "payload": {
                "domain": "example.com",
                "document_root": "/srv/fusionpanel/sites/example.com"
            }
        });

        let req: Request = serde_json::from_value(req_json.clone()).unwrap();
        assert_eq!(req.version, 1);
        if let Operation::SiteValidate(p) = &req.operation {
            assert_eq!(p.domain, "example.com");
            assert_eq!(p.document_root, "/srv/fusionpanel/sites/example.com");
        } else {
            panic!("Wrong operation");
        }

        assert_eq!(serde_json::to_value(&req).unwrap(), req_json);
    }

    #[test]
    fn test_site_apply_static_and_delete_roundtrip() {
        let site_id = "00000000-0000-4000-8000-000000000001";
        let apply_json = json!({
            "version": 1,
            "request_id": "00000000-0000-4000-8000-000000000002",
            "operation": "site.apply",
            "payload": {
                "site_id": site_id,
                "domain": "example.test",
                "spec": {
                    "kind": "static",
                    "document_root": "/srv/fusionpanel/sites/example.test"
                }
            }
        });
        let apply: Request = serde_json::from_value(apply_json.clone()).unwrap();
        assert_eq!(apply.validate(), Ok(()));
        assert!(matches!(apply.operation, Operation::SiteApply(_)));
        assert_eq!(serde_json::to_value(&apply).unwrap(), apply_json);

        let delete_json = json!({
            "version": 1,
            "request_id": "00000000-0000-4000-8000-000000000003",
            "operation": "site.delete",
            "payload": { "site_id": site_id, "domain": "example.test" }
        });
        let delete: Request = serde_json::from_value(delete_json.clone()).unwrap();
        assert_eq!(delete.validate(), Ok(()));
        assert!(matches!(delete.operation, Operation::SiteDelete(_)));
        assert_eq!(serde_json::to_value(&delete).unwrap(), delete_json);
    }

    #[test]
    fn test_site_apply_reverse_proxy_roundtrip() {
        let value = json!({
            "version": 1,
            "request_id": "00000000-0000-4000-8000-000000000002",
            "operation": "site.apply",
            "payload": {
                "site_id": "00000000-0000-4000-8000-000000000001",
                "domain": "proxy.example.test",
                "spec": {
                    "kind": "reverse_proxy",
                    "upstream_url": "https://127.0.0.1:8443/api"
                }
            }
        });
        let request: Request = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(request.validate(), Ok(()));
        assert_eq!(serde_json::to_value(request).unwrap(), value);
    }

    #[test]
    fn test_site_operations_reject_unknown_or_malformed_envelopes() {
        for value in [
            json!({
                "version": 1,
                "request_id": Uuid::nil(),
                "operation": "site.apply",
                "payload": {
                    "site_id": "00000000-0000-4000-8000-000000000001",
                    "domain": "example.test",
                    "spec": { "kind": "php", "version": "8.2" }
                }
            }),
            json!({
                "version": 1,
                "request_id": Uuid::nil(),
                "operation": "site.delete",
                "payload": {
                    "site_id": "00000000-0000-4000-8000-000000000001",
                    "domain": "example.test",
                    "force": true
                }
            }),
            json!({
                "version": 1,
                "request_id": Uuid::nil(),
                "operation": "site.apply",
                "payload": {
                    "site_id": "00000000-0000-4000-8000-000000000001",
                    "domain": "example.test",
                    "spec": {
                        "kind": "static",
                        "document_root": "/srv/fusionpanel/sites/example.test",
                        "extra": "rejected"
                    }
                }
            }),
        ] {
            assert!(serde_json::from_value::<Request>(value).is_err());
        }

        let unsupported: Request = serde_json::from_value(json!({
            "version": 2,
            "request_id": Uuid::nil(),
            "operation": "site.delete",
            "payload": {
                "site_id": "00000000-0000-4000-8000-000000000001",
                "domain": "example.test"
            }
        }))
        .unwrap();
        assert_eq!(
            unsupported.validate(),
            Err(ValidationError::UnsupportedVersion)
        );
    }

    #[test]
    fn test_site_apply_rejects_invalid_id_domain_and_document_root() {
        let mut payload = SiteApplyPayload {
            site_id: Uuid::nil(),
            domain: "example.test".to_string(),
            spec: SiteSpec::Static {
                document_root: "/srv/fusionpanel/sites/example.test".to_string(),
            },
        };
        assert_eq!(payload.validate(), Err(ValidationError::InvalidSiteId));

        payload.site_id = Uuid::new_v4();
        payload.domain = "bad.example/../../other".to_string();
        assert_eq!(payload.validate(), Err(ValidationError::InvalidDomain));

        payload.domain = "example.test".to_string();
        for document_root in [
            "/srv/fusionpanel/sites/other.test",
            "/srv/fusionpanel/sites/example.test/../other",
            "/srv/fusionpanel/sites/example.test/./private",
            "/srv/fusionpanel/sites/example.test/",
            "/tmp/example.test",
        ] {
            payload.spec = SiteSpec::Static {
                document_root: document_root.to_string(),
            };
            assert_eq!(
                payload.validate(),
                Err(ValidationError::InvalidDocumentRoot),
                "accepted {document_root:?}"
            );
        }
    }

    #[test]
    fn test_site_apply_accepts_only_absolute_safe_http_upstreams() {
        for upstream_url in [
            "http://127.0.0.1:8080",
            "https://[::1]:8443/health",
            "http://service.internal:9000/api/v1",
            "http://unresolvable.invalid",
        ] {
            let payload = SiteApplyPayload {
                site_id: Uuid::new_v4(),
                domain: "proxy.example.test".to_string(),
                spec: SiteSpec::ReverseProxy {
                    upstream_url: upstream_url.to_string(),
                },
            };
            assert_eq!(payload.validate(), Ok(()), "rejected {upstream_url:?}");
        }

        for upstream_url in [
            "ftp://service.internal",
            "http://",
            "http:///missing-host",
            "http://user@service.internal",
            "http://service.internal:0",
            "http://service.internal:65536",
            "http://service.internal?secret=1",
            "http://service.internal#fragment",
            "http://service.internal;include=/tmp/x",
            "http://service.internal/\ninclude /tmp/x",
            "http://[not-ipv6]:8080",
            "http://2001:db8::1:8080",
        ] {
            let payload = SiteApplyPayload {
                site_id: Uuid::new_v4(),
                domain: "proxy.example.test".to_string(),
                spec: SiteSpec::ReverseProxy {
                    upstream_url: upstream_url.to_string(),
                },
            };
            assert_eq!(
                payload.validate(),
                Err(ValidationError::InvalidUpstreamUrl),
                "accepted {upstream_url:?}"
            );
        }
    }

    #[test]
    fn test_delete_rejects_nil_id_and_invalid_domain() {
        let mut payload = SiteDeletePayload {
            site_id: Uuid::nil(),
            domain: "example.test".to_string(),
        };
        assert_eq!(payload.validate(), Err(ValidationError::InvalidSiteId));
        payload.site_id = Uuid::new_v4();
        payload.domain = "127.0.0.1".to_string();
        assert_eq!(payload.validate(), Err(ValidationError::InvalidDomain));
    }

    #[test]
    fn test_unknown_fields_rejected_in_request() {
        let req_json = json!({
            "version": 1,
            "request_id": "00000000-0000-0000-0000-000000000000",
            "operation": "system.info",
            "payload": {},
            "extra_field": "bad"
        });

        assert!(serde_json::from_value::<Request>(req_json).is_err());
    }

    #[test]
    fn test_unknown_payload_fields_are_rejected() {
        for value in [
            json!({"version": 1, "request_id": Uuid::nil(), "operation": "system.info", "payload": {"extra": true}}),
            json!({"version": 1, "request_id": Uuid::nil(), "operation": "site.validate", "payload": {"domain": "example.com", "document_root": "/srv/fusionpanel/sites/example.com", "extra": true}}),
        ] {
            assert!(serde_json::from_value::<Request>(value).is_err());
        }
    }

    #[test]
    fn test_unknown_response_and_error_fields_are_rejected() {
        for value in [
            json!({"version": 1, "request_id": Uuid::nil(), "result": {}, "extra": true}),
            json!({"version": 1, "request_id": Uuid::nil(), "error": {"code": "invalid", "message": "bad", "extra": true}}),
            json!({"version": 1, "request_id": Uuid::nil()}),
        ] {
            assert!(serde_json::from_value::<Response>(value).is_err());
        }
    }

    #[test]
    fn test_unknown_operation_rejected() {
        let req_json = json!({
            "version": 1,
            "request_id": "00000000-0000-0000-0000-000000000000",
            "operation": "system.exec",
            "payload": {}
        });

        assert!(serde_json::from_value::<Request>(req_json).is_err());
    }

    #[test]
    fn test_validation_unsupported_version() {
        let req = Request {
            version: 2,
            request_id: Uuid::nil(),
            operation: Operation::SystemInfo(SystemInfoPayload {}),
        };
        assert_eq!(req.validate(), Err(ValidationError::UnsupportedVersion));
    }

    #[test]
    fn test_validation_invalid_domain() {
        let p = SiteValidatePayload {
            domain: "example.com/bad".to_string(),
            document_root: "/srv/fusionpanel/sites/example.com".to_string(),
        };
        assert_eq!(p.validate(), Err(ValidationError::InvalidDomain));

        let p = SiteValidatePayload {
            domain: "../example.com".to_string(),
            document_root: "/srv/fusionpanel/sites/example.com".to_string(),
        };
        assert_eq!(p.validate(), Err(ValidationError::InvalidDomain));
    }

    #[test]
    fn test_dns_validation_rejects_malformed_names() {
        let overlong_label = format!("{}.example", "a".repeat(64));
        let overlong_name = format!(
            "{}.{}.{}.{}",
            "a".repeat(63),
            "b".repeat(63),
            "c".repeat(63),
            "d".repeat(63)
        );
        for domain in [
            "",
            "invalid domain.example",
            "-bad.example",
            "bad-.example",
            "bad_.example",
            "éxample.com",
            "127.0.0.1",
            "::1",
            "example.com\nother",
            "example.com\r",
            "example.com\t",
            ".example.com",
            "example.com.",
            "example..com",
            "example/com",
            "example\\com",
            "example\0com",
            "example;include.conf",
            overlong_label.as_str(),
            overlong_name.as_str(),
        ] {
            let payload = SiteValidatePayload {
                domain: domain.to_string(),
                document_root: "/srv/fusionpanel/sites/example.com".to_string(),
            };
            assert_eq!(
                payload.validate(),
                Err(ValidationError::InvalidDomain),
                "accepted {domain:?}"
            );
        }
    }

    #[test]
    fn test_dns_validation_preserves_valid_names_and_label_boundaries() {
        let max_label = format!("{}.example", "a".repeat(63));
        let max_name = format!(
            "{}.{}.{}.{}",
            "a".repeat(63),
            "b".repeat(63),
            "c".repeat(63),
            "d".repeat(61)
        );
        assert_eq!(max_name.len(), 253);
        for domain in [
            "example.com",
            "Sub.Example.COM",
            "my-site.example",
            "123.example",
            max_label.as_str(),
            max_name.as_str(),
        ] {
            let payload = SiteValidatePayload {
                domain: domain.to_string(),
                document_root: "/srv/fusionpanel/sites/example.com".to_string(),
            };
            assert_eq!(payload.validate(), Ok(()), "rejected {domain:?}");
        }
    }

    #[test]
    fn test_validation_invalid_document_root() {
        let p = SiteValidatePayload {
            domain: "example.com".to_string(),
            document_root: "/tmp/hacked".to_string(),
        };
        assert_eq!(p.validate(), Err(ValidationError::InvalidDocumentRoot));

        let p = SiteValidatePayload {
            domain: "example.com".to_string(),
            document_root: "/srv/fusionpanel/sites/example.com/../../hacked".to_string(),
        };
        assert_eq!(p.validate(), Err(ValidationError::InvalidDocumentRoot));

        let p = SiteValidatePayload {
            domain: "example.com".to_string(),
            document_root: "/srv/fusionpanel/sites/example.com\0".to_string(),
        };
        assert_eq!(p.validate(), Err(ValidationError::InvalidDocumentRoot));
    }

    #[test]
    fn test_response_result_roundtrip() {
        let res_json = json!({
            "version": 1,
            "request_id": "00000000-0000-0000-0000-000000000000",
            "result": { "status": "ok" }
        });

        let res: Response = serde_json::from_value(res_json.clone()).unwrap();
        assert_eq!(res.version, 1);
        if let ResponseResult::Result(v) = &res.result {
            assert_eq!(v, &json!({"status": "ok"}));
        } else {
            panic!("Wrong result");
        }

        assert_eq!(serde_json::to_value(&res).unwrap(), res_json);
    }

    #[test]
    fn test_response_error_roundtrip() {
        let res_json = json!({
            "version": 1,
            "request_id": "00000000-0000-0000-0000-000000000000",
            "error": {
                "code": "invalid",
                "message": "bad input"
            }
        });

        let res: Response = serde_json::from_value(res_json.clone()).unwrap();
        assert_eq!(res.version, 1);
        if let ResponseResult::Error(e) = &res.result {
            assert_eq!(e.code, "invalid");
            assert_eq!(e.message, "bad input");
        } else {
            panic!("Wrong result");
        }

        assert_eq!(serde_json::to_value(&res).unwrap(), res_json);
    }

    #[test]
    fn test_response_mutually_exclusive() {
        let res_json = json!({
            "version": 1,
            "request_id": "00000000-0000-0000-0000-000000000000",
            "result": { "status": "ok" },
            "error": {
                "code": "invalid",
                "message": "bad input"
            }
        });

        assert!(serde_json::from_value::<Response>(res_json).is_err());
    }

    #[test]
    fn test_tls_apply_and_delete_validation() {
        let valid_custom = Request {
            version: 1,
            request_id: Uuid::new_v4(),
            operation: Operation::TlsApply(TlsApplyPayload {
                site_id: Uuid::new_v4(),
                domain: "example.com".to_string(),
                spec: SiteSpec::Static {
                    document_root: "/srv/fusionpanel/sites/example.com".to_string(),
                },
                source: TlsCertificateSource::CustomPem {
                    certificate_pem: "-----BEGIN CERTIFICATE-----\nMIIB\n-----END CERTIFICATE-----"
                        .to_string(),
                    private_key_pem: "-----BEGIN PRIVATE KEY-----\nMIIE\n-----END PRIVATE KEY-----"
                        .to_string(),
                },
            }),
        };
        assert!(valid_custom.validate().is_ok());

        let invalid_acme = Request {
            version: 1,
            request_id: Uuid::new_v4(),
            operation: Operation::TlsApply(TlsApplyPayload {
                site_id: Uuid::new_v4(),
                domain: "example.com".to_string(),
                spec: SiteSpec::ReverseProxy {
                    upstream_url: "http://127.0.0.1:8080/".to_string(),
                },
                source: TlsCertificateSource::AcmeHttp01 {
                    acme_directory_url: "ftp://bad.example/dir".to_string(),
                    contact_email: Some("ops@example.com".to_string()),
                },
            }),
        };
        assert_eq!(
            invalid_acme.validate(),
            Err(ValidationError::InvalidAcmeUrl)
        );

        let valid_delete = Request {
            version: 1,
            request_id: Uuid::new_v4(),
            operation: Operation::TlsDelete(TlsDeletePayload {
                site_id: Uuid::new_v4(),
                domain: "example.com".to_string(),
                spec: SiteSpec::Static {
                    document_root: "/srv/fusionpanel/sites/example.com".to_string(),
                },
            }),
        };
        assert!(valid_delete.validate().is_ok());
    }

    #[test]
    fn test_database_apply_delete_and_user_validation() {
        let valid_apply = Request {
            version: 1,
            request_id: Uuid::new_v4(),
            operation: Operation::DatabaseApply(DatabaseApplyPayload {
                database_id: Uuid::new_v4(),
                name: "tenant_app_db".to_string(),
                engine: DatabaseEngineKind::Postgresql,
            }),
        };
        assert!(valid_apply.validate().is_ok());

        let reserved_name = Request {
            version: 1,
            request_id: Uuid::new_v4(),
            operation: Operation::DatabaseApply(DatabaseApplyPayload {
                database_id: Uuid::new_v4(),
                name: "postgres".to_string(),
                engine: DatabaseEngineKind::Postgresql,
            }),
        };
        assert_eq!(
            reserved_name.validate(),
            Err(ValidationError::InvalidDatabaseIdentifier)
        );

        let invalid_chars = Request {
            version: 1,
            request_id: Uuid::new_v4(),
            operation: Operation::DatabaseDelete(DatabaseDeletePayload {
                database_id: Uuid::new_v4(),
                name: "bad;drop".to_string(),
                engine: DatabaseEngineKind::Mariadb,
            }),
        };
        assert_eq!(
            invalid_chars.validate(),
            Err(ValidationError::InvalidDatabaseIdentifier)
        );

        let valid_user = Request {
            version: 1,
            request_id: Uuid::new_v4(),
            operation: Operation::DatabaseUserCreate(DatabaseUserCreatePayload {
                database_id: Uuid::new_v4(),
                database_name: "tenant_app_db".to_string(),
                engine: DatabaseEngineKind::Mariadb,
                username: "tenant_user".to_string(),
                password: "S3curePassword!123".to_string(),
            }),
        };
        assert!(valid_user.validate().is_ok());

        let empty_password = Request {
            version: 1,
            request_id: Uuid::new_v4(),
            operation: Operation::DatabaseUserCreate(DatabaseUserCreatePayload {
                database_id: Uuid::new_v4(),
                database_name: "tenant_app_db".to_string(),
                engine: DatabaseEngineKind::Mariadb,
                username: "tenant_user".to_string(),
                password: "".to_string(),
            }),
        };
        assert_eq!(
            empty_password.validate(),
            Err(ValidationError::InvalidDatabasePassword)
        );
    }

    #[test]
    fn test_backup_create_and_restore_validation() {
        let valid_create = Request {
            version: 1,
            request_id: Uuid::new_v4(),
            operation: Operation::BackupCreate(BackupCreatePayload {
                backup_id: Uuid::new_v4(),
                tenant_id: Uuid::new_v4(),
                archive_key: "tenant-1/backup-1.tar.gz".to_string(),
                target: BackupTarget::Bundle {
                    site_id: Uuid::new_v4(),
                    domain: "app.local".to_string(),
                    document_root: "/srv/fusionpanel/sites/app.local".to_string(),
                    database_id: Uuid::new_v4(),
                    database_name: "app_db".to_string(),
                    engine: DatabaseEngineKind::Postgresql,
                },
                destination: BackupDestination::S3 {
                    endpoint: "http://127.0.0.1:9000".to_string(),
                    bucket: "fusionpanel-backups".to_string(),
                    region: "us-east-1".to_string(),
                    access_key: "minioadmin".to_string(),
                    secret_key: "minioadmin".to_string(),
                    prefix: Some("sprint6".to_string()),
                },
            }),
        };
        assert!(valid_create.validate().is_ok());

        let bad_key = Request {
            version: 1,
            request_id: Uuid::new_v4(),
            operation: Operation::BackupRestore(BackupRestorePayload {
                backup_id: Uuid::new_v4(),
                tenant_id: Uuid::new_v4(),
                archive_key: "../escape.tar.gz".to_string(),
                target: BackupTarget::Site {
                    site_id: Uuid::new_v4(),
                    domain: "app.local".to_string(),
                    document_root: "/srv/fusionpanel/sites/app.local".to_string(),
                },
                destination: BackupDestination::Local {
                    base_dir: "/var/backups/fusionpanel".to_string(),
                },
                expected_sha256: None,
            }),
        };
        assert_eq!(
            bad_key.validate(),
            Err(ValidationError::InvalidBackupArchiveKey)
        );
    }

    #[test]
    fn test_dns_zone_and_probe_validation() {
        let zone_id = Uuid::new_v4();
        let valid_apply = Request {
            version: 1,
            request_id: Uuid::new_v4(),
            operation: Operation::DnsZoneApply(DnsZoneApplyPayload {
                zone_id,
                domain: "example.com".to_string(),
                serial: 2026111701,
                default_ttl: 300,
                records: vec![
                    DnsRecordSpec {
                        name: "@".to_string(),
                        record_type: DnsRecordType::A,
                        value: "203.0.113.10".to_string(),
                        ttl: 300,
                        priority: None,
                    },
                    DnsRecordSpec {
                        name: "default._domainkey".to_string(),
                        record_type: DnsRecordType::Txt,
                        value: "v=DKIM1; k=rsa; p=MIIBIjANBgkqhkiG".to_string(),
                        ttl: 300,
                        priority: None,
                    },
                    DnsRecordSpec {
                        name: "@".to_string(),
                        record_type: DnsRecordType::Mx,
                        value: "mail.example.com".to_string(),
                        ttl: 300,
                        priority: Some(10),
                    },
                ],
            }),
        };
        assert!(valid_apply.validate().is_ok());

        let bad_mx = Request {
            version: 1,
            request_id: Uuid::new_v4(),
            operation: Operation::DnsZoneApply(DnsZoneApplyPayload {
                zone_id,
                domain: "example.com".to_string(),
                serial: 1,
                default_ttl: 300,
                records: vec![DnsRecordSpec {
                    name: "@".to_string(),
                    record_type: DnsRecordType::Mx,
                    value: "mail.example.com".to_string(),
                    ttl: 300,
                    priority: None,
                }],
            }),
        };
        assert_eq!(bad_mx.validate(), Err(ValidationError::InvalidDnsRecord));

        let valid_probe = Request {
            version: 1,
            request_id: Uuid::new_v4(),
            operation: Operation::DnsProbe(DnsProbePayload {
                zone_id,
                domain: "example.com".to_string(),
                record_name: "default._domainkey".to_string(),
                record_type: DnsRecordType::Txt,
                expected_substring: Some("v=DKIM1;".to_string()),
            }),
        };
        assert!(valid_probe.validate().is_ok());
    }

    #[test]
    fn test_cron_payload_validation() {
        let tenant_id = Uuid::new_v4();
        let cron_id = Uuid::new_v4();
        let valid = Request {
            version: 1,
            request_id: Uuid::new_v4(),
            operation: Operation::CronApply(CronApplyPayload {
                tenant_id,
                cron_id,
                jobs: vec![CronJobSpec {
                    cron_id,
                    name: "heartbeat".to_string(),
                    schedule: "*/5 * * * *".to_string(),
                    command: "echo ok".to_string(),
                    enabled: true,
                }],
            }),
        };
        assert!(valid.validate().is_ok());

        let bad_sched = Request {
            version: 1,
            request_id: Uuid::new_v4(),
            operation: Operation::CronApply(CronApplyPayload {
                tenant_id,
                cron_id,
                jobs: vec![CronJobSpec {
                    cron_id,
                    name: "bad".to_string(),
                    schedule: "* * *".to_string(),
                    command: "echo ok".to_string(),
                    enabled: true,
                }],
            }),
        };
        assert_eq!(
            bad_sched.validate(),
            Err(ValidationError::InvalidCronSchedule)
        );
    }

    #[test]
    fn test_container_pinned_image_and_port_normalization() {
        let digest = "a".repeat(64);
        assert!(valid_pinned_image_ref(&format!("nginx@sha256:{digest}")));
        assert!(valid_pinned_image_ref(&format!(
            "ghcr.io/fusionpanel/app:1.2.3@sha256:{digest}"
        )));
        assert!(valid_pinned_image_ref(&format!(
            "localhost:5000/my-app@sha256:{digest}"
        )));

        // Unpinned or malformed images must be rejected
        assert!(!valid_pinned_image_ref("nginx"));
        assert!(!valid_pinned_image_ref("nginx:latest"));
        assert!(!valid_pinned_image_ref("ghcr.io/fusionpanel/app:1.2.3"));
        assert!(!valid_pinned_image_ref("nginx@sha256:short"));
        assert!(!valid_pinned_image_ref(&format!(
            "nginx@sha256:{}",
            "A".repeat(64)
        )));

        let ports = vec![
            ContainerPortMapping {
                host_port: 8443,
                container_port: 443,
                protocol: ContainerPortProtocol::Tcp,
            },
            ContainerPortMapping {
                host_port: 8080,
                container_port: 80,
                protocol: ContainerPortProtocol::Udp,
            },
            ContainerPortMapping {
                host_port: 8080,
                container_port: 80,
                protocol: ContainerPortProtocol::Tcp,
            },
        ];
        let normalized = normalize_container_ports(&ports).unwrap();
        assert_eq!(normalized[0].host_port, 8080);
        assert_eq!(normalized[0].protocol, ContainerPortProtocol::Tcp);
        assert_eq!(normalized[1].host_port, 8080);
        assert_eq!(normalized[1].protocol, ContainerPortProtocol::Udp);
        assert_eq!(normalized[2].host_port, 8443);

        // Duplicate (host_port, protocol) rejected
        let dup_ports = vec![
            ContainerPortMapping {
                host_port: 8080,
                container_port: 80,
                protocol: ContainerPortProtocol::Tcp,
            },
            ContainerPortMapping {
                host_port: 8080,
                container_port: 81,
                protocol: ContainerPortProtocol::Tcp,
            },
        ];
        assert_eq!(
            normalize_container_ports(&dup_ports),
            Err(ValidationError::InvalidContainerPorts)
        );
    }

    #[test]
    fn test_container_payload_validation_and_roundtrip() {
        let digest = "0123456789abcdef".repeat(4);
        let container_id = Uuid::new_v4();
        let tenant_id = Uuid::new_v4();
        let req = Request {
            version: 1,
            request_id: Uuid::new_v4(),
            operation: Operation::ContainerApply(ContainerApplyPayload {
                container_id,
                tenant_id,
                name: "web-app-1".to_string(),
                image: format!("ghcr.io/org/web:1.0@sha256:{digest}"),
                ports: vec![ContainerPortMapping {
                    host_port: 8080,
                    container_port: 80,
                    protocol: ContainerPortProtocol::Tcp,
                }],
                resources: ContainerResourceLimits {
                    cpu_millicores: 500,
                    memory_bytes: 256 * 1024 * 1024,
                    pids_limit: Some(128),
                },
                env: BTreeMap::from([("APP_ENV".to_string(), "production".to_string())]),
                command: vec!["/bin/server".to_string()],
                restart_policy: ContainerRestartPolicy::UnlessStopped,
            }),
        };
        assert!(req.validate().is_ok());
        let encoded = serde_json::to_string(&req).unwrap();
        let decoded: Request = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, req);

        // Out-of-bounds resources rejected
        let mut bad_res = req.clone();
        if let Operation::ContainerApply(ref mut p) = bad_res.operation {
            p.resources.cpu_millicores = 0;
        }
        assert_eq!(
            bad_res.validate(),
            Err(ValidationError::InvalidContainerResources)
        );

        // Unpinned image rejected
        let mut bad_img = req;
        if let Operation::ContainerApply(ref mut p) = bad_img.operation {
            p.image = "nginx:latest".to_string();
        }
        assert_eq!(
            bad_img.validate(),
            Err(ValidationError::InvalidContainerImage)
        );
    }

    #[test]
    fn test_mail_payload_validation_and_secret_redaction() {
        let domain_id = Uuid::new_v4();
        let tenant_id = Uuid::new_v4();
        let node_id = Uuid::new_v4();
        let mailbox_id = Uuid::new_v4();
        let alias_id = Uuid::new_v4();

        let valid = Request {
            version: 1,
            request_id: Uuid::new_v4(),
            operation: Operation::MailDomainApply(MailDomainApplyPayload {
                domain_id,
                tenant_id,
                node_id,
                domain: "example.com".to_string(),
                revision: 1,
                active: true,
                dns_zone_id: None,
                mailboxes: vec![MailMailboxSpec {
                    mailbox_id,
                    address: "alice@example.com".to_string(),
                    local_part: "alice".to_string(),
                    quota_bytes: 1024 * 1024 * 1024,
                    active: true,
                    password_hash: Some("$argon2id$v=19$m=19456,t=2,p=1$salt$hash".to_string()),
                }],
                aliases: vec![MailAliasSpec {
                    alias_id,
                    source: "support@example.com".to_string(),
                    destinations: vec!["alice@example.com".to_string()],
                    active: true,
                }],
                dkim: Some(MailDkimSpec {
                    selector: "default".to_string(),
                    enabled: true,
                    dns_zone_id: None,
                    txt_record: Some(
                        "v=DKIM1; k=rsa; p=MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8A".to_string(),
                    ),
                }),
            }),
        };
        assert!(valid.validate().is_ok());

        let debug_str = format!("{:?}", valid);
        assert!(!debug_str.contains("salt$hash"));
        assert!(debug_str.contains("[REDACTED]"));

        let bad_addr = Request {
            version: 1,
            request_id: Uuid::new_v4(),
            operation: Operation::MailDomainApply(MailDomainApplyPayload {
                domain_id,
                tenant_id,
                node_id,
                domain: "example.com".to_string(),
                revision: 1,
                active: true,
                dns_zone_id: None,
                mailboxes: vec![MailMailboxSpec {
                    mailbox_id,
                    address: "../bad@example.com".to_string(),
                    local_part: "../bad".to_string(),
                    quota_bytes: 0,
                    active: true,
                    password_hash: None,
                }],
                aliases: vec![],
                dkim: None,
            }),
        };
        assert_eq!(
            bad_addr.validate(),
            Err(ValidationError::InvalidMailAddress)
        );

        let bad_selector = Request {
            version: 1,
            request_id: Uuid::new_v4(),
            operation: Operation::MailDkimApply(MailDkimApplyPayload {
                domain_id,
                tenant_id,
                node_id,
                domain: "example.com".to_string(),
                revision: 1,
                selector: "bad.selector!".to_string(),
                enabled: true,
                dns_zone_id: None,
                rotate: false,
            }),
        };
        assert_eq!(
            bad_selector.validate(),
            Err(ValidationError::InvalidDkimSelector)
        );
    }

    #[test]
    fn test_site_apply_managed_runtime_validation_and_roundtrip() {
        let valid = Request {
            version: 1,
            request_id: Uuid::new_v4(),
            operation: Operation::SiteApply(SiteApplyPayload {
                site_id: Uuid::new_v4(),
                domain: "node-app.example.com".to_string(),
                spec: SiteSpec::ManagedRuntime {
                    runtime: ManagedRuntimeKind::Nodejs,
                    runtime_version: "22-alpine".to_string(),
                    entrypoint: "server.js".to_string(),
                    port: 3000,
                    image: "node:22-alpine@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_string(),
                    healthcheck_path: Some("/health".to_string()),
                    env: BTreeMap::from([("NODE_ENV".to_string(), "production".to_string())]),
                },
            }),
        };
        assert_eq!(valid.validate(), Ok(()));
        let encoded = serde_json::to_string(&valid).unwrap();
        let decoded: Request = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, valid);

        let privileged_port = Request {
            version: 1,
            request_id: Uuid::new_v4(),
            operation: Operation::SiteApply(SiteApplyPayload {
                site_id: Uuid::new_v4(),
                domain: "py-app.example.com".to_string(),
                spec: SiteSpec::ManagedRuntime {
                    runtime: ManagedRuntimeKind::Python,
                    runtime_version: "3.12-slim".to_string(),
                    entrypoint: "app.py".to_string(),
                    port: 80,
                    image: "python:3.12-slim@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_string(),
                    healthcheck_path: None,
                    env: BTreeMap::new(),
                },
            }),
        };
        assert_eq!(
            privileged_port.validate(),
            Err(ValidationError::InvalidManagedRuntime)
        );
    }
}

pub mod host_v2;

#[cfg(test)]
mod build_host_validation_tests {
    use super::{BuildHostAction, BuildHostPayload, ValidationError};
    use uuid::Uuid;

    #[test]
    fn only_full_git_revisions_and_nonzero_ids_are_accepted() {
        let mut payload = BuildHostPayload {
            tenant_id: Uuid::new_v4(),
            project_id: Uuid::new_v4(),
            node_id: Uuid::new_v4(),
            build_system: None,
            traceparent: None,
            action: BuildHostAction::Build {
                revision: "a".repeat(40),
            },
        };
        assert_eq!(payload.validate(), Ok(()));
        payload.action = BuildHostAction::Build {
            revision: "--help".into(),
        };
        assert_eq!(
            payload.validate(),
            Err(ValidationError::InvalidBuildOperation)
        );
        payload.action = BuildHostAction::GpuProbe;
        payload.node_id = Uuid::nil();
        assert_eq!(
            payload.validate(),
            Err(ValidationError::InvalidBuildOperation)
        );
    }
}

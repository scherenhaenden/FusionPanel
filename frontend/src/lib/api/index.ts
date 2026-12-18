import { apiClient } from './client';
import type {
  AlertDeliveryRecord,
  AlertRuleRecord,
  AlertStateRecord,
  HealthResponse,
  CapabilitiesResponse,
  JobLogEntry,
  JobRecord,
  NodeMetricSample,
  NodeRecord,
  CreateAlertRuleRequest,
  MailDomainRecord,
  MailDomainDetailsResponse,
  CreateMailDomainRequest,
  UpdateMailDomainRequest,
  MailDomainOperationResponse,
  MailboxRecord,
  CreateMailboxRequest,
  UpdateMailboxRequest,
  MailboxOperationResponse,
  MailAliasRecord,
  CreateMailAliasRequest,
  UpdateMailAliasRequest,
  MailAliasOperationResponse,
  MailDkimRecord,
  UpsertMailDkimRequest,
  MailDkimOperationResponse,
} from '../types';
import type {
  ConnectorDeliveryRecord,
  CreateConnectorRequest,
  CreateNetworkCheckRequest,
  DiagnosticsBundleResponse,
  MetricHistoryPoint,
  NetworkCheckRecord,
  NotificationConnectorRecord,
  PublicStatusPageResponse,
  ResourceSampleRecord,
  ResourceScopeKind,
  RunNetworkCheckResponse,
  StatusPageConfigRecord,
  TelemetryIncidentRecord,
  UpdateStatusPageRequest,
} from '../types/telemetry';
import type {
  BackupConfidenceSummary,
  BackupDestinationRecord,
  CreateBackupDestinationRequest,
  CreateResticSnapshotRequest,
  ResticSnapshotRecord,
  RestoreVerificationRecord,
} from '../types/backups';
import type {
  DatabaseSchemaResponse,
  DnssecKeyRecord,
  DnsTemplateRecordSpec,
  DnsZoneTemplate,
  MailDeliveryLog,
  MailSecurityPolicy,
  ReadonlyQueryResponse,
  UpdateMailPolicyRequest,
} from '../types/net_db_ext';
import type {
  CarePlanRecord,
  CreateCarePlanRequest,
  CreateResellerRequest,
  IacExportResponse,
  IacPlanResponse,
  MonthlyClientReportRecord,
  OsUpdateJobRecord,
  OsUpdatePackageRecord,
  ResellerQuotaCheckResponse,
  ResellerRecord,
  SshCommandAuditRecord,
  SystemdActionAuditRecord,
  SystemdServiceRecord,
  UpdateWhiteLabelRequest,
  WebSshSessionRecord,
  WhiteLabelProfile,
} from '../types/admin_ext';
import type {
  ContainerAutoscaleEvent,
  ContainerAutoscalePolicy,
  HaClusterStateResponse,
  HaFailoverEventRecord,
  HaPeerRecord,
  MigrationMailDnsMapping,
  MigrationManifestRecord,
  MigrationPreflightResponse,
  MigrationTransportMode,
  SourcePanelKind,
} from '../types/ha_mig_ext';
import type {
  CloudPanelCutoverPayload,
  CloudPanelCutoverRecord,
  CloudPanelDiscoveryResult,
  CloudPanelDryRunDiff,
  CloudPanelImportRecord,
  CloudPanelSourcePayload,
} from '../types/cloudpanel_ext';
import type {
  CreatePhpMyAdminSessionResponse,
  FpmProfilerSnapshot,
  PhpFpmPoolSpec,
  PhpFpmRenderedConfig,
  PhpMyAdminAuditEntry,
  PhpMyAdminSessionRecord,
  PhpPoolResponse,
  PhpVersionInfo,
} from '../types/php_ext';
import type {
  CicdArtifactRecord,
  CicdBuildLanguage,
  CicdBuildRecord,
  CicdBuildSystem,
  CicdDeployWindowRecord,
  CicdEnvironment,
  CicdGitTargetRecord,
  CicdOidcBindingRecord,
  CicdPreviewRecord,
  CicdPromotionRecord,
  CreateCicdGitTargetRequest,
} from '../types/cicd_ext';

import type {
  BandwidthCheckResult,
  BandwidthLimitResponse,
  BandwidthLimitSpec,
  DiskQuotaResponse,
  DiskQuotaSpec,
  DiskWriteCheckResult,
  EdgeOptimizationPreviewResult,
  EdgeOptimizationResponse,
  EdgeOptimizationSpec,
  IsolationAccessVerifyResult,
  TenantIsolationResponse,
  TenantIsolationSpec,
} from '../types/limits_ext';
import type {
  AtomicProvisionResponse,
  NodeCapacityProfile,
  PlacementCandidate,
  PlacementRecommendResponse,
  PlacementWeights,
  ProvisioningTransactionRecord,
  WorkloadPlacementRecord,
  WorkloadTransferRecord,
  WorkloadTransferResponse,
} from '../types/mobility_ext';
import type {
  AttachGpuPassthroughRequest,
  ComposeStackRecord,
  ContainerSleepPolicyRecord,
  ContainerWakeOutcome,
  CreateComposeStackRequest,
  GpuPassthroughRecord,
  HostGpuInventoryResponse,
  HostGpuRecord,
  RegisterHostGpuRequest,
  SleepCheckOutcome,
  UpsertContainerSleepPolicyRequest,
} from '../types/containers_adv_ext';


import type {
  WpAutoUpdateRunRecord,
  WpChecksumRepairRecord,
  WpCveScanRecord,
  WpExtensionKind,
  WpExtensionRecord,
  WpFleetSummary,
  WpInstanceConfigRecord,
  WpStagingCloneRecord,
  WpUrlRewriteRecord,
} from '../types/wp_fleet_ext';

import type {
  AgplComplianceBundleRecord,
  AgplDependencyNotice,
  AuditChainVerifyResult,
  AuditExportBatchResult,
  AuditExportConfigView,
  AuditHashChainEntry,
  ProvenancePreflightOutcome,
  ReleaseProvenanceRecord,
  SiteCspPolicyResponse,
  SiteCspReportRecord,
} from '../types/compliance_ext';

import type {
  NetworkTrafficSample,
  NetworkTrafficScopeKind,
  NetworkTrafficStreamResponse,
  OtelExportConfig,
  OtelProtocol,
  OtelSpanRecord,
  PrometheusFederationConfig,
  PropagateOtelJobResponse,
} from '../types/otel_ext';

import type {
  DriftCheckReport,
  SdksMetadataResponse,
  TerraformApplyResult,
  TerraformDestroyResult,
  TerraformPlanResult,
  TerraformStateResponse,
} from '../types/contracts_ext';
import type {
  GaDrDrillRecord,
  GaReadinessAuditRecord,
  GaSecuritySweepRecord,
  GaSignoffRecord,
  GaSoakBenchmarkRecord,
  GaStatusSummary,
} from '../types/ga_ext';

export type WebsiteKind = 'static' | 'reverse_proxy' | 'managed_runtime';
export type WebsiteState = 'provisioning' | 'active' | 'failed' | 'deleting';
export type ManagedRuntimeKind = 'nodejs' | 'python';

export type CreateWebsiteRequest =
  | { domain: string; kind: 'static'; document_root: string }
  | { domain: string; kind: 'reverse_proxy'; upstream_url: string }
  | {
      domain: string;
      kind: 'managed_runtime';
      runtime: ManagedRuntimeKind;
      runtime_version: string;
      entrypoint: string;
      port: number;
      image: string;
      healthcheck_path?: string;
      env?: Record<string, string>;
    };

interface WebsiteRecordBase {
  id: string;
  domain: string;
  state: WebsiteState;
  last_error: string | null;
  created_at: string;
  updated_at: string;
}

export type WebsiteRecord = WebsiteRecordBase &
  (
    | { kind: 'static'; document_root: string }
    | { kind: 'reverse_proxy'; upstream_url: string }
    | {
        kind: 'managed_runtime';
        runtime: ManagedRuntimeKind;
        runtime_version: string;
        entrypoint: string;
        port: number;
        image: string;
        healthcheck_path?: string | null;
      }
  );

export interface WebsiteOperationResponse {
  site: WebsiteRecord;
  job: JobRecord;
}

export type FileEntryKind = 'file' | 'dir';

export interface FileEntry {
  name: string;
  path: string;
  kind: FileEntryKind;
  size: number;
}

export interface FileReadResponse {
  path: string;
  content: string;
}

export interface FileWriteResponse {
  path: string;
  size: number;
}

export interface FileRenameResponse {
  from: string;
  to: string;
}

export type CronJobState = 'provisioning' | 'ready' | 'failed' | 'deleting';

export interface CronJobRecord {
  id: string;
  tenant_id: string;
  name: string;
  schedule: string;
  command: string;
  enabled: boolean;
  state: CronJobState;
  last_run_at: string | null;
  last_run_status: string | null;
  last_error: string | null;
  created_at: string;
  updated_at: string;
}

export interface CreateCronJobRequest {
  name: string;
  schedule: string;
  command: string;
  enabled?: boolean;
}

export interface CronOperationResponse {
  cron_job: CronJobRecord;
  job: JobRecord;
}

export interface AdminUserRecord {
  id: string;
  username: string;
  email: string;
  status: string;
  roles: string[];
  created_at: string;
}

export interface CreateAdminUserRequest {
  username: string;
  email: string;
  password: string;
  role: string;
}

export interface ApiTokenRecord {
  id: string;
  tenant_id: string;
  user_id: string;
  name: string;
  scopes: string[];
  created_at: string;
  revoked_at: string | null;
}

export interface CreateApiTokenResponse {
  token: string;
  record: ApiTokenRecord;
}

export interface AuditLogRecord {
  id: string;
  tenant_id: string;
  actor_id: string;
  action: string;
  resource_type: string;
  resource_id: string;
  outcome: string;
  detail: string | null;
  created_at: string;
}

export interface MfaStatusResponse {
  enabled: boolean;
}

export interface MfaEnrollResponse {
  secret: string;
  otpauth_url: string;
  enabled: boolean;
}

export type WebsiteTlsMode = 'custom_pem' | 'acme_http01' | 'acme_dns01';
export type WebsiteTlsState = 'disabled' | 'provisioning' | 'active' | 'failed' | 'deleting';

export interface WebsiteTlsRecord {
  site_id: string;
  tenant_id: string;
  mode: WebsiteTlsMode;
  state: WebsiteTlsState;
  acme_directory_url: string | null;
  contact_email: string | null;
  last_error: string | null;
  created_at: string;
  updated_at: string;
}

export type ApplyWebsiteTlsRequest =
  | { mode: 'custom_pem'; certificate_pem: string; private_key_pem: string }
  | { mode: 'acme_http01'; acme_directory_url: string; contact_email?: string | null }
  | {
      mode: 'acme_dns01';
      acme_directory_url: string;
      dns_provider: string;
      contact_email?: string | null;
      wildcard_san?: boolean;
    };

export interface WebsiteEdgePolicy {
  site_id: string;
  tenant_id: string;
  force_https: boolean;
  canonical_host: string | null;
  hsts_enabled: boolean;
  hsts_max_age_secs: number;
  hsts_include_subdomains: boolean;
  fastcgi_cache_enabled: boolean;
  fastcgi_cache_ttl_secs: number;
  redis_cache_enabled: boolean;
  cdn_purge_webhook_url: string | null;
  last_purged_at: string | null;
  updated_at: string;
}

export interface WebsiteTlsOperationResponse {
  tls: WebsiteTlsRecord;
  job: JobRecord;
}

export type DatabaseEngine = 'postgresql' | 'mariadb';
export type DatabaseState = 'creating' | 'ready' | 'failed' | 'deleting';

export interface DatabaseRecord {
  id: string;
  tenant_id?: string;
  name: string;
  engine: DatabaseEngine;
  state: DatabaseState;
  last_error?: string | null;
  created_at?: string;
  updated_at?: string;
}

export interface DatabaseCredentials {
  host: string;
  port: number;
  database: string;
  username: string;
  password: string;
}

export interface DatabaseOperationResponse {
  database: DatabaseRecord;
  job: JobRecord;
}

export interface DatabaseUserOperationResponse {
  user?: {
    id: string;
    database_id: string;
    username: string;
    state: string;
  };
  credentials: DatabaseCredentials;
  job?: JobRecord;
}

export type BackupState = 'creating' | 'ready' | 'restoring' | 'failed';
export type BackupTargetKind = 'site' | 'database' | 'bundle';
export type BackupDestinationKind = 'local' | 's3';

export type BackupTargetRequest =
  | { kind: 'site'; site_id: string }
  | { kind: 'database'; database_id: string }
  | { kind: 'bundle'; site_id: string; database_id: string };

export type BackupDestination =
  | { kind: 'local'; base_dir: string }
  | {
      kind: 's3';
      endpoint: string;
      bucket: string;
      region: string;
      access_key: string;
      secret_key: string;
      prefix?: string;
    };

export interface BackupRecord {
  id: string;
  tenant_id?: string;
  archive_key: string;
  target: BackupTargetRequest;
  destination_kind: BackupDestinationKind;
  destination_summary: string;
  state: BackupState;
  manifest_sha256: string | null;
  last_error: string | null;
  created_at: string;
  updated_at: string;
}

export interface CreateBackupRequest {
  target: BackupTargetRequest;
  destination: BackupDestination;
}

export interface RestoreBackupRequest {
  destination?: BackupDestination;
  target_database_name?: string;
  target_document_root?: string;
}

export type BackupOverlapPolicy = 'skip' | 'queue' | 'cancel_previous';

export interface BackupScheduleRecord {
  id: string;
  tenant_id: string;
  name: string;
  cron_expr: string;
  timezone: string;
  target: Record<string, unknown>;
  destination_kind: string;
  destination_summary: string;
  retention_count: number;
  overlap_policy: BackupOverlapPolicy;
  enabled: boolean;
  last_run_at: string | null;
  next_run_at: string | null;
  last_status: 'idle' | 'running' | 'succeeded' | 'failed' | 'skipped' | 'cancelled';
  last_error: string | null;
  active_job_id: string | null;
  created_at: string;
  updated_at: string;
}

export interface CreateBackupScheduleRequest {
  name: string;
  cron_expr: string;
  timezone: string;
  target: Record<string, unknown>;
  destination: BackupDestination;
  retention_count: number;
  overlap_policy?: BackupOverlapPolicy;
}

export interface BackupOperationResponse {
  backup: BackupRecord;
  job: JobRecord;
}

export interface SecurityPolicyRevisionRecord {
  revision_id: string;
  tenant_id: string;
  node_id: string;
  revision_number: number;
  rules: Array<{ port: number; protocol: string; source_cidr: string; action: string }>;
  state: 'preview' | 'pending_confirm' | 'confirmed' | 'rolled_back' | 'failed';
  confirm_deadline: string | null;
  last_error: string | null;
  created_at: string;
  updated_at: string;
}

export interface SecretRotationRecord {
  rotation_id: string;
  tenant_id: string;
  node_id: string;
  secret_scope: string;
  target_name: string;
  recovery_point_id: string;
  state: 'rotating' | 'completed' | 'rolled_back' | 'failed';
  last_error: string | null;
  created_at: string;
  updated_at: string;
}

export interface MigrationPlanRecord {
  plan_id: string;
  tenant_id: string;
  node_id: string;
  source_profile: string;
  domain: string;
  database_name: string;
  expected_sha256: string;
  preflight: Record<string, unknown>;
  unsupported_count: number;
  approved: boolean;
  plan_revision: number;
  state: string;
  checkpoint: string;
  last_error: string | null;
  job_id: string | null;
  created_at: string;
  updated_at: string;
}

export type DnsZoneState = 'provisioning' | 'ready' | 'failed' | 'deleting';
export type DnsRecordType = 'A' | 'AAAA' | 'CNAME' | 'MX' | 'TXT';

export interface DnsZoneRecord {
  id: string;
  tenant_id?: string;
  domain: string;
  serial: number;
  default_ttl: number;
  state: DnsZoneState;
  last_error: string | null;
  last_probe_result: string | null;
  created_at: string;
  updated_at: string;
}

export interface DnsRecordEntry {
  id: string;
  zone_id: string;
  tenant_id?: string;
  name: string;
  record_type: DnsRecordType;
  value: string;
  ttl: number;
  priority: number | null;
  created_at: string;
  updated_at: string;
}

export interface DnsZoneWithRecordsResponse {
  zone: DnsZoneRecord;
  records: DnsRecordEntry[];
}

export interface DnsOperationResponse {
  zone: DnsZoneRecord;
  records?: DnsRecordEntry[];
  job: JobRecord;
}

export interface CreateDnsZoneRequest {
  domain: string;
  default_ttl?: number;
}

export interface UpsertDnsRecordRequest {
  name: string;
  record_type: DnsRecordType;
  value: string;
  ttl?: number;
  priority?: number | null;
}

export interface UpsertDkimRequest {
  selector: string;
  value: string;
  ttl?: number;
}

export interface ProbeDnsRequest {
  record_name: string;
  record_type: DnsRecordType;
  expected_substring?: string;
}

export type ContainerState =
  | 'creating'
  | 'starting'
  | 'running'
  | 'stopping'
  | 'stopped'
  | 'restarting'
  | 'failed'
  | 'deleting'
  | 'unknown';

export interface ContainerUpdateStatus {
  container_id: string;
  name: string;
  image: string;
  current_digest?: string | null;
  latest_digest?: string | null;
  update_available: boolean;
  checked_at: string;
}

export interface ContainerCatalogApp {
  id: string;
  name: string;
  category?: string;
  image: string;
  description?: string;
  default_port?: number | null;
  default_host_port?: number | null;
  pinned?: boolean;
}

export interface ContainerPortMapping {
  host_port: number;
  container_port: number;
  protocol?: string;
}

export interface ContainerRecord {
  id: string;
  tenant_id?: string;
  name: string;
  app_id?: string | null;
  image: string;
  state: ContainerState;
  status_text?: string | null;
  ports?: Array<string | ContainerPortMapping>;
  stale?: boolean;
  status_updated_at?: string | null;
  last_error?: string | null;
  created_at: string;
  updated_at: string;
}

export interface CreateContainerRequest {
  name: string;
  app_id: string;
  image?: string;
  port?: number | null;
}

export interface ContainerOperationResponse {
  container: ContainerRecord;
  job?: JobRecord;
}

export interface ContainerLogEntry {
  sequence?: number;
  timestamp?: string;
  stream?: 'stdout' | 'stderr' | 'system' | string;
  text: string;
}

export interface ContainerLogsResponse {
  logs: ContainerLogEntry[];
  truncated?: boolean;
}

export const MAX_CONTAINER_LOG_LINES = 500;
export const DEFAULT_CONTAINER_LOG_LINES = 200;

export const clampContainerLogLimit = (limit: number): number => {
  if (!Number.isFinite(limit) || limit <= 0) return DEFAULT_CONTAINER_LOG_LINES;
  return Math.min(Math.floor(limit), MAX_CONTAINER_LOG_LINES);
};

export const createIdempotencyKey = (): string => {
  if (typeof globalThis.crypto?.randomUUID === 'function') {
    return globalThis.crypto.randomUUID();
  }

  return `${Date.now()}-${Math.random().toString(36).slice(2)}`;
};

import type {
  CreateDeploymentProjectRequest,
  DeploymentOperationResponse,
  DeploymentProjectRecord,
  DeploymentRevisionRecord,
  PromoteDeploymentRequest,
} from '../types/deployments';
import type {
  InstallWordPressRequest,
  UpdateWordPressRequest,
  WordPressInstanceRecord,
  WordPressOperationResponse,
  WordPressVersionsResponse,
} from '../types/wordpress';

export const api = {
  getHealth: async (): Promise<HealthResponse> => {
    const response = await apiClient.get<HealthResponse>('/v1/health');
    return response.data;
  },

  getCapabilities: async (): Promise<{ capabilities: string[]; unavailable?: string[] }> => {
    const response = await apiClient.get<{ capabilities: string[]; unavailable?: string[] }>('/v1/capabilities');
    return response.data;
  },

  login: async (payload: { username: string, password: string }): Promise<void> => {
    await apiClient.post('/v1/auth/login', payload);
  },

  getMe: async (): Promise<{ user_id: string; tenant_id: string; roles: string[] }> => {
    const response = await apiClient.get<{ user_id: string; tenant_id: string; roles: string[] }>('/v1/auth/me');
    return response.data;
  },

  logout: async (): Promise<void> => {
    await apiClient.post('/v1/auth/logout');
  },

  // Nodes and jobs
  getNodes: async (): Promise<NodeRecord[]> => {
    const response = await apiClient.get<{ nodes: NodeRecord[] }>('/v1/nodes');
    return response.data.nodes;
  },

  getLatestMetrics: async (): Promise<NodeMetricSample[]> => {
    const response = await apiClient.get<{ samples: NodeMetricSample[] }>('/v1/metrics');
    return response.data.samples;
  },

  getNodeMetrics: async (nodeId: string): Promise<NodeMetricSample[]> => {
    const response = await apiClient.get<{ samples: NodeMetricSample[] }>(
      `/v1/nodes/${encodeURIComponent(nodeId)}/metrics`,
    );
    return response.data.samples;
  },

  getAlertRules: async (): Promise<AlertRuleRecord[]> => {
    const response = await apiClient.get<{ rules: AlertRuleRecord[] }>('/v1/alerts/rules');
    return response.data.rules;
  },

  createAlertRule: async (data: CreateAlertRuleRequest): Promise<AlertRuleRecord> => {
    const response = await apiClient.post<{ rule: AlertRuleRecord }>('/v1/alerts/rules', data);
    return response.data.rule;
  },

  deleteAlertRule: async (ruleId: string): Promise<void> => {
    await apiClient.delete(`/v1/alerts/rules/${encodeURIComponent(ruleId)}`);
  },

  getActiveAlerts: async (): Promise<AlertStateRecord[]> => {
    const response = await apiClient.get<{ active: AlertStateRecord[] }>('/v1/alerts/active');
    return response.data.active;
  },

  getAlertDeliveries: async (limit = 10): Promise<AlertDeliveryRecord[]> => {
    const response = await apiClient.get<{ deliveries: AlertDeliveryRecord[] }>(
      '/v1/alerts/deliveries',
      { params: { limit } },
    );
    return response.data.deliveries;
  },

  getJobs: async (): Promise<JobRecord[]> => {
    const response = await apiClient.get<{ jobs: JobRecord[] }>('/v1/jobs');
    return response.data.jobs;
  },

  getJob: async (id: string): Promise<JobRecord> => {
    const response = await apiClient.get<{ job: JobRecord }>(`/v1/jobs/${encodeURIComponent(id)}`);
    return response.data.job;
  },

  getJobLogs: async (id: string): Promise<JobLogEntry[]> => {
    const response = await apiClient.get<{ logs: JobLogEntry[] }>(`/v1/jobs/${encodeURIComponent(id)}/logs`);
    return response.data.logs;
  },

  createSystemInfoJob: async (): Promise<JobRecord> => {
    const idempotencyKey = typeof globalThis.crypto?.randomUUID === 'function'
      ? globalThis.crypto.randomUUID()
      : `${Date.now()}-${Math.random().toString(36).slice(2)}`;
    const response = await apiClient.post<{ job: JobRecord }>(
      '/v1/jobs',
      { operation: 'system.info', payload: {} },
      { headers: { 'Idempotency-Key': idempotencyKey } },
    );
    return response.data.job;
  },

  // Websites
  getSites: async (): Promise<WebsiteRecord[]> => {
    const response = await apiClient.get<{ websites: WebsiteRecord[] }>('/v1/websites');
    return response.data.websites;
  },

  getSite: async (id: string): Promise<WebsiteRecord> => {
    const response = await apiClient.get<{ website: WebsiteRecord }>(`/v1/websites/${encodeURIComponent(id)}`);
    return response.data.website;
  },

  createSite: async (data: CreateWebsiteRequest, idempotencyKey = createIdempotencyKey()): Promise<WebsiteOperationResponse> => {
    const response = await apiClient.post<WebsiteOperationResponse>('/v1/websites', data, {
      headers: { 'Idempotency-Key': idempotencyKey },
    });
    return response.data;
  },

  deleteSite: async (id: string, idempotencyKey = createIdempotencyKey()): Promise<WebsiteOperationResponse> => {
    const response = await apiClient.delete<WebsiteOperationResponse>(`/v1/websites/${encodeURIComponent(id)}`, {
      headers: { 'Idempotency-Key': idempotencyKey },
    });
    return response.data;
  },

  getWebsiteEdge: async (id: string): Promise<{ edge: WebsiteEdgePolicy; nginx_directives: string }> => {
    const response = await apiClient.get<{ edge: WebsiteEdgePolicy; nginx_directives: string }>(
      `/v1/websites/${encodeURIComponent(id)}/edge`,
    );
    return response.data;
  },

  updateWebsiteEdge: async (
    id: string,
    data: Partial<WebsiteEdgePolicy>,
  ): Promise<{ edge: WebsiteEdgePolicy; nginx_directives: string }> => {
    const response = await apiClient.put<{ edge: WebsiteEdgePolicy; nginx_directives: string }>(
      `/v1/websites/${encodeURIComponent(id)}/edge`,
      data,
    );
    return response.data;
  },

  purgeWebsiteCache: async (
    id: string,
  ): Promise<{ purged: boolean; fastcgi: boolean; redis: boolean; cdn_status: number | null }> => {
    const response = await apiClient.post<{
      purged: boolean;
      fastcgi: boolean;
      redis: boolean;
      cdn_status: number | null;
    }>(`/v1/websites/${encodeURIComponent(id)}/cache/purge`, {});
    return response.data;
  },

  getSiteTls: async (id: string): Promise<WebsiteTlsRecord | null> => {
    const response = await apiClient.get<{ tls: WebsiteTlsRecord | null }>(`/v1/websites/${encodeURIComponent(id)}/tls`);
    return response.data.tls;
  },

  applySiteTls: async (
    id: string,
    data: ApplyWebsiteTlsRequest,
    idempotencyKey = createIdempotencyKey(),
  ): Promise<WebsiteTlsOperationResponse> => {
    const response = await apiClient.post<WebsiteTlsOperationResponse>(`/v1/websites/${encodeURIComponent(id)}/tls`, data, {
      headers: { 'Idempotency-Key': idempotencyKey },
    });
    return response.data;
  },

  deleteSiteTls: async (id: string, idempotencyKey = createIdempotencyKey()): Promise<WebsiteTlsOperationResponse> => {
    const response = await apiClient.delete<WebsiteTlsOperationResponse>(`/v1/websites/${encodeURIComponent(id)}/tls`, {
      headers: { 'Idempotency-Key': idempotencyKey },
    });
    return response.data;
  },

  // Databases
  getDatabases: async (): Promise<DatabaseRecord[]> => {
    const response = await apiClient.get<{ databases?: DatabaseRecord[] } | DatabaseRecord[]>('/v1/databases');
    return Array.isArray(response.data) ? response.data : (response.data.databases || []);
  },

  getDatabase: async (id: string): Promise<DatabaseRecord> => {
    const response = await apiClient.get<{ database: DatabaseRecord }>(`/v1/databases/${encodeURIComponent(id)}`);
    return response.data.database;
  },

  createDatabase: async (
    data: { name: string; engine: DatabaseEngine },
    idempotencyKey = createIdempotencyKey(),
  ): Promise<DatabaseOperationResponse> => {
    const response = await apiClient.post<DatabaseOperationResponse>('/v1/databases', data, {
      headers: { 'Idempotency-Key': idempotencyKey },
    });
    return response.data;
  },

  createDatabaseUser: async (
    databaseId: string,
    data?: { username?: string },
    idempotencyKey = createIdempotencyKey(),
  ): Promise<DatabaseCredentials> => {
    const response = await apiClient.post<DatabaseUserOperationResponse | DatabaseCredentials>(
      `/v1/databases/${encodeURIComponent(databaseId)}/users`,
      data || {},
      { headers: { 'Idempotency-Key': idempotencyKey } },
    );
    return 'credentials' in response.data ? response.data.credentials : response.data;
  },

  deleteDatabase: async (
    databaseId: string,
    idempotencyKey = createIdempotencyKey(),
  ): Promise<DatabaseOperationResponse> => {
    const response = await apiClient.delete<DatabaseOperationResponse>(
      `/v1/databases/${encodeURIComponent(databaseId)}`,
      { headers: { 'Idempotency-Key': idempotencyKey } },
    );
    return response.data;
  },

  // Backups
  getBackups: async (): Promise<BackupRecord[]> => {
    const response = await apiClient.get<{ backups: BackupRecord[] } | BackupRecord[]>('/v1/backups');
    return Array.isArray(response.data) ? response.data : response.data.backups;
  },

  getBackup: async (backupId: string): Promise<BackupRecord> => {
    const response = await apiClient.get<{ backup: BackupRecord } | BackupRecord>(
      `/v1/backups/${encodeURIComponent(backupId)}`,
    );
    return 'backup' in response.data ? response.data.backup : response.data;
  },

  createBackup: async (
    data: CreateBackupRequest,
    idempotencyKey = createIdempotencyKey(),
  ): Promise<BackupOperationResponse> => {
    const response = await apiClient.post<BackupOperationResponse>('/v1/backups', data, {
      headers: { 'Idempotency-Key': idempotencyKey },
    });
    return response.data;
  },

  restoreBackup: async (
    backupId: string,
    data: RestoreBackupRequest = {},
    idempotencyKey = createIdempotencyKey(),
  ): Promise<BackupOperationResponse> => {
    const response = await apiClient.post<BackupOperationResponse>(
      `/v1/backups/${encodeURIComponent(backupId)}/restore`,
      data,
      { headers: { 'Idempotency-Key': idempotencyKey } },
    );
    return response.data;
  },

  // DNS
  getDnsZones: async (): Promise<DnsZoneRecord[]> => {
    const response = await apiClient.get<{ zones: DnsZoneRecord[] } | DnsZoneRecord[]>(
      '/v1/dns/zones',
    );
    return Array.isArray(response.data) ? response.data : response.data.zones;
  },

  getDnsZone: async (zoneId: string): Promise<DnsZoneWithRecordsResponse> => {
    const response = await apiClient.get<DnsZoneWithRecordsResponse>(
      `/v1/dns/zones/${encodeURIComponent(zoneId)}`,
    );
    return response.data;
  },

  createDnsZone: async (
    data: CreateDnsZoneRequest,
    idempotencyKey = createIdempotencyKey(),
  ): Promise<DnsOperationResponse> => {
    const response = await apiClient.post<DnsOperationResponse>('/v1/dns/zones', data, {
      headers: { 'Idempotency-Key': idempotencyKey },
    });
    return response.data;
  },

  deleteDnsZone: async (
    zoneId: string,
    idempotencyKey = createIdempotencyKey(),
  ): Promise<DnsOperationResponse> => {
    const response = await apiClient.delete<DnsOperationResponse>(
      `/v1/dns/zones/${encodeURIComponent(zoneId)}`,
      { headers: { 'Idempotency-Key': idempotencyKey } },
    );
    return response.data;
  },

  createDnsRecord: async (
    zoneId: string,
    data: UpsertDnsRecordRequest,
    idempotencyKey = createIdempotencyKey(),
  ): Promise<DnsOperationResponse> => {
    const response = await apiClient.post<DnsOperationResponse>(
      `/v1/dns/zones/${encodeURIComponent(zoneId)}/records`,
      data,
      { headers: { 'Idempotency-Key': idempotencyKey } },
    );
    return response.data;
  },

  updateDnsRecord: async (
    zoneId: string,
    recordId: string,
    data: UpsertDnsRecordRequest,
    idempotencyKey = createIdempotencyKey(),
  ): Promise<DnsOperationResponse> => {
    const response = await apiClient.put<DnsOperationResponse>(
      `/v1/dns/zones/${encodeURIComponent(zoneId)}/records/${encodeURIComponent(recordId)}`,
      data,
      { headers: { 'Idempotency-Key': idempotencyKey } },
    );
    return response.data;
  },

  deleteDnsRecord: async (
    zoneId: string,
    recordId: string,
    idempotencyKey = createIdempotencyKey(),
  ): Promise<DnsOperationResponse> => {
    const response = await apiClient.delete<DnsOperationResponse>(
      `/v1/dns/zones/${encodeURIComponent(zoneId)}/records/${encodeURIComponent(recordId)}`,
      { headers: { 'Idempotency-Key': idempotencyKey } },
    );
    return response.data;
  },

  upsertDkimRecord: async (
    zoneId: string,
    data: UpsertDkimRequest,
    idempotencyKey = createIdempotencyKey(),
  ): Promise<DnsOperationResponse> => {
    const response = await apiClient.post<DnsOperationResponse>(
      `/v1/dns/zones/${encodeURIComponent(zoneId)}/dkim`,
      data,
      { headers: { 'Idempotency-Key': idempotencyKey } },
    );
    return response.data;
  },

  probeDnsZone: async (
    zoneId: string,
    data: ProbeDnsRequest,
    idempotencyKey = createIdempotencyKey(),
  ): Promise<DnsOperationResponse> => {
    const response = await apiClient.post<DnsOperationResponse>(
      `/v1/dns/zones/${encodeURIComponent(zoneId)}/probe`,
      data,
      { headers: { 'Idempotency-Key': idempotencyKey } },
    );
    return response.data;
  },

  // Files
  listFiles: async (siteId: string, path = ''): Promise<FileEntry[]> => {
    const response = await apiClient.get<{ entries: FileEntry[] }>(
      `/v1/files/${encodeURIComponent(siteId)}/list`,
      { params: { path } },
    );
    return response.data.entries;
  },

  readFile: async (siteId: string, path: string): Promise<FileReadResponse> => {
    const response = await apiClient.get<FileReadResponse>(
      `/v1/files/${encodeURIComponent(siteId)}/read`,
      { params: { path } },
    );
    return response.data;
  },

  writeFile: async (
    siteId: string,
    path: string,
    content: string,
  ): Promise<FileWriteResponse> => {
    const response = await apiClient.put<FileWriteResponse>(
      `/v1/files/${encodeURIComponent(siteId)}/write`,
      { path, content },
    );
    return response.data;
  },

  renameFile: async (
    siteId: string,
    from: string,
    to: string,
  ): Promise<FileRenameResponse> => {
    const response = await apiClient.post<FileRenameResponse>(
      `/v1/files/${encodeURIComponent(siteId)}/rename`,
      { from, to },
    );
    return response.data;
  },

  deleteFile: async (siteId: string, path: string): Promise<void> => {
    await apiClient.delete(`/v1/files/${encodeURIComponent(siteId)}/delete`, {
      params: { path },
    });
  },

  // Cron Jobs
  getCronJobs: async (): Promise<CronJobRecord[]> => {
    const response = await apiClient.get<{ cron_jobs: CronJobRecord[] } | CronJobRecord[]>(
      '/v1/cron',
    );
    return Array.isArray(response.data) ? response.data : response.data.cron_jobs;
  },

  createCronJob: async (
    data: CreateCronJobRequest,
    idempotencyKey = createIdempotencyKey(),
  ): Promise<CronOperationResponse> => {
    const response = await apiClient.post<CronOperationResponse>('/v1/cron', data, {
      headers: { 'Idempotency-Key': idempotencyKey },
    });
    return response.data;
  },

  deleteCronJob: async (
    cronId: string,
    idempotencyKey = createIdempotencyKey(),
  ): Promise<CronOperationResponse> => {
    const response = await apiClient.delete<CronOperationResponse>(
      `/v1/cron/${encodeURIComponent(cronId)}`,
      { headers: { 'Idempotency-Key': idempotencyKey } },
    );
    return response.data;
  },

  runCronJobNow: async (
    cronId: string,
    idempotencyKey = createIdempotencyKey(),
  ): Promise<CronOperationResponse> => {
    const response = await apiClient.post<CronOperationResponse>(
      `/v1/cron/${encodeURIComponent(cronId)}/run`,
      {},
      { headers: { 'Idempotency-Key': idempotencyKey } },
    );
    return response.data;
  },

  // Administration, RBAC, API Tokens, Audit & MFA
  getAdminUsers: async (): Promise<AdminUserRecord[]> => {
    const response = await apiClient.get<{ users: AdminUserRecord[] }>('/v1/admin/users');
    return response.data.users;
  },

  createAdminUser: async (data: CreateAdminUserRequest): Promise<AdminUserRecord> => {
    const response = await apiClient.post<{ user: AdminUserRecord }>('/v1/admin/users', data);
    return response.data.user;
  },

  deleteAdminUser: async (userId: string): Promise<void> => {
    await apiClient.delete(`/v1/admin/users/${encodeURIComponent(userId)}`);
  },

  getApiTokens: async (): Promise<ApiTokenRecord[]> => {
    const response = await apiClient.get<{ tokens: ApiTokenRecord[] }>('/v1/admin/tokens');
    return response.data.tokens;
  },

  createApiToken: async (
    name: string,
    scopes: string[],
    options?: { allowed_cidrs?: string[]; rate_limit_rpm?: number; expires_at?: string },
  ): Promise<CreateApiTokenResponse> => {
    const response = await apiClient.post<CreateApiTokenResponse>('/v1/admin/tokens', {
      name,
      scopes,
      ...(options?.allowed_cidrs?.length ? { allowed_cidrs: options.allowed_cidrs } : {}),
      ...(options?.rate_limit_rpm ? { rate_limit_rpm: options.rate_limit_rpm } : {}),
      ...(options?.expires_at ? { expires_at: options.expires_at } : {}),
    });
    return response.data;
  },

  // Passkeys (WebAuthn) & OIDC/SSO
  listWebAuthnCredentials: async (): Promise<any[]> => {
    const response = await apiClient.get<{ credentials: any[] }>('/v1/auth/webauthn/credentials');
    return response.data.credentials ?? [];
  },

  startWebAuthnRegister: async (): Promise<any> => {
    const response = await apiClient.post<any>('/v1/auth/webauthn/register/start', {});
    return response.data;
  },

  finishWebAuthnRegister: async (payload: {
    challenge: string;
    credential_id: string;
    public_key: string;
    label?: string;
    sign_count?: number;
  }): Promise<any> => {
    const response = await apiClient.post<any>('/v1/auth/webauthn/register/finish', payload);
    return response.data;
  },

  deleteWebAuthnCredential: async (id: string): Promise<void> => {
    await apiClient.delete(`/v1/auth/webauthn/credentials/${encodeURIComponent(id)}`);
  },

  startWebAuthnLogin: async (): Promise<{ challenge: string; rpId: string; timeout: number }> => {
    const response = await apiClient.post<{ challenge: string; rpId: string; timeout: number }>(
      '/v1/auth/webauthn/login/start',
      {},
    );
    return response.data;
  },

  finishWebAuthnLogin: async (payload: {
    challenge: string;
    credential_id: string;
    sign_count: number;
  }): Promise<any> => {
    const response = await apiClient.post<any>('/v1/auth/webauthn/login/finish', payload);
    return response.data;
  },

  listOidcProviders: async (): Promise<any[]> => {
    const response = await apiClient.get<{ providers: any[] }>('/v1/auth/oidc/providers');
    return response.data.providers ?? [];
  },

  createOidcProvider: async (data: {
    name: string;
    issuer_url: string;
    client_id: string;
    client_secret: string;
    default_role?: string;
  }): Promise<any> => {
    const response = await apiClient.post<any>('/v1/auth/oidc/providers', data);
    return response.data;
  },

  deleteOidcProvider: async (id: string): Promise<void> => {
    await apiClient.delete(`/v1/auth/oidc/providers/${encodeURIComponent(id)}`);
  },

  // Sprint 24: WAF, Brute-Force Jails, SSH Hardening & CVE/SBOM Gates
  getWebsiteWaf: async (siteId: string): Promise<any> => {
    const response = await apiClient.get<any>(`/v1/websites/${encodeURIComponent(siteId)}/waf`);
    return response.data;
  },

  updateWebsiteWaf: async (
    siteId: string,
    data: { mode: 'off' | 'detection_only' | 'on'; crs_preset?: string; excluded_rule_ids?: number[] },
  ): Promise<any> => {
    const response = await apiClient.put<any>(`/v1/websites/${encodeURIComponent(siteId)}/waf`, data);
    return response.data;
  },

  getSecurityJails: async (): Promise<any[]> => {
    const response = await apiClient.get<{ jails: any[] }>('/v1/security/jails');
    return response.data.jails ?? [];
  },

  updateSecurityJail: async (data: {
    jail_name: string;
    enabled: boolean;
    max_retries: number;
    ban_seconds: number;
    allowlist_cidrs?: string[];
  }): Promise<any> => {
    const response = await apiClient.put<any>('/v1/security/jails', data);
    return response.data;
  },

  unbanSecurityJailIp: async (jail_name: string, ip: string): Promise<any> => {
    const response = await apiClient.post<any>('/v1/security/jails/unban', { jail_name, ip });
    return response.data;
  },

  getSshHardeningRevisions: async (): Promise<any[]> => {
    const response = await apiClient.get<{ revisions: any[] }>('/v1/security/ssh');
    return response.data.revisions ?? [];
  },

  applySshHardening: async (data: {
    port: number;
    password_authentication: boolean;
    allowed_key_types?: string[];
    allow_users?: string[];
  }): Promise<any> => {
    const response = await apiClient.post<any>('/v1/security/ssh/apply', data);
    return response.data;
  },

  confirmSshHardening: async (id: string): Promise<any> => {
    const response = await apiClient.post<any>(`/v1/security/ssh/${encodeURIComponent(id)}/confirm`, {});
    return response.data;
  },

  rollbackSshHardening: async (id: string): Promise<any> => {
    const response = await apiClient.post<any>(`/v1/security/ssh/${encodeURIComponent(id)}/rollback`, {});
    return response.data;
  },

  scanContainerImage: async (image: string, findings: any[] = []): Promise<any> => {
    const response = await apiClient.post<any>('/v1/containers/scan', { image, findings });
    return response.data;
  },

  getContainerSbom: async (containerId: string): Promise<any> => {
    const response = await apiClient.get<any>(`/v1/containers/${encodeURIComponent(containerId)}/sbom`);
    return response.data;
  },

  createCveWaiver: async (image: string, cve_id: string, reason: string): Promise<any> => {
    const response = await apiClient.post<any>('/v1/containers/waivers', { image, cve_id, reason });
    return response.data;
  },

  revokeApiToken: async (tokenId: string): Promise<void> => {
    await apiClient.delete(`/v1/admin/tokens/${encodeURIComponent(tokenId)}`);
  },

  getAuditLogs: async (limit = 100): Promise<AuditLogRecord[]> => {
    const response = await apiClient.get<{ audit_logs: AuditLogRecord[] }>('/v1/audit', {
      params: { limit },
    });
    return response.data.audit_logs;
  },

  getMfaStatus: async (): Promise<MfaStatusResponse> => {
    const response = await apiClient.get<MfaStatusResponse>('/v1/auth/mfa');
    return response.data;
  },

  enrollMfa: async (): Promise<MfaEnrollResponse> => {
    const response = await apiClient.post<MfaEnrollResponse>('/v1/auth/mfa/enroll', {});
    return response.data;
  },

  verifyMfa: async (code: string): Promise<MfaStatusResponse> => {
    const response = await apiClient.post<MfaStatusResponse>('/v1/auth/mfa/verify', { code });
    return response.data;
  },

  disableMfa: async (): Promise<void> => {
    await apiClient.delete('/v1/auth/mfa');
  },

  // Security
  getSecurityRules: async (): Promise<any[]> => {
    const response = await apiClient.get<{ rules?: any[] } | any[]>('/v1/security/rules');
    return Array.isArray(response.data) ? response.data : (response.data.rules ?? []);
  },

  addSecurityRule: async (data: any): Promise<any> => {
    const response = await apiClient.post<any>('/v1/security/rules', data);
    return response.data;
  },

  // Containers
  getContainerCatalog: async (): Promise<ContainerCatalogApp[]> => {
    const response = await apiClient.get<{ apps: ContainerCatalogApp[] } | ContainerCatalogApp[]>(
      '/v1/containers/catalog',
    );
    return Array.isArray(response.data) ? response.data : (response.data.apps ?? []);
  },

  getCatalogUpdates: async (): Promise<ContainerUpdateStatus[]> => {
    const response = await apiClient.get<{ updates: ContainerUpdateStatus[] }>('/v1/catalog/updates');
    return response.data.updates ?? [];
  },

  getContainers: async (): Promise<ContainerRecord[]> => {
    const response = await apiClient.get<{ containers: ContainerRecord[] } | ContainerRecord[]>(
      '/v1/containers',
    );
    return Array.isArray(response.data) ? response.data : (response.data.containers ?? []);
  },

  createContainer: async (
    data: CreateContainerRequest,
    idempotencyKey = createIdempotencyKey(),
  ): Promise<ContainerOperationResponse | ContainerRecord> => {
    const response = await apiClient.post<ContainerOperationResponse | ContainerRecord>(
      '/v1/containers',
      data,
      { headers: { 'Idempotency-Key': idempotencyKey } },
    );
    return response.data;
  },

  startContainer: async (
    id: string,
    idempotencyKey = createIdempotencyKey(),
  ): Promise<ContainerOperationResponse | ContainerRecord> => {
    const response = await apiClient.post<ContainerOperationResponse | ContainerRecord>(
      `/v1/containers/${encodeURIComponent(id)}/start`,
      {},
      { headers: { 'Idempotency-Key': idempotencyKey } },
    );
    return response.data;
  },

  stopContainer: async (
    id: string,
    idempotencyKey = createIdempotencyKey(),
  ): Promise<ContainerOperationResponse | ContainerRecord> => {
    const response = await apiClient.post<ContainerOperationResponse | ContainerRecord>(
      `/v1/containers/${encodeURIComponent(id)}/stop`,
      {},
      { headers: { 'Idempotency-Key': idempotencyKey } },
    );
    return response.data;
  },

  restartContainer: async (
    id: string,
    idempotencyKey = createIdempotencyKey(),
  ): Promise<ContainerOperationResponse | ContainerRecord> => {
    const response = await apiClient.post<ContainerOperationResponse | ContainerRecord>(
      `/v1/containers/${encodeURIComponent(id)}/restart`,
      {},
      { headers: { 'Idempotency-Key': idempotencyKey } },
    );
    return response.data;
  },

  removeContainer: async (
    id: string,
    idempotencyKey = createIdempotencyKey(),
  ): Promise<void> => {
    await apiClient.delete(`/v1/containers/${encodeURIComponent(id)}`, {
      headers: { 'Idempotency-Key': idempotencyKey },
    });
  },

  getContainerLogs: async (
    id: string,
    tail = DEFAULT_CONTAINER_LOG_LINES,
  ): Promise<ContainerLogsResponse> => {
    const boundedTail = clampContainerLogLimit(tail);
    const response = await apiClient.get<ContainerLogsResponse | ContainerLogEntry[]>(
      `/v1/containers/${encodeURIComponent(id)}/logs`,
      { params: { tail: boundedTail } },
    );
    if (Array.isArray(response.data)) {
      return {
        logs: response.data.slice(-boundedTail),
        truncated: response.data.length > boundedTail,
      };
    }
    const entries = response.data.logs ?? [];
    return {
      logs: entries.slice(-boundedTail),
      truncated: Boolean(response.data.truncated) || entries.length > boundedTail,
    };
  },

  // Mail
  getMailDomains: async (): Promise<MailDomainRecord[]> => {
    const response = await apiClient.get<{ domains: MailDomainRecord[] }>('/v1/mail/domains');
    return response.data.domains;
  },

  getMailDomain: async (domainId: string): Promise<MailDomainDetailsResponse> => {
    const response = await apiClient.get<MailDomainDetailsResponse>(
      `/v1/mail/domains/${encodeURIComponent(domainId)}`,
    );
    return response.data;
  },

  createMailDomain: async (
    data: CreateMailDomainRequest,
    idempotencyKey = createIdempotencyKey(),
  ): Promise<MailDomainOperationResponse> => {
    const response = await apiClient.post<MailDomainOperationResponse>('/v1/mail/domains', data, {
      headers: { 'Idempotency-Key': idempotencyKey },
    });
    return response.data;
  },

  updateMailDomain: async (
    domainId: string,
    data: UpdateMailDomainRequest,
    idempotencyKey = createIdempotencyKey(),
  ): Promise<MailDomainOperationResponse> => {
    const response = await apiClient.put<MailDomainOperationResponse>(
      `/v1/mail/domains/${encodeURIComponent(domainId)}`,
      data,
      { headers: { 'Idempotency-Key': idempotencyKey } },
    );
    return response.data;
  },

  deleteMailDomain: async (
    domainId: string,
    idempotencyKey = createIdempotencyKey(),
  ): Promise<MailDomainOperationResponse> => {
    const response = await apiClient.delete<MailDomainOperationResponse>(
      `/v1/mail/domains/${encodeURIComponent(domainId)}`,
      { headers: { 'Idempotency-Key': idempotencyKey } },
    );
    return response.data;
  },

  getMailboxes: async (domainId: string): Promise<MailboxRecord[]> => {
    const response = await apiClient.get<{ mailboxes: MailboxRecord[] }>(
      `/v1/mail/domains/${encodeURIComponent(domainId)}/mailboxes`,
    );
    return response.data.mailboxes;
  },

  createMailbox: async (
    domainId: string,
    data: CreateMailboxRequest,
    idempotencyKey = createIdempotencyKey(),
  ): Promise<MailboxOperationResponse> => {
    const response = await apiClient.post<MailboxOperationResponse>(
      `/v1/mail/domains/${encodeURIComponent(domainId)}/mailboxes`,
      data,
      { headers: { 'Idempotency-Key': idempotencyKey } },
    );
    return response.data;
  },

  updateMailbox: async (
    domainId: string,
    mailboxId: string,
    data: UpdateMailboxRequest,
    idempotencyKey = createIdempotencyKey(),
  ): Promise<MailboxOperationResponse> => {
    const response = await apiClient.put<MailboxOperationResponse>(
      `/v1/mail/domains/${encodeURIComponent(domainId)}/mailboxes/${encodeURIComponent(mailboxId)}`,
      data,
      { headers: { 'Idempotency-Key': idempotencyKey } },
    );
    return response.data;
  },

  deleteMailbox: async (
    domainId: string,
    mailboxId: string,
    idempotencyKey = createIdempotencyKey(),
  ): Promise<MailDomainOperationResponse> => {
    const response = await apiClient.delete<MailDomainOperationResponse>(
      `/v1/mail/domains/${encodeURIComponent(domainId)}/mailboxes/${encodeURIComponent(mailboxId)}`,
      { headers: { 'Idempotency-Key': idempotencyKey } },
    );
    return response.data;
  },

  getMailAliases: async (domainId: string): Promise<MailAliasRecord[]> => {
    const response = await apiClient.get<{ aliases: MailAliasRecord[] }>(
      `/v1/mail/domains/${encodeURIComponent(domainId)}/aliases`,
    );
    return response.data.aliases;
  },

  createMailAlias: async (
    domainId: string,
    data: CreateMailAliasRequest,
    idempotencyKey = createIdempotencyKey(),
  ): Promise<MailAliasOperationResponse> => {
    const response = await apiClient.post<MailAliasOperationResponse>(
      `/v1/mail/domains/${encodeURIComponent(domainId)}/aliases`,
      data,
      { headers: { 'Idempotency-Key': idempotencyKey } },
    );
    return response.data;
  },

  updateMailAlias: async (
    domainId: string,
    aliasId: string,
    data: UpdateMailAliasRequest,
    idempotencyKey = createIdempotencyKey(),
  ): Promise<MailAliasOperationResponse> => {
    const response = await apiClient.put<MailAliasOperationResponse>(
      `/v1/mail/domains/${encodeURIComponent(domainId)}/aliases/${encodeURIComponent(aliasId)}`,
      data,
      { headers: { 'Idempotency-Key': idempotencyKey } },
    );
    return response.data;
  },

  deleteMailAlias: async (
    domainId: string,
    aliasId: string,
    idempotencyKey = createIdempotencyKey(),
  ): Promise<MailDomainOperationResponse> => {
    const response = await apiClient.delete<MailDomainOperationResponse>(
      `/v1/mail/domains/${encodeURIComponent(domainId)}/aliases/${encodeURIComponent(aliasId)}`,
      { headers: { 'Idempotency-Key': idempotencyKey } },
    );
    return response.data;
  },

  getMailDkim: async (domainId: string): Promise<MailDkimRecord | null> => {
    const response = await apiClient.get<{ dkim: MailDkimRecord | null }>(
      `/v1/mail/domains/${encodeURIComponent(domainId)}/dkim`,
    );
    return response.data.dkim;
  },

  upsertMailDkim: async (
    domainId: string,
    data: UpsertMailDkimRequest,
    idempotencyKey = createIdempotencyKey(),
  ): Promise<MailDkimOperationResponse> => {
    const response = await apiClient.post<MailDkimOperationResponse>(
      `/v1/mail/domains/${encodeURIComponent(domainId)}/dkim`,
      data,
      { headers: { 'Idempotency-Key': idempotencyKey } },
    );
    return response.data;
  },

  deleteMailDkim: async (
    domainId: string,
    idempotencyKey = createIdempotencyKey(),
  ): Promise<MailDkimOperationResponse> => {
    const response = await apiClient.delete<MailDkimOperationResponse>(
      `/v1/mail/domains/${encodeURIComponent(domainId)}/dkim`,
      { headers: { 'Idempotency-Key': idempotencyKey } },
    );
    return response.data;
  },

  getDeploymentProjects: async (): Promise<DeploymentProjectRecord[]> => {
    const response = await apiClient.get<{ projects: DeploymentProjectRecord[] }>('/v1/deployments');
    return response.data.projects;
  },

  createDeploymentProject: async (
    data: CreateDeploymentProjectRequest,
  ): Promise<DeploymentProjectRecord> => {
    const response = await apiClient.post<{ project: DeploymentProjectRecord }>(
      '/v1/deployments',
      data,
    );
    return response.data.project;
  },

  getDeploymentProject: async (
    projectId: string,
  ): Promise<{ project: DeploymentProjectRecord; revisions: DeploymentRevisionRecord[] }> => {
    const response = await apiClient.get<{
      project: DeploymentProjectRecord;
      revisions: DeploymentRevisionRecord[];
    }>(`/v1/deployments/${encodeURIComponent(projectId)}`);
    return response.data;
  },

  promoteDeployment: async (
    projectId: string,
    data: PromoteDeploymentRequest,
    idempotencyKey = createIdempotencyKey(),
  ): Promise<DeploymentOperationResponse> => {
    const response = await apiClient.post<DeploymentOperationResponse>(
      `/v1/deployments/${encodeURIComponent(projectId)}/promote`,
      data,
      { headers: { 'Idempotency-Key': idempotencyKey } },
    );
    return response.data;
  },

  rollbackDeployment: async (
    projectId: string,
    targetRevisionId?: string,
    idempotencyKey = createIdempotencyKey(),
  ): Promise<DeploymentOperationResponse> => {
    const response = await apiClient.post<DeploymentOperationResponse>(
      `/v1/deployments/${encodeURIComponent(projectId)}/rollback`,
      targetRevisionId ? { target_revision_id: targetRevisionId } : {},
      { headers: { 'Idempotency-Key': idempotencyKey } },
    );
    return response.data;
  },

  listWordPressInstances: async (): Promise<WordPressInstanceRecord[]> => {
    const response = await apiClient.get<{ instances: WordPressInstanceRecord[] }>('/v1/wordpress');
    return response.data.instances ?? [];
  },

  getWordPressVersions: async (): Promise<WordPressVersionsResponse> => {
    const response = await apiClient.get<WordPressVersionsResponse>('/v1/wordpress/versions');
    return response.data;
  },

  installWordPress: async (
    payload: InstallWordPressRequest,
    idempotencyKey = createIdempotencyKey(),
  ): Promise<WordPressOperationResponse> => {
    const response = await apiClient.post<WordPressOperationResponse>(
      '/v1/wordpress',
      payload,
      { headers: { 'Idempotency-Key': idempotencyKey } },
    );
    return response.data;
  },

  updateWordPress: async (
    instanceId: string,
    payload: UpdateWordPressRequest,
    idempotencyKey = createIdempotencyKey(),
  ): Promise<WordPressOperationResponse> => {
    const response = await apiClient.post<WordPressOperationResponse>(
      `/v1/wordpress/${encodeURIComponent(instanceId)}/update`,
      payload,
      { headers: { 'Idempotency-Key': idempotencyKey } },
    );
    return response.data;
  },

  deleteWordPress: async (
    instanceId: string,
    idempotencyKey = createIdempotencyKey(),
  ): Promise<WordPressOperationResponse> => {
    const response = await apiClient.delete<WordPressOperationResponse>(
      `/v1/wordpress/${encodeURIComponent(instanceId)}`,
      { headers: { 'Idempotency-Key': idempotencyKey } },
    );
    return response.data;
  },

  listBackupSchedules: async (): Promise<BackupScheduleRecord[]> => {
    const response = await apiClient.get<{ schedules: BackupScheduleRecord[] }>(
      '/v1/backups/schedules',
    );
    return response.data.schedules ?? [];
  },

  createBackupSchedule: async (
    payload: CreateBackupScheduleRequest,
  ): Promise<BackupScheduleRecord> => {
    const response = await apiClient.post<{ schedule: BackupScheduleRecord }>(
      '/v1/backups/schedules',
      payload,
    );
    return response.data.schedule;
  },

  triggerBackupSchedule: async (scheduleId: string): Promise<BackupScheduleRecord> => {
    const response = await apiClient.post<{ schedule: BackupScheduleRecord }>(
      `/v1/backups/schedules/${encodeURIComponent(scheduleId)}/trigger`,
      {},
    );
    return response.data.schedule;
  },

  cancelBackupSchedule: async (scheduleId: string): Promise<BackupScheduleRecord> => {
    const response = await apiClient.post<{ schedule: BackupScheduleRecord }>(
      `/v1/backups/schedules/${encodeURIComponent(scheduleId)}/cancel`,
      {},
    );
    return response.data.schedule;
  },

  deleteBackupSchedule: async (scheduleId: string): Promise<void> => {
    await apiClient.delete(`/v1/backups/schedules/${encodeURIComponent(scheduleId)}`);
  },

  revokeNode: async (nodeId: string): Promise<void> => {
    await apiClient.post(`/v1/nodes/${encodeURIComponent(nodeId)}/revoke`, {});
  },

  setNodeEligibility: async (
    nodeId: string,
    eligible: boolean,
    scope?: string,
  ): Promise<void> => {
    await apiClient.post(`/v1/nodes/${encodeURIComponent(nodeId)}/eligibility`, {
      eligible,
      ...(scope ? { scope } : {}),
    });
  },

  reconcileJob: async (
    jobId: string,
    reconciled: boolean,
    retry: boolean,
  ): Promise<JobRecord> => {
    const response = await apiClient.post<{ job: JobRecord }>(
      `/v1/jobs/${encodeURIComponent(jobId)}/reconcile`,
      { reconciled, retry },
    );
    return response.data.job;
  },

  listSecurityPolicies: async (): Promise<SecurityPolicyRevisionRecord[]> => {
    const response = await apiClient.get<{ revisions: SecurityPolicyRevisionRecord[] }>(
      '/v1/security/policies',
    );
    return response.data.revisions ?? [];
  },

  applySecurityPolicy: async (payload: {
    node_id: string;
    expected_revision: number;
    rules: Array<{ port: number; protocol: string; source_cidr: string; action: string }>;
    confirm_timeout_secs?: number;
  }): Promise<SecurityPolicyRevisionRecord> => {
    const response = await apiClient.post<{ revision: SecurityPolicyRevisionRecord }>(
      '/v1/security/policies/apply',
      payload,
    );
    return response.data.revision;
  },

  confirmSecurityPolicy: async (revisionId: string): Promise<SecurityPolicyRevisionRecord> => {
    const response = await apiClient.post<{ revision: SecurityPolicyRevisionRecord }>(
      `/v1/security/policies/${encodeURIComponent(revisionId)}/confirm`,
      {},
    );
    return response.data.revision;
  },

  rollbackSecurityPolicy: async (revisionId: string): Promise<SecurityPolicyRevisionRecord> => {
    const response = await apiClient.post<{ revision: SecurityPolicyRevisionRecord }>(
      `/v1/security/policies/${encodeURIComponent(revisionId)}/rollback`,
      {},
    );
    return response.data.revision;
  },

  listSecretRotations: async (): Promise<SecretRotationRecord[]> => {
    const response = await apiClient.get<{ rotations: SecretRotationRecord[] }>(
      '/v1/security/rotations',
    );
    return response.data.rotations ?? [];
  },

  rotateScopedSecret: async (payload: {
    node_id: string;
    secret_scope: string;
    target_name: string;
    new_secret: string;
  }): Promise<SecretRotationRecord> => {
    const response = await apiClient.post<{ rotation: SecretRotationRecord }>(
      '/v1/security/rotations',
      payload,
    );
    return response.data.rotation;
  },

  listMigrationPlans: async (): Promise<MigrationPlanRecord[]> => {
    const response = await apiClient.get<{ plans: MigrationPlanRecord[] }>('/v1/migrations');
    return response.data.plans ?? [];
  },

  createMigrationPlan: async (payload: {
    source_profile: string;
    domain: string;
    database_name: string;
    expected_sha256: string;
    unsupported_count?: number;
  }): Promise<MigrationPlanRecord> => {
    const response = await apiClient.post<{ plan: MigrationPlanRecord }>('/v1/migrations', payload);
    return response.data.plan;
  },

  approveMigrationPlan: async (planId: string, expectedRevision: number): Promise<MigrationPlanRecord> => {
    const response = await apiClient.post<{ plan: MigrationPlanRecord }>(
      `/v1/migrations/${encodeURIComponent(planId)}/approve`,
      { expected_revision: expectedRevision },
    );
    return response.data.plan;
  },

  stageMigrationPlan: async (
    planId: string,
    expectedRevision: number,
    sourceArchivePath: string,
  ): Promise<MigrationPlanRecord> => {
    const response = await apiClient.post<{ plan: MigrationPlanRecord }>(
      `/v1/migrations/${encodeURIComponent(planId)}/stage`,
      { expected_revision: expectedRevision, source_archive_path: sourceArchivePath },
    );
    return response.data.plan;
  },

  cutoverMigrationPlan: async (planId: string, expectedRevision: number): Promise<MigrationPlanRecord> => {
    const response = await apiClient.post<{ plan: MigrationPlanRecord }>(
      `/v1/migrations/${encodeURIComponent(planId)}/cutover`,
      { expected_revision: expectedRevision },
    );
    return response.data.plan;
  },

  rollbackMigrationPlan: async (planId: string, expectedRevision: number): Promise<MigrationPlanRecord> => {
    const response = await apiClient.post<{ plan: MigrationPlanRecord }>(
      `/v1/migrations/${encodeURIComponent(planId)}/rollback`,
      { expected_revision: expectedRevision },
    );
    return response.data.plan;
  },

  getTelemetryHistory: async (
    nodeId: string,
    minutes: number = 60,
    bucketSecs: number = 60,
  ): Promise<MetricHistoryPoint[]> => {
    const response = await apiClient.get<{ points: MetricHistoryPoint[] }>('/v1/telemetry/history', {
      params: { node_id: nodeId, minutes, bucket_secs: bucketSecs },
    });
    return response.data.points ?? [];
  },

  getResourceBreakdown: async (kind: ResourceScopeKind = 'container'): Promise<ResourceSampleRecord[]> => {
    const response = await apiClient.get<{ resources: ResourceSampleRecord[] }>('/v1/telemetry/resources', {
      params: { kind },
    });
    return response.data.resources ?? [];
  },

  getResourceHistory: async (
    kind: ResourceScopeKind,
    id: string,
    minutes: number = 60,
  ): Promise<ResourceSampleRecord[]> => {
    const response = await apiClient.get<{ samples: ResourceSampleRecord[] }>(
      `/v1/telemetry/resources/${encodeURIComponent(kind)}/${encodeURIComponent(id)}`,
      { params: { minutes } },
    );
    return response.data.samples ?? [];
  },

  listNetworkChecks: async (): Promise<NetworkCheckRecord[]> => {
    const response = await apiClient.get<{ checks: NetworkCheckRecord[] }>('/v1/telemetry/checks');
    return response.data.checks ?? [];
  },

  createNetworkCheck: async (payload: CreateNetworkCheckRequest): Promise<NetworkCheckRecord> => {
    const response = await apiClient.post<{ check: NetworkCheckRecord }>('/v1/telemetry/checks', payload);
    return response.data.check;
  },

  deleteNetworkCheck: async (id: string): Promise<void> => {
    await apiClient.delete(`/v1/telemetry/checks/${encodeURIComponent(id)}`);
  },

  runNetworkCheck: async (id: string): Promise<RunNetworkCheckResponse> => {
    const response = await apiClient.post<RunNetworkCheckResponse>(
      `/v1/telemetry/checks/${encodeURIComponent(id)}/run`,
      {},
    );
    return response.data;
  },

  listTelemetryIncidents: async (): Promise<TelemetryIncidentRecord[]> => {
    const response = await apiClient.get<{ incidents: TelemetryIncidentRecord[] }>('/v1/telemetry/incidents');
    return response.data.incidents ?? [];
  },

  listConnectors: async (): Promise<NotificationConnectorRecord[]> => {
    const response = await apiClient.get<{ connectors: NotificationConnectorRecord[] }>('/v1/telemetry/connectors');
    return response.data.connectors ?? [];
  },

  createConnector: async (payload: CreateConnectorRequest): Promise<NotificationConnectorRecord> => {
    const response = await apiClient.post<{ connector: NotificationConnectorRecord }>(
      '/v1/telemetry/connectors',
      payload,
    );
    return response.data.connector;
  },

  deleteConnector: async (id: string): Promise<void> => {
    await apiClient.delete(`/v1/telemetry/connectors/${encodeURIComponent(id)}`);
  },

  listConnectorDeliveries: async (): Promise<ConnectorDeliveryRecord[]> => {
    const response = await apiClient.get<{ deliveries: ConnectorDeliveryRecord[] }>(
      '/v1/telemetry/connectors/deliveries',
    );
    return response.data.deliveries ?? [];
  },

  getDiagnosticsBundle: async (): Promise<DiagnosticsBundleResponse> => {
    const response = await apiClient.get<DiagnosticsBundleResponse>('/v1/telemetry/diagnostics');
    return response.data;
  },

  getStatusPageConfig: async (): Promise<StatusPageConfigRecord | null> => {
    const response = await apiClient.get<{ status_page: StatusPageConfigRecord | null }>('/v1/telemetry/status-page');
    return response.data.status_page ?? null;
  },

  updateStatusPageConfig: async (payload: UpdateStatusPageRequest): Promise<StatusPageConfigRecord> => {
    const response = await apiClient.put<{ status_page: StatusPageConfigRecord }>(
      '/v1/telemetry/status-page',
      payload,
    );
    return response.data.status_page;
  },

  getPublicStatusPage: async (slug: string): Promise<PublicStatusPageResponse> => {
    const response = await apiClient.get<PublicStatusPageResponse>(
      `/v1/status/${encodeURIComponent(slug)}`,
    );
    return response.data;
  },

  listBackupDestinations: async (): Promise<BackupDestinationRecord[]> => {
    const response = await apiClient.get<{ destinations: BackupDestinationRecord[] }>(
      '/v1/backups/destinations',
    );
    return response.data.destinations ?? [];
  },

  createBackupDestination: async (
    payload: CreateBackupDestinationRequest,
  ): Promise<BackupDestinationRecord> => {
    const response = await apiClient.post<{ destination: BackupDestinationRecord }>(
      '/v1/backups/destinations',
      payload,
    );
    return response.data.destination;
  },

  deleteBackupDestination: async (id: string): Promise<void> => {
    await apiClient.delete(`/v1/backups/destinations/${encodeURIComponent(id)}`);
  },

  verifyBackupDestination: async (id: string): Promise<BackupDestinationRecord> => {
    const response = await apiClient.post<{ destination: BackupDestinationRecord }>(
      `/v1/backups/destinations/${encodeURIComponent(id)}/verify`,
      {},
    );
    return response.data.destination;
  },

  listResticSnapshots: async (): Promise<ResticSnapshotRecord[]> => {
    const response = await apiClient.get<{ snapshots: ResticSnapshotRecord[] }>(
      '/v1/backups/restic/snapshots',
    );
    return response.data.snapshots ?? [];
  },

  createResticSnapshot: async (
    payload: CreateResticSnapshotRequest,
  ): Promise<ResticSnapshotRecord> => {
    const response = await apiClient.post<{ snapshot: ResticSnapshotRecord }>(
      '/v1/backups/restic/snapshots',
      payload,
    );
    return response.data.snapshot;
  },

  verifyResticSnapshot: async (
    id: string,
  ): Promise<{ snapshot: ResticSnapshotRecord; checksum_ok: boolean }> => {
    const response = await apiClient.post<{ snapshot: ResticSnapshotRecord; checksum_ok: boolean }>(
      `/v1/backups/restic/snapshots/${encodeURIComponent(id)}/verify`,
      {},
    );
    return response.data;
  },

  restoreResticSnapshotCrossDomain: async (
    id: string,
    targetDomain: string,
  ): Promise<{ verification: RestoreVerificationRecord; source_untouched: boolean }> => {
    const response = await apiClient.post<{
      verification: RestoreVerificationRecord;
      source_untouched: boolean;
    }>(`/v1/backups/restic/snapshots/${encodeURIComponent(id)}/restore`, {
      target_domain: targetDomain,
    });
    return response.data;
  },

  getBackupConfidence: async (): Promise<BackupConfidenceSummary> => {
    const response = await apiClient.get<{ confidence: BackupConfidenceSummary }>(
      '/v1/backups/confidence',
    );
    return response.data.confidence;
  },

  getDatabaseSchema: async (databaseId: string): Promise<DatabaseSchemaResponse> => {
    const response = await apiClient.get<DatabaseSchemaResponse>(
      `/v1/databases/${encodeURIComponent(databaseId)}/schema`,
    );
    return response.data;
  },

  runReadonlyDatabaseQuery: async (
    databaseId: string,
    query: string,
  ): Promise<ReadonlyQueryResponse> => {
    const response = await apiClient.post<ReadonlyQueryResponse>(
      `/v1/databases/${encodeURIComponent(databaseId)}/query`,
      { query },
    );
    return response.data;
  },

  listDnssecKeys: async (zoneId: string): Promise<DnssecKeyRecord[]> => {
    const response = await apiClient.get<{ keys: DnssecKeyRecord[] }>(
      `/v1/dns/zones/${encodeURIComponent(zoneId)}/dnssec`,
    );
    return response.data.keys ?? [];
  },

  signDnsZone: async (zoneId: string, algorithm: string = 'ECDSAP256SHA256'): Promise<DnssecKeyRecord> => {
    const response = await apiClient.post<{ key: DnssecKeyRecord }>(
      `/v1/dns/zones/${encodeURIComponent(zoneId)}/dnssec/sign`,
      { algorithm },
    );
    return response.data.key;
  },

  rolloverDnssecKey: async (
    zoneId: string,
    algorithm: string = 'ECDSAP256SHA256',
  ): Promise<DnssecKeyRecord> => {
    const response = await apiClient.post<{ key: DnssecKeyRecord }>(
      `/v1/dns/zones/${encodeURIComponent(zoneId)}/dnssec/rollover`,
      { algorithm },
    );
    return response.data.key;
  },

  listDnsTemplates: async (): Promise<DnsZoneTemplate[]> => {
    const response = await apiClient.get<{ templates: DnsZoneTemplate[] }>('/v1/dns/templates');
    return response.data.templates ?? [];
  },

  createDnsTemplate: async (payload: {
    name: string;
    description?: string;
    records: DnsTemplateRecordSpec[];
  }): Promise<DnsZoneTemplate> => {
    const response = await apiClient.post<{ template: DnsZoneTemplate }>('/v1/dns/templates', payload);
    return response.data.template;
  },

  applyDnsTemplate: async (
    zoneId: string,
    templateId: string,
  ): Promise<{ applied: boolean; records_count: number }> => {
    const response = await apiClient.post<{ applied: boolean; records_count: number }>(
      `/v1/dns/zones/${encodeURIComponent(zoneId)}/apply-template`,
      { template_id: templateId },
    );
    return response.data;
  },

  getMailPolicy: async (domainId: string): Promise<MailSecurityPolicy | null> => {
    const response = await apiClient.get<{ policy: MailSecurityPolicy | null }>(
      `/v1/mail/domains/${encodeURIComponent(domainId)}/policy`,
    );
    return response.data.policy ?? null;
  },

  updateMailPolicy: async (
    domainId: string,
    payload: UpdateMailPolicyRequest,
  ): Promise<MailSecurityPolicy> => {
    const response = await apiClient.put<{ policy: MailSecurityPolicy }>(
      `/v1/mail/domains/${encodeURIComponent(domainId)}/policy`,
      payload,
    );
    return response.data.policy;
  },

  listMailLogs: async (domainId: string): Promise<MailDeliveryLog[]> => {
    const response = await apiClient.get<{ logs: MailDeliveryLog[] }>(
      `/v1/mail/domains/${encodeURIComponent(domainId)}/logs`,
    );
    return response.data.logs ?? [];
  },

  listResellers: async (): Promise<ResellerRecord[]> => {
    const response = await apiClient.get<{ resellers: ResellerRecord[] }>('/v1/admin/resellers');
    return response.data.resellers ?? [];
  },

  createReseller: async (payload: CreateResellerRequest): Promise<ResellerRecord> => {
    const response = await apiClient.post<{ reseller: ResellerRecord }>('/v1/admin/resellers', payload);
    return response.data.reseller;
  },

  deleteReseller: async (id: string): Promise<void> => {
    await apiClient.delete(`/v1/admin/resellers/${encodeURIComponent(id)}`);
  },

  checkResellerQuota: async (
    id: string,
    payload: { sites?: number; databases?: number; disk_gb?: number; bandwidth_gb?: number },
  ): Promise<ResellerQuotaCheckResponse> => {
    const response = await apiClient.post<ResellerQuotaCheckResponse>(
      `/v1/admin/resellers/${encodeURIComponent(id)}/quota-check`,
      payload,
    );
    return response.data;
  },

  // Sprint 30: PHP versions, extensions, PHP-FPM pools, profiler & protected phpMyAdmin
  listPhpVersions: async (): Promise<PhpVersionInfo[]> => {
    const response = await apiClient.get<{ versions: PhpVersionInfo[] }>('/v1/php/versions');
    return response.data.versions ?? [];
  },

  updatePhpExtensions: async (version: string, extensions: string[]): Promise<PhpVersionInfo> => {
    const response = await apiClient.put<{ version: PhpVersionInfo }>(
      `/v1/php/versions/${encodeURIComponent(version)}/extensions`,
      { extensions },
    );
    return response.data.version;
  },

  getSitePhpPool: async (siteId: string): Promise<PhpPoolResponse> => {
    const response = await apiClient.get<PhpPoolResponse>(
      `/v1/websites/${encodeURIComponent(siteId)}/php-pool`,
    );
    return response.data;
  },

  upsertSitePhpPool: async (siteId: string, spec: PhpFpmPoolSpec): Promise<PhpPoolResponse> => {
    const response = await apiClient.put<PhpPoolResponse>(
      `/v1/websites/${encodeURIComponent(siteId)}/php-pool`,
      spec,
    );
    return response.data;
  },

  deleteSitePhpPool: async (siteId: string): Promise<{ deleted: boolean }> => {
    const response = await apiClient.delete<{ deleted: boolean }>(
      `/v1/websites/${encodeURIComponent(siteId)}/php-pool`,
    );
    return response.data;
  },

  renderSitePhpPool: async (siteId: string, spec: PhpFpmPoolSpec): Promise<PhpFpmRenderedConfig> => {
    const response = await apiClient.post<{ rendered: PhpFpmRenderedConfig }>(
      `/v1/websites/${encodeURIComponent(siteId)}/php-pool/render`,
      spec,
    );
    return response.data.rendered;
  },

  getSiteFpmProfiler: async (siteId: string): Promise<FpmProfilerSnapshot> => {
    const response = await apiClient.get<{ profiler: FpmProfilerSnapshot }>(
      `/v1/websites/${encodeURIComponent(siteId)}/php-pool/profiler`,
    );
    return response.data.profiler;
  },

  listPhpMyAdminSessions: async (): Promise<{
    sessions: PhpMyAdminSessionRecord[];
    audit_logs: PhpMyAdminAuditEntry[];
  }> => {
    const response = await apiClient.get<{
      sessions: PhpMyAdminSessionRecord[];
      audit_logs: PhpMyAdminAuditEntry[];
    }>('/v1/databases/phpmyadmin/sessions');
    return {
      sessions: response.data.sessions ?? [],
      audit_logs: response.data.audit_logs ?? [],
    };
  },

  createPhpMyAdminSession: async (
    databaseId: string,
    payload: { allowed_cidr: string; ttl_minutes: number },
  ): Promise<CreatePhpMyAdminSessionResponse> => {
    const response = await apiClient.post<CreatePhpMyAdminSessionResponse>(
      `/v1/databases/${encodeURIComponent(databaseId)}/phpmyadmin/sessions`,
      payload,
    );
    return response.data;
  },

  listMigrationManifests: async (): Promise<MigrationManifestRecord[]> => {
    const response = await apiClient.get<{ manifests: MigrationManifestRecord[] }>(
      '/v1/migrations/manifests',
    );
    return response.data.manifests ?? [];
  },

  importMigrationManifest: async (payload: {
    source_panel: SourcePanelKind;
    manifest: string;
    transport_mode?: MigrationTransportMode;
    fail_on_conflict?: boolean;
  }): Promise<{ plan: unknown; manifest: MigrationManifestRecord }> => {
    const response = await apiClient.post<{ plan: unknown; manifest: MigrationManifestRecord }>(
      '/v1/migrations/import',
      payload,
    );
    return response.data;
  },

  getWhiteLabelProfile: async (resellerId?: string): Promise<WhiteLabelProfile> => {
    const qs = resellerId ? `?reseller_id=${encodeURIComponent(resellerId)}` : '';
    const response = await apiClient.get<{ profile: WhiteLabelProfile }>(`/v1/admin/whitelabel${qs}`);
    return response.data.profile;
  },

  updateWhiteLabelProfile: async (payload: UpdateWhiteLabelRequest): Promise<WhiteLabelProfile> => {
    const response = await apiClient.put<{ profile: WhiteLabelProfile }>('/v1/admin/whitelabel', payload);
    return response.data.profile;
  },

  listSshSessions: async (): Promise<WebSshSessionRecord[]> => {
    const response = await apiClient.get<{ sessions: WebSshSessionRecord[] }>('/v1/admin/ssh/sessions');
    return response.data.sessions ?? [];
  },

  createSshSession: async (payload: {
    target_host: string;
    target_user: string;
    jail_root?: string;
  }): Promise<WebSshSessionRecord> => {
    const response = await apiClient.post<{ session: WebSshSessionRecord }>('/v1/admin/ssh/sessions', payload);
    return response.data.session;
  },

  execSshCommand: async (
    sessionId: string,
    command: string,
  ): Promise<{ audit: SshCommandAuditRecord; output: string }> => {
    const response = await apiClient.post<{ audit: SshCommandAuditRecord; output: string }>(
      `/v1/admin/ssh/sessions/${encodeURIComponent(sessionId)}/exec`,
      { command },
    );
    return response.data;
  },

  closeSshSession: async (sessionId: string): Promise<WebSshSessionRecord> => {
    const response = await apiClient.post<{ session: WebSshSessionRecord }>(
      `/v1/admin/ssh/sessions/${encodeURIComponent(sessionId)}/close`,
      {},
    );
    return response.data.session;
  },

  revokePhpMyAdminSession: async (sessionId: string): Promise<PhpMyAdminSessionRecord> => {
    const response = await apiClient.post<{ session: PhpMyAdminSessionRecord }>(
      `/v1/databases/phpmyadmin/sessions/${encodeURIComponent(sessionId)}/revoke`,
      {},
    );
    return response.data.session;
  },

  listSshAudit: async (sessionId: string): Promise<SshCommandAuditRecord[]> => {
    const response = await apiClient.get<{ commands: SshCommandAuditRecord[] }>(
      `/v1/admin/ssh/sessions/${encodeURIComponent(sessionId)}/audit`,
    );
    return response.data.commands ?? [];
  },

  listSystemdServices: async (): Promise<{
    services: SystemdServiceRecord[];
    audit: SystemdActionAuditRecord[];
  }> => {
    const response = await apiClient.get<{
      services: SystemdServiceRecord[];
      audit: SystemdActionAuditRecord[];
    }>('/v1/admin/systemd/services');
    return response.data;
  },

  runSystemdAction: async (
    unit: string,
    action: 'start' | 'stop' | 'restart' | 'reload',
  ): Promise<{ service: SystemdServiceRecord; audit: SystemdActionAuditRecord }> => {
    const response = await apiClient.post<{
      service: SystemdServiceRecord;
      audit: SystemdActionAuditRecord;
    }>(`/v1/admin/systemd/services/${encodeURIComponent(unit)}/action`, { action });
    return response.data;
  },

  listOsUpdates: async (): Promise<{
    packages: OsUpdatePackageRecord[];
    jobs: OsUpdateJobRecord[];
  }> => {
    const response = await apiClient.get<{
      packages: OsUpdatePackageRecord[];
      jobs: OsUpdateJobRecord[];
    }>('/v1/admin/os-updates');
    return response.data;
  },

  runOsUpdates: async (
    mode: 'dry_run' | 'apply',
    securityOnly: boolean,
  ): Promise<{ job: OsUpdateJobRecord; packages: OsUpdatePackageRecord[] }> => {
    const response = await apiClient.post<{
      job: OsUpdateJobRecord;
      packages: OsUpdatePackageRecord[];
    }>('/v1/admin/os-updates/run', { mode, security_only: securityOnly });
    return response.data;
  },

  exportIac: async (format: 'hcl' | 'json' = 'hcl'): Promise<IacExportResponse> => {
    const response = await apiClient.get<IacExportResponse>(`/v1/admin/iac/export?format=${format}`);
    return response.data;
  },

  planIac: async (format: 'hcl' | 'json', content: string): Promise<IacPlanResponse> => {
    const response = await apiClient.post<IacPlanResponse>('/v1/admin/iac/plan', { format, content });
    return response.data;
  },

  listCarePlans: async (): Promise<CarePlanRecord[]> => {
    const response = await apiClient.get<{ care_plans: CarePlanRecord[] }>('/v1/admin/care-plans');
    return response.data.care_plans ?? [];
  },

  createCarePlan: async (payload: CreateCarePlanRequest): Promise<CarePlanRecord> => {
    const response = await apiClient.post<{ care_plan: CarePlanRecord }>('/v1/admin/care-plans', payload);
    return response.data.care_plan;
  },

  deleteCarePlan: async (id: string): Promise<void> => {
    await apiClient.delete(`/v1/admin/care-plans/${encodeURIComponent(id)}`);
  },

  listMonthlyReports: async (): Promise<MonthlyClientReportRecord[]> => {
    const response = await apiClient.get<{ reports: MonthlyClientReportRecord[] }>('/v1/admin/reports');
    return response.data.reports ?? [];
  },

  generateMonthlyReport: async (payload: {
    care_plan_id?: string | null;
    client_name: string;
    period_month: string;
  }): Promise<MonthlyClientReportRecord> => {
    const response = await apiClient.post<{ report: MonthlyClientReportRecord }>(
      '/v1/admin/reports/generate',
      payload,
    );
    return response.data.report;
  },

  configureMigrationTransport: async (
    planId: string,
    payload: {
      mode: MigrationTransportMode;
      source_host?: string;
      source_port?: number;
      ssh_username?: string;
      ssh_private_key?: string;
      ssh_password?: string;
      exporter_url?: string;
      exporter_token?: string;
      local_source_path?: string;
    },
  ): Promise<MigrationManifestRecord> => {
    const response = await apiClient.post<{ manifest: MigrationManifestRecord }>(
      `/v1/migrations/${encodeURIComponent(planId)}/transport`,
      payload,
    );
    return response.data.manifest;
  },

  runMigrationPreflight: async (planId: string): Promise<MigrationPreflightResponse> => {
    const response = await apiClient.post<MigrationPreflightResponse>(
      `/v1/migrations/${encodeURIComponent(planId)}/preflight`,
    );
    return response.data;
  },

  updateMigrationMappings: async (
    planId: string,
    payload: MigrationMailDnsMapping,
  ): Promise<MigrationManifestRecord> => {
    const response = await apiClient.put<{ manifest: MigrationManifestRecord }>(
      `/v1/migrations/${encodeURIComponent(planId)}/mappings`,
      payload,
    );
    return response.data.manifest;
  },

  runMigrationCutoverControl: async (
    planId: string,
    payload: {
      action: 'lower_ttl' | 'presync' | 'schedule_window' | 'atomic_cutover';
      target_ttl_secs?: number;
      maintenance_window_start?: string;
      maintenance_window_end?: string;
    },
  ): Promise<MigrationManifestRecord> => {
    const response = await apiClient.post<{ manifest: MigrationManifestRecord }>(
      `/v1/migrations/${encodeURIComponent(planId)}/cutover-control`,
      payload,
    );
    return response.data.manifest;
  },

  createMigrationRestorePoint: async (planId: string): Promise<MigrationManifestRecord> => {
    const response = await apiClient.post<{ manifest: MigrationManifestRecord }>(
      `/v1/migrations/${encodeURIComponent(planId)}/restore-point`,
    );
    return response.data.manifest;
  },

  rollbackWholeMigration: async (planId: string): Promise<MigrationManifestRecord> => {
    const response = await apiClient.post<{ manifest: MigrationManifestRecord }>(
      `/v1/migrations/${encodeURIComponent(planId)}/whole-rollback`,
    );
    return response.data.manifest;
  },

  getHaClusterState: async (): Promise<HaClusterStateResponse> => {
    const response = await apiClient.get<HaClusterStateResponse>('/v1/ha/peers');
    return response.data;
  },

  upsertHaPeer: async (payload: {
    name: string;
    endpoint: string;
    role?: 'leader' | 'follower';
    priority?: number;
  }): Promise<HaPeerRecord> => {
    const response = await apiClient.post<{ peer: HaPeerRecord }>('/v1/ha/peers', payload);
    return response.data.peer;
  },

  heartbeatHaPeer: async (peerId: string, healthy: boolean = true): Promise<HaPeerRecord> => {
    const response = await apiClient.post<{ peer: HaPeerRecord }>(
      `/v1/ha/peers/${encodeURIComponent(peerId)}/heartbeat`,
      { healthy },
    );
    return response.data.peer;
  },

  triggerHaFailover: async (payload: {
    target_peer_id: string;
    rehearsal?: boolean;
    fence_previous_leader?: boolean;
    reason?: string;
  }): Promise<{ event: HaFailoverEventRecord; peers: HaPeerRecord[] }> => {
    const response = await apiClient.post<{ event: HaFailoverEventRecord; peers: HaPeerRecord[] }>(
      '/v1/ha/failover',
      payload,
    );
    return response.data;
  },

  getContainerAutoscale: async (
    containerId: string,
  ): Promise<{ policy: ContainerAutoscalePolicy | null; events: ContainerAutoscaleEvent[] }> => {
    const response = await apiClient.get<{
      policy: ContainerAutoscalePolicy | null;
      events: ContainerAutoscaleEvent[];
    }>(`/v1/containers/${encodeURIComponent(containerId)}/autoscale`);
    return response.data;
  },

  upsertContainerAutoscale: async (
    containerId: string,
    payload: {
      min_replicas: number;
      max_replicas: number;
      target_cpu_pct: number;
      target_mem_pct: number;
      cooldown_secs?: number;
      enabled?: boolean;
    },
  ): Promise<ContainerAutoscalePolicy> => {
    const response = await apiClient.put<{ policy: ContainerAutoscalePolicy }>(
      `/v1/containers/${encodeURIComponent(containerId)}/autoscale`,
      payload,
    );
    return response.data.policy;
  },

  evaluateContainerAutoscale: async (
    containerId: string,
    payload: { cpu_pct: number; mem_pct: number },
  ): Promise<{ policy: ContainerAutoscalePolicy; event: ContainerAutoscaleEvent }> => {
    const response = await apiClient.post<{
      policy: ContainerAutoscalePolicy;
      event: ContainerAutoscaleEvent;
    }>(`/v1/containers/${encodeURIComponent(containerId)}/autoscale/evaluate`, payload);
    return response.data;
  },

  // Sprint 31: Git-native CI/CD, previews, deploy windows, two-person approvals & OIDC artifacts
  listCicdTargets: async (): Promise<CicdGitTargetRecord[]> => {
    const response = await apiClient.get<{ targets: CicdGitTargetRecord[] }>('/v1/cicd/targets');
    return response.data.targets ?? [];
  },

  createCicdTarget: async (payload: CreateCicdGitTargetRequest): Promise<CicdGitTargetRecord> => {
    const response = await apiClient.post<{ target: CicdGitTargetRecord }>('/v1/cicd/targets', payload);
    return response.data.target;
  },

  deleteCicdTarget: async (targetId: string): Promise<{ deleted: boolean }> => {
    const response = await apiClient.delete<{ deleted: boolean }>(
      `/v1/cicd/targets/${encodeURIComponent(targetId)}`,
    );
    return response.data;
  },

  listCicdBuilds: async (targetId?: string): Promise<CicdBuildRecord[]> => {
    const qs = targetId ? `?target_id=${encodeURIComponent(targetId)}` : '';
    const response = await apiClient.get<{ builds: CicdBuildRecord[] }>(`/v1/cicd/builds${qs}`);
    return response.data.builds ?? [];
  },

  listCicdEligibleNodes: async (): Promise<{ node_id: string; name: string }[]> => {
    const response = await apiClient.get<{ nodes: { node_id: string; name: string }[] }>('/v1/cicd/eligible-nodes');
    return response.data.nodes ?? [];
  },

  bindCicdWebhookNode: async (targetId: string, nodeId: string): Promise<{ target_id: string; node_id: string }> => {
    const response = await apiClient.post<{ target_id: string; node_id: string }>(
      `/v1/cicd/targets/${encodeURIComponent(targetId)}/webhook-binding`,
      { node_id: nodeId },
    );
    return response.data;
  },

  triggerCicdBuild: async (
    targetId: string,
    payload: {
      commit_sha: string;
      branch?: string;
      build_system?: CicdBuildSystem;
      language?: CicdBuildLanguage;
      fail_phase?: string;
    },
  ): Promise<CicdBuildRecord | { job_id: string; request_id: string; execution_mode: 'host' }> => {
    const response = await apiClient.post<{ build: CicdBuildRecord } | {
      job_id: string; request_id: string; execution_mode: 'host';
    }>(
      `/v1/cicd/targets/${encodeURIComponent(targetId)}/builds`,
      payload,
    );
    return 'build' in response.data ? response.data.build : response.data;
  },

  listCicdPreviews: async (): Promise<CicdPreviewRecord[]> => {
    const response = await apiClient.get<{ previews: CicdPreviewRecord[] }>('/v1/cicd/previews');
    return response.data.previews ?? [];
  },

  createCicdPreview: async (payload: {
    target_id: string;
    build_id: string;
    pr_number?: number;
    ttl_hours?: number;
  }): Promise<CicdPreviewRecord> => {
    const response = await apiClient.post<{ preview: CicdPreviewRecord }>('/v1/cicd/previews', payload);
    return response.data.preview;
  },

  cleanupCicdPreview: async (previewId: string): Promise<CicdPreviewRecord> => {
    const response = await apiClient.delete<{ preview: CicdPreviewRecord }>(
      `/v1/cicd/previews/${encodeURIComponent(previewId)}`,
    );
    return response.data.preview;
  },

  cleanupExpiredCicdPreviews: async (): Promise<{ cleaned_up: number }> => {
    const response = await apiClient.post<{ cleaned_up: number }>('/v1/cicd/previews/cleanup', {});
    return response.data;
  },

  listCicdWindows: async (): Promise<CicdDeployWindowRecord[]> => {
    const response = await apiClient.get<{ windows: CicdDeployWindowRecord[] }>('/v1/cicd/windows');
    return response.data.windows ?? [];
  },

  createCicdWindow: async (payload: {
    target_id?: string;
    name: string;
    environment: CicdEnvironment;
    window_start: string;
    window_end: string;
    enabled?: boolean;
  }): Promise<CicdDeployWindowRecord> => {
    const response = await apiClient.post<{ window: CicdDeployWindowRecord }>('/v1/cicd/windows', payload);
    return response.data.window;
  },

  deleteCicdWindow: async (windowId: string): Promise<{ deleted: boolean }> => {
    const response = await apiClient.delete<{ deleted: boolean }>(
      `/v1/cicd/windows/${encodeURIComponent(windowId)}`,
    );
    return response.data;
  },

  listCicdPromotions: async (): Promise<CicdPromotionRecord[]> => {
    const response = await apiClient.get<{ promotions: CicdPromotionRecord[] }>('/v1/cicd/promotions');
    return response.data.promotions ?? [];
  },

  requestCicdPromotion: async (payload: {
    target_id: string;
    build_id: string;
    preview_id?: string;
    target_environment: CicdEnvironment;
    window_id?: string;
    requested_by?: string;
  }): Promise<CicdPromotionRecord> => {
    const response = await apiClient.post<{ promotion: CicdPromotionRecord }>('/v1/cicd/promotions', payload);
    return response.data.promotion;
  },

  approveCicdPromotion: async (promotionId: string, approver?: string): Promise<CicdPromotionRecord> => {
    const response = await apiClient.post<{ promotion: CicdPromotionRecord }>(
      `/v1/cicd/promotions/${encodeURIComponent(promotionId)}/approve`,
      approver ? { approver } : {},
    );
    return response.data.promotion;
  },

  rejectCicdPromotion: async (
    promotionId: string,
    payload?: { reviewer?: string; reason?: string },
  ): Promise<CicdPromotionRecord> => {
    const response = await apiClient.post<{ promotion: CicdPromotionRecord }>(
      `/v1/cicd/promotions/${encodeURIComponent(promotionId)}/reject`,
      payload ?? {},
    );
    return response.data.promotion;
  },

  listCicdOidcBindings: async (): Promise<CicdOidcBindingRecord[]> => {
    const response = await apiClient.get<{ bindings: CicdOidcBindingRecord[] }>('/v1/cicd/oidc/bindings');
    return response.data.bindings ?? [];
  },

  createCicdOidcBinding: async (payload: {
    target_id?: string;
    repo: string;
    branch: string;
    oidc_subject: string;
    issuer?: string;
  }): Promise<CicdOidcBindingRecord> => {
    const response = await apiClient.post<{ binding: CicdOidcBindingRecord }>(
      '/v1/cicd/oidc/bindings',
      payload,
    );
    return response.data.binding;
  },

  deleteCicdOidcBinding: async (bindingId: string): Promise<{ deleted: boolean }> => {
    const response = await apiClient.delete<{ deleted: boolean }>(
      `/v1/cicd/oidc/bindings/${encodeURIComponent(bindingId)}`,
    );
    return response.data;
  },

  listCicdOidcArtifacts: async (): Promise<CicdArtifactRecord[]> => {
    const response = await apiClient.get<{ artifacts: CicdArtifactRecord[] }>('/v1/cicd/oidc/artifacts');
    return response.data.artifacts ?? [];
  },

  registerCicdOidcArtifact: async (payload: {
    repo: string;
    branch: string;
    oidc_subject: string;
    artifact_name: string;
    digest: string;
    workflow_run_id: string;
  }): Promise<CicdArtifactRecord> => {
    const response = await apiClient.post<{ artifact: CicdArtifactRecord }>(
      '/v1/cicd/oidc/artifacts',
      payload,
    );
    return response.data.artifact;
  },

  // Sprint 32: OS Disk Quotas, Bandwidth Shaping, Edge Image Optimization & AppArmor Isolation
  getSiteDiskQuota: async (siteId: string): Promise<DiskQuotaResponse> => {
    const response = await apiClient.get<DiskQuotaResponse>(
      `/v1/websites/${encodeURIComponent(siteId)}/disk-quota`,
    );
    return response.data;
  },

  upsertSiteDiskQuota: async (
    siteId: string,
    payload: DiskQuotaSpec,
  ): Promise<DiskQuotaResponse> => {
    const response = await apiClient.put<DiskQuotaResponse>(
      `/v1/websites/${encodeURIComponent(siteId)}/disk-quota`,
      payload,
    );
    return response.data;
  },

  deleteSiteDiskQuota: async (siteId: string): Promise<void> => {
    await apiClient.delete(`/v1/websites/${encodeURIComponent(siteId)}/disk-quota`);
  },

  checkSiteDiskWrite: async (
    siteId: string,
    payload: { write_mb: number; inodes_delta?: number; commit?: boolean },
  ): Promise<DiskWriteCheckResult> => {
    const response = await apiClient.post<DiskWriteCheckResult>(
      `/v1/websites/${encodeURIComponent(siteId)}/disk-quota/write-check`,
      payload,
    );
    return response.data;
  },

  getSiteBandwidthLimit: async (siteId: string): Promise<BandwidthLimitResponse> => {
    const response = await apiClient.get<BandwidthLimitResponse>(
      `/v1/websites/${encodeURIComponent(siteId)}/bandwidth-limit`,
    );
    return response.data;
  },

  upsertSiteBandwidthLimit: async (
    siteId: string,
    payload: BandwidthLimitSpec,
  ): Promise<BandwidthLimitResponse> => {
    const response = await apiClient.put<BandwidthLimitResponse>(
      `/v1/websites/${encodeURIComponent(siteId)}/bandwidth-limit`,
      payload,
    );
    return response.data;
  },

  deleteSiteBandwidthLimit: async (siteId: string): Promise<void> => {
    await apiClient.delete(`/v1/websites/${encodeURIComponent(siteId)}/bandwidth-limit`);
  },

  checkSiteBandwidthCap: async (
    siteId: string,
    payload: { transfer_gb: number; commit?: boolean },
  ): Promise<BandwidthCheckResult> => {
    const response = await apiClient.post<BandwidthCheckResult>(
      `/v1/websites/${encodeURIComponent(siteId)}/bandwidth-limit/check`,
      payload,
    );
    return response.data;
  },

  getSiteEdgeOptimization: async (siteId: string): Promise<EdgeOptimizationResponse> => {
    const response = await apiClient.get<EdgeOptimizationResponse>(
      `/v1/websites/${encodeURIComponent(siteId)}/edge-optimization`,
    );
    return response.data;
  },

  upsertSiteEdgeOptimization: async (
    siteId: string,
    payload: EdgeOptimizationSpec,
  ): Promise<EdgeOptimizationResponse> => {
    const response = await apiClient.put<EdgeOptimizationResponse>(
      `/v1/websites/${encodeURIComponent(siteId)}/edge-optimization`,
      payload,
    );
    return response.data;
  },

  previewSiteEdgeOptimization: async (
    siteId: string,
    acceptHeader: string = 'image/avif,image/webp,image/*',
    acceptEncoding: string = 'gzip, deflate, br',
  ): Promise<EdgeOptimizationPreviewResult> => {
    const response = await apiClient.get<EdgeOptimizationPreviewResult>(
      `/v1/websites/${encodeURIComponent(siteId)}/edge-optimization/preview`,
      {
        headers: {
          Accept: acceptHeader,
          'Accept-Encoding': acceptEncoding,
        },
      },
    );
    return response.data;
  },

  getTenantIsolationProfile: async (): Promise<TenantIsolationResponse> => {
    const response = await apiClient.get<TenantIsolationResponse>(
      '/v1/security/isolation/profile',
    );
    return response.data;
  },

  upsertTenantIsolationProfile: async (
    payload: TenantIsolationSpec,
  ): Promise<TenantIsolationResponse> => {
    const response = await apiClient.put<TenantIsolationResponse>(
      '/v1/security/isolation/profile',
      payload,
    );
    return response.data;
  },

  verifyIsolationAccess: async (payload: {
    target_path: string;
    target_tenant_id?: string;
  }): Promise<IsolationAccessVerifyResult> => {
    const response = await apiClient.post<IsolationAccessVerifyResult>(
      '/v1/security/isolation/verify-access',
      payload,
    );
    return response.data;
  },

  listPlacementProfiles: async (): Promise<PlacementCandidate[]> => {
    const response = await apiClient.get<{ candidates: PlacementCandidate[] }>(
      '/v1/nodes/placement/profiles',
    );
    return response.data.candidates;
  },

  upsertNodeCapacity: async (
    nodeId: string,
    payload: {
      cpu_cores: number;
      cpu_used_pct: number;
      ram_total_mb: number;
      ram_used_mb: number;
      disk_total_gb: number;
      disk_used_gb: number;
      site_count?: number;
      region?: string;
    },
  ): Promise<NodeCapacityProfile> => {
    const response = await apiClient.put<{ profile: NodeCapacityProfile }>(
      `/v1/nodes/${encodeURIComponent(nodeId)}/capacity`,
      payload,
    );
    return response.data.profile;
  },

  recommendNodePlacement: async (
    weights?: Partial<PlacementWeights> & { exclude_node_id?: string },
  ): Promise<PlacementRecommendResponse> => {
    const response = await apiClient.post<PlacementRecommendResponse>(
      '/v1/nodes/placement/recommend',
      weights ?? {},
    );
    return response.data;
  },

  listWorkloadPlacements: async (): Promise<WorkloadPlacementRecord[]> => {
    const response = await apiClient.get<{ placements: WorkloadPlacementRecord[] }>(
      '/v1/mobility/placements',
    );
    return response.data.placements;
  },

  listWorkloadTransfers: async (): Promise<WorkloadTransferRecord[]> => {
    const response = await apiClient.get<{ transfers: WorkloadTransferRecord[] }>(
      '/v1/mobility/transfers',
    );
    return response.data.transfers;
  },

  executeWorkloadTransfer: async (payload: {
    site_id: string;
    target_node_id: string;
    mode: 'move' | 'copy';
    target_domain?: string;
    inject_checksum_mismatch?: boolean;
    inject_failure_step?: string;
  }): Promise<WorkloadTransferResponse> => {
    const response = await apiClient.post<WorkloadTransferResponse>(
      '/v1/mobility/transfers',
      payload,
      { validateStatus: (status) => (status >= 200 && status < 300) || status === 422 },
    );
    return response.data;
  },

  atomicProvisionSiteAndDb: async (payload: {
    domain: string;
    node_id?: string;
    site_kind?: 'static' | 'reverse_proxy';
    document_root?: string;
    upstream_url?: string;
    db_engine: 'postgresql' | 'mariadb';
    db_name: string;
    db_user: string;
    db_password?: string;
    issue_tls?: boolean;
    inject_failure_step?: string;
  }): Promise<AtomicProvisionResponse> => {
    const response = await apiClient.post<AtomicProvisionResponse>(
      '/v1/mobility/atomic-provision',
      payload,
      { validateStatus: (status) => (status >= 200 && status < 300) || status === 422 },
    );
    return response.data;
  },

  listProvisioningTransactions: async (): Promise<ProvisioningTransactionRecord[]> => {
    const response = await apiClient.get<{ transactions: ProvisioningTransactionRecord[] }>(
      '/v1/mobility/transactions',
    );
    return response.data.transactions;
  },

  // Sprint 34: Compose Stacks, GPU Passthrough & Idle Container Sleep/Wake
  listComposeStacks: async (): Promise<ComposeStackRecord[]> => {
    const response = await apiClient.get<{ stacks: ComposeStackRecord[] }>(
      '/v1/containers/compose/stacks',
    );
    return response.data.stacks;
  },

  createComposeStack: async (payload: CreateComposeStackRequest): Promise<ComposeStackRecord> => {
    const response = await apiClient.post<{ stack: ComposeStackRecord }>(
      '/v1/containers/compose/stacks',
      payload,
    );
    return response.data.stack;
  },

  deployComposeStack: async (stackId: string): Promise<ComposeStackRecord> => {
    const response = await apiClient.post<{ stack: ComposeStackRecord }>(
      `/v1/containers/compose/stacks/${encodeURIComponent(stackId)}/deploy`,
    );
    return response.data.stack;
  },

  stopComposeStack: async (stackId: string): Promise<ComposeStackRecord> => {
    const response = await apiClient.post<{ stack: ComposeStackRecord }>(
      `/v1/containers/compose/stacks/${encodeURIComponent(stackId)}/stop`,
    );
    return response.data.stack;
  },

  deleteComposeStack: async (stackId: string): Promise<void> => {
    await apiClient.delete(`/v1/containers/compose/stacks/${encodeURIComponent(stackId)}`);
  },

  listHostGpus: async (): Promise<HostGpuInventoryResponse> => {
    const response = await apiClient.get<HostGpuInventoryResponse>('/v1/containers/gpus');
    return response.data;
  },

  registerHostGpu: async (payload: RegisterHostGpuRequest): Promise<HostGpuRecord> => {
    const response = await apiClient.post<{ gpu: HostGpuRecord }>('/v1/containers/gpus', payload);
    return response.data.gpu;
  },

  listGpuAllocations: async (): Promise<GpuPassthroughRecord[]> => {
    const response = await apiClient.get<{ allocations: GpuPassthroughRecord[] }>(
      '/v1/containers/gpu-allocations',
    );
    return response.data.allocations;
  },

  attachContainerGpuPassthrough: async (
    containerId: string,
    payload: AttachGpuPassthroughRequest,
  ): Promise<GpuPassthroughRecord> => {
    const response = await apiClient.post<{ allocation: GpuPassthroughRecord }>(
      `/v1/containers/${encodeURIComponent(containerId)}/gpu-passthrough`,
      payload,
    );
    return response.data.allocation;
  },

  detachContainerGpuPassthrough: async (containerId: string): Promise<boolean> => {
    const response = await apiClient.delete<{ detached: boolean }>(
      `/v1/containers/${encodeURIComponent(containerId)}/gpu-passthrough`,
    );
    return response.data.detached;
  },

  listSleepPolicies: async (): Promise<ContainerSleepPolicyRecord[]> => {
    const response = await apiClient.get<{ policies: ContainerSleepPolicyRecord[] }>(
      '/v1/containers/sleep-policies',
    );
    return response.data.policies;
  },

  upsertContainerSleepPolicy: async (
    containerId: string,
    payload: UpsertContainerSleepPolicyRequest,
  ): Promise<ContainerSleepPolicyRecord> => {
    const response = await apiClient.put<{ policy: ContainerSleepPolicyRecord }>(
      `/v1/containers/${encodeURIComponent(containerId)}/sleep-policy`,
      payload,
    );
    return response.data.policy;
  },

  checkContainerSleep: async (
    containerId: string,
    inactiveSecs?: number,
  ): Promise<SleepCheckOutcome> => {
    const response = await apiClient.post<SleepCheckOutcome>(
      `/v1/containers/${encodeURIComponent(containerId)}/sleep-check`,
      inactiveSecs !== undefined ? { inactive_secs: inactiveSecs } : {},
    );
    return response.data;
  },

  wakeContainer: async (containerId: string): Promise<ContainerWakeOutcome> => {
    const response = await apiClient.post<ContainerWakeOutcome>(
      `/v1/containers/${encodeURIComponent(containerId)}/wake`,
    );
    return response.data;
  },

  // Sprint 35: WordPress Fleet Operations, Staging Push & Diagnostics
  getWordPressFleet: async (): Promise<WpFleetSummary> => {
    const response = await apiClient.get<{ fleet: WpFleetSummary }>('/v1/wordpress/fleet');
    return response.data.fleet;
  },

  listWordPressExtensions: async (instanceId: string): Promise<WpExtensionRecord[]> => {
    const response = await apiClient.get<{ extensions: WpExtensionRecord[] }>(
      `/v1/wordpress/${instanceId}/extensions`,
    );
    return response.data.extensions;
  },

  upsertWordPressExtension: async (
    instanceId: string,
    payload: {
      kind: WpExtensionKind;
      slug: string;
      name: string;
      version: string;
      latest_version: string;
      active?: boolean;
      auto_update?: boolean;
    },
  ): Promise<WpExtensionRecord> => {
    const response = await apiClient.post<{ extension: WpExtensionRecord }>(
      `/v1/wordpress/${instanceId}/extensions`,
      payload,
    );
    return response.data.extension;
  },

  toggleWordPressExtension: async (
    instanceId: string,
    extId: string,
    payload: { active?: boolean; auto_update?: boolean },
  ): Promise<WpExtensionRecord> => {
    const response = await apiClient.post<{ extension: WpExtensionRecord }>(
      `/v1/wordpress/${instanceId}/extensions/${extId}/toggle`,
      payload,
    );
    return response.data.extension;
  },

  runWordPressAutoUpdate: async (
    instanceId: string,
    injectFatalSlug?: string,
  ): Promise<{ run: WpAutoUpdateRunRecord; extensions: WpExtensionRecord[] }> => {
    const response = await apiClient.post<{
      run: WpAutoUpdateRunRecord;
      extensions: WpExtensionRecord[];
    }>(`/v1/wordpress/${instanceId}/auto-update`, {
      inject_fatal_slug: injectFatalSlug || undefined,
    });
    return response.data;
  },

  listWordPressStagingClones: async (instanceId: string): Promise<WpStagingCloneRecord[]> => {
    const response = await apiClient.get<{ clones: WpStagingCloneRecord[] }>(
      `/v1/wordpress/${instanceId}/staging`,
    );
    return response.data.clones;
  },

  createWordPressStagingClone: async (
    instanceId: string,
    stagingDomain?: string,
  ): Promise<WpStagingCloneRecord> => {
    const response = await apiClient.post<{ clone: WpStagingCloneRecord }>(
      `/v1/wordpress/${instanceId}/staging`,
      { staging_domain: stagingDomain || undefined },
    );
    return response.data.clone;
  },

  pushWordPressStagingToProd: async (
    instanceId: string,
    cloneId: string,
    payload: { push_files: boolean; push_db: boolean; push_plugins: boolean },
  ): Promise<WpStagingCloneRecord> => {
    const response = await apiClient.post<{ clone: WpStagingCloneRecord }>(
      `/v1/wordpress/${instanceId}/staging/${cloneId}/push`,
      payload,
    );
    return response.data.clone;
  },

  urlRewriteWordPressRestore: async (
    instanceId: string,
    payload: { old_url: string; new_url: string },
  ): Promise<{ rewrite: WpUrlRewriteRecord; instance: unknown }> => {
    const response = await apiClient.post<{ rewrite: WpUrlRewriteRecord; instance: unknown }>(
      `/v1/wordpress/${instanceId}/url-rewrite`,
      payload,
    );
    return response.data;
  },

  listWordPressCveScans: async (instanceId: string): Promise<WpCveScanRecord[]> => {
    const response = await apiClient.get<{ scans: WpCveScanRecord[] }>(
      `/v1/wordpress/${instanceId}/cve-scan`,
    );
    return response.data.scans;
  },

  runWordPressCveScan: async (instanceId: string): Promise<WpCveScanRecord> => {
    const response = await apiClient.post<{ scan: WpCveScanRecord }>(
      `/v1/wordpress/${instanceId}/cve-scan`,
    );
    return response.data.scan;
  },

  verifyAndRepairWordPressChecksums: async (
    instanceId: string,
    payload?: { mismatched_files?: string[]; repair?: boolean },
  ): Promise<WpChecksumRepairRecord> => {
    const response = await apiClient.post<{ repair: WpChecksumRepairRecord }>(
      `/v1/wordpress/${instanceId}/checksum-repair`,
      payload ?? {},
    );
    return response.data.repair;
  },

  getWordPressConfig: async (instanceId: string): Promise<WpInstanceConfigRecord> => {
    const response = await apiClient.get<{ config: WpInstanceConfigRecord }>(
      `/v1/wordpress/${instanceId}/config`,
    );
    return response.data.config;
  },

  toggleWordPressRedisCache: async (
    instanceId: string,
    enabled: boolean,
  ): Promise<WpInstanceConfigRecord> => {
    const response = await apiClient.put<{ config: WpInstanceConfigRecord }>(
      `/v1/wordpress/${instanceId}/redis-cache`,
      { enabled },
    );
    return response.data.config;
  },

  applyWordPressHardening: async (
    instanceId: string,
    payload: {
      disable_xmlrpc: boolean;
      disallow_file_edit: boolean;
      force_ssl_admin: boolean;
      table_prefix_randomized: boolean;
    },
  ): Promise<WpInstanceConfigRecord> => {
    const response = await apiClient.put<{ config: WpInstanceConfigRecord }>(
      `/v1/wordpress/${instanceId}/hardening`,
      payload,
    );
    return response.data.config;
  },

  // Sprint 36: Tamper-Evident Audit, Supply-Chain Provenance, CSP & AGPL Compliance
  listAuditHashChain: async (limit = 50): Promise<AuditHashChainEntry[]> => {
    const response = await apiClient.get<{ entries: AuditHashChainEntry[] }>(
      `/v1/security/audit-chain?limit=${limit}`,
    );
    return response.data.entries;
  },

  appendAuditHashChain: async (payload: {
    actor: string;
    action: string;
    resource: string;
    detail?: string;
  }): Promise<AuditHashChainEntry> => {
    const response = await apiClient.post<{ entry: AuditHashChainEntry }>(
      '/v1/security/audit-chain',
      payload,
    );
    return response.data.entry;
  },

  verifyAuditHashChain: async (): Promise<AuditChainVerifyResult> => {
    const response = await apiClient.post<AuditChainVerifyResult>(
      '/v1/security/audit-chain/verify',
    );
    return response.data;
  },

  getAuditExportConfig: async (): Promise<AuditExportConfigView | null> => {
    const response = await apiClient.get<{ config: AuditExportConfigView | null }>(
      '/v1/security/audit-chain/export-config',
    );
    return response.data.config;
  },

  upsertAuditExportConfig: async (payload: {
    worm_bucket: string;
    worm_retention_days: number;
    syslog_endpoint: string;
    syslog_format: string;
    syslog_auth_token?: string;
    enabled: boolean;
  }): Promise<AuditExportConfigView> => {
    const response = await apiClient.put<{ config: AuditExportConfigView }>(
      '/v1/security/audit-chain/export-config',
      payload,
    );
    return response.data.config;
  },

  exportAuditHashChain: async (): Promise<AuditExportBatchResult> => {
    const response = await apiClient.post<AuditExportBatchResult>(
      '/v1/security/audit-chain/export',
    );
    return response.data;
  },

  getSiteCspPolicy: async (siteId: string): Promise<SiteCspPolicyResponse> => {
    const response = await apiClient.get<SiteCspPolicyResponse>(
      `/v1/websites/${siteId}/csp`,
    );
    return response.data;
  },

  upsertSiteCspPolicy: async (
    siteId: string,
    payload: {
      default_src: string;
      script_src: string;
      style_src: string;
      img_src: string;
      connect_src: string;
      report_only: boolean;
      report_uri: string;
    },
  ): Promise<SiteCspPolicyResponse> => {
    const response = await apiClient.put<SiteCspPolicyResponse>(
      `/v1/websites/${siteId}/csp`,
      payload,
    );
    return response.data;
  },

  deleteSiteCspPolicy: async (siteId: string): Promise<{ deleted: boolean }> => {
    const response = await apiClient.delete<{ deleted: boolean }>(
      `/v1/websites/${siteId}/csp`,
    );
    return response.data;
  },

  listSiteCspReports: async (siteId: string, limit = 50): Promise<SiteCspReportRecord[]> => {
    const response = await apiClient.get<{ reports: SiteCspReportRecord[] }>(
      `/v1/websites/${siteId}/csp/report?limit=${limit}`,
    );
    return response.data.reports;
  },

  ingestSiteCspReport: async (
    siteId: string,
    payload: {
      document_uri: string;
      violated_directive: string;
      effective_directive?: string;
      blocked_uri: string;
      source_file?: string;
      line_number?: number;
    },
  ): Promise<SiteCspReportRecord> => {
    const response = await apiClient.post<{ report: SiteCspReportRecord }>(
      `/v1/websites/${siteId}/csp/report`,
      payload,
    );
    return response.data.report;
  },

  listReleaseProvenances: async (): Promise<ReleaseProvenanceRecord[]> => {
    const response = await apiClient.get<{ provenances: ReleaseProvenanceRecord[] }>(
      '/v1/security/provenance',
    );
    return response.data.provenances;
  },

  registerReleaseProvenance: async (payload: {
    version: string;
    artifact_sha256: string;
    slsa_level: number;
    cosign_signature: string;
    builder_id: string;
  }): Promise<ReleaseProvenanceRecord> => {
    const response = await apiClient.post<{ provenance: ReleaseProvenanceRecord }>(
      '/v1/security/provenance',
      payload,
    );
    return response.data.provenance;
  },

  preflightReleaseProvenance: async (payload: {
    version: string;
    artifact_sha256: string;
    min_slsa_level?: number;
  }): Promise<ProvenancePreflightOutcome> => {
    const response = await apiClient.post<ProvenancePreflightOutcome>(
      '/v1/security/provenance/preflight',
      payload,
      {
        validateStatus: (status) =>
          (status >= 200 && status < 300) || status === 403 || status === 422,
      },
    );
    return response.data;
  },

  listAgplBundles: async (): Promise<AgplComplianceBundleRecord[]> => {
    const response = await apiClient.get<{ bundles: AgplComplianceBundleRecord[] }>(
      '/v1/compliance/agpl-bundle',
    );
    return response.data.bundles;
  },

  generateAgplBundle: async (payload?: {
    release_version?: string;
    source_tarball_url?: string;
    source_tarball_sha256?: string;
    dependencies?: AgplDependencyNotice[];
  }): Promise<AgplComplianceBundleRecord> => {
    const response = await apiClient.post<{ bundle: AgplComplianceBundleRecord }>(
      '/v1/compliance/agpl-bundle/generate',
      payload || {},
    );
    return response.data.bundle;
  },

  getAgplBundle: async (bundleId: string): Promise<AgplComplianceBundleRecord> => {
    const response = await apiClient.get<{ bundle: AgplComplianceBundleRecord }>(
      `/v1/compliance/agpl-bundle/${bundleId}`,
    );
    return response.data.bundle;
  },

  // Sprint 37: CloudPanel Discovery/Import, Deterministic Dry-Run Diff & Zero-Downtime Cutover
  listCloudPanelImports: async (): Promise<CloudPanelImportRecord[]> => {
    const response = await apiClient.get<{ imports: CloudPanelImportRecord[] }>(
      '/v1/migrations/cloudpanel/imports',
    );
    return response.data.imports;
  },

  discoverCloudPanelSource: async (
    payload: CloudPanelSourcePayload,
  ): Promise<CloudPanelDiscoveryResult> => {
    const response = await apiClient.post<{ discovery: CloudPanelDiscoveryResult }>(
      '/v1/migrations/cloudpanel/discover',
      payload,
    );
    return response.data.discovery;
  },

  dryRunCloudPanelSource: async (
    payload: CloudPanelSourcePayload,
  ): Promise<{ discovery: CloudPanelDiscoveryResult; diff: CloudPanelDryRunDiff }> => {
    const response = await apiClient.post<{
      discovery: CloudPanelDiscoveryResult;
      diff: CloudPanelDryRunDiff;
    }>('/v1/migrations/cloudpanel/dry-run', payload);
    return response.data;
  },

  importCloudPanelSource: async (
    payload: CloudPanelSourcePayload,
  ): Promise<{ plan: { plan_id: string }; import: CloudPanelImportRecord; diff: CloudPanelDryRunDiff }> => {
    const response = await apiClient.post<{
      plan: { plan_id: string };
      import: CloudPanelImportRecord;
      diff: CloudPanelDryRunDiff;
    }>('/v1/migrations/cloudpanel/import', payload);
    return response.data;
  },

  dryRunCloudPanelImport: async (
    importId: string,
  ): Promise<{ import: CloudPanelImportRecord; diff: CloudPanelDryRunDiff }> => {
    const response = await apiClient.post<{
      import: CloudPanelImportRecord;
      diff: CloudPanelDryRunDiff;
    }>(`/v1/migrations/cloudpanel/imports/${importId}/dry-run`, {});
    return response.data;
  },

  cutoverCloudPanelImport: async (
    importId: string,
    payload: CloudPanelCutoverPayload,
  ): Promise<{ import: CloudPanelImportRecord; cutover: CloudPanelCutoverRecord }> => {
    const response = await apiClient.post<{
      import: CloudPanelImportRecord;
      cutover: CloudPanelCutoverRecord;
    }>(`/v1/migrations/cloudpanel/imports/${importId}/cutover`, payload);
    return response.data;
  },

  listCloudPanelCutovers: async (importId: string): Promise<CloudPanelCutoverRecord[]> => {
    const response = await apiClient.get<{ cutovers: CloudPanelCutoverRecord[] }>(
      `/v1/migrations/cloudpanel/imports/${importId}/cutovers`,
    );
    return response.data.cutovers;
  },

  // Sprint 38: OpenTelemetry OTLP, Prometheus Federation & Live Network Telemetry
  ingestNetworkTraffic: async (payload: {
    scope_kind: NetworkTrafficScopeKind;
    scope_name: string;
    node_id?: string | null;
    rx_bytes: number;
    tx_bytes: number;
    rx_kbps: number;
    tx_kbps: number;
    active_conns: number;
  }): Promise<NetworkTrafficSample> => {
    const response = await apiClient.post<{ sample: NetworkTrafficSample }>(
      '/v1/telemetry/network/ingest',
      payload,
    );
    return response.data.sample;
  },

  streamNetworkTraffic: async (params?: {
    since_seq?: number;
    scope_kind?: NetworkTrafficScopeKind;
    scope_name?: string;
    limit?: number;
  }): Promise<NetworkTrafficStreamResponse> => {
    const response = await apiClient.get<NetworkTrafficStreamResponse>(
      '/v1/telemetry/network/stream',
      { params },
    );
    return response.data;
  },

  getPrometheusFederationConfig: async (): Promise<PrometheusFederationConfig> => {
    const response = await apiClient.get<{ config: PrometheusFederationConfig }>(
      '/v1/metrics/prometheus/config',
    );
    return response.data.config;
  },

  updatePrometheusFederationConfig: async (payload: {
    enabled: boolean;
    scrape_token?: string;
    cluster: string;
    region: string;
    env: string;
    extra_labels?: Record<string, string>;
  }): Promise<PrometheusFederationConfig> => {
    const response = await apiClient.put<{ config: PrometheusFederationConfig }>(
      '/v1/metrics/prometheus/config',
      payload,
    );
    return response.data.config;
  },

  getOtelConfig: async (): Promise<OtelExportConfig> => {
    const response = await apiClient.get<{ config: OtelExportConfig }>(
      '/v1/telemetry/otel/config',
    );
    return response.data.config;
  },

  updateOtelConfig: async (payload: {
    endpoint_url: string;
    protocol: OtelProtocol;
    sample_rate: number;
    enabled: boolean;
    service_name?: string;
    headers?: Record<string, string>;
  }): Promise<OtelExportConfig> => {
    const response = await apiClient.put<{ config: OtelExportConfig }>(
      '/v1/telemetry/otel/config',
      payload,
    );
    return response.data.config;
  },

  listOtelSpans: async (params?: {
    trace_id?: string;
    limit?: number;
  }): Promise<OtelSpanRecord[]> => {
    const response = await apiClient.get<{ spans: OtelSpanRecord[] }>(
      '/v1/telemetry/otel/spans',
      { params },
    );
    return response.data.spans;
  },

  propagateOtelJob: async (payload: {
    job_kind: string;
    node_id?: string;
    traceparent?: string;
    attributes?: Record<string, string>;
  }): Promise<PropagateOtelJobResponse> => {
    const response = await apiClient.post<PropagateOtelJobResponse>(
      '/v1/telemetry/otel/propagate-job',
      payload,
    );
    return response.data;
  },

  // Sprint 39: OpenAPI 3.1 contract, drift check, typed SDKs & Terraform provider
  getOpenApiSpec: async (): Promise<Record<string, unknown>> => {
    const response = await apiClient.get<Record<string, unknown>>('/v1/openapi.json');
    return response.data;
  },

  runContractDriftCheck: async (): Promise<DriftCheckReport> => {
    const response = await apiClient.post<DriftCheckReport>('/v1/contracts/drift-check', {});
    return response.data;
  },

  getContractsSdks: async (): Promise<SdksMetadataResponse> => {
    const response = await apiClient.get<SdksMetadataResponse>('/v1/contracts/sdks');
    return response.data;
  },

  getTerraformState: async (): Promise<TerraformStateResponse> => {
    const response = await apiClient.get<TerraformStateResponse>('/v1/contracts/terraform/state');
    return response.data;
  },

  planTerraform: async (payload: {
    format: 'hcl' | 'json';
    content: string;
    destroy?: boolean;
  }): Promise<TerraformPlanResult> => {
    const response = await apiClient.post<TerraformPlanResult>(
      '/v1/contracts/terraform/plan',
      payload,
    );
    return response.data;
  },

  applyTerraform: async (payload: {
    format: 'hcl' | 'json';
    content: string;
  }): Promise<TerraformApplyResult> => {
    const response = await apiClient.post<TerraformApplyResult>(
      '/v1/contracts/terraform/apply',
      payload,
    );
    return response.data;
  },

  destroyTerraform: async (payload?: {
    addresses?: string[];
    destroy_all?: boolean;
  }): Promise<TerraformDestroyResult> => {
    const response = await apiClient.post<TerraformDestroyResult>(
      '/v1/contracts/terraform/destroy',
      payload || { destroy_all: true },
    );
    return response.data;
  },

  // Sprint 40: Enterprise GA Qualification, Multi-Region DR Drill & 162-Feature Closure
  getGaStatus: async (): Promise<GaStatusSummary> => {
    const response = await apiClient.get<GaStatusSummary>('/v1/ga/status');
    return response.data;
  },

  runGaSoakBenchmark: async (payload?: {
    tenant_count?: number;
    ops_per_tenant?: number;
    p95_slo_ms?: number;
    p99_slo_ms?: number;
  }): Promise<GaSoakBenchmarkRecord> => {
    const response = await apiClient.post<GaSoakBenchmarkRecord>(
      '/v1/ga/soak-benchmark',
      payload || {},
    );
    return response.data;
  },

  runGaDrDrill: async (payload?: {
    source_region?: string;
    target_region?: string;
    target_node_count?: number;
    backup_manifest_sha256?: string;
  }): Promise<GaDrDrillRecord> => {
    const response = await apiClient.post<GaDrDrillRecord>('/v1/ga/dr-drill', payload || {});
    return response.data;
  },

  runGaSecuritySweep: async (): Promise<GaSecuritySweepRecord> => {
    const response = await apiClient.post<GaSecuritySweepRecord>('/v1/ga/security-sweep');
    return response.data;
  },

  getGaReadinessAudit: async (): Promise<GaReadinessAuditRecord> => {
    const response = await apiClient.get<GaReadinessAuditRecord>('/v1/ga/readiness-audit');
    return response.data;
  },

  recordGaSignoff: async (payload?: { notes?: string }): Promise<GaSignoffRecord> => {
    const response = await apiClient.post<GaSignoffRecord>('/v1/ga/signoff', payload || {});
    return response.data;
  },
};

export * from '../types/admin_ext';
export * from '../types/php_ext';
export * from '../types/cicd_ext';
export * from '../types/limits_ext';
export * from '../types/mobility_ext';
export * from '../types/containers_adv_ext';
export * from '../types/wp_fleet_ext';
export * from '../types/compliance_ext';
export * from './client';
export * from '../types/ha_mig_ext';
export * from '../types/cloudpanel_ext';
export * from '../types/otel_ext';
export * from '../types/contracts_ext';
export * from '../types/ga_ext';
export * from '../types/v3v4';
export { v3v4Api } from './v3v4';

// Sprint 51–90 (v2.1–v4.0) Control-Plane Domain Types

// 1. Geo DNS (geo_dns.rs)
export type GeoDnsFailoverMode = 'weighted_healthy' | 'lowest_latency' | 'primary_with_fallback';

export interface GeoDnsTarget {
  pop_id: string;
  region: string;
  countries: string[];
  endpoint_ip: string;
  weight: number;
  fallback: boolean;
}

export interface GeoDnsPolicy {
  id: string;
  tenant_id: string;
  zone_id: string;
  fqdn: string;
  mode: GeoDnsFailoverMode;
  targets: GeoDnsTarget[];
  failover_threshold_ms: number;
  created_at: string;
  updated_at: string;
}

export interface PopHealthProbe {
  tenant_id: string;
  pop_id: string;
  region: string;
  healthy: boolean;
  latency_ms: number;
  checked_at: string;
}

export interface GeoResolveCandidate {
  pop_id: string;
  region: string;
  endpoint_ip: string;
  weight: number;
  healthy: boolean;
  latency_ms: number | null;
  geo_matched: boolean;
  fallback: boolean;
}

export interface GeoResolveDecision {
  fqdn: string;
  mode: GeoDnsFailoverMode;
  selected_pop_id: string;
  selected_region: string;
  selected_endpoint_ip: string;
  reason: string;
  failover_active: boolean;
  candidates: GeoResolveCandidate[];
}

export interface UpsertGeoPolicyRequest {
  zone_id: string;
  fqdn: string;
  mode: GeoDnsFailoverMode;
  targets: GeoDnsTarget[];
  failover_threshold_ms?: number;
}

export interface RecordPopProbeRequest {
  pop_id: string;
  region: string;
  healthy: boolean;
  latency_ms: number;
}

export interface GeoResolveRequest {
  fqdn: string;
  client_region?: string | null;
  client_country?: string | null;
}

// 2. Zero Trust (zero_trust.rs)
export interface SpiffeWorkloadIdentity {
  id: string;
  tenant_id: string;
  spiffe_id: string;
  trust_domain: string;
  mtls_enforced: boolean;
  cert_serial: string;
  expires_at: string;
  revoked: boolean;
  created_at: string;
}

export interface HardwareAuthPolicy {
  tenant_id: string;
  require_fido2_for_root: boolean;
  require_pkcs11_hsm: boolean;
  allowed_aaguids: string[];
  max_session_ttl_seconds: number;
  updated_at: string;
}

export interface BastionSession {
  id: string;
  tenant_id: string;
  operator_id: string;
  target_node_id: string;
  reason: string;
  ttl_seconds: number;
  hardware_verified: boolean;
  expires_at: string;
  revoked: boolean;
  created_at: string;
}

export interface RegisterSpiffeRequest {
  spiffe_id: string;
  trust_domain: string;
  mtls_enforced?: boolean;
  cert_serial: string;
  ttl_hours?: number;
}

export interface UpsertHardwarePolicyRequest {
  require_fido2_for_root: boolean;
  require_pkcs11_hsm: boolean;
  allowed_aaguids?: string[];
  max_session_ttl_seconds?: number;
}

export interface IssueBastionRequest {
  operator_id: string;
  target_node_id: string;
  reason: string;
  ttl_seconds: number;
  hardware_verified: boolean;
}

// 3. Object Storage (object_storage.rs)
export type ObjectDriver = 'minio' | 'ceph_rgw';
export type ObjectKeyPermission = 'read_only' | 'read_write';

export interface ObjectBucket {
  id: string;
  tenant_id: string;
  name: string;
  driver: ObjectDriver;
  region: string;
  worm_retention_days: number;
  lifecycle_expire_days: number | null;
  replication_target_region: string | null;
  versioning_enabled: boolean;
  created_at: string;
  updated_at: string;
}

export interface ObjectBucketKey {
  id: string;
  bucket_id: string;
  tenant_id: string;
  label: string;
  access_key: string;
  permission: ObjectKeyPermission;
  revoked: boolean;
  created_at: string;
}

export interface CreateBucketRequest {
  name: string;
  driver: ObjectDriver;
  region: string;
  worm_retention_days?: number;
  lifecycle_expire_days?: number | null;
  replication_target_region?: string | null;
  versioning_enabled?: boolean;
}

export interface UpdateLifecycleRequest {
  worm_retention_days: number;
  lifecycle_expire_days?: number | null;
  replication_target_region?: string | null;
}

export interface IssueBucketKeyRequest {
  label: string;
  permission: ObjectKeyPermission;
}

// 4. Compliance Automation (compliance_auto.rs)
export type ComplianceFramework = 'soc2' | 'iso27001' | 'gdpr' | 'hipaa';
export type ControlEvalStatus = 'pass' | 'drift' | 'fail';

export interface ComplianceControlEvaluation {
  id: string;
  tenant_id: string;
  framework: ComplianceFramework;
  control_code: string;
  title: string;
  status: ControlEvalStatus;
  drift_detected: boolean;
  evidence_summary: string;
  evaluated_at: string;
}

export interface ComplianceEvidenceBundle {
  id: string;
  tenant_id: string;
  framework: ComplianceFramework;
  control_count: number;
  passing_count: number;
  drift_count: number;
  bundle_sha256: string;
  manifest_json: string;
  signed_at: string;
}

export interface RecordControlEvalRequest {
  framework: ComplianceFramework;
  control_code: string;
  title: string;
  status: ControlEvalStatus;
  evidence_summary: string;
}

export interface GenerateBundleRequest {
  framework: ComplianceFramework;
}

// 5. Baremetal & Immutable OS (baremetal.rs)
export type OsProvisionFormat = 'cloud_init' | 'ignition';

export interface ImmutableOsProfile {
  id: string;
  tenant_id: string;
  name: string;
  image_uri: string;
  sha256: string;
  provision_format: OsProvisionFormat;
  active_slot: string;
  rollback_slot: string | null;
  created_at: string;
  updated_at: string;
}

export interface BareMetalEnrollRecord {
  id: string;
  tenant_id: string;
  profile_id: string;
  hostname: string;
  mac_address: string;
  rendered_userdata: string;
  enrolled: boolean;
  enrolled_node_id: string | null;
  created_at: string;
  updated_at: string;
}

export interface CreateOsProfileRequest {
  name: string;
  image_uri: string;
  sha256: string;
  provision_format: OsProvisionFormat;
}

export interface GenerateCloudInitRequest {
  profile_id: string;
  hostname: string;
  mac_address: string;
  control_plane_url: string;
}

export interface CompleteEnrollRequest {
  node_id: string;
}

// 6. Sovereign Edge (sovereign_edge.rs)
export type EdgeMeshPopState = 'connected' | 'partitioned_autonomous' | 'resyncing';

export interface SovereignEdgePop {
  id: string;
  tenant_id: string;
  pop_code: string;
  region: string;
  state: EdgeMeshPopState;
  cache_capacity_mb: number;
  autonomous_ttl_seconds: number;
  cached_entries: number;
  pending_mutations: number;
  last_synced_revision: number;
  created_at: string;
  updated_at: string;
}

export interface EdgePartitionResync {
  id: string;
  pop_id: string;
  tenant_id: string;
  replayed_mutations: number;
  conflict_count: number;
  target_revision: number;
  deterministic_digest: string;
  completed_at: string;
}

export interface RegisterSovereignPopRequest {
  pop_code: string;
  region: string;
  cache_capacity_mb: number;
  autonomous_ttl_seconds?: number;
}

export interface PartitionSovereignPopRequest {
  cached_entries: number;
  pending_mutations: number;
}

export interface ResyncSovereignPopRequest {
  target_revision: number;
  conflict_count?: number;
  deterministic_digest: string;
}

// 7. HA Database Clusters (ha_db_clusters.rs)
export type HaDbEngine = 'postgres_patroni' | 'mariadb_galera';
export type HaDbReplicationMode = 'sync' | 'async';

export interface HaDbCluster {
  id: string;
  tenant_id: string;
  name: string;
  engine: HaDbEngine;
  primary_node_id: string;
  wal_archiving_enabled: boolean;
  failover_epoch: number;
  created_at: string;
  updated_at: string;
}

export interface HaDbReplica {
  id: string;
  cluster_id: string;
  tenant_id: string;
  node_id: string;
  region: string;
  replication_mode: HaDbReplicationMode;
  lag_bytes: number;
  promoted: boolean;
  created_at: string;
}

export interface HaDbPitrRestore {
  id: string;
  cluster_id: string;
  tenant_id: string;
  target_timestamp: string;
  restored_cluster_name: string;
  status: string;
  created_at: string;
}

export interface CreateHaDbClusterRequest {
  name: string;
  engine: HaDbEngine;
  primary_node_id: string;
  wal_archiving_enabled?: boolean;
}

export interface AddHaDbReplicaRequest {
  node_id: string;
  region: string;
  replication_mode: HaDbReplicationMode;
}

export interface HaDbFailoverRequest {
  target_replica_id: string;
  expected_epoch: number;
}

export interface HaDbPitrRestoreRequest {
  target_timestamp: string;
  restored_cluster_name: string;
}

// 8. Managed Brokers (brokers.rs)
export type BrokerEngine = 'redis_sentinel' | 'valkey_sentinel' | 'nats_jetstream' | 'rabbitmq_quorum';

export interface ManagedBroker {
  id: string;
  tenant_id: string;
  name: string;
  engine: BrokerEngine;
  sentinel_quorum: number;
  tls_enforced: boolean;
  max_memory_mb: number;
  eviction_alert_pct: number;
  created_at: string;
  updated_at: string;
}

export interface BrokerAclRule {
  id: string;
  broker_id: string;
  tenant_id: string;
  username: string;
  permissions: string;
  revoked: boolean;
  created_at: string;
}

export interface BrokerTelemetrySample {
  id: string;
  broker_id: string;
  tenant_id: string;
  memory_used_pct: number;
  queue_depth: number;
  evictions_per_sec: number;
  eviction_alert_triggered: boolean;
  sampled_at: string;
}

export interface CreateBrokerRequest {
  name: string;
  engine: BrokerEngine;
  sentinel_quorum?: number;
  tls_enforced?: boolean;
  max_memory_mb: number;
  eviction_alert_pct?: number;
}

export interface CreateBrokerAclRequest {
  username: string;
  permissions: string;
}

export interface RecordBrokerTelemetryRequest {
  memory_used_pct: number;
  queue_depth: number;
  evictions_per_sec: number;
}

// 9. Edge Functions & KV (edge_functions.rs)
export type IsolateRuntime = 'wasm' | 'v8_isolate';

export interface EdgeKvNamespace {
  id: string;
  tenant_id: string;
  name: string;
  created_at: string;
}

export interface EdgeKvEntry {
  namespace_id: string;
  tenant_id: string;
  key: string;
  value: string;
  updated_at: string;
}

export interface EdgeFunction {
  id: string;
  tenant_id: string;
  name: string;
  runtime: IsolateRuntime;
  module_sha256: string;
  http_route: string | null;
  cron_schedule: string | null;
  kv_namespace_id: string | null;
  memory_limit_mb: number;
  invocation_count: number;
  last_cold_start_ms: number;
  created_at: string;
  updated_at: string;
}

export interface CreateKvNamespaceRequest {
  name: string;
}

export interface PutKvEntryRequest {
  value: string;
}

export interface DeployEdgeFunctionRequest {
  name: string;
  runtime: IsolateRuntime;
  module_sha256: string;
  http_route?: string | null;
  cron_schedule?: string | null;
  kv_namespace_id?: string | null;
  memory_limit_mb?: number;
}

export interface InvokeEdgeFunctionRequest {
  cold_start_ms: number;
  duration_ms: number;
  status_code?: number;
}

// 10. OCI Registry (oci_registry.rs)
export interface OciRepository {
  id: string;
  tenant_id: string;
  name: string;
  pull_through_upstream: string | null;
  require_cosign: boolean;
  block_critical_cves: boolean;
  created_at: string;
  updated_at: string;
}

export interface OciArtifactManifest {
  id: string;
  repository_id: string;
  tenant_id: string;
  tag: string;
  digest_sha256: string;
  cosign_signed: boolean;
  cosign_key_id: string | null;
  critical_cves: number;
  high_cves: number;
  created_at: string;
}

export interface OciAdmissionDecision {
  allowed: boolean;
  reason: string;
  cosign_verified: boolean;
  critical_cves: number;
}

export interface CreateOciRepoRequest {
  name: string;
  pull_through_upstream?: string | null;
  require_cosign?: boolean;
  block_critical_cves?: boolean;
}

export interface PushOciArtifactRequest {
  tag: string;
  digest_sha256: string;
  cosign_signed: boolean;
  cosign_key_id?: string | null;
  critical_cves?: number;
  high_cves?: number;
}

export interface OciAdmissionCheckRequest {
  digest_sha256: string;
}

// 11. GitOps (gitops.rs)
export interface GitOpsApp {
  id: string;
  tenant_id: string;
  name: string;
  repo_url: string;
  target_revision: string;
  synced_revision: string;
  auto_heal: boolean;
  canary_weight_pct: number;
  max_5xx_rate_pct: number;
  rolled_back: boolean;
  created_at: string;
  updated_at: string;
}

export interface GitOpsReconcileRun {
  id: string;
  app_id: string;
  tenant_id: string;
  drift_detected: boolean;
  auto_healed: boolean;
  observed_5xx_rate_pct: number;
  canary_rolled_back: boolean;
  resulting_canary_weight_pct: number;
  reconciled_at: string;
}

export interface CreateGitOpsAppRequest {
  name: string;
  repo_url: string;
  target_revision: string;
  auto_heal?: boolean;
  canary_weight_pct?: number;
  max_5xx_rate_pct?: number;
}

export interface ReconcileGitOpsRequest {
  observed_revision: string;
  observed_5xx_rate_pct: number;
}

// 12. GPU Inference (gpu_inference.rs)
export type GpuPartitionMode = 'mig' | 'mps' | 'vgpu';
export type InferenceEngine = 'vllm' | 'llama_cpp';

export interface GpuSlice {
  id: string;
  tenant_id: string;
  node_id: string;
  gpu_model: string;
  partition_mode: GpuPartitionMode;
  mig_profile: string | null;
  vram_gb: number;
  compute_units: number;
  allocated_at: string;
}

export interface InferenceEndpoint {
  id: string;
  tenant_id: string;
  slice_id: string;
  name: string;
  engine: InferenceEngine;
  model_id: string;
  openai_compat_path: string;
  max_context_tokens: number;
  prompt_tokens_total: number;
  completion_tokens_total: number;
  total_tokens: number;
  created_at: string;
  updated_at: string;
}

export interface InferenceTokenUsage {
  id: string;
  endpoint_id: string;
  tenant_id: string;
  request_id: string;
  prompt_tokens: number;
  completion_tokens: number;
  total_tokens: number;
  latency_ms: number;
  recorded_at: string;
}

export interface AllocateGpuSliceRequest {
  node_id: string;
  gpu_model: string;
  partition_mode: GpuPartitionMode;
  mig_profile?: string | null;
  vram_gb: number;
  compute_units: number;
}

export interface DeployInferenceEndpointRequest {
  slice_id: string;
  name: string;
  engine: InferenceEngine;
  model_id: string;
  openai_compat_path?: string | null;
  max_context_tokens?: number;
}

export interface MeterInferenceTokensRequest {
  request_id: string;
  prompt_tokens: number;
  completion_tokens: number;
  latency_ms?: number;
}

// 13. Distributed GPU Training (distributed_gpu.rs)
export type InterconnectFabric = 'nvlink' | 'infiniband_rdma' | 'roce_v2';

export interface DistributedTrainJob {
  id: string;
  tenant_id: string;
  name: string;
  nodes_required: number;
  gpus_per_node: number;
  total_gpus: number;
  fabric: InterconnectFabric;
  nccl_topology: string;
  gang_scheduled: boolean;
  s3_checkpoint_uri: string | null;
  checkpoint_step: number;
  status: string;
  created_at: string;
  updated_at: string;
}

export interface SubmitTrainJobRequest {
  name: string;
  nodes_required: number;
  available_nodes?: number | null;
  gpus_per_node: number;
  fabric: InterconnectFabric;
  nccl_topology?: string;
  s3_checkpoint_uri?: string | null;
}

export interface RecordCheckpointRequest {
  step: number;
  s3_checkpoint_uri: string;
}

// 14. Vector Store (vector_store.rs)
export type VectorEngine = 'pgvector' | 'qdrant_ha';

export interface VectorCollection {
  id: string;
  tenant_id: string;
  name: string;
  engine: VectorEngine;
  dimensions: number;
  distance_metric: string;
  replicas: number;
  hnsw_ef_construct: number;
  vector_count: number;
  p99_query_latency_ms: number;
  created_at: string;
  updated_at: string;
}

export interface RagIngestJob {
  id: string;
  collection_id: string;
  tenant_id: string;
  source_uri: string;
  chunks_ingested: number;
  p99_latency_ms: number;
  status: string;
  ingested_at: string;
}

export interface CreateVectorCollectionRequest {
  name: string;
  engine: VectorEngine;
  dimensions: number;
  distance_metric?: string;
  replicas?: number;
  hnsw_ef_construct?: number;
}

export interface RagIngestRequest {
  source_uri: string;
  chunks_ingested: number;
  p99_latency_ms: number;
}

// 15. Agent Sandbox (agent_sandbox.rs)
export type SandboxIsolation = 'micro_vm' | 'wasm_isolate';

export interface AgentSandboxPolicy {
  id: string;
  tenant_id: string;
  name: string;
  isolation: SandboxIsolation;
  allowed_egress_hosts: string[];
  token_budget_limit: number;
  tokens_used: number;
  require_human_approval: boolean;
  created_at: string;
  updated_at: string;
}

export interface McpToolExecution {
  id: string;
  sandbox_id: string;
  tenant_id: string;
  tool_name: string;
  target_host: string;
  estimated_tokens: number;
  human_approved: boolean;
  allowed: boolean;
  denial_reason: string | null;
  executed_at: string;
}

export interface CreateAgentSandboxRequest {
  name: string;
  isolation: SandboxIsolation;
  allowed_egress_hosts?: string[];
  token_budget_limit: number;
  require_human_approval?: boolean;
}

export interface ExecuteMcpToolRequest {
  tool_name: string;
  target_host: string;
  estimated_tokens: number;
  human_approved?: boolean;
}

// 16. FinOps (finops.rs)
export interface FinOpsCostEntry {
  id: string;
  tenant_id: string;
  project_name: string;
  resource_kind: string;
  resource_id: string;
  provider: string;
  cost_cents: number;
  currency: string;
  period_start: string;
  period_end: string;
  recorded_at: string;
}

export interface SpotPlacementHook {
  id: string;
  tenant_id: string;
  workload_name: string;
  primary_provider: string;
  primary_region: string;
  on_demand_cents_per_hour: number;
  spot_provider: string;
  spot_region: string;
  spot_cents_per_hour: number;
  arbitrage_savings_pct: number;
  arbitrage_triggered: boolean;
  min_savings_pct: number;
  created_at: string;
}

export interface RightsizingAdvice {
  id: string;
  tenant_id: string;
  workload_name: string;
  current_instance_type: string;
  recommended_instance_type: string;
  cpu_utilization_pct: number;
  memory_utilization_pct: number;
  current_monthly_cents: number;
  projected_monthly_cents: number;
  estimated_monthly_savings_cents: number;
  recommendation_kind: string;
  generated_at: string;
}

export interface RecordFinOpsCostRequest {
  project_name: string;
  resource_kind: string;
  resource_id: string;
  provider: string;
  cost_cents: number;
  currency?: string;
  period_start: string;
  period_end: string;
}

export interface RegisterSpotPlacementRequest {
  workload_name: string;
  primary_provider: string;
  primary_region: string;
  on_demand_cents_per_hour: number;
  spot_provider: string;
  spot_region: string;
  spot_cents_per_hour: number;
  min_savings_pct?: number;
}

export interface GenerateRightsizingRequest {
  workload_name: string;
  current_instance_type: string;
  recommended_instance_type?: string;
  cpu_utilization_pct: number;
  memory_utilization_pct: number;
  current_monthly_cents: number;
}

// 17. AIOps (aiops.rs)
export interface AiopsAnomalyRecord {
  id: string;
  tenant_id: string;
  target_id: string;
  metric_name: string;
  baseline_mean: number;
  baseline_stddev: number;
  observed_value: number;
  z_score: number;
  is_anomalous: boolean;
  severity: string;
  recorded_at: string;
}

export interface CapacityForecast {
  id: string;
  tenant_id: string;
  target_id: string;
  resource_kind: string;
  current_utilization_pct: number;
  growth_rate_pct_per_hour: number;
  threshold_pct: number;
  hours_to_exhaustion: number | null;
  exhaustion_imminent: boolean;
  forecasted_at: string;
}

export interface SelfHealingExecution {
  id: string;
  tenant_id: string;
  target_id: string;
  playbook: string;
  cooldown_seconds: number;
  executed: boolean;
  guardrail_reason: string | null;
  executed_at: string;
}

export interface RecordAnomalyRequest {
  target_id: string;
  metric_name: string;
  baseline_mean: number;
  baseline_stddev: number;
  observed_value: number;
}

export interface ForecastCapacityRequest {
  target_id: string;
  resource_kind: string;
  current_utilization_pct: number;
  growth_rate_pct_per_hour: number;
  threshold_pct?: number;
}

export interface SelfHealRequest {
  target_id: string;
  playbook: string;
  cooldown_seconds?: number;
}

// 18. Carbon-Aware Scheduling (carbon_aware.rs)
export interface GridCarbonTelemetry {
  id: string;
  tenant_id: string;
  region: string;
  gco2_per_kwh: number;
  renewable_pct: number;
  green_window_available_at: string | null;
  recorded_at: string;
}

export interface GreenPlacementDecision {
  id: string;
  tenant_id: string;
  workload_name: string;
  selected_region: string;
  gco2_per_kwh: number;
  renewable_pct: number;
  deferred: boolean;
  scheduled_for: string;
  decided_at: string;
}

export interface RecordGridCarbonTelemetryRequest {
  region: string;
  gco2_per_kwh: number;
  renewable_pct: number;
  green_window_available_at?: string | null;
}

export interface ScheduleCarbonAwareWorkloadRequest {
  workload_name: string;
  max_gco2_per_kwh: number;
  deferrable?: boolean;
}

// 19. Capacity Marketplace (capacity_market.rs)
export interface CapacityListing {
  id: string;
  tenant_id: string;
  node_id: string;
  gpu_model: string;
  total_units: number;
  available_units: number;
  price_cents_per_unit_hour: number;
  region: string;
  status: string;
  created_at: string;
  updated_at: string;
}

export interface CapacityReservationBid {
  id: string;
  listing_id: string;
  tenant_id: string;
  requested_units: number;
  max_price_cents_per_unit_hour: number;
  matched_price_cents_per_unit_hour: number;
  total_cost_cents_per_hour: number;
  status: string;
  created_at: string;
}

export interface PublishCapacityListingRequest {
  node_id: string;
  gpu_model: string;
  total_units: number;
  price_cents_per_unit_hour: number;
  region: string;
}

export interface MatchCapacityBidRequest {
  requested_units: number;
  max_price_cents_per_unit_hour: number;
}

// 20. Billing v2 (billing_v2.rs)
export type UsageMetricKind = 'inference_tokens' | 'storage_iops' | 'egress_gb' | 'cpu_seconds';

export interface BillingCommitment {
  id: string;
  tenant_id: string;
  plan_name: string;
  committed_cents: number;
  remaining_cents: number;
  tier_discount_pct: number;
  created_at: string;
  updated_at: string;
}

export interface UsageRatingInvoice {
  id: string;
  tenant_id: string;
  commitment_id: string | null;
  metric_kind: UsageMetricKind;
  quantity: number;
  unit_price_cents: number;
  gross_cents: number;
  applied_discount_pct: number;
  discount_cents: number;
  net_cents: number;
  commitment_drawn_cents: number;
  payable_cents: number;
  rated_at: string;
}

export interface CreateCommitmentRequest {
  plan_name: string;
  committed_cents: number;
  tier_discount_pct?: number;
}

export interface RateUsageRequest {
  commitment_id: string | null;
  metric_kind: UsageMetricKind;
  quantity: number;
  unit_price_cents?: number | null;
}

// 21. Developer Portal & PWA (dev_portal.rs)
export interface PortalMarketplaceItem {
  id: string;
  tenant_id: string;
  slug: string;
  title: string;
  category: string;
  version: string;
  manifest_url: string;
  published: boolean;
  created_at: string;
  updated_at: string;
}

export interface PwaManifestConfig {
  id: string;
  tenant_id: string;
  domain: string;
  app_name: string;
  short_name: string;
  theme_color: string;
  background_color: string;
  offline_cache_enabled: boolean;
  service_worker_scope: string;
  updated_at: string;
}

export interface PushNotificationSub {
  id: string;
  tenant_id: string;
  user_id: string;
  endpoint: string;
  p256dh_key: string;
  auth_secret: string;
  active: boolean;
  created_at: string;
}

export interface PublishPortalItemRequest {
  slug: string;
  title: string;
  category: string;
  version: string;
  manifest_url: string;
  published?: boolean;
}

export interface UpsertPwaManifestRequest {
  domain: string;
  app_name: string;
  short_name: string;
  theme_color: string;
  background_color: string;
  offline_cache_enabled?: boolean;
  service_worker_scope?: string;
}

export interface RegisterPushSubscriptionRequest {
  user_id?: string | null;
  endpoint: string;
  p256dh_key: string;
  auth_secret: string;
}

// 22. Multi-Org Federation (federation.rs)
export interface OrgRbacDelegation {
  id: string;
  parent_org_id: string;
  child_org_id: string;
  role: string;
  active: boolean;
  created_at: string;
  revoked_at: string | null;
}

export interface CrossOrgResourceLink {
  id: string;
  owner_org_id: string;
  target_org_id: string;
  resource_kind: string;
  resource_id: string;
  access_mode: string;
  active: boolean;
  created_at: string;
}

export interface ConsolidatedOrgInvoice {
  id: string;
  parent_org_id: string;
  billing_period: string;
  child_org_ids: string[];
  total_amount_cents: number;
  currency: string;
  status: string;
  issued_at: string;
}

export interface GrantDelegationRequest {
  child_org_id: string;
  role: string;
}

export interface CreateCrossOrgLinkRequest {
  target_org_id: string;
  resource_kind: string;
  resource_id: string;
  access_mode: string;
}

export interface IssueConsolidatedInvoiceRequest {
  billing_period: string;
  child_org_ids: string[];
  total_amount_cents: number;
  currency?: string;
}

// 23. Cellular Architecture (cellular.rs)
export interface ControlPlaneCell {
  id: string;
  tenant_id: string;
  cell_name: string;
  region: string;
  endpoint_url: string;
  max_node_capacity: number;
  active_nodes: number;
  blast_radius_pct: number;
  healthy: boolean;
  created_at: string;
  updated_at: string;
}

export interface CellDirectoryEntry {
  id: string;
  tenant_id: string;
  resource_key: string;
  preferred_region: string;
  assigned_cell_id: string;
  assigned_region: string;
  sync_epoch: number;
  updated_at: string;
}

export interface CellScaleSimResult {
  id: string;
  tenant_id: string;
  total_nodes: number;
  cell_count: number;
  max_nodes_per_cell: number;
  max_blast_radius_pct: number;
  all_cells_within_capacity: boolean;
  all_cells_within_blast_radius: boolean;
  p99_routing_latency_ms: number;
  simulated_at: string;
}

export interface RegisterCellRequest {
  cell_name: string;
  region: string;
  endpoint_url: string;
  max_node_capacity: number;
  blast_radius_pct?: number;
}

export interface UpsertDirectoryEntryRequest {
  resource_key: string;
  preferred_region: string;
}

export interface Simulate10kRequest {
  total_nodes?: number;
  max_nodes_per_cell?: number;
}

// 24. 50k Mesh (mesh_50k.rs)
export interface ContinentalSuperCell {
  id: string;
  tenant_id: string;
  name: string;
  continent: string;
  region_cells: number;
  node_capacity: number;
  site_capacity: number;
  gossip_fanout: number;
  created_at: string;
  updated_at: string;
}

export interface GossipSyncBenchmark {
  id: string;
  tenant_id: string;
  super_cell_count: number;
  nodes_simulated: number;
  sites_simulated: number;
  gossip_rounds: number;
  convergence_ms: number;
  p99_sync_latency_ms: number;
  converged: boolean;
  passed: boolean;
  recorded_at: string;
}

export interface RegisterSuperCellRequest {
  name: string;
  continent: string;
  region_cells: number;
  node_capacity: number;
  site_capacity: number;
  gossip_fanout?: number;
}

export interface Run50kBenchmarkRequest {
  nodes_simulated: number;
  sites_simulated: number;
  gossip_rounds: number;
  convergence_ms: number;
  p99_sync_latency_ms: number;
  converged: boolean;
}

// 25. Active-Active Consensus (active_active.rs)
export interface ActiveRegionPeer {
  id: string;
  tenant_id: string;
  region_code: string;
  endpoint_url: string;
  raft_term: number;
  is_leader: boolean;
  fenced: boolean;
  fence_reason: string | null;
  last_heartbeat_at: string;
  created_at: string;
  updated_at: string;
}

export interface ConsensusWriteFence {
  id: string;
  tenant_id: string;
  region_id: string;
  resource_key: string;
  payload_hash: string;
  raft_term: number;
  quorum_acks: number;
  quorum_required: number;
  fenced_rejected: boolean;
  committed_at: string;
}

export interface RegisterRegionPeerRequest {
  region_code: string;
  endpoint_url: string;
  raft_term?: number;
  is_leader?: boolean;
}

export interface CommitConsensusWriteRequest {
  region_id: string;
  resource_key: string;
  payload_hash: string;
}

export interface FenceRegionRequest {
  reason: string;
}

// 26. Kernel Livepatch & Drains (livepatch.rs)
export interface KernelLivepatchRecord {
  id: string;
  tenant_id: string;
  node_name: string;
  kernel_version: string;
  patch_id: string;
  cve_ids: string[];
  reboot_required: boolean;
  status: string;
  applied_at: string;
}

export interface NodeDrainOperation {
  id: string;
  tenant_id: string;
  node_name: string;
  reason: string;
  workloads_evacuated: number;
  status: string;
  health_gate_passed: boolean | null;
  undrained: boolean;
  health_check_summary: string | null;
  started_at: string;
  completed_at: string | null;
}

export interface ApplyLivepatchRequest {
  node_name: string;
  kernel_version: string;
  patch_id: string;
  cve_ids?: string[];
  reboot_required?: boolean;
}

export interface StartDrainRequest {
  node_name: string;
  reason: string;
  workloads_evacuated?: number;
}

export interface CompleteDrainRequest {
  health_gate_passed: boolean;
  health_summary: string;
}

// 27. SIEM & Forensics (siem_forensics.rs)
export type SiemPlatform = 'splunk' | 'elastic' | 'sentinel';

export interface SiemConnector {
  id: string;
  tenant_id: string;
  name: string;
  platform: SiemPlatform;
  endpoint_url: string;
  ocsf_version: string;
  token_sha256: string;
  token_redacted: string;
  enabled: boolean;
  created_at: string;
  updated_at: string;
}

export interface ForensicsSnapshot {
  id: string;
  tenant_id: string;
  workload_id: string;
  incident_ref: string;
  memory_sha256: string;
  disk_sha256: string;
  bundle_sha256: string;
  memory_bytes: number;
  disk_bytes: number;
  immutable_locked: boolean;
  legal_hold_until: string;
  locked_at: string;
}

export interface ConfigureSiemConnectorRequest {
  name: string;
  platform: SiemPlatform;
  endpoint_url: string;
  ocsf_version?: string;
  auth_token: string;
}

export interface LockForensicsSnapshotRequest {
  workload_id: string;
  incident_ref: string;
  memory_payload: string;
  disk_payload: string;
  legal_hold_until: string;
}

// 28. Post-Quantum Cryptography (pq_crypto.rs)
export type PqKemAlgorithm = 'ml_kem768_x25519' | 'ml_kem1024_x25519';

export interface PqTlsPolicy {
  tenant_id: string;
  kem_algorithm: PqKemAlgorithm;
  require_hybrid_pq: boolean;
  allow_classical_fallback: boolean;
  min_tls_version: string;
  updated_at: string;
}

export interface PqSpiffeCertRotation {
  id: string;
  tenant_id: string;
  spiffe_id: string;
  kem_algorithm: PqKemAlgorithm;
  previous_serial: string;
  new_serial: string;
  hybrid_enforced: boolean;
  rotated_at: string;
}

export interface UpsertPqTlsPolicyRequest {
  kem_algorithm: PqKemAlgorithm;
  require_hybrid_pq?: boolean;
  allow_classical_fallback?: boolean;
  min_tls_version?: string;
}

export interface RotatePqSpiffeCertRequest {
  spiffe_id: string;
  kem_algorithm: PqKemAlgorithm;
  previous_serial: string;
  new_serial: string;
}

// 29. Confidential Computing TEE (confidential_tee.rs)
export type TeeArchitecture = 'amd_sev_snp' | 'intel_tdx';

export interface ConfidentialEnclave {
  id: string;
  tenant_id: string;
  name: string;
  architecture: TeeArchitecture;
  expected_measurement: string;
  sealed_secret_ref: string;
  attested: boolean;
  last_tcb_version: string | null;
  created_at: string;
  updated_at: string;
}

export interface TeeAttestationReport {
  id: string;
  enclave_id: string;
  tenant_id: string;
  architecture: TeeArchitecture;
  observed_measurement: string;
  quote_signature_valid: boolean;
  tcb_version: string;
  verified: boolean;
  secret_unsealed: boolean;
  failure_reason: string | null;
  attested_at: string;
}

export interface RegisterEnclaveRequest {
  name: string;
  architecture: TeeArchitecture;
  expected_measurement: string;
  sealed_secret_ref: string;
}

export interface AttestEnclaveRequest {
  observed_measurement: string;
  quote_signature_valid: boolean;
  tcb_version: string;
}

// 30. Airgap Sync (airgap_sync.rs)
export interface AirgapBundle {
  id: string;
  tenant_id: string;
  bundle_name: string;
  source_cluster: string;
  target_cluster: string;
  payload_json: string;
  payload_sha256: string;
  signing_key_id: string;
  signature_sha256: string;
  imported: boolean;
  created_at: string;
  updated_at: string;
}

export interface OfflineSyncReceipt {
  id: string;
  bundle_id: string;
  tenant_id: string;
  verified_payload_sha256: string;
  verified_signature_sha256: string;
  status: string;
  imported_by_node: string;
  imported_at: string;
}

export interface ExportAirgapBundleRequest {
  bundle_name: string;
  source_cluster: string;
  target_cluster: string;
  payload_json: string;
  signing_key_id: string;
}

export interface ImportAirgapBundleRequest {
  observed_payload_sha256: string;
  observed_signature_sha256: string;
  imported_by_node: string;
}

// 31. eBPF Guard (ebpf_guard.rs)
export type EbpfPolicyMode = 'audit' | 'enforce';

export interface EbpfRuntimePolicy {
  id: string;
  tenant_id: string;
  workload_id: string;
  mode: EbpfPolicyMode;
  blocked_syscalls: string[];
  allowed_spiffe_ids: string[];
  l7_allowed_methods: string[];
  created_at: string;
  updated_at: string;
}

export interface EbpfBlockedEvent {
  id: string;
  tenant_id: string;
  policy_id: string;
  workload_id: string;
  syscall_name: string;
  peer_spiffe_id: string | null;
  l7_method: string | null;
  mode: EbpfPolicyMode;
  blocked: boolean;
  reason: string;
  recorded_at: string;
}

export interface UpsertEbpfPolicyRequest {
  workload_id: string;
  mode: EbpfPolicyMode;
  blocked_syscalls?: string[];
  allowed_spiffe_ids?: string[];
  l7_allowed_methods?: string[];
}

export interface RecordEbpfEventRequest {
  workload_id: string;
  syscall_name: string;
  peer_spiffe_id?: string | null;
  l7_method?: string | null;
}

// 32. IaC Parity (iac_parity.rs)
export type IacEngine = 'open_tofu' | 'crossplane';

export interface IacResourceState {
  id: string;
  tenant_id: string;
  engine: IacEngine;
  resource_kind: string;
  resource_name: string;
  api_version: string;
  desired_spec_hash: string;
  live_spec_hash: string;
  auto_reconcile: boolean;
  parity_v3_covered: boolean;
  drifted: boolean;
  generation: number;
  created_at: string;
  updated_at: string;
}

export interface IacDriftCheck {
  resource_id: string;
  tenant_id: string;
  engine: IacEngine;
  desired_spec_hash: string;
  observed_spec_hash: string;
  drift_detected: boolean;
  plan_action: string;
  applied: boolean;
  resulting_live_spec_hash: string;
  checked_at: string;
}

export interface ApplyIacResourceRequest {
  engine: string;
  resource_kind: string;
  resource_name: string;
  api_version: string;
  desired_spec_hash: string;
  auto_reconcile?: boolean;
}

export interface DetectIacDriftRequest {
  observed_spec_hash: string;
  apply_fix?: boolean;
}

// 33. Policy Engine (policy_engine.rs)
export type PolicyLanguage = 'opa_rego' | 'cel';
export type PolicyEnforcement = 'dry_run' | 'enforce';

export interface AdmissionPolicy {
  id: string;
  tenant_id: string;
  name: string;
  language: PolicyLanguage;
  enforcement: PolicyEnforcement;
  target_surface: string;
  expression: string;
  created_at: string;
  updated_at: string;
}

export interface PolicyEvaluationResult {
  id: string;
  policy_id: string;
  tenant_id: string;
  surface: string;
  allowed: boolean;
  violated: boolean;
  enforcement: PolicyEnforcement;
  reason: string;
  evaluated_at: string;
}

export interface UpsertAdmissionPolicyRequest {
  name: string;
  language: PolicyLanguage;
  enforcement: PolicyEnforcement;
  target_surface: string;
  expression: string;
}

export interface EvaluateAdmissionPolicyRequest {
  policy_id: string;
  surface: string;
  input?: Record<string, unknown>;
}

// 34. Deep Observability (deep_observability.rs)
export interface ContinuousProfileSample {
  id: string;
  tenant_id: string;
  service_name: string;
  trace_id: string;
  span_id: string;
  profile_type: string;
  stack_frames: string;
  cpu_ns: number;
  recorded_at: string;
}

export interface SloBurnPolicy {
  id: string;
  tenant_id: string;
  service_name: string;
  objective_pct: number;
  fast_burn_threshold: number;
  slow_burn_threshold: number;
  window_minutes: number;
  updated_at: string;
}

export interface SloBurnEvaluation {
  policy_id: string;
  tenant_id: string;
  service_name: string;
  objective_pct: number;
  error_budget_pct: number;
  observed_error_rate_pct: number;
  burn_rate: number;
  fast_burn_alert: boolean;
  slow_burn_alert: boolean;
  window_minutes: number;
  correlated_profiles: ContinuousProfileSample[];
}

export interface RecordProfileRequest {
  service_name: string;
  trace_id: string;
  span_id: string;
  profile_type?: string;
  stack_frames: string;
  cpu_ns: number;
}

export interface ListProfilesQuery {
  trace_id?: string;
  service_name?: string;
}

export interface SloBurnRequest {
  service_name: string;
  objective_pct?: number;
  fast_burn_threshold?: number;
  slow_burn_threshold?: number;
  window_minutes?: number;
  observed_error_rate_pct?: number | null;
}

// 35. Live Volume Migration (live_migration.rs)
export type ReplicationMirrorDriver = 'ceph_rbd_mirror' | 'drbd';

export interface LiveVolumeMigration {
  id: string;
  tenant_id: string;
  workload_name: string;
  volume_name: string;
  source_region: string;
  target_region: string;
  driver: ReplicationMirrorDriver;
  volume_size_gb: number;
  mirror_in_sync: boolean;
  mirror_lag_bytes: number;
  status: string;
  downtime_ms: number;
  created_at: string;
  updated_at: string;
}

export interface StartLiveVolumeMigrationRequest {
  workload_name: string;
  volume_name: string;
  source_region: string;
  target_region: string;
  driver: ReplicationMirrorDriver;
  volume_size_gb: number;
}

export interface CutoverLiveVolumeMigrationRequest {
  mirror_in_sync: boolean;
  mirror_lag_bytes?: number;
}

// 36. SLSA L4 & VEX (slsa_l4.rs)
export type VexTriageStatus = 'not_affected' | 'affected' | 'fixed';

export interface SlsaAttestationL4 {
  id: string;
  tenant_id: string;
  artifact_digest: string;
  builder_id: string;
  source_uri: string;
  in_toto_predicate_type: string;
  hermetic: boolean;
  reproducible: boolean;
  two_person_reviewed: boolean;
  slsa_level: number;
  attested_at: string;
}

export interface VexAdvisory {
  id: string;
  tenant_id: string;
  artifact_digest: string;
  cve_id: string;
  status: VexTriageStatus;
  justification: string;
  triaged_at: string;
}

export interface SupplyChainGateDecision {
  artifact_digest: string;
  allowed: boolean;
  slsa_l4_verified: boolean;
  blocking_cves: string[];
  reason: string;
}

export interface RecordSlsaL4Request {
  artifact_digest: string;
  builder_id: string;
  source_uri: string;
  in_toto_predicate_type?: string;
  hermetic: boolean;
  reproducible: boolean;
  two_person_reviewed: boolean;
}

export interface RecordVexRequest {
  artifact_digest: string;
  cve_id: string;
  status: VexTriageStatus;
  justification?: string;
}

export interface VerifySupplyChainRequest {
  artifact_digest: string;
}

// 37. Chaos & Pentest Signoff (chaos_pentest.rs)
export type FindingSeverity = 'critical' | 'high' | 'medium' | 'low';

export interface ChaosCertificationDrill {
  id: string;
  tenant_id: string;
  drill_name: string;
  target_cells: string[];
  fault_injected: string;
  rto_seconds: number;
  max_allowed_rto_seconds: number;
  passed: boolean;
  certified_at: string;
}

export interface PentestFinding {
  id: string;
  tenant_id: string;
  cve_id: string;
  title: string;
  component: string;
  severity: FindingSeverity;
  remediated: boolean;
  remediation_note: string | null;
  reported_at: string;
  remediated_at: string | null;
}

export interface SecuritySignoffReport {
  tenant_id: string;
  chaos_drills_total: number;
  chaos_drills_passed: number;
  open_critical_findings: number;
  open_high_findings: number;
  open_medium_or_low_findings: number;
  remediated_findings: number;
  approved: boolean;
  blocking_reasons: string[];
  evaluated_at: string;
}

export interface RecordChaosCertRequest {
  drill_name: string;
  target_cells: string[];
  fault_injected: string;
  rto_seconds: number;
  max_allowed_rto_seconds?: number;
  passed?: boolean;
}

export interface RecordPentestFindingRequest {
  cve_id: string;
  title: string;
  component: string;
  severity: FindingSeverity;
}

export interface RemediateFindingRequest {
  remediation_note: string;
}

// 38. GA v3.0 Release Gate (ga_v3.rs)
export interface GaV3ScaleBenchmark {
  id: string;
  tenant_id: string;
  nodes_simulated: number;
  sites_simulated: number;
  p99_latency_ms: number;
  passed: boolean;
  recorded_at: string;
}

export interface GaV3ContinentDrDrill {
  id: string;
  tenant_id: string;
  continents: string[];
  rto_seconds: number;
  rpo_seconds: number;
  data_loss_detected: boolean;
  passed: boolean;
  executed_at: string;
}

export interface GaV3ReleaseSignoff {
  id: string;
  tenant_id: string;
  version: string;
  signed_by: string;
  pentest_remediated: boolean;
  benchmark_id: string;
  dr_drill_id: string;
  signed_at: string;
}

export interface GaV3StatusSummary {
  tenant_id: string;
  target_version: string;
  scale_benchmark_passed: boolean;
  dr_drill_passed: boolean;
  signed_off: boolean;
  latest_benchmark: GaV3ScaleBenchmark | null;
  latest_dr_drill: GaV3ContinentDrDrill | null;
  latest_signoff: GaV3ReleaseSignoff | null;
}

export interface RecordGaV3BenchmarkRequest {
  nodes_simulated: number;
  sites_simulated: number;
  p99_latency_ms: number;
}

export interface RecordGaV3DrDrillRequest {
  continents: string[];
  rto_seconds: number;
  rpo_seconds: number;
  data_loss_detected?: boolean;
}

export interface GaV3SignoffRequest {
  version?: string;
  signed_by: string;
  pentest_remediated: boolean;
}

// 39. GameDay & Red-Team v4 Hardening (gameday_redteam.rs)
export interface ChaosGameDayV2 {
  id: string;
  tenant_id: string;
  scenario_name: string;
  scenario_type: string;
  target_regions: string[];
  rto_seconds: number;
  rpo_seconds: number;
  data_loss_detected: boolean;
  auto_recovered: boolean;
  passed: boolean;
  executed_at: string;
}

export interface RedTeamExercise {
  id: string;
  tenant_id: string;
  exercise_name: string;
  domain: string;
  attack_vector: string;
  critical_cves_found: number;
  high_cves_found: number;
  medium_cves_found: number;
  low_cves_found: number;
  remediated: boolean;
  findings_summary: string;
  executed_at: string;
}

export interface V4HardeningGateReport {
  tenant_id: string;
  gamedays_total: number;
  gamedays_passed: number;
  active_active_gameday_passed: boolean;
  redteam_exercises_total: number;
  adversarial_ai_closed: boolean;
  ebpf_exercise_closed: boolean;
  open_critical_cves: number;
  open_high_cves: number;
  zero_cve_hardened: boolean;
  v4_gate_passed: boolean;
  blocking_reasons: string[];
  evaluated_at: string;
}

export interface RecordGameDayV2Request {
  scenario_name: string;
  scenario_type: string;
  target_regions: string[];
  rto_seconds: number;
  rpo_seconds: number;
  data_loss_detected?: boolean;
  auto_recovered?: boolean;
}

export interface RecordRedTeamRequest {
  exercise_name: string;
  domain: string;
  attack_vector: string;
  critical_cves_found?: number;
  high_cves_found?: number;
  medium_cves_found?: number;
  low_cves_found?: number;
  remediated?: boolean;
  findings_summary: string;
}

// 40. GA v4.0 Planet-Scale Release Gate (ga_v4.rs)
export interface GaV4PlanetBenchmark {
  id: string;
  tenant_id: string;
  nodes_simulated: number;
  sites_simulated: number;
  p99_latency_ms: number;
  active_active_dr_verified: boolean;
  passed: boolean;
  recorded_at: string;
}

export interface GaV4ReleaseSignoff {
  id: string;
  tenant_id: string;
  version: string;
  signed_by: string;
  active_active_dr_verified: boolean;
  benchmark_id: string;
  signed_at: string;
}

export interface GaV4StatusSummary {
  tenant_id: string;
  target_version: string;
  planet_benchmark_passed: boolean;
  active_active_dr_verified: boolean;
  signed_off: boolean;
  latest_benchmark: GaV4PlanetBenchmark | null;
  latest_signoff: GaV4ReleaseSignoff | null;
}

export interface RecordGaV4BenchmarkRequest {
  nodes_simulated: number;
  sites_simulated: number;
  p99_latency_ms: number;
  active_active_dr_verified: boolean;
}

export interface GaV4SignoffRequest {
  version?: string;
  signed_by: string;
  active_active_dr_verified: boolean;
}

import { apiClient } from './client';
import type * as T from '../types/v3v4';

async function getData<R>(url: string, params?: Record<string, string | undefined>): Promise<R> {
  const response = await apiClient.get<R>(url, params ? { params } : undefined);
  return response.data;
}

async function postData<R, B = unknown>(url: string, payload?: B): Promise<R> {
  const response = await apiClient.post<R>(url, payload ?? {});
  return response.data;
}

async function putData<R, B = unknown>(url: string, payload: B): Promise<R> {
  const response = await apiClient.put<R>(url, payload);
  return response.data;
}

export const v3v4Api = {
  // 1. Geo DNS
  listGeoPolicies: () => getData<{ policies: T.GeoDnsPolicy[] }>('/v1/dns/geo-policies'),
  upsertGeoPolicy: (payload: T.UpsertGeoPolicyRequest) =>
    postData<{ policy: T.GeoDnsPolicy }>('/v1/dns/geo-policies', payload),
  listPopProbes: () => getData<{ probes: T.PopHealthProbe[] }>('/v1/dns/pops/probes'),
  recordPopProbe: (payload: T.RecordPopProbeRequest) =>
    postData<{ probe: T.PopHealthProbe }>('/v1/dns/pops/probes', payload),
  resolveGeoDns: (payload: T.GeoResolveRequest) =>
    postData<{ decision: T.GeoResolveDecision }>('/v1/dns/geo-resolve', payload),

  // 2. Zero Trust
  listSpiffeIdentities: () =>
    getData<{ identities: T.SpiffeWorkloadIdentity[] }>('/v1/zero-trust/identities'),
  registerSpiffeIdentity: (payload: T.RegisterSpiffeRequest) =>
    postData<{ identity: T.SpiffeWorkloadIdentity }>('/v1/zero-trust/identities', payload),
  revokeSpiffeIdentity: (id: string) =>
    postData<{ identity: T.SpiffeWorkloadIdentity }>(`/v1/zero-trust/identities/${id}/revoke`),
  getHardwarePolicy: () =>
    getData<{ policy: T.HardwareAuthPolicy }>('/v1/zero-trust/hardware-policy'),
  upsertHardwarePolicy: (payload: T.UpsertHardwarePolicyRequest) =>
    putData<{ policy: T.HardwareAuthPolicy }>('/v1/zero-trust/hardware-policy', payload),
  listBastionSessions: () =>
    getData<{ sessions: T.BastionSession[] }>('/v1/zero-trust/bastion/sessions'),
  issueBastionSession: (payload: T.IssueBastionRequest) =>
    postData<{ session: T.BastionSession }>('/v1/zero-trust/bastion/sessions', payload),
  revokeBastionSession: (id: string) =>
    postData<{ session: T.BastionSession }>(`/v1/zero-trust/bastion/sessions/${id}/revoke`),

  // 3. Object Storage
  listBuckets: () => getData<{ buckets: T.ObjectBucket[] }>('/v1/storage/buckets'),
  createBucket: (payload: T.CreateBucketRequest) =>
    postData<{ bucket: T.ObjectBucket }>('/v1/storage/buckets', payload),
  updateBucketLifecycle: (id: string, payload: T.UpdateLifecycleRequest) =>
    putData<{ bucket: T.ObjectBucket }>(`/v1/storage/buckets/${id}/lifecycle`, payload),
  listBucketKeys: (id: string) =>
    getData<{ keys: T.ObjectBucketKey[] }>(`/v1/storage/buckets/${id}/keys`),
  issueBucketKey: (id: string, payload: T.IssueBucketKeyRequest) =>
    postData<{ key: T.ObjectBucketKey; secret_key: string }>(
      `/v1/storage/buckets/${id}/keys`,
      payload,
    ),
  revokeBucketKey: (id: string) =>
    postData<{ key: T.ObjectBucketKey }>(`/v1/storage/keys/${id}/revoke`),

  // 4. Compliance Automation
  listComplianceControls: () =>
    getData<{ controls: T.ComplianceControlEvaluation[] }>('/v1/compliance-auto/controls'),
  recordComplianceControl: (payload: T.RecordControlEvalRequest) =>
    postData<{ control: T.ComplianceControlEvaluation }>('/v1/compliance-auto/controls', payload),
  listComplianceBundles: () =>
    getData<{ bundles: T.ComplianceEvidenceBundle[] }>('/v1/compliance-auto/bundles'),
  generateComplianceBundle: (payload: T.GenerateBundleRequest) =>
    postData<{ bundle: T.ComplianceEvidenceBundle }>('/v1/compliance-auto/bundles', payload),

  // 5. Baremetal & Immutable OS
  listOsProfiles: () => getData<{ profiles: T.ImmutableOsProfile[] }>('/v1/baremetal/profiles'),
  createOsProfile: (payload: T.CreateOsProfileRequest) =>
    postData<{ profile: T.ImmutableOsProfile }>('/v1/baremetal/profiles', payload),
  rollbackOsProfile: (id: string) =>
    postData<{ profile: T.ImmutableOsProfile }>(`/v1/baremetal/profiles/${id}/rollback`),
  generateCloudInit: (payload: T.GenerateCloudInitRequest) =>
    postData<{ enrollment: T.BareMetalEnrollRecord }>('/v1/baremetal/cloud-init', payload),
  completeBareMetalEnroll: (id: string, payload: T.CompleteEnrollRequest) =>
    postData<{ enrollment: T.BareMetalEnrollRecord }>(`/v1/baremetal/enroll/${id}/complete`, payload),

  // 6. Sovereign Edge
  listSovereignPops: () => getData<{ pops: T.SovereignEdgePop[] }>('/v1/sovereign-edge/pops'),
  registerSovereignPop: (payload: T.RegisterSovereignPopRequest) =>
    postData<{ pop: T.SovereignEdgePop }>('/v1/sovereign-edge/pops', payload),
  partitionSovereignPop: (id: string, payload: T.PartitionSovereignPopRequest) =>
    postData<{ pop: T.SovereignEdgePop }>(`/v1/sovereign-edge/pops/${id}/partition`, payload),
  resyncSovereignPop: (id: string, payload: T.ResyncSovereignPopRequest) =>
    postData<{ resync: T.EdgePartitionResync; pop: T.SovereignEdgePop }>(
      `/v1/sovereign-edge/pops/${id}/resync`,
      payload,
    ),

  // 7. HA Database Clusters
  listHaDbClusters: () => getData<{ clusters: T.HaDbCluster[] }>('/v1/db-clusters'),
  createHaDbCluster: (payload: T.CreateHaDbClusterRequest) =>
    postData<{ cluster: T.HaDbCluster }>('/v1/db-clusters', payload),
  addHaDbReplica: (id: string, payload: T.AddHaDbReplicaRequest) =>
    postData<{ replica: T.HaDbReplica }>(`/v1/db-clusters/${id}/replicas`, payload),
  failoverHaDbCluster: (id: string, payload: T.HaDbFailoverRequest) =>
    postData<{ cluster: T.HaDbCluster }>(`/v1/db-clusters/${id}/failover`, payload),
  pitrRestoreHaDbCluster: (id: string, payload: T.HaDbPitrRestoreRequest) =>
    postData<{ restore: T.HaDbPitrRestore }>(`/v1/db-clusters/${id}/pitr-restore`, payload),

  // 8. Managed Brokers
  listBrokers: () => getData<{ brokers: T.ManagedBroker[] }>('/v1/brokers'),
  createBroker: (payload: T.CreateBrokerRequest) =>
    postData<{ broker: T.ManagedBroker }>('/v1/brokers', payload),
  createBrokerAcl: (id: string, payload: T.CreateBrokerAclRequest) =>
    postData<{ acl: T.BrokerAclRule; token: string }>(`/v1/brokers/${id}/acls`, payload),
  recordBrokerTelemetry: (id: string, payload: T.RecordBrokerTelemetryRequest) =>
    postData<{ sample: T.BrokerTelemetrySample }>(`/v1/brokers/${id}/telemetry`, payload),

  // 9. Edge Functions & KV
  createEdgeKvNamespace: (payload: T.CreateKvNamespaceRequest) =>
    postData<{ namespace: T.EdgeKvNamespace }>('/v1/edge/kv', payload),
  putEdgeKvEntry: (namespaceId: string, key: string, payload: T.PutKvEntryRequest) =>
    putData<{ entry: T.EdgeKvEntry }>(`/v1/edge/kv/${namespaceId}/${key}`, payload),
  getEdgeKvEntry: (namespaceId: string, key: string) =>
    getData<{ entry: T.EdgeKvEntry }>(`/v1/edge/kv/${namespaceId}/${key}`),
  listEdgeFunctions: () => getData<{ functions: T.EdgeFunction[] }>('/v1/edge/functions'),
  deployEdgeFunction: (payload: T.DeployEdgeFunctionRequest) =>
    postData<{ function: T.EdgeFunction }>('/v1/edge/functions', payload),
  invokeEdgeFunction: (id: string, payload: T.InvokeEdgeFunctionRequest) =>
    postData<{ invocation: Record<string, unknown>; function: T.EdgeFunction }>(
      `/v1/edge/functions/${id}/invoke`,
      payload,
    ),

  // 10. OCI Registry
  listOciRepos: () => getData<{ repositories: T.OciRepository[] }>('/v1/registry/repos'),
  createOciRepo: (payload: T.CreateOciRepoRequest) =>
    postData<{ repository: T.OciRepository }>('/v1/registry/repos', payload),
  pushOciArtifact: (id: string, payload: T.PushOciArtifactRequest) =>
    postData<{ artifact: T.OciArtifactManifest }>(`/v1/registry/repos/${id}/artifacts`, payload),
  checkOciAdmission: (id: string, payload: T.OciAdmissionCheckRequest) =>
    postData<{ decision: T.OciAdmissionDecision }>(
      `/v1/registry/repos/${id}/admission-check`,
      payload,
    ),

  // 11. GitOps
  listGitOpsApps: () => getData<{ apps: T.GitOpsApp[] }>('/v1/gitops/apps'),
  createGitOpsApp: (payload: T.CreateGitOpsAppRequest) =>
    postData<{ app: T.GitOpsApp }>('/v1/gitops/apps', payload),
  reconcileGitOpsApp: (id: string, payload: T.ReconcileGitOpsRequest) =>
    postData<{ run: T.GitOpsReconcileRun; app: T.GitOpsApp }>(
      `/v1/gitops/apps/${id}/reconcile`,
      payload,
    ),

  // 12. GPU Inference
  listGpuSlices: () => getData<{ slices: T.GpuSlice[] }>('/v1/ai/gpu-slices'),
  allocateGpuSlice: (payload: T.AllocateGpuSliceRequest) =>
    postData<{ slice: T.GpuSlice }>('/v1/ai/gpu-slices', payload),
  listInferenceEndpoints: () => getData<{ endpoints: T.InferenceEndpoint[] }>('/v1/ai/endpoints'),
  deployInferenceEndpoint: (payload: T.DeployInferenceEndpointRequest) =>
    postData<{ endpoint: T.InferenceEndpoint }>('/v1/ai/endpoints', payload),
  meterInferenceTokens: (id: string, payload: T.MeterInferenceTokensRequest) =>
    postData<{ usage: T.InferenceTokenUsage; endpoint: T.InferenceEndpoint }>(
      `/v1/ai/endpoints/${id}/meter`,
      payload,
    ),

  // 13. Distributed GPU Training
  listTrainJobs: () => getData<{ jobs: T.DistributedTrainJob[] }>('/v1/ai/train-jobs'),
  submitTrainJob: (payload: T.SubmitTrainJobRequest) =>
    postData<{ job: T.DistributedTrainJob }>('/v1/ai/train-jobs', payload),
  recordTrainCheckpoint: (id: string, payload: T.RecordCheckpointRequest) =>
    postData<{ job: T.DistributedTrainJob }>(`/v1/ai/train-jobs/${id}/checkpoint`, payload),

  // 14. Vector Store
  listVectorCollections: () =>
    getData<{ collections: T.VectorCollection[] }>('/v1/vector/collections'),
  createVectorCollection: (payload: T.CreateVectorCollectionRequest) =>
    postData<{ collection: T.VectorCollection }>('/v1/vector/collections', payload),
  ingestVectorCollection: (id: string, payload: T.RagIngestRequest) =>
    postData<{ job: T.RagIngestJob; collection: T.VectorCollection }>(
      `/v1/vector/collections/${id}/ingest`,
      payload,
    ),

  // 15. Agent Sandbox
  listAgentSandboxes: () => getData<{ sandboxes: T.AgentSandboxPolicy[] }>('/v1/ai/sandboxes'),
  createAgentSandbox: (payload: T.CreateAgentSandboxRequest) =>
    postData<{ sandbox: T.AgentSandboxPolicy }>('/v1/ai/sandboxes', payload),
  executeAgentTool: (id: string, payload: T.ExecuteMcpToolRequest) =>
    postData<{ execution: T.McpToolExecution; sandbox: T.AgentSandboxPolicy }>(
      `/v1/ai/sandboxes/${id}/execute-tool`,
      payload,
    ),

  // 16. FinOps
  listFinOpsCosts: () =>
    getData<{ costs: T.FinOpsCostEntry[]; total_cents: number }>('/v1/finops/costs'),
  recordFinOpsCost: (payload: T.RecordFinOpsCostRequest) =>
    postData<{ entry: T.FinOpsCostEntry }>('/v1/finops/costs', payload),
  registerSpotPlacement: (payload: T.RegisterSpotPlacementRequest) =>
    postData<{ placement: T.SpotPlacementHook }>('/v1/finops/spot-placements', payload),
  listRightsizing: () =>
    getData<{ advice: T.RightsizingAdvice[]; total_monthly_savings_cents: number }>(
      '/v1/finops/rightsizing',
    ),
  generateRightsizing: (payload: T.GenerateRightsizingRequest) =>
    postData<{ advice: T.RightsizingAdvice }>('/v1/finops/rightsizing', payload),

  // 17. AIOps
  listAnomalies: () => getData<{ anomalies: T.AiopsAnomalyRecord[] }>('/v1/aiops/anomalies'),
  recordAnomaly: (payload: T.RecordAnomalyRequest) =>
    postData<{ anomaly: T.AiopsAnomalyRecord }>('/v1/aiops/anomalies', payload),
  forecastCapacity: (payload: T.ForecastCapacityRequest) =>
    postData<{ forecast: T.CapacityForecast }>('/v1/aiops/forecasts', payload),
  executeSelfHeal: (payload: T.SelfHealRequest) =>
    postData<{ execution: T.SelfHealingExecution }>('/v1/aiops/self-heal', payload),

  // 18. Carbon-Aware Scheduling
  listCarbonTelemetry: () =>
    getData<{ telemetry: T.GridCarbonTelemetry[] }>('/v1/carbon/telemetry'),
  recordCarbonTelemetry: (payload: T.RecordGridCarbonTelemetryRequest) =>
    postData<{ telemetry: T.GridCarbonTelemetry }>('/v1/carbon/telemetry', payload),
  scheduleCarbonWorkload: (payload: T.ScheduleCarbonAwareWorkloadRequest) =>
    postData<{ decision: T.GreenPlacementDecision }>('/v1/carbon/schedule', payload),

  // 19. Capacity Marketplace
  listCapacityListings: () =>
    getData<{ listings: T.CapacityListing[] }>('/v1/marketplace/capacity'),
  publishCapacityListing: (payload: T.PublishCapacityListingRequest) =>
    postData<{ listing: T.CapacityListing }>('/v1/marketplace/capacity', payload),
  submitCapacityBid: (id: string, payload: T.MatchCapacityBidRequest) =>
    postData<{ bid: T.CapacityReservationBid; listing: T.CapacityListing }>(
      `/v1/marketplace/capacity/${id}/bid`,
      payload,
    ),

  // 20. Billing v2
  createBillingCommitment: (payload: T.CreateCommitmentRequest) =>
    postData<{ commitment: T.BillingCommitment }>('/v1/billing-v2/commitments', payload),
  listBillingInvoices: () => getData<{ invoices: T.UsageRatingInvoice[] }>('/v1/billing-v2/rate'),
  rateUsage: (payload: T.RateUsageRequest) =>
    postData<{ invoice: T.UsageRatingInvoice }>('/v1/billing-v2/rate', payload),

  // 21. Developer Portal & PWA
  listPortalMarketplace: () =>
    getData<{ items: T.PortalMarketplaceItem[] }>('/v1/portal/marketplace'),
  publishPortalItem: (payload: T.PublishPortalItemRequest) =>
    postData<{ item: T.PortalMarketplaceItem }>('/v1/portal/marketplace', payload),
  upsertPwaManifest: (payload: T.UpsertPwaManifestRequest) =>
    putData<{ manifest: T.PwaManifestConfig }>('/v1/portal/pwa-manifest', payload),
  registerPushSubscription: (payload: T.RegisterPushSubscriptionRequest) =>
    postData<{ subscription: T.PushNotificationSub }>('/v1/portal/push-subscriptions', payload),

  // 22. Multi-Org Federation
  listFederationDelegations: () =>
    getData<{ delegations: T.OrgRbacDelegation[] }>('/v1/federation/delegations'),
  grantFederationDelegation: (payload: T.GrantDelegationRequest) =>
    postData<{ delegation: T.OrgRbacDelegation }>('/v1/federation/delegations', payload),
  revokeFederationDelegation: (id: string) =>
    postData<{ delegation: T.OrgRbacDelegation }>(`/v1/federation/delegations/${id}/revoke`),
  createCrossOrgLink: (payload: T.CreateCrossOrgLinkRequest) =>
    postData<{ link: T.CrossOrgResourceLink }>('/v1/federation/links', payload),
  issueConsolidatedInvoice: (payload: T.IssueConsolidatedInvoiceRequest) =>
    postData<{ invoice: T.ConsolidatedOrgInvoice }>('/v1/federation/invoices', payload),

  // 23. Cellular Architecture
  listCells: () => getData<{ cells: T.ControlPlaneCell[] }>('/v1/cells'),
  registerCell: (payload: T.RegisterCellRequest) =>
    postData<{ cell: T.ControlPlaneCell }>('/v1/cells', payload),
  upsertCellDirectoryEntry: (payload: T.UpsertDirectoryEntryRequest) =>
    postData<{ entry: T.CellDirectoryEntry }>('/v1/cells/directory', payload),
  simulateCells10k: (payload?: T.Simulate10kRequest) =>
    postData<{ simulation: T.CellScaleSimResult }>('/v1/cells/simulate-10k', payload),

  // 24. 50k Mesh
  listSuperCells: () => getData<{ super_cells: T.ContinentalSuperCell[] }>('/v1/super-cells'),
  registerSuperCell: (payload: T.RegisterSuperCellRequest) =>
    postData<{ super_cell: T.ContinentalSuperCell }>('/v1/super-cells', payload),
  runBenchmark50k: (payload: T.Run50kBenchmarkRequest) =>
    postData<{ benchmark: T.GossipSyncBenchmark }>('/v1/super-cells/benchmark-50k', payload),

  // 25. Active-Active Consensus
  listConsensusRegions: () => getData<{ regions: T.ActiveRegionPeer[] }>('/v1/consensus/regions'),
  registerConsensusRegion: (payload: T.RegisterRegionPeerRequest) =>
    postData<{ region: T.ActiveRegionPeer }>('/v1/consensus/regions', payload),
  commitConsensusWrite: (payload: T.CommitConsensusWriteRequest) =>
    postData<{ write: T.ConsensusWriteFence }>('/v1/consensus/writes', payload),
  fenceConsensusRegion: (id: string, payload: T.FenceRegionRequest) =>
    postData<{ region: T.ActiveRegionPeer }>(`/v1/consensus/regions/${id}/fence`, payload),

  // 26. Kernel Livepatch & Drains
  listLivepatches: () =>
    getData<{ livepatches: T.KernelLivepatchRecord[] }>('/v1/fleet/livepatches'),
  applyLivepatch: (payload: T.ApplyLivepatchRequest) =>
    postData<{ livepatch: T.KernelLivepatchRecord }>('/v1/fleet/livepatches', payload),
  startNodeDrain: (payload: T.StartDrainRequest) =>
    postData<{ drain: T.NodeDrainOperation }>('/v1/fleet/drains', payload),
  completeNodeDrain: (id: string, payload: T.CompleteDrainRequest) =>
    postData<{ drain: T.NodeDrainOperation }>(`/v1/fleet/drains/${id}/complete`, payload),

  // 27. SIEM & Forensics
  listSiemConnectors: () => getData<{ connectors: T.SiemConnector[] }>('/v1/siem/connectors'),
  configureSiemConnector: (payload: T.ConfigureSiemConnectorRequest) =>
    postData<{ connector: T.SiemConnector }>('/v1/siem/connectors', payload),
  listForensicsSnapshots: () =>
    getData<{ snapshots: T.ForensicsSnapshot[] }>('/v1/forensics/snapshots'),
  lockForensicsSnapshot: (payload: T.LockForensicsSnapshotRequest) =>
    postData<{ snapshot: T.ForensicsSnapshot }>('/v1/forensics/snapshots', payload),

  // 28. Post-Quantum Cryptography
  getPqTlsPolicy: () => getData<{ policy: T.PqTlsPolicy }>('/v1/pq/tls-policy'),
  upsertPqTlsPolicy: (payload: T.UpsertPqTlsPolicyRequest) =>
    putData<{ policy: T.PqTlsPolicy }>('/v1/pq/tls-policy', payload),
  listPqSpiffeRotations: () =>
    getData<{ rotations: T.PqSpiffeCertRotation[] }>('/v1/pq/spiffe-rotations'),
  rotatePqSpiffeCert: (payload: T.RotatePqSpiffeCertRequest) =>
    postData<{ rotation: T.PqSpiffeCertRotation }>('/v1/pq/spiffe-rotations', payload),

  // 29. Confidential Computing TEE
  listConfidentialEnclaves: () =>
    getData<{ enclaves: T.ConfidentialEnclave[] }>('/v1/confidential/enclaves'),
  registerConfidentialEnclave: (payload: T.RegisterEnclaveRequest) =>
    postData<{ enclave: T.ConfidentialEnclave }>('/v1/confidential/enclaves', payload),
  attestConfidentialEnclave: (id: string, payload: T.AttestEnclaveRequest) =>
    postData<{ report: T.TeeAttestationReport; enclave: T.ConfidentialEnclave }>(
      `/v1/confidential/enclaves/${id}/attest`,
      payload,
    ),

  // 30. Airgap Sync
  listAirgapBundles: () => getData<{ bundles: T.AirgapBundle[] }>('/v1/airgap/bundles'),
  exportAirgapBundle: (payload: T.ExportAirgapBundleRequest) =>
    postData<{ bundle: T.AirgapBundle }>('/v1/airgap/bundles', payload),
  importAirgapBundle: (id: string, payload: T.ImportAirgapBundleRequest) =>
    postData<{ receipt: T.OfflineSyncReceipt; bundle: T.AirgapBundle }>(
      `/v1/airgap/bundles/${id}/import`,
      payload,
    ),

  // 31. eBPF Guard
  listEbpfPolicies: () => getData<{ policies: T.EbpfRuntimePolicy[] }>('/v1/ebpf/policies'),
  upsertEbpfPolicy: (payload: T.UpsertEbpfPolicyRequest) =>
    postData<{ policy: T.EbpfRuntimePolicy }>('/v1/ebpf/policies', payload),
  recordEbpfEvent: (payload: T.RecordEbpfEventRequest) =>
    postData<{ event: T.EbpfBlockedEvent }>('/v1/ebpf/events', payload),

  // 32. IaC Parity
  listIacResources: () => getData<{ resources: T.IacResourceState[] }>('/v1/iac/resources'),
  applyIacResource: (payload: T.ApplyIacResourceRequest) =>
    postData<{ resource: T.IacResourceState }>('/v1/iac/resources', payload),
  detectIacDrift: (id: string, payload: T.DetectIacDriftRequest) =>
    postData<{ drift: T.IacDriftCheck; resource: T.IacResourceState }>(
      `/v1/iac/resources/${id}/drift`,
      payload,
    ),

  // 33. Policy Engine
  listAdmissionPolicies: () => getData<{ policies: T.AdmissionPolicy[] }>('/v1/policy/admission'),
  upsertAdmissionPolicy: (payload: T.UpsertAdmissionPolicyRequest) =>
    postData<{ policy: T.AdmissionPolicy }>('/v1/policy/admission', payload),
  evaluateAdmissionPolicy: (payload: T.EvaluateAdmissionPolicyRequest) =>
    postData<{ evaluation: T.PolicyEvaluationResult }>('/v1/policy/evaluate', payload),

  // 34. Deep Observability
  listProfiles: (query?: T.ListProfilesQuery) =>
    getData<{ profiles: T.ContinuousProfileSample[] }>('/v1/observability/profiles', {
      trace_id: query?.trace_id,
      service_name: query?.service_name,
    }),
  recordProfile: (payload: T.RecordProfileRequest) =>
    postData<{ profile: T.ContinuousProfileSample }>('/v1/observability/profiles', payload),
  evaluateSloBurn: (payload: T.SloBurnRequest) =>
    postData<{ policy: T.SloBurnPolicy; evaluation: T.SloBurnEvaluation }>(
      '/v1/observability/slo-burn',
      payload,
    ),

  // 35. Live Volume Migration
  listLiveVolumeMigrations: () =>
    getData<{ migrations: T.LiveVolumeMigration[] }>('/v1/migrations/live-volumes'),
  startLiveVolumeMigration: (payload: T.StartLiveVolumeMigrationRequest) =>
    postData<{ migration: T.LiveVolumeMigration }>('/v1/migrations/live-volumes', payload),
  cutoverLiveVolumeMigration: (id: string, payload: T.CutoverLiveVolumeMigrationRequest) =>
    postData<{ migration: T.LiveVolumeMigration }>(
      `/v1/migrations/live-volumes/${id}/cutover`,
      payload,
    ),

  // 36. SLSA L4 & VEX
  recordSlsaL4: (payload: T.RecordSlsaL4Request) =>
    postData<{ attestation: T.SlsaAttestationL4 }>('/v1/supply-chain/slsa-l4', payload),
  recordVex: (payload: T.RecordVexRequest) =>
    postData<{ advisory: T.VexAdvisory }>('/v1/supply-chain/vex', payload),
  verifySupplyChain: (payload: T.VerifySupplyChainRequest) =>
    postData<{ decision: T.SupplyChainGateDecision }>('/v1/supply-chain/verify', payload),

  // 37. Chaos & Pentest Signoff
  recordChaosCert: (payload: T.RecordChaosCertRequest) =>
    postData<{ drill: T.ChaosCertificationDrill }>('/v1/security/chaos-cert', payload),
  recordPentestFinding: (payload: T.RecordPentestFindingRequest) =>
    postData<{ finding: T.PentestFinding }>('/v1/security/pentest-findings', payload),
  remediatePentestFinding: (id: string, payload: T.RemediateFindingRequest) =>
    postData<{ finding: T.PentestFinding }>(
      `/v1/security/pentest-findings/${id}/remediate`,
      payload,
    ),
  getSecuritySignoff: () =>
    getData<{ signoff: T.SecuritySignoffReport }>('/v1/security/signoff'),

  // 38. GA v3.0 Release Gate
  recordGaV3Benchmark: (payload: T.RecordGaV3BenchmarkRequest) =>
    postData<{ benchmark: T.GaV3ScaleBenchmark }>('/v1/ga-v3/benchmarks', payload),
  recordGaV3DrDrill: (payload: T.RecordGaV3DrDrillRequest) =>
    postData<{ dr_drill: T.GaV3ContinentDrDrill }>('/v1/ga-v3/dr-drills', payload),
  recordGaV3Signoff: (payload: T.GaV3SignoffRequest) =>
    postData<{ signoff: T.GaV3ReleaseSignoff }>('/v1/ga-v3/signoff', payload),
  getGaV3Status: () => getData<{ status: T.GaV3StatusSummary }>('/v1/ga-v3/status'),

  // 39. GameDay & Red-Team v4 Hardening
  recordGameDayV2: (payload: T.RecordGameDayV2Request) =>
    postData<{ gameday: T.ChaosGameDayV2 }>('/v1/hardening/gameday-v2', payload),
  recordRedTeamExercise: (payload: T.RecordRedTeamRequest) =>
    postData<{ exercise: T.RedTeamExercise }>('/v1/hardening/redteam', payload),
  getV4HardeningGate: () =>
    getData<{ gate: T.V4HardeningGateReport }>('/v1/hardening/v4-gate'),

  // 40. GA v4.0 Planet-Scale Release Gate
  recordGaV4Benchmark: (payload: T.RecordGaV4BenchmarkRequest) =>
    postData<{ benchmark: T.GaV4PlanetBenchmark }>('/v1/ga-v4/benchmarks', payload),
  recordGaV4Signoff: (payload: T.GaV4SignoffRequest) =>
    postData<{ signoff: T.GaV4ReleaseSignoff }>('/v1/ga-v4/signoff', payload),
  getGaV4Status: () => getData<{ status: T.GaV4StatusSummary }>('/v1/ga-v4/status'),
};

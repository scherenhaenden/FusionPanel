import { describe, it, expect, beforeEach, vi } from 'vitest';
import { render, screen } from '@testing-library/svelte';
import { api, apiClient, v3v4Api } from '$lib/api';
import { v3v4Api as directV3v4Api } from '$lib/api/v3v4';
import DashboardLayout from '$lib/components/layout/DashboardLayout.svelte';

describe('Sprint 102: v2.1-v4.0 API Foundation & Navigation Shell', () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    localStorage.clear();
  });

  it('re-exports v3v4Api from $lib/api/index.ts', () => {
    expect(v3v4Api).toBe(directV3v4Api);
    expect(typeof v3v4Api.listGeoPolicies).toBe('function');
    expect(typeof v3v4Api.getGaV4Status).toBe('function');
  });

  it('calls exact /v1/* GET, POST, and PUT endpoints across all 40 Sprint 51-90 domains', async () => {
    const getSpy = vi.spyOn(apiClient, 'get').mockResolvedValue({ data: {} } as never);
    const postSpy = vi.spyOn(apiClient, 'post').mockResolvedValue({ data: {} } as never);
    const putSpy = vi.spyOn(apiClient, 'put').mockResolvedValue({ data: {} } as never);

    // 1. Geo DNS
    await v3v4Api.listGeoPolicies();
    await v3v4Api.upsertGeoPolicy({
      zone_id: 'z1',
      fqdn: 'app.example.com',
      mode: 'weighted_healthy',
      targets: [],
    });
    await v3v4Api.listPopProbes();
    await v3v4Api.recordPopProbe({ pop_id: 'iad', region: 'us-east', healthy: true, latency_ms: 12 });
    await v3v4Api.resolveGeoDns({ fqdn: 'app.example.com' });

    // 2. Zero Trust
    await v3v4Api.listSpiffeIdentities();
    await v3v4Api.registerSpiffeIdentity({
      spiffe_id: 'spiffe://fp/ns/prod/sa/api',
      trust_domain: 'fp',
      cert_serial: '01',
    });
    await v3v4Api.revokeSpiffeIdentity('id-1');
    await v3v4Api.getHardwarePolicy();
    await v3v4Api.upsertHardwarePolicy({ require_fido2_for_root: true, require_pkcs11_hsm: true });
    await v3v4Api.listBastionSessions();
    await v3v4Api.issueBastionSession({
      operator_id: 'op-1',
      target_node_id: 'n-1',
      reason: 'incident',
      ttl_seconds: 300,
      hardware_verified: true,
    });
    await v3v4Api.revokeBastionSession('bs-1');

    // 3. Object Storage
    await v3v4Api.listBuckets();
    await v3v4Api.createBucket({ name: 'logs', driver: 'minio', region: 'us-east' });
    await v3v4Api.updateBucketLifecycle('b-1', { worm_retention_days: 30 });
    await v3v4Api.listBucketKeys('b-1');
    await v3v4Api.issueBucketKey('b-1', { label: 'ci', permission: 'read_write' });
    await v3v4Api.revokeBucketKey('k-1');

    // 4. Compliance Automation
    await v3v4Api.listComplianceControls();
    await v3v4Api.recordComplianceControl({
      framework: 'soc2',
      control_code: 'CC6.1',
      title: 'Access Control',
      status: 'pass',
      evidence_summary: 'Verified',
    });
    await v3v4Api.listComplianceBundles();
    await v3v4Api.generateComplianceBundle({ framework: 'soc2' });

    // 5. Baremetal & Immutable OS
    await v3v4Api.listOsProfiles();
    await v3v4Api.createOsProfile({
      name: 'flatcar',
      image_uri: 'oci://os:1',
      sha256: 'abc',
      provision_format: 'ignition',
    });
    await v3v4Api.rollbackOsProfile('p-1');
    await v3v4Api.generateCloudInit({
      profile_id: 'p-1',
      hostname: 'bm-1',
      mac_address: '00:11:22:33:44:55',
      control_plane_url: 'https://cp.local',
    });
    await v3v4Api.completeBareMetalEnroll('e-1', { node_id: 'n-1' });

    // 6. Sovereign Edge
    await v3v4Api.listSovereignPops();
    await v3v4Api.registerSovereignPop({ pop_code: 'fra-1', region: 'eu-central', cache_capacity_mb: 1024 });
    await v3v4Api.partitionSovereignPop('pop-1', { cached_entries: 10, pending_mutations: 2 });
    await v3v4Api.resyncSovereignPop('pop-1', { target_revision: 5, deterministic_digest: 'sha' });

    // 7. HA Database Clusters
    await v3v4Api.listHaDbClusters();
    await v3v4Api.createHaDbCluster({ name: 'pg-ha', engine: 'postgres_patroni', primary_node_id: 'n-1' });
    await v3v4Api.addHaDbReplica('c-1', { node_id: 'n-2', region: 'us-west', replication_mode: 'sync' });
    await v3v4Api.failoverHaDbCluster('c-1', { target_replica_id: 'r-1', expected_epoch: 1 });
    await v3v4Api.pitrRestoreHaDbCluster('c-1', { target_timestamp: '2026-12-01T00:00:00Z', restored_cluster_name: 'pg-pitr' });

    // 8. Managed Brokers
    await v3v4Api.listBrokers();
    await v3v4Api.createBroker({ name: 'nats-1', engine: 'nats_jetstream', max_memory_mb: 512 });
    await v3v4Api.createBrokerAcl('br-1', { username: 'app', permissions: 'pub,sub' });
    await v3v4Api.recordBrokerTelemetry('br-1', { memory_used_pct: 40, queue_depth: 10, evictions_per_sec: 0 });

    // 9. Edge Functions & KV
    await v3v4Api.createEdgeKvNamespace({ name: 'cfg' });
    await v3v4Api.putEdgeKvEntry('ns-1', 'flag', { value: 'true' });
    await v3v4Api.getEdgeKvEntry('ns-1', 'flag');
    await v3v4Api.listEdgeFunctions();
    await v3v4Api.deployEdgeFunction({ name: 'auth', runtime: 'wasm', module_sha256: 'deadbeef' });
    await v3v4Api.invokeEdgeFunction('fn-1', { cold_start_ms: 4, duration_ms: 12 });

    // 10. OCI Registry
    await v3v4Api.listOciRepos();
    await v3v4Api.createOciRepo({ name: 'core/api' });
    await v3v4Api.pushOciArtifact('repo-1', { tag: 'v1', digest_sha256: 'sha256:1', cosign_signed: true });
    await v3v4Api.checkOciAdmission('repo-1', { digest_sha256: 'sha256:1' });

    // 11. GitOps
    await v3v4Api.listGitOpsApps();
    await v3v4Api.createGitOpsApp({ name: 'web', repo_url: 'https://git.local/web', target_revision: 'main' });
    await v3v4Api.reconcileGitOpsApp('app-1', { observed_revision: 'main', observed_5xx_rate_pct: 0 });

    // 12. GPU Inference
    await v3v4Api.listGpuSlices();
    await v3v4Api.allocateGpuSlice({ node_id: 'gpu-1', gpu_model: 'H100', partition_mode: 'mig', vram_gb: 40, compute_units: 4 });
    await v3v4Api.listInferenceEndpoints();
    await v3v4Api.deployInferenceEndpoint({ slice_id: 's-1', name: 'llama', engine: 'vllm', model_id: 'llama-3' });
    await v3v4Api.meterInferenceTokens('ep-1', { request_id: 'req-1', prompt_tokens: 100, completion_tokens: 50 });

    // 13. Distributed GPU Training
    await v3v4Api.listTrainJobs();
    await v3v4Api.submitTrainJob({ name: 'pretrain', nodes_required: 4, gpus_per_node: 8, fabric: 'infiniband_rdma' });
    await v3v4Api.recordTrainCheckpoint('job-1', { step: 1000, s3_checkpoint_uri: 's3://ckpt/1000' });

    // 14. Vector Store
    await v3v4Api.listVectorCollections();
    await v3v4Api.createVectorCollection({ name: 'docs', engine: 'qdrant_ha', dimensions: 1536 });
    await v3v4Api.ingestVectorCollection('col-1', { source_uri: 's3://docs', chunks_ingested: 500, p99_latency_ms: 14 });

    // 15. Agent Sandbox
    await v3v4Api.listAgentSandboxes();
    await v3v4Api.createAgentSandbox({ name: 'sbx-1', isolation: 'micro_vm', token_budget_limit: 50000 });
    await v3v4Api.executeAgentTool('sbx-1', { tool_name: 'fetch', target_host: 'api.local', estimated_tokens: 200 });

    // 16. FinOps
    await v3v4Api.listFinOpsCosts();
    await v3v4Api.recordFinOpsCost({
      project_name: 'core',
      resource_kind: 'vm',
      resource_id: 'vm-1',
      provider: 'aws',
      cost_cents: 1200,
      period_start: '2026-12-01',
      period_end: '2026-12-31',
    });
    await v3v4Api.registerSpotPlacement({
      workload_name: 'batch',
      primary_provider: 'aws',
      primary_region: 'us-east-1',
      on_demand_cents_per_hour: 100,
      spot_provider: 'gcp',
      spot_region: 'us-central1',
      spot_cents_per_hour: 40,
    });
    await v3v4Api.listRightsizing();
    await v3v4Api.generateRightsizing({
      workload_name: 'api',
      current_instance_type: 'c6i.2xlarge',
      cpu_utilization_pct: 15,
      memory_utilization_pct: 25,
      current_monthly_cents: 25000,
    });

    // 17. AIOps
    await v3v4Api.listAnomalies();
    await v3v4Api.recordAnomaly({ target_id: 'n-1', metric_name: 'cpu', baseline_mean: 20, baseline_stddev: 5, observed_value: 95 });
    await v3v4Api.forecastCapacity({ target_id: 'n-1', resource_kind: 'disk', current_utilization_pct: 75, growth_rate_pct_per_hour: 1.5 });
    await v3v4Api.executeSelfHeal({ target_id: 'n-1', playbook: 'restart-agent' });

    // 18. Carbon-Aware
    await v3v4Api.listCarbonTelemetry();
    await v3v4Api.recordCarbonTelemetry({ region: 'eu-north-1', gco2_per_kwh: 25, renewable_pct: 96 });
    await v3v4Api.scheduleCarbonWorkload({ workload_name: 'etl', max_gco2_per_kwh: 100, deferrable: true });

    // 19. Capacity Marketplace
    await v3v4Api.listCapacityListings();
    await v3v4Api.publishCapacityListing({ node_id: 'n-1', gpu_model: 'H100', total_units: 8, price_cents_per_unit_hour: 250, region: 'eu-west' });
    await v3v4Api.submitCapacityBid('lst-1', { requested_units: 2, max_price_cents_per_unit_hour: 300 });

    // 20. Billing v2
    await v3v4Api.createBillingCommitment({ plan_name: 'enterprise', committed_cents: 100000, tier_discount_pct: 15 });
    await v3v4Api.listBillingInvoices();
    await v3v4Api.rateUsage({ commitment_id: 'cm-1', metric_kind: 'inference_tokens', quantity: 1000 });

    // 21. Developer Portal & PWA
    await v3v4Api.listPortalMarketplace();
    await v3v4Api.publishPortalItem({ slug: 'postgres', title: 'PostgreSQL', category: 'db', version: '16.0', manifest_url: 'https://fp.local/pg.json' });
    await v3v4Api.upsertPwaManifest({ domain: 'panel.local', app_name: 'FusionPanel', short_name: 'FP', theme_color: '#2563eb', background_color: '#ffffff' });
    await v3v4Api.registerPushSubscription({ endpoint: 'https://push.local/1', p256dh_key: 'k', auth_secret: 's' });

    // 22. Multi-Org Federation
    await v3v4Api.listFederationDelegations();
    await v3v4Api.grantFederationDelegation({ child_org_id: 'org-2', role: 'admin' });
    await v3v4Api.revokeFederationDelegation('del-1');
    await v3v4Api.createCrossOrgLink({ target_org_id: 'org-2', resource_kind: 'bucket', resource_id: 'b-1', access_mode: 'ro' });
    await v3v4Api.issueConsolidatedInvoice({ billing_period: '2026-12', child_org_ids: ['org-2'], total_amount_cents: 50000 });

    // 23. Cellular Architecture
    await v3v4Api.listCells();
    await v3v4Api.registerCell({ cell_name: 'cell-1', region: 'us-east', endpoint_url: 'https://cell1.local', max_node_capacity: 1000 });
    await v3v4Api.upsertCellDirectoryEntry({ resource_key: 'tenant-1', preferred_region: 'us-east' });
    await v3v4Api.simulateCells10k({ total_nodes: 10000, max_nodes_per_cell: 1000 });

    // 24. 50k Mesh
    await v3v4Api.listSuperCells();
    await v3v4Api.registerSuperCell({ name: 'na-super', continent: 'NA', region_cells: 10, node_capacity: 50000, site_capacity: 500 });
    await v3v4Api.runBenchmark50k({ nodes_simulated: 50000, sites_simulated: 500, gossip_rounds: 8, convergence_ms: 420, p99_sync_latency_ms: 95, converged: true });

    // 25. Active-Active Consensus
    await v3v4Api.listConsensusRegions();
    await v3v4Api.registerConsensusRegion({ region_code: 'us-east', endpoint_url: 'https://us-east.local', is_leader: true });
    await v3v4Api.commitConsensusWrite({ region_id: 'r-1', resource_key: 'k', payload_hash: 'h' });
    await v3v4Api.fenceConsensusRegion('r-1', { reason: 'split-brain' });

    // 26. Kernel Livepatch & Drains
    await v3v4Api.listLivepatches();
    await v3v4Api.applyLivepatch({ node_name: 'n-1', kernel_version: '6.8.0', patch_id: 'lp-1' });
    await v3v4Api.startNodeDrain({ node_name: 'n-1', reason: 'maintenance' });
    await v3v4Api.completeNodeDrain('dr-1', { health_gate_passed: true, health_summary: 'ok' });

    // 27. SIEM & Forensics
    await v3v4Api.listSiemConnectors();
    await v3v4Api.configureSiemConnector({ name: 'splunk-prod', platform: 'splunk', endpoint_url: 'https://splunk.local', auth_token: 'tok' });
    await v3v4Api.listForensicsSnapshots();
    await v3v4Api.lockForensicsSnapshot({ workload_id: 'w-1', incident_ref: 'INC-1', memory_payload: 'm', disk_payload: 'd', legal_hold_until: '2027-01-01T00:00:00Z' });

    // 28. Post-Quantum Cryptography
    await v3v4Api.getPqTlsPolicy();
    await v3v4Api.upsertPqTlsPolicy({ kem_algorithm: 'ml_kem768_x25519', require_hybrid_pq: true });
    await v3v4Api.listPqSpiffeRotations();
    await v3v4Api.rotatePqSpiffeCert({ spiffe_id: 'spiffe://fp/api', kem_algorithm: 'ml_kem768_x25519', previous_serial: '01', new_serial: '02' });

    // 29. Confidential TEE
    await v3v4Api.listConfidentialEnclaves();
    await v3v4Api.registerConfidentialEnclave({ name: 'enc-1', architecture: 'amd_sev_snp', expected_measurement: 'm1', sealed_secret_ref: 'sec-1' });
    await v3v4Api.attestConfidentialEnclave('enc-1', { observed_measurement: 'm1', quote_signature_valid: true, tcb_version: '1.55' });

    // 30. Airgap Sync
    await v3v4Api.listAirgapBundles();
    await v3v4Api.exportAirgapBundle({ bundle_name: 'b1', source_cluster: 'c1', target_cluster: 'c2', payload_json: '{}', signing_key_id: 'k1' });
    await v3v4Api.importAirgapBundle('b-1', { observed_payload_sha256: 'p', observed_signature_sha256: 's', imported_by_node: 'n1' });

    // 31. eBPF Guard
    await v3v4Api.listEbpfPolicies();
    await v3v4Api.upsertEbpfPolicy({ workload_id: 'w1', mode: 'enforce', blocked_syscalls: ['ptrace'] });
    await v3v4Api.recordEbpfEvent({ workload_id: 'w1', syscall_name: 'ptrace' });

    // 32. IaC Parity
    await v3v4Api.listIacResources();
    await v3v4Api.applyIacResource({ engine: 'open_tofu', resource_kind: 'bucket', resource_name: 'logs', api_version: 'v1', desired_spec_hash: 'h1' });
    await v3v4Api.detectIacDrift('res-1', { observed_spec_hash: 'h2', apply_fix: true });

    // 33. Policy Engine
    await v3v4Api.listAdmissionPolicies();
    await v3v4Api.upsertAdmissionPolicy({ name: 'no-root', language: 'cel', enforcement: 'enforce', target_surface: 'container', expression: 'user != 0' });
    await v3v4Api.evaluateAdmissionPolicy({ policy_id: 'pol-1', surface: 'container', input: { user: 1000 } });

    // 34. Deep Observability
    await v3v4Api.listProfiles({ service_name: 'api' });
    await v3v4Api.recordProfile({ service_name: 'api', trace_id: 't1', span_id: 's1', stack_frames: 'main;handle', cpu_ns: 12000 });
    await v3v4Api.evaluateSloBurn({ service_name: 'api', objective_pct: 99.9 });

    // 35. Live Volume Migration
    await v3v4Api.listLiveVolumeMigrations();
    await v3v4Api.startLiveVolumeMigration({ workload_name: 'db', volume_name: 'pgdata', source_region: 'us-east', target_region: 'us-west', driver: 'ceph_rbd_mirror', volume_size_gb: 200 });
    await v3v4Api.cutoverLiveVolumeMigration('mig-1', { mirror_in_sync: true, mirror_lag_bytes: 0 });

    // 36. SLSA L4 & VEX
    await v3v4Api.recordSlsaL4({ artifact_digest: 'sha256:abc', builder_id: 'gh', source_uri: 'https://git.local', hermetic: true, reproducible: true, two_person_reviewed: true });
    await v3v4Api.recordVex({ artifact_digest: 'sha256:abc', cve_id: 'CVE-2026-0001', status: 'not_affected' });
    await v3v4Api.verifySupplyChain({ artifact_digest: 'sha256:abc' });

    // 37. Chaos & Pentest
    await v3v4Api.recordChaosCert({ drill_name: 'az-loss', target_cells: ['c1'], fault_injected: 'network_partition', rto_seconds: 15 });
    await v3v4Api.recordPentestFinding({ cve_id: 'CVE-2026-1111', title: 'Test', component: 'api', severity: 'low' });
    await v3v4Api.remediatePentestFinding('f-1', { remediation_note: 'patched' });
    await v3v4Api.getSecuritySignoff();

    // 38. GA v3.0
    await v3v4Api.recordGaV3Benchmark({ nodes_simulated: 10000, sites_simulated: 100, p99_latency_ms: 45 });
    await v3v4Api.recordGaV3DrDrill({ continents: ['NA', 'EU'], rto_seconds: 20, rpo_seconds: 0 });
    await v3v4Api.recordGaV3Signoff({ signed_by: 'release-eng', pentest_remediated: true });
    await v3v4Api.getGaV3Status();

    // 39. GameDay & Red-Team
    await v3v4Api.recordGameDayV2({ scenario_name: 'region-fail', scenario_type: 'active_active', target_regions: ['us-east'], rto_seconds: 10, rpo_seconds: 0 });
    await v3v4Api.recordRedTeamExercise({ exercise_name: 'ai-escape', domain: 'ai', attack_vector: 'prompt', findings_summary: 'blocked' });
    await v3v4Api.getV4HardeningGate();

    // 40. GA v4.0
    await v3v4Api.recordGaV4Benchmark({ nodes_simulated: 50000, sites_simulated: 500, p99_latency_ms: 85, active_active_dr_verified: true });
    await v3v4Api.recordGaV4Signoff({ signed_by: 'release-eng', active_active_dr_verified: true });
    await v3v4Api.getGaV4Status();

    expect(getSpy).toHaveBeenCalledWith('/v1/dns/geo-policies', undefined);
    expect(getSpy).toHaveBeenCalledWith('/v1/observability/profiles', {
      params: { trace_id: undefined, service_name: 'api' },
    });
    expect(getSpy).toHaveBeenCalledWith('/v1/ga-v4/status', undefined);
    expect(postSpy).toHaveBeenCalledWith('/v1/ga-v4/signoff', {
      signed_by: 'release-eng',
      active_active_dr_verified: true,
    });
    expect(putSpy).toHaveBeenCalledWith('/v1/pq/tls-policy', {
      kem_algorithm: 'ml_kem768_x25519',
      require_hybrid_pq: true,
    });
    expect(getSpy.mock.calls.length).toBe(49);
    expect(postSpy.mock.calls.length).toBeGreaterThanOrEqual(70);
    expect(putSpy.mock.calls.length).toBe(5);
  });

  it('renders all 8 new v2.1-v4.0 navigation links in DashboardLayout while preserving existing nav links', () => {
    vi.spyOn(api, 'getWhiteLabelProfile').mockResolvedValue({
      id: 'wl-1',
      tenant_id: 't-1',
      reseller_id: null,
      brand_name: 'FusionPanel',
      primary_color: '#2563eb',
      logo_url: null,
      custom_domain: null,
      support_email: null,
      footer_text: null,
      updated_at: '2026-12-18T00:00:00Z',
    });

    render(DashboardLayout);

    // Existing nav links (must keep exact accessible names for acceptance.spec.mjs)
    for (const label of [
      'Dashboard',
      'Websites',
      'Databases',
      'DNS',
      'Mail',
      'Backups',
      'Files',
      'Cron Jobs',
      'Security',
      'Administration',
      'Nodes',
      'Jobs',
      'Containers',
      'Deployments',
      'WordPress',
      'Migrations',
      'Observability',
    ]) {
      expect(screen.getByRole('link', { name: label })).toBeInTheDocument();
    }

    // New Sprint 102 v2.1-v4.0 nav links
    const newNav: Array<[string, string]> = [
      ['Edge & Zero-Trust', '/edge-cloud'],
      ['Managed PaaS', '/managed-paas'],
      ['AI & GPU', '/ai-platform'],
      ['FinOps & Green', '/finops-green'],
      ['Portal & Mesh', '/portal-federation'],
      ['Fleet & PQ Security', '/fleet-security'],
      ['Governance & IaC', '/governance-ops'],
      ['Release Gates v3/v4', '/release-gates'],
    ];

    for (const [label, href] of newNav) {
      const link = screen.getByRole('link', { name: label });
      expect(link).toBeInTheDocument();
      expect(link).toHaveAttribute('href', href);
    }
  });
});

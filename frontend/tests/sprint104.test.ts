import { describe, it, expect, beforeEach, vi } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/svelte';
import { v3v4Api } from '$lib/api';
import ManagedPaasPage from '../src/routes/managed-paas/+page.svelte';

function mockEmptyLists() {
  vi.spyOn(v3v4Api, 'listHaDbClusters').mockResolvedValue({ clusters: [] });
  vi.spyOn(v3v4Api, 'listBrokers').mockResolvedValue({ brokers: [] });
  vi.spyOn(v3v4Api, 'listEdgeFunctions').mockResolvedValue({ functions: [] });
  vi.spyOn(v3v4Api, 'listOciRepos').mockResolvedValue({ repositories: [] });
  vi.spyOn(v3v4Api, 'listGitOpsApps').mockResolvedValue({ apps: [] });
}

describe('Sprint 104: Managed PaaS Console (/managed-paas)', () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    localStorage.clear();
  });

  it('loads all 5 Managed PaaS modules on mount and renders error banner on failure', async () => {
    vi.spyOn(v3v4Api, 'listHaDbClusters').mockRejectedValue(new Error('Backend unavailable'));
    vi.spyOn(v3v4Api, 'listBrokers').mockResolvedValue({ brokers: [] });
    vi.spyOn(v3v4Api, 'listEdgeFunctions').mockResolvedValue({ functions: [] });
    vi.spyOn(v3v4Api, 'listOciRepos').mockResolvedValue({ repositories: [] });
    vi.spyOn(v3v4Api, 'listGitOpsApps').mockResolvedValue({ apps: [] });

    render(ManagedPaasPage);

    expect(screen.getByRole('heading', { name: 'Managed PaaS Console' })).toBeInTheDocument();
    await waitFor(() => {
      expect(screen.getByRole('alert')).toHaveTextContent('Backend unavailable');
    });
  });

  it('S56 HA Database Clusters: lists, creates cluster, adds replica, fails over, and runs PITR restore', async () => {
    const initialCluster = {
      id: 'c-1',
      tenant_id: 't-1',
      name: 'pg-primary',
      engine: 'postgres_patroni' as const,
      primary_node_id: 'node-1',
      wal_archiving_enabled: true,
      failover_epoch: 1,
      created_at: '2026-12-18T00:00:00Z',
      updated_at: '2026-12-18T00:00:00Z',
    };
    const newCluster = {
      ...initialCluster,
      id: 'c-2',
      name: 'galera-eu',
      engine: 'mariadb_galera' as const,
      primary_node_id: 'node-9',
      failover_epoch: 0,
    };

    vi.spyOn(v3v4Api, 'listHaDbClusters').mockResolvedValue({ clusters: [initialCluster] });
    vi.spyOn(v3v4Api, 'listBrokers').mockResolvedValue({ brokers: [] });
    vi.spyOn(v3v4Api, 'listEdgeFunctions').mockResolvedValue({ functions: [] });
    vi.spyOn(v3v4Api, 'listOciRepos').mockResolvedValue({ repositories: [] });
    vi.spyOn(v3v4Api, 'listGitOpsApps').mockResolvedValue({ apps: [] });

    const createSpy = vi.spyOn(v3v4Api, 'createHaDbCluster').mockResolvedValue({ cluster: newCluster });
    const replicaSpy = vi.spyOn(v3v4Api, 'addHaDbReplica').mockResolvedValue({
      replica: {
        id: 'rep-1',
        cluster_id: 'c-1',
        tenant_id: 't-1',
        node_id: 'node-2',
        region: 'us-east-1',
        replication_mode: 'sync',
        lag_bytes: 0,
        promoted: false,
        created_at: '2026-12-18T00:00:00Z',
      },
    });
    const failoverSpy = vi.spyOn(v3v4Api, 'failoverHaDbCluster').mockResolvedValue({
      cluster: { ...initialCluster, primary_node_id: 'node-2', failover_epoch: 2 },
    });
    const pitrSpy = vi.spyOn(v3v4Api, 'pitrRestoreHaDbCluster').mockResolvedValue({
      restore: {
        id: 'pitr-1',
        cluster_id: 'c-1',
        tenant_id: 't-1',
        target_timestamp: '2026-12-18T00:00:00Z',
        restored_cluster_name: 'pg-restored',
        status: 'restoring',
        created_at: '2026-12-18T00:00:00Z',
      },
    });

    render(ManagedPaasPage);
    await waitFor(() => expect(screen.getByRole('cell', { name: 'pg-primary' })).toBeInTheDocument());

    await fireEvent.input(screen.getByLabelText('Cluster Name'), { target: { value: 'galera-eu' } });
    await fireEvent.change(screen.getByLabelText('Engine'), { target: { value: 'mariadb_galera' } });
    await fireEvent.input(screen.getByLabelText('Primary Node ID'), { target: { value: 'node-9' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Create Cluster' }));

    await waitFor(() => expect(createSpy).toHaveBeenCalledWith({
      name: 'galera-eu',
      engine: 'mariadb_galera',
      primary_node_id: 'node-9',
      wal_archiving_enabled: true,
    }));
    expect(screen.getByRole('cell', { name: 'galera-eu' })).toBeInTheDocument();

    await fireEvent.input(screen.getByLabelText('Replica Node ID'), { target: { value: 'node-2' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Add Replica' }));
    await waitFor(() => expect(replicaSpy).toHaveBeenCalled());

    await fireEvent.click(screen.getByRole('button', { name: 'Execute Failover' }));
    await waitFor(() => expect(failoverSpy).toHaveBeenCalledWith('c-1', {
      target_replica_id: 'rep-1',
      expected_epoch: 1,
    }));

    await fireEvent.input(screen.getByLabelText('Restored Cluster Name'), {
      target: { value: 'pg-restored' },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Start PITR Restore' }));
    await waitFor(() => expect(pitrSpy).toHaveBeenCalled());
    expect(screen.getAllByText(/pg-restored/).length).toBeGreaterThan(0);
  });

  it('S57 Managed Brokers: creates broker, issues ACL with token, and records telemetry', async () => {
    mockEmptyLists();
    const broker = {
      id: 'br-1',
      tenant_id: 't-1',
      name: 'nats-core',
      engine: 'nats_jetstream' as const,
      sentinel_quorum: 3,
      tls_enforced: true,
      max_memory_mb: 1024,
      eviction_alert_pct: 85,
      created_at: '2026-12-18T00:00:00Z',
      updated_at: '2026-12-18T00:00:00Z',
    };

    const createBrokerSpy = vi.spyOn(v3v4Api, 'createBroker').mockResolvedValue({ broker });
    const createAclSpy = vi.spyOn(v3v4Api, 'createBrokerAcl').mockResolvedValue({
      acl: {
        id: 'acl-1',
        broker_id: 'br-1',
        tenant_id: 't-1',
        username: 'worker',
        permissions: 'pub,sub',
        revoked: false,
        created_at: '2026-12-18T00:00:00Z',
      },
      token: 'tok-secret-123',
    });
    const telemetrySpy = vi.spyOn(v3v4Api, 'recordBrokerTelemetry').mockResolvedValue({
      sample: {
        id: 'tel-1',
        broker_id: 'br-1',
        tenant_id: 't-1',
        memory_used_pct: 92,
        queue_depth: 500,
        evictions_per_sec: 14,
        eviction_alert_triggered: true,
        sampled_at: '2026-12-18T00:00:00Z',
      },
    });

    render(ManagedPaasPage);
    await waitFor(() => expect(v3v4Api.listBrokers).toHaveBeenCalled());

    await fireEvent.click(screen.getByRole('tab', { name: /Managed Brokers/ }));

    await fireEvent.input(screen.getByLabelText('Broker Name'), { target: { value: 'nats-core' } });
    await fireEvent.change(screen.getByLabelText('Broker Engine'), {
      target: { value: 'nats_jetstream' },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Create Broker' }));

    await waitFor(() => expect(createBrokerSpy).toHaveBeenCalled());
    expect(screen.getByRole('cell', { name: 'nats-core' })).toBeInTheDocument();

    await fireEvent.input(screen.getByLabelText('ACL Username'), { target: { value: 'worker' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Create ACL' }));
    await waitFor(() => expect(createAclSpy).toHaveBeenCalledWith('br-1', {
      username: 'worker',
      permissions: 'pub,sub',
    }));
    expect(screen.getByText('tok-secret-123')).toBeInTheDocument();

    await fireEvent.click(screen.getByRole('button', { name: 'Record Telemetry' }));
    await waitFor(() => expect(telemetrySpy).toHaveBeenCalled());
    expect(screen.getByText(/EVICTION ALERT TRIGGERED/)).toBeInTheDocument();
  });

  it('S58 Edge Functions & KV: deploys/invokes functions and manages KV namespaces & entries', async () => {
    mockEmptyLists();
    const fn = {
      id: 'fn-1',
      tenant_id: 't-1',
      name: 'auth-edge',
      runtime: 'wasm' as const,
      module_sha256: 'deadbeef',
      http_route: '/api/edge',
      cron_schedule: null,
      kv_namespace_id: 'ns-1',
      memory_limit_mb: 128,
      invocation_count: 0,
      last_cold_start_ms: 0,
      created_at: '2026-12-18T00:00:00Z',
      updated_at: '2026-12-18T00:00:00Z',
    };

    const deploySpy = vi.spyOn(v3v4Api, 'deployEdgeFunction').mockResolvedValue({ function: fn });
    const invokeSpy = vi.spyOn(v3v4Api, 'invokeEdgeFunction').mockResolvedValue({
      invocation: { status_code: 200, duration_ms: 12 },
      function: { ...fn, invocation_count: 1, last_cold_start_ms: 4 },
    });
    const nsSpy = vi.spyOn(v3v4Api, 'createEdgeKvNamespace').mockResolvedValue({
      namespace: { id: 'ns-1', tenant_id: 't-1', name: 'flags', created_at: '2026-12-18T00:00:00Z' },
    });
    const putSpy = vi.spyOn(v3v4Api, 'putEdgeKvEntry').mockResolvedValue({
      entry: {
        namespace_id: 'ns-1',
        tenant_id: 't-1',
        key: 'beta',
        value: 'on',
        updated_at: '2026-12-18T00:00:00Z',
      },
    });
    const getSpy = vi.spyOn(v3v4Api, 'getEdgeKvEntry').mockResolvedValue({
      entry: {
        namespace_id: 'ns-1',
        tenant_id: 't-1',
        key: 'beta',
        value: 'on',
        updated_at: '2026-12-18T00:00:00Z',
      },
    });

    render(ManagedPaasPage);
    await waitFor(() => expect(v3v4Api.listEdgeFunctions).toHaveBeenCalled());

    await fireEvent.click(screen.getByRole('tab', { name: /Edge Functions & KV/ }));

    await fireEvent.input(screen.getByLabelText('Namespace Name'), { target: { value: 'flags' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Create Namespace' }));
    await waitFor(() => expect(nsSpy).toHaveBeenCalledWith({ name: 'flags' }));

    await fireEvent.input(screen.getByLabelText('Function Name'), { target: { value: 'auth-edge' } });
    await fireEvent.input(screen.getByLabelText('Module SHA256'), { target: { value: 'deadbeef' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Deploy Function' }));
    await waitFor(() => expect(deploySpy).toHaveBeenCalled());
    expect(screen.getByRole('cell', { name: 'auth-edge' })).toBeInTheDocument();

    await fireEvent.click(screen.getByRole('button', { name: 'Invoke Function' }));
    await waitFor(() => expect(invokeSpy).toHaveBeenCalledWith('fn-1', {
      cold_start_ms: 4,
      duration_ms: 12,
      status_code: 200,
    }));

    await fireEvent.input(screen.getByLabelText('Put Key'), { target: { value: 'beta' } });
    await fireEvent.input(screen.getByLabelText('Put Value'), { target: { value: 'on' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Put KV Entry' }));
    await waitFor(() => expect(putSpy).toHaveBeenCalledWith('ns-1', 'beta', { value: 'on' }));

    await fireEvent.input(screen.getByLabelText('Get Key'), { target: { value: 'beta' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Get KV Entry' }));
    await waitFor(() => expect(getSpy).toHaveBeenCalledWith('ns-1', 'beta'));
  });

  it('S59 OCI Registry: creates repo, pushes artifact, and checks cosign/CVE admission', async () => {
    mockEmptyLists();
    const repo = {
      id: 'repo-1',
      tenant_id: 't-1',
      name: 'core/api',
      pull_through_upstream: 'ghcr.io',
      require_cosign: true,
      block_critical_cves: true,
      created_at: '2026-12-18T00:00:00Z',
      updated_at: '2026-12-18T00:00:00Z',
    };

    const createRepoSpy = vi.spyOn(v3v4Api, 'createOciRepo').mockResolvedValue({ repository: repo });
    const pushSpy = vi.spyOn(v3v4Api, 'pushOciArtifact').mockResolvedValue({
      artifact: {
        id: 'art-1',
        repository_id: 'repo-1',
        tenant_id: 't-1',
        tag: 'v1.0.0',
        digest_sha256: 'sha256:abc123',
        cosign_signed: true,
        cosign_key_id: 'key-1',
        critical_cves: 0,
        high_cves: 0,
        created_at: '2026-12-18T00:00:00Z',
      },
    });
    const admissionSpy = vi.spyOn(v3v4Api, 'checkOciAdmission').mockResolvedValue({
      decision: {
        allowed: true,
        reason: 'cosign_verified_zero_critical_cves',
        cosign_verified: true,
        critical_cves: 0,
      },
    });

    render(ManagedPaasPage);
    await waitFor(() => expect(v3v4Api.listOciRepos).toHaveBeenCalled());

    await fireEvent.click(screen.getByRole('tab', { name: /OCI Registry/ }));

    await fireEvent.input(screen.getByLabelText('Repository Name'), { target: { value: 'core/api' } });
    await fireEvent.input(screen.getByLabelText('Pull-Through Upstream'), {
      target: { value: 'ghcr.io' },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Create Repository' }));
    await waitFor(() => expect(createRepoSpy).toHaveBeenCalled());
    expect(screen.getByRole('cell', { name: 'core/api' })).toBeInTheDocument();

    await fireEvent.input(screen.getByLabelText('Digest SHA256'), {
      target: { value: 'sha256:abc123' },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Push Artifact' }));
    await waitFor(() => expect(pushSpy).toHaveBeenCalled());

    await fireEvent.click(screen.getByRole('button', { name: 'Check Admission' }));
    await waitFor(() => expect(admissionSpy).toHaveBeenCalledWith('repo-1', {
      digest_sha256: 'sha256:abc123',
    }));
    expect(screen.getAllByText(/cosign_verified_zero_critical_cves/).length).toBeGreaterThan(0);
  });

  it('S60 GitOps: creates GitOps app and reconciles drift & canary rollback', async () => {
    mockEmptyLists();
    const app = {
      id: 'app-1',
      tenant_id: 't-1',
      name: 'checkout-web',
      repo_url: 'https://git.internal/checkout',
      target_revision: 'main',
      synced_revision: 'main',
      auto_heal: true,
      canary_weight_pct: 10,
      max_5xx_rate_pct: 2,
      rolled_back: false,
      created_at: '2026-12-18T00:00:00Z',
      updated_at: '2026-12-18T00:00:00Z',
    };

    const createAppSpy = vi.spyOn(v3v4Api, 'createGitOpsApp').mockResolvedValue({ app });
    const reconcileSpy = vi.spyOn(v3v4Api, 'reconcileGitOpsApp').mockResolvedValue({
      app: { ...app, rolled_back: true, canary_weight_pct: 0 },
      run: {
        id: 'run-1',
        app_id: 'app-1',
        tenant_id: 't-1',
        drift_detected: true,
        auto_healed: true,
        observed_5xx_rate_pct: 5.5,
        canary_rolled_back: true,
        resulting_canary_weight_pct: 0,
        reconciled_at: '2026-12-18T00:00:00Z',
      },
    });

    render(ManagedPaasPage);
    await waitFor(() => expect(v3v4Api.listGitOpsApps).toHaveBeenCalled());

    await fireEvent.click(screen.getByRole('tab', { name: /GitOps/ }));

    await fireEvent.input(screen.getByLabelText('App Name'), { target: { value: 'checkout-web' } });
    await fireEvent.input(screen.getByLabelText('Repo URL'), {
      target: { value: 'https://git.internal/checkout' },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Create GitOps App' }));
    await waitFor(() => expect(createAppSpy).toHaveBeenCalled());
    expect(screen.getByRole('cell', { name: 'checkout-web' })).toBeInTheDocument();

    await fireEvent.input(screen.getByLabelText('Observed 5xx Rate %'), { target: { value: '5.5' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Reconcile App' }));
    await waitFor(() => expect(reconcileSpy).toHaveBeenCalledWith('app-1', {
      observed_revision: 'main',
      observed_5xx_rate_pct: 5.5,
    }));
    expect(screen.getByText('Rolled Back')).toBeInTheDocument();
  });
});

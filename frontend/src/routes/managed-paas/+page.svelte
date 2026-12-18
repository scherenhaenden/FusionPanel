<script lang="ts">
  import { onMount } from 'svelte';
  import DashboardLayout from '$lib/components/layout/DashboardLayout.svelte';
  import { v3v4Api } from '$lib/api';
  import type {
    BrokerAclRule,
    BrokerEngine,
    BrokerTelemetrySample,
    EdgeFunction,
    EdgeKvEntry,
    EdgeKvNamespace,
    GitOpsApp,
    GitOpsReconcileRun,
    HaDbCluster,
    HaDbEngine,
    HaDbPitrRestore,
    HaDbReplica,
    HaDbReplicationMode,
    IsolateRuntime,
    ManagedBroker,
    OciAdmissionDecision,
    OciArtifactManifest,
    OciRepository,
  } from '$lib/types/v3v4';

  type TabId = 'ha-db' | 'brokers' | 'edge' | 'oci' | 'gitops';

  const TABS: { id: TabId; label: string; subtitle: string }[] = [
    { id: 'ha-db', label: 'HA Database Clusters', subtitle: 'Patroni & Galera failover + PITR' },
    { id: 'brokers', label: 'Managed Brokers', subtitle: 'Redis, Valkey, NATS, RabbitMQ & ACLs' },
    { id: 'edge', label: 'Edge Functions & KV', subtitle: 'WASM / V8 isolates & KV store' },
    { id: 'oci', label: 'OCI Registry', subtitle: 'Repos, Cosign & CVE admission' },
    { id: 'gitops', label: 'GitOps', subtitle: 'Drift heal & canary rollback' },
  ];

  let activeTab = $state<TabId>('ha-db');
  let loading = $state(true);
  let busy = $state(false);
  let errorMsg = $state<string | null>(null);
  let noticeMsg = $state<string | null>(null);

  // S56: HA Database Clusters
  let clusters = $state<HaDbCluster[]>([]);
  let replicas = $state<HaDbReplica[]>([]);
  let pitrRestores = $state<HaDbPitrRestore[]>([]);
  let dbName = $state('');
  let dbEngine = $state<HaDbEngine>('postgres_patroni');
  let dbPrimaryNodeId = $state('');
  let dbWalArchiving = $state(true);
  let replicaClusterId = $state('');
  let replicaNodeId = $state('');
  let replicaRegion = $state('us-east-1');
  let replicaMode = $state<HaDbReplicationMode>('sync');
  let failoverClusterId = $state('');
  let failoverTargetReplicaId = $state('');
  let failoverExpectedEpoch = $state('0');
  let pitrClusterId = $state('');
  let pitrTimestamp = $state('2026-12-18T00:00:00Z');
  let pitrRestoredName = $state('');

  // S57: Managed Brokers
  let brokers = $state<ManagedBroker[]>([]);
  let brokerAcls = $state<{ acl: BrokerAclRule; token: string }[]>([]);
  let brokerTelemetry = $state<BrokerTelemetrySample[]>([]);
  let brokerName = $state('');
  let brokerEngine = $state<BrokerEngine>('redis_sentinel');
  let brokerQuorum = $state('3');
  let brokerMaxMemoryMb = $state('1024');
  let brokerEvictionPct = $state('85');
  let brokerTls = $state(true);
  let aclBrokerId = $state('');
  let aclUsername = $state('');
  let aclPermissions = $state('pub,sub');
  let telemetryBrokerId = $state('');
  let telemetryMemoryPct = $state('42');
  let telemetryQueueDepth = $state('12');
  let telemetryEvictions = $state('0');

  // S58: Edge Functions & KV
  let edgeFunctions = $state<EdgeFunction[]>([]);
  let kvNamespaces = $state<EdgeKvNamespace[]>([]);
  let lastKvEntry = $state<EdgeKvEntry | null>(null);
  let lastInvocation = $state<Record<string, unknown> | null>(null);
  let fnName = $state('');
  let fnRuntime = $state<IsolateRuntime>('wasm');
  let fnModuleSha = $state('');
  let fnHttpRoute = $state('/api/edge');
  let fnCron = $state('');
  let fnKvNamespaceId = $state('');
  let fnMemoryMb = $state('128');
  let invokeFnId = $state('');
  let invokeColdStartMs = $state('4');
  let invokeDurationMs = $state('12');
  let invokeStatusCode = $state('200');
  let kvNsName = $state('');
  let kvEntryNsId = $state('');
  let kvEntryKey = $state('');
  let kvEntryValue = $state('');
  let kvLookupNsId = $state('');
  let kvLookupKey = $state('');

  // S59: OCI Registry
  let ociRepos = $state<OciRepository[]>([]);
  let pushedArtifacts = $state<OciArtifactManifest[]>([]);
  let admissionDecision = $state<OciAdmissionDecision | null>(null);
  let repoName = $state('');
  let repoUpstream = $state('');
  let repoRequireCosign = $state(true);
  let repoBlockCritical = $state(true);
  let artifactRepoId = $state('');
  let artifactTag = $state('v1.0.0');
  let artifactDigest = $state('');
  let artifactCosignSigned = $state(true);
  let artifactCosignKeyId = $state('');
  let artifactCriticalCves = $state('0');
  let artifactHighCves = $state('0');
  let admissionRepoId = $state('');
  let admissionDigest = $state('');

  // S60: GitOps
  let gitopsApps = $state<GitOpsApp[]>([]);
  let reconcileRuns = $state<GitOpsReconcileRun[]>([]);
  let appName = $state('');
  let appRepoUrl = $state('');
  let appTargetRev = $state('main');
  let appAutoHeal = $state(true);
  let appCanaryWeight = $state('10');
  let appMax5xx = $state('2');
  let reconcileAppId = $state('');
  let reconcileObservedRev = $state('main');
  let reconcileObserved5xx = $state('0');

  function extractErr(err: unknown, fallback: string): string {
    const anyErr = err as {
      response?: { data?: { error?: { message?: string }; message?: string } };
      message?: string;
    };
    return (
      anyErr?.response?.data?.error?.message ||
      anyErr?.response?.data?.message ||
      anyErr?.message ||
      fallback
    );
  }

  function syncDefaultSelections() {
    if (clusters.length > 0) {
      if (!replicaClusterId) replicaClusterId = clusters[0].id;
      if (!failoverClusterId) {
        failoverClusterId = clusters[0].id;
        failoverExpectedEpoch = String(clusters[0].failover_epoch);
      }
      if (!pitrClusterId) pitrClusterId = clusters[0].id;
    }
    if (brokers.length > 0) {
      if (!aclBrokerId) aclBrokerId = brokers[0].id;
      if (!telemetryBrokerId) telemetryBrokerId = brokers[0].id;
    }
    if (edgeFunctions.length > 0 && !invokeFnId) {
      invokeFnId = edgeFunctions[0].id;
    }
    if (ociRepos.length > 0) {
      if (!artifactRepoId) artifactRepoId = ociRepos[0].id;
      if (!admissionRepoId) admissionRepoId = ociRepos[0].id;
    }
    if (gitopsApps.length > 0 && !reconcileAppId) {
      reconcileAppId = gitopsApps[0].id;
    }
  }

  async function loadAll() {
    loading = true;
    errorMsg = null;
    try {
      const [dbRes, brokerRes, fnRes, ociRes, gitopsRes] = await Promise.all([
        v3v4Api.listHaDbClusters(),
        v3v4Api.listBrokers(),
        v3v4Api.listEdgeFunctions(),
        v3v4Api.listOciRepos(),
        v3v4Api.listGitOpsApps(),
      ]);
      clusters = Array.isArray(dbRes?.clusters) ? dbRes.clusters : [];
      brokers = Array.isArray(brokerRes?.brokers) ? brokerRes.brokers : [];
      edgeFunctions = Array.isArray(fnRes?.functions) ? fnRes.functions : [];
      ociRepos = Array.isArray(ociRes?.repositories) ? ociRes.repositories : [];
      gitopsApps = Array.isArray(gitopsRes?.apps) ? gitopsRes.apps : [];
      syncDefaultSelections();
    } catch (err) {
      errorMsg = extractErr(err, 'Failed to load Managed PaaS resources.');
    } finally {
      loading = false;
    }
  }

  async function runAction(fallbackErr: string, fn: () => Promise<string>) {
    busy = true;
    errorMsg = null;
    noticeMsg = null;
    try {
      noticeMsg = await fn();
    } catch (err) {
      errorMsg = extractErr(err, fallbackErr);
    } finally {
      busy = false;
    }
  }

  onMount(() => {
    void loadAll();
  });

  // S56 handlers
  function handleCreateCluster(e: SubmitEvent) {
    e.preventDefault();
    void runAction('Failed to create HA database cluster.', async () => {
      const res = await v3v4Api.createHaDbCluster({
        name: dbName.trim(),
        engine: dbEngine,
        primary_node_id: dbPrimaryNodeId.trim(),
        wal_archiving_enabled: dbWalArchiving,
      });
      clusters = [res.cluster, ...clusters];
      dbName = '';
      dbPrimaryNodeId = '';
      syncDefaultSelections();
      return `Created HA cluster "${res.cluster.name}".`;
    });
  }

  function handleAddReplica(e: SubmitEvent) {
    e.preventDefault();
    void runAction('Failed to add replica.', async () => {
      const res = await v3v4Api.addHaDbReplica(replicaClusterId, {
        node_id: replicaNodeId.trim(),
        region: replicaRegion.trim(),
        replication_mode: replicaMode,
      });
      replicas = [res.replica, ...replicas];
      failoverTargetReplicaId = res.replica.id;
      replicaNodeId = '';
      return `Added ${res.replica.replication_mode} replica "${res.replica.node_id}".`;
    });
  }

  function handleFailover(e: SubmitEvent) {
    e.preventDefault();
    void runAction('Failed to execute cluster failover.', async () => {
      const res = await v3v4Api.failoverHaDbCluster(failoverClusterId, {
        target_replica_id: failoverTargetReplicaId.trim(),
        expected_epoch: Number(failoverExpectedEpoch),
      });
      clusters = clusters.map((c) => (c.id === res.cluster.id ? res.cluster : c));
      failoverExpectedEpoch = String(res.cluster.failover_epoch);
      return `Failover completed for "${res.cluster.name}" (epoch ${res.cluster.failover_epoch}).`;
    });
  }

  function handlePitrRestore(e: SubmitEvent) {
    e.preventDefault();
    void runAction('Failed to trigger PITR restore.', async () => {
      const res = await v3v4Api.pitrRestoreHaDbCluster(pitrClusterId, {
        target_timestamp: pitrTimestamp.trim(),
        restored_cluster_name: pitrRestoredName.trim(),
      });
      pitrRestores = [res.restore, ...pitrRestores];
      pitrRestoredName = '';
      return `Started PITR restore "${res.restore.restored_cluster_name}" (${res.restore.status}).`;
    });
  }

  // S57 handlers
  function handleCreateBroker(e: SubmitEvent) {
    e.preventDefault();
    void runAction('Failed to create managed broker.', async () => {
      const res = await v3v4Api.createBroker({
        name: brokerName.trim(),
        engine: brokerEngine,
        sentinel_quorum: Number(brokerQuorum),
        tls_enforced: brokerTls,
        max_memory_mb: Number(brokerMaxMemoryMb),
        eviction_alert_pct: Number(brokerEvictionPct),
      });
      brokers = [res.broker, ...brokers];
      brokerName = '';
      syncDefaultSelections();
      return `Created broker "${res.broker.name}" (${res.broker.engine}).`;
    });
  }

  function handleCreateBrokerAcl(e: SubmitEvent) {
    e.preventDefault();
    void runAction('Failed to create broker ACL.', async () => {
      const res = await v3v4Api.createBrokerAcl(aclBrokerId, {
        username: aclUsername.trim(),
        permissions: aclPermissions.trim(),
      });
      brokerAcls = [res, ...brokerAcls];
      aclUsername = '';
      return `Issued ACL for "${res.acl.username}".`;
    });
  }

  function handleRecordBrokerTelemetry(e: SubmitEvent) {
    e.preventDefault();
    void runAction('Failed to record broker telemetry.', async () => {
      const res = await v3v4Api.recordBrokerTelemetry(telemetryBrokerId, {
        memory_used_pct: Number(telemetryMemoryPct),
        queue_depth: Number(telemetryQueueDepth),
        evictions_per_sec: Number(telemetryEvictions),
      });
      brokerTelemetry = [res.sample, ...brokerTelemetry];
      return res.sample.eviction_alert_triggered
        ? 'Telemetry recorded: EVICTION ALERT TRIGGERED.'
        : 'Broker telemetry sample recorded.';
    });
  }

  // S58 handlers
  function handleDeployEdgeFunction(e: SubmitEvent) {
    e.preventDefault();
    void runAction('Failed to deploy edge function.', async () => {
      const res = await v3v4Api.deployEdgeFunction({
        name: fnName.trim(),
        runtime: fnRuntime,
        module_sha256: fnModuleSha.trim(),
        http_route: fnHttpRoute.trim() || null,
        cron_schedule: fnCron.trim() || null,
        kv_namespace_id: fnKvNamespaceId.trim() || null,
        memory_limit_mb: Number(fnMemoryMb),
      });
      edgeFunctions = [res.function, ...edgeFunctions];
      fnName = '';
      fnModuleSha = '';
      syncDefaultSelections();
      return `Deployed edge function "${res.function.name}" (${res.function.runtime}).`;
    });
  }

  function handleInvokeEdgeFunction(e: SubmitEvent) {
    e.preventDefault();
    void runAction('Failed to invoke edge function.', async () => {
      const res = await v3v4Api.invokeEdgeFunction(invokeFnId, {
        cold_start_ms: Number(invokeColdStartMs),
        duration_ms: Number(invokeDurationMs),
        status_code: Number(invokeStatusCode),
      });
      edgeFunctions = edgeFunctions.map((f) => (f.id === res.function.id ? res.function : f));
      lastInvocation = res.invocation;
      return `Invoked "${res.function.name}" (count ${res.function.invocation_count}).`;
    });
  }

  function handleCreateKvNamespace(e: SubmitEvent) {
    e.preventDefault();
    void runAction('Failed to create KV namespace.', async () => {
      const res = await v3v4Api.createEdgeKvNamespace({ name: kvNsName.trim() });
      kvNamespaces = [res.namespace, ...kvNamespaces];
      if (!kvEntryNsId) kvEntryNsId = res.namespace.id;
      if (!kvLookupNsId) kvLookupNsId = res.namespace.id;
      if (!fnKvNamespaceId) fnKvNamespaceId = res.namespace.id;
      kvNsName = '';
      return `Created KV namespace "${res.namespace.name}" (${res.namespace.id}).`;
    });
  }

  function handlePutKvEntry(e: SubmitEvent) {
    e.preventDefault();
    void runAction('Failed to put KV entry.', async () => {
      const res = await v3v4Api.putEdgeKvEntry(kvEntryNsId.trim(), kvEntryKey.trim(), {
        value: kvEntryValue,
      });
      lastKvEntry = res.entry;
      return `Stored KV key "${res.entry.key}".`;
    });
  }

  function handleGetKvEntry(e: SubmitEvent) {
    e.preventDefault();
    void runAction('Failed to fetch KV entry.', async () => {
      const res = await v3v4Api.getEdgeKvEntry(kvLookupNsId.trim(), kvLookupKey.trim());
      lastKvEntry = res.entry;
      return `Fetched KV key "${res.entry.key}".`;
    });
  }

  // S59 handlers
  function handleCreateOciRepo(e: SubmitEvent) {
    e.preventDefault();
    void runAction('Failed to create OCI repository.', async () => {
      const res = await v3v4Api.createOciRepo({
        name: repoName.trim(),
        pull_through_upstream: repoUpstream.trim() || null,
        require_cosign: repoRequireCosign,
        block_critical_cves: repoBlockCritical,
      });
      ociRepos = [res.repository, ...ociRepos];
      repoName = '';
      repoUpstream = '';
      syncDefaultSelections();
      return `Created OCI repository "${res.repository.name}".`;
    });
  }

  function handlePushOciArtifact(e: SubmitEvent) {
    e.preventDefault();
    void runAction('Failed to push OCI artifact.', async () => {
      const res = await v3v4Api.pushOciArtifact(artifactRepoId, {
        tag: artifactTag.trim(),
        digest_sha256: artifactDigest.trim(),
        cosign_signed: artifactCosignSigned,
        cosign_key_id: artifactCosignKeyId.trim() || null,
        critical_cves: Number(artifactCriticalCves),
        high_cves: Number(artifactHighCves),
      });
      pushedArtifacts = [res.artifact, ...pushedArtifacts];
      admissionDigest = res.artifact.digest_sha256;
      artifactDigest = '';
      return `Pushed artifact "${res.artifact.tag}" (${res.artifact.digest_sha256}).`;
    });
  }

  function handleCheckOciAdmission(e: SubmitEvent) {
    e.preventDefault();
    void runAction('Failed to check OCI admission.', async () => {
      const res = await v3v4Api.checkOciAdmission(admissionRepoId, {
        digest_sha256: admissionDigest.trim(),
      });
      admissionDecision = res.decision;
      return `Admission check: ${res.decision.allowed ? 'ALLOWED' : 'DENIED'} (${res.decision.reason}).`;
    });
  }

  // S60 handlers
  function handleCreateGitOpsApp(e: SubmitEvent) {
    e.preventDefault();
    void runAction('Failed to create GitOps app.', async () => {
      const res = await v3v4Api.createGitOpsApp({
        name: appName.trim(),
        repo_url: appRepoUrl.trim(),
        target_revision: appTargetRev.trim(),
        auto_heal: appAutoHeal,
        canary_weight_pct: Number(appCanaryWeight),
        max_5xx_rate_pct: Number(appMax5xx),
      });
      gitopsApps = [res.app, ...gitopsApps];
      appName = '';
      appRepoUrl = '';
      syncDefaultSelections();
      return `Created GitOps app "${res.app.name}".`;
    });
  }

  function handleReconcileGitOpsApp(e: SubmitEvent) {
    e.preventDefault();
    void runAction('Failed to reconcile GitOps app.', async () => {
      const res = await v3v4Api.reconcileGitOpsApp(reconcileAppId, {
        observed_revision: reconcileObservedRev.trim(),
        observed_5xx_rate_pct: Number(reconcileObserved5xx),
      });
      gitopsApps = gitopsApps.map((a) => (a.id === res.app.id ? res.app : a));
      reconcileRuns = [res.run, ...reconcileRuns];
      return res.run.canary_rolled_back
        ? `Reconciled "${res.app.name}": canary rolled back!`
        : `Reconciled "${res.app.name}" (drift: ${res.run.drift_detected ? 'yes' : 'no'}).`;
    });
  }
</script>

<DashboardLayout>
  <div class="space-y-6 text-slate-100">
    <div class="flex flex-wrap items-center justify-between gap-4">
      <div>
        <h1 class="text-2xl font-bold text-slate-900 dark:text-white">Managed PaaS Console</h1>
        <p class="mt-1 text-sm text-slate-600 dark:text-slate-400">
          HA Database Clusters, Managed Brokers, Edge Functions &amp; KV, OCI Registry with Cosign admission, and GitOps reconciliation.
        </p>
      </div>
      <button
        type="button"
        onclick={() => void loadAll()}
        disabled={loading || busy}
        class="rounded-lg border border-slate-700 bg-slate-800 px-3.5 py-2 text-xs font-medium text-slate-200 hover:bg-slate-700 disabled:opacity-50"
      >
        {loading ? 'Refreshing...' : 'Refresh All'}
      </button>
    </div>

    {#if loading}
      <div
        role="status"
        class="rounded-lg border border-slate-700 bg-slate-900/80 px-4 py-3 text-sm text-slate-300"
      >
        Loading Managed PaaS resources...
      </div>
    {/if}

    {#if errorMsg}
      <div
        role="alert"
        class="rounded-lg border border-rose-800 bg-rose-950/60 px-4 py-3 text-sm text-rose-200"
      >
        {errorMsg}
      </div>
    {/if}

    {#if noticeMsg}
      <div
        role="status"
        class="rounded-lg border border-emerald-800 bg-emerald-950/60 px-4 py-3 text-sm text-emerald-200"
      >
        {noticeMsg}
      </div>
    {/if}

    <div
      role="tablist"
      aria-label="Managed PaaS Modules"
      class="flex flex-wrap gap-2 border-b border-slate-800 pb-3"
    >
      {#each TABS as tab}
        <button
          type="button"
          role="tab"
          aria-selected={activeTab === tab.id}
          onclick={() => {
            activeTab = tab.id;
          }}
          class="rounded-lg border px-3.5 py-2 text-left text-xs transition {activeTab === tab.id
            ? 'border-sky-500 bg-sky-950/60 text-sky-200'
            : 'border-slate-800 bg-slate-900 text-slate-300 hover:border-slate-700 hover:text-white'}"
        >
          <div class="font-semibold">{tab.label}</div>
          <div class="text-[11px] opacity-75">{tab.subtitle}</div>
        </button>
      {/each}
    </div>

    <!-- Tab 1: HA Database Clusters (S56) -->
    {#if activeTab === 'ha-db'}
      <div role="tabpanel" aria-label="HA Database Clusters" class="space-y-6">
        <div class="rounded-xl border border-slate-800 bg-slate-900 p-4">
          <h2 class="mb-3 text-base font-semibold text-white">HA Database Clusters</h2>
          {#if clusters.length === 0}
            <p class="text-sm text-slate-400">No HA database clusters provisioned yet.</p>
          {:else}
            <div class="overflow-x-auto">
              <table class="w-full text-left text-sm">
                <thead class="border-b border-slate-800 text-xs uppercase text-slate-400">
                  <tr>
                    <th class="py-2 pr-4">Name</th>
                    <th class="py-2 pr-4">Engine</th>
                    <th class="py-2 pr-4">Primary Node</th>
                    <th class="py-2 pr-4">WAL Archiving</th>
                    <th class="py-2 pr-4">Failover Epoch</th>
                  </tr>
                </thead>
                <tbody class="divide-y divide-slate-800/70">
                  {#each clusters as c}
                    <tr>
                      <td class="py-2 pr-4 font-medium text-white">{c.name}</td>
                      <td class="py-2 pr-4 text-slate-300">{c.engine}</td>
                      <td class="py-2 pr-4 font-mono text-xs text-slate-300">{c.primary_node_id}</td>
                      <td class="py-2 pr-4 text-slate-300">
                        {c.wal_archiving_enabled ? 'Enabled' : 'Disabled'}
                      </td>
                      <td class="py-2 pr-4 text-slate-300">{c.failover_epoch}</td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            </div>
          {/if}
        </div>

        <div class="grid gap-6 lg:grid-cols-2">
          <form
            onsubmit={handleCreateCluster}
            class="space-y-3 rounded-xl border border-slate-800 bg-slate-900 p-4"
          >
            <h3 class="text-sm font-semibold text-white">Create HA Cluster</h3>
            <div>
              <label for="db-name" class="block text-xs text-slate-400">Cluster Name</label>
              <input
                id="db-name"
                bind:value={dbName}
                required
                placeholder="pg-prod-ha"
                class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-sm text-white"
              />
            </div>
            <div class="grid grid-cols-2 gap-3">
              <div>
                <label for="db-engine" class="block text-xs text-slate-400">Engine</label>
                <select
                  id="db-engine"
                  bind:value={dbEngine}
                  class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-sm text-white"
                >
                  <option value="postgres_patroni">postgres_patroni</option>
                  <option value="mariadb_galera">mariadb_galera</option>
                </select>
              </div>
              <div>
                <label for="db-primary-node" class="block text-xs text-slate-400">Primary Node ID</label>
                <input
                  id="db-primary-node"
                  bind:value={dbPrimaryNodeId}
                  required
                  placeholder="node-1"
                  class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-sm text-white"
                />
              </div>
            </div>
            <label class="flex items-center gap-2 text-xs text-slate-300">
              <input type="checkbox" bind:checked={dbWalArchiving} class="rounded border-slate-700" />
              Enable WAL Archiving (PITR)
            </label>
            <button
              type="submit"
              disabled={busy}
              class="rounded-lg bg-sky-600 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-sky-500 disabled:opacity-50"
            >
              Create Cluster
            </button>
          </form>

          <form
            onsubmit={handleAddReplica}
            class="space-y-3 rounded-xl border border-slate-800 bg-slate-900 p-4"
          >
            <h3 class="text-sm font-semibold text-white">Add Replica</h3>
            <div>
              <label for="replica-cluster" class="block text-xs text-slate-400">Target Cluster</label>
              <select
                id="replica-cluster"
                bind:value={replicaClusterId}
                required
                class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-sm text-white"
              >
                {#each clusters as c}
                  <option value={c.id}>{c.name}</option>
                {/each}
              </select>
            </div>
            <div class="grid grid-cols-3 gap-3">
              <div>
                <label for="replica-node" class="block text-xs text-slate-400">Replica Node ID</label>
                <input
                  id="replica-node"
                  bind:value={replicaNodeId}
                  required
                  placeholder="node-2"
                  class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-sm text-white"
                />
              </div>
              <div>
                <label for="replica-region" class="block text-xs text-slate-400">Region</label>
                <input
                  id="replica-region"
                  bind:value={replicaRegion}
                  required
                  class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-sm text-white"
                />
              </div>
              <div>
                <label for="replica-mode" class="block text-xs text-slate-400">Mode</label>
                <select
                  id="replica-mode"
                  bind:value={replicaMode}
                  class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-sm text-white"
                >
                  <option value="sync">sync</option>
                  <option value="async">async</option>
                </select>
              </div>
            </div>
            <button
              type="submit"
              disabled={busy || clusters.length === 0}
              class="rounded-lg bg-indigo-600 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-indigo-500 disabled:opacity-50"
            >
              Add Replica
            </button>
          </form>

          <form
            onsubmit={handleFailover}
            class="space-y-3 rounded-xl border border-slate-800 bg-slate-900 p-4"
          >
            <h3 class="text-sm font-semibold text-white">Promote Replica (Failover)</h3>
            <div>
              <label for="failover-cluster" class="block text-xs text-slate-400">Cluster</label>
              <select
                id="failover-cluster"
                bind:value={failoverClusterId}
                required
                class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-sm text-white"
              >
                {#each clusters as c}
                  <option value={c.id}>{c.name} (epoch {c.failover_epoch})</option>
                {/each}
              </select>
            </div>
            <div class="grid grid-cols-2 gap-3">
              <div>
                <label for="failover-replica" class="block text-xs text-slate-400">Target Replica ID</label>
                <input
                  id="failover-replica"
                  bind:value={failoverTargetReplicaId}
                  required
                  placeholder="rep-1"
                  class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-sm text-white"
                />
              </div>
              <div>
                <label for="failover-epoch" class="block text-xs text-slate-400">Expected Epoch</label>
                <input
                  id="failover-epoch"
                  type="number"
                  bind:value={failoverExpectedEpoch}
                  required
                  class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-sm text-white"
                />
              </div>
            </div>
            <button
              type="submit"
              disabled={busy || clusters.length === 0}
              class="rounded-lg bg-amber-600 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-amber-500 disabled:opacity-50"
            >
              Execute Failover
            </button>
          </form>

          <form
            onsubmit={handlePitrRestore}
            class="space-y-3 rounded-xl border border-slate-800 bg-slate-900 p-4"
          >
            <h3 class="text-sm font-semibold text-white">Point-in-Time Recovery (PITR)</h3>
            <div>
              <label for="pitr-cluster" class="block text-xs text-slate-400">Source Cluster</label>
              <select
                id="pitr-cluster"
                bind:value={pitrClusterId}
                required
                class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-sm text-white"
              >
                {#each clusters as c}
                  <option value={c.id}>{c.name}</option>
                {/each}
              </select>
            </div>
            <div class="grid grid-cols-2 gap-3">
              <div>
                <label for="pitr-timestamp" class="block text-xs text-slate-400">Target Timestamp</label>
                <input
                  id="pitr-timestamp"
                  bind:value={pitrTimestamp}
                  required
                  class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-sm text-white"
                />
              </div>
              <div>
                <label for="pitr-name" class="block text-xs text-slate-400">Restored Cluster Name</label>
                <input
                  id="pitr-name"
                  bind:value={pitrRestoredName}
                  required
                  placeholder="pg-pitr-restore"
                  class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-sm text-white"
                />
              </div>
            </div>
            <button
              type="submit"
              disabled={busy || clusters.length === 0}
              class="rounded-lg bg-emerald-600 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-emerald-500 disabled:opacity-50"
            >
              Start PITR Restore
            </button>
          </form>
        </div>

        {#if replicas.length > 0 || pitrRestores.length > 0}
          <div class="grid gap-4 lg:grid-cols-2">
            {#if replicas.length > 0}
              <div class="rounded-xl border border-slate-800 bg-slate-900 p-4">
                <h3 class="mb-2 text-xs font-semibold uppercase text-slate-400">Session Replicas</h3>
                <ul class="space-y-1 text-xs text-slate-300">
                  {#each replicas as r}
                    <li>
                      <span class="font-mono">{r.id}</span> — {r.node_id} ({r.region}, {r.replication_mode})
                    </li>
                  {/each}
                </ul>
              </div>
            {/if}
            {#if pitrRestores.length > 0}
              <div class="rounded-xl border border-slate-800 bg-slate-900 p-4">
                <h3 class="mb-2 text-xs font-semibold uppercase text-slate-400">PITR Restores</h3>
                <ul class="space-y-1 text-xs text-slate-300">
                  {#each pitrRestores as p}
                    <li>{p.restored_cluster_name} @ {p.target_timestamp} — {p.status}</li>
                  {/each}
                </ul>
              </div>
            {/if}
          </div>
        {/if}
      </div>
    {/if}

    <!-- Tab 2: Managed Brokers (S57) -->
    {#if activeTab === 'brokers'}
      <div role="tabpanel" aria-label="Managed Brokers" class="space-y-6">
        <div class="rounded-xl border border-slate-800 bg-slate-900 p-4">
          <h2 class="mb-3 text-base font-semibold text-white">Managed Brokers</h2>
          {#if brokers.length === 0}
            <p class="text-sm text-slate-400">No managed brokers provisioned yet.</p>
          {:else}
            <div class="overflow-x-auto">
              <table class="w-full text-left text-sm">
                <thead class="border-b border-slate-800 text-xs uppercase text-slate-400">
                  <tr>
                    <th class="py-2 pr-4">Name</th>
                    <th class="py-2 pr-4">Engine</th>
                    <th class="py-2 pr-4">Quorum</th>
                    <th class="py-2 pr-4">TLS</th>
                    <th class="py-2 pr-4">Max Memory</th>
                    <th class="py-2 pr-4">Eviction Alert</th>
                  </tr>
                </thead>
                <tbody class="divide-y divide-slate-800/70">
                  {#each brokers as b}
                    <tr>
                      <td class="py-2 pr-4 font-medium text-white">{b.name}</td>
                      <td class="py-2 pr-4 text-slate-300">{b.engine}</td>
                      <td class="py-2 pr-4 text-slate-300">{b.sentinel_quorum}</td>
                      <td class="py-2 pr-4 text-slate-300">{b.tls_enforced ? 'Enforced' : 'Optional'}</td>
                      <td class="py-2 pr-4 text-slate-300">{b.max_memory_mb} MB</td>
                      <td class="py-2 pr-4 text-slate-300">{b.eviction_alert_pct}%</td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            </div>
          {/if}
        </div>

        <div class="grid gap-6 lg:grid-cols-3">
          <form
            onsubmit={handleCreateBroker}
            class="space-y-3 rounded-xl border border-slate-800 bg-slate-900 p-4"
          >
            <h3 class="text-sm font-semibold text-white">Create Broker</h3>
            <div>
              <label for="broker-name" class="block text-xs text-slate-400">Broker Name</label>
              <input
                id="broker-name"
                bind:value={brokerName}
                required
                placeholder="nats-mesh"
                class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-sm text-white"
              />
            </div>
            <div>
              <label for="broker-engine" class="block text-xs text-slate-400">Broker Engine</label>
              <select
                id="broker-engine"
                bind:value={brokerEngine}
                class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-sm text-white"
              >
                <option value="redis_sentinel">redis_sentinel</option>
                <option value="valkey_sentinel">valkey_sentinel</option>
                <option value="nats_jetstream">nats_jetstream</option>
                <option value="rabbitmq_quorum">rabbitmq_quorum</option>
              </select>
            </div>
            <div class="grid grid-cols-3 gap-2">
              <div>
                <label for="broker-quorum" class="block text-xs text-slate-400">Quorum</label>
                <input
                  id="broker-quorum"
                  type="number"
                  bind:value={brokerQuorum}
                  class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-2 py-1.5 text-sm text-white"
                />
              </div>
              <div>
                <label for="broker-mem" class="block text-xs text-slate-400">Max MB</label>
                <input
                  id="broker-mem"
                  type="number"
                  bind:value={brokerMaxMemoryMb}
                  required
                  class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-2 py-1.5 text-sm text-white"
                />
              </div>
              <div>
                <label for="broker-eviction" class="block text-xs text-slate-400">Alert %</label>
                <input
                  id="broker-eviction"
                  type="number"
                  bind:value={brokerEvictionPct}
                  class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-2 py-1.5 text-sm text-white"
                />
              </div>
            </div>
            <label class="flex items-center gap-2 text-xs text-slate-300">
              <input type="checkbox" bind:checked={brokerTls} class="rounded border-slate-700" />
              Enforce TLS
            </label>
            <button
              type="submit"
              disabled={busy}
              class="rounded-lg bg-sky-600 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-sky-500 disabled:opacity-50"
            >
              Create Broker
            </button>
          </form>

          <form
            onsubmit={handleCreateBrokerAcl}
            class="space-y-3 rounded-xl border border-slate-800 bg-slate-900 p-4"
          >
            <h3 class="text-sm font-semibold text-white">Issue Broker ACL</h3>
            <div>
              <label for="acl-broker" class="block text-xs text-slate-400">Broker</label>
              <select
                id="acl-broker"
                bind:value={aclBrokerId}
                required
                class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-sm text-white"
              >
                {#each brokers as b}
                  <option value={b.id}>{b.name}</option>
                {/each}
              </select>
            </div>
            <div>
              <label for="acl-username" class="block text-xs text-slate-400">ACL Username</label>
              <input
                id="acl-username"
                bind:value={aclUsername}
                required
                placeholder="worker-svc"
                class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-sm text-white"
              />
            </div>
            <div>
              <label for="acl-perms" class="block text-xs text-slate-400">Permissions</label>
              <input
                id="acl-perms"
                bind:value={aclPermissions}
                required
                class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-sm text-white"
              />
            </div>
            <button
              type="submit"
              disabled={busy || brokers.length === 0}
              class="rounded-lg bg-indigo-600 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-indigo-500 disabled:opacity-50"
            >
              Create ACL
            </button>
          </form>

          <form
            onsubmit={handleRecordBrokerTelemetry}
            class="space-y-3 rounded-xl border border-slate-800 bg-slate-900 p-4"
          >
            <h3 class="text-sm font-semibold text-white">Record Telemetry Sample</h3>
            <div>
              <label for="telemetry-broker" class="block text-xs text-slate-400">Telemetry Broker</label>
              <select
                id="telemetry-broker"
                bind:value={telemetryBrokerId}
                required
                class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-sm text-white"
              >
                {#each brokers as b}
                  <option value={b.id}>{b.name}</option>
                {/each}
              </select>
            </div>
            <div class="grid grid-cols-3 gap-2">
              <div>
                <label for="tel-mem" class="block text-xs text-slate-400">Mem %</label>
                <input
                  id="tel-mem"
                  type="number"
                  bind:value={telemetryMemoryPct}
                  required
                  class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-2 py-1.5 text-sm text-white"
                />
              </div>
              <div>
                <label for="tel-depth" class="block text-xs text-slate-400">Queue</label>
                <input
                  id="tel-depth"
                  type="number"
                  bind:value={telemetryQueueDepth}
                  required
                  class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-2 py-1.5 text-sm text-white"
                />
              </div>
              <div>
                <label for="tel-evict" class="block text-xs text-slate-400">Evict/s</label>
                <input
                  id="tel-evict"
                  type="number"
                  bind:value={telemetryEvictions}
                  required
                  class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-2 py-1.5 text-sm text-white"
                />
              </div>
            </div>
            <button
              type="submit"
              disabled={busy || brokers.length === 0}
              class="rounded-lg bg-emerald-600 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-emerald-500 disabled:opacity-50"
            >
              Record Telemetry
            </button>
          </form>
        </div>

        {#if brokerAcls.length > 0 || brokerTelemetry.length > 0}
          <div class="grid gap-4 lg:grid-cols-2">
            {#if brokerAcls.length > 0}
              <div class="rounded-xl border border-slate-800 bg-slate-900 p-4">
                <h3 class="mb-2 text-xs font-semibold uppercase text-slate-400">Issued ACLs</h3>
                <ul class="space-y-1 text-xs text-slate-300">
                  {#each brokerAcls as item}
                    <li>
                      {item.acl.username} ({item.acl.permissions}) — token:
                      <span class="font-mono text-emerald-300">{item.token}</span>
                    </li>
                  {/each}
                </ul>
              </div>
            {/if}
            {#if brokerTelemetry.length > 0}
              <div class="rounded-xl border border-slate-800 bg-slate-900 p-4">
                <h3 class="mb-2 text-xs font-semibold uppercase text-slate-400">Telemetry Samples</h3>
                <ul class="space-y-1 text-xs text-slate-300">
                  {#each brokerTelemetry as s}
                    <li>
                      Mem {s.memory_used_pct}% · Depth {s.queue_depth} · Evict {s.evictions_per_sec}/s
                      {s.eviction_alert_triggered ? ' [ALERT]' : ''}
                    </li>
                  {/each}
                </ul>
              </div>
            {/if}
          </div>
        {/if}
      </div>
    {/if}

    <!-- Tab 3: Edge Functions & KV (S58) -->
    {#if activeTab === 'edge'}
      <div role="tabpanel" aria-label="Edge Functions and KV" class="space-y-6">
        <div class="rounded-xl border border-slate-800 bg-slate-900 p-4">
          <h2 class="mb-3 text-base font-semibold text-white">Edge Functions</h2>
          {#if edgeFunctions.length === 0}
            <p class="text-sm text-slate-400">No edge functions deployed yet.</p>
          {:else}
            <div class="overflow-x-auto">
              <table class="w-full text-left text-sm">
                <thead class="border-b border-slate-800 text-xs uppercase text-slate-400">
                  <tr>
                    <th class="py-2 pr-4">Name</th>
                    <th class="py-2 pr-4">Runtime</th>
                    <th class="py-2 pr-4">Route / Cron</th>
                    <th class="py-2 pr-4">Memory</th>
                    <th class="py-2 pr-4">Invocations</th>
                    <th class="py-2 pr-4">Last Cold Start</th>
                  </tr>
                </thead>
                <tbody class="divide-y divide-slate-800/70">
                  {#each edgeFunctions as fn}
                    <tr>
                      <td class="py-2 pr-4 font-medium text-white">{fn.name}</td>
                      <td class="py-2 pr-4 text-slate-300">{fn.runtime}</td>
                      <td class="py-2 pr-4 font-mono text-xs text-slate-300">
                        {fn.http_route || fn.cron_schedule || '—'}
                      </td>
                      <td class="py-2 pr-4 text-slate-300">{fn.memory_limit_mb} MB</td>
                      <td class="py-2 pr-4 text-slate-300">{fn.invocation_count}</td>
                      <td class="py-2 pr-4 text-slate-300">{fn.last_cold_start_ms} ms</td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            </div>
          {/if}
        </div>

        <div class="grid gap-6 lg:grid-cols-2">
          <form
            onsubmit={handleDeployEdgeFunction}
            class="space-y-3 rounded-xl border border-slate-800 bg-slate-900 p-4"
          >
            <h3 class="text-sm font-semibold text-white">Deploy Edge Function</h3>
            <div class="grid grid-cols-2 gap-3">
              <div>
                <label for="fn-name" class="block text-xs text-slate-400">Function Name</label>
                <input
                  id="fn-name"
                  bind:value={fnName}
                  required
                  placeholder="auth-guard"
                  class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-sm text-white"
                />
              </div>
              <div>
                <label for="fn-runtime" class="block text-xs text-slate-400">Runtime</label>
                <select
                  id="fn-runtime"
                  bind:value={fnRuntime}
                  class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-sm text-white"
                >
                  <option value="wasm">wasm</option>
                  <option value="v8_isolate">v8_isolate</option>
                </select>
              </div>
            </div>
            <div>
              <label for="fn-sha" class="block text-xs text-slate-400">Module SHA256</label>
              <input
                id="fn-sha"
                bind:value={fnModuleSha}
                required
                placeholder="deadbeef..."
                class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-sm text-white"
              />
            </div>
            <div class="grid grid-cols-3 gap-2">
              <div>
                <label for="fn-route" class="block text-xs text-slate-400">HTTP Route</label>
                <input
                  id="fn-route"
                  bind:value={fnHttpRoute}
                  class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-2 py-1.5 text-sm text-white"
                />
              </div>
              <div>
                <label for="fn-cron" class="block text-xs text-slate-400">Cron</label>
                <input
                  id="fn-cron"
                  bind:value={fnCron}
                  placeholder="*/5 * * * *"
                  class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-2 py-1.5 text-sm text-white"
                />
              </div>
              <div>
                <label for="fn-mem" class="block text-xs text-slate-400">Memory MB</label>
                <input
                  id="fn-mem"
                  type="number"
                  bind:value={fnMemoryMb}
                  class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-2 py-1.5 text-sm text-white"
                />
              </div>
            </div>
            <div>
              <label for="fn-kv-ns" class="block text-xs text-slate-400">KV Namespace ID (optional)</label>
              <input
                id="fn-kv-ns"
                bind:value={fnKvNamespaceId}
                class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-sm text-white"
              />
            </div>
            <button
              type="submit"
              disabled={busy}
              class="rounded-lg bg-sky-600 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-sky-500 disabled:opacity-50"
            >
              Deploy Function
            </button>
          </form>

          <form
            onsubmit={handleInvokeEdgeFunction}
            class="space-y-3 rounded-xl border border-slate-800 bg-slate-900 p-4"
          >
            <h3 class="text-sm font-semibold text-white">Invoke Edge Function</h3>
            <div>
              <label for="invoke-fn" class="block text-xs text-slate-400">Function</label>
              <select
                id="invoke-fn"
                bind:value={invokeFnId}
                required
                class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-sm text-white"
              >
                {#each edgeFunctions as fn}
                  <option value={fn.id}>{fn.name}</option>
                {/each}
              </select>
            </div>
            <div class="grid grid-cols-3 gap-2">
              <div>
                <label for="invoke-cold" class="block text-xs text-slate-400">Cold Start (ms)</label>
                <input
                  id="invoke-cold"
                  type="number"
                  bind:value={invokeColdStartMs}
                  required
                  class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-2 py-1.5 text-sm text-white"
                />
              </div>
              <div>
                <label for="invoke-dur" class="block text-xs text-slate-400">Duration (ms)</label>
                <input
                  id="invoke-dur"
                  type="number"
                  bind:value={invokeDurationMs}
                  required
                  class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-2 py-1.5 text-sm text-white"
                />
              </div>
              <div>
                <label for="invoke-status" class="block text-xs text-slate-400">Status Code</label>
                <input
                  id="invoke-status"
                  type="number"
                  bind:value={invokeStatusCode}
                  class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-2 py-1.5 text-sm text-white"
                />
              </div>
            </div>
            <button
              type="submit"
              disabled={busy || edgeFunctions.length === 0}
              class="rounded-lg bg-emerald-600 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-emerald-500 disabled:opacity-50"
            >
              Invoke Function
            </button>
            {#if lastInvocation}
              <pre class="rounded-lg bg-slate-950 p-2 text-xs text-slate-300">{JSON.stringify(lastInvocation, null, 2)}</pre>
            {/if}
          </form>
        </div>

        <div class="grid gap-6 lg:grid-cols-3">
          <form
            onsubmit={handleCreateKvNamespace}
            class="space-y-3 rounded-xl border border-slate-800 bg-slate-900 p-4"
          >
            <h3 class="text-sm font-semibold text-white">Create KV Namespace</h3>
            <div>
              <label for="kv-ns-name" class="block text-xs text-slate-400">Namespace Name</label>
              <input
                id="kv-ns-name"
                bind:value={kvNsName}
                required
                placeholder="edge-flags"
                class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-sm text-white"
              />
            </div>
            <button
              type="submit"
              disabled={busy}
              class="rounded-lg bg-indigo-600 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-indigo-500 disabled:opacity-50"
            >
              Create Namespace
            </button>
            {#if kvNamespaces.length > 0}
              <ul class="space-y-1 text-xs text-slate-300">
                {#each kvNamespaces as ns}
                  <li>{ns.name} (<span class="font-mono">{ns.id}</span>)</li>
                {/each}
              </ul>
            {/if}
          </form>

          <form
            onsubmit={handlePutKvEntry}
            class="space-y-3 rounded-xl border border-slate-800 bg-slate-900 p-4"
          >
            <h3 class="text-sm font-semibold text-white">Put KV Entry</h3>
            <div>
              <label for="kv-put-ns" class="block text-xs text-slate-400">Put Namespace ID</label>
              <input
                id="kv-put-ns"
                bind:value={kvEntryNsId}
                required
                placeholder="ns-1"
                class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-sm text-white"
              />
            </div>
            <div class="grid grid-cols-2 gap-2">
              <div>
                <label for="kv-put-key" class="block text-xs text-slate-400">Put Key</label>
                <input
                  id="kv-put-key"
                  bind:value={kvEntryKey}
                  required
                  placeholder="feature_x"
                  class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-2 py-1.5 text-sm text-white"
                />
              </div>
              <div>
                <label for="kv-put-val" class="block text-xs text-slate-400">Put Value</label>
                <input
                  id="kv-put-val"
                  bind:value={kvEntryValue}
                  required
                  placeholder="enabled"
                  class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-2 py-1.5 text-sm text-white"
                />
              </div>
            </div>
            <button
              type="submit"
              disabled={busy}
              class="rounded-lg bg-sky-600 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-sky-500 disabled:opacity-50"
            >
              Put KV Entry
            </button>
          </form>

          <form
            onsubmit={handleGetKvEntry}
            class="space-y-3 rounded-xl border border-slate-800 bg-slate-900 p-4"
          >
            <h3 class="text-sm font-semibold text-white">Get KV Entry</h3>
            <div>
              <label for="kv-get-ns" class="block text-xs text-slate-400">Get Namespace ID</label>
              <input
                id="kv-get-ns"
                bind:value={kvLookupNsId}
                required
                placeholder="ns-1"
                class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-sm text-white"
              />
            </div>
            <div>
              <label for="kv-get-key" class="block text-xs text-slate-400">Get Key</label>
              <input
                id="kv-get-key"
                bind:value={kvLookupKey}
                required
                placeholder="feature_x"
                class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-sm text-white"
              />
            </div>
            <button
              type="submit"
              disabled={busy}
              class="rounded-lg bg-slate-700 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-slate-600 disabled:opacity-50"
            >
              Get KV Entry
            </button>
            {#if lastKvEntry}
              <div class="rounded-lg bg-slate-950 p-2 text-xs text-slate-300">
                <span class="font-mono">{lastKvEntry.key}</span> = <span class="text-emerald-300">{lastKvEntry.value}</span>
              </div>
            {/if}
          </form>
        </div>
      </div>
    {/if}

    <!-- Tab 4: OCI Registry (S59) -->
    {#if activeTab === 'oci'}
      <div role="tabpanel" aria-label="OCI Registry" class="space-y-6">
        <div class="rounded-xl border border-slate-800 bg-slate-900 p-4">
          <h2 class="mb-3 text-base font-semibold text-white">OCI Repositories</h2>
          {#if ociRepos.length === 0}
            <p class="text-sm text-slate-400">No OCI repositories created yet.</p>
          {:else}
            <div class="overflow-x-auto">
              <table class="w-full text-left text-sm">
                <thead class="border-b border-slate-800 text-xs uppercase text-slate-400">
                  <tr>
                    <th class="py-2 pr-4">Name</th>
                    <th class="py-2 pr-4">Pull-Through Upstream</th>
                    <th class="py-2 pr-4">Require Cosign</th>
                    <th class="py-2 pr-4">Block Critical CVEs</th>
                  </tr>
                </thead>
                <tbody class="divide-y divide-slate-800/70">
                  {#each ociRepos as r}
                    <tr>
                      <td class="py-2 pr-4 font-medium text-white">{r.name}</td>
                      <td class="py-2 pr-4 font-mono text-xs text-slate-300">
                        {r.pull_through_upstream || '—'}
                      </td>
                      <td class="py-2 pr-4 text-slate-300">{r.require_cosign ? 'Required' : 'Optional'}</td>
                      <td class="py-2 pr-4 text-slate-300">
                        {r.block_critical_cves ? 'Blocked' : 'Allowed'}
                      </td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            </div>
          {/if}
        </div>

        <div class="grid gap-6 lg:grid-cols-3">
          <form
            onsubmit={handleCreateOciRepo}
            class="space-y-3 rounded-xl border border-slate-800 bg-slate-900 p-4"
          >
            <h3 class="text-sm font-semibold text-white">Create OCI Repository</h3>
            <div>
              <label for="oci-repo-name" class="block text-xs text-slate-400">Repository Name</label>
              <input
                id="oci-repo-name"
                bind:value={repoName}
                required
                placeholder="core/api"
                class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-sm text-white"
              />
            </div>
            <div>
              <label for="oci-upstream" class="block text-xs text-slate-400">Pull-Through Upstream</label>
              <input
                id="oci-upstream"
                bind:value={repoUpstream}
                placeholder="ghcr.io"
                class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-sm text-white"
              />
            </div>
            <label class="flex items-center gap-2 text-xs text-slate-300">
              <input type="checkbox" bind:checked={repoRequireCosign} class="rounded border-slate-700" />
              Require Cosign Signature
            </label>
            <label class="flex items-center gap-2 text-xs text-slate-300">
              <input type="checkbox" bind:checked={repoBlockCritical} class="rounded border-slate-700" />
              Block Critical CVEs
            </label>
            <button
              type="submit"
              disabled={busy}
              class="rounded-lg bg-sky-600 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-sky-500 disabled:opacity-50"
            >
              Create Repository
            </button>
          </form>

          <form
            onsubmit={handlePushOciArtifact}
            class="space-y-3 rounded-xl border border-slate-800 bg-slate-900 p-4"
          >
            <h3 class="text-sm font-semibold text-white">Push Artifact Manifest</h3>
            <div>
              <label for="art-repo" class="block text-xs text-slate-400">Target Repository</label>
              <select
                id="art-repo"
                bind:value={artifactRepoId}
                required
                class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-sm text-white"
              >
                {#each ociRepos as r}
                  <option value={r.id}>{r.name}</option>
                {/each}
              </select>
            </div>
            <div class="grid grid-cols-2 gap-2">
              <div>
                <label for="art-tag" class="block text-xs text-slate-400">Tag</label>
                <input
                  id="art-tag"
                  bind:value={artifactTag}
                  required
                  class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-2 py-1.5 text-sm text-white"
                />
              </div>
              <div>
                <label for="art-key" class="block text-xs text-slate-400">Cosign Key ID</label>
                <input
                  id="art-key"
                  bind:value={artifactCosignKeyId}
                  placeholder="key-1"
                  class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-2 py-1.5 text-sm text-white"
                />
              </div>
            </div>
            <div>
              <label for="art-digest" class="block text-xs text-slate-400">Digest SHA256</label>
              <input
                id="art-digest"
                bind:value={artifactDigest}
                required
                placeholder="sha256:..."
                class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-sm text-white"
              />
            </div>
            <div class="grid grid-cols-2 gap-2">
              <div>
                <label for="art-crit" class="block text-xs text-slate-400">Critical CVEs</label>
                <input
                  id="art-crit"
                  type="number"
                  bind:value={artifactCriticalCves}
                  class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-2 py-1.5 text-sm text-white"
                />
              </div>
              <div>
                <label for="art-high" class="block text-xs text-slate-400">High CVEs</label>
                <input
                  id="art-high"
                  type="number"
                  bind:value={artifactHighCves}
                  class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-2 py-1.5 text-sm text-white"
                />
              </div>
            </div>
            <label class="flex items-center gap-2 text-xs text-slate-300">
              <input type="checkbox" bind:checked={artifactCosignSigned} class="rounded border-slate-700" />
              Cosign Signed
            </label>
            <button
              type="submit"
              disabled={busy || ociRepos.length === 0}
              class="rounded-lg bg-indigo-600 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-indigo-500 disabled:opacity-50"
            >
              Push Artifact
            </button>
          </form>

          <form
            onsubmit={handleCheckOciAdmission}
            class="space-y-3 rounded-xl border border-slate-800 bg-slate-900 p-4"
          >
            <h3 class="text-sm font-semibold text-white">Admission Check</h3>
            <div>
              <label for="adm-repo" class="block text-xs text-slate-400">Admission Repository</label>
              <select
                id="adm-repo"
                bind:value={admissionRepoId}
                required
                class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-sm text-white"
              >
                {#each ociRepos as r}
                  <option value={r.id}>{r.name}</option>
                {/each}
              </select>
            </div>
            <div>
              <label for="adm-digest" class="block text-xs text-slate-400">Check Digest SHA256</label>
              <input
                id="adm-digest"
                bind:value={admissionDigest}
                required
                placeholder="sha256:..."
                class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-sm text-white"
              />
            </div>
            <button
              type="submit"
              disabled={busy || ociRepos.length === 0}
              class="rounded-lg bg-emerald-600 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-emerald-500 disabled:opacity-50"
            >
              Check Admission
            </button>

            {#if admissionDecision}
              <div class="rounded-lg border border-slate-700 bg-slate-950 p-3 text-xs">
                <div class="font-semibold {admissionDecision.allowed ? 'text-emerald-300' : 'text-rose-300'}">
                  {admissionDecision.allowed ? 'ALLOWED' : 'DENIED'} — {admissionDecision.reason}
                </div>
                <div class="mt-1 text-slate-400">
                  Cosign verified: {admissionDecision.cosign_verified ? 'yes' : 'no'} · Critical CVEs: {admissionDecision.critical_cves}
                </div>
              </div>
            {/if}
          </form>
        </div>

        {#if pushedArtifacts.length > 0}
          <div class="rounded-xl border border-slate-800 bg-slate-900 p-4">
            <h3 class="mb-2 text-xs font-semibold uppercase text-slate-400">Pushed Artifacts</h3>
            <ul class="space-y-1 text-xs text-slate-300">
              {#each pushedArtifacts as a}
                <li>
                  {a.tag} (<span class="font-mono">{a.digest_sha256}</span>) — Cosign: {a.cosign_signed ? 'yes' : 'no'}, Critical CVEs: {a.critical_cves}
                </li>
              {/each}
            </ul>
          </div>
        {/if}
      </div>
    {/if}

    <!-- Tab 5: GitOps (S60) -->
    {#if activeTab === 'gitops'}
      <div role="tabpanel" aria-label="GitOps" class="space-y-6">
        <div class="rounded-xl border border-slate-800 bg-slate-900 p-4">
          <h2 class="mb-3 text-base font-semibold text-white">GitOps Applications</h2>
          {#if gitopsApps.length === 0}
            <p class="text-sm text-slate-400">No GitOps applications configured yet.</p>
          {:else}
            <div class="overflow-x-auto">
              <table class="w-full text-left text-sm">
                <thead class="border-b border-slate-800 text-xs uppercase text-slate-400">
                  <tr>
                    <th class="py-2 pr-4">Name</th>
                    <th class="py-2 pr-4">Repo URL</th>
                    <th class="py-2 pr-4">Target / Synced</th>
                    <th class="py-2 pr-4">Auto-Heal</th>
                    <th class="py-2 pr-4">Canary %</th>
                    <th class="py-2 pr-4">Max 5xx %</th>
                    <th class="py-2 pr-4">Status</th>
                  </tr>
                </thead>
                <tbody class="divide-y divide-slate-800/70">
                  {#each gitopsApps as app}
                    <tr>
                      <td class="py-2 pr-4 font-medium text-white">{app.name}</td>
                      <td class="py-2 pr-4 font-mono text-xs text-slate-300">{app.repo_url}</td>
                      <td class="py-2 pr-4 font-mono text-xs text-slate-300">
                        {app.target_revision} / {app.synced_revision}
                      </td>
                      <td class="py-2 pr-4 text-slate-300">{app.auto_heal ? 'On' : 'Off'}</td>
                      <td class="py-2 pr-4 text-slate-300">{app.canary_weight_pct}%</td>
                      <td class="py-2 pr-4 text-slate-300">{app.max_5xx_rate_pct}%</td>
                      <td class="py-2 pr-4">
                        <span
                          class="rounded-full border px-2 py-0.5 text-xs {app.rolled_back
                            ? 'border-rose-800 bg-rose-950/60 text-rose-300'
                            : 'border-emerald-800 bg-emerald-950/60 text-emerald-300'}"
                        >
                          {app.rolled_back ? 'Rolled Back' : 'Healthy'}
                        </span>
                      </td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            </div>
          {/if}
        </div>

        <div class="grid gap-6 lg:grid-cols-2">
          <form
            onsubmit={handleCreateGitOpsApp}
            class="space-y-3 rounded-xl border border-slate-800 bg-slate-900 p-4"
          >
            <h3 class="text-sm font-semibold text-white">Create GitOps App</h3>
            <div>
              <label for="gitops-name" class="block text-xs text-slate-400">App Name</label>
              <input
                id="gitops-name"
                bind:value={appName}
                required
                placeholder="checkout-web"
                class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-sm text-white"
              />
            </div>
            <div>
              <label for="gitops-url" class="block text-xs text-slate-400">Repo URL</label>
              <input
                id="gitops-url"
                bind:value={appRepoUrl}
                required
                placeholder="https://git.internal/checkout"
                class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-sm text-white"
              />
            </div>
            <div class="grid grid-cols-3 gap-2">
              <div>
                <label for="gitops-rev" class="block text-xs text-slate-400">Target Revision</label>
                <input
                  id="gitops-rev"
                  bind:value={appTargetRev}
                  required
                  class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-2 py-1.5 text-sm text-white"
                />
              </div>
              <div>
                <label for="gitops-canary" class="block text-xs text-slate-400">Canary %</label>
                <input
                  id="gitops-canary"
                  type="number"
                  bind:value={appCanaryWeight}
                  class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-2 py-1.5 text-sm text-white"
                />
              </div>
              <div>
                <label for="gitops-5xx" class="block text-xs text-slate-400">Max 5xx %</label>
                <input
                  id="gitops-5xx"
                  type="number"
                  step="0.1"
                  bind:value={appMax5xx}
                  class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-2 py-1.5 text-sm text-white"
                />
              </div>
            </div>
            <label class="flex items-center gap-2 text-xs text-slate-300">
              <input type="checkbox" bind:checked={appAutoHeal} class="rounded border-slate-700" />
              Enable Drift Auto-Heal
            </label>
            <button
              type="submit"
              disabled={busy}
              class="rounded-lg bg-sky-600 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-sky-500 disabled:opacity-50"
            >
              Create GitOps App
            </button>
          </form>

          <form
            onsubmit={handleReconcileGitOpsApp}
            class="space-y-3 rounded-xl border border-slate-800 bg-slate-900 p-4"
          >
            <h3 class="text-sm font-semibold text-white">Reconcile Drift &amp; Canary</h3>
            <div>
              <label for="rec-app" class="block text-xs text-slate-400">GitOps App</label>
              <select
                id="rec-app"
                bind:value={reconcileAppId}
                required
                class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-sm text-white"
              >
                {#each gitopsApps as app}
                  <option value={app.id}>{app.name}</option>
                {/each}
              </select>
            </div>
            <div class="grid grid-cols-2 gap-3">
              <div>
                <label for="rec-rev" class="block text-xs text-slate-400">Observed Revision</label>
                <input
                  id="rec-rev"
                  bind:value={reconcileObservedRev}
                  required
                  class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-sm text-white"
                />
              </div>
              <div>
                <label for="rec-5xx" class="block text-xs text-slate-400">Observed 5xx Rate %</label>
                <input
                  id="rec-5xx"
                  type="number"
                  step="0.1"
                  bind:value={reconcileObserved5xx}
                  required
                  class="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-sm text-white"
                />
              </div>
            </div>
            <button
              type="submit"
              disabled={busy || gitopsApps.length === 0}
              class="rounded-lg bg-emerald-600 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-emerald-500 disabled:opacity-50"
            >
              Reconcile App
            </button>

            {#if reconcileRuns.length > 0}
              <ul class="space-y-1 text-xs text-slate-300">
                {#each reconcileRuns as run}
                  <li>
                    Drift: {run.drift_detected ? 'yes' : 'no'} · Healed: {run.auto_healed ? 'yes' : 'no'} ·
                    5xx: {run.observed_5xx_rate_pct}% · Rolled back: {run.canary_rolled_back ? 'yes' : 'no'} ·
                    Canary: {run.resulting_canary_weight_pct}%
                  </li>
                {/each}
              </ul>
            {/if}
          </form>
        </div>
      </div>
    {/if}
  </div>
</DashboardLayout>

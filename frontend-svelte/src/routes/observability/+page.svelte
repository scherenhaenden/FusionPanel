<script lang="ts">
  import { onMount } from 'svelte';
  import { api, type ContainerRecord } from '$lib/api';
  import { locale, t } from '$lib/localization';
  import { extractErrorMessage } from '$lib/utils/error';
  import Sprint38ObservabilityPanels from '$lib/components/observability/Sprint38ObservabilityPanels.svelte';
  import type { NodeRecord } from '$lib/types';
  import type {
    ConnectorDeliveryRecord,
    ConnectorKind,
    DiagnosticsBundleResponse,
    MetricHistoryPoint,
    NetworkCheckKind,
    NetworkCheckRecord,
    NotificationConnectorRecord,
    ResourceSampleRecord,
    ResourceScopeKind,
    StatusPageConfigRecord,
    TelemetryIncidentRecord,
  } from '$lib/types/telemetry';

  const formatBytes = (bytes: number): string => {
    if (bytes >= 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GiB`;
    if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MiB`;
    if (bytes >= 1024) return `${(bytes / 1024).toFixed(0)} KiB`;
    return `${bytes} B`;
  };

  const statusBadge = (status: string): string => {
    if (status === 'up' || status === 'resolved' || status === 'delivered') {
      return 'bg-green-100 text-green-800 dark:bg-green-900/40 dark:text-green-300';
    }
    if (status === 'down' || status === 'open' || status === 'failed') {
      return 'bg-red-100 text-red-800 dark:bg-red-900/40 dark:text-red-300';
    }
    return 'bg-yellow-100 text-yellow-800 dark:bg-yellow-900/40 dark:text-yellow-300';
  };

  let nodes = $state<NodeRecord[]>([]);
  let containers = $state<ContainerRecord[]>([]);
  let selectedNodeId = $state('');
  let liveTraffic = $state<{ rx: number; tx: number } | null>(null);
  let trafficStatus = $state('Connecting');
  let historyMinutes = $state(60);
  let historyBucket = $state(60);
  let metricHistory = $state<MetricHistoryPoint[]>([]);

  let resourceKind = $state<ResourceScopeKind>('container');
  let resources = $state<ResourceSampleRecord[]>([]);
  let selectedResourceId = $state<string | null>(null);
  let resourceHistory = $state<ResourceSampleRecord[]>([]);

  let checks = $state<NetworkCheckRecord[]>([]);
  let incidents = $state<TelemetryIncidentRecord[]>([]);
  let connectors = $state<NotificationConnectorRecord[]>([]);
  let deliveries = $state<ConnectorDeliveryRecord[]>([]);
  let diagnostics = $state<DiagnosticsBundleResponse | null>(null);
  let statusPage = $state<StatusPageConfigRecord | null>(null);

  let loading = $state(true);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);

  // Check form
  let checkName = $state('');
  let checkKind = $state<NetworkCheckKind>('tcp');
  let checkHost = $state('127.0.0.1');
  let checkPort = $state('80');
  let checkRecoveryContainer = $state('');
  let checkShowOnStatus = $state(true);

  // Connector form
  let connKind = $state<ConnectorKind>('slack');
  let connName = $state('');
  let connUrl = $state('');
  let connSecret = $state('');

  // Status page form
  let slug = $state('default');
  let pageTitle = $state('Service Status');
  let pageEnabled = $state(true);

  async function loadAll() {
    loading = true;
    error = null;
    try {
      const [
        nodeList,
        containerList,
        checkList,
        incidentList,
        connectorList,
        deliveryList,
        diagData,
        statusConfig,
      ] = await Promise.all([
        api.getNodes().catch(() => [] as NodeRecord[]),
        api.getContainers().catch(() => [] as ContainerRecord[]),
        api.listNetworkChecks(),
        api.listTelemetryIncidents(),
        api.listConnectors(),
        api.listConnectorDeliveries(),
        api.getDiagnosticsBundle(),
        api.getStatusPageConfig(),
      ]);

      nodes = nodeList;
      containers = containerList;
      checks = checkList;
      incidents = incidentList;
      connectors = connectorList;
      deliveries = deliveryList;
      diagnostics = diagData;
      statusPage = statusConfig;

      if (statusConfig) {
        slug = statusConfig.slug;
        pageTitle = statusConfig.title;
        pageEnabled = statusConfig.enabled;
      }

      if (!selectedNodeId && nodeList.length > 0) {
        selectedNodeId = nodeList[0].node_id;
      }
    } catch (err) {
      error = extractErrorMessage(err, 'Failed to load observability data.');
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    void loadAll();
  });

  $effect(() => {
    const nodeId = selectedNodeId;
    liveTraffic = null;
    if (!nodeId || typeof EventSource === 'undefined') return;
    trafficStatus = 'Connecting';
    const stream = new EventSource(`/v1/realtime/network/${encodeURIComponent(nodeId)}`);
    const scopes = new Map<string, { rx_kbps: number; tx_kbps: number }>();
    stream.onopen = () => {
      trafficStatus = 'Connected';
    };
    stream.onerror = () => {
      trafficStatus = 'Disconnected';
    };
    stream.addEventListener('network', (event) => {
      try {
        const data = JSON.parse((event as MessageEvent).data) as {
          samples: { scope_kind: string; scope_name: string; rx_kbps: number; tx_kbps: number }[];
        };
        for (const sample of data.samples) {
          scopes.set(`${sample.scope_kind}/${sample.scope_name}`, sample);
        }
        const totals = [...scopes.values()].reduce(
          (sum, item) => ({
            rx: sum.rx + item.rx_kbps,
            tx: sum.tx + item.tx_kbps,
          }),
          { rx: 0, tx: 0 },
        );
        liveTraffic = totals;
      } catch {
        trafficStatus = 'Invalid stream data';
      }
    });
    return () => stream.close();
  });

  $effect(() => {
    const nodeId = selectedNodeId;
    const mins = historyMinutes;
    const bucket = historyBucket;
    if (!nodeId) {
      metricHistory = [];
      return;
    }
    api
      .getTelemetryHistory(nodeId, mins, bucket)
      .then((pts) => {
        metricHistory = pts;
      })
      .catch(() => {
        metricHistory = [];
      });
  });

  $effect(() => {
    const kind = resourceKind;
    api
      .getResourceBreakdown(kind)
      .then((res) => {
        resources = res;
      })
      .catch(() => {
        resources = [];
      });
  });

  async function handleSelectResource(scopeId: string) {
    selectedResourceId = scopeId;
    try {
      resourceHistory = await api.getResourceHistory(resourceKind, scopeId, 2880);
    } catch (err) {
      error = extractErrorMessage(err, 'Failed to load resource history.');
    }
  }

  async function handleCreateCheck(e: SubmitEvent) {
    e.preventDefault();
    error = null;
    notice = null;
    try {
      await api.createNetworkCheck({
        name: checkName.trim(),
        kind: checkKind,
        host: checkHost.trim(),
        port: checkKind === 'tcp' ? Number(checkPort) : undefined,
        recovery_container_id: checkRecoveryContainer || undefined,
        show_on_status_page: checkShowOnStatus,
      });
      checkName = '';
      notice = 'Network check created.';
      await loadAll();
    } catch (err) {
      error = extractErrorMessage(err, 'Failed to create network check.');
    }
  }

  async function handleRunCheck(id: string) {
    error = null;
    notice = null;
    try {
      const res = await api.runNetworkCheck(id);
      notice = `Check probed: ${res.success ? 'UP' : 'DOWN'}${res.latency_ms !== null ? ` (${res.latency_ms} ms)` : ''}${
        res.recovery_triggered ? ' — auto-recovery triggered' : ''
      }`;
      await loadAll();
    } catch (err) {
      error = extractErrorMessage(err, 'Failed to run network check.');
    }
  }

  async function handleDeleteCheck(id: string) {
    error = null;
    try {
      await api.deleteNetworkCheck(id);
      notice = 'Network check deleted.';
      await loadAll();
    } catch (err) {
      error = extractErrorMessage(err, 'Failed to delete network check.');
    }
  }

  async function handleCreateConnector(e: SubmitEvent) {
    e.preventDefault();
    error = null;
    notice = null;
    try {
      await api.createConnector({
        kind: connKind,
        name: connName.trim(),
        url: connUrl.trim(),
        secret: connSecret.trim() || undefined,
      });
      connName = '';
      connUrl = '';
      connSecret = '';
      notice = 'Notification connector created.';
      await loadAll();
    } catch (err) {
      error = extractErrorMessage(err, 'Failed to create connector.');
    }
  }

  async function handleDeleteConnector(id: string) {
    error = null;
    try {
      await api.deleteConnector(id);
      notice = 'Connector deleted.';
      await loadAll();
    } catch (err) {
      error = extractErrorMessage(err, 'Failed to delete connector.');
    }
  }

  async function handleSaveStatusPage(e: SubmitEvent) {
    e.preventDefault();
    error = null;
    notice = null;
    try {
      statusPage = await api.updateStatusPageConfig({
        slug: slug.trim().toLowerCase(),
        title: pageTitle.trim(),
        enabled: pageEnabled,
      });
      notice = 'Status page configuration saved.';
    } catch (err) {
      error = extractErrorMessage(err, 'Failed to save status page configuration.');
    }
  }
</script>

<div class="space-y-6">
  <div class="flex flex-wrap items-center justify-between gap-4">
    <div>
      <h1 class="text-2xl font-bold text-gray-900 dark:text-white">Observability &amp; Status</h1>
      <p class="text-sm text-gray-500 dark:text-gray-400">
        7-day metric history, 48-hour resource breakdown, TCP/ping checks, incidents, connectors, and public status page.
      </p>
    </div>
    <button
      type="button"
      onclick={() => void loadAll()}
      disabled={loading}
      class="px-3 py-2 text-sm font-medium rounded-lg bg-blue-600 text-white hover:bg-blue-700 disabled:opacity-50"
    >
      {loading ? 'Refreshing...' : 'Refresh'}
    </button>
  </div>

  {#if error}
    <div class="p-3 rounded-lg bg-red-50 text-red-700 dark:bg-red-900/30 dark:text-red-300 text-sm">
      {error}
    </div>
  {/if}
  {#if notice}
    <div class="p-3 rounded-lg bg-green-50 text-green-700 dark:bg-green-900/30 dark:text-green-300 text-sm">
      {notice}
    </div>
  {/if}

  {#if diagnostics}
    <section class="grid grid-cols-2 md:grid-cols-4 gap-4">
      <div class="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700">
        <div class="text-xs uppercase text-gray-500 dark:text-gray-400">{t('Websites', $locale)}</div>
        <div class="text-2xl font-semibold text-gray-900 dark:text-white">
          {diagnostics.summary.websites_count}
        </div>
      </div>
      <div class="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700">
        <div class="text-xs uppercase text-gray-500 dark:text-gray-400">{t('Containers', $locale)}</div>
        <div class="text-2xl font-semibold text-gray-900 dark:text-white">
          {diagnostics.summary.containers_count}
        </div>
      </div>
      <div class="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700">
        <div class="text-xs uppercase text-gray-500 dark:text-gray-400">{t('Network Checks', $locale)}</div>
        <div class="text-2xl font-semibold text-gray-900 dark:text-white">
          {diagnostics.summary.checks_count}
        </div>
      </div>
      <div class="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700">
        <div class="text-xs uppercase text-gray-500 dark:text-gray-400">Open Incidents</div>
        <div class="text-2xl font-semibold text-gray-900 dark:text-white">
          {diagnostics.summary.open_incidents}
        </div>
      </div>
    </section>
  {/if}

  <section class="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-4">
    <h2 class="text-lg font-semibold text-gray-900 dark:text-white">{t('Network Checks', $locale)}</h2>

    <form onsubmit={handleCreateCheck} class="grid grid-cols-1 md:grid-cols-6 gap-3 items-end">
      <div>
        <label for="check-name" class="block text-xs text-gray-500 dark:text-gray-400 mb-1">{t('Name', $locale)}</label>
        <input
          id="check-name"
          type="text"
          required
          bind:value={checkName}
          placeholder="API TCP"
          class="w-full px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
      </div>
      <div>
        <label for="check-kind" class="block text-xs text-gray-500 dark:text-gray-400 mb-1">Kind</label>
        <select
          id="check-kind"
          bind:value={checkKind}
          class="w-full px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        >
          <option value="tcp">TCP</option>
          <option value="ping">Ping</option>
        </select>
      </div>
      <div>
        <label for="check-host" class="block text-xs text-gray-500 dark:text-gray-400 mb-1">Host</label>
        <input
          id="check-host"
          type="text"
          required
          bind:value={checkHost}
          class="w-full px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
      </div>
      <div>
        <label for="check-port" class="block text-xs text-gray-500 dark:text-gray-400 mb-1">{t('Port', $locale)}</label>
        <input
          id="check-port"
          type="number"
          disabled={checkKind !== 'tcp'}
          bind:value={checkPort}
          class="w-full px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white disabled:opacity-50"
        />
      </div>
      <div>
        <label for="check-recovery" class="block text-xs text-gray-500 dark:text-gray-400 mb-1">Auto-Recovery Container</label>
        <select
          id="check-recovery"
          bind:value={checkRecoveryContainer}
          class="w-full px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        >
          <option value="">{t('None', $locale)}</option>
          {#each containers as c (c.id)}
            <option value={c.id}>{c.name}</option>
          {/each}
        </select>
      </div>
      <div class="flex items-center gap-3">
        <label class="inline-flex items-center gap-1.5 text-xs text-gray-600 dark:text-gray-300">
          <input type="checkbox" bind:checked={checkShowOnStatus} />
          Status page
        </label>
        <button type="submit" class="px-3 py-1.5 text-sm font-medium rounded brand-button text-white">
          Add Check
        </button>
      </div>
    </form>

    {#if checks.length === 0}
      <p class="text-sm text-gray-500 dark:text-gray-400">No network checks configured.</p>
    {:else}
      <div class="overflow-x-auto">
        <table class="w-full text-sm text-left">
          <thead class="text-xs uppercase text-gray-500 dark:text-gray-400 border-b dark:border-gray-700">
            <tr>
              <th class="py-2 pr-3">{t('Name', $locale)}</th>
              <th class="py-2 pr-3">Target</th>
              <th class="py-2 pr-3">{t('Status', $locale)}</th>
              <th class="py-2 pr-3">Latency</th>
              <th class="py-2 pr-3">{t('Actions', $locale)}</th>
            </tr>
          </thead>
          <tbody class="divide-y dark:divide-gray-700">
            {#each checks as c (c.id)}
              <tr>
                <td class="py-2 pr-3 font-medium text-gray-900 dark:text-white">{c.name}</td>
                <td class="py-2 pr-3 text-gray-600 dark:text-gray-300">
                  {c.kind.toUpperCase()} {c.host}{c.port ? `:${c.port}` : ''}
                </td>
                <td class="py-2 pr-3">
                  <span class={`px-2 py-0.5 rounded text-xs font-medium ${statusBadge(c.status)}`}>
                    {c.status}
                  </span>
                </td>
                <td class="py-2 pr-3 text-gray-600 dark:text-gray-300">
                  {c.last_latency_ms !== null ? `${c.last_latency_ms} ms` : '—'}
                </td>
                <td class="py-2 pr-3 space-x-2">
                  <button
                    type="button"
                    onclick={() => void handleRunCheck(c.id)}
                    class="px-2 py-1 text-xs rounded bg-gray-100 hover:bg-gray-200 dark:bg-gray-700 dark:hover:bg-gray-600 text-gray-800 dark:text-gray-200"
                  >
                    {t('Run Now', $locale)}
                  </button>
                  <button
                    type="button"
                    onclick={() => void handleDeleteCheck(c.id)}
                    class="px-2 py-1 text-xs rounded bg-red-100 hover:bg-red-200 dark:bg-red-900/40 text-red-700 dark:text-red-300"
                  >
                    {t('Delete', $locale)}
                  </button>
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/if}
  </section>

  <div class="grid grid-cols-1 lg:grid-cols-2 gap-6">
    <section class="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
      <h2 class="text-lg font-semibold text-gray-900 dark:text-white">Incidents</h2>
      {#if incidents.length === 0}
        <p class="text-sm text-gray-500 dark:text-gray-400">No incidents recorded.</p>
      {:else}
        <div class="space-y-2 max-h-72 overflow-y-auto">
          {#each incidents as inc (inc.id)}
            <div class="p-2.5 rounded border border-gray-200 dark:border-gray-700 flex items-center justify-between text-sm">
              <div>
                <div class="font-medium text-gray-900 dark:text-white">{inc.check_name}</div>
                <div class="text-xs text-gray-500 dark:text-gray-400">
                  Started {new Date(inc.started_at).toLocaleString()}
                  {inc.last_error_code ? ` · ${inc.last_error_code}` : ''}
                </div>
              </div>
              <span class={`px-2 py-0.5 rounded text-xs font-medium ${statusBadge(inc.state)}`}>
                {inc.state}
              </span>
            </div>
          {/each}
        </div>
      {/if}
    </section>

    <section class="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
      <h2 class="text-lg font-semibold text-gray-900 dark:text-white">Notification Connectors</h2>
      <form onsubmit={handleCreateConnector} class="grid grid-cols-1 sm:grid-cols-4 gap-2">
        <select
          bind:value={connKind}
          class="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        >
          <option value="slack">Slack</option>
          <option value="pagerduty">PagerDuty</option>
          <option value="webhook">Webhook</option>
        </select>
        <input
          type="text"
          required
          bind:value={connName}
          placeholder="Ops Slack"
          class="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
        <input
          type="url"
          required
          bind:value={connUrl}
          placeholder="https://hooks.slack.com/..."
          class="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
        <button type="submit" class="px-3 py-1.5 text-sm font-medium rounded brand-button text-white">
          Add Connector
        </button>
      </form>

      {#if connectors.length === 0}
        <p class="text-sm text-gray-500 dark:text-gray-400">No connectors configured.</p>
      {:else}
        <ul class="divide-y dark:divide-gray-700 text-sm">
          {#each connectors as conn (conn.id)}
            <li class="py-2 flex items-center justify-between">
              <div>
                <span class="font-medium text-gray-900 dark:text-white">{conn.name}</span>
                <span class="text-xs uppercase text-gray-500">({conn.kind})</span>
              </div>
              <button
                type="button"
                onclick={() => void handleDeleteConnector(conn.id)}
                class="px-2 py-1 text-xs rounded bg-red-100 hover:bg-red-200 dark:bg-red-900/40 text-red-700 dark:text-red-300"
              >
                {t('Delete', $locale)}
              </button>
            </li>
          {/each}
        </ul>
      {/if}

      {#if deliveries.length > 0}
        <div class="pt-2 border-t dark:border-gray-700">
          <div class="text-xs font-medium text-gray-500 dark:text-gray-400 mb-1">Recent Deliveries</div>
          <div class="space-y-1 max-h-32 overflow-y-auto text-xs">
            {#each deliveries.slice(0, 10) as d, idx (`${d.connector_id}-${d.created_at}-${idx}`)}
              <div class="flex justify-between">
                <span class="text-gray-700 dark:text-gray-300">{d.event}</span>
                <span class={`px-1.5 py-0.5 rounded ${statusBadge(d.status)}`}>
                  {d.status} {d.http_status ? `(${d.http_status})` : ''}
                </span>
              </div>
            {/each}
          </div>
        </div>
      {/if}
    </section>
  </div>

  <div class="grid grid-cols-1 lg:grid-cols-2 gap-6">
    <section class="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
      <div class="flex items-center justify-between">
        <h2 class="text-lg font-semibold text-gray-900 dark:text-white">Resource Breakdown (48h)</h2>
        <select
          value={resourceKind}
          onchange={(e) => {
            resourceKind = (e.currentTarget as HTMLSelectElement).value as ResourceScopeKind;
            selectedResourceId = null;
            resourceHistory = [];
          }}
          class="px-2.5 py-1 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        >
          <option value="container">{t('Containers', $locale)}</option>
          <option value="site">{t('Websites', $locale)}</option>
        </select>
      </div>

      {#if resources.length === 0}
        <p class="text-sm text-gray-500 dark:text-gray-400">No resource samples recorded.</p>
      {:else}
        <div class="space-y-2 text-sm">
          {#each resources as r (r.scope_id)}
            <button
              type="button"
              onclick={() => void handleSelectResource(r.scope_id)}
              class={`w-full text-left p-2 rounded border ${
                selectedResourceId === r.scope_id
                  ? 'border-blue-500 bg-blue-50 dark:bg-blue-900/20'
                  : 'border-gray-200 dark:border-gray-700'
              }`}
            >
              <div class="font-mono text-xs text-gray-700 dark:text-gray-300">{r.scope_id}</div>
              <div class="text-xs text-gray-500 dark:text-gray-400">
                CPU: {r.cpu_millicores}m · Mem: {formatBytes(r.memory_bytes)} · Net: {formatBytes(r.net_rx_bytes)} rx / {formatBytes(r.net_tx_bytes)} tx
              </div>
            </button>
          {/each}
        </div>
      {/if}

      {#if selectedResourceId && resourceHistory.length > 0}
        <div class="text-xs text-gray-500 dark:text-gray-400 pt-2 border-t dark:border-gray-700">
          Loaded {resourceHistory.length} historical samples for {selectedResourceId}.
        </div>
      {/if}
    </section>

    <section class="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h2 class="text-lg font-semibold text-gray-900 dark:text-white">Node Metric History (7d)</h2>
        <div class="flex items-center gap-2">
          <select
            bind:value={selectedNodeId}
            class="px-2 py-1 text-xs rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          >
            <option value="">Select node</option>
            {#each nodes as n (n.node_id)}
              <option value={n.node_id}>{n.name}</option>
            {/each}
          </select>
          <select
            value={historyMinutes}
            onchange={(e) => {
              const mins = Number((e.currentTarget as HTMLSelectElement).value);
              historyMinutes = mins;
              historyBucket = mins >= 1440 ? 3600 : 60;
            }}
            class="px-2 py-1 text-xs rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          >
            <option value={60}>1h</option>
            <option value={360}>6h</option>
            <option value={1440}>24h</option>
            <option value={10080}>7d</option>
          </select>
        </div>
      </div>

      {#if selectedNodeId}
        <p role="status" class="text-sm text-gray-600 dark:text-gray-300">
          Live network traffic · {trafficStatus}{liveTraffic ? ` · RX ${liveTraffic.rx.toFixed(1)} kbps · TX ${liveTraffic.tx.toFixed(1)} kbps` : ''}
        </p>
      {/if}
      {#if metricHistory.length === 0}
        <p class="text-sm text-gray-500 dark:text-gray-400">No historical metric points for this window.</p>
      {:else}
        <div class="max-h-60 overflow-y-auto text-xs space-y-1">
          {#each metricHistory.slice(-20) as pt (pt.bucket_start)}
            <div class="flex justify-between py-1 border-b dark:border-gray-700">
              <span class="text-gray-500">{new Date(pt.bucket_start * 1000).toLocaleString()}</span>
              <span class="text-gray-800 dark:text-gray-200">
                CPU {pt.cpu_usage_percent.toFixed(1)}% · Samples {pt.samples}
              </span>
            </div>
          {/each}
        </div>
      {/if}
    </section>
  </div>

  <section class="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
    <div class="flex items-center justify-between">
      <h2 class="text-lg font-semibold text-gray-900 dark:text-white">Public Status Page</h2>
      {#if statusPage && statusPage.enabled}
        <a
          href={`/status/${statusPage.slug}`}
          class="text-sm text-blue-600 hover:underline dark:text-blue-400"
        >
          Open /status/{statusPage.slug}
        </a>
      {/if}
    </div>

    <form onsubmit={handleSaveStatusPage} class="grid grid-cols-1 sm:grid-cols-4 gap-3 items-end">
      <div>
        <label for="status-slug" class="block text-xs text-gray-500 dark:text-gray-400 mb-1">Slug</label>
        <input
          id="status-slug"
          type="text"
          required
          bind:value={slug}
          placeholder="acme-cloud"
          class="w-full px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
      </div>
      <div>
        <label for="status-title" class="block text-xs text-gray-500 dark:text-gray-400 mb-1">Title</label>
        <input
          id="status-title"
          type="text"
          required
          bind:value={pageTitle}
          placeholder="Acme Status"
          class="w-full px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
      </div>
      <label class="inline-flex items-center gap-2 text-sm text-gray-700 dark:text-gray-300 py-1.5">
        <input type="checkbox" bind:checked={pageEnabled} />
        Publicly enabled
      </label>
      <button type="submit" class="px-3 py-1.5 text-sm font-medium rounded brand-button text-white">
        Save Status Page
      </button>
    </form>
  </section>

  <Sprint38ObservabilityPanels />
</div>

<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from '$lib/api';
  import PluginExtensions from '$lib/components/PluginExtensions.svelte';
  import { locale, t } from '$lib/localization';
  import type {
    AlertDeliveryRecord,
    AlertMetric,
    AlertOperator,
    AlertRuleRecord,
    AlertSeverity,
    AlertStateRecord,
    CapabilitiesResponse,
    HealthResponse,
    JobRecord,
    NodeMetricSample,
    NodeRecord,
  } from '$lib/types';

  const REFRESH_INTERVAL_MS = 30_000;
  const METRIC_STALE_AFTER_MS = 90_000;

  const errorMessage = (error: unknown): string => {
    const value = error as { response?: { data?: { error?: { message?: string } } }; message?: string };
    if (value.response?.data?.error?.message) return value.response.data.error.message;
    if (value.response && 'status' in value.response) {
      const status = (value.response as { status?: number }).status;
      if (status === 401 || status === 403) return 'You are not authorized to view live telemetry and alerts.';
    }
    return value.message || 'Failed to load dashboard data.';
  };

  const formatDate = (value: string): string => {
    const date = new Date(value);
    return Number.isNaN(date.getTime()) ? 'Unknown' : date.toLocaleString();
  };

  const formatMemory = (kilobytes: number): string => {
    const megabytes = kilobytes / 1024;
    return megabytes >= 1024
      ? `${(megabytes / 1024).toFixed(1)} GiB`
      : `${megabytes.toFixed(0)} MiB`;
  };

  const memoryPercent = (sample: NodeMetricSample): number => {
    const total = sample.memory_used_kb + sample.memory_available_kb;
    return total > 0 ? (sample.memory_used_kb / total) * 100 : 0;
  };

  const isStale = (sample: NodeMetricSample): boolean => {
    const timestamp = new Date(sample.recorded_at).getTime();
    return Number.isNaN(timestamp) || Date.now() - timestamp > METRIC_STALE_AFTER_MS;
  };

  const METRIC_LABELS: Record<AlertMetric, string> = {
    cpu_usage_percent: 'CPU usage (%)',
    memory_used_percent: 'Memory used (%)',
    disk_io_ops: 'Disk I/O operations',
  };

  interface RuleFormState {
    name: string;
    metric: AlertMetric;
    operator: AlertOperator;
    threshold: string;
    severity: AlertSeverity;
    webhook_url: string;
    webhook_secret: string;
  }

  const initialRuleForm: RuleFormState = {
    name: '',
    metric: 'cpu_usage_percent',
    operator: 'above',
    threshold: '85',
    severity: 'warning',
    webhook_url: '',
    webhook_secret: '',
  };

  let health = $state<HealthResponse | null>(null);
  let capabilities = $state<CapabilitiesResponse | null>(null);
  let nodes = $state<NodeRecord[]>([]);
  let jobs = $state<JobRecord[]>([]);
  let samples = $state<NodeMetricSample[]>([]);
  let history = $state<NodeMetricSample[]>([]);
  let activeAlerts = $state<AlertStateRecord[]>([]);
  let rules = $state<AlertRuleRecord[]>([]);
  let deliveries = $state<AlertDeliveryRecord[]>([]);
  let selectedNodeId = $state('');
  let selectedNodeRef = '';
  let isLoading = $state(true);
  let isRefreshing = $state(false);
  let isHistoryLoading = $state(false);
  let error = $state<string | null>(null);
  let historyError = $state<string | null>(null);
  let ruleError = $state<string | null>(null);
  let ruleSuccess = $state<string | null>(null);
  let isSavingRule = $state(false);
  let deletingRuleId = $state<string | null>(null);
  let ruleForm = $state<RuleFormState>({ ...initialRuleForm });

  async function loadData() {
    isRefreshing = true;
    try {
      const [healthData, capabilitiesData, nodeData, jobData, latest, active, ruleData, deliveryData] =
        await Promise.all([
          api.getHealth(),
          api.getCapabilities(),
          api.getNodes(),
          api.getJobs(),
          api.getLatestMetrics(),
          api.getActiveAlerts(),
          api.getAlertRules(),
          api.getAlertDeliveries(10),
        ]);

      health = healthData;
      capabilities = capabilitiesData;
      nodes = nodeData;
      jobs = jobData;
      samples = latest;
      activeAlerts = active;
      rules = ruleData;
      deliveries = deliveryData;
      error = null;

      const historyNodeId = latest.some((sample) => sample.node_id === selectedNodeRef)
        ? selectedNodeRef
        : latest[0]?.node_id || '';
      selectedNodeRef = historyNodeId;
      selectedNodeId = historyNodeId;
      if (historyNodeId) {
        try {
          history = await api.getNodeMetrics(historyNodeId);
          historyError = null;
        } catch (historyLoadError) {
          historyError = errorMessage(historyLoadError);
        }
      } else {
        history = [];
        historyError = null;
      }
    } catch (loadError) {
      error = errorMessage(loadError);
    } finally {
      isLoading = false;
      isRefreshing = false;
    }
  }

  onMount(() => {
    void loadData();
    const interval = window.setInterval(() => void loadData(), REFRESH_INTERVAL_MS);
    return () => window.clearInterval(interval);
  });

  async function selectNode(nodeId: string) {
    selectedNodeRef = nodeId;
    selectedNodeId = nodeId;
    isHistoryLoading = true;
    historyError = null;
    try {
      history = await api.getNodeMetrics(nodeId);
    } catch (historyLoadError) {
      history = [];
      historyError = errorMessage(historyLoadError);
    } finally {
      isHistoryLoading = false;
    }
  }

  async function submitRule(event: SubmitEvent) {
    event.preventDefault();
    isSavingRule = true;
    ruleError = null;
    ruleSuccess = null;
    try {
      const rule = await api.createAlertRule({
        ...ruleForm,
        threshold: Number(ruleForm.threshold),
        enabled: true,
      });
      rules = [...rules, rule];
      ruleForm = { ...initialRuleForm };
      ruleSuccess = 'Alert rule created. The webhook secret is stored encrypted and will not be shown again.';
      await loadData();
    } catch (saveError) {
      ruleError = errorMessage(saveError);
    } finally {
      isSavingRule = false;
    }
  }

  async function removeRule(ruleId: string) {
    deletingRuleId = ruleId;
    ruleError = null;
    ruleSuccess = null;
    try {
      await api.deleteAlertRule(ruleId);
      rules = rules.filter((rule) => rule.id !== ruleId);
      activeAlerts = activeAlerts.filter((alert) => alert.rule_id !== ruleId);
      deliveries = deliveries.filter((delivery) => delivery.rule_id !== ruleId);
      ruleSuccess = 'Alert rule deleted.';
    } catch (deleteError) {
      ruleError = errorMessage(deleteError);
    } finally {
      deletingRuleId = null;
    }
  }

  let sampleByNode = $derived(new Map(samples.map((sample) => [sample.node_id, sample])));
  let ruleById = $derived(new Map(rules.map((rule) => [rule.id, rule])));
  let selectedSample = $derived(sampleByNode.get(selectedNodeId));
  let selectedNode = $derived(nodes.find((node) => node.node_id === selectedNodeId));
  let chartCoordinates = $derived(
    history.map((sample, index) => {
      const x = history.length <= 1 ? 50 : (index / (history.length - 1)) * 100;
      const y = 76 - (Math.max(0, Math.min(100, sample.cpu_usage_percent)) / 100) * 64;
      return { x, y };
    })
  );
  let chartPoints = $derived(chartCoordinates.map(({ x, y }) => `${x},${y}`).join(' '));
  let failedJobs = $derived(jobs.filter((job) => job.state === 'failed').length);
  let runningJobs = $derived(jobs.filter((job) => job.state === 'running').length);
  let queuedJobs = $derived(jobs.filter((job) => job.state === 'queued').length);
  let onlineNodes = $derived(nodes.filter((node) => node.state === 'online').length);
</script>

<main class="space-y-6">
  <header class="flex flex-wrap items-center justify-between gap-3">
    <div>
      <h1 class="text-2xl font-semibold text-gray-900 dark:text-white">{t('Dashboard', $locale)}</h1>
      <p class="mt-1 text-sm text-gray-600 dark:text-gray-300">
        Live node telemetry, job health, and alert delivery.
      </p>
    </div>
    <button
      type="button"
      onclick={() => void loadData()}
      disabled={isRefreshing}
      class="rounded bg-blue-600 px-4 py-2 text-white hover:bg-blue-700 disabled:cursor-not-allowed disabled:opacity-50"
    >
      {isRefreshing ? 'Refreshing…' : 'Refresh dashboard'}
    </button>
  </header>

  {#if error}
    <div
      role="alert"
      class="rounded border border-red-300 bg-red-50 px-4 py-3 text-red-800 dark:border-red-800 dark:bg-red-950 dark:text-red-200"
    >
      <p>{error}</p>
      <button type="button" onclick={() => void loadData()} class="mt-2 underline">{t('Retry', $locale)}</button>
    </div>
  {/if}

  <PluginExtensions slot="dashboard" />

  <section aria-labelledby="telemetry-heading" class="space-y-4">
    <div>
      <h2 id="telemetry-heading" class="text-lg font-semibold text-gray-900 dark:text-white">
        Node telemetry
      </h2>
      <p class="mt-1 text-sm text-gray-600 dark:text-gray-300">
        Agent samples refresh every 30 seconds. History is limited to the most recent 120 samples per node.
      </p>
    </div>

    {#if isLoading && nodes.length === 0}
      <p
        role="status"
        class="rounded border border-gray-200 bg-white p-5 text-gray-600 dark:border-gray-700 dark:bg-gray-800 dark:text-gray-300"
      >
        Loading telemetry…
      </p>
    {:else if nodes.length === 0}
      <div class="rounded border border-gray-200 bg-white p-5 dark:border-gray-700 dark:bg-gray-800">
        <p class="font-medium text-gray-900 dark:text-white">{t('No nodes registered yet.', $locale)}</p>
        <p class="mt-1 text-sm text-gray-600 dark:text-gray-300">
          A running FusionPanel agent will appear here after it registers with the API.
        </p>
      </div>
    {:else}
      <div class="overflow-x-auto rounded-lg border border-gray-200 bg-white shadow-sm dark:border-gray-700 dark:bg-gray-800">
        <table class="min-w-full divide-y divide-gray-200 text-left dark:divide-gray-700">
          <caption class="sr-only">Current telemetry for registered FusionPanel nodes</caption>
          <thead class="bg-gray-50 text-xs uppercase tracking-wide text-gray-500 dark:bg-gray-900 dark:text-gray-400">
            <tr>
              <th scope="col" class="px-4 py-3">{t('Node', $locale)}</th>
              <th scope="col" class="px-4 py-3">Node status</th>
              <th scope="col" class="px-4 py-3">Telemetry</th>
              <th scope="col" class="px-4 py-3">CPU</th>
              <th scope="col" class="px-4 py-3">Memory</th>
              <th scope="col" class="px-4 py-3">Disk I/O</th>
              <th scope="col" class="px-4 py-3">Sample time</th>
            </tr>
          </thead>
          <tbody class="divide-y divide-gray-200 dark:divide-gray-700">
            {#each nodes as node (node.node_id)}
              {@const sample = sampleByNode.get(node.node_id)}
              {@const stale = sample ? isStale(sample) : false}
              <tr>
                <th scope="row" class="px-4 py-4 font-medium text-gray-900 dark:text-white">
                  <span>{node.name}</span>
                  <span class="mt-1 block font-mono text-xs font-normal text-gray-500 dark:text-gray-400">{node.node_id}</span>
                </th>
                <td class="px-4 py-4 text-sm capitalize text-gray-700 dark:text-gray-200">{node.state}</td>
                <td class="px-4 py-4 text-sm">
                  {#if sample}
                    <span class={stale ? 'text-amber-700 dark:text-amber-300' : 'text-green-700 dark:text-green-300'}>
                      {stale ? 'Stale' : 'Fresh'}
                    </span>
                  {:else}
                    <span class="text-gray-500 dark:text-gray-400">Waiting for first sample</span>
                  {/if}
                </td>
                <td class="px-4 py-4 text-sm text-gray-700 dark:text-gray-200">
                  {sample ? `${sample.cpu_usage_percent.toFixed(1)}%` : '—'}
                </td>
                <td class="px-4 py-4 text-sm text-gray-700 dark:text-gray-200">
                  {sample
                    ? `${memoryPercent(sample).toFixed(1)}% (${formatMemory(sample.memory_used_kb)} / ${formatMemory(sample.memory_used_kb + sample.memory_available_kb)})`
                    : '—'}
                </td>
                <td class="px-4 py-4 text-sm text-gray-700 dark:text-gray-200">
                  {sample ? sample.disk_io_ops.toLocaleString() : '—'}
                </td>
                <td class="px-4 py-4 text-sm text-gray-600 dark:text-gray-300">
                  {sample ? formatDate(sample.recorded_at) : '—'}
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/if}

    {#if selectedSample}
      <div class="rounded-lg border border-gray-200 bg-white p-5 shadow-sm dark:border-gray-700 dark:bg-gray-800">
        <div class="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h3 class="font-medium text-gray-900 dark:text-white">Recent CPU history</h3>
            <p class="text-sm text-gray-600 dark:text-gray-300">
              {selectedNode?.name || selectedNodeId} · {history.length} of up to 120 samples
            </p>
          </div>
          {#if samples.length > 1}
            <label class="text-sm text-gray-700 dark:text-gray-200">
              Node history
              <select
                aria-label="Node history"
                value={selectedNodeId}
                onchange={(event) => void selectNode((event.currentTarget as HTMLSelectElement).value)}
                class="ml-2 rounded border border-gray-300 bg-white px-2 py-1 dark:border-gray-600 dark:bg-gray-900"
              >
                {#each samples as sample (sample.node_id)}
                  <option value={sample.node_id}>
                    {nodes.find((node) => node.node_id === sample.node_id)?.name || sample.node_id}
                  </option>
                {/each}
              </select>
            </label>
          {/if}
        </div>
        {#if historyError}
          <p role="alert" class="mt-3 text-sm text-red-700 dark:text-red-300">{historyError}</p>
        {:else if isHistoryLoading}
          <p role="status" class="mt-3 text-sm text-gray-600 dark:text-gray-300">Loading node history…</p>
        {:else if history.length === 0}
          <p class="mt-3 text-sm text-gray-600 dark:text-gray-300">No historical samples are available for this node.</p>
        {:else}
          <svg
            role="img"
            aria-label={`CPU history for ${selectedNode?.name || selectedNodeId}`}
            viewBox="0 0 100 80"
            class="mt-4 h-28 w-full overflow-visible"
            preserveAspectRatio="none"
          >
            <line x1="0" y1="12" x2="100" y2="12" stroke="currentColor" stroke-opacity="0.15" />
            <line x1="0" y1="44" x2="100" y2="44" stroke="currentColor" stroke-opacity="0.15" />
            <line x1="0" y1="76" x2="100" y2="76" stroke="currentColor" stroke-opacity="0.15" />
            <polyline points={chartPoints} fill="none" stroke="#2563eb" stroke-width="2" vector-effect="non-scaling-stroke" />
            {#each chartCoordinates as { x, y }, index (`${history[index].recorded_at}:${index}`)}
              <circle cx={x} cy={y} r="1.5" fill="#2563eb" />
            {/each}
          </svg>
          <div class="flex justify-between text-xs text-gray-500 dark:text-gray-400">
            <span>{history[0] ? formatDate(history[0].recorded_at) : ''}</span>
            <span>{history[history.length - 1] ? formatDate(history[history.length - 1].recorded_at) : ''}</span>
          </div>
        {/if}
      </div>
    {/if}
  </section>

  <section aria-labelledby="health-heading" class="grid grid-cols-1 gap-4 md:grid-cols-2">
    <div class="rounded-lg border border-gray-200 bg-white p-5 shadow-sm dark:border-gray-700 dark:bg-gray-800">
      <h2 id="health-heading" class="font-semibold text-gray-900 dark:text-white">Node and job health</h2>
      <dl class="mt-4 grid grid-cols-2 gap-4 text-sm">
        <div>
          <dt class="text-gray-500 dark:text-gray-400">Nodes online</dt>
          <dd class="mt-1 text-lg font-semibold text-gray-900 dark:text-white">{onlineNodes} / {nodes.length}</dd>
        </div>
        <div>
          <dt class="text-gray-500 dark:text-gray-400">Jobs running</dt>
          <dd class="mt-1 text-lg font-semibold text-gray-900 dark:text-white">{runningJobs}</dd>
        </div>
        <div>
          <dt class="text-gray-500 dark:text-gray-400">Jobs queued</dt>
          <dd class="mt-1 text-lg font-semibold text-gray-900 dark:text-white">{queuedJobs}</dd>
        </div>
        <div>
          <dt class="text-gray-500 dark:text-gray-400">Jobs failed</dt>
          <dd class="mt-1 text-lg font-semibold text-gray-900 dark:text-white">{failedJobs}</dd>
        </div>
      </dl>
    </div>
    <div class="rounded-lg border border-gray-200 bg-white p-5 shadow-sm dark:border-gray-700 dark:bg-gray-800">
      <h2 class="font-semibold text-gray-900 dark:text-white">API status</h2>
      {#if health}
        <dl class="mt-4 grid grid-cols-2 gap-4 text-sm">
          <div>
            <dt class="text-gray-500 dark:text-gray-400">{t('Status', $locale)}</dt>
            <dd class="mt-1 font-medium text-gray-900 dark:text-white">{health.status}</dd>
          </div>
          <div>
            <dt class="text-gray-500 dark:text-gray-400">Version</dt>
            <dd class="mt-1 font-medium text-gray-900 dark:text-white">{health.version}</dd>
          </div>
          <div class="col-span-2">
            <dt class="text-gray-500 dark:text-gray-400">Capabilities</dt>
            <dd class="mt-1 text-gray-700 dark:text-gray-200">
              {capabilities?.capabilities.join(', ') || 'None reported'}
            </dd>
          </div>
        </dl>
      {:else}
        <p class="mt-4 text-sm text-gray-600 dark:text-gray-300">No API health data available.</p>
      {/if}
    </div>
  </section>

  <section aria-labelledby="alerts-heading" class="space-y-4">
    <div class="flex flex-wrap items-end justify-between gap-3">
      <div>
        <h2 id="alerts-heading" class="text-lg font-semibold text-gray-900 dark:text-white">
          Alerts and signed webhooks
        </h2>
        <p class="mt-1 text-sm text-gray-600 dark:text-gray-300">
          Rules evaluate live CPU, memory, and disk-I/O samples.
        </p>
      </div>
      <p class="text-sm text-gray-700 dark:text-gray-200">
        {activeAlerts.length} active alert{activeAlerts.length === 1 ? '' : 's'}
      </p>
    </div>

    {#if activeAlerts.length > 0}
      <div class="overflow-x-auto rounded-lg border border-amber-300 bg-amber-50 dark:border-amber-800 dark:bg-amber-950">
        <table class="min-w-full divide-y divide-amber-200 text-left dark:divide-amber-900">
          <caption class="px-4 py-3 text-left font-medium text-amber-900 dark:text-amber-100">Active alerts</caption>
          <thead class="text-xs uppercase tracking-wide text-amber-800 dark:text-amber-200">
            <tr>
              <th class="px-4 py-2">Rule</th>
              <th class="px-4 py-2">{t('Node', $locale)}</th>
              <th class="px-4 py-2">Current value</th>
              <th class="px-4 py-2">Since</th>
            </tr>
          </thead>
          <tbody class="divide-y divide-amber-200 text-sm text-amber-950 dark:divide-amber-900 dark:text-amber-100">
            {#each activeAlerts as alert (`${alert.rule_id}:${alert.node_id}`)}
              {@const rule = ruleById.get(alert.rule_id)}
              <tr>
                <td class="px-4 py-3">{rule?.name || alert.rule_id}</td>
                <td class="px-4 py-3">{nodes.find((node) => node.node_id === alert.node_id)?.name || alert.node_id}</td>
                <td class="px-4 py-3">
                  {rule
                    ? `${METRIC_LABELS[rule.metric]} ${rule.operator} ${alert.last_value.toFixed(1)}`
                    : alert.last_value.toFixed(1)}
                </td>
                <td class="px-4 py-3">{alert.started_at ? formatDate(alert.started_at) : formatDate(alert.updated_at)}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/if}

    <div class="grid grid-cols-1 gap-5 lg:grid-cols-[minmax(0,1fr)_minmax(18rem,0.8fr)]">
      <div class="rounded-lg border border-gray-200 bg-white p-5 shadow-sm dark:border-gray-700 dark:bg-gray-800">
        <h3 class="font-medium text-gray-900 dark:text-white">Alert rules</h3>
        {#if rules.length === 0}
          <p class="mt-3 text-sm text-gray-600 dark:text-gray-300">No alert rules configured.</p>
        {:else}
          <ul class="mt-3 divide-y divide-gray-200 dark:divide-gray-700">
            {#each rules as rule (rule.id)}
              <li class="flex flex-wrap items-center justify-between gap-3 py-3">
                <div>
                  <p class="font-medium text-gray-900 dark:text-white">{rule.name}</p>
                  <p class="text-sm text-gray-600 dark:text-gray-300">
                    {METRIC_LABELS[rule.metric]} {rule.operator} {rule.threshold} · {rule.severity} · {rule.enabled ? 'enabled' : 'disabled'}
                  </p>
                  <p class="break-all text-xs text-gray-500 dark:text-gray-400">
                    {rule.webhook_url} · {rule.has_secret ? 'secret stored' : 'no secret'}
                  </p>
                </div>
                <button
                  type="button"
                  onclick={() => void removeRule(rule.id)}
                  disabled={deletingRuleId === rule.id}
                  class="rounded border border-red-300 px-3 py-1.5 text-sm text-red-700 hover:bg-red-50 disabled:opacity-50 dark:border-red-800 dark:text-red-300 dark:hover:bg-red-950"
                >
                  {deletingRuleId === rule.id ? 'Deleting…' : 'Delete'}
                </button>
              </li>
            {/each}
          </ul>
        {/if}

        <h3 class="mt-6 font-medium text-gray-900 dark:text-white">Recent webhook deliveries</h3>
        {#if deliveries.length === 0}
          <p class="mt-3 text-sm text-gray-600 dark:text-gray-300">No webhook deliveries recorded yet.</p>
        {:else}
          <div class="mt-3 overflow-x-auto">
            <table class="min-w-full text-left text-sm">
              <thead class="text-xs uppercase text-gray-500 dark:text-gray-400">
                <tr>
                  <th class="py-2 pr-3">Event</th>
                  <th class="py-2 pr-3">{t('Status', $locale)}</th>
                  <th class="py-2 pr-3">Attempts</th>
                  <th class="py-2">{t('Updated', $locale)}</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-gray-200 dark:divide-gray-700">
                {#each deliveries as delivery (delivery.id)}
                  <tr>
                    <td class="py-2 pr-3 text-gray-800 dark:text-gray-200">
                      {ruleById.get(delivery.rule_id)?.name || delivery.rule_id} · {delivery.event}
                    </td>
                    <td class="py-2 pr-3 capitalize text-gray-800 dark:text-gray-200">
                      {delivery.status}{delivery.last_error ? ` (${delivery.last_error})` : ''}
                    </td>
                    <td class="py-2 pr-3 text-gray-800 dark:text-gray-200">{delivery.attempt_count}</td>
                    <td class="py-2 text-gray-600 dark:text-gray-300">{formatDate(delivery.updated_at)}</td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        {/if}
      </div>

      <form
        onsubmit={submitRule}
        class="space-y-3 rounded-lg border border-gray-200 bg-white p-5 shadow-sm dark:border-gray-700 dark:bg-gray-800"
      >
        <h3 class="font-medium text-gray-900 dark:text-white">Create alert rule</h3>
        <label class="block text-sm text-gray-700 dark:text-gray-200">
          {t('Name', $locale)}
          <input
            required
            maxlength={128}
            bind:value={ruleForm.name}
            class="mt-1 w-full rounded border border-gray-300 bg-white px-3 py-2 dark:border-gray-600 dark:bg-gray-900"
          />
        </label>
        <div class="grid grid-cols-2 gap-3">
          <label class="block text-sm text-gray-700 dark:text-gray-200">
            Metric
            <select
              bind:value={ruleForm.metric}
              class="mt-1 w-full rounded border border-gray-300 bg-white px-2 py-2 dark:border-gray-600 dark:bg-gray-900"
            >
              {#each Object.entries(METRIC_LABELS) as [value, label] (value)}
                <option {value}>{label}</option>
              {/each}
            </select>
          </label>
          <label class="block text-sm text-gray-700 dark:text-gray-200">
            Condition
            <select
              bind:value={ruleForm.operator}
              class="mt-1 w-full rounded border border-gray-300 bg-white px-2 py-2 dark:border-gray-600 dark:bg-gray-900"
            >
              <option value="above">Above</option>
              <option value="below">Below</option>
            </select>
          </label>
        </div>
        <div class="grid grid-cols-2 gap-3">
          <label class="block text-sm text-gray-700 dark:text-gray-200">
            Threshold
            <input
              type="number"
              required
              min="0"
              max={ruleForm.metric === 'disk_io_ops' ? '1000000000000000' : '100'}
              step={ruleForm.metric === 'disk_io_ops' ? '1' : '0.1'}
              bind:value={ruleForm.threshold}
              class="mt-1 w-full rounded border border-gray-300 bg-white px-3 py-2 dark:border-gray-600 dark:bg-gray-900"
            />
          </label>
          <label class="block text-sm text-gray-700 dark:text-gray-200">
            Severity
            <select
              bind:value={ruleForm.severity}
              class="mt-1 w-full rounded border border-gray-300 bg-white px-2 py-2 dark:border-gray-600 dark:bg-gray-900"
            >
              <option value="info">Info</option>
              <option value="warning">Warning</option>
              <option value="critical">Critical</option>
            </select>
          </label>
        </div>
        <label class="block text-sm text-gray-700 dark:text-gray-200">
          Webhook URL
          <input
            type="url"
            required
            maxlength={2048}
            bind:value={ruleForm.webhook_url}
            placeholder="https://alerts.example.com/hooks/fusionpanel"
            class="mt-1 w-full rounded border border-gray-300 bg-white px-3 py-2 dark:border-gray-600 dark:bg-gray-900"
          />
        </label>
        <label class="block text-sm text-gray-700 dark:text-gray-200">
          Signing secret
          <input
            type="password"
            required
            minlength={32}
            maxlength={1024}
            autocomplete="new-password"
            bind:value={ruleForm.webhook_secret}
            class="mt-1 w-full rounded border border-gray-300 bg-white px-3 py-2 dark:border-gray-600 dark:bg-gray-900"
          />
          <span class="mt-1 block text-xs text-gray-500 dark:text-gray-400">
            At least 32 characters. It is not returned by the API.
          </span>
        </label>
        {#if ruleError}
          <p role="alert" class="text-sm text-red-700 dark:text-red-300">{ruleError}</p>
        {/if}
        {#if ruleSuccess}
          <p role="status" class="text-sm text-green-700 dark:text-green-300">{ruleSuccess}</p>
        {/if}
        <button
          type="submit"
          disabled={isSavingRule}
          class="w-full rounded brand-button px-4 py-2 font-medium text-white disabled:cursor-not-allowed disabled:opacity-50"
        >
          {isSavingRule ? 'Creating…' : 'Create alert rule'}
        </button>
      </form>
    </div>
  </section>
</main>

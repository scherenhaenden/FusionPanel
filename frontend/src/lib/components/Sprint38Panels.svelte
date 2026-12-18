<script lang="ts">
  import { onMount } from 'svelte';
  import { locale, t } from '$lib/localization';
  import { api } from '$lib/api';
  import type {
    NetworkTrafficSample,
    NetworkTrafficScopeKind,
    OtelExportConfig,
    OtelProtocol,
    OtelSpanRecord,
    PrometheusFederationConfig,
  } from '$lib/types/otel_ext';

  function errMsg(err: unknown, fallback: string): string {
    const val = err as { response?: { data?: { error?: { message?: string } } }; message?: string };
    return val?.response?.data?.error?.message || val?.message || fallback;
  }

  let notice = $state<string | null>(null);
  let error = $state<string | null>(null);

  // OBS-03: Live Network Traffic
  let nextSeq = $state<number>(0);
  let latestScopes = $state<NetworkTrafficSample[]>([]);
  let totalRxKbps = $state<number>(0);
  let totalTxKbps = $state<number>(0);
  let totalActiveConns = $state<number>(0);
  let netScopeKind = $state<NetworkTrafficScopeKind>('interface');
  let netScopeName = $state('eth0');
  let netRxKbps = $state('125.5');
  let netTxKbps = $state('64.2');
  let netConns = $state('14');

  // OBS-08: Prometheus Federation
  let promConfig = $state<PrometheusFederationConfig | null>(null);
  let promEnabled = $state(true);
  let promToken = $state('');
  let promCluster = $state('default');
  let promRegion = $state('local');
  let promEnv = $state('production');

  // OTel OTLP & traceparent
  let otelConfig = $state<OtelExportConfig | null>(null);
  let otelEndpoint = $state('https://otel-collector.example.test:4318');
  let otelProtocol = $state<OtelProtocol>('http/protobuf');
  let otelSampleRate = $state('1.0');
  let otelServiceName = $state('fusionpanel-control-plane');
  let otelEnabled = $state(false);
  let otelAuthHeader = $state('');
  let spans = $state<OtelSpanRecord[]>([]);
  let testTraceparent = $state('00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01');
  let testJobKind = $state('nginx.reload');

  async function loadAll() {
    if (
      typeof api.streamNetworkTraffic !== 'function' ||
      typeof api.getPrometheusFederationConfig !== 'function' ||
      typeof api.getOtelConfig !== 'function' ||
      typeof api.listOtelSpans !== 'function'
    ) {
      return;
    }

    try {
      const [netRes, promRes, otelRes, spanList] = await Promise.all([
        api.streamNetworkTraffic({ since_seq: 0, limit: 100 }),
        api.getPrometheusFederationConfig(),
        api.getOtelConfig(),
        api.listOtelSpans({ limit: 25 }),
      ]);

      nextSeq = netRes.next_seq;
      latestScopes = netRes.latest_by_scope;
      totalRxKbps = netRes.total_rx_kbps;
      totalTxKbps = netRes.total_tx_kbps;
      totalActiveConns = netRes.total_active_conns;

      promConfig = promRes;
      promEnabled = promRes.enabled;
      promCluster = promRes.cluster;
      promRegion = promRes.region;
      promEnv = promRes.env;

      otelConfig = otelRes;
      if (otelRes.endpoint_url) otelEndpoint = otelRes.endpoint_url;
      otelProtocol = otelRes.protocol;
      otelSampleRate = String(otelRes.sample_rate);
      otelServiceName = otelRes.service_name;
      otelEnabled = otelRes.enabled;

      spans = spanList;
    } catch (err) {
      error = errMsg(err, 'Failed to load Sprint 38 telemetry panels.');
    }
  }

  onMount(() => {
    void loadAll();
  });

  async function handlePollStream() {
    error = null;
    try {
      const res = await api.streamNetworkTraffic({ since_seq: nextSeq, limit: 100 });
      nextSeq = res.next_seq;
      latestScopes = res.latest_by_scope;
      totalRxKbps = res.total_rx_kbps;
      totalTxKbps = res.total_tx_kbps;
      totalActiveConns = res.total_active_conns;
      notice = `Delta stream synced (${res.samples.length} new samples, seq=${res.next_seq}).`;
    } catch (err) {
      error = errMsg(err, 'Failed to poll network traffic stream.');
    }
  }

  async function handleIngestTraffic(e: SubmitEvent) {
    e.preventDefault();
    error = null;
    try {
      const rx = Number(netRxKbps) || 0;
      const tx = Number(netTxKbps) || 0;
      await api.ingestNetworkTraffic({
        scope_kind: netScopeKind,
        scope_name: netScopeName.trim(),
        rx_bytes: Math.round(rx * 1024),
        tx_bytes: Math.round(tx * 1024),
        rx_kbps: rx,
        tx_kbps: tx,
        active_conns: Number(netConns) || 0,
      });
      await handlePollStream();
      notice = `Ingested ${netScopeKind} traffic sample for ${netScopeName}.`;
    } catch (err) {
      error = errMsg(err, 'Failed to ingest network traffic sample.');
    }
  }

  async function handleSavePrometheus(e: SubmitEvent) {
    e.preventDefault();
    error = null;
    try {
      const updated = await api.updatePrometheusFederationConfig({
        enabled: promEnabled,
        scrape_token: promToken.trim() || undefined,
        cluster: promCluster.trim(),
        region: promRegion.trim(),
        env: promEnv.trim(),
      });
      promConfig = updated;
      promToken = '';
      notice = 'Prometheus federation & scrape token configuration saved.';
    } catch (err) {
      error = errMsg(err, 'Failed to save Prometheus federation config.');
    }
  }

  async function handleSaveOtel(e: SubmitEvent) {
    e.preventDefault();
    error = null;
    try {
      const headers: Record<string, string> = {};
      if (otelAuthHeader.trim()) {
        headers.Authorization = otelAuthHeader.trim();
      }
      const updated = await api.updateOtelConfig({
        endpoint_url: otelEndpoint.trim(),
        protocol: otelProtocol,
        sample_rate: Number(otelSampleRate),
        enabled: otelEnabled,
        service_name: otelServiceName.trim(),
        headers,
      });
      otelConfig = updated;
      otelAuthHeader = '';
      notice = 'OpenTelemetry OTLP export configuration saved.';
    } catch (err) {
      error = errMsg(err, 'Failed to save OTLP configuration.');
    }
  }

  async function handlePropagateJob(e: SubmitEvent) {
    e.preventDefault();
    error = null;
    try {
      const res = await api.propagateOtelJob({
        job_kind: testJobKind.trim(),
        traceparent: testTraceparent.trim() || undefined,
      });
      spans = await api.listOtelSpans({ limit: 25 });
      notice = `Propagated traceparent ${res.propagated_traceparent} to job ${res.job_id}.`;
    } catch (err) {
      error = errMsg(err, 'Failed to propagate traceparent to agent job.');
    }
  }
</script>

<div class="space-y-6">
  {#if error}
    <div class="p-3 rounded bg-red-50 dark:bg-red-900/30 text-red-700 dark:text-red-300 text-sm">
      {error}
    </div>
  {/if}
  {#if notice}
    <div class="p-3 rounded bg-blue-50 dark:bg-blue-900/30 text-blue-700 dark:text-blue-300 text-sm">
      {notice}
    </div>
  {/if}

  <!-- OBS-03: Live Network Traffic Streaming -->
  <section class="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-4">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div>
        <h2 class="text-lg font-semibold text-gray-900 dark:text-white">
          Live Per-Interface &amp; Per-Vhost Network Traffic
        </h2>
        <p class="text-xs text-gray-500 dark:text-gray-400">
          Total RX {totalRxKbps.toFixed(1)} kbps · TX {totalTxKbps.toFixed(1)} kbps · Active Conns
          {totalActiveConns} · Stream seq {nextSeq}
        </p>
      </div>
      <button
        type="button"
        onclick={() => void handlePollStream()}
        class="px-3 py-1.5 text-sm font-medium rounded bg-indigo-600 text-white hover:bg-indigo-700"
      >
        Poll Delta Stream
      </button>
    </div>

    <form onsubmit={handleIngestTraffic} class="grid grid-cols-1 sm:grid-cols-6 gap-2 items-end">
      <div>
        <label for="net-scope-kind" class="block text-xs text-gray-500 dark:text-gray-400 mb-1">Scope</label>
        <select
          id="net-scope-kind"
          aria-label="Traffic Scope Kind"
          bind:value={netScopeKind}
          class="w-full px-2 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        >
          <option value="interface">interface</option>
          <option value="vhost">vhost</option>
        </select>
      </div>
      <div>
        <label for="net-scope-name" class="block text-xs text-gray-500 dark:text-gray-400 mb-1">Interface / Vhost</label>
        <input
          id="net-scope-name"
          type="text"
          required
          aria-label="Traffic Scope Name"
          bind:value={netScopeName}
          placeholder="eth0 or app.example.com"
          class="w-full px-2 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
      </div>
      <div>
        <label for="net-rx-kbps" class="block text-xs text-gray-500 dark:text-gray-400 mb-1">RX kbps</label>
        <input
          id="net-rx-kbps"
          type="number"
          step="0.1"
          bind:value={netRxKbps}
          class="w-full px-2 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
      </div>
      <div>
        <label for="net-tx-kbps" class="block text-xs text-gray-500 dark:text-gray-400 mb-1">TX kbps</label>
        <input
          id="net-tx-kbps"
          type="number"
          step="0.1"
          bind:value={netTxKbps}
          class="w-full px-2 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
      </div>
      <div>
        <label for="net-conns" class="block text-xs text-gray-500 dark:text-gray-400 mb-1">Active Conns</label>
        <input
          id="net-conns"
          type="number"
          bind:value={netConns}
          class="w-full px-2 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
      </div>
      <button
        type="submit"
        class="px-3 py-1.5 text-sm font-medium rounded brand-button text-white"
      >
        Ingest Sample
      </button>
    </form>

    {#if latestScopes.length > 0}
      <div class="overflow-x-auto">
        <table class="min-w-full text-xs text-left">
          <thead class="text-gray-500 dark:text-gray-400 border-b border-gray-200 dark:border-gray-700">
            <tr>
              <th class="py-1.5 pr-3">Kind</th>
              <th class="py-1.5 pr-3">Target</th>
              <th class="py-1.5 pr-3">RX kbps</th>
              <th class="py-1.5 pr-3">TX kbps</th>
              <th class="py-1.5 pr-3">Active Conns</th>
            </tr>
          </thead>
          <tbody class="divide-y divide-gray-100 dark:divide-gray-700">
            {#each latestScopes as s (`${s.scope_kind}:${s.scope_name}`)}
              <tr>
                <td class="py-1.5 pr-3 font-medium">{s.scope_kind}</td>
                <td class="py-1.5 pr-3 font-mono">{s.scope_name}</td>
                <td class="py-1.5 pr-3">{s.rx_kbps.toFixed(1)}</td>
                <td class="py-1.5 pr-3">{s.tx_kbps.toFixed(1)}</td>
                <td class="py-1.5 pr-3">{s.active_conns}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/if}
  </section>

  <!-- OBS-08: Prometheus Federation & Scrape Token -->
  <section class="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-4">
    <div class="flex items-center justify-between">
      <div>
        <h2 class="text-lg font-semibold text-gray-900 dark:text-white">
          Prometheus /metrics Scrape &amp; Federation
        </h2>
        <p class="text-xs text-gray-500 dark:text-gray-400">
          Bearer Token:
          {promConfig?.scrape_token_configured
            ? `Configured (${promConfig.scrape_token_redacted ?? '***redacted***'})`
            : 'Not configured'}
        </p>
      </div>
    </div>

    <form onsubmit={handleSavePrometheus} class="grid grid-cols-1 sm:grid-cols-6 gap-3 items-end">
      <div>
        <label for="prom-cluster" class="block text-xs text-gray-500 dark:text-gray-400 mb-1">Cluster</label>
        <input
          id="prom-cluster"
          type="text"
          required
          aria-label="Prometheus Cluster"
          bind:value={promCluster}
          class="w-full px-2 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
      </div>
      <div>
        <label for="prom-region" class="block text-xs text-gray-500 dark:text-gray-400 mb-1">Region</label>
        <input
          id="prom-region"
          type="text"
          required
          aria-label="Prometheus Region"
          bind:value={promRegion}
          class="w-full px-2 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
      </div>
      <div>
        <label for="prom-env" class="block text-xs text-gray-500 dark:text-gray-400 mb-1">Env</label>
        <input
          id="prom-env"
          type="text"
          required
          aria-label="Prometheus Env"
          bind:value={promEnv}
          class="w-full px-2 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
      </div>
      <div>
        <label for="prom-token" class="block text-xs text-gray-500 dark:text-gray-400 mb-1">
          Scrape Bearer Token
        </label>
        <input
          id="prom-token"
          type="password"
          aria-label="Prometheus Scrape Token"
          bind:value={promToken}
          placeholder={promConfig?.scrape_token_configured ? '***redacted***' : 'Enter token'}
          class="w-full px-2 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
      </div>
      <label class="inline-flex items-center gap-2 text-sm text-gray-700 dark:text-gray-300 py-1.5">
        <input
          type="checkbox"
          bind:checked={promEnabled}
        />
        Scrape Enabled
      </label>
      <button
        type="submit"
        class="px-3 py-1.5 text-sm font-medium rounded brand-button text-white"
      >
        Save Federation Config
      </button>
    </form>
  </section>

  <!-- OpenTelemetry OTLP & W3C traceparent Propagation -->
  <section class="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-4">
    <div>
      <h2 class="text-lg font-semibold text-gray-900 dark:text-white">
        OpenTelemetry OTLP Export &amp; Trace Context Propagation
      </h2>
      <p class="text-xs text-gray-500 dark:text-gray-400">
        Redacted Headers: {otelConfig?.header_count ?? 0} · W3C traceparent propagation active
      </p>
    </div>

    <form onsubmit={handleSaveOtel} class="grid grid-cols-1 sm:grid-cols-6 gap-3 items-end">
      <div class="sm:col-span-2">
        <label for="otel-endpoint" class="block text-xs text-gray-500 dark:text-gray-400 mb-1">OTLP Endpoint URL</label>
        <input
          id="otel-endpoint"
          type="url"
          aria-label="OTLP Endpoint URL"
          bind:value={otelEndpoint}
          class="w-full px-2 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
      </div>
      <div>
        <label for="otel-protocol" class="block text-xs text-gray-500 dark:text-gray-400 mb-1">Protocol</label>
        <select
          id="otel-protocol"
          aria-label="OTLP Protocol"
          bind:value={otelProtocol}
          class="w-full px-2 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        >
          <option value="http/protobuf">http/protobuf</option>
          <option value="grpc">grpc</option>
          <option value="http/json">http/json</option>
        </select>
      </div>
      <div>
        <label for="otel-sample-rate" class="block text-xs text-gray-500 dark:text-gray-400 mb-1">Sample Rate</label>
        <input
          id="otel-sample-rate"
          type="number"
          step="0.1"
          min="0"
          max="1"
          bind:value={otelSampleRate}
          class="w-full px-2 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
      </div>
      <div>
        <label for="otel-auth-header" class="block text-xs text-gray-500 dark:text-gray-400 mb-1">Auth Header</label>
        <input
          id="otel-auth-header"
          type="password"
          bind:value={otelAuthHeader}
          placeholder="Bearer ..."
          class="w-full px-2 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
      </div>
      <div class="flex items-center gap-2">
        <label class="inline-flex items-center gap-1 text-xs text-gray-700 dark:text-gray-300">
          <input
            type="checkbox"
            bind:checked={otelEnabled}
          />
          {t('Enabled', $locale)}
        </label>
        <button
          type="submit"
          class="px-3 py-1.5 text-sm font-medium rounded brand-button text-white"
        >
          Save OTLP Config
        </button>
      </div>
    </form>

    <form onsubmit={handlePropagateJob} class="grid grid-cols-1 sm:grid-cols-4 gap-3 items-end">
      <div class="sm:col-span-2">
        <label for="otel-traceparent" class="block text-xs text-gray-500 dark:text-gray-400 mb-1">
          Incoming W3C traceparent
        </label>
        <input
          id="otel-traceparent"
          type="text"
          aria-label="Incoming traceparent"
          bind:value={testTraceparent}
          class="w-full px-2 py-1.5 text-xs font-mono rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
      </div>
      <div>
        <label for="otel-job-kind" class="block text-xs text-gray-500 dark:text-gray-400 mb-1">Agent Job Kind</label>
        <input
          id="otel-job-kind"
          type="text"
          bind:value={testJobKind}
          class="w-full px-2 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
      </div>
      <button
        type="submit"
        class="px-3 py-1.5 text-sm font-medium rounded bg-emerald-600 text-white hover:bg-emerald-700"
      >
        Propagate Trace to Job
      </button>
    </form>

    {#if spans.length > 0}
      <div class="overflow-x-auto">
        <table class="min-w-full text-xs text-left">
          <thead class="text-gray-500 dark:text-gray-400 border-b border-gray-200 dark:border-gray-700">
            <tr>
              <th class="py-1.5 pr-3">Operation</th>
              <th class="py-1.5 pr-3">Service</th>
              <th class="py-1.5 pr-3">Trace ID</th>
              <th class="py-1.5 pr-3">Span / Parent</th>
              <th class="py-1.5 pr-3">Duration</th>
            </tr>
          </thead>
          <tbody class="divide-y divide-gray-100 dark:divide-gray-700">
            {#each spans as sp (sp.id)}
              <tr>
                <td class="py-1.5 pr-3 font-medium">{sp.operation_name}</td>
                <td class="py-1.5 pr-3">{sp.service_name}</td>
                <td class="py-1.5 pr-3 font-mono">{sp.trace_id.slice(0, 12)}...</td>
                <td class="py-1.5 pr-3 font-mono">
                  {sp.span_id} ← {sp.parent_span_id ?? 'root'}
                </td>
                <td class="py-1.5 pr-3">{sp.duration_ms} ms</td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/if}
  </section>
</div>

import React, { FormEvent, useCallback, useEffect, useState } from 'react';
import { api } from '../api';
import {
  NetworkTrafficSample,
  NetworkTrafficScopeKind,
  OtelExportConfig,
  OtelProtocol,
  OtelSpanRecord,
  PrometheusFederationConfig,
} from '../types/otel_ext';

const errMsg = (err: unknown, fallback: string): string => {
  const val = err as { response?: { data?: { error?: { message?: string } } }; message?: string };
  return val.response?.data?.error?.message || val.message || fallback;
};

export const Sprint38ObservabilityPanels: React.FC = () => {
  const [notice, setNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  // OBS-03: Live Network Traffic
  const [nextSeq, setNextSeq] = useState<number>(0);
  const [latestScopes, setLatestScopes] = useState<NetworkTrafficSample[]>([]);
  const [totalRxKbps, setTotalRxKbps] = useState<number>(0);
  const [totalTxKbps, setTotalTxKbps] = useState<number>(0);
  const [totalActiveConns, setTotalActiveConns] = useState<number>(0);
  const [netScopeKind, setNetScopeKind] = useState<NetworkTrafficScopeKind>('interface');
  const [netScopeName, setNetScopeName] = useState('eth0');
  const [netRxKbps, setNetRxKbps] = useState('125.5');
  const [netTxKbps, setNetTxKbps] = useState('64.2');
  const [netConns, setNetConns] = useState('14');

  // OBS-08: Prometheus Federation
  const [promConfig, setPromConfig] = useState<PrometheusFederationConfig | null>(null);
  const [promEnabled, setPromEnabled] = useState(true);
  const [promToken, setPromToken] = useState('');
  const [promCluster, setPromCluster] = useState('default');
  const [promRegion, setPromRegion] = useState('local');
  const [promEnv, setPromEnv] = useState('production');

  // OTel OTLP & traceparent
  const [otelConfig, setOtelConfig] = useState<OtelExportConfig | null>(null);
  const [otelEndpoint, setOtelEndpoint] = useState('https://otel-collector.example.test:4318');
  const [otelProtocol, setOtelProtocol] = useState<OtelProtocol>('http/protobuf');
  const [otelSampleRate, setOtelSampleRate] = useState('1.0');
  const [otelServiceName, setOtelServiceName] = useState('fusionpanel-control-plane');
  const [otelEnabled, setOtelEnabled] = useState(false);
  const [otelAuthHeader, setOtelAuthHeader] = useState('');
  const [spans, setSpans] = useState<OtelSpanRecord[]>([]);
  const [testTraceparent, setTestTraceparent] = useState(
    '00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01',
  );
  const [testJobKind, setTestJobKind] = useState('nginx.reload');

  const loadAll = useCallback(async () => {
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

      setNextSeq(netRes.next_seq);
      setLatestScopes(netRes.latest_by_scope);
      setTotalRxKbps(netRes.total_rx_kbps);
      setTotalTxKbps(netRes.total_tx_kbps);
      setTotalActiveConns(netRes.total_active_conns);

      setPromConfig(promRes);
      setPromEnabled(promRes.enabled);
      setPromCluster(promRes.cluster);
      setPromRegion(promRes.region);
      setPromEnv(promRes.env);

      setOtelConfig(otelRes);
      if (otelRes.endpoint_url) setOtelEndpoint(otelRes.endpoint_url);
      setOtelProtocol(otelRes.protocol);
      setOtelSampleRate(String(otelRes.sample_rate));
      setOtelServiceName(otelRes.service_name);
      setOtelEnabled(otelRes.enabled);

      setSpans(spanList);
    } catch (err) {
      setError(errMsg(err, 'Failed to load Sprint 38 telemetry panels.'));
    }
  }, []);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  const handlePollStream = async () => {
    setError(null);
    try {
      const res = await api.streamNetworkTraffic({ since_seq: nextSeq, limit: 100 });
      setNextSeq(res.next_seq);
      setLatestScopes(res.latest_by_scope);
      setTotalRxKbps(res.total_rx_kbps);
      setTotalTxKbps(res.total_tx_kbps);
      setTotalActiveConns(res.total_active_conns);
      setNotice(`Delta stream synced (${res.samples.length} new samples, seq=${res.next_seq}).`);
    } catch (err) {
      setError(errMsg(err, 'Failed to poll network traffic stream.'));
    }
  };

  const handleIngestTraffic = async (e: FormEvent) => {
    e.preventDefault();
    setError(null);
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
      setNotice(`Ingested ${netScopeKind} traffic sample for ${netScopeName}.`);
    } catch (err) {
      setError(errMsg(err, 'Failed to ingest network traffic sample.'));
    }
  };

  const handleSavePrometheus = async (e: FormEvent) => {
    e.preventDefault();
    setError(null);
    try {
      const updated = await api.updatePrometheusFederationConfig({
        enabled: promEnabled,
        scrape_token: promToken.trim() || undefined,
        cluster: promCluster.trim(),
        region: promRegion.trim(),
        env: promEnv.trim(),
      });
      setPromConfig(updated);
      setPromToken('');
      setNotice('Prometheus federation & scrape token configuration saved.');
    } catch (err) {
      setError(errMsg(err, 'Failed to save Prometheus federation config.'));
    }
  };

  const handleSaveOtel = async (e: FormEvent) => {
    e.preventDefault();
    setError(null);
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
      setOtelConfig(updated);
      setOtelAuthHeader('');
      setNotice('OpenTelemetry OTLP export configuration saved.');
    } catch (err) {
      setError(errMsg(err, 'Failed to save OTLP configuration.'));
    }
  };

  const handlePropagateJob = async (e: FormEvent) => {
    e.preventDefault();
    setError(null);
    try {
      const res = await api.propagateOtelJob({
        job_kind: testJobKind.trim(),
        traceparent: testTraceparent.trim() || undefined,
      });
      const updatedSpans = await api.listOtelSpans({ limit: 25 });
      setSpans(updatedSpans);
      setNotice(`Propagated traceparent ${res.propagated_traceparent} to job ${res.job_id}.`);
    } catch (err) {
      setError(errMsg(err, 'Failed to propagate traceparent to agent job.'));
    }
  };

  return (
    <div className="space-y-6">
      {error && (
        <div className="p-3 rounded bg-red-50 dark:bg-red-900/30 text-red-700 dark:text-red-300 text-sm">
          {error}
        </div>
      )}
      {notice && (
        <div className="p-3 rounded bg-blue-50 dark:bg-blue-900/30 text-blue-700 dark:text-blue-300 text-sm">
          {notice}
        </div>
      )}

      {/* OBS-03: Live Network Traffic Streaming */}
      <section className="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h2 className="text-lg font-semibold text-gray-900 dark:text-white">
              Live Per-Interface &amp; Per-Vhost Network Traffic
            </h2>
            <p className="text-xs text-gray-500 dark:text-gray-400">
              Total RX {totalRxKbps.toFixed(1)} kbps · TX {totalTxKbps.toFixed(1)} kbps · Active Conns{' '}
              {totalActiveConns} · Stream seq {nextSeq}
            </p>
          </div>
          <button
            type="button"
            onClick={handlePollStream}
            className="px-3 py-1.5 text-sm font-medium rounded bg-indigo-600 text-white hover:bg-indigo-700"
          >
            Poll Delta Stream
          </button>
        </div>

        <form onSubmit={handleIngestTraffic} className="grid grid-cols-1 sm:grid-cols-6 gap-2 items-end">
          <div>
            <label className="block text-xs text-gray-500 dark:text-gray-400 mb-1">Scope</label>
            <select
              aria-label="Traffic Scope Kind"
              value={netScopeKind}
              onChange={(e) => setNetScopeKind(e.target.value as NetworkTrafficScopeKind)}
              className="w-full px-2 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            >
              <option value="interface">interface</option>
              <option value="vhost">vhost</option>
            </select>
          </div>
          <div>
            <label className="block text-xs text-gray-500 dark:text-gray-400 mb-1">Interface / Vhost</label>
            <input
              type="text"
              required
              aria-label="Traffic Scope Name"
              value={netScopeName}
              onChange={(e) => setNetScopeName(e.target.value)}
              placeholder="eth0 or app.example.com"
              className="w-full px-2 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            />
          </div>
          <div>
            <label className="block text-xs text-gray-500 dark:text-gray-400 mb-1">RX kbps</label>
            <input
              type="number"
              step="0.1"
              value={netRxKbps}
              onChange={(e) => setNetRxKbps(e.target.value)}
              className="w-full px-2 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            />
          </div>
          <div>
            <label className="block text-xs text-gray-500 dark:text-gray-400 mb-1">TX kbps</label>
            <input
              type="number"
              step="0.1"
              value={netTxKbps}
              onChange={(e) => setNetTxKbps(e.target.value)}
              className="w-full px-2 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            />
          </div>
          <div>
            <label className="block text-xs text-gray-500 dark:text-gray-400 mb-1">Active Conns</label>
            <input
              type="number"
              value={netConns}
              onChange={(e) => setNetConns(e.target.value)}
              className="w-full px-2 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            />
          </div>
          <button
            type="submit"
            className="px-3 py-1.5 text-sm font-medium rounded bg-blue-600 text-white hover:bg-blue-700"
          >
            Ingest Sample
          </button>
        </form>

        {latestScopes.length > 0 && (
          <div className="overflow-x-auto">
            <table className="min-w-full text-xs text-left">
              <thead className="text-gray-500 dark:text-gray-400 border-b border-gray-200 dark:border-gray-700">
                <tr>
                  <th className="py-1.5 pr-3">Kind</th>
                  <th className="py-1.5 pr-3">Target</th>
                  <th className="py-1.5 pr-3">RX kbps</th>
                  <th className="py-1.5 pr-3">TX kbps</th>
                  <th className="py-1.5 pr-3">Active Conns</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-gray-100 dark:divide-gray-700">
                {latestScopes.map((s) => (
                  <tr key={`${s.scope_kind}:${s.scope_name}`}>
                    <td className="py-1.5 pr-3 font-medium">{s.scope_kind}</td>
                    <td className="py-1.5 pr-3 font-mono">{s.scope_name}</td>
                    <td className="py-1.5 pr-3">{s.rx_kbps.toFixed(1)}</td>
                    <td className="py-1.5 pr-3">{s.tx_kbps.toFixed(1)}</td>
                    <td className="py-1.5 pr-3">{s.active_conns}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </section>

      {/* OBS-08: Prometheus Federation & Scrape Token */}
      <section className="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-4">
        <div className="flex items-center justify-between">
          <div>
            <h2 className="text-lg font-semibold text-gray-900 dark:text-white">
              Prometheus /metrics Scrape &amp; Federation
            </h2>
            <p className="text-xs text-gray-500 dark:text-gray-400">
              Bearer Token:{' '}
              {promConfig?.scrape_token_configured
                ? `Configured (${promConfig.scrape_token_redacted ?? '***redacted***'})`
                : 'Not configured'}
            </p>
          </div>
        </div>

        <form onSubmit={handleSavePrometheus} className="grid grid-cols-1 sm:grid-cols-6 gap-3 items-end">
          <div>
            <label className="block text-xs text-gray-500 dark:text-gray-400 mb-1">Cluster</label>
            <input
              type="text"
              required
              aria-label="Prometheus Cluster"
              value={promCluster}
              onChange={(e) => setPromCluster(e.target.value)}
              className="w-full px-2 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            />
          </div>
          <div>
            <label className="block text-xs text-gray-500 dark:text-gray-400 mb-1">Region</label>
            <input
              type="text"
              required
              aria-label="Prometheus Region"
              value={promRegion}
              onChange={(e) => setPromRegion(e.target.value)}
              className="w-full px-2 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            />
          </div>
          <div>
            <label className="block text-xs text-gray-500 dark:text-gray-400 mb-1">Env</label>
            <input
              type="text"
              required
              aria-label="Prometheus Env"
              value={promEnv}
              onChange={(e) => setPromEnv(e.target.value)}
              className="w-full px-2 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            />
          </div>
          <div>
            <label className="block text-xs text-gray-500 dark:text-gray-400 mb-1">
              Scrape Bearer Token
            </label>
            <input
              type="password"
              aria-label="Prometheus Scrape Token"
              value={promToken}
              onChange={(e) => setPromToken(e.target.value)}
              placeholder={promConfig?.scrape_token_configured ? '***redacted***' : 'Enter token'}
              className="w-full px-2 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            />
          </div>
          <label className="inline-flex items-center gap-2 text-sm text-gray-700 dark:text-gray-300 py-1.5">
            <input
              type="checkbox"
              checked={promEnabled}
              onChange={(e) => setPromEnabled(e.target.checked)}
            />
            Scrape Enabled
          </label>
          <button
            type="submit"
            className="px-3 py-1.5 text-sm font-medium rounded bg-blue-600 text-white hover:bg-blue-700"
          >
            Save Federation Config
          </button>
        </form>
      </section>

      {/* OpenTelemetry OTLP & W3C traceparent Propagation */}
      <section className="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-4">
        <div>
          <h2 className="text-lg font-semibold text-gray-900 dark:text-white">
            OpenTelemetry OTLP Export &amp; Trace Context Propagation
          </h2>
          <p className="text-xs text-gray-500 dark:text-gray-400">
            Redacted Headers: {otelConfig?.header_count ?? 0} · W3C traceparent propagation active
          </p>
        </div>

        <form onSubmit={handleSaveOtel} className="grid grid-cols-1 sm:grid-cols-6 gap-3 items-end">
          <div className="sm:col-span-2">
            <label className="block text-xs text-gray-500 dark:text-gray-400 mb-1">OTLP Endpoint URL</label>
            <input
              type="url"
              aria-label="OTLP Endpoint URL"
              value={otelEndpoint}
              onChange={(e) => setOtelEndpoint(e.target.value)}
              className="w-full px-2 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            />
          </div>
          <div>
            <label className="block text-xs text-gray-500 dark:text-gray-400 mb-1">Protocol</label>
            <select
              aria-label="OTLP Protocol"
              value={otelProtocol}
              onChange={(e) => setOtelProtocol(e.target.value as OtelProtocol)}
              className="w-full px-2 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            >
              <option value="http/protobuf">http/protobuf</option>
              <option value="grpc">grpc</option>
              <option value="http/json">http/json</option>
            </select>
          </div>
          <div>
            <label className="block text-xs text-gray-500 dark:text-gray-400 mb-1">Sample Rate</label>
            <input
              type="number"
              step="0.1"
              min="0"
              max="1"
              value={otelSampleRate}
              onChange={(e) => setOtelSampleRate(e.target.value)}
              className="w-full px-2 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            />
          </div>
          <div>
            <label className="block text-xs text-gray-500 dark:text-gray-400 mb-1">Auth Header</label>
            <input
              type="password"
              value={otelAuthHeader}
              onChange={(e) => setOtelAuthHeader(e.target.value)}
              placeholder="Bearer ..."
              className="w-full px-2 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            />
          </div>
          <div className="flex items-center gap-2">
            <label className="inline-flex items-center gap-1 text-xs text-gray-700 dark:text-gray-300">
              <input
                type="checkbox"
                checked={otelEnabled}
                onChange={(e) => setOtelEnabled(e.target.checked)}
              />
              Enabled
            </label>
            <button
              type="submit"
              className="px-3 py-1.5 text-sm font-medium rounded bg-blue-600 text-white hover:bg-blue-700"
            >
              Save OTLP Config
            </button>
          </div>
        </form>

        <form onSubmit={handlePropagateJob} className="grid grid-cols-1 sm:grid-cols-4 gap-3 items-end">
          <div className="sm:col-span-2">
            <label className="block text-xs text-gray-500 dark:text-gray-400 mb-1">
              Incoming W3C traceparent
            </label>
            <input
              type="text"
              aria-label="Incoming traceparent"
              value={testTraceparent}
              onChange={(e) => setTestTraceparent(e.target.value)}
              className="w-full px-2 py-1.5 text-xs font-mono rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            />
          </div>
          <div>
            <label className="block text-xs text-gray-500 dark:text-gray-400 mb-1">Agent Job Kind</label>
            <input
              type="text"
              value={testJobKind}
              onChange={(e) => setTestJobKind(e.target.value)}
              className="w-full px-2 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            />
          </div>
          <button
            type="submit"
            className="px-3 py-1.5 text-sm font-medium rounded bg-emerald-600 text-white hover:bg-emerald-700"
          >
            Propagate Trace to Job
          </button>
        </form>

        {spans.length > 0 && (
          <div className="overflow-x-auto">
            <table className="min-w-full text-xs text-left">
              <thead className="text-gray-500 dark:text-gray-400 border-b border-gray-200 dark:border-gray-700">
                <tr>
                  <th className="py-1.5 pr-3">Operation</th>
                  <th className="py-1.5 pr-3">Service</th>
                  <th className="py-1.5 pr-3">Trace ID</th>
                  <th className="py-1.5 pr-3">Span / Parent</th>
                  <th className="py-1.5 pr-3">Duration</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-gray-100 dark:divide-gray-700">
                {spans.map((sp) => (
                  <tr key={sp.id}>
                    <td className="py-1.5 pr-3 font-medium">{sp.operation_name}</td>
                    <td className="py-1.5 pr-3">{sp.service_name}</td>
                    <td className="py-1.5 pr-3 font-mono">{sp.trace_id.slice(0, 12)}...</td>
                    <td className="py-1.5 pr-3 font-mono">
                      {sp.span_id} ← {sp.parent_span_id ?? 'root'}
                    </td>
                    <td className="py-1.5 pr-3">{sp.duration_ms} ms</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </section>
    </div>
  );
};

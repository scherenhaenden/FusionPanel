import { t } from '../../localization';
import React, { FormEvent, useCallback, useEffect, useState } from 'react';
import { Link } from 'react-router-dom';
import { api, ContainerRecord } from '../../api';
import { Sprint38ObservabilityPanels } from '../../components/Sprint38Panels';
import { NodeRecord } from '../../types';
import {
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
} from '../../types/telemetry';

const errorMessage = (err: unknown, fallback: string): string => {
  const value = err as { response?: { data?: { error?: { message?: string } } }; message?: string };
  return value.response?.data?.error?.message || value.message || fallback;
};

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

export const ObservabilityView: React.FC = () => {
  const [nodes, setNodes] = useState<NodeRecord[]>([]);
  const [containers, setContainers] = useState<ContainerRecord[]>([]);
  const [selectedNodeId, setSelectedNodeId] = useState('');
  const [liveTraffic, setLiveTraffic] = useState<{ rx: number; tx: number } | null>(null);
  const [trafficStatus, setTrafficStatus] = useState('Connecting');
  const [historyMinutes, setHistoryMinutes] = useState(60);
  const [historyBucket, setHistoryBucket] = useState(60);
  const [metricHistory, setMetricHistory] = useState<MetricHistoryPoint[]>([]);

  const [resourceKind, setResourceKind] = useState<ResourceScopeKind>('container');
  const [resources, setResources] = useState<ResourceSampleRecord[]>([]);
  const [selectedResourceId, setSelectedResourceId] = useState<string | null>(null);
  const [resourceHistory, setResourceHistory] = useState<ResourceSampleRecord[]>([]);

  const [checks, setChecks] = useState<NetworkCheckRecord[]>([]);
  const [incidents, setIncidents] = useState<TelemetryIncidentRecord[]>([]);
  const [connectors, setConnectors] = useState<NotificationConnectorRecord[]>([]);
  const [deliveries, setDeliveries] = useState<ConnectorDeliveryRecord[]>([]);
  const [diagnostics, setDiagnostics] = useState<DiagnosticsBundleResponse | null>(null);
  const [statusPage, setStatusPage] = useState<StatusPageConfigRecord | null>(null);

  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  // Check form
  const [checkName, setCheckName] = useState('');
  const [checkKind, setCheckKind] = useState<NetworkCheckKind>('tcp');
  const [checkHost, setCheckHost] = useState('127.0.0.1');
  const [checkPort, setCheckPort] = useState('80');
  const [checkRecoveryContainer, setCheckRecoveryContainer] = useState('');
  const [checkShowOnStatus, setCheckShowOnStatus] = useState(true);

  // Connector form
  const [connKind, setConnKind] = useState<ConnectorKind>('slack');
  const [connName, setConnName] = useState('');
  const [connUrl, setConnUrl] = useState('');
  const [connSecret, setConnSecret] = useState('');

  // Status page form
  const [slug, setSlug] = useState('default');
  const [pageTitle, setPageTitle] = useState('Service Status');
  const [pageEnabled, setPageEnabled] = useState(true);

  const loadAll = useCallback(async () => {
    setLoading(true);
    setError(null);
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

      setNodes(nodeList);
      setContainers(containerList);
      setChecks(checkList);
      setIncidents(incidentList);
      setConnectors(connectorList);
      setDeliveries(deliveryList);
      setDiagnostics(diagData);
      setStatusPage(statusConfig);

      if (statusConfig) {
        setSlug(statusConfig.slug);
        setPageTitle(statusConfig.title);
        setPageEnabled(statusConfig.enabled);
      }

      if (!selectedNodeId && nodeList.length > 0) {
        setSelectedNodeId(nodeList[0].node_id);
      }
    } catch (err) {
      setError(errorMessage(err, 'Failed to load observability data.'));
    } finally {
      setLoading(false);
    }
  }, [selectedNodeId]);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  useEffect(() => {
    setLiveTraffic(null);
    if (!selectedNodeId || typeof EventSource === 'undefined') return;
    setTrafficStatus('Connecting');
    const stream = new EventSource(`/v1/realtime/network/${encodeURIComponent(selectedNodeId)}`);
    const scopes = new Map<string, { rx_kbps: number; tx_kbps: number }>();
    stream.onopen = () => setTrafficStatus('Connected');
    stream.onerror = () => setTrafficStatus('Disconnected');
    stream.addEventListener('network', (event) => {
      try {
        const data = JSON.parse((event as MessageEvent).data) as {
          samples: { scope_kind: string; scope_name: string; rx_kbps: number; tx_kbps: number }[];
        };
        for (const sample of data.samples) {
          scopes.set(`${sample.scope_kind}/${sample.scope_name}`, sample);
        }
        const totals = [...scopes.values()].reduce((sum, item) => ({
          rx: sum.rx + item.rx_kbps, tx: sum.tx + item.tx_kbps,
        }), { rx: 0, tx: 0 });
        setLiveTraffic(totals);
      } catch { setTrafficStatus('Invalid stream data'); }
    });
    return () => stream.close();
  }, [selectedNodeId]);

  useEffect(() => {
    if (!selectedNodeId) {
      setMetricHistory([]);
      return;
    }
    api
      .getTelemetryHistory(selectedNodeId, historyMinutes, historyBucket)
      .then(setMetricHistory)
      .catch(() => setMetricHistory([]));
  }, [selectedNodeId, historyMinutes, historyBucket]);

  useEffect(() => {
    api
      .getResourceBreakdown(resourceKind)
      .then(setResources)
      .catch(() => setResources([]));
  }, [resourceKind]);

  const handleSelectResource = async (scopeId: string) => {
    setSelectedResourceId(scopeId);
    try {
      const samples = await api.getResourceHistory(resourceKind, scopeId, 2880);
      setResourceHistory(samples);
    } catch (err) {
      setError(errorMessage(err, 'Failed to load resource history.'));
    }
  };

  const handleCreateCheck = async (e: FormEvent) => {
    e.preventDefault();
    setError(null);
    setNotice(null);
    try {
      await api.createNetworkCheck({
        name: checkName.trim(),
        kind: checkKind,
        host: checkHost.trim(),
        port: checkKind === 'tcp' ? Number(checkPort) : undefined,
        recovery_container_id: checkRecoveryContainer || undefined,
        show_on_status_page: checkShowOnStatus,
      });
      setCheckName('');
      setNotice('Network check created.');
      await loadAll();
    } catch (err) {
      setError(errorMessage(err, 'Failed to create network check.'));
    }
  };

  const handleRunCheck = async (id: string) => {
    setError(null);
    setNotice(null);
    try {
      const res = await api.runNetworkCheck(id);
      setNotice(
        `Check probed: ${res.success ? 'UP' : 'DOWN'}${res.latency_ms !== null ? ` (${res.latency_ms} ms)` : ''}${
          res.recovery_triggered ? ' — auto-recovery triggered' : ''
        }`,
      );
      await loadAll();
    } catch (err) {
      setError(errorMessage(err, 'Failed to run network check.'));
    }
  };

  const handleDeleteCheck = async (id: string) => {
    setError(null);
    try {
      await api.deleteNetworkCheck(id);
      setNotice('Network check deleted.');
      await loadAll();
    } catch (err) {
      setError(errorMessage(err, 'Failed to delete network check.'));
    }
  };

  const handleCreateConnector = async (e: FormEvent) => {
    e.preventDefault();
    setError(null);
    setNotice(null);
    try {
      await api.createConnector({
        kind: connKind,
        name: connName.trim(),
        url: connUrl.trim(),
        secret: connSecret.trim() || undefined,
      });
      setConnName('');
      setConnUrl('');
      setConnSecret('');
      setNotice('Notification connector created.');
      await loadAll();
    } catch (err) {
      setError(errorMessage(err, 'Failed to create connector.'));
    }
  };

  const handleDeleteConnector = async (id: string) => {
    setError(null);
    try {
      await api.deleteConnector(id);
      setNotice('Connector deleted.');
      await loadAll();
    } catch (err) {
      setError(errorMessage(err, 'Failed to delete connector.'));
    }
  };

  const handleSaveStatusPage = async (e: FormEvent) => {
    e.preventDefault();
    setError(null);
    setNotice(null);
    try {
      const updated = await api.updateStatusPageConfig({
        slug: slug.trim().toLowerCase(),
        title: pageTitle.trim(),
        enabled: pageEnabled,
      });
      setStatusPage(updated);
      setNotice('Status page configuration saved.');
    } catch (err) {
      setError(errorMessage(err, 'Failed to save status page configuration.'));
    }
  };

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold text-gray-900 dark:text-white">Observability & Status</h1>
          <p className="text-sm text-gray-500 dark:text-gray-400">
            7-day metric history, 48-hour resource breakdown, TCP/ping checks, incidents, connectors, and public status page.
          </p>
        </div>
        <button
          type="button"
          onClick={() => void loadAll()}
          disabled={loading}
          className="px-3 py-2 text-sm font-medium rounded-lg bg-blue-600 text-white hover:bg-blue-700 disabled:opacity-50"
        >
          {loading ? 'Refreshing...' : 'Refresh'}
        </button>
      </div>

      {error && (
        <div className="p-3 rounded-lg bg-red-50 text-red-700 dark:bg-red-900/30 dark:text-red-300 text-sm">
          {error}
        </div>
      )}
      {notice && (
        <div className="p-3 rounded-lg bg-green-50 text-green-700 dark:bg-green-900/30 dark:text-green-300 text-sm">
          {notice}
        </div>
      )}

      {/* Diagnostics Summary */}
      {diagnostics && (
        <section className="grid grid-cols-2 md:grid-cols-4 gap-4">
          <div className="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700">
            <div className="text-xs uppercase text-gray-500 dark:text-gray-400">{t("Websites")}</div>
            <div className="text-2xl font-semibold text-gray-900 dark:text-white">
              {diagnostics.summary.websites_count}
            </div>
          </div>
          <div className="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700">
            <div className="text-xs uppercase text-gray-500 dark:text-gray-400">{t("Containers")}</div>
            <div className="text-2xl font-semibold text-gray-900 dark:text-white">
              {diagnostics.summary.containers_count}
            </div>
          </div>
          <div className="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700">
            <div className="text-xs uppercase text-gray-500 dark:text-gray-400">{t("Network Checks")}</div>
            <div className="text-2xl font-semibold text-gray-900 dark:text-white">
              {diagnostics.summary.checks_count}
            </div>
          </div>
          <div className="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700">
            <div className="text-xs uppercase text-gray-500 dark:text-gray-400">Open Incidents</div>
            <div className="text-2xl font-semibold text-gray-900 dark:text-white">
              {diagnostics.summary.open_incidents}
            </div>
          </div>
        </section>
      )}

      {/* Network Checks & Auto-Recovery */}
      <section className="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-4">
        <h2 className="text-lg font-semibold text-gray-900 dark:text-white">{t("Network Checks")}</h2>

        <form onSubmit={handleCreateCheck} className="grid grid-cols-1 md:grid-cols-6 gap-3 items-end">
          <div>
            <label className="block text-xs text-gray-500 dark:text-gray-400 mb-1">{t("Name")}</label>
            <input
              type="text"
              required
              value={checkName}
              onChange={(e) => setCheckName(e.target.value)}
              placeholder="API TCP"
              className="w-full px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            />
          </div>
          <div>
            <label className="block text-xs text-gray-500 dark:text-gray-400 mb-1">Kind</label>
            <select
              value={checkKind}
              onChange={(e) => setCheckKind(e.target.value as NetworkCheckKind)}
              className="w-full px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            >
              <option value="tcp">TCP</option>
              <option value="ping">Ping</option>
            </select>
          </div>
          <div>
            <label className="block text-xs text-gray-500 dark:text-gray-400 mb-1">Host</label>
            <input
              type="text"
              required
              value={checkHost}
              onChange={(e) => setCheckHost(e.target.value)}
              className="w-full px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            />
          </div>
          <div>
            <label className="block text-xs text-gray-500 dark:text-gray-400 mb-1">{t("Port")}</label>
            <input
              type="number"
              disabled={checkKind !== 'tcp'}
              value={checkPort}
              onChange={(e) => setCheckPort(e.target.value)}
              className="w-full px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white disabled:opacity-50"
            />
          </div>
          <div>
            <label className="block text-xs text-gray-500 dark:text-gray-400 mb-1">Auto-Recovery Container</label>
            <select
              value={checkRecoveryContainer}
              onChange={(e) => setCheckRecoveryContainer(e.target.value)}
              className="w-full px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            >
              <option value="">{t("None")}</option>
              {containers.map((c) => (
                <option key={c.id} value={c.id}>
                  {c.name}
                </option>
              ))}
            </select>
          </div>
          <div className="flex items-center gap-3">
            <label className="inline-flex items-center gap-1.5 text-xs text-gray-600 dark:text-gray-300">
              <input
                type="checkbox"
                checked={checkShowOnStatus}
                onChange={(e) => setCheckShowOnStatus(e.target.checked)}
              />
              Status page
            </label>
            <button
              type="submit"
              className="px-3 py-1.5 text-sm font-medium rounded brand-button text-white "
            >
              Add Check
            </button>
          </div>
        </form>

        {checks.length === 0 ? (
          <p className="text-sm text-gray-500 dark:text-gray-400">No network checks configured.</p>
        ) : (
          <div className="overflow-x-auto">
            <table className="w-full text-sm text-left">
              <thead className="text-xs uppercase text-gray-500 dark:text-gray-400 border-b dark:border-gray-700">
                <tr>
                  <th className="py-2 pr-3">{t("Name")}</th>
                  <th className="py-2 pr-3">Target</th>
                  <th className="py-2 pr-3">{t("Status")}</th>
                  <th className="py-2 pr-3">Latency</th>
                  <th className="py-2 pr-3">{t("Actions")}</th>
                </tr>
              </thead>
              <tbody className="divide-y dark:divide-gray-700">
                {checks.map((c) => (
                  <tr key={c.id}>
                    <td className="py-2 pr-3 font-medium text-gray-900 dark:text-white">{c.name}</td>
                    <td className="py-2 pr-3 text-gray-600 dark:text-gray-300">
                      {c.kind.toUpperCase()} {c.host}
                      {c.port ? `:${c.port}` : ''}
                    </td>
                    <td className="py-2 pr-3">
                      <span className={`px-2 py-0.5 rounded text-xs font-medium ${statusBadge(c.status)}`}>
                        {c.status}
                      </span>
                    </td>
                    <td className="py-2 pr-3 text-gray-600 dark:text-gray-300">
                      {c.last_latency_ms !== null ? `${c.last_latency_ms} ms` : '—'}
                    </td>
                    <td className="py-2 pr-3 space-x-2">
                      <button
                        type="button"
                        onClick={() => void handleRunCheck(c.id)}
                        className="px-2 py-1 text-xs rounded bg-gray-100 hover:bg-gray-200 dark:bg-gray-700 dark:hover:bg-gray-600 text-gray-800 dark:text-gray-200"
                      >{t("Run Now")}</button>
                      <button
                        type="button"
                        onClick={() => void handleDeleteCheck(c.id)}
                        className="px-2 py-1 text-xs rounded bg-red-100 hover:bg-red-200 dark:bg-red-900/40 text-red-700 dark:text-red-300"
                      >{t("Delete")}</button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </section>

      {/* Incidents & Connectors */}
      <div className="grid grid-cols-1 lg:grid-cols-2 gap-6">
        <section className="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
          <h2 className="text-lg font-semibold text-gray-900 dark:text-white">Incidents</h2>
          {incidents.length === 0 ? (
            <p className="text-sm text-gray-500 dark:text-gray-400">No incidents recorded.</p>
          ) : (
            <div className="space-y-2 max-h-72 overflow-y-auto">
              {incidents.map((inc) => (
                <div
                  key={inc.id}
                  className="p-2.5 rounded border border-gray-200 dark:border-gray-700 flex items-center justify-between text-sm"
                >
                  <div>
                    <div className="font-medium text-gray-900 dark:text-white">{inc.check_name}</div>
                    <div className="text-xs text-gray-500 dark:text-gray-400">
                      Started {new Date(inc.started_at).toLocaleString()}
                      {inc.last_error_code ? ` · ${inc.last_error_code}` : ''}
                    </div>
                  </div>
                  <span className={`px-2 py-0.5 rounded text-xs font-medium ${statusBadge(inc.state)}`}>
                    {inc.state}
                  </span>
                </div>
              ))}
            </div>
          )}
        </section>

        <section className="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
          <h2 className="text-lg font-semibold text-gray-900 dark:text-white">Notification Connectors</h2>
          <form onSubmit={handleCreateConnector} className="grid grid-cols-1 sm:grid-cols-4 gap-2">
            <select
              value={connKind}
              onChange={(e) => setConnKind(e.target.value as ConnectorKind)}
              className="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            >
              <option value="slack">Slack</option>
              <option value="pagerduty">PagerDuty</option>
              <option value="webhook">Webhook</option>
            </select>
            <input
              type="text"
              required
              value={connName}
              onChange={(e) => setConnName(e.target.value)}
              placeholder="Ops Slack"
              className="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            />
            <input
              type="url"
              required
              value={connUrl}
              onChange={(e) => setConnUrl(e.target.value)}
              placeholder="https://hooks.slack.com/..."
              className="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            />
            <button
              type="submit"
              className="px-3 py-1.5 text-sm font-medium rounded brand-button text-white "
            >
              Add Connector
            </button>
          </form>

          {connectors.length === 0 ? (
            <p className="text-sm text-gray-500 dark:text-gray-400">No connectors configured.</p>
          ) : (
            <ul className="divide-y dark:divide-gray-700 text-sm">
              {connectors.map((conn) => (
                <li key={conn.id} className="py-2 flex items-center justify-between">
                  <div>
                    <span className="font-medium text-gray-900 dark:text-white">{conn.name}</span>{' '}
                    <span className="text-xs uppercase text-gray-500">({conn.kind})</span>
                  </div>
                  <button
                    type="button"
                    onClick={() => void handleDeleteConnector(conn.id)}
                    className="px-2 py-1 text-xs rounded bg-red-100 hover:bg-red-200 dark:bg-red-900/40 text-red-700 dark:text-red-300"
                  >{t("Delete")}</button>
                </li>
              ))}
            </ul>
          )}

          {deliveries.length > 0 && (
            <div className="pt-2 border-t dark:border-gray-700">
              <div className="text-xs font-medium text-gray-500 dark:text-gray-400 mb-1">Recent Deliveries</div>
              <div className="space-y-1 max-h-32 overflow-y-auto text-xs">
                {deliveries.slice(0, 10).map((d, idx) => (
                  <div key={`${d.connector_id}-${d.created_at}-${idx}`} className="flex justify-between">
                    <span className="text-gray-700 dark:text-gray-300">{d.event}</span>
                    <span className={`px-1.5 py-0.5 rounded ${statusBadge(d.status)}`}>
                      {d.status} {d.http_status ? `(${d.http_status})` : ''}
                    </span>
                  </div>
                ))}
              </div>
            </div>
          )}
        </section>
      </div>

      {/* Resource Breakdown (48h) & Node Metric History (7d) */}
      <div className="grid grid-cols-1 lg:grid-cols-2 gap-6">
        <section className="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
          <div className="flex items-center justify-between">
            <h2 className="text-lg font-semibold text-gray-900 dark:text-white">Resource Breakdown (48h)</h2>
            <select
              value={resourceKind}
              onChange={(e) => {
                setResourceKind(e.target.value as ResourceScopeKind);
                setSelectedResourceId(null);
                setResourceHistory([]);
              }}
              className="px-2.5 py-1 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            >
              <option value="container">{t("Containers")}</option>
              <option value="site">{t("Websites")}</option>
            </select>
          </div>

          {resources.length === 0 ? (
            <p className="text-sm text-gray-500 dark:text-gray-400">No resource samples recorded.</p>
          ) : (
            <div className="space-y-2 text-sm">
              {resources.map((r) => (
                <button
                  key={r.scope_id}
                  type="button"
                  onClick={() => void handleSelectResource(r.scope_id)}
                  className={`w-full text-left p-2 rounded border ${
                    selectedResourceId === r.scope_id
                      ? 'border-blue-500 bg-blue-50 dark:bg-blue-900/20'
                      : 'border-gray-200 dark:border-gray-700'
                  }`}
                >
                  <div className="font-mono text-xs text-gray-700 dark:text-gray-300">{r.scope_id}</div>
                  <div className="text-xs text-gray-500 dark:text-gray-400">
                    CPU: {r.cpu_millicores}m · Mem: {formatBytes(r.memory_bytes)} · Net: {formatBytes(r.net_rx_bytes)} rx / {formatBytes(r.net_tx_bytes)} tx
                  </div>
                </button>
              ))}
            </div>
          )}

          {selectedResourceId && resourceHistory.length > 0 && (
            <div className="text-xs text-gray-500 dark:text-gray-400 pt-2 border-t dark:border-gray-700">
              Loaded {resourceHistory.length} historical samples for {selectedResourceId}.
            </div>
          )}
        </section>

        <section className="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <h2 className="text-lg font-semibold text-gray-900 dark:text-white">Node Metric History (7d)</h2>
            <div className="flex items-center gap-2">
              <select
                value={selectedNodeId}
                onChange={(e) => setSelectedNodeId(e.target.value)}
                className="px-2 py-1 text-xs rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
              >
                <option value="">Select node</option>
                {nodes.map((n) => (
                  <option key={n.node_id} value={n.node_id}>
                    {n.name}
                  </option>
                ))}
              </select>
              <select
                value={historyMinutes}
                onChange={(e) => {
                  const mins = Number(e.target.value);
                  setHistoryMinutes(mins);
                  setHistoryBucket(mins >= 1440 ? 3600 : 60);
                }}
                className="px-2 py-1 text-xs rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
              >
                <option value={60}>1h</option>
                <option value={360}>6h</option>
                <option value={1440}>24h</option>
                <option value={10080}>7d</option>
              </select>
            </div>
          </div>

          {selectedNodeId && <p role="status" className="text-sm text-gray-600 dark:text-gray-300">
            Live network traffic · {trafficStatus}{liveTraffic && ` · RX ${liveTraffic.rx.toFixed(1)} kbps · TX ${liveTraffic.tx.toFixed(1)} kbps`}
          </p>}
          {metricHistory.length === 0 ? (
            <p className="text-sm text-gray-500 dark:text-gray-400">No historical metric points for this window.</p>
          ) : (
            <div className="max-h-60 overflow-y-auto text-xs space-y-1">
              {metricHistory.slice(-20).map((pt) => (
                <div key={pt.bucket_start} className="flex justify-between py-1 border-b dark:border-gray-700">
                  <span className="text-gray-500">{new Date(pt.bucket_start * 1000).toLocaleString()}</span>
                  <span className="text-gray-800 dark:text-gray-200">
                    CPU {pt.cpu_usage_percent.toFixed(1)}% · Samples {pt.samples}
                  </span>
                </div>
              ))}
            </div>
          )}
        </section>
      </div>

      {/* Public Status Page Configuration */}
      <section className="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
        <div className="flex items-center justify-between">
          <h2 className="text-lg font-semibold text-gray-900 dark:text-white">Public Status Page</h2>
          {statusPage && statusPage.enabled && (
            <Link
              to={`/status/${statusPage.slug}`}
              className="text-sm text-blue-600 hover:underline dark:text-blue-400"
            >
              Open /status/{statusPage.slug}
            </Link>
          )}
        </div>

        <form onSubmit={handleSaveStatusPage} className="grid grid-cols-1 sm:grid-cols-4 gap-3 items-end">
          <div>
            <label className="block text-xs text-gray-500 dark:text-gray-400 mb-1">Slug</label>
            <input
              type="text"
              required
              value={slug}
              onChange={(e) => setSlug(e.target.value)}
              placeholder="acme-cloud"
              className="w-full px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            />
          </div>
          <div>
            <label className="block text-xs text-gray-500 dark:text-gray-400 mb-1">Title</label>
            <input
              type="text"
              required
              value={pageTitle}
              onChange={(e) => setPageTitle(e.target.value)}
              placeholder="Acme Status"
              className="w-full px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            />
          </div>
          <label className="inline-flex items-center gap-2 text-sm text-gray-700 dark:text-gray-300 py-1.5">
            <input
              type="checkbox"
              checked={pageEnabled}
              onChange={(e) => setPageEnabled(e.target.checked)}
            />
            Publicly enabled
          </label>
          <button
            type="submit"
            className="px-3 py-1.5 text-sm font-medium rounded brand-button text-white "
          >
            Save Status Page
          </button>
        </form>
      </section>

      <Sprint38ObservabilityPanels />
    </div>
  );
};

export default ObservabilityView;

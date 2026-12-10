import React, { FormEvent, useCallback, useEffect, useState } from 'react';
import { api, ContainerRecord } from '../api';
import {
  ContainerAutoscaleEvent,
  ContainerAutoscalePolicy,
  HaClusterStateResponse,
  MigrationManifestRecord,
  MigrationPreflightResponse,
  MigrationTransportMode,
  SourcePanelKind,
} from '../types/ha_mig_ext';

export const MultiPanelMigrationPanel: React.FC<{ onPlanCreated?: () => void }> = ({
  onPlanCreated,
}) => {
  const [manifests, setManifests] = useState<MigrationManifestRecord[]>([]);
  const [sourcePanel, setSourcePanel] = useState<SourcePanelKind>('hestiacp');
  const [transportMode, setTransportMode] = useState<MigrationTransportMode>('ssh_pull');
  const [manifestText, setManifestText] = useState(
    "DOMAIN='migrated.example.test'\nDOCROOT='/home/admin/web/migrated.example.test/public_html'\nDB='migrated_db'\nMAIL='info@migrated.example.test'",
  );
  const [sourceHost, setSourceHost] = useState('legacy-panel.example.test');
  const [exporterUrl, setExporterUrl] = useState('https://legacy-panel.example.test:8443/export');
  const [localPath, setLocalPath] = useState('/var/www/legacy');
  const [preflight, setPreflight] = useState<MigrationPreflightResponse | null>(null);
  const [statusMsg, setStatusMsg] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);

  const loadManifests = useCallback(async () => {
    try {
      if (typeof api.listMigrationManifests !== 'function') return;
      setManifests(await api.listMigrationManifests());
    } catch {
      // ignore initial load error in case of unauthenticated preview
    }
  }, []);

  useEffect(() => {
    void loadManifests();
  }, [loadManifests]);

  const handleImport = async (e: FormEvent) => {
    e.preventDefault();
    setErr(null);
    setStatusMsg(null);
    try {
      const res = await api.importMigrationManifest({
        source_panel: sourcePanel,
        manifest: manifestText,
        transport_mode: transportMode,
      });
      await api.configureMigrationTransport(res.manifest.plan_id, {
        mode: transportMode,
        source_host: transportMode === 'ssh_pull' ? sourceHost : undefined,
        exporter_url: transportMode === 'exporter_bundle' ? exporterUrl : undefined,
        local_source_path: transportMode === 'same_server' ? localPath : undefined,
      });
      setStatusMsg(`Imported ${sourcePanel} manifest for ${res.manifest.domains[0]?.domain ?? 'plan'}.`);
      await loadManifests();
      onPlanCreated?.();
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Failed to import panel manifest.');
    }
  };

  const handlePreflight = async (planId: string) => {
    setErr(null);
    try {
      const res = await api.runMigrationPreflight(planId);
      setPreflight(res);
      await loadManifests();
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Preflight failed.');
    }
  };

  const handleCutoverAction = async (
    planId: string,
    action: 'lower_ttl' | 'presync' | 'atomic_cutover',
  ) => {
    setErr(null);
    try {
      await api.runMigrationCutoverControl(planId, {
        action,
        target_ttl_secs: action === 'lower_ttl' ? 60 : undefined,
      });
      setStatusMsg(`Executed ${action.replace('_', ' ')}.`);
      await loadManifests();
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Cutover control failed.');
    }
  };

  const handleWholeRollback = async (planId: string) => {
    setErr(null);
    try {
      await api.rollbackWholeMigration(planId);
      setStatusMsg('Whole-server rollback completed.');
      await loadManifests();
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Whole-server rollback failed.');
    }
  };

  return (
    <section className="mt-6 p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-4">
      <div>
        <h2 className="text-lg font-semibold text-gray-900 dark:text-white">
          Multi-Panel Importer, Transport &amp; Cutover Control
        </h2>
        <p className="text-xs text-gray-500 dark:text-gray-400">
          Import HestiaCP, cPanel (cpmove), or Plesk (XML) manifests, configure SSH/Exporter/Same-Server transport, lower DNS TTL, pre-sync, and execute atomic cutover or whole-server rollback.
        </p>
      </div>

      {err && <div className="text-xs text-red-600 dark:text-red-400">{err}</div>}
      {statusMsg && <div className="text-xs text-green-600 dark:text-green-400">{statusMsg}</div>}

      <form onSubmit={handleImport} className="space-y-3">
        <div className="grid grid-cols-1 md:grid-cols-3 gap-2">
          <select
            aria-label="Source Panel"
            value={sourcePanel}
            onChange={(e) => setSourcePanel(e.target.value as SourcePanelKind)}
            className="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          >
            <option value="hestiacp">HestiaCP</option>
            <option value="cpanel">cPanel (cpmove)</option>
            <option value="plesk">Plesk (XML)</option>
          </select>

          <select
            aria-label="Transport Mode"
            value={transportMode}
            onChange={(e) => setTransportMode(e.target.value as MigrationTransportMode)}
            className="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          >
            <option value="ssh_pull">SSH Pull</option>
            <option value="exporter_bundle">Exporter Bundle</option>
            <option value="same_server">Same-Server</option>
          </select>

          {transportMode === 'ssh_pull' && (
            <input
              type="text"
              value={sourceHost}
              onChange={(e) => setSourceHost(e.target.value)}
              placeholder="Source SSH Host"
              className="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            />
          )}
          {transportMode === 'exporter_bundle' && (
            <input
              type="text"
              value={exporterUrl}
              onChange={(e) => setExporterUrl(e.target.value)}
              placeholder="Exporter URL"
              className="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            />
          )}
          {transportMode === 'same_server' && (
            <input
              type="text"
              value={localPath}
              onChange={(e) => setLocalPath(e.target.value)}
              placeholder="/var/www/legacy"
              className="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            />
          )}
        </div>

        <textarea
          aria-label="Panel Manifest"
          rows={3}
          value={manifestText}
          onChange={(e) => setManifestText(e.target.value)}
          className="w-full px-3 py-1.5 text-xs font-mono rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />

        <button
          type="submit"
          className="px-3 py-1.5 text-sm font-medium rounded bg-blue-600 text-white hover:bg-blue-700"
        >
          Import Panel Manifest
        </button>
      </form>

      {preflight && (
        <div className="p-3 rounded bg-gray-50 dark:bg-gray-900 text-xs space-y-1">
          <div className="font-semibold text-gray-800 dark:text-gray-200">
            Preflight ({preflight.mode}): {preflight.ok ? 'PASS' : 'WARNINGS'} · Dry-Run Items: {preflight.dry_run_diff.length}
          </div>
          {preflight.checks.map((c) => (
            <div key={c.name} className="text-gray-600 dark:text-gray-300">
              {c.ok ? '✓' : '✗'} {c.name}: {c.detail}
            </div>
          ))}
        </div>
      )}

      {manifests.length > 0 && (
        <div className="space-y-2">
          {manifests.map((m) => (
            <div
              key={m.plan_id}
              className="p-3 rounded border border-gray-200 dark:border-gray-700 flex flex-wrap items-center justify-between gap-2 text-xs"
            >
              <div>
                <div className="font-semibold text-gray-900 dark:text-white">
                  {m.domains[0]?.domain ?? m.plan_id} ({m.source_panel}) · {m.cutover_state}
                </div>
                <div className="text-gray-500 dark:text-gray-400">
                  Transport: {m.transport.mode} · DBs: {m.databases.length} · Mail: {m.mail_accounts.length} · Pre-syncs: {m.presync_count} · TTL lowered: {m.ttl_lowered ? 'yes' : 'no'}
                </div>
              </div>
              <div className="flex flex-wrap gap-1.5">
                <button
                  type="button"
                  onClick={() => void handlePreflight(m.plan_id)}
                  className="px-2 py-1 rounded bg-gray-100 hover:bg-gray-200 dark:bg-gray-700 dark:text-white"
                >
                  Preflight Dry-Run
                </button>
                <button
                  type="button"
                  onClick={() => void handleCutoverAction(m.plan_id, 'lower_ttl')}
                  className="px-2 py-1 rounded bg-indigo-600 text-white hover:bg-indigo-700"
                >
                  Lower TTL
                </button>
                <button
                  type="button"
                  onClick={() => void handleCutoverAction(m.plan_id, 'presync')}
                  className="px-2 py-1 rounded bg-blue-600 text-white hover:bg-blue-700"
                >
                  Pre-Sync
                </button>
                <button
                  type="button"
                  onClick={() => void handleCutoverAction(m.plan_id, 'atomic_cutover')}
                  className="px-2 py-1 rounded bg-green-600 text-white hover:bg-green-700"
                >
                  Atomic Cutover
                </button>
                {m.restore_point_id && (
                  <button
                    type="button"
                    onClick={() => void handleWholeRollback(m.plan_id)}
                    className="px-2 py-1 rounded border border-red-300 text-red-700 hover:bg-red-50 dark:border-red-800 dark:text-red-300"
                  >
                    Whole Rollback
                  </button>
                )}
              </div>
            </div>
          ))}
        </div>
      )}
    </section>
  );
};

export const HaControlPlanePanel: React.FC = () => {
  const [cluster, setCluster] = useState<HaClusterStateResponse | null>(null);
  const [name, setName] = useState('');
  const [endpoint, setEndpoint] = useState('');
  const [role, setRole] = useState<'leader' | 'follower'>('follower');
  const [statusMsg, setStatusMsg] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      if (typeof api.getHaClusterState !== 'function') return;
      setCluster(await api.getHaClusterState());
    } catch {
      // ignore when unauthenticated
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const handleAddPeer = async (e: FormEvent) => {
    e.preventDefault();
    setErr(null);
    setStatusMsg(null);
    try {
      await api.upsertHaPeer({ name: name.trim(), endpoint: endpoint.trim(), role });
      setName('');
      setEndpoint('');
      setStatusMsg('HA peer registered.');
      await load();
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Failed to register HA peer.');
    }
  };

  const handleFailover = async (targetPeerId: string, rehearsal: boolean) => {
    setErr(null);
    setStatusMsg(null);
    try {
      const res = await api.triggerHaFailover({
        target_peer_id: targetPeerId,
        rehearsal,
        fence_previous_leader: true,
      });
      setStatusMsg(
        `${res.event.rehearsal ? 'Failover rehearsal' : 'Failover'} promoted peer ${res.event.new_leader_id}.`,
      );
      await load();
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Failover blocked by split-brain guard.');
    }
  };

  return (
    <section className="mt-6 p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h2 className="text-lg font-semibold text-gray-900 dark:text-white">
            HA Control Plane &amp; Quorum
          </h2>
          <p className="text-xs text-gray-500 dark:text-gray-400">
            Control-plane peer quorum, leader election, and split-brain-guarded failover rehearsal.
          </p>
        </div>
        {cluster && (
          <span
            className={`px-2.5 py-1 rounded text-xs font-medium ${
              cluster.quorum.quorum_met
                ? 'bg-green-100 text-green-800 dark:bg-green-900 dark:text-green-200'
                : 'bg-amber-100 text-amber-800 dark:bg-amber-900 dark:text-amber-200'
            }`}
          >
            Quorum: {cluster.quorum.healthy_peers}/{cluster.quorum.total_peers} (
            {cluster.quorum.quorum_met ? 'Met' : 'Not Met'})
          </span>
        )}
      </div>

      {err && <div className="text-xs text-red-600 dark:text-red-400">{err}</div>}
      {statusMsg && <div className="text-xs text-green-600 dark:text-green-400">{statusMsg}</div>}

      <form onSubmit={handleAddPeer} className="grid grid-cols-1 md:grid-cols-4 gap-2">
        <input
          type="text"
          value={name}
          onChange={(e) => setName(e.target.value)}
          placeholder="Peer Name (e.g. cp-2)"
          required
          className="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
        <input
          type="text"
          value={endpoint}
          onChange={(e) => setEndpoint(e.target.value)}
          placeholder="https://cp-2.internal:8443"
          required
          className="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
        <select
          aria-label="Peer Role"
          value={role}
          onChange={(e) => setRole(e.target.value as 'leader' | 'follower')}
          className="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        >
          <option value="follower">Follower</option>
          <option value="leader">Leader</option>
        </select>
        <button
          type="submit"
          className="px-3 py-1.5 text-sm font-medium rounded bg-blue-600 text-white hover:bg-blue-700"
        >
          Add HA Peer
        </button>
      </form>

      {cluster && cluster.peers.length > 0 && (
        <div className="space-y-2">
          {cluster.peers.map((p) => (
            <div
              key={p.peer_id}
              className="p-3 rounded border border-gray-200 dark:border-gray-700 flex flex-wrap items-center justify-between gap-2 text-xs"
            >
              <div>
                <span className="font-semibold text-gray-900 dark:text-white">{p.name}</span>{' '}
                <span className="rounded bg-gray-100 px-2 py-0.5 dark:bg-gray-700 dark:text-gray-200">
                  {p.role}
                </span>{' '}
                {p.fenced && (
                  <span className="rounded bg-red-100 px-2 py-0.5 text-red-800 dark:bg-red-900 dark:text-red-200">
                    fenced
                  </span>
                )}
                <div className="text-gray-500 dark:text-gray-400 mt-0.5">
                  {p.endpoint} · priority {p.priority} · {p.healthy ? 'healthy' : 'unhealthy'}
                </div>
              </div>
              {p.role !== 'leader' && (
                <button
                  type="button"
                  onClick={() => void handleFailover(p.peer_id, true)}
                  className="px-2.5 py-1 rounded bg-indigo-600 text-white hover:bg-indigo-700"
                >
                  Failover Rehearsal
                </button>
              )}
            </div>
          ))}
        </div>
      )}
    </section>
  );
};

export const ContainerAutoscalingPanel: React.FC<{ containers: ContainerRecord[] }> = ({
  containers,
}) => {
  const [selectedId, setSelectedId] = useState('');
  const [minReplicas, setMinReplicas] = useState(1);
  const [maxReplicas, setMaxReplicas] = useState(5);
  const [targetCpu, setTargetCpu] = useState(70);
  const [targetMem, setTargetMem] = useState(80);
  const [evalCpu, setEvalCpu] = useState(140);
  const [evalMem, setEvalMem] = useState(50);
  const [policy, setPolicy] = useState<ContainerAutoscalePolicy | null>(null);
  const [events, setEvents] = useState<ContainerAutoscaleEvent[]>([]);
  const [statusMsg, setStatusMsg] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);

  useEffect(() => {
    if (!selectedId && containers.length > 0) {
      setSelectedId(containers[0].id);
    }
  }, [containers, selectedId]);

  useEffect(() => {
    if (!selectedId || typeof api.getContainerAutoscale !== 'function') return;
    void api
      .getContainerAutoscale(selectedId)
      .then((res) => {
        setPolicy(res.policy);
        setEvents(res.events);
        if (res.policy) {
          setMinReplicas(res.policy.min_replicas);
          setMaxReplicas(res.policy.max_replicas);
          setTargetCpu(res.policy.target_cpu_pct);
          setTargetMem(res.policy.target_mem_pct);
        }
      })
      .catch(() => {});
  }, [selectedId]);

  if (containers.length === 0) return null;

  const handleSave = async (e: FormEvent) => {
    e.preventDefault();
    if (!selectedId) return;
    setErr(null);
    setStatusMsg(null);
    try {
      const saved = await api.upsertContainerAutoscale(selectedId, {
        min_replicas: minReplicas,
        max_replicas: maxReplicas,
        target_cpu_pct: targetCpu,
        target_mem_pct: targetMem,
        cooldown_secs: 60,
        enabled: true,
      });
      setPolicy(saved);
      setStatusMsg('Autoscaling policy saved.');
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Failed to save autoscaling policy.');
    }
  };

  const handleEvaluate = async () => {
    if (!selectedId) return;
    setErr(null);
    setStatusMsg(null);
    try {
      const res = await api.evaluateContainerAutoscale(selectedId, {
        cpu_pct: evalCpu,
        mem_pct: evalMem,
      });
      setPolicy(res.policy);
      setEvents((prev) => [res.event, ...prev]);
      setStatusMsg(
        `Evaluated: ${res.event.action} (${res.event.previous_replicas} -> ${res.event.desired_replicas} replicas).`,
      );
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Evaluation failed.');
    }
  };

  return (
    <section className="mt-6 p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h2 className="text-lg font-semibold text-gray-900 dark:text-white">
            Horizontal Container Autoscaling
          </h2>
          <p className="text-xs text-gray-500 dark:text-gray-400">
            Configure replica bounds and CPU/Memory targets, and evaluate scaling decisions.
          </p>
        </div>
        <select
          aria-label="Autoscale Container"
          value={selectedId}
          onChange={(e) => setSelectedId(e.target.value)}
          className="px-2.5 py-1 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        >
          {containers.map((c) => (
            <option key={c.id} value={c.id}>
              {c.name} ({c.state})
            </option>
          ))}
        </select>
      </div>

      {err && <div className="text-xs text-red-600 dark:text-red-400">{err}</div>}
      {statusMsg && <div className="text-xs text-green-600 dark:text-green-400">{statusMsg}</div>}

      <form onSubmit={handleSave} className="grid grid-cols-2 md:grid-cols-5 gap-2 text-xs">
        <label className="space-y-1">
          <span className="text-gray-600 dark:text-gray-300">Min Replicas</span>
          <input
            type="number"
            min={1}
            max={100}
            value={minReplicas}
            onChange={(e) => setMinReplicas(Number(e.target.value))}
            className="w-full px-2 py-1 rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          />
        </label>
        <label className="space-y-1">
          <span className="text-gray-600 dark:text-gray-300">Max Replicas</span>
          <input
            type="number"
            min={1}
            max={100}
            value={maxReplicas}
            onChange={(e) => setMaxReplicas(Number(e.target.value))}
            className="w-full px-2 py-1 rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          />
        </label>
        <label className="space-y-1">
          <span className="text-gray-600 dark:text-gray-300">Target CPU %</span>
          <input
            type="number"
            min={1}
            max={100}
            value={targetCpu}
            onChange={(e) => setTargetCpu(Number(e.target.value))}
            className="w-full px-2 py-1 rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          />
        </label>
        <label className="space-y-1">
          <span className="text-gray-600 dark:text-gray-300">Target Mem %</span>
          <input
            type="number"
            min={1}
            max={100}
            value={targetMem}
            onChange={(e) => setTargetMem(Number(e.target.value))}
            className="w-full px-2 py-1 rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          />
        </label>
        <div className="flex items-end">
          <button
            type="submit"
            className="w-full px-3 py-1.5 rounded bg-blue-600 text-white font-medium hover:bg-blue-700"
          >
            Save Autoscale Policy
          </button>
        </div>
      </form>

      <div className="flex flex-wrap items-center gap-2 text-xs">
        <span className="text-gray-600 dark:text-gray-300">
          Current Replicas: {policy?.current_replicas ?? minReplicas}
        </span>
        <input
          type="number"
          aria-label="Eval CPU %"
          value={evalCpu}
          onChange={(e) => setEvalCpu(Number(e.target.value))}
          className="w-20 px-2 py-1 rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
        <input
          type="number"
          aria-label="Eval Mem %"
          value={evalMem}
          onChange={(e) => setEvalMem(Number(e.target.value))}
          className="w-20 px-2 py-1 rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
        <button
          type="button"
          onClick={() => void handleEvaluate()}
          className="px-3 py-1 rounded bg-indigo-600 text-white font-medium hover:bg-indigo-700"
        >
          Evaluate Scaling
        </button>
      </div>

      {events.length > 0 && (
        <div className="text-xs text-gray-600 dark:text-gray-300 space-y-1">
          {events.slice(0, 3).map((ev) => (
            <div key={ev.event_id}>
              {ev.action}: {ev.previous_replicas} → {ev.desired_replicas} ({ev.reason})
            </div>
          ))}
        </div>
      )}
    </section>
  );
};

import React, { FormEvent, useCallback, useEffect, useState } from 'react';
import { api } from '../api';
import {
  PlacementCandidate,
  ProvisioningTransactionRecord,
  WorkloadPlacementRecord,
  WorkloadTransferRecord,
} from '../types/mobility_ext';

export const WorkloadMobilityAndPlacementPanel: React.FC = () => {
  const [candidates, setCandidates] = useState<PlacementCandidate[]>([]);
  const [placements, setPlacements] = useState<WorkloadPlacementRecord[]>([]);
  const [transfers, setTransfers] = useState<WorkloadTransferRecord[]>([]);
  const [transactions, setTransactions] = useState<ProvisioningTransactionRecord[]>([]);

  // Placement weights
  const [cpuWeight, setCpuWeight] = useState(0.35);
  const [ramWeight, setRamWeight] = useState(0.3);
  const [diskWeight, setDiskWeight] = useState(0.2);
  const [siteWeight, setSiteWeight] = useState(0.15);

  // Atomic provision form
  const [domain, setDomain] = useState('app.example.test');
  const [dbEngine, setDbEngine] = useState<'postgresql' | 'mariadb'>('postgresql');
  const [dbName, setDbName] = useState('app_db');
  const [dbUser, setDbUser] = useState('app_user');
  const [injectStep, setInjectStep] = useState('');
  const [envPreview, setEnvPreview] = useState<string | null>(null);

  // Transfer form
  const [selectedSiteId, setSelectedSiteId] = useState('');
  const [targetNodeId, setTargetNodeId] = useState('');
  const [transferMode, setTransferMode] = useState<'move' | 'copy'>('move');
  const [targetDomain, setTargetDomain] = useState('');

  const [statusMsg, setStatusMsg] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);

  const loadAll = useCallback(async () => {
    try {
      if (typeof api.listPlacementProfiles !== 'function') return;
      const [cands, pls, trs, txs] = await Promise.all([
        api.listPlacementProfiles(),
        api.listWorkloadPlacements(),
        api.listWorkloadTransfers(),
        api.listProvisioningTransactions(),
      ]);
      setCandidates(cands);
      setPlacements(pls);
      setTransfers(trs);
      setTransactions(txs);
      if (!selectedSiteId && pls.length > 0) {
        setSelectedSiteId(pls[0].site_id);
      }
      if (!targetNodeId && cands.length > 0) {
        setTargetNodeId(cands[0].node_id);
      }
    } catch {
      // ignore initial unauthenticated load errors
    }
  }, [selectedSiteId, targetNodeId]);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  const handleRecommend = async (e: FormEvent) => {
    e.preventDefault();
    setErr(null);
    setStatusMsg(null);
    try {
      const res = await api.recommendNodePlacement({
        cpu_weight: cpuWeight,
        ram_weight: ramWeight,
        disk_weight: diskWeight,
        site_count_weight: siteWeight,
      });
      setCandidates(res.candidates);
      const best = res.candidates.find((c) => c.recommended);
      setStatusMsg(
        best
          ? `Recommended node: ${best.node_name} (score ${best.score.toFixed(2)})`
          : 'No eligible node available for placement.',
      );
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Placement recommendation failed.');
    }
  };

  const handleAtomicProvision = async (e: FormEvent) => {
    e.preventDefault();
    setErr(null);
    setStatusMsg(null);
    setEnvPreview(null);
    try {
      const res = await api.atomicProvisionSiteAndDb({
        domain,
        db_engine: dbEngine,
        db_name: dbName,
        db_user: dbUser,
        issue_tls: true,
        inject_failure_step: injectStep || undefined,
      });
      if (res.rolled_back) {
        const trace = res.transaction.compensation_trace
          .map((c) => `${c.order}. ${c.step_name} (${c.compensation_action})`)
          .join(' -> ');
        setErr(
          `Rolled back at ${res.transaction.failed_step ?? 'unknown'}: LIFO trace [${trace}]`,
        );
      } else {
        setStatusMsg(
          `Provisioned ${res.site?.domain ?? domain} + ${res.database?.name ?? dbName} on node ${res.placement?.node_id ?? 'auto'}.`,
        );
        setEnvPreview(res.env_binding ?? null);
      }
      await loadAll();
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Atomic provisioning failed.');
    }
  };

  const handleTransfer = async (e: FormEvent) => {
    e.preventDefault();
    if (!selectedSiteId || !targetNodeId) return;
    setErr(null);
    setStatusMsg(null);
    try {
      const res = await api.executeWorkloadTransfer({
        site_id: selectedSiteId,
        target_node_id: targetNodeId,
        mode: transferMode,
        target_domain: transferMode === 'copy' && targetDomain.trim() ? targetDomain.trim() : undefined,
      });
      if (res.rolled_back) {
        setErr(
          `Transfer rolled back at ${res.transaction.failed_step ?? 'transfer'}.`,
        );
      } else {
        setStatusMsg(
          `Workload ${res.transfer.mode} completed for ${res.transfer.domain} (checksum verified: ${res.transfer.checksum_verified}).`,
        );
      }
      await loadAll();
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Workload transfer failed.');
    }
  };

  return (
    <section className="mt-6 space-y-6">
      <div className="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-4">
        <div>
          <h2 className="text-lg font-semibold text-gray-900 dark:text-white">
            Load-Aware Placement Scheduler
          </h2>
          <p className="text-xs text-gray-500 dark:text-gray-400">
            Score and rank candidate nodes by CPU, RAM, disk, and site-density weights.
          </p>
        </div>

        {err && (
          <div role="alert" className="text-xs text-red-600 dark:text-red-400">
            {err}
          </div>
        )}
        {statusMsg && (
          <div className="text-xs text-green-600 dark:text-green-400">{statusMsg}</div>
        )}

        <form onSubmit={handleRecommend} className="grid grid-cols-2 md:grid-cols-5 gap-2 items-end">
          <label className="text-xs text-gray-700 dark:text-gray-300">
            CPU Weight
            <input
              type="number"
              step="0.05"
              min="0"
              max="1"
              value={cpuWeight}
              onChange={(e) => setCpuWeight(Number(e.target.value))}
              className="mt-1 w-full px-2 py-1 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            />
          </label>
          <label className="text-xs text-gray-700 dark:text-gray-300">
            RAM Weight
            <input
              type="number"
              step="0.05"
              min="0"
              max="1"
              value={ramWeight}
              onChange={(e) => setRamWeight(Number(e.target.value))}
              className="mt-1 w-full px-2 py-1 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            />
          </label>
          <label className="text-xs text-gray-700 dark:text-gray-300">
            Disk Weight
            <input
              type="number"
              step="0.05"
              min="0"
              max="1"
              value={diskWeight}
              onChange={(e) => setDiskWeight(Number(e.target.value))}
              className="mt-1 w-full px-2 py-1 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            />
          </label>
          <label className="text-xs text-gray-700 dark:text-gray-300">
            Site Density Weight
            <input
              type="number"
              step="0.05"
              min="0"
              max="1"
              value={siteWeight}
              onChange={(e) => setSiteWeight(Number(e.target.value))}
              className="mt-1 w-full px-2 py-1 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            />
          </label>
          <button
            type="submit"
            className="px-3 py-1.5 text-sm font-medium rounded bg-blue-600 text-white hover:bg-blue-700"
          >
            Recommend Placement
          </button>
        </form>

        {candidates.length > 0 && (
          <div className="space-y-2">
            {candidates.map((c) => (
              <div
                key={c.node_id}
                className="p-3 rounded border border-gray-200 dark:border-gray-700 flex flex-wrap items-center justify-between gap-2 text-xs"
              >
                <div>
                  <span className="font-semibold text-gray-900 dark:text-white">
                    #{c.rank} {c.node_name}
                  </span>{' '}
                  {c.recommended && (
                    <span className="rounded bg-green-100 px-2 py-0.5 text-green-800 dark:bg-green-900 dark:text-green-200">
                      Recommended
                    </span>
                  )}
                  <div className="text-gray-500 dark:text-gray-400 mt-0.5">
                    {c.breakdown.explanation}
                  </div>
                </div>
                <span className="font-mono font-semibold text-gray-900 dark:text-white">
                  {c.score.toFixed(2)}
                </span>
              </div>
            ))}
          </div>
        )}
      </div>

      <div className="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-4">
        <div>
          <h2 className="text-lg font-semibold text-gray-900 dark:text-white">
            Unified Atomic Site + Database Provisioning &amp; LIFO Rollback
          </h2>
          <p className="text-xs text-gray-500 dark:text-gray-400">
            Atomically provision a website, PostgreSQL/MariaDB database, user, and .env binding with strict LIFO compensation on failure.
          </p>
        </div>

        <form onSubmit={handleAtomicProvision} className="grid grid-cols-1 md:grid-cols-3 gap-2">
          <input
            type="text"
            value={domain}
            onChange={(e) => setDomain(e.target.value)}
            placeholder="Domain (e.g. app.example.test)"
            aria-label="Provision Domain"
            required
            className="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          />
          <select
            aria-label="Database Engine"
            value={dbEngine}
            onChange={(e) => setDbEngine(e.target.value as 'postgresql' | 'mariadb')}
            className="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          >
            <option value="postgresql">PostgreSQL</option>
            <option value="mariadb">MariaDB</option>
          </select>
          <input
            type="text"
            value={dbName}
            onChange={(e) => setDbName(e.target.value)}
            placeholder="Database Name"
            aria-label="Database Name"
            required
            className="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          />
          <input
            type="text"
            value={dbUser}
            onChange={(e) => setDbUser(e.target.value)}
            placeholder="Database User"
            aria-label="Database User"
            required
            className="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          />
          <select
            aria-label="Inject Failure Step"
            value={injectStep}
            onChange={(e) => setInjectStep(e.target.value)}
            className="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          >
            <option value="">No Failure Injection</option>
            <option value="create_unix_user">Inject Failure: create_unix_user</option>
            <option value="create_db">Inject Failure: create_db</option>
            <option value="create_vhost">Inject Failure: create_vhost</option>
            <option value="issue_tls">Inject Failure: issue_tls</option>
          </select>
          <button
            type="submit"
            className="px-3 py-1.5 text-sm font-medium rounded bg-indigo-600 text-white hover:bg-indigo-700"
          >
            Atomic Provision Site + DB
          </button>
        </form>

        {envPreview && (
          <pre className="p-2.5 rounded bg-gray-100 dark:bg-gray-900 text-xs font-mono text-gray-800 dark:text-gray-200 overflow-x-auto">
            {envPreview}
          </pre>
        )}
      </div>

      <div className="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-4">
        <div>
          <h2 className="text-lg font-semibold text-gray-900 dark:text-white">
            Multi-Node Workload Move &amp; Copy
          </h2>
          <p className="text-xs text-gray-500 dark:text-gray-400">
            Move or copy a site and its linked database across nodes with staged transfer, SHA-256 checksum verification, and atomic cutover.
          </p>
        </div>

        <form onSubmit={handleTransfer} className="grid grid-cols-1 md:grid-cols-5 gap-2">
          <select
            aria-label="Source Site"
            value={selectedSiteId}
            onChange={(e) => setSelectedSiteId(e.target.value)}
            className="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          >
            <option value="">Select placed site...</option>
            {placements.map((p) => (
              <option key={p.site_id} value={p.site_id}>
                {p.domain} ({p.database_name ?? 'no db'})
              </option>
            ))}
          </select>
          <select
            aria-label="Target Node"
            value={targetNodeId}
            onChange={(e) => setTargetNodeId(e.target.value)}
            className="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          >
            <option value="">Select target node...</option>
            {candidates.map((c) => (
              <option key={c.node_id} value={c.node_id}>
                {c.node_name} (score {c.score.toFixed(1)})
              </option>
            ))}
          </select>
          <select
            aria-label="Transfer Mode"
            value={transferMode}
            onChange={(e) => setTransferMode(e.target.value as 'move' | 'copy')}
            className="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          >
            <option value="move">Move (Cutover)</option>
            <option value="copy">Copy (Clone)</option>
          </select>
          <input
            type="text"
            value={targetDomain}
            onChange={(e) => setTargetDomain(e.target.value)}
            placeholder="Copy target domain (optional)"
            aria-label="Copy Target Domain"
            disabled={transferMode !== 'copy'}
            className="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white disabled:opacity-50"
          />
          <button
            type="submit"
            disabled={!selectedSiteId || !targetNodeId}
            className="px-3 py-1.5 text-sm font-medium rounded bg-emerald-600 text-white hover:bg-emerald-700 disabled:opacity-50"
          >
            Execute Transfer
          </button>
        </form>

        {transfers.length > 0 && (
          <div className="space-y-2">
            {transfers.map((tr) => (
              <div
                key={tr.transfer_id}
                className="p-3 rounded border border-gray-200 dark:border-gray-700 text-xs space-y-1"
              >
                <div className="flex items-center justify-between">
                  <span className="font-semibold text-gray-900 dark:text-white">
                    {tr.mode.toUpperCase()} · {tr.domain}
                  </span>
                  <span className="rounded bg-gray-100 px-2 py-0.5 dark:bg-gray-700 dark:text-gray-200">
                    {tr.state} · checksum {tr.checksum_verified ? 'verified' : 'failed'}
                  </span>
                </div>
                <div className="text-gray-500 dark:text-gray-400">
                  Stages: {tr.staged_steps.map((s) => `${s.step}:${s.status}`).join(' -> ')}
                </div>
              </div>
            ))}
          </div>
        )}

        {transactions.length > 0 && (
          <div className="space-y-2 pt-2 border-t border-gray-200 dark:border-gray-700">
            <h3 className="text-sm font-semibold text-gray-900 dark:text-white">
              Provisioning &amp; LIFO Compensation Trace Log
            </h3>
            {transactions.map((tx) => (
              <div
                key={tx.transaction_id}
                className="p-2.5 rounded border border-gray-200 dark:border-gray-700 text-xs space-y-1"
              >
                <div className="flex items-center justify-between">
                  <span className="font-semibold text-gray-900 dark:text-white">
                    {tx.operation_kind} · {tx.domain}
                  </span>
                  <span
                    className={`rounded px-2 py-0.5 ${
                      tx.status === 'committed'
                        ? 'bg-green-100 text-green-800 dark:bg-green-900 dark:text-green-200'
                        : 'bg-amber-100 text-amber-800 dark:bg-amber-900 dark:text-amber-200'
                    }`}
                  >
                    {tx.status}
                  </span>
                </div>
                {tx.compensation_trace.length > 0 && (
                  <div className="text-amber-700 dark:text-amber-300">
                    LIFO Rollback:{' '}
                    {tx.compensation_trace
                      .map((c) => `#${c.order} ${c.step_name} (${c.compensation_action})`)
                      .join(' → ')}
                  </div>
                )}
              </div>
            ))}
          </div>
        )}
      </div>
    </section>
  );
};

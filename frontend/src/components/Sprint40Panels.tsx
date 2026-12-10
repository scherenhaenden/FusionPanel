import React, { useEffect, useState } from 'react';
import { api } from '../api';
import { GaStatusSummary } from '../types/ga_ext';

export const EnterpriseGaQualificationPanel: React.FC = () => {
  const [status, setStatus] = useState<GaStatusSummary | null>(null);
  const [sourceRegion, setSourceRegion] = useState<string>('eu-central-1');
  const [targetRegion, setTargetRegion] = useState<string>('eu-west-1');
  const [signoffNotes, setSignoffNotes] = useState<string>('Enterprise GA 1.0.0 qualification verified');
  const [notice, setNotice] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [busy, setBusy] = useState<boolean>(false);

  const load = async () => {
    try {
      const res = await api.getGaStatus();
      setStatus(res);
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Failed to load Enterprise GA status.');
    }
  };

  useEffect(() => {
    void load();
  }, []);

  const handleSoakBenchmark = async () => {
    setBusy(true);
    setErr(null);
    setNotice(null);
    try {
      const soak = await api.runGaSoakBenchmark({ tenant_count: 16, ops_per_tenant: 50 });
      await load();
      setNotice(
        `Soak benchmark completed: ${soak.ops_total} ops, p95 ${soak.p95_ms}ms, p99 ${soak.p99_ms}ms (SLO ${soak.slo_passed ? 'PASS' : 'FAIL'}).`,
      );
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Soak benchmark failed.');
    } finally {
      setBusy(false);
    }
  };

  const handleDrDrill = async () => {
    setBusy(true);
    setErr(null);
    setNotice(null);
    try {
      const dr = await api.runGaDrDrill({
        source_region: sourceRegion.trim(),
        target_region: targetRegion.trim(),
        target_node_count: 3,
      });
      await load();
      setNotice(
        `Multi-region DR drill ${dr.source_region} → ${dr.target_region}: ${dr.restored_nodes} nodes restored, leader ${dr.promoted_leader_id}, RPO ${dr.rpo_seconds}s.`,
      );
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Multi-region DR drill failed.');
    } finally {
      setBusy(false);
    }
  };

  const handleSecuritySweep = async () => {
    setBusy(true);
    setErr(null);
    setNotice(null);
    try {
      const sec = await api.runGaSecuritySweep();
      await load();
      setNotice(
        `Security regression sweep: ${sec.passed_count}/${sec.total_count} checks passed.`,
      );
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Security sweep failed.');
    } finally {
      setBusy(false);
    }
  };

  const handleSignoff = async () => {
    setBusy(true);
    setErr(null);
    setNotice(null);
    try {
      const signoff = await api.recordGaSignoff({ notes: signoffNotes.trim() });
      await load();
      setNotice(
        `Enterprise GA ${signoff.release_version} signed off (${signoff.catalog_closed_features}/${signoff.catalog_total_features} features closed).`,
      );
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'GA 1.0.0 sign-off blocked or failed.');
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-4 bg-white dark:bg-gray-800 p-4 rounded-lg border border-gray-200 dark:border-gray-700">
        <div>
          <h2 className="text-lg font-semibold text-gray-900 dark:text-white">
            Enterprise GA 1.0.0 Qualification &amp; 162-Feature Closure
          </h2>
          <p className="text-sm text-gray-500 dark:text-gray-400">
            Execute multi-tenant soak benchmarks, multi-region DR drills, security regression sweeps, and C/I/E/X catalog closure before tagging 1.0.0 GA.
          </p>
        </div>
        {status && (
          <span
            className={`px-3 py-1 rounded-full text-xs font-semibold ${
              status.latest_signoff
                ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-900 dark:text-emerald-200'
                : status.ready_for_signoff
                  ? 'bg-blue-100 text-blue-800 dark:bg-blue-900 dark:text-blue-200'
                  : 'bg-amber-100 text-amber-800 dark:bg-amber-900 dark:text-amber-200'
            }`}
          >
            {status.latest_signoff
              ? `GA ${status.latest_signoff.release_version} Signed Off`
              : status.ready_for_signoff
                ? 'Ready for 1.0.0 Sign-Off'
                : 'Qualification Pending'}
          </span>
        )}
      </div>

      {err && (
        <div className="bg-red-50 dark:bg-red-900/20 border border-red-200 dark:border-red-800 text-red-700 dark:text-red-300 px-4 py-3 rounded text-sm">
          {err}
        </div>
      )}
      {notice && (
        <div className="bg-emerald-50 dark:bg-emerald-900/20 border border-emerald-200 dark:border-emerald-800 text-emerald-700 dark:text-emerald-300 px-4 py-3 rounded text-sm">
          {notice}
        </div>
      )}

      <div className="grid grid-cols-1 md:grid-cols-3 gap-4">
        <div className="bg-white dark:bg-gray-800 p-4 rounded-lg border border-gray-200 dark:border-gray-700 space-y-3">
          <div className="flex items-center justify-between">
            <h3 className="text-sm font-semibold text-gray-900 dark:text-white">
              1. Soak &amp; Scale Benchmark
            </h3>
            <button
              type="button"
              disabled={busy}
              onClick={() => void handleSoakBenchmark()}
              className="px-3 py-1.5 bg-blue-600 hover:bg-blue-700 text-white rounded text-xs font-medium disabled:opacity-50"
            >
              Run Soak Benchmark
            </button>
          </div>
          {status?.latest_soak_benchmark ? (
            <div className="text-xs text-gray-600 dark:text-gray-300 space-y-1">
              <p>
                Ops: <span className="font-mono font-semibold">{status.latest_soak_benchmark.ops_total}</span>{' '}
                across {status.latest_soak_benchmark.tenant_count} tenants
              </p>
              <p>
                Latency: p95 <span className="font-mono">{status.latest_soak_benchmark.p95_ms}ms</span> · p99{' '}
                <span className="font-mono">{status.latest_soak_benchmark.p99_ms}ms</span>
              </p>
              <p>
                SLO: {status.latest_soak_benchmark.slo_passed ? 'PASSED' : 'FAILED'} (err{' '}
                {status.latest_soak_benchmark.error_rate_pct}%)
              </p>
            </div>
          ) : (
            <p className="text-xs text-gray-500 dark:text-gray-400">Not executed yet.</p>
          )}
        </div>

        <div className="bg-white dark:bg-gray-800 p-4 rounded-lg border border-gray-200 dark:border-gray-700 space-y-3">
          <div className="flex items-center justify-between">
            <h3 className="text-sm font-semibold text-gray-900 dark:text-white">
              2. Multi-Region DR Drill
            </h3>
            <button
              type="button"
              disabled={busy}
              onClick={() => void handleDrDrill()}
              className="px-3 py-1.5 bg-indigo-600 hover:bg-indigo-700 text-white rounded text-xs font-medium disabled:opacity-50"
            >
              Run DR Drill
            </button>
          </div>
          <div className="grid grid-cols-2 gap-2">
            <input
              aria-label="Source Region"
              value={sourceRegion}
              onChange={(e) => setSourceRegion(e.target.value)}
              className="px-2 py-1 text-xs border border-gray-300 dark:border-gray-600 rounded dark:bg-gray-700 dark:text-white"
            />
            <input
              aria-label="Target Region"
              value={targetRegion}
              onChange={(e) => setTargetRegion(e.target.value)}
              className="px-2 py-1 text-xs border border-gray-300 dark:border-gray-600 rounded dark:bg-gray-700 dark:text-white"
            />
          </div>
          {status?.latest_dr_drill ? (
            <div className="text-xs text-gray-600 dark:text-gray-300 space-y-1">
              <p>
                Leader: <span className="font-mono">{status.latest_dr_drill.promoted_leader_id}</span>
              </p>
              <p>
                Restored: {status.latest_dr_drill.restored_nodes} nodes · Zero Data Loss:{' '}
                {status.latest_dr_drill.zero_data_loss ? 'YES' : 'NO'}
              </p>
              <p>
                RTO: {status.latest_dr_drill.rto_seconds}s · RPO: {status.latest_dr_drill.rpo_seconds}s
              </p>
            </div>
          ) : (
            <p className="text-xs text-gray-500 dark:text-gray-400">Not executed yet.</p>
          )}
        </div>

        <div className="bg-white dark:bg-gray-800 p-4 rounded-lg border border-gray-200 dark:border-gray-700 space-y-3">
          <div className="flex items-center justify-between">
            <h3 className="text-sm font-semibold text-gray-900 dark:text-white">
              3. Security Regression Sweep
            </h3>
            <button
              type="button"
              disabled={busy}
              onClick={() => void handleSecuritySweep()}
              className="px-3 py-1.5 bg-slate-700 hover:bg-slate-800 text-white rounded text-xs font-medium disabled:opacity-50"
            >
              Run Security Sweep
            </button>
          </div>
          {status?.latest_security_sweep ? (
            <div className="text-xs text-gray-600 dark:text-gray-300 space-y-1">
              <p>
                Checks:{' '}
                <span className="font-semibold">
                  {status.latest_security_sweep.passed_count}/{status.latest_security_sweep.total_count} passed
                </span>
              </p>
              <ul className="space-y-0.5 max-h-24 overflow-y-auto">
                {status.latest_security_sweep.checks.map((chk) => (
                  <li key={chk.name} className="font-mono text-[11px]">
                    {chk.passed ? 'PASS' : 'FAIL'} · {chk.name}
                  </li>
                ))}
              </ul>
            </div>
          ) : (
            <p className="text-xs text-gray-500 dark:text-gray-400">Not executed yet.</p>
          )}
        </div>
      </div>

      {status && (
        <div className="bg-white dark:bg-gray-800 p-4 rounded-lg border border-gray-200 dark:border-gray-700 space-y-3">
          <div className="flex items-center justify-between">
            <h3 className="text-sm font-semibold text-gray-900 dark:text-white">
              4. 162-Feature Readiness Catalog Closure (C/I/E/X Gates)
            </h3>
            <span className="text-xs font-mono font-semibold text-emerald-600 dark:text-emerald-400">
              {status.readiness_audit.closed_features}/{status.readiness_audit.total_features} (
              {status.readiness_audit.closure_pct}%)
            </span>
          </div>
          <div className="grid grid-cols-2 sm:grid-cols-4 md:grid-cols-6 gap-2">
            {status.readiness_audit.domains.map((dom) => (
              <div
                key={dom.domain}
                className="p-2 rounded border border-gray-200 dark:border-gray-700 text-xs"
              >
                <div className="font-semibold text-gray-900 dark:text-white">{dom.domain}</div>
                <div className="text-gray-500 dark:text-gray-400">
                  {dom.closed_count}/{dom.feature_count} · {dom.score_pct}%
                </div>
              </div>
            ))}
          </div>
        </div>
      )}

      <div className="bg-white dark:bg-gray-800 p-4 rounded-lg border border-gray-200 dark:border-gray-700 flex flex-wrap items-center justify-between gap-4">
        <div className="flex-1 min-w-[240px]">
          <label
            htmlFor="ga-signoff-notes"
            className="block text-xs font-medium text-gray-700 dark:text-gray-300 mb-1"
          >
            GA 1.0.0 Release Sign-Off Notes
          </label>
          <input
            id="ga-signoff-notes"
            value={signoffNotes}
            onChange={(e) => setSignoffNotes(e.target.value)}
            className="w-full px-3 py-1.5 text-sm border border-gray-300 dark:border-gray-600 rounded dark:bg-gray-700 dark:text-white"
          />
        </div>
        <button
          type="button"
          disabled={busy || !status?.ready_for_signoff}
          onClick={() => void handleSignoff()}
          className="px-4 py-2 bg-emerald-600 hover:bg-emerald-700 text-white rounded text-sm font-semibold disabled:opacity-50"
        >
          Sign Off 1.0.0 GA
        </button>
      </div>
    </div>
  );
};

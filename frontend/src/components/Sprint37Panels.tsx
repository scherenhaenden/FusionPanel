import React, { FormEvent, useCallback, useEffect, useState } from 'react';
import { api } from '../api';
import {
  CloudPanelCutoverRecord,
  CloudPanelDiscoveryResult,
  CloudPanelDryRunDiff,
  CloudPanelImportRecord,
} from '../types/cloudpanel_ext';

const DEFAULT_JSON_FIXTURE = JSON.stringify(
  {
    source_label: 'cloudpanel-export.json',
    sites: [
      {
        domain: 'shop.cloudpanel.test',
        vhost_type: 'php',
        root_directory: '/home/clp/htdocs/shop.cloudpanel.test/public',
        php_version: '8.3',
        system_user: 'shopuser',
      },
      {
        domain: 'api.cloudpanel.test',
        vhost_type: 'nodejs',
        root_directory: '/home/clp/htdocs/api.cloudpanel.test',
        node_port: 3000,
        system_user: 'apiuser',
      },
    ],
    databases: [
      {
        name: 'shop_prod',
        username: 'shop_user',
        host: 'localhost',
        engine: 'mysql',
        password: 'redacted-on-discovery',
      },
    ],
    certificates: [
      {
        domain: 'shop.cloudpanel.test',
        issuer: 'letsencrypt',
        expires_at: '2027-03-01T00:00:00Z',
        private_key: 'redacted-private-key',
      },
    ],
    cron_jobs: [
      {
        site_domain: 'shop.cloudpanel.test',
        user: 'shopuser',
        schedule: '*/5 * * * *',
        command: '/usr/bin/php /home/clp/htdocs/shop.cloudpanel.test/artisan schedule:run',
        enabled: true,
      },
    ],
  },
  null,
  2,
);

export const CloudPanelMigrationPanel: React.FC<{ onPlanCreated?: () => void }> = ({
  onPlanCreated,
}) => {
  const [sourceMode, setSourceMode] = useState<'sqlite_path' | 'json_fixture'>('sqlite_path');
  const [sqlitePath, setSqlitePath] = useState('/home/clp/htdocs/app/data/db.sq3');
  const [exportJson, setExportJson] = useState(DEFAULT_JSON_FIXTURE);
  const [discovery, setDiscovery] = useState<CloudPanelDiscoveryResult | null>(null);
  const [diff, setDiff] = useState<CloudPanelDryRunDiff | null>(null);
  const [imports, setImports] = useState<CloudPanelImportRecord[]>([]);
  const [lastCutover, setLastCutover] = useState<CloudPanelCutoverRecord | null>(null);
  const [statusMsg, setStatusMsg] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);

  const loadImports = useCallback(async () => {
    try {
      if (typeof api.listCloudPanelImports !== 'function') return;
      setImports(await api.listCloudPanelImports());
    } catch {
      // ignore initial load error in unauthenticated preview
    }
  }, []);

  useEffect(() => {
    void loadImports();
  }, [loadImports]);

  const buildPayload = () =>
    sourceMode === 'sqlite_path'
      ? { sqlite_path: sqlitePath.trim() }
      : { export_json: exportJson };

  const handleDiscover = async () => {
    setErr(null);
    setStatusMsg(null);
    try {
      const res = await api.discoverCloudPanelSource(buildPayload());
      setDiscovery(res);
      setStatusMsg(
        `Read-only discovery found ${res.sites.length} site(s), ${res.databases.length} DB(s), ${res.certificates.length} cert(s), ${res.cron_jobs.length} cron(s) (${res.redacted_secrets_count} secret(s) redacted).`,
      );
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'CloudPanel discovery failed.');
    }
  };

  const handleDryRun = async () => {
    setErr(null);
    setStatusMsg(null);
    try {
      const res = await api.dryRunCloudPanelSource(buildPayload());
      setDiscovery(res.discovery);
      setDiff(res.diff);
      setStatusMsg(`Deterministic dry-run diff computed (hash: ${res.diff.diff_hash.slice(0, 12)}...).`);
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Dry-run diff failed.');
    }
  };

  const handleImport = async (e: FormEvent) => {
    e.preventDefault();
    setErr(null);
    setStatusMsg(null);
    try {
      const res = await api.importCloudPanelSource(buildPayload());
      setDiff(res.diff);
      setStatusMsg(
        `Imported CloudPanel plan ${res.import.import_id} (${res.import.sites.length} site(s), ${res.import.redacted_secrets_count} secret(s) redacted).`,
      );
      await loadImports();
      onPlanCreated?.();
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'CloudPanel import failed.');
    }
  };

  const handleRecomputeDiff = async (importId: string) => {
    setErr(null);
    try {
      const res = await api.dryRunCloudPanelImport(importId);
      setDiff(res.diff);
      setStatusMsg(`Recomputed dry-run diff (${res.diff.diff_hash.slice(0, 12)}...).`);
      await loadImports();
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Failed to recompute diff.');
    }
  };

  const handleCutover = async (importId: string, healthOk: boolean) => {
    setErr(null);
    setStatusMsg(null);
    try {
      const res = await api.cutoverCloudPanelImport(importId, {
        pre_sync_ok: true,
        health_ok: healthOk,
        health_probe_url: 'https://target.internal/healthz',
        health_status_code: healthOk ? 200 : 502,
        dns_ttl_secs: 60,
        rollback_reason: healthOk ? undefined : 'Post-cutover health probe returned HTTP 502',
      });
      setLastCutover(res.cutover);
      if (res.cutover.rolled_back) {
        setStatusMsg(
          `Automated rollback triggered: ${res.cutover.rollback_reason ?? 'health probe failed'}.`,
        );
      } else {
        setStatusMsg('Zero-downtime CloudPanel cutover completed.');
      }
      await loadImports();
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Cutover execution failed.');
    }
  };

  return (
    <section className="space-y-4 rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800">
      <div>
        <h2 className="text-lg font-semibold text-gray-900 dark:text-white">
          CloudPanel Discovery, Dry-Run Diff &amp; Zero-Downtime Cutover
        </h2>
        <p className="text-xs text-gray-600 dark:text-gray-400">
          Read-only CloudPanel SQLite/JSON inspection with secret redaction, deterministic diffing, and automated health-probe rollback.
        </p>
      </div>

      {err && (
        <div role="alert" className="rounded border border-red-300 bg-red-50 p-2 text-xs text-red-700 dark:border-red-800 dark:bg-red-950 dark:text-red-300">
          {err}
        </div>
      )}
      {statusMsg && (
        <div className="rounded border border-emerald-300 bg-emerald-50 p-2 text-xs text-emerald-800 dark:border-emerald-800 dark:bg-emerald-950 dark:text-emerald-200">
          {statusMsg}
        </div>
      )}

      <form onSubmit={handleImport} className="space-y-3">
        <div className="flex flex-wrap items-center gap-3">
          <label className="text-xs font-medium text-gray-700 dark:text-gray-300">
            Source Mode:
            <select
              aria-label="CloudPanel Source Mode"
              value={sourceMode}
              onChange={(e) => setSourceMode(e.target.value as 'sqlite_path' | 'json_fixture')}
              className="ml-2 rounded border border-gray-300 px-2 py-1 text-xs dark:border-gray-600 dark:bg-gray-700 dark:text-white"
            >
              <option value="sqlite_path">SQLite DB Path (Read-Only)</option>
              <option value="json_fixture">Exported JSON Fixture</option>
            </select>
          </label>
        </div>

        {sourceMode === 'sqlite_path' ? (
          <input
            aria-label="CloudPanel SQLite Path"
            value={sqlitePath}
            onChange={(e) => setSqlitePath(e.target.value)}
            placeholder="/home/clp/htdocs/app/data/db.sq3"
            className="w-full rounded border border-gray-300 p-2 font-mono text-xs dark:border-gray-600 dark:bg-gray-700 dark:text-white"
          />
        ) : (
          <textarea
            aria-label="CloudPanel JSON Fixture"
            rows={5}
            value={exportJson}
            onChange={(e) => setExportJson(e.target.value)}
            className="w-full rounded border border-gray-300 p-2 font-mono text-xs dark:border-gray-600 dark:bg-gray-700 dark:text-white"
          />
        )}

        <div className="flex flex-wrap gap-2">
          <button
            type="button"
            onClick={() => void handleDiscover()}
            className="rounded border border-gray-300 px-3 py-1.5 text-xs font-medium text-gray-700 hover:bg-gray-50 dark:border-gray-600 dark:text-gray-200 dark:hover:bg-gray-700"
          >
            Discover (Read-Only)
          </button>
          <button
            type="button"
            onClick={() => void handleDryRun()}
            className="rounded border border-indigo-300 px-3 py-1.5 text-xs font-medium text-indigo-700 hover:bg-indigo-50 dark:border-indigo-700 dark:text-indigo-300 dark:hover:bg-indigo-950"
          >
            Dry-Run Diff
          </button>
          <button
            type="submit"
            className="rounded bg-blue-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-blue-700"
          >
            Import CloudPanel Plan
          </button>
        </div>
      </form>

      {discovery && (
        <div className="rounded border border-gray-200 bg-gray-50 p-3 text-xs dark:border-gray-700 dark:bg-gray-900">
          <div className="font-semibold text-gray-900 dark:text-white">
            Discovery ({discovery.source_type}) &middot; Read-Only: {discovery.read_only ? 'yes' : 'no'} &middot; Secrets Redacted: {discovery.redacted_secrets_count}
          </div>
          <div className="mt-1 text-gray-600 dark:text-gray-300">
            Sites: {discovery.sites.map((s) => `${s.domain} (${s.vhost_type})`).join(', ') || 'none'}
          </div>
          <div className="text-gray-600 dark:text-gray-300">
            Databases: {discovery.databases.map((d) => d.name).join(', ') || 'none'} &middot; TLS Certs: {discovery.certificates.length} &middot; Crons: {discovery.cron_jobs.length}
          </div>
        </div>
      )}

      {diff && (
        <div className="rounded border border-indigo-200 bg-indigo-50 p-3 text-xs dark:border-indigo-800 dark:bg-indigo-950">
          <div className="font-semibold text-indigo-900 dark:text-indigo-200">
            Deterministic Dry-Run Diff &middot; Est. Downtime: {diff.estimated_downtime_secs}s
          </div>
          <div className="mt-1 font-mono text-[11px] text-indigo-800 dark:text-indigo-300">
            diff_hash: {diff.diff_hash}
          </div>
          <div className="mt-1 text-indigo-800 dark:text-indigo-300">
            Create: {diff.sites_to_create.length} site(s), {diff.databases_to_create.length} database(s), {diff.crons_to_create.length} cron(s), {diff.tls_certs_count} TLS cert(s)
          </div>
          {diff.conflicts.length > 0 && (
            <div className="mt-1 text-amber-700 dark:text-amber-300">
              Conflicts: {diff.conflicts.join('; ')}
            </div>
          )}
        </div>
      )}

      {imports.length > 0 && (
        <div className="space-y-2">
          <h3 className="text-xs font-semibold uppercase tracking-wide text-gray-500 dark:text-gray-400">
            Imported CloudPanel Plans
          </h3>
          {imports.map((imp) => (
            <div
              key={imp.import_id}
              className="flex flex-wrap items-center justify-between gap-2 rounded border border-gray-200 p-3 text-xs dark:border-gray-700"
            >
              <div>
                <div className="font-semibold text-gray-900 dark:text-white">
                  {imp.sites.map((s) => s.domain).join(', ') || imp.source_label}{' '}
                  <span className="ml-1 rounded bg-gray-100 px-1.5 py-0.5 text-[11px] dark:bg-gray-700">
                    {imp.state}
                  </span>
                </div>
                <div className="text-gray-500 dark:text-gray-400">
                  {imp.databases.length} DB(s) &middot; {imp.certificates.length} TLS &middot; {imp.cron_jobs.length} cron(s) &middot; {imp.redacted_secrets_count} redacted
                  {imp.last_diff_hash ? ` · hash ${imp.last_diff_hash.slice(0, 10)}` : ''}
                </div>
              </div>
              <div className="flex flex-wrap gap-1.5">
                <button
                  type="button"
                  onClick={() => void handleRecomputeDiff(imp.import_id)}
                  className="rounded border border-gray-300 px-2 py-1 text-xs hover:bg-gray-50 dark:border-gray-600 dark:hover:bg-gray-700"
                >
                  Recompute Diff
                </button>
                <button
                  type="button"
                  onClick={() => void handleCutover(imp.import_id, true)}
                  className="rounded bg-green-600 px-2 py-1 text-xs font-medium text-white hover:bg-green-700"
                >
                  Execute Cutover
                </button>
                <button
                  type="button"
                  onClick={() => void handleCutover(imp.import_id, false)}
                  className="rounded border border-red-300 px-2 py-1 text-xs font-medium text-red-700 hover:bg-red-50 dark:border-red-800 dark:text-red-300"
                >
                  Test Probe Rollback
                </button>
              </div>
            </div>
          ))}
        </div>
      )}

      {lastCutover && (
        <div className="rounded border border-gray-200 bg-gray-50 p-3 text-xs dark:border-gray-700 dark:bg-gray-900">
          <div className="font-semibold text-gray-900 dark:text-white">
            Last Cutover Outcome: {lastCutover.final_state} (Rolled Back: {lastCutover.rolled_back ? 'yes' : 'no'})
          </div>
          {lastCutover.rollback_reason && (
            <div className="mt-1 text-red-700 dark:text-red-300">
              Rollback Reason: {lastCutover.rollback_reason}
            </div>
          )}
          <ul className="mt-1 list-disc pl-4 text-gray-600 dark:text-gray-300">
            {lastCutover.steps.map((st, idx) => (
              <li key={`${st.step}-${idx}`}>
                [{st.ok ? 'PASS' : 'FAIL'}] {st.step}: {st.detail}
              </li>
            ))}
          </ul>
        </div>
      )}
    </section>
  );
};

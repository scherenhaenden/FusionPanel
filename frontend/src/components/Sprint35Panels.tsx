import React, { useCallback, useEffect, useState } from 'react';
import { api } from '../api';
import type { WordPressInstanceRecord } from '../types/wordpress';
import type {
  WpAutoUpdateRunRecord,
  WpChecksumRepairRecord,
  WpCveScanRecord,
  WpExtensionKind,
  WpExtensionRecord,
  WpFleetSummary,
  WpInstanceConfigRecord,
  WpStagingCloneRecord,
  WpUrlRewriteRecord,
} from '../types/wp_fleet_ext';

interface Sprint35PanelsProps {
  instances: WordPressInstanceRecord[];
  onReload?: () => Promise<void> | void;
}

export const WordPressFleetOpsPanel: React.FC<Sprint35PanelsProps> = ({
  instances,
  onReload,
}) => {
  const [fleet, setFleet] = useState<WpFleetSummary | null>(null);
  const [selectedId, setSelectedId] = useState<string>('');
  const [extensions, setExtensions] = useState<WpExtensionRecord[]>([]);
  const [clones, setClones] = useState<WpStagingCloneRecord[]>([]);
  const [scans, setScans] = useState<WpCveScanRecord[]>([]);
  const [config, setConfig] = useState<WpInstanceConfigRecord | null>(null);
  const [lastRun, setLastRun] = useState<WpAutoUpdateRunRecord | null>(null);
  const [lastRewrite, setLastRewrite] = useState<WpUrlRewriteRecord | null>(null);
  const [lastRepair, setLastRepair] = useState<WpChecksumRepairRecord | null>(null);
  const [statusMsg, setStatusMsg] = useState<string | null>(null);
  const [errMsg, setErrMsg] = useState<string | null>(null);

  // Add extension form
  const [extKind, setExtKind] = useState<WpExtensionKind>('plugin');
  const [extSlug, setExtSlug] = useState('');
  const [extName, setExtName] = useState('');
  const [extVersion, setExtVersion] = useState('1.0.0');
  const [extLatest, setExtLatest] = useState('1.1.0');
  const [extAutoUpdate, setExtAutoUpdate] = useState(true);
  const [fatalSlug, setFatalSlug] = useState('');

  // Staging & URL rewrite
  const [stagingDomain, setStagingDomain] = useState('');
  const [pushFiles, setPushFiles] = useState(true);
  const [pushDb, setPushDb] = useState(false);
  const [pushPlugins, setPushPlugins] = useState(true);
  const [oldUrl, setOldUrl] = useState('');
  const [newUrl, setNewUrl] = useState('');

  // Checksum repair
  const [corruptedFilesInput, setCorruptedFilesInput] = useState(
    'wp-includes/version.php, wp-login.php',
  );

  // Hardening
  const [disableXmlrpc, setDisableXmlrpc] = useState(false);
  const [disallowFileEdit, setDisallowFileEdit] = useState(false);
  const [forceSslAdmin, setForceSslAdmin] = useState(false);
  const [randomizePrefix, setRandomizePrefix] = useState(false);

  const loadFleet = useCallback(async () => {
    try {
      if (typeof api.getWordPressFleet !== 'function') return;
      const summary = await api.getWordPressFleet();
      setFleet(summary);
    } catch {
      // ignore initial unauthenticated errors
    }
  }, []);

  const loadInstanceDetails = useCallback(async (instanceId: string) => {
    if (!instanceId) return;
    try {
      if (typeof api.listWordPressExtensions !== 'function') return;
      const [exts, stg, cves, cfg] = await Promise.all([
        api.listWordPressExtensions(instanceId),
        api.listWordPressStagingClones(instanceId),
        api.listWordPressCveScans(instanceId),
        api.getWordPressConfig(instanceId),
      ]);
      setExtensions(exts);
      setClones(stg);
      setScans(cves);
      setConfig(cfg);
      setDisableXmlrpc(cfg.disable_xmlrpc);
      setDisallowFileEdit(cfg.disallow_file_edit);
      setForceSslAdmin(cfg.force_ssl_admin);
      setRandomizePrefix(cfg.table_prefix_randomized);
    } catch {
      // ignore
    }
  }, []);

  useEffect(() => {
    void loadFleet();
  }, [loadFleet, instances.length]);

  useEffect(() => {
    if (!selectedId && instances.length > 0) {
      setSelectedId(instances[0].instance_id);
      setOldUrl(`https://${instances[0].domain}`);
    }
  }, [instances, selectedId]);

  useEffect(() => {
    if (selectedId) {
      void loadInstanceDetails(selectedId);
    }
  }, [selectedId, loadInstanceDetails]);

  const refreshAll = async () => {
    await loadFleet();
    if (selectedId) {
      await loadInstanceDetails(selectedId);
    }
    if (onReload) {
      await onReload();
    }
  };

  const handleAddExtension = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!selectedId) return;
    setErrMsg(null);
    setStatusMsg(null);
    try {
      await api.upsertWordPressExtension(selectedId, {
        kind: extKind,
        slug: extSlug,
        name: extName || extSlug,
        version: extVersion,
        latest_version: extLatest,
        active: true,
        auto_update: extAutoUpdate,
      });
      setExtSlug('');
      setExtName('');
      setStatusMsg('Extension saved.');
      await refreshAll();
    } catch (err) {
      setErrMsg(err instanceof Error ? err.message : 'Failed to save extension.');
    }
  };

  const handleToggleExtension = async (
    ext: WpExtensionRecord,
    patch: { active?: boolean; auto_update?: boolean },
  ) => {
    if (!selectedId) return;
    setErrMsg(null);
    try {
      await api.toggleWordPressExtension(selectedId, ext.id, patch);
      await refreshAll();
    } catch (err) {
      setErrMsg(err instanceof Error ? err.message : 'Failed to toggle extension.');
    }
  };

  const handleSafeAutoUpdate = async () => {
    if (!selectedId) return;
    setErrMsg(null);
    setStatusMsg(null);
    try {
      const res = await api.runWordPressAutoUpdate(selectedId, fatalSlug.trim() || undefined);
      setLastRun(res.run);
      setExtensions(res.extensions);
      if (res.run.rolled_back) {
        setErrMsg(res.run.detail);
      } else {
        setStatusMsg(res.run.detail);
      }
      await loadFleet();
    } catch (err) {
      setErrMsg(err instanceof Error ? err.message : 'Auto-update failed.');
    }
  };

  const handleCreateStaging = async () => {
    if (!selectedId) return;
    setErrMsg(null);
    setStatusMsg(null);
    try {
      const clone = await api.createWordPressStagingClone(
        selectedId,
        stagingDomain.trim() || undefined,
      );
      setStagingDomain('');
      setStatusMsg(`Staging clone created: ${clone.staging_domain}`);
      await refreshAll();
    } catch (err) {
      setErrMsg(err instanceof Error ? err.message : 'Staging clone failed.');
    }
  };

  const handlePushStaging = async (cloneId: string) => {
    if (!selectedId) return;
    setErrMsg(null);
    setStatusMsg(null);
    try {
      const pushed = await api.pushWordPressStagingToProd(selectedId, cloneId, {
        push_files: pushFiles,
        push_db: pushDb,
        push_plugins: pushPlugins,
      });
      setStatusMsg(
        `Selective push completed for ${pushed.staging_domain} (files=${pushed.last_push_files}, db=${pushed.last_push_db}, plugins=${pushed.last_push_plugins}).`,
      );
      await refreshAll();
    } catch (err) {
      setErrMsg(err instanceof Error ? err.message : 'Staging push failed.');
    }
  };

  const handleUrlRewrite = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!selectedId) return;
    setErrMsg(null);
    setStatusMsg(null);
    try {
      const res = await api.urlRewriteWordPressRestore(selectedId, {
        old_url: oldUrl,
        new_url: newUrl,
      });
      setLastRewrite(res.rewrite);
      setStatusMsg(
        `URL rewrite complete: replaced ${res.rewrite.replaced_count} occurrences (${res.rewrite.old_url} -> ${res.rewrite.new_url}).`,
      );
      await refreshAll();
    } catch (err) {
      setErrMsg(err instanceof Error ? err.message : 'URL rewrite failed.');
    }
  };

  const handleRunCveScan = async () => {
    if (!selectedId) return;
    setErrMsg(null);
    setStatusMsg(null);
    try {
      const scan = await api.runWordPressCveScan(selectedId);
      setStatusMsg(`CVE scan finished: risk=${scan.risk_level}, findings=${scan.findings.length}.`);
      await refreshAll();
    } catch (err) {
      setErrMsg(err instanceof Error ? err.message : 'CVE scan failed.');
    }
  };

  const handleChecksumRepair = async () => {
    if (!selectedId) return;
    setErrMsg(null);
    setStatusMsg(null);
    try {
      const files = corruptedFilesInput
        .split(',')
        .map((s) => s.trim())
        .filter(Boolean);
      const repair = await api.verifyAndRepairWordPressChecksums(selectedId, {
        mismatched_files: files,
        repair: true,
      });
      setLastRepair(repair);
      setStatusMsg(
        `Checksum check: ${repair.status} (${repair.repaired_files.length} file(s) repaired).`,
      );
    } catch (err) {
      setErrMsg(err instanceof Error ? err.message : 'Checksum repair failed.');
    }
  };

  const handleToggleRedis = async () => {
    if (!selectedId || !config) return;
    setErrMsg(null);
    setStatusMsg(null);
    try {
      const next = await api.toggleWordPressRedisCache(selectedId, !config.redis_enabled);
      setConfig(next);
      setStatusMsg(
        next.redis_enabled
          ? `Redis Object Cache enabled (${next.redis_hit_rate_pct}% hit rate).`
          : 'Redis Object Cache disabled.',
      );
      await loadFleet();
    } catch (err) {
      setErrMsg(err instanceof Error ? err.message : 'Redis toggle failed.');
    }
  };

  const handleApplyHardening = async () => {
    if (!selectedId) return;
    setErrMsg(null);
    setStatusMsg(null);
    try {
      const next = await api.applyWordPressHardening(selectedId, {
        disable_xmlrpc: disableXmlrpc,
        disallow_file_edit: disallowFileEdit,
        force_ssl_admin: forceSslAdmin,
        table_prefix_randomized: randomizePrefix,
      });
      setConfig(next);
      setStatusMsg(`WP hardening applied (table prefix: ${next.table_prefix}).`);
      await loadFleet();
    } catch (err) {
      setErrMsg(err instanceof Error ? err.message : 'Hardening update failed.');
    }
  };

  const latestScan = scans[0] ?? null;

  return (
    <section
      data-testid="wp-fleet-ops-panel"
      className="space-y-6 rounded-lg border border-gray-200 bg-white p-5 shadow-sm dark:border-gray-700 dark:bg-gray-800"
    >
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-lg font-semibold text-gray-900 dark:text-white">
            WordPress Fleet Operations, Staging Push &amp; Diagnostics
          </h2>
          <p className="text-xs text-gray-500 dark:text-gray-400">
            Multi-site fleet overview, safe auto-updates with plugin isolation, staging push,
            URL-rewriting restore, CVE advisories, core checksum repair, Redis cache &amp; hardening.
          </p>
        </div>
        {instances.length > 0 && (
          <select
            aria-label="Target WordPress Instance"
            value={selectedId}
            onChange={(e) => {
              setSelectedId(e.target.value);
              const found = instances.find((i) => i.instance_id === e.target.value);
              if (found) setOldUrl(`https://${found.domain}`);
            }}
            className="rounded-lg border border-gray-300 p-2 text-xs dark:border-gray-600 dark:bg-gray-700 dark:text-white"
          >
            {instances.map((i) => (
              <option key={i.instance_id} value={i.instance_id}>
                {i.domain} (v{i.runtime_version})
              </option>
            ))}
          </select>
        )}
      </div>

      {statusMsg && (
        <div
          role="status"
          className="rounded-lg border border-green-200 bg-green-50 p-3 text-xs text-green-800 dark:border-green-800 dark:bg-green-950 dark:text-green-200"
        >
          {statusMsg}
        </div>
      )}
      {errMsg && (
        <div
          role="alert"
          className="rounded-lg border border-red-200 bg-red-50 p-3 text-xs text-red-700 dark:border-red-800 dark:bg-red-950 dark:text-red-300"
        >
          {errMsg}
        </div>
      )}

      {/* Multi-Site Fleet Summary */}
      {fleet && (
        <div data-testid="wp-fleet-summary" className="space-y-3">
          <div className="grid grid-cols-2 gap-2 md:grid-cols-4">
            <div className="rounded border border-gray-200 p-2 text-xs dark:border-gray-700">
              <div className="text-gray-500">Total Sites</div>
              <div className="text-base font-bold">{fleet.total_sites}</div>
            </div>
            <div className="rounded border border-gray-200 p-2 text-xs dark:border-gray-700">
              <div className="text-gray-500">Outdated / Isolated</div>
              <div className="text-base font-bold">
                {fleet.outdated_extensions_count} / {fleet.isolated_extensions_count}
              </div>
            </div>
            <div className="rounded border border-gray-200 p-2 text-xs dark:border-gray-700">
              <div className="text-gray-500">Vulnerable Sites</div>
              <div className="text-base font-bold">{fleet.vulnerable_sites_count}</div>
            </div>
            <div className="rounded border border-gray-200 p-2 text-xs dark:border-gray-700">
              <div className="text-gray-500">Redis / Hardened</div>
              <div className="text-base font-bold">
                {fleet.redis_enabled_count} / {fleet.hardened_sites_count}
              </div>
            </div>
          </div>

          {fleet.sites.length > 0 && (
            <div className="overflow-x-auto">
              <table className="w-full text-left text-xs">
                <thead>
                  <tr className="border-b border-gray-200 text-gray-500 dark:border-gray-700">
                    <th className="py-1.5 pr-3">Domain</th>
                    <th className="py-1.5 pr-3">Core</th>
                    <th className="py-1.5 pr-3">Plugins (Outdated/Isolated)</th>
                    <th className="py-1.5 pr-3">CVE Risk</th>
                    <th className="py-1.5 pr-3">Redis</th>
                    <th className="py-1.5 pr-3">Hardened</th>
                    <th className="py-1.5">Staging</th>
                  </tr>
                </thead>
                <tbody>
                  {fleet.sites.map((s) => (
                    <tr key={s.instance_id} className="border-b border-gray-100 dark:border-gray-800">
                      <td className="py-1.5 pr-3 font-medium">{s.domain}</td>
                      <td className="py-1.5 pr-3">v{s.runtime_version}</td>
                      <td className="py-1.5 pr-3">
                        {s.plugin_count} ({s.outdated_count}/{s.isolated_count})
                      </td>
                      <td className="py-1.5 pr-3">
                        {s.cve_risk_level} ({s.cve_count})
                      </td>
                      <td className="py-1.5 pr-3">{s.redis_enabled ? 'On' : 'Off'}</td>
                      <td className="py-1.5 pr-3">{s.hardened ? 'Yes' : 'No'}</td>
                      <td className="py-1.5">{s.staging_count}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </div>
      )}

      {selectedId && (
        <div className="grid grid-cols-1 gap-4 lg:grid-cols-2">
          {/* Plugins & Safe Auto-Update */}
          <div className="space-y-3 rounded-lg border border-gray-200 p-4 dark:border-gray-700">
            <h3 className="text-sm font-semibold">Plugins, Themes &amp; Safe Auto-Updates</h3>
            <form onSubmit={handleAddExtension} className="grid grid-cols-2 gap-2">
              <select
                aria-label="Extension Kind"
                value={extKind}
                onChange={(e) => setExtKind(e.target.value as WpExtensionKind)}
                className="rounded border border-gray-300 p-1.5 text-xs dark:border-gray-600 dark:bg-gray-700"
              >
                <option value="plugin">Plugin</option>
                <option value="theme">Theme</option>
              </select>
              <input
                aria-label="Extension Slug"
                placeholder="slug (e.g. woocommerce)"
                value={extSlug}
                onChange={(e) => setExtSlug(e.target.value)}
                required
                className="rounded border border-gray-300 p-1.5 text-xs dark:border-gray-600 dark:bg-gray-700"
              />
              <input
                aria-label="Extension Name"
                placeholder="Display Name"
                value={extName}
                onChange={(e) => setExtName(e.target.value)}
                className="rounded border border-gray-300 p-1.5 text-xs dark:border-gray-600 dark:bg-gray-700"
              />
              <div className="flex gap-1">
                <input
                  aria-label="Current Version"
                  placeholder="1.0.0"
                  value={extVersion}
                  onChange={(e) => setExtVersion(e.target.value)}
                  className="w-1/2 rounded border border-gray-300 p-1.5 text-xs dark:border-gray-600 dark:bg-gray-700"
                />
                <input
                  aria-label="Latest Version"
                  placeholder="1.1.0"
                  value={extLatest}
                  onChange={(e) => setExtLatest(e.target.value)}
                  className="w-1/2 rounded border border-gray-300 p-1.5 text-xs dark:border-gray-600 dark:bg-gray-700"
                />
              </div>
              <label className="flex items-center gap-1.5 text-xs">
                <input
                  type="checkbox"
                  checked={extAutoUpdate}
                  onChange={(e) => setExtAutoUpdate(e.target.checked)}
                />
                Auto-update
              </label>
              <button
                type="submit"
                className="rounded bg-blue-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-blue-700"
              >
                Add / Update Extension
              </button>
            </form>

            <div className="flex flex-wrap items-center gap-2 border-t border-gray-100 pt-2 dark:border-gray-700">
              <input
                aria-label="Inject Fatal Plugin Slug"
                placeholder="Optional fatal slug test"
                value={fatalSlug}
                onChange={(e) => setFatalSlug(e.target.value)}
                className="rounded border border-gray-300 p-1.5 text-xs dark:border-gray-600 dark:bg-gray-700"
              />
              <button
                type="button"
                onClick={() => void handleSafeAutoUpdate()}
                className="rounded bg-amber-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-amber-700"
              >
                Run Safe Auto-Update
              </button>
            </div>

            {lastRun && (
              <div className="rounded bg-gray-50 p-2 text-xs dark:bg-gray-900">
                Run: <span className="font-semibold">{lastRun.status}</span> (HTTP{' '}
                {lastRun.health_check_status}) &mdash; {lastRun.detail}
              </div>
            )}

            <div className="space-y-1.5">
              {extensions.map((ext) => (
                <div
                  key={ext.id}
                  className="flex flex-wrap items-center justify-between gap-2 rounded border border-gray-100 p-2 text-xs dark:border-gray-700"
                >
                  <div>
                    <span className="font-semibold">{ext.slug}</span> ({ext.kind}) v{ext.version}{' '}
                    {ext.version !== ext.latest_version && (
                      <span className="text-amber-600">&rarr; v{ext.latest_version}</span>
                    )}
                    {ext.isolated_on_failure && (
                      <span className="ml-2 rounded bg-red-100 px-1.5 py-0.5 text-[10px] font-semibold text-red-700">
                        ISOLATED
                      </span>
                    )}
                  </div>
                  <div className="flex gap-1.5">
                    <button
                      type="button"
                      onClick={() => void handleToggleExtension(ext, { active: !ext.active })}
                      className="rounded border border-gray-300 px-2 py-0.5 text-[11px] dark:border-gray-600"
                    >
                      {ext.active ? 'Deactivate' : 'Activate'}
                    </button>
                    <button
                      type="button"
                      onClick={() =>
                        void handleToggleExtension(ext, { auto_update: !ext.auto_update })
                      }
                      className="rounded border border-gray-300 px-2 py-0.5 text-[11px] dark:border-gray-600"
                    >
                      Auto: {ext.auto_update ? 'On' : 'Off'}
                    </button>
                  </div>
                </div>
              ))}
            </div>
          </div>

          {/* Staging & URL-Rewriting Restore */}
          <div className="space-y-3 rounded-lg border border-gray-200 p-4 dark:border-gray-700">
            <h3 className="text-sm font-semibold">One-Click Staging &amp; URL-Rewriting Restore</h3>
            <div className="flex gap-2">
              <input
                aria-label="Staging Domain"
                placeholder="staging.example.com (optional)"
                value={stagingDomain}
                onChange={(e) => setStagingDomain(e.target.value)}
                className="flex-1 rounded border border-gray-300 p-1.5 text-xs dark:border-gray-600 dark:bg-gray-700"
              />
              <button
                type="button"
                onClick={() => void handleCreateStaging()}
                className="rounded bg-indigo-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-indigo-700"
              >
                Clone to Staging
              </button>
            </div>

            <div className="flex flex-wrap gap-3 text-xs">
              <label className="flex items-center gap-1">
                <input
                  type="checkbox"
                  checked={pushFiles}
                  onChange={(e) => setPushFiles(e.target.checked)}
                />
                Push Files
              </label>
              <label className="flex items-center gap-1">
                <input
                  type="checkbox"
                  checked={pushDb}
                  onChange={(e) => setPushDb(e.target.checked)}
                />
                Push DB
              </label>
              <label className="flex items-center gap-1">
                <input
                  type="checkbox"
                  checked={pushPlugins}
                  onChange={(e) => setPushPlugins(e.target.checked)}
                />
                Push Plugins
              </label>
            </div>

            <div className="space-y-1.5">
              {clones.map((c) => (
                <div
                  key={c.id}
                  className="flex items-center justify-between rounded border border-gray-100 p-2 text-xs dark:border-gray-700"
                >
                  <div>
                    <span className="font-semibold">{c.staging_domain}</span> ({c.status})
                  </div>
                  <button
                    type="button"
                    onClick={() => void handlePushStaging(c.id)}
                    className="rounded bg-green-600 px-2.5 py-1 text-[11px] font-medium text-white hover:bg-green-700"
                  >
                    Selective Push to Prod
                  </button>
                </div>
              ))}
            </div>

            <form
              onSubmit={handleUrlRewrite}
              className="space-y-2 border-t border-gray-100 pt-3 dark:border-gray-700"
            >
              <div className="text-xs font-medium">URL-Rewriting Restore</div>
              <div className="grid grid-cols-2 gap-2">
                <input
                  aria-label="Old URL"
                  placeholder="https://old.example.com"
                  value={oldUrl}
                  onChange={(e) => setOldUrl(e.target.value)}
                  required
                  className="rounded border border-gray-300 p-1.5 text-xs dark:border-gray-600 dark:bg-gray-700"
                />
                <input
                  aria-label="New URL"
                  placeholder="https://new.example.com"
                  value={newUrl}
                  onChange={(e) => setNewUrl(e.target.value)}
                  required
                  className="rounded border border-gray-300 p-1.5 text-xs dark:border-gray-600 dark:bg-gray-700"
                />
              </div>
              <button
                type="submit"
                className="rounded bg-purple-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-purple-700"
              >
                Rewrite URLs &amp; Restore
              </button>
              {lastRewrite && (
                <div className="text-xs text-gray-600 dark:text-gray-300">
                  Replaced {lastRewrite.replaced_count} URLs across{' '}
                  {lastRewrite.tables_scanned.join(', ')}.
                </div>
              )}
            </form>
          </div>

          {/* WPScan CVE Advisory & Core Checksum Repair */}
          <div className="space-y-3 rounded-lg border border-gray-200 p-4 dark:border-gray-700">
            <h3 className="text-sm font-semibold">WPScan CVE Advisory &amp; Core Checksum Repair</h3>
            <div className="flex flex-wrap gap-2">
              <button
                type="button"
                onClick={() => void handleRunCveScan()}
                className="rounded bg-red-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-red-700"
              >
                Run WPScan CVE Check
              </button>
            </div>
            {latestScan && (
              <div className="space-y-1 rounded bg-gray-50 p-2 text-xs dark:bg-gray-900">
                <div>
                  Risk: <span className="font-semibold">{latestScan.risk_level}</span> (
                  {latestScan.findings.length} finding(s))
                </div>
                {latestScan.findings.map((f, idx) => (
                  <div key={`${f.cve_id}-${idx}`} className="text-[11px]">
                    [{f.severity}] {f.cve_id} &mdash; {f.slug} {f.installed_version} (fix:{' '}
                    {f.fixed_in})
                  </div>
                ))}
              </div>
            )}

            <div className="space-y-2 border-t border-gray-100 pt-2 dark:border-gray-700">
              <input
                aria-label="Mismatched Core Files"
                value={corruptedFilesInput}
                onChange={(e) => setCorruptedFilesInput(e.target.value)}
                className="w-full rounded border border-gray-300 p-1.5 text-xs dark:border-gray-600 dark:bg-gray-700"
              />
              <button
                type="button"
                onClick={() => void handleChecksumRepair()}
                className="rounded bg-teal-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-teal-700"
              >
                Verify &amp; Repair Core Checksums
              </button>
              {lastRepair && (
                <div className="text-xs text-gray-600 dark:text-gray-300">
                  Status: {lastRepair.status} &mdash; Repaired:{' '}
                  {lastRepair.repaired_files.join(', ') || 'none'}
                </div>
              )}
            </div>
          </div>

          {/* Redis Object Cache & WP Hardening */}
          <div className="space-y-3 rounded-lg border border-gray-200 p-4 dark:border-gray-700">
            <h3 className="text-sm font-semibold">Redis Object Cache &amp; WP Hardening</h3>
            <div className="flex items-center justify-between rounded border border-gray-100 p-2 text-xs dark:border-gray-700">
              <div>
                Redis Object Cache:{' '}
                <span className="font-semibold">
                  {config?.redis_enabled
                    ? `Enabled (${config.redis_hit_rate_pct}% hit rate, ${config.redis_memory_mb} MB)`
                    : 'Disabled'}
                </span>
              </div>
              <button
                type="button"
                onClick={() => void handleToggleRedis()}
                className="rounded bg-blue-600 px-3 py-1 text-xs font-medium text-white hover:bg-blue-700"
              >
                {config?.redis_enabled ? 'Disable Redis Cache' : 'Enable Redis Cache'}
              </button>
            </div>

            <div className="grid grid-cols-2 gap-2 text-xs">
              <label className="flex items-center gap-1.5">
                <input
                  type="checkbox"
                  checked={disableXmlrpc}
                  onChange={(e) => setDisableXmlrpc(e.target.checked)}
                />
                Disable XML-RPC
              </label>
              <label className="flex items-center gap-1.5">
                <input
                  type="checkbox"
                  checked={disallowFileEdit}
                  onChange={(e) => setDisallowFileEdit(e.target.checked)}
                />
                Disallow File Edit
              </label>
              <label className="flex items-center gap-1.5">
                <input
                  type="checkbox"
                  checked={forceSslAdmin}
                  onChange={(e) => setForceSslAdmin(e.target.checked)}
                />
                Force SSL Admin
              </label>
              <label className="flex items-center gap-1.5">
                <input
                  type="checkbox"
                  checked={randomizePrefix}
                  onChange={(e) => setRandomizePrefix(e.target.checked)}
                />
                Randomize Table Prefix
              </label>
            </div>

            <div className="flex items-center justify-between">
              <span className="text-xs text-gray-500">
                Table Prefix: <code>{config?.table_prefix ?? 'wp_'}</code>
              </span>
              <button
                type="button"
                onClick={() => void handleApplyHardening()}
                className="rounded bg-gray-800 px-3 py-1.5 text-xs font-medium text-white hover:bg-gray-900 dark:bg-gray-600"
              >
                Apply Hardening
              </button>
            </div>
          </div>
        </div>
      )}
    </section>
  );
};

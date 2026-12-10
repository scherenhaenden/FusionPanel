import React, { FormEvent, useEffect, useState } from 'react';
import { api, DatabaseRecord, WebsiteRecord } from '../api';
import {
  FpmProfilerSnapshot,
  PhpFpmPoolRecord,
  PhpFpmRenderedConfig,
  PhpMyAdminAuditEntry,
  PhpMyAdminSessionRecord,
  PhpVersionInfo,
} from '../types/php_ext';

export const PhpSitePoolsPanel: React.FC<{ sites: WebsiteRecord[] }> = ({ sites }) => {
  const [versions, setVersions] = useState<PhpVersionInfo[]>([]);
  const [selectedExtVersion, setSelectedExtVersion] = useState('8.3');
  const [selectedExts, setSelectedExts] = useState<string[]>([]);

  const [selectedSiteId, setSelectedSiteId] = useState('');
  const [pool, setPool] = useState<PhpFpmPoolRecord | null>(null);
  const [rendered, setRendered] = useState<PhpFpmRenderedConfig | null>(null);
  const [profiler, setProfiler] = useState<FpmProfilerSnapshot | null>(null);

  const [phpVersion, setPhpVersion] = useState('8.3');
  const [pmMode, setPmMode] = useState<'dynamic' | 'static' | 'ondemand'>('dynamic');
  const [pmMaxChildren, setPmMaxChildren] = useState(12);
  const [memoryLimitMb, setMemoryLimitMb] = useState(256);
  const [maxExecSecs, setMaxExecSecs] = useState(60);
  const [uploadMaxMb, setUploadMaxMb] = useState(64);
  const [notice, setNotice] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);

  useEffect(() => {
    api
      .listPhpVersions()
      .then((list) => {
        setVersions(list);
        const current = list.find((v) => v.version === selectedExtVersion) || list[0];
        if (current) {
          setSelectedExtVersion(current.version);
          setSelectedExts(current.enabled_extensions);
        }
      })
      .catch(() => setVersions([]));
  }, []);

  useEffect(() => {
    if (!selectedSiteId && sites.length > 0) {
      setSelectedSiteId(sites[0].id);
    }
  }, [sites, selectedSiteId]);

  useEffect(() => {
    if (!selectedSiteId) return;
    setProfiler(null);
    api
      .getSitePhpPool(selectedSiteId)
      .then((res) => {
        setPool(res.pool);
        setRendered(res.rendered);
        if (res.pool) {
          setPhpVersion(res.pool.php_version);
          setPmMode(res.pool.pm_mode);
          setPmMaxChildren(res.pool.pm_max_children);
          setMemoryLimitMb(res.pool.memory_limit_mb);
          setMaxExecSecs(res.pool.max_execution_time_secs);
          setUploadMaxMb(res.pool.upload_max_filesize_mb);
        }
      })
      .catch(() => {
        setPool(null);
        setRendered(null);
      });
  }, [selectedSiteId]);

  const activeVersionInfo = versions.find((v) => v.version === selectedExtVersion);

  const handleVersionChange = (ver: string) => {
    setSelectedExtVersion(ver);
    const found = versions.find((v) => v.version === ver);
    if (found) setSelectedExts(found.enabled_extensions);
  };

  const toggleExtension = (ext: string) => {
    setSelectedExts((prev) =>
      prev.includes(ext) ? prev.filter((item) => item !== ext) : [...prev, ext],
    );
  };

  const handleSaveExtensions = async () => {
    setErr(null);
    setNotice(null);
    try {
      const updated = await api.updatePhpExtensions(selectedExtVersion, selectedExts);
      setVersions((prev) => prev.map((v) => (v.version === updated.version ? updated : v)));
      setNotice(`Saved extensions for PHP ${updated.version}.`);
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Failed to update PHP extensions.');
    }
  };

  const handleSavePool = async (e: FormEvent) => {
    e.preventDefault();
    if (!selectedSiteId) return;
    setErr(null);
    setNotice(null);
    try {
      const res = await api.upsertSitePhpPool(selectedSiteId, {
        php_version: phpVersion,
        pm_mode: pmMode,
        pm_max_children: pmMaxChildren,
        pm_start_servers: Math.min(2, pmMaxChildren),
        pm_min_spare_servers: 1,
        pm_max_spare_servers: Math.min(4, pmMaxChildren),
        memory_limit_mb: memoryLimitMb,
        max_execution_time_secs: maxExecSecs,
        upload_max_filesize_mb: uploadMaxMb,
      });
      setPool(res.pool);
      setRendered(res.rendered);
      setNotice(`Provisioned PHP ${phpVersion} FPM pool.`);
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Failed to save PHP-FPM pool.');
    }
  };

  const handleLoadProfiler = async () => {
    if (!selectedSiteId) return;
    setErr(null);
    try {
      setProfiler(await api.getSiteFpmProfiler(selectedSiteId));
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Failed to load FPM profiler.');
    }
  };

  return (
    <section className="mt-6 p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="text-lg font-semibold text-gray-900 dark:text-white">
          PHP Versions, FPM Pools &amp; Profiler
        </h2>
      </div>

      {err && <div className="text-xs text-red-600 dark:text-red-400">{err}</div>}
      {notice && <div className="text-xs text-green-600 dark:text-green-400">{notice}</div>}

      {/* PHP Versions & Extensions */}
      {versions.length > 0 && (
        <div className="p-3 rounded border border-gray-200 dark:border-gray-700 space-y-2">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span className="text-sm font-medium text-gray-800 dark:text-gray-200">
              PHP Extensions per Version
            </span>
            <div className="flex items-center gap-2">
              <select
                aria-label="Extension PHP Version"
                value={selectedExtVersion}
                onChange={(e) => handleVersionChange(e.target.value)}
                className="px-2 py-1 text-xs rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
              >
                {versions.map((v) => (
                  <option key={v.version} value={v.version}>
                    PHP {v.version} ({v.status})
                  </option>
                ))}
              </select>
              <button
                type="button"
                onClick={() => void handleSaveExtensions()}
                className="px-2.5 py-1 text-xs font-medium rounded bg-blue-600 text-white hover:bg-blue-700"
              >
                Save Extensions
              </button>
            </div>
          </div>
          <div className="flex flex-wrap gap-2">
            {(activeVersionInfo?.available_extensions || []).map((ext) => (
              <label key={ext} className="inline-flex items-center gap-1 text-xs text-gray-700 dark:text-gray-300">
                <input
                  type="checkbox"
                  checked={selectedExts.includes(ext)}
                  onChange={() => toggleExtension(ext)}
                />
                {ext}
              </label>
            ))}
          </div>
        </div>
      )}

      {/* Per-Site Isolated PHP-FPM Pool */}
      {sites.length > 0 && (
        <div className="space-y-3">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <select
              aria-label="PHP Pool Site"
              value={selectedSiteId}
              onChange={(e) => setSelectedSiteId(e.target.value)}
              className="px-2.5 py-1 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            >
              {sites.map((s) => (
                <option key={s.id} value={s.id}>
                  {s.domain} ({s.kind})
                </option>
              ))}
            </select>
            <button
              type="button"
              onClick={() => void handleLoadProfiler()}
              className="px-3 py-1 text-sm rounded bg-gray-100 hover:bg-gray-200 dark:bg-gray-700 dark:text-white"
            >
              Inspect FPM Profiler
            </button>
          </div>

          <form onSubmit={handleSavePool} className="grid grid-cols-2 sm:grid-cols-6 gap-2 items-end">
            <label className="text-xs text-gray-700 dark:text-gray-300">
              PHP Version
              <select
                value={phpVersion}
                onChange={(e) => setPhpVersion(e.target.value)}
                className="mt-1 w-full px-2 py-1 text-xs rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
              >
                {['8.1', '8.2', '8.3', '8.4'].map((v) => (
                  <option key={v} value={v}>
                    {v}
                  </option>
                ))}
              </select>
            </label>
            <label className="text-xs text-gray-700 dark:text-gray-300">
              PM Mode
              <select
                value={pmMode}
                onChange={(e) => setPmMode(e.target.value as 'dynamic' | 'static' | 'ondemand')}
                className="mt-1 w-full px-2 py-1 text-xs rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
              >
                <option value="dynamic">dynamic</option>
                <option value="static">static</option>
                <option value="ondemand">ondemand</option>
              </select>
            </label>
            <label className="text-xs text-gray-700 dark:text-gray-300">
              Max Children
              <input
                type="number"
                value={pmMaxChildren}
                onChange={(e) => setPmMaxChildren(Number(e.target.value))}
                className="mt-1 w-full px-2 py-1 text-xs rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
              />
            </label>
            <label className="text-xs text-gray-700 dark:text-gray-300">
              Memory (MB)
              <input
                type="number"
                value={memoryLimitMb}
                onChange={(e) => setMemoryLimitMb(Number(e.target.value))}
                className="mt-1 w-full px-2 py-1 text-xs rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
              />
            </label>
            <label className="text-xs text-gray-700 dark:text-gray-300">
              Max Exec (s)
              <input
                type="number"
                value={maxExecSecs}
                onChange={(e) => setMaxExecSecs(Number(e.target.value))}
                className="mt-1 w-full px-2 py-1 text-xs rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
              />
            </label>
            <button
              type="submit"
              className="px-3 py-1.5 text-xs font-medium rounded bg-blue-600 text-white hover:bg-blue-700"
            >
              Provision PHP Pool
            </button>
          </form>

          {pool && rendered && (
            <div className="grid grid-cols-1 md:grid-cols-2 gap-3 text-xs">
              <div>
                <div className="font-medium text-gray-700 dark:text-gray-300 mb-1">
                  Pool Config ({pool.pool_user} · {pool.socket_path})
                </div>
                <pre className="p-2 rounded bg-gray-50 dark:bg-gray-900 overflow-x-auto text-gray-800 dark:text-gray-200">
                  {rendered.fpm_pool_conf}
                </pre>
              </div>
              <div>
                <div className="font-medium text-gray-700 dark:text-gray-300 mb-1">
                  Nginx FastCGI Snippet
                </div>
                <pre className="p-2 rounded bg-gray-50 dark:bg-gray-900 overflow-x-auto text-gray-800 dark:text-gray-200">
                  {rendered.nginx_fastcgi_snippet}
                </pre>
              </div>
            </div>
          )}

          {profiler && (
            <div className="p-3 rounded bg-gray-50 dark:bg-gray-900 text-xs space-y-2">
              <div className="font-medium text-gray-800 dark:text-gray-200">
                FPM Profiler ({profiler.pool_name}) · Active: {profiler.active_processes} · Idle:{' '}
                {profiler.idle_processes} · Slow Requests: {profiler.slow_requests} · Memory/Worker:{' '}
                {profiler.memory_per_worker_mb} MB
              </div>
              {profiler.slow_log_entries.map((entry) => (
                <div key={entry.id} className="border-t border-gray-200 dark:border-gray-700 pt-1">
                  <div className="font-mono text-amber-700 dark:text-amber-300">
                    {entry.duration_ms}ms · {entry.script_filename}
                  </div>
                  <div className="font-mono text-gray-600 dark:text-gray-400">
                    {entry.trace.join(' | ')}
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>
      )}
    </section>
  );
};

export const ProtectedPhpMyAdminPanel: React.FC<{ databases: DatabaseRecord[] }> = ({ databases }) => {
  const mariaDbs = databases.filter((db) => db.engine === 'mariadb');
  const [selectedDbId, setSelectedDbId] = useState('');
  const [allowedCidr, setAllowedCidr] = useState('203.0.113.0/24');
  const [ttlMinutes, setTtlMinutes] = useState(15);
  const [sessions, setSessions] = useState<PhpMyAdminSessionRecord[]>([]);
  const [auditLogs, setAuditLogs] = useState<PhpMyAdminAuditEntry[]>([]);
  const [launchToken, setLaunchToken] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);

  const loadSessions = () => {
    api
      .listPhpMyAdminSessions()
      .then((res) => {
        setSessions(res.sessions);
        setAuditLogs(res.audit_logs);
      })
      .catch(() => {
        setSessions([]);
        setAuditLogs([]);
      });
  };

  useEffect(() => {
    if (!selectedDbId && mariaDbs.length > 0) {
      setSelectedDbId(mariaDbs[0].id);
    }
    loadSessions();
  }, [databases]);

  if (mariaDbs.length === 0) return null;

  const handleCreateSession = async (e: FormEvent) => {
    e.preventDefault();
    if (!selectedDbId) return;
    setErr(null);
    setLaunchToken(null);
    try {
      const res = await api.createPhpMyAdminSession(selectedDbId, {
        allowed_cidr: allowedCidr,
        ttl_minutes: ttlMinutes,
      });
      setLaunchToken(res.launch_token);
      loadSessions();
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Failed to create phpMyAdmin session.');
    }
  };

  const handleRevoke = async (sessionId: string) => {
    setErr(null);
    try {
      await api.revokePhpMyAdminSession(sessionId);
      loadSessions();
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Failed to revoke session.');
    }
  };

  return (
    <section className="mt-6 p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
      <h2 className="text-lg font-semibold text-gray-900 dark:text-white">
        Protected phpMyAdmin Access
      </h2>

      {err && <div className="text-xs text-red-600 dark:text-red-400">{err}</div>}

      {launchToken && (
        <div className="p-2.5 rounded border border-amber-300 bg-amber-50 dark:bg-amber-950 text-xs text-amber-900 dark:text-amber-200">
          One-time Launch Token (shown once): <code className="font-mono font-bold">{launchToken}</code>
        </div>
      )}

      <form onSubmit={handleCreateSession} className="flex flex-wrap gap-2 items-end">
        <select
          aria-label="phpMyAdmin Database"
          value={selectedDbId}
          onChange={(e) => setSelectedDbId(e.target.value)}
          className="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        >
          {mariaDbs.map((db) => (
            <option key={db.id} value={db.id}>
              {db.name} ({db.engine})
            </option>
          ))}
        </select>
        <input
          type="text"
          aria-label="Allowed CIDR"
          value={allowedCidr}
          onChange={(e) => setAllowedCidr(e.target.value)}
          placeholder="203.0.113.0/24"
          className="px-2.5 py-1.5 text-sm font-mono rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
        <input
          type="number"
          aria-label="TTL Minutes"
          value={ttlMinutes}
          onChange={(e) => setTtlMinutes(Number(e.target.value))}
          min={1}
          max={240}
          className="w-24 px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
        <button
          type="submit"
          className="px-3 py-1.5 text-sm font-medium rounded bg-blue-600 text-white hover:bg-blue-700"
        >
          Create Session
        </button>
      </form>

      {sessions.length > 0 && (
        <ul className="divide-y divide-gray-200 dark:divide-gray-700 text-xs">
          {sessions.map((s) => (
            <li key={s.id} className="py-2 flex flex-wrap items-center justify-between gap-2">
              <span className="text-gray-800 dark:text-gray-200">
                <strong>{s.database_name}</strong> · {s.allowed_cidr} · {s.status} · {s.token_hint}
              </span>
              {s.status === 'active' && (
                <button
                  type="button"
                  onClick={() => void handleRevoke(s.id)}
                  className="px-2 py-1 rounded bg-red-600 text-white hover:bg-red-700"
                >
                  Revoke
                </button>
              )}
            </li>
          ))}
        </ul>
      )}

      {auditLogs.length > 0 && (
        <div className="text-xs text-gray-600 dark:text-gray-400">
          Recent Audit Events: {auditLogs.slice(0, 3).map((a) => `${a.action} (${a.detail})`).join(' · ')}
        </div>
      )}
    </section>
  );
};

<script lang="ts">
  import { onMount } from 'svelte';
  import { t } from '$lib/localization';
  import { api, type DatabaseRecord, type WebsiteRecord } from '$lib/api';
  import type {
    FpmProfilerSnapshot,
    PhpFpmPoolRecord,
    PhpFpmRenderedConfig,
    PhpMyAdminAuditEntry,
    PhpMyAdminSessionRecord,
    PhpVersionInfo,
  } from '$lib/types/php_ext';

  interface Props {
    panel?: 'php' | 'phpmyadmin' | 'all';
    sites?: WebsiteRecord[];
    databases?: DatabaseRecord[];
  }

  let { panel = 'all', sites = [], databases = [] }: Props = $props();

  // PhpSitePoolsPanel state
  let versions = $state<PhpVersionInfo[]>([]);
  let selectedExtVersion = $state('8.3');
  let selectedExts = $state<string[]>([]);

  let selectedSiteId = $state('');
  let pool = $state<PhpFpmPoolRecord | null>(null);
  let rendered = $state<PhpFpmRenderedConfig | null>(null);
  let profiler = $state<FpmProfilerSnapshot | null>(null);

  let phpVersion = $state('8.3');
  let pmMode = $state<'dynamic' | 'static' | 'ondemand'>('dynamic');
  let pmMaxChildren = $state(12);
  let memoryLimitMb = $state(256);
  let maxExecSecs = $state(60);
  let uploadMaxMb = $state(64);
  let phpNotice = $state<string | null>(null);
  let phpErr = $state<string | null>(null);

  let activeVersionInfo = $derived(versions.find((v) => v.version === selectedExtVersion));

  onMount(() => {
    if (panel === 'php' || panel === 'all') {
      api
        .listPhpVersions()
        .then((list) => {
          versions = list;
          const current = list.find((v) => v.version === selectedExtVersion) || list[0];
          if (current) {
            selectedExtVersion = current.version;
            selectedExts = current.enabled_extensions;
          }
        })
        .catch(() => {
          versions = [];
        });
    }
  });

  $effect(() => {
    if (!selectedSiteId && sites.length > 0) {
      selectedSiteId = sites[0].id;
    }
  });

  $effect(() => {
    const siteId = selectedSiteId;
    if (!siteId) return;
    profiler = null;
    api
      .getSitePhpPool(siteId)
      .then((res) => {
        pool = res.pool;
        rendered = res.rendered;
        if (res.pool) {
          phpVersion = res.pool.php_version;
          pmMode = res.pool.pm_mode;
          pmMaxChildren = res.pool.pm_max_children;
          memoryLimitMb = res.pool.memory_limit_mb;
          maxExecSecs = res.pool.max_execution_time_secs;
          uploadMaxMb = res.pool.upload_max_filesize_mb;
        }
      })
      .catch(() => {
        pool = null;
        rendered = null;
      });
  });

  function handleVersionChange(ver: string) {
    selectedExtVersion = ver;
    const found = versions.find((v) => v.version === ver);
    if (found) selectedExts = found.enabled_extensions;
  }

  function toggleExtension(ext: string) {
    selectedExts = selectedExts.includes(ext)
      ? selectedExts.filter((item) => item !== ext)
      : [...selectedExts, ext];
  }

  async function handleSaveExtensions() {
    phpErr = null;
    phpNotice = null;
    try {
      const updated = await api.updatePhpExtensions(selectedExtVersion, selectedExts);
      versions = versions.map((v) => (v.version === updated.version ? updated : v));
      phpNotice = `Saved extensions for PHP ${updated.version}.`;
    } catch (e) {
      phpErr = e instanceof Error ? e.message : 'Failed to update PHP extensions.';
    }
  }

  async function handleSavePool(e: SubmitEvent) {
    e.preventDefault();
    if (!selectedSiteId) return;
    phpErr = null;
    phpNotice = null;
    try {
      const res = await api.upsertSitePhpPool(selectedSiteId, {
        php_version: phpVersion,
        pm_mode: pmMode,
        pm_max_children: Number(pmMaxChildren),
        pm_start_servers: Math.min(2, Number(pmMaxChildren)),
        pm_min_spare_servers: 1,
        pm_max_spare_servers: Math.min(4, Number(pmMaxChildren)),
        memory_limit_mb: Number(memoryLimitMb),
        max_execution_time_secs: Number(maxExecSecs),
        upload_max_filesize_mb: Number(uploadMaxMb),
      });
      pool = res.pool;
      rendered = res.rendered;
      phpNotice = `Provisioned PHP ${phpVersion} FPM pool.`;
    } catch (e) {
      phpErr = e instanceof Error ? e.message : 'Failed to save PHP-FPM pool.';
    }
  }

  async function handleLoadProfiler() {
    if (!selectedSiteId) return;
    phpErr = null;
    try {
      profiler = await api.getSiteFpmProfiler(selectedSiteId);
    } catch (e) {
      phpErr = e instanceof Error ? e.message : 'Failed to load FPM profiler.';
    }
  }

  // ProtectedPhpMyAdminPanel state
  let mariaDbs = $derived(databases.filter((db) => db.engine === 'mariadb'));
  let selectedDbId = $state('');
  let allowedCidr = $state('203.0.113.0/24');
  let ttlMinutes = $state(15);
  let pmaSessions = $state<PhpMyAdminSessionRecord[]>([]);
  let auditLogs = $state<PhpMyAdminAuditEntry[]>([]);
  let launchToken = $state<string | null>(null);
  let pmaErr = $state<string | null>(null);

  function loadSessions() {
    api
      .listPhpMyAdminSessions()
      .then((res) => {
        pmaSessions = res.sessions;
        auditLogs = res.audit_logs;
      })
      .catch(() => {
        pmaSessions = [];
        auditLogs = [];
      });
  }

  $effect(() => {
    void databases;
    if (!selectedDbId && mariaDbs.length > 0) {
      selectedDbId = mariaDbs[0].id;
    }
    if (panel === 'phpmyadmin' || panel === 'all') {
      loadSessions();
    }
  });

  async function handleCreateSession(e: SubmitEvent) {
    e.preventDefault();
    if (!selectedDbId) return;
    pmaErr = null;
    launchToken = null;
    try {
      const res = await api.createPhpMyAdminSession(selectedDbId, {
        allowed_cidr: allowedCidr,
        ttl_minutes: Number(ttlMinutes),
      });
      launchToken = res.launch_token;
      loadSessions();
    } catch (e) {
      pmaErr = e instanceof Error ? e.message : 'Failed to create phpMyAdmin session.';
    }
  }

  async function handleRevoke(sessionId: string) {
    pmaErr = null;
    try {
      await api.revokePhpMyAdminSession(sessionId);
      loadSessions();
    } catch (e) {
      pmaErr = e instanceof Error ? e.message : 'Failed to revoke session.';
    }
  }
</script>

{#if panel === 'php' || panel === 'all'}
  <section class="mt-6 p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-4">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h2 class="text-lg font-semibold text-gray-900 dark:text-white">
        PHP Versions, FPM Pools &amp; Profiler
      </h2>
    </div>

    {#if phpErr}
      <div class="text-xs text-red-600 dark:text-red-400">{phpErr}</div>
    {/if}
    {#if phpNotice}
      <div class="text-xs text-green-600 dark:text-green-400">{phpNotice}</div>
    {/if}

    {#if versions.length > 0}
      <div class="p-3 rounded border border-gray-200 dark:border-gray-700 space-y-2">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <span class="text-sm font-medium text-gray-800 dark:text-gray-200">
            PHP Extensions per Version
          </span>
          <div class="flex items-center gap-2">
            <select
              aria-label="Extension PHP Version"
              value={selectedExtVersion}
              onchange={(e) => handleVersionChange((e.currentTarget as HTMLSelectElement).value)}
              class="px-2 py-1 text-xs rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            >
              {#each versions as v (v.version)}
                <option value={v.version}>
                  PHP {v.version} ({v.status})
                </option>
              {/each}
            </select>
            <button
              type="button"
              onclick={() => void handleSaveExtensions()}
              class="px-2.5 py-1 text-xs font-medium rounded bg-blue-600 text-white hover:bg-blue-700"
            >
              Save Extensions
            </button>
          </div>
        </div>
        <div class="flex flex-wrap gap-2">
          {#each activeVersionInfo?.available_extensions || [] as ext (ext)}
            <label class="inline-flex items-center gap-1 text-xs text-gray-700 dark:text-gray-300">
              <input
                type="checkbox"
                checked={selectedExts.includes(ext)}
                onchange={() => toggleExtension(ext)}
              />
              {ext}
            </label>
          {/each}
        </div>
      </div>
    {/if}

    {#if sites.length > 0}
      <div class="space-y-3">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <select
            aria-label="PHP Pool Site"
            bind:value={selectedSiteId}
            class="px-2.5 py-1 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          >
            {#each sites as s (s.id)}
              <option value={s.id}>
                {s.domain} ({s.kind})
              </option>
            {/each}
          </select>
          <button
            type="button"
            onclick={() => void handleLoadProfiler()}
            class="px-3 py-1 text-sm rounded bg-gray-100 hover:bg-gray-200 dark:bg-gray-700 dark:text-white"
          >
            Inspect FPM Profiler
          </button>
        </div>

        <form onsubmit={handleSavePool} class="grid grid-cols-2 sm:grid-cols-6 gap-2 items-end">
          <label class="text-xs text-gray-700 dark:text-gray-300">
            PHP Version
            <select
              bind:value={phpVersion}
              class="mt-1 w-full px-2 py-1 text-xs rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            >
              {#each ['8.1', '8.2', '8.3', '8.4'] as v (v)}
                <option value={v}>{v}</option>
              {/each}
            </select>
          </label>
          <label class="text-xs text-gray-700 dark:text-gray-300">
            PM Mode
            <select
              bind:value={pmMode}
              class="mt-1 w-full px-2 py-1 text-xs rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            >
              <option value="dynamic">dynamic</option>
              <option value="static">static</option>
              <option value="ondemand">ondemand</option>
            </select>
          </label>
          <label class="text-xs text-gray-700 dark:text-gray-300">
            Max Children
            <input
              type="number"
              bind:value={pmMaxChildren}
              class="mt-1 w-full px-2 py-1 text-xs rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            />
          </label>
          <label class="text-xs text-gray-700 dark:text-gray-300">
            Memory (MB)
            <input
              type="number"
              bind:value={memoryLimitMb}
              class="mt-1 w-full px-2 py-1 text-xs rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            />
          </label>
          <label class="text-xs text-gray-700 dark:text-gray-300">
            Max Exec (s)
            <input
              type="number"
              bind:value={maxExecSecs}
              class="mt-1 w-full px-2 py-1 text-xs rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            />
          </label>
          <button
            type="submit"
            class="px-3 py-1.5 text-xs font-medium rounded brand-button text-white"
          >
            Provision PHP Pool
          </button>
        </form>

        {#if pool && rendered}
          <div class="grid grid-cols-1 md:grid-cols-2 gap-3 text-xs">
            <div>
              <div class="font-medium text-gray-700 dark:text-gray-300 mb-1">
                Pool Config ({pool.pool_user} · {pool.socket_path})
              </div>
              <pre class="p-2 rounded bg-gray-50 dark:bg-gray-900 overflow-x-auto text-gray-800 dark:text-gray-200">{rendered.fpm_pool_conf}</pre>
            </div>
            <div>
              <div class="font-medium text-gray-700 dark:text-gray-300 mb-1">
                Nginx FastCGI Snippet
              </div>
              <pre class="p-2 rounded bg-gray-50 dark:bg-gray-900 overflow-x-auto text-gray-800 dark:text-gray-200">{rendered.nginx_fastcgi_snippet}</pre>
            </div>
          </div>
        {/if}

        {#if profiler}
          <div class="p-3 rounded bg-gray-50 dark:bg-gray-900 text-xs space-y-2">
            <div class="font-medium text-gray-800 dark:text-gray-200">
              FPM Profiler ({profiler.pool_name}) · Active: {profiler.active_processes} · Idle: {profiler.idle_processes} · Slow Requests: {profiler.slow_requests} · Memory/Worker: {profiler.memory_per_worker_mb} MB
            </div>
            {#each profiler.slow_log_entries as entry (entry.id)}
              <div class="border-t border-gray-200 dark:border-gray-700 pt-1">
                <div class="font-mono text-amber-700 dark:text-amber-300">
                  {entry.duration_ms}ms · {entry.script_filename}
                </div>
                <div class="font-mono text-gray-600 dark:text-gray-400">
                  {entry.trace.join(' | ')}
                </div>
              </div>
            {/each}
          </div>
        {/if}
      </div>
    {/if}
  </section>
{/if}

{#if (panel === 'phpmyadmin' || panel === 'all') && mariaDbs.length > 0}
  <section class="mt-6 p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
    <h2 class="text-lg font-semibold text-gray-900 dark:text-white">
      Protected phpMyAdmin Access
    </h2>

    {#if pmaErr}
      <div class="text-xs text-red-600 dark:text-red-400">{pmaErr}</div>
    {/if}

    {#if launchToken}
      <div class="p-2.5 rounded border border-amber-300 bg-amber-50 dark:bg-amber-950 text-xs text-amber-900 dark:text-amber-200">
        One-time Launch Token (shown once): <code class="font-mono font-bold">{launchToken}</code>
      </div>
    {/if}

    <form onsubmit={handleCreateSession} class="flex flex-wrap gap-2 items-end">
      <select
        aria-label="phpMyAdmin Database"
        bind:value={selectedDbId}
        class="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      >
        {#each mariaDbs as db (db.id)}
          <option value={db.id}>
            {db.name} ({db.engine})
          </option>
        {/each}
      </select>
      <input
        type="text"
        aria-label="Allowed CIDR"
        bind:value={allowedCidr}
        placeholder="203.0.113.0/24"
        class="px-2.5 py-1.5 text-sm font-mono rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      />
      <input
        type="number"
        aria-label="TTL Minutes"
        bind:value={ttlMinutes}
        min={1}
        max={240}
        class="w-24 px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      />
      <button
        type="submit"
        class="px-3 py-1.5 text-sm font-medium rounded brand-button text-white"
      >
        Create Session
      </button>
    </form>

    {#if pmaSessions.length > 0}
      <ul class="divide-y divide-gray-200 dark:divide-gray-700 text-xs">
        {#each pmaSessions as s (s.id)}
          <li class="py-2 flex flex-wrap items-center justify-between gap-2">
            <span class="text-gray-800 dark:text-gray-200">
              <strong>{s.database_name}</strong> · {s.allowed_cidr} · {s.status} · {s.token_hint}
            </span>
            {#if s.status === 'active'}
              <button
                type="button"
                onclick={() => void handleRevoke(s.id)}
                class="px-2 py-1 rounded bg-red-600 text-white hover:bg-red-700"
              >
                {t('Revoke')}
              </button>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}

    {#if auditLogs.length > 0}
      <div class="text-xs text-gray-600 dark:text-gray-400">
        Recent Audit Events: {auditLogs.slice(0, 3).map((a) => `${a.action} (${a.detail})`).join(' · ')}
      </div>
    {/if}
  </section>
{/if}

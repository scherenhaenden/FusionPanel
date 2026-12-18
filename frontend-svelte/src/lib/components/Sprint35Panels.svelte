<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from '$lib/api';
  import type { WordPressInstanceRecord } from '$lib/types/wordpress';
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
  } from '$lib/types/wp_fleet_ext';

  interface Props {
    instances?: WordPressInstanceRecord[];
    onReload?: () => Promise<void> | void;
  }

  let { instances = [], onReload }: Props = $props();

  let fleet = $state<WpFleetSummary | null>(null);
  let selectedId = $state<string>('');
  let extensions = $state<WpExtensionRecord[]>([]);
  let clones = $state<WpStagingCloneRecord[]>([]);
  let scans = $state<WpCveScanRecord[]>([]);
  let config = $state<WpInstanceConfigRecord | null>(null);
  let lastRun = $state<WpAutoUpdateRunRecord | null>(null);
  let lastRewrite = $state<WpUrlRewriteRecord | null>(null);
  let lastRepair = $state<WpChecksumRepairRecord | null>(null);
  let statusMsg = $state<string | null>(null);
  let errMsg = $state<string | null>(null);

  // Add extension form
  let extKind = $state<WpExtensionKind>('plugin');
  let extSlug = $state('');
  let extName = $state('');
  let extVersion = $state('1.0.0');
  let extLatest = $state('1.1.0');
  let extAutoUpdate = $state(true);
  let fatalSlug = $state('');

  // Staging & URL rewrite
  let stagingDomain = $state('');
  let pushFiles = $state(true);
  let pushDb = $state(false);
  let pushPlugins = $state(true);
  let oldUrl = $state('');
  let newUrl = $state('');

  // Checksum repair
  let corruptedFilesInput = $state('wp-includes/version.php, wp-login.php');

  // Hardening
  let disableXmlrpc = $state(false);
  let disallowFileEdit = $state(false);
  let forceSslAdmin = $state(false);
  let randomizePrefix = $state(false);

  async function loadFleet() {
    try {
      if (typeof api.getWordPressFleet !== 'function') return;
      fleet = await api.getWordPressFleet();
    } catch {
      // ignore initial unauthenticated errors
    }
  }

  async function loadInstanceDetails(instanceId: string) {
    if (!instanceId) return;
    try {
      if (typeof api.listWordPressExtensions !== 'function') return;
      const [exts, stg, cves, cfg] = await Promise.all([
        api.listWordPressExtensions(instanceId),
        api.listWordPressStagingClones(instanceId),
        api.listWordPressCveScans(instanceId),
        api.getWordPressConfig(instanceId),
      ]);
      extensions = exts;
      clones = stg;
      scans = cves;
      config = cfg;
      disableXmlrpc = cfg.disable_xmlrpc;
      disallowFileEdit = cfg.disallow_file_edit;
      forceSslAdmin = cfg.force_ssl_admin;
      randomizePrefix = cfg.table_prefix_randomized;
    } catch {
      // ignore
    }
  }

  onMount(() => {
    void loadFleet();
  });

  $effect(() => {
    const _len = instances.length;
    if (_len > 0) {
      void loadFleet();
    }
  });

  $effect(() => {
    if (!selectedId && instances.length > 0) {
      selectedId = instances[0].instance_id;
      oldUrl = `https://${instances[0].domain}`;
    }
  });

  $effect(() => {
    if (selectedId) {
      void loadInstanceDetails(selectedId);
    }
  });

  async function refreshAll() {
    await loadFleet();
    if (selectedId) {
      await loadInstanceDetails(selectedId);
    }
    if (onReload) {
      await onReload();
    }
  }

  async function handleAddExtension(e: SubmitEvent) {
    e.preventDefault();
    if (!selectedId) return;
    errMsg = null;
    statusMsg = null;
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
      extSlug = '';
      extName = '';
      statusMsg = 'Extension saved.';
      await refreshAll();
    } catch (err) {
      errMsg = err instanceof Error ? err.message : 'Failed to save extension.';
    }
  }

  async function handleToggleExtension(
    ext: WpExtensionRecord,
    patch: { active?: boolean; auto_update?: boolean },
  ) {
    if (!selectedId) return;
    errMsg = null;
    try {
      await api.toggleWordPressExtension(selectedId, ext.id, patch);
      await refreshAll();
    } catch (err) {
      errMsg = err instanceof Error ? err.message : 'Failed to toggle extension.';
    }
  }

  async function handleSafeAutoUpdate() {
    if (!selectedId) return;
    errMsg = null;
    statusMsg = null;
    try {
      const res = await api.runWordPressAutoUpdate(selectedId, fatalSlug.trim() || undefined);
      lastRun = res.run;
      extensions = res.extensions;
      if (res.run.rolled_back) {
        errMsg = res.run.detail;
      } else {
        statusMsg = res.run.detail;
      }
      await loadFleet();
    } catch (err) {
      errMsg = err instanceof Error ? err.message : 'Auto-update failed.';
    }
  }

  async function handleCreateStaging() {
    if (!selectedId) return;
    errMsg = null;
    statusMsg = null;
    try {
      const clone = await api.createWordPressStagingClone(
        selectedId,
        stagingDomain.trim() || undefined,
      );
      stagingDomain = '';
      statusMsg = `Staging clone created: ${clone.staging_domain}`;
      await refreshAll();
    } catch (err) {
      errMsg = err instanceof Error ? err.message : 'Staging clone failed.';
    }
  }

  async function handlePushStaging(cloneId: string) {
    if (!selectedId) return;
    errMsg = null;
    statusMsg = null;
    try {
      const pushed = await api.pushWordPressStagingToProd(selectedId, cloneId, {
        push_files: pushFiles,
        push_db: pushDb,
        push_plugins: pushPlugins,
      });
      statusMsg = `Selective push completed for ${pushed.staging_domain} (files=${pushed.last_push_files}, db=${pushed.last_push_db}, plugins=${pushed.last_push_plugins}).`;
      await refreshAll();
    } catch (err) {
      errMsg = err instanceof Error ? err.message : 'Staging push failed.';
    }
  }

  async function handleUrlRewrite(e: SubmitEvent) {
    e.preventDefault();
    if (!selectedId) return;
    errMsg = null;
    statusMsg = null;
    try {
      const res = await api.urlRewriteWordPressRestore(selectedId, {
        old_url: oldUrl,
        new_url: newUrl,
      });
      lastRewrite = res.rewrite;
      statusMsg = `URL rewrite complete: replaced ${res.rewrite.replaced_count} occurrences (${res.rewrite.old_url} -> ${res.rewrite.new_url}).`;
      await refreshAll();
    } catch (err) {
      errMsg = err instanceof Error ? err.message : 'URL rewrite failed.';
    }
  }

  async function handleRunCveScan() {
    if (!selectedId) return;
    errMsg = null;
    statusMsg = null;
    try {
      const scan = await api.runWordPressCveScan(selectedId);
      statusMsg = `CVE scan finished: risk=${scan.risk_level}, findings=${scan.findings.length}.`;
      await refreshAll();
    } catch (err) {
      errMsg = err instanceof Error ? err.message : 'CVE scan failed.';
    }
  }

  async function handleChecksumRepair() {
    if (!selectedId) return;
    errMsg = null;
    statusMsg = null;
    try {
      const files = corruptedFilesInput
        .split(',')
        .map((s) => s.trim())
        .filter(Boolean);
      const repair = await api.verifyAndRepairWordPressChecksums(selectedId, {
        mismatched_files: files,
        repair: true,
      });
      lastRepair = repair;
      statusMsg = `Checksum check: ${repair.status} (${repair.repaired_files.length} file(s) repaired).`;
    } catch (err) {
      errMsg = err instanceof Error ? err.message : 'Checksum repair failed.';
    }
  }

  async function handleToggleRedis() {
    if (!selectedId || !config) return;
    errMsg = null;
    statusMsg = null;
    try {
      const next = await api.toggleWordPressRedisCache(selectedId, !config.redis_enabled);
      config = next;
      statusMsg = next.redis_enabled
        ? `Redis Object Cache enabled (${next.redis_hit_rate_pct}% hit rate).`
        : 'Redis Object Cache disabled.';
      await loadFleet();
    } catch (err) {
      errMsg = err instanceof Error ? err.message : 'Redis toggle failed.';
    }
  }

  async function handleApplyHardening() {
    if (!selectedId) return;
    errMsg = null;
    statusMsg = null;
    try {
      const next = await api.applyWordPressHardening(selectedId, {
        disable_xmlrpc: disableXmlrpc,
        disallow_file_edit: disallowFileEdit,
        force_ssl_admin: forceSslAdmin,
        table_prefix_randomized: randomizePrefix,
      });
      config = next;
      statusMsg = `WP hardening applied (table prefix: ${next.table_prefix}).`;
      await loadFleet();
    } catch (err) {
      errMsg = err instanceof Error ? err.message : 'Hardening update failed.';
    }
  }

  let latestScan = $derived(scans[0] ?? null);
</script>

<section
  data-testid="wp-fleet-ops-panel"
  class="space-y-6 rounded-lg border border-gray-200 bg-white p-5 shadow-sm dark:border-gray-700 dark:bg-gray-800"
>
  <div class="flex flex-wrap items-center justify-between gap-3">
    <div>
      <h2 class="text-lg font-semibold text-gray-900 dark:text-white">
        WordPress Fleet Operations, Staging Push &amp; Diagnostics
      </h2>
      <p class="text-xs text-gray-500 dark:text-gray-400">
        Multi-site fleet overview, safe auto-updates with plugin isolation, staging push,
        URL-rewriting restore, CVE advisories, core checksum repair, Redis cache &amp; hardening.
      </p>
    </div>
    {#if instances.length > 0}
      <select
        aria-label="Target WordPress Instance"
        value={selectedId}
        onchange={(e) => {
          const val = e.currentTarget.value;
          selectedId = val;
          const found = instances.find((i) => i.instance_id === val);
          if (found) oldUrl = `https://${found.domain}`;
        }}
        class="rounded-lg border border-gray-300 p-2 text-xs dark:border-gray-600 dark:bg-gray-700 dark:text-white"
      >
        {#each instances as i (i.instance_id)}
          <option value={i.instance_id}>
            {i.domain} (v{i.runtime_version})
          </option>
        {/each}
      </select>
    {/if}
  </div>

  {#if statusMsg}
    <div
      role="status"
      class="rounded-lg border border-green-200 bg-green-50 p-3 text-xs text-green-800 dark:border-green-800 dark:bg-green-950 dark:text-green-200"
    >
      {statusMsg}
    </div>
  {/if}
  {#if errMsg}
    <div
      role="alert"
      class="rounded-lg border border-red-200 bg-red-50 p-3 text-xs text-red-700 dark:border-red-800 dark:bg-red-950 dark:text-red-300"
    >
      {errMsg}
    </div>
  {/if}

  <!-- Multi-Site Fleet Summary -->
  {#if fleet}
    <div data-testid="wp-fleet-summary" class="space-y-3">
      <div class="grid grid-cols-2 gap-2 md:grid-cols-4">
        <div class="rounded border border-gray-200 p-2 text-xs dark:border-gray-700">
          <div class="text-gray-500">Total Sites</div>
          <div class="text-base font-bold">{fleet.total_sites}</div>
        </div>
        <div class="rounded border border-gray-200 p-2 text-xs dark:border-gray-700">
          <div class="text-gray-500">Outdated / Isolated</div>
          <div class="text-base font-bold">
            {fleet.outdated_extensions_count} / {fleet.isolated_extensions_count}
          </div>
        </div>
        <div class="rounded border border-gray-200 p-2 text-xs dark:border-gray-700">
          <div class="text-gray-500">Vulnerable Sites</div>
          <div class="text-base font-bold">{fleet.vulnerable_sites_count}</div>
        </div>
        <div class="rounded border border-gray-200 p-2 text-xs dark:border-gray-700">
          <div class="text-gray-500">Redis / Hardened</div>
          <div class="text-base font-bold">
            {fleet.redis_enabled_count} / {fleet.hardened_sites_count}
          </div>
        </div>
      </div>

      {#if fleet.sites.length > 0}
        <div class="overflow-x-auto">
          <table class="w-full text-left text-xs">
            <thead>
              <tr class="border-b border-gray-200 text-gray-500 dark:border-gray-700">
                <th class="py-1.5 pr-3">Domain</th>
                <th class="py-1.5 pr-3">Core</th>
                <th class="py-1.5 pr-3">Plugins (Outdated/Isolated)</th>
                <th class="py-1.5 pr-3">CVE Risk</th>
                <th class="py-1.5 pr-3">Redis</th>
                <th class="py-1.5 pr-3">Hardened</th>
                <th class="py-1.5">Staging</th>
              </tr>
            </thead>
            <tbody>
              {#each fleet.sites as s (s.instance_id)}
                <tr class="border-b border-gray-100 dark:border-gray-800">
                  <td class="py-1.5 pr-3 font-medium">{s.domain}</td>
                  <td class="py-1.5 pr-3">v{s.runtime_version}</td>
                  <td class="py-1.5 pr-3">
                    {s.plugin_count} ({s.outdated_count}/{s.isolated_count})
                  </td>
                  <td class="py-1.5 pr-3">
                    {s.cve_risk_level} ({s.cve_count})
                  </td>
                  <td class="py-1.5 pr-3">{s.redis_enabled ? 'On' : 'Off'}</td>
                  <td class="py-1.5 pr-3">{s.hardened ? 'Yes' : 'No'}</td>
                  <td class="py-1.5">{s.staging_count}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      {/if}
    </div>
  {/if}

  {#if selectedId}
    <div class="grid grid-cols-1 gap-4 lg:grid-cols-2">
      <!-- Plugins & Safe Auto-Update -->
      <div class="space-y-3 rounded-lg border border-gray-200 p-4 dark:border-gray-700">
        <h3 class="text-sm font-semibold">Plugins, Themes &amp; Safe Auto-Updates</h3>
        <form onsubmit={handleAddExtension} class="grid grid-cols-2 gap-2">
          <select
            aria-label="Extension Kind"
            bind:value={extKind}
            class="rounded border border-gray-300 p-1.5 text-xs dark:border-gray-600 dark:bg-gray-700"
          >
            <option value="plugin">Plugin</option>
            <option value="theme">Theme</option>
          </select>
          <input
            aria-label="Extension Slug"
            placeholder="slug (e.g. woocommerce)"
            bind:value={extSlug}
            required
            class="rounded border border-gray-300 p-1.5 text-xs dark:border-gray-600 dark:bg-gray-700"
          />
          <input
            aria-label="Extension Name"
            placeholder="Display Name"
            bind:value={extName}
            class="rounded border border-gray-300 p-1.5 text-xs dark:border-gray-600 dark:bg-gray-700"
          />
          <div class="flex gap-1">
            <input
              aria-label="Current Version"
              placeholder="1.0.0"
              bind:value={extVersion}
              class="w-1/2 rounded border border-gray-300 p-1.5 text-xs dark:border-gray-600 dark:bg-gray-700"
            />
            <input
              aria-label="Latest Version"
              placeholder="1.1.0"
              bind:value={extLatest}
              class="w-1/2 rounded border border-gray-300 p-1.5 text-xs dark:border-gray-600 dark:bg-gray-700"
            />
          </div>
          <label class="flex items-center gap-1.5 text-xs">
            <input type="checkbox" bind:checked={extAutoUpdate} />
            Auto-update
          </label>
          <button
            type="submit"
            class="rounded brand-button px-3 py-1.5 text-xs font-medium text-white"
          >
            Add / Update Extension
          </button>
        </form>

        <div class="flex flex-wrap items-center gap-2 border-t border-gray-100 pt-2 dark:border-gray-700">
          <input
            aria-label="Inject Fatal Plugin Slug"
            placeholder="Optional fatal slug test"
            bind:value={fatalSlug}
            class="rounded border border-gray-300 p-1.5 text-xs dark:border-gray-600 dark:bg-gray-700"
          />
          <button
            type="button"
            onclick={() => void handleSafeAutoUpdate()}
            class="rounded bg-amber-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-amber-700"
          >
            Run Safe Auto-Update
          </button>
        </div>

        {#if lastRun}
          <div class="rounded bg-gray-50 p-2 text-xs dark:bg-gray-900">
            Run: <span class="font-semibold">{lastRun.status}</span> (HTTP
            {lastRun.health_check_status}) &mdash; {lastRun.detail}
          </div>
        {/if}

        <div class="space-y-1.5">
          {#each extensions as ext (ext.id)}
            <div class="flex flex-wrap items-center justify-between gap-2 rounded border border-gray-100 p-2 text-xs dark:border-gray-700">
              <div>
                <span class="font-semibold">{ext.slug}</span> ({ext.kind}) v{ext.version}
                {#if ext.version !== ext.latest_version}
                  <span class="text-amber-600">&rarr; v{ext.latest_version}</span>
                {/if}
                {#if ext.isolated_on_failure}
                  <span class="ml-2 rounded bg-red-100 px-1.5 py-0.5 text-[10px] font-semibold text-red-700">
                    ISOLATED
                  </span>
                {/if}
              </div>
              <div class="flex gap-1.5">
                <button
                  type="button"
                  onclick={() => void handleToggleExtension(ext, { active: !ext.active })}
                  class="rounded border border-gray-300 px-2 py-0.5 text-[11px] dark:border-gray-600"
                >
                  {ext.active ? 'Deactivate' : 'Activate'}
                </button>
                <button
                  type="button"
                  onclick={() => void handleToggleExtension(ext, { auto_update: !ext.auto_update })}
                  class="rounded border border-gray-300 px-2 py-0.5 text-[11px] dark:border-gray-600"
                >
                  Auto: {ext.auto_update ? 'On' : 'Off'}
                </button>
              </div>
            </div>
          {/each}
        </div>
      </div>

      <!-- Staging & URL-Rewriting Restore -->
      <div class="space-y-3 rounded-lg border border-gray-200 p-4 dark:border-gray-700">
        <h3 class="text-sm font-semibold">One-Click Staging &amp; URL-Rewriting Restore</h3>
        <div class="flex gap-2">
          <input
            aria-label="Staging Domain"
            placeholder="staging.example.com (optional)"
            bind:value={stagingDomain}
            class="flex-1 rounded border border-gray-300 p-1.5 text-xs dark:border-gray-600 dark:bg-gray-700"
          />
          <button
            type="button"
            onclick={() => void handleCreateStaging()}
            class="rounded bg-indigo-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-indigo-700"
          >
            Clone to Staging
          </button>
        </div>

        <div class="flex flex-wrap gap-3 text-xs">
          <label class="flex items-center gap-1">
            <input type="checkbox" bind:checked={pushFiles} />
            Push Files
          </label>
          <label class="flex items-center gap-1">
            <input type="checkbox" bind:checked={pushDb} />
            Push DB
          </label>
          <label class="flex items-center gap-1">
            <input type="checkbox" bind:checked={pushPlugins} />
            Push Plugins
          </label>
        </div>

        <div class="space-y-1.5">
          {#each clones as c (c.id)}
            <div class="flex items-center justify-between rounded border border-gray-100 p-2 text-xs dark:border-gray-700">
              <div>
                <span class="font-semibold">{c.staging_domain}</span> ({c.status})
              </div>
              <button
                type="button"
                onclick={() => void handlePushStaging(c.id)}
                class="rounded bg-green-600 px-2.5 py-1 text-[11px] font-medium text-white hover:bg-green-700"
              >
                Selective Push to Prod
              </button>
            </div>
          {/each}
        </div>

        <form
          onsubmit={handleUrlRewrite}
          class="space-y-2 border-t border-gray-100 pt-3 dark:border-gray-700"
        >
          <div class="text-xs font-medium">URL-Rewriting Restore</div>
          <div class="grid grid-cols-2 gap-2">
            <input
              aria-label="Old URL"
              placeholder="https://old.example.com"
              bind:value={oldUrl}
              required
              class="rounded border border-gray-300 p-1.5 text-xs dark:border-gray-600 dark:bg-gray-700"
            />
            <input
              aria-label="New URL"
              placeholder="https://new.example.com"
              bind:value={newUrl}
              required
              class="rounded border border-gray-300 p-1.5 text-xs dark:border-gray-600 dark:bg-gray-700"
            />
          </div>
          <button
            type="submit"
            class="rounded bg-purple-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-purple-700"
          >
            Rewrite URLs &amp; Restore
          </button>
          {#if lastRewrite}
            <div class="text-xs text-gray-600 dark:text-gray-300">
              Replaced {lastRewrite.replaced_count} URLs across
              {lastRewrite.tables_scanned.join(', ')}.
            </div>
          {/if}
        </form>
      </div>

      <!-- WPScan CVE Advisory & Core Checksum Repair -->
      <div class="space-y-3 rounded-lg border border-gray-200 p-4 dark:border-gray-700">
        <h3 class="text-sm font-semibold">WPScan CVE Advisory &amp; Core Checksum Repair</h3>
        <div class="flex flex-wrap gap-2">
          <button
            type="button"
            onclick={() => void handleRunCveScan()}
            class="rounded bg-red-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-red-700"
          >
            Run WPScan CVE Check
          </button>
        </div>
        {#if latestScan}
          <div class="space-y-1 rounded bg-gray-50 p-2 text-xs dark:bg-gray-900">
            <div>
              Risk: <span class="font-semibold">{latestScan.risk_level}</span> (
              {latestScan.findings.length} finding(s))
            </div>
            {#each latestScan.findings as f, idx (`${f.cve_id}-${idx}`)}
              <div class="text-[11px]">
                [{f.severity}] {f.cve_id} &mdash; {f.slug} {f.installed_version} (fix:
                {f.fixed_in})
              </div>
            {/each}
          </div>
        {/if}

        <div class="space-y-2 border-t border-gray-100 pt-2 dark:border-gray-700">
          <input
            aria-label="Mismatched Core Files"
            bind:value={corruptedFilesInput}
            class="w-full rounded border border-gray-300 p-1.5 text-xs dark:border-gray-600 dark:bg-gray-700"
          />
          <button
            type="button"
            onclick={() => void handleChecksumRepair()}
            class="rounded bg-teal-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-teal-700"
          >
            Verify &amp; Repair Core Checksums
          </button>
          {#if lastRepair}
            <div class="text-xs text-gray-600 dark:text-gray-300">
              Status: {lastRepair.status} &mdash; Repaired:
              {lastRepair.repaired_files.join(', ') || 'none'}
            </div>
          {/if}
        </div>
      </div>

      <!-- Redis Object Cache & WP Hardening -->
      <div class="space-y-3 rounded-lg border border-gray-200 p-4 dark:border-gray-700">
        <h3 class="text-sm font-semibold">Redis Object Cache &amp; WP Hardening</h3>
        <div class="flex items-center justify-between rounded border border-gray-100 p-2 text-xs dark:border-gray-700">
          <div>
            Redis Object Cache:
            <span class="font-semibold">
              {config?.redis_enabled
                ? `Enabled (${config.redis_hit_rate_pct}% hit rate, ${config.redis_memory_mb} MB)`
                : 'Disabled'}
            </span>
          </div>
          <button
            type="button"
            onclick={() => void handleToggleRedis()}
            class="rounded bg-blue-600 px-3 py-1 text-xs font-medium text-white hover:bg-blue-700"
          >
            {config?.redis_enabled ? 'Disable Redis Cache' : 'Enable Redis Cache'}
          </button>
        </div>

        <div class="grid grid-cols-2 gap-2 text-xs">
          <label class="flex items-center gap-1.5">
            <input type="checkbox" bind:checked={disableXmlrpc} />
            Disable XML-RPC
          </label>
          <label class="flex items-center gap-1.5">
            <input type="checkbox" bind:checked={disallowFileEdit} />
            Disallow File Edit
          </label>
          <label class="flex items-center gap-1.5">
            <input type="checkbox" bind:checked={forceSslAdmin} />
            Force SSL Admin
          </label>
          <label class="flex items-center gap-1.5">
            <input type="checkbox" bind:checked={randomizePrefix} />
            Randomize Table Prefix
          </label>
        </div>

        <div class="flex items-center justify-between">
          <span class="text-xs text-gray-500">
            Table Prefix: <code>{config?.table_prefix ?? 'wp_'}</code>
          </span>
          <button
            type="button"
            onclick={() => void handleApplyHardening()}
            class="rounded bg-gray-800 px-3 py-1.5 text-xs font-medium text-white hover:bg-gray-900 dark:bg-gray-600"
          >
            Apply Hardening
          </button>
        </div>
      </div>
    </div>
  {/if}
</section>

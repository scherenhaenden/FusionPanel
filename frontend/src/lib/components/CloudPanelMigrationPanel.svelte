<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from '$lib/api';
  import type {
    CloudPanelCutoverRecord,
    CloudPanelDiscoveryResult,
    CloudPanelDryRunDiff,
    CloudPanelImportRecord,
  } from '$lib/types/cloudpanel_ext';

  interface Props {
    onPlanCreated?: () => void;
  }

  let { onPlanCreated }: Props = $props();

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

  let sourceMode = $state<'sqlite_path' | 'json_fixture'>('sqlite_path');
  let sqlitePath = $state('/home/clp/htdocs/app/data/db.sq3');
  let exportJson = $state(DEFAULT_JSON_FIXTURE);
  let discovery = $state<CloudPanelDiscoveryResult | null>(null);
  let diff = $state<CloudPanelDryRunDiff | null>(null);
  let imports = $state<CloudPanelImportRecord[]>([]);
  let lastCutover = $state<CloudPanelCutoverRecord | null>(null);
  let statusMsg = $state<string | null>(null);
  let err = $state<string | null>(null);

  async function loadImports() {
    try {
      if (typeof api.listCloudPanelImports !== 'function') return;
      imports = await api.listCloudPanelImports();
    } catch {
      // ignore initial load error in unauthenticated preview
    }
  }

  onMount(() => {
    void loadImports();
  });

  function buildPayload() {
    return sourceMode === 'sqlite_path'
      ? { sqlite_path: sqlitePath.trim() }
      : { export_json: exportJson };
  }

  async function handleDiscover() {
    err = null;
    statusMsg = null;
    try {
      const res = await api.discoverCloudPanelSource(buildPayload());
      discovery = res;
      statusMsg = `Read-only discovery found ${res.sites.length} site(s), ${res.databases.length} DB(s), ${res.certificates.length} cert(s), ${res.cron_jobs.length} cron(s) (${res.redacted_secrets_count} secret(s) redacted).`;
    } catch (error) {
      err = error instanceof Error ? error.message : 'CloudPanel discovery failed.';
    }
  }

  async function handleDryRun() {
    err = null;
    statusMsg = null;
    try {
      const res = await api.dryRunCloudPanelSource(buildPayload());
      discovery = res.discovery;
      diff = res.diff;
      statusMsg = `Deterministic dry-run diff computed (hash: ${res.diff.diff_hash.slice(0, 12)}...).`;
    } catch (error) {
      err = error instanceof Error ? error.message : 'Dry-run diff failed.';
    }
  }

  async function handleImport(e: SubmitEvent) {
    e.preventDefault();
    err = null;
    statusMsg = null;
    try {
      const res = await api.importCloudPanelSource(buildPayload());
      diff = res.diff;
      statusMsg = `Imported CloudPanel plan ${res.import.import_id} (${res.import.sites.length} site(s), ${res.import.redacted_secrets_count} secret(s) redacted).`;
      await loadImports();
      onPlanCreated?.();
    } catch (error) {
      err = error instanceof Error ? error.message : 'CloudPanel import failed.';
    }
  }

  async function handleRecomputeDiff(importId: string) {
    err = null;
    try {
      const res = await api.dryRunCloudPanelImport(importId);
      diff = res.diff;
      statusMsg = `Recomputed dry-run diff (${res.diff.diff_hash.slice(0, 12)}...).`;
      await loadImports();
    } catch (error) {
      err = error instanceof Error ? error.message : 'Failed to recompute diff.';
    }
  }

  async function handleCutover(importId: string, healthOk: boolean) {
    err = null;
    statusMsg = null;
    try {
      const res = await api.cutoverCloudPanelImport(importId, {
        pre_sync_ok: true,
        health_ok: healthOk,
        health_probe_url: 'https://target.internal/healthz',
        health_status_code: healthOk ? 200 : 502,
        dns_ttl_secs: 60,
        rollback_reason: healthOk ? undefined : 'Post-cutover health probe returned HTTP 502',
      });
      lastCutover = res.cutover;
      if (res.cutover.rolled_back) {
        statusMsg = `Automated rollback triggered: ${res.cutover.rollback_reason ?? 'health probe failed'}.`;
      } else {
        statusMsg = 'Zero-downtime CloudPanel cutover completed.';
      }
      await loadImports();
    } catch (error) {
      err = error instanceof Error ? error.message : 'Cutover execution failed.';
    }
  }
</script>

<section class="space-y-4 rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800">
  <div>
    <h2 class="text-lg font-semibold text-gray-900 dark:text-white">
      CloudPanel Discovery, Dry-Run Diff &amp; Zero-Downtime Cutover
    </h2>
    <p class="text-xs text-gray-600 dark:text-gray-400">
      Read-only CloudPanel SQLite/JSON inspection with secret redaction, deterministic diffing, and automated health-probe rollback.
    </p>
  </div>

  {#if err}
    <div role="alert" class="rounded border border-red-300 bg-red-50 p-2 text-xs text-red-700 dark:border-red-800 dark:bg-red-950 dark:text-red-300">
      {err}
    </div>
  {/if}
  {#if statusMsg}
    <div class="rounded border border-emerald-300 bg-emerald-50 p-2 text-xs text-emerald-800 dark:border-emerald-800 dark:bg-emerald-950 dark:text-emerald-200">
      {statusMsg}
    </div>
  {/if}

  <form onsubmit={handleImport} class="space-y-3">
    <div class="flex flex-wrap items-center gap-3">
      <label class="text-xs font-medium text-gray-700 dark:text-gray-300">
        Source Mode:
        <select
          aria-label="CloudPanel Source Mode"
          bind:value={sourceMode}
          class="ml-2 rounded border border-gray-300 px-2 py-1 text-xs dark:border-gray-600 dark:bg-gray-700 dark:text-white"
        >
          <option value="sqlite_path">SQLite DB Path (Read-Only)</option>
          <option value="json_fixture">Exported JSON Fixture</option>
        </select>
      </label>
    </div>

    {#if sourceMode === 'sqlite_path'}
      <input
        aria-label="CloudPanel SQLite Path"
        bind:value={sqlitePath}
        placeholder="/home/clp/htdocs/app/data/db.sq3"
        class="w-full rounded border border-gray-300 p-2 font-mono text-xs dark:border-gray-600 dark:bg-gray-700 dark:text-white"
      />
    {:else}
      <textarea
        aria-label="CloudPanel JSON Fixture"
        rows={5}
        bind:value={exportJson}
        class="w-full rounded border border-gray-300 p-2 font-mono text-xs dark:border-gray-600 dark:bg-gray-700 dark:text-white"
      ></textarea>
    {/if}

    <div class="flex flex-wrap gap-2">
      <button
        type="button"
        onclick={() => void handleDiscover()}
        class="rounded border border-gray-300 px-3 py-1.5 text-xs font-medium text-gray-700 hover:bg-gray-50 dark:border-gray-600 dark:text-gray-200 dark:hover:bg-gray-700"
      >
        Discover (Read-Only)
      </button>
      <button
        type="button"
        onclick={() => void handleDryRun()}
        class="rounded border border-indigo-300 px-3 py-1.5 text-xs font-medium text-indigo-700 hover:bg-indigo-50 dark:border-indigo-700 dark:text-indigo-300 dark:hover:bg-indigo-950"
      >
        Dry-Run Diff
      </button>
      <button
        type="submit"
        class="rounded brand-button px-3 py-1.5 text-xs font-medium text-white"
      >
        Import CloudPanel Plan
      </button>
    </div>
  </form>

  {#if discovery}
    <div class="rounded border border-gray-200 bg-gray-50 p-3 text-xs dark:border-gray-700 dark:bg-gray-900">
      <div class="font-semibold text-gray-900 dark:text-white">
        Discovery ({discovery.source_type}) &middot; Read-Only: {discovery.read_only ? 'yes' : 'no'} &middot; Secrets Redacted: {discovery.redacted_secrets_count}
      </div>
      <div class="mt-1 text-gray-600 dark:text-gray-300">
        Sites: {discovery.sites.map((s) => `${s.domain} (${s.vhost_type})`).join(', ') || 'none'}
      </div>
      <div class="text-gray-600 dark:text-gray-300">
        Databases: {discovery.databases.map((d) => d.name).join(', ') || 'none'} &middot; TLS Certs: {discovery.certificates.length} &middot; Crons: {discovery.cron_jobs.length}
      </div>
    </div>
  {/if}

  {#if diff}
    <div class="rounded border border-indigo-200 bg-indigo-50 p-3 text-xs dark:border-indigo-800 dark:bg-indigo-950">
      <div class="font-semibold text-indigo-900 dark:text-indigo-200">
        Deterministic Dry-Run Diff &middot; Est. Downtime: {diff.estimated_downtime_secs}s
      </div>
      <div class="mt-1 font-mono text-[11px] text-indigo-800 dark:text-indigo-300">
        diff_hash: {diff.diff_hash}
      </div>
      <div class="mt-1 text-indigo-800 dark:text-indigo-300">
        Create: {diff.sites_to_create.length} site(s), {diff.databases_to_create.length} database(s), {diff.crons_to_create.length} cron(s), {diff.tls_certs_count} TLS cert(s)
      </div>
      {#if diff.conflicts.length > 0}
        <div class="mt-1 text-amber-700 dark:text-amber-300">
          Conflicts: {diff.conflicts.join('; ')}
        </div>
      {/if}
    </div>
  {/if}

  {#if imports.length > 0}
    <div class="space-y-2">
      <h3 class="text-xs font-semibold uppercase tracking-wide text-gray-500 dark:text-gray-400">
        Imported CloudPanel Plans
      </h3>
      {#each imports as imp (imp.import_id)}
        <div class="flex flex-wrap items-center justify-between gap-2 rounded border border-gray-200 p-3 text-xs dark:border-gray-700">
          <div>
            <div class="font-semibold text-gray-900 dark:text-white">
              {imp.sites.map((s) => s.domain).join(', ') || imp.source_label}{' '}
              <span class="ml-1 rounded bg-gray-100 px-1.5 py-0.5 text-[11px] dark:bg-gray-700">
                {imp.state}
              </span>
            </div>
            <div class="text-gray-500 dark:text-gray-400">
              {imp.databases.length} DB(s) &middot; {imp.certificates.length} TLS &middot; {imp.cron_jobs.length} cron(s) &middot; {imp.redacted_secrets_count} redacted
              {imp.last_diff_hash ? ` · hash ${imp.last_diff_hash.slice(0, 10)}` : ''}
            </div>
          </div>
          <div class="flex flex-wrap gap-1.5">
            <button
              type="button"
              onclick={() => void handleRecomputeDiff(imp.import_id)}
              class="rounded border border-gray-300 px-2 py-1 text-xs hover:bg-gray-50 dark:border-gray-600 dark:hover:bg-gray-700"
            >
              Recompute Diff
            </button>
            <button
              type="button"
              onclick={() => void handleCutover(imp.import_id, true)}
              class="rounded bg-green-600 px-2 py-1 text-xs font-medium text-white hover:bg-green-700"
            >
              Execute Cutover
            </button>
            <button
              type="button"
              onclick={() => void handleCutover(imp.import_id, false)}
              class="rounded border border-red-300 px-2 py-1 text-xs font-medium text-red-700 hover:bg-red-50 dark:border-red-800 dark:text-red-300"
            >
              Test Probe Rollback
            </button>
          </div>
        </div>
      {/each}
    </div>
  {/if}

  {#if lastCutover}
    <div class="rounded border border-gray-200 bg-gray-50 p-3 text-xs dark:border-gray-700 dark:bg-gray-900">
      <div class="font-semibold text-gray-900 dark:text-white">
        Last Cutover Outcome: {lastCutover.final_state} (Rolled Back: {lastCutover.rolled_back ? 'yes' : 'no'})
      </div>
      {#if lastCutover.rollback_reason}
        <div class="mt-1 text-red-700 dark:text-red-300">
          Rollback Reason: {lastCutover.rollback_reason}
        </div>
      {/if}
      <ul class="mt-1 list-disc pl-4 text-gray-600 dark:text-gray-300">
        {#each lastCutover.steps as st, idx (`${st.step}-${idx}`)}
          <li>
            [{st.ok ? 'PASS' : 'FAIL'}] {st.step}: {st.detail}
          </li>
        {/each}
      </ul>
    </div>
  {/if}
</section>

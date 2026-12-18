<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from '$lib/api';
  import type {
    MigrationManifestRecord,
    MigrationPreflightResponse,
    MigrationTransportMode,
    SourcePanelKind,
  } from '$lib/types/ha_mig_ext';

  interface Props {
    onPlanCreated?: () => void;
  }

  let { onPlanCreated }: Props = $props();

  let manifests = $state<MigrationManifestRecord[]>([]);
  let sourcePanel = $state<SourcePanelKind>('hestiacp');
  let transportMode = $state<MigrationTransportMode>('ssh_pull');
  let manifestText = $state(
    "DOMAIN='migrated.example.test'\nDOCROOT='/home/admin/web/migrated.example.test/public_html'\nDB='migrated_db'\nMAIL='info@migrated.example.test'",
  );
  let sourceHost = $state('legacy-panel.example.test');
  let exporterUrl = $state('https://legacy-panel.example.test:8443/export');
  let localPath = $state('/var/www/legacy');
  let preflight = $state<MigrationPreflightResponse | null>(null);
  let statusMsg = $state<string | null>(null);
  let err = $state<string | null>(null);

  async function loadManifests() {
    try {
      if (typeof api.listMigrationManifests !== 'function') return;
      manifests = await api.listMigrationManifests();
    } catch {
      // ignore initial load error in case of unauthenticated preview
    }
  }

  onMount(() => {
    void loadManifests();
  });

  async function handleImport(e: SubmitEvent) {
    e.preventDefault();
    err = null;
    statusMsg = null;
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
      statusMsg = `Imported ${sourcePanel} manifest for ${res.manifest.domains[0]?.domain ?? 'plan'}.`;
      await loadManifests();
      onPlanCreated?.();
    } catch (error) {
      err = error instanceof Error ? error.message : 'Failed to import panel manifest.';
    }
  }

  async function handlePreflight(planId: string) {
    err = null;
    try {
      const res = await api.runMigrationPreflight(planId);
      preflight = res;
      await loadManifests();
    } catch (error) {
      err = error instanceof Error ? error.message : 'Preflight failed.';
    }
  }

  async function handleCutoverAction(
    planId: string,
    action: 'lower_ttl' | 'presync' | 'atomic_cutover',
  ) {
    err = null;
    try {
      await api.runMigrationCutoverControl(planId, {
        action,
        target_ttl_secs: action === 'lower_ttl' ? 60 : undefined,
      });
      statusMsg = `Executed ${action.replace('_', ' ')}.`;
      await loadManifests();
    } catch (error) {
      err = error instanceof Error ? error.message : 'Cutover control failed.';
    }
  }

  async function handleWholeRollback(planId: string) {
    err = null;
    try {
      await api.rollbackWholeMigration(planId);
      statusMsg = 'Whole-server rollback completed.';
      await loadManifests();
    } catch (error) {
      err = error instanceof Error ? error.message : 'Whole-server rollback failed.';
    }
  }
</script>

<section class="mt-6 p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-4">
  <div>
    <h2 class="text-lg font-semibold text-gray-900 dark:text-white">
      Multi-Panel Importer, Transport &amp; Cutover Control
    </h2>
    <p class="text-xs text-gray-500 dark:text-gray-400">
      Import HestiaCP, cPanel (cpmove), or Plesk (XML) manifests, configure SSH/Exporter/Same-Server transport, lower DNS TTL, pre-sync, and execute atomic cutover or whole-server rollback.
    </p>
  </div>

  {#if err}
    <div class="text-xs text-red-600 dark:text-red-400">{err}</div>
  {/if}
  {#if statusMsg}
    <div class="text-xs text-green-600 dark:text-green-400">{statusMsg}</div>
  {/if}

  <form onsubmit={handleImport} class="space-y-3">
    <div class="grid grid-cols-1 md:grid-cols-3 gap-2">
      <select
        aria-label="Source Panel"
        bind:value={sourcePanel}
        class="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      >
        <option value="hestiacp">HestiaCP</option>
        <option value="cpanel">cPanel (cpmove)</option>
        <option value="plesk">Plesk (XML)</option>
      </select>

      <select
        aria-label="Transport Mode"
        bind:value={transportMode}
        class="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      >
        <option value="ssh_pull">SSH Pull</option>
        <option value="exporter_bundle">Exporter Bundle</option>
        <option value="same_server">Same-Server</option>
      </select>

      {#if transportMode === 'ssh_pull'}
        <input
          type="text"
          bind:value={sourceHost}
          placeholder="Source SSH Host"
          class="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
      {/if}
      {#if transportMode === 'exporter_bundle'}
        <input
          type="text"
          bind:value={exporterUrl}
          placeholder="Exporter URL"
          class="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
      {/if}
      {#if transportMode === 'same_server'}
        <input
          type="text"
          bind:value={localPath}
          placeholder="/var/www/legacy"
          class="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
      {/if}
    </div>

    <textarea
      aria-label="Panel Manifest"
      rows={3}
      bind:value={manifestText}
      class="w-full px-3 py-1.5 text-xs font-mono rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
    ></textarea>

    <button
      type="submit"
      class="px-3 py-1.5 text-sm font-medium rounded brand-button text-white"
    >
      Import Panel Manifest
    </button>
  </form>

  {#if preflight}
    <div class="p-3 rounded bg-gray-50 dark:bg-gray-900 text-xs space-y-1">
      <div class="font-semibold text-gray-800 dark:text-gray-200">
        Preflight ({preflight.mode}): {preflight.ok ? 'PASS' : 'WARNINGS'} · Dry-Run Items: {preflight.dry_run_diff.length}
      </div>
      {#each preflight.checks as c (c.name)}
        <div class="text-gray-600 dark:text-gray-300">
          {c.ok ? '✓' : '✗'} {c.name}: {c.detail}
        </div>
      {/each}
    </div>
  {/if}

  {#if manifests.length > 0}
    <div class="space-y-2">
      {#each manifests as m (m.plan_id)}
        <div class="p-3 rounded border border-gray-200 dark:border-gray-700 flex flex-wrap items-center justify-between gap-2 text-xs">
          <div>
            <div class="font-semibold text-gray-900 dark:text-white">
              {m.domains[0]?.domain ?? m.plan_id} ({m.source_panel}) · {m.cutover_state}
            </div>
            <div class="text-gray-500 dark:text-gray-400">
              Transport: {m.transport.mode} · DBs: {m.databases.length} · Mail: {m.mail_accounts.length} · Pre-syncs: {m.presync_count} · TTL lowered: {m.ttl_lowered ? 'yes' : 'no'}
            </div>
          </div>
          <div class="flex flex-wrap gap-1.5">
            <button
              type="button"
              onclick={() => void handlePreflight(m.plan_id)}
              class="px-2 py-1 rounded bg-gray-100 hover:bg-gray-200 dark:bg-gray-700 dark:text-white"
            >
              Preflight Dry-Run
            </button>
            <button
              type="button"
              onclick={() => void handleCutoverAction(m.plan_id, 'lower_ttl')}
              class="px-2 py-1 rounded bg-indigo-600 text-white hover:bg-indigo-700"
            >
              Lower TTL
            </button>
            <button
              type="button"
              onclick={() => void handleCutoverAction(m.plan_id, 'presync')}
              class="px-2 py-1 rounded bg-blue-600 text-white hover:bg-blue-700"
            >
              Pre-Sync
            </button>
            <button
              type="button"
              onclick={() => void handleCutoverAction(m.plan_id, 'atomic_cutover')}
              class="px-2 py-1 rounded bg-green-600 text-white hover:bg-green-700"
            >
              Atomic Cutover
            </button>
            {#if m.restore_point_id}
              <button
                type="button"
                onclick={() => void handleWholeRollback(m.plan_id)}
                class="px-2 py-1 rounded border border-red-300 text-red-700 hover:bg-red-50 dark:border-red-800 dark:text-red-300"
              >
                Whole Rollback
              </button>
            {/if}
          </div>
        </div>
      {/each}
    </div>
  {/if}
</section>

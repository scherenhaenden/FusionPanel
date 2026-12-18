<script lang="ts">
  import { onMount } from 'svelte';
  import { t } from '$lib/localization';
  import { api, type MigrationPlanRecord } from '$lib/api';
  import MultiPanelMigrationPanel from '$lib/components/MultiPanelMigrationPanel.svelte';
  import CloudPanelMigrationPanel from '$lib/components/CloudPanelMigrationPanel.svelte';

  let plans = $state<MigrationPlanRecord[]>([]);
  let loading = $state(true);
  let error = $state<string | null>(null);
  let domain = $state('');
  let databaseName = $state('');
  let expectedSha = $state('');
  let sourceArchivePath = $state('/tmp/cloudpanel-export.tar.gz');

  async function load() {
    loading = true;
    error = null;
    try {
      plans = await api.listMigrationPlans();
    } catch (err: unknown) {
      error = err instanceof Error ? err.message : 'Failed to load migration plans';
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    void load();
  });

  async function handleCreate(e: SubmitEvent) {
    e.preventDefault();
    error = null;
    try {
      await api.createMigrationPlan({
        source_profile: 'cloudpanel_2_x',
        domain: domain.trim(),
        database_name: databaseName.trim(),
        expected_sha256: expectedSha.trim(),
      });
      domain = '';
      databaseName = '';
      expectedSha = '';
      await load();
    } catch (err: unknown) {
      error = err instanceof Error ? err.message : 'Failed to create migration plan';
    }
  }
</script>

<div class="space-y-6">
  <div>
    <h1 class="text-2xl font-bold text-gray-900 dark:text-white">
      Assisted Migration &amp; Cutover
    </h1>
    <p class="text-sm text-gray-600 dark:text-gray-400">
      CloudPanel preflight discovery, explicit operator approval, isolated staging, and controlled cutover/rollback.
    </p>
  </div>

  {#if error}
    <div role="alert" class="rounded border border-red-300 bg-red-50 p-3 text-sm text-red-700 dark:border-red-800 dark:bg-red-950 dark:text-red-300">
      {error}
    </div>
  {/if}

  <form onsubmit={handleCreate} class="grid grid-cols-1 gap-3 rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800 md:grid-cols-4">
    <input
      aria-label="Migration Domain"
      placeholder="static.example.test"
      bind:value={domain}
      required
      class="rounded border border-gray-300 p-2 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
    />
    <input
      aria-label="Migration Database"
      placeholder="appdb"
      bind:value={databaseName}
      required
      class="rounded border border-gray-300 p-2 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
    />
    <input
      aria-label="Expected SHA-256"
      placeholder="64-hex SHA-256"
      bind:value={expectedSha}
      required
      minlength={64}
      maxlength={64}
      class="rounded border border-gray-300 p-2 text-xs font-mono dark:border-gray-600 dark:bg-gray-700 dark:text-white"
    />
    <button type="submit" class="rounded brand-button px-4 py-2 text-sm font-medium text-white">
      Create Migration Plan
    </button>
  </form>

  <div class="flex items-center gap-2 text-xs text-gray-600 dark:text-gray-300">
    <label for="stage-archive-path">Staging Archive Path:</label>
    <input
      id="stage-archive-path"
      bind:value={sourceArchivePath}
      class="w-80 rounded border border-gray-300 px-2 py-1 font-mono dark:border-gray-600 dark:bg-gray-700 dark:text-white"
    />
  </div>

  {#if loading}
    <div class="text-sm text-gray-500">Loading migration plans...</div>
  {:else if plans.length === 0}
    <div class="rounded-lg border border-gray-200 bg-white p-6 text-center text-sm text-gray-500 dark:border-gray-700 dark:bg-gray-800">
      No migration plans yet.
    </div>
  {:else}
    <div class="space-y-3">
      {#each plans as p (p.plan_id)}
        <div class="rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800">
          <div class="flex flex-wrap items-center justify-between gap-3">
            <div>
              <div class="flex items-center gap-2">
                <span class="font-semibold text-gray-900 dark:text-white">{p.domain}</span>
                <span class="rounded bg-gray-100 px-2 py-0.5 text-xs dark:bg-gray-700 dark:text-gray-200">
                  {p.state}
                </span>
                <span class="text-xs text-gray-500">rev #{p.plan_revision}</span>
                {#if p.unsupported_count > 0}
                  <span class="rounded bg-amber-100 px-2 py-0.5 text-xs text-amber-800 dark:bg-amber-900 dark:text-amber-200">
                    {p.unsupported_count} unsupported
                  </span>
                {/if}
              </div>
              <div class="mt-1 text-xs text-gray-500 dark:text-gray-400">
                DB: {p.database_name} &middot; Checkpoint: {p.checkpoint} &middot; Approved: {p.approved ? 'yes' : 'no'}
              </div>
            </div>
            <div class="flex items-center gap-2">
              {#if !p.approved}
                <button
                  type="button"
                  onclick={() => void api.approveMigrationPlan(p.plan_id, p.plan_revision).then(load)}
                  class="rounded bg-indigo-600 px-3 py-1 text-xs font-medium text-white hover:bg-indigo-700"
                >
                  Approve Plan
                </button>
              {/if}
              {#if p.approved && p.state === 'approved'}
                <button
                  type="button"
                  onclick={() => void api.stageMigrationPlan(p.plan_id, p.plan_revision, sourceArchivePath).then(load)}
                  class="rounded bg-blue-600 px-3 py-1 text-xs font-medium text-white hover:bg-blue-700"
                >
                  Stage Target
                </button>
              {/if}
              {#if p.state === 'staged'}
                <button
                  type="button"
                  onclick={() => void api.cutoverMigrationPlan(p.plan_id, p.plan_revision).then(load)}
                  class="rounded bg-green-600 px-3 py-1 text-xs font-medium text-white hover:bg-green-700"
                >
                  Cutover
                </button>
              {/if}
              {#if p.state === 'staged' || p.state === 'cutting_over' || p.state === 'active'}
                <button
                  type="button"
                  onclick={() => void api.rollbackMigrationPlan(p.plan_id, p.plan_revision).then(load)}
                  class="rounded border border-red-300 px-3 py-1 text-xs font-medium text-red-700 hover:bg-red-50 dark:border-red-800 dark:text-red-300"
                >
                  {t('Rollback')}
                </button>
              {/if}
            </div>
          </div>
        </div>
      {/each}
    </div>
  {/if}

  <MultiPanelMigrationPanel onPlanCreated={() => void load()} />
  <CloudPanelMigrationPanel onPlanCreated={() => void load()} />
</div>

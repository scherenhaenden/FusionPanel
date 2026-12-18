<script lang="ts">
  import { onMount } from 'svelte';
  import { Clock, Play, Plus, RefreshCw, Trash2 } from 'lucide-svelte';
  import { locale, t } from '$lib/localization';
  import { api, type CronJobRecord } from '$lib/api';

  function extractErrorMessage(err: unknown, fallback: string): string {
    if (typeof err === 'object' && err !== null && 'response' in err) {
      const resp = (err as { response?: { data?: { error?: unknown; message?: unknown } } }).response;
      const data = resp?.data;
      if (typeof data?.message === 'string' && data.message) return data.message;
      if (typeof data?.error === 'string' && data.error) return data.error;
      if (
        typeof data?.error === 'object' &&
        data.error !== null &&
        'message' in data.error &&
        typeof (data.error as { message?: unknown }).message === 'string'
      ) {
        return (data.error as { message: string }).message;
      }
    }
    if (err instanceof Error && err.message) return err.message;
    return fallback;
  }

  let jobs = $state<CronJobRecord[]>([]);
  let loading = $state(true);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let showCreate = $state(false);
  let pollingTicks = $state(0);

  let name = $state('');
  let schedule = $state('* * * * *');
  let command = $state('');
  let enabled = $state(true);

  async function loadJobs() {
    try {
      const list = await api.getCronJobs();
      jobs = list;
      error = null;
    } catch (err) {
      error = extractErrorMessage(err, 'Failed to load cron jobs');
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    void loadJobs();
  });

  let hasPendingState = $derived(
    jobs.some((job) => job.state === 'provisioning' || job.state === 'deleting'),
  );

  $effect(() => {
    if (!hasPendingState && pollingTicks <= 0) return;
    const timer = window.setTimeout(() => {
      if (pollingTicks > 0) {
        pollingTicks = Math.max(0, pollingTicks - 1);
      }
      void loadJobs();
    }, 1500);
    return () => window.clearTimeout(timer);
  });

  async function handleCreate(e: SubmitEvent) {
    e.preventDefault();
    if (!name.trim() || !schedule.trim() || !command.trim()) return;
    busy = true;
    error = null;
    try {
      await api.createCronJob({
        name: name.trim(),
        schedule: schedule.trim(),
        command: command.trim(),
        enabled,
      });
      name = '';
      schedule = '* * * * *';
      command = '';
      enabled = true;
      showCreate = false;
      await loadJobs();
    } catch (err) {
      error = extractErrorMessage(err, 'Failed to create cron job');
    } finally {
      busy = false;
    }
  }

  async function handleRunNow(cronId: string) {
    busy = true;
    error = null;
    try {
      await api.runCronJobNow(cronId);
      pollingTicks = 8;
      await loadJobs();
    } catch (err) {
      error = extractErrorMessage(err, 'Failed to trigger cron job');
    } finally {
      busy = false;
    }
  }

  async function handleDelete(cronId: string) {
    busy = true;
    error = null;
    try {
      await api.deleteCronJob(cronId);
      await loadJobs();
    } catch (err) {
      error = extractErrorMessage(err, 'Failed to delete cron job');
    } finally {
      busy = false;
    }
  }
</script>

<div class="space-y-6">
  <div class="flex flex-col sm:flex-row sm:items-center sm:justify-between gap-4">
    <div>
      <h1 class="text-2xl font-bold text-gray-900 dark:text-white">{t('Cron Jobs', $locale)}</h1>
      <p class="text-sm text-gray-500 dark:text-gray-400">
        Schedule recurring commands and trigger on-demand execution on your nodes.
      </p>
    </div>
    <div class="flex items-center gap-3">
      <button
        type="button"
        onclick={() => void loadJobs()}
        class="inline-flex items-center gap-1.5 rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm font-medium text-gray-700 hover:bg-gray-50 dark:border-gray-600 dark:bg-gray-800 dark:text-gray-200 dark:hover:bg-gray-700"
      >
        <RefreshCw class="w-4 h-4" />{t('Refresh', $locale)}</button>
      <button
        type="button"
        onclick={() => (showCreate = !showCreate)}
        class="inline-flex items-center gap-1.5 rounded-lg bg-blue-600 px-4 py-2 text-sm font-medium text-white hover:bg-blue-700"
      >
        <Plus class="w-4 h-4" />{t('New Cron Job', $locale)}</button>
    </div>
  </div>

  {#if error}
    <div
      role="alert"
      class="rounded-lg border border-red-300 bg-red-50 px-4 py-3 text-sm text-red-800 dark:border-red-800 dark:bg-red-900/30 dark:text-red-200"
    >
      {error}
    </div>
  {/if}

  {#if showCreate}
    <form
      onsubmit={handleCreate}
      class="rounded-lg border border-gray-200 bg-white p-5 space-y-4 dark:border-gray-700 dark:bg-gray-800"
    >
      <h2 class="text-lg font-semibold text-gray-900 dark:text-white">{t('Create Cron Job', $locale)}</h2>
      <div class="grid grid-cols-1 md:grid-cols-3 gap-4">
        <div>
          <label
            for="cron-name"
            class="block text-sm font-medium text-gray-700 dark:text-gray-300 mb-1"
          >{t('Name', $locale)}</label>
          <input
            id="cron-name"
            type="text"
            required
            bind:value={name}
            placeholder="nightly-cache"
            class="w-full rounded-lg border border-gray-300 px-3 py-2 text-sm text-gray-900 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          />
        </div>
        <div>
          <label
            for="cron-schedule"
            class="block text-sm font-medium text-gray-700 dark:text-gray-300 mb-1"
          >{t('Schedule', $locale)}</label>
          <input
            id="cron-schedule"
            type="text"
            required
            bind:value={schedule}
            placeholder="* * * * *"
            class="w-full rounded-lg border border-gray-300 px-3 py-2 font-mono text-sm text-gray-900 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          />
        </div>
        <div>
          <label
            for="cron-command"
            class="block text-sm font-medium text-gray-700 dark:text-gray-300 mb-1"
          >{t('Command', $locale)}</label>
          <input
            id="cron-command"
            type="text"
            required
            bind:value={command}
            placeholder="echo ok"
            class="w-full rounded-lg border border-gray-300 px-3 py-2 font-mono text-sm text-gray-900 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          />
        </div>
      </div>

      <label class="inline-flex items-center gap-2 text-sm text-gray-700 dark:text-gray-300">
        <input
          type="checkbox"
          bind:checked={enabled}
          class="rounded border-gray-300"
        />{t('Enabled', $locale)}</label>

      <div class="flex items-center gap-3">
        <button
          type="submit"
          disabled={busy}
          class="rounded-lg brand-button px-4 py-2 text-sm font-medium text-white disabled:opacity-50"
        >{t('Create Cron Job', $locale)}</button>
        <button
          type="button"
          onclick={() => (showCreate = false)}
          class="rounded-lg border border-gray-300 px-4 py-2 text-sm font-medium text-gray-700 hover:bg-gray-50 dark:border-gray-600 dark:text-gray-200 dark:hover:bg-gray-700"
        >{t('Cancel', $locale)}</button>
      </div>
    </form>
  {/if}

  <div class="rounded-lg border border-gray-200 bg-white dark:border-gray-700 dark:bg-gray-800 overflow-x-auto">
    {#if loading}
      <p class="p-6 text-sm text-gray-500 dark:text-gray-400">Loading cron jobs...</p>
    {:else if jobs.length === 0}
      <div class="p-6 text-center text-sm text-gray-500 dark:text-gray-400">
        No cron jobs configured yet.
      </div>
    {:else}
      <table class="w-full text-left text-sm">
        <thead class="bg-gray-50 text-xs uppercase text-gray-500 dark:bg-gray-700/50 dark:text-gray-400">
          <tr>
            <th class="px-4 py-3">{t('Name', $locale)}</th>
            <th class="px-4 py-3">{t('Schedule', $locale)}</th>
            <th class="px-4 py-3">{t('Command', $locale)}</th>
            <th class="px-4 py-3">{t('State', $locale)}</th>
            <th class="px-4 py-3">{t('Last Run', $locale)}</th>
            <th class="px-4 py-3 text-right">{t('Actions', $locale)}</th>
          </tr>
        </thead>
        <tbody class="divide-y divide-gray-200 dark:divide-gray-700">
          {#each jobs as job (job.id)}
            <tr class="hover:bg-gray-50 dark:hover:bg-gray-700/40">
              <td class="px-4 py-3 font-medium text-gray-900 dark:text-white">
                <div class="flex items-center gap-2">
                  <Clock class="w-4 h-4 text-gray-400" />
                  <span>{job.name}</span>
                </div>
              </td>
              <td class="px-4 py-3 font-mono text-xs text-gray-700 dark:text-gray-300">
                {job.schedule}
              </td>
              <td class="px-4 py-3 font-mono text-xs text-gray-700 dark:text-gray-300">
                {job.command}
              </td>
              <td class="px-4 py-3">
                <span class="inline-flex rounded-full bg-gray-100 px-2.5 py-0.5 text-xs font-medium text-gray-800 dark:bg-gray-700 dark:text-gray-200">
                  {job.state}
                </span>
              </td>
              <td class="px-4 py-3 text-xs text-gray-600 dark:text-gray-300">
                {#if job.last_run_status}
                  <span>{job.last_run_status}</span>
                {:else}
                  <span class="text-gray-400">never</span>
                {/if}
                {#if job.last_error}
                  <div class="text-red-600 dark:text-red-400">{job.last_error}</div>
                {/if}
              </td>
              <td class="px-4 py-3 text-right space-x-2">
                <button
                  type="button"
                  disabled={busy || job.state === 'deleting'}
                  onclick={() => void handleRunNow(job.id)}
                  class="inline-flex items-center gap-1 rounded border border-blue-300 px-2.5 py-1 text-xs font-medium text-blue-700 hover:bg-blue-50 disabled:opacity-50 dark:border-blue-800 dark:text-blue-300 dark:hover:bg-blue-900/30"
                >
                  <Play class="w-3.5 h-3.5" />{t('Run Now', $locale)}</button>
                <button
                  type="button"
                  disabled={busy || job.state === 'deleting'}
                  onclick={() => void handleDelete(job.id)}
                  class="inline-flex items-center gap-1 rounded border border-red-300 px-2.5 py-1 text-xs font-medium text-red-700 hover:bg-red-50 disabled:opacity-50 dark:border-red-800 dark:text-red-300 dark:hover:bg-red-900/30"
                >
                  <Trash2 class="w-3.5 h-3.5" />{t('Delete', $locale)}</button>
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    {/if}
  </div>
</div>

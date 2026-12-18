<script lang="ts">
  import { onMount } from 'svelte';
  import { t } from '$lib/localization';
  import { api } from '$lib/api';
  import type { JobLogEntry, JobRecord, JobState } from '$lib/types';

  function messageFromError(error: unknown): string {
    const value = error as {
      response?: { data?: { error?: { message?: string } } };
      message?: string;
    };
    return value.response?.data?.error?.message || value.message || 'The request could not be completed.';
  }

  function formatDate(value: string): string {
    const date = new Date(value);
    return Number.isNaN(date.getTime()) ? value : date.toLocaleString();
  }

  const activeStates: JobState[] = ['queued', 'running'];
  const POLL_INTERVAL_MS = 3000;
  const RETRY_INTERVAL_MS = 5000;

  const stateStyles: Record<JobState, string> = {
    queued: 'bg-yellow-100 text-yellow-800 dark:bg-yellow-900 dark:text-yellow-200',
    running: 'bg-blue-100 text-blue-800 dark:bg-blue-900 dark:text-blue-200',
    succeeded: 'bg-green-100 text-green-800 dark:bg-green-900 dark:text-green-200',
    failed: 'bg-red-100 text-red-800 dark:bg-red-900 dark:text-red-200',
    cancelled: 'bg-gray-100 text-gray-700 dark:bg-gray-700 dark:text-gray-200',
  };

  let jobs = $state<JobRecord[]>([]);
  let isLoading = $state(true);
  let isCreating = $state(false);
  let jobsError = $state<string | null>(null);
  let createError = $state<string | null>(null);
  let selectedJobId = $state<string | null>(null);
  let selectedJob = $state<JobRecord | null>(null);
  let logs = $state<JobLogEntry[]>([]);
  let detailsLoading = $state(false);
  let detailsError = $state<string | null>(null);
  let detailsRetry = $state(0);

  async function loadJobs() {
    jobsError = null;
    isLoading = true;
    try {
      jobs = await api.getJobs();
    } catch (loadError) {
      jobsError = messageFromError(loadError);
    } finally {
      isLoading = false;
    }
  }

  onMount(() => {
    void loadJobs();
  });

  $effect(() => {
    const jobId = selectedJobId;
    void detailsRetry;
    if (!jobId) return;

    let current = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let stream: EventSource | undefined;
    let streaming = false;

    if (typeof EventSource !== 'undefined') {
      stream = new EventSource(`/v1/realtime/jobs/${encodeURIComponent(jobId)}`);
      stream.onopen = () => {
        streaming = true;
      };
      stream.onerror = () => {
        streaming = false;
      };
      stream.addEventListener('job-log', (event) => {
        if (!current) return;
        try {
          const incoming = JSON.parse((event as MessageEvent).data) as { logs: JobLogEntry[] };
          const entries = new Map(logs.map((log) => [log.sequence, log]));
          for (const log of incoming.logs) entries.set(log.sequence, log);
          logs = [...entries.values()].sort((a, b) => a.sequence - b.sequence);
        } catch {
          streaming = false;
        }
      });
    }

    const poll = async () => {
      try {
        const job = await api.getJob(jobId);
        if (!current) return;
        if (!streaming || !activeStates.includes(job.state)) {
          const jobLogs = await api.getJobLogs(jobId);
          if (!current) return;
          logs = jobLogs;
        }
        selectedJob = job;
        jobs = jobs.some((item) => item.id === job.id)
          ? jobs.map((item) => (item.id === job.id ? job : item))
          : [job, ...jobs];
        detailsError = null;
        if (activeStates.includes(job.state)) {
          timer = setTimeout(() => void poll(), POLL_INTERVAL_MS);
        } else {
          stream?.close();
        }
      } catch (loadError) {
        if (current) {
          detailsError = messageFromError(loadError);
          timer = setTimeout(() => void poll(), RETRY_INTERVAL_MS);
        }
      } finally {
        if (current) detailsLoading = false;
      }
    };

    detailsLoading = true;
    detailsError = null;
    void poll();

    return () => {
      current = false;
      stream?.close();
      if (timer) clearTimeout(timer);
    };
  });

  async function runSystemInfo() {
    isCreating = true;
    createError = null;
    try {
      const job = await api.createSystemInfoJob();
      selectedJob = job;
      selectedJobId = job.id;
      jobs = [job, ...jobs.filter((currentJob) => currentJob.id !== job.id)];
      logs = [];
      await loadJobs();
    } catch (createJobError) {
      createError = messageFromError(createJobError);
    } finally {
      isCreating = false;
    }
  }

  function selectJob(job: JobRecord) {
    selectedJob = job;
    selectedJobId = job.id;
    logs = [];
    detailsLoading = true;
    detailsError = null;
  }
</script>

{#snippet jobStatus(state: JobState)}
  <span class={`inline-flex rounded-full px-2.5 py-1 text-xs font-medium ${stateStyles[state]}`}>
    {state}
  </span>
{/snippet}

<main class="space-y-6">
  <header class="flex flex-wrap items-center justify-between gap-3">
    <div>
      <h1 class="text-2xl font-semibold text-gray-900 dark:text-white">{t('Jobs')}</h1>
      <p class="mt-1 text-sm text-gray-600 dark:text-gray-300">
        Queue a supported agent operation and follow its persisted status and logs.
      </p>
    </div>
    <div class="flex flex-wrap gap-2">
      <button
        type="button"
        onclick={() => void loadJobs()}
        disabled={isLoading}
        class="rounded border border-gray-300 px-4 py-2 text-gray-800 hover:bg-gray-50 disabled:cursor-not-allowed disabled:opacity-50 dark:border-gray-600 dark:text-gray-100 dark:hover:bg-gray-700"
      >
        {isLoading ? 'Refreshing…' : 'Refresh jobs'}
      </button>
      <button
        type="button"
        onclick={() => void runSystemInfo()}
        disabled={isCreating}
        class="rounded bg-blue-600 px-4 py-2 text-white hover:bg-blue-700 disabled:cursor-not-allowed disabled:opacity-50"
      >
        {isCreating ? 'Queueing…' : 'Run System Info Job'}
      </button>
    </div>
  </header>

  {#if createError}
    <div
      role="alert"
      class="rounded border border-red-300 bg-red-50 px-4 py-3 text-red-800 dark:border-red-800 dark:bg-red-950 dark:text-red-200"
    >
      Could not queue the job: {createError}
    </div>
  {/if}
  {#if jobsError}
    <div
      role="alert"
      class="rounded border border-red-300 bg-red-50 px-4 py-3 text-red-800 dark:border-red-800 dark:bg-red-950 dark:text-red-200"
    >
      <p>{jobsError}</p>
      <button type="button" onclick={() => void loadJobs()} class="mt-2 underline">
        {t('Retry')}
      </button>
    </div>
  {/if}

  <section
    aria-labelledby="jobs-list-heading"
    class="overflow-hidden rounded-lg border border-gray-200 bg-white shadow-sm dark:border-gray-700 dark:bg-gray-800"
  >
    <div class="border-b border-gray-200 px-5 py-4 dark:border-gray-700">
      <h2 id="jobs-list-heading" class="font-semibold text-gray-900 dark:text-white">{t('Job history')}</h2>
    </div>
    {#if isLoading && jobs.length === 0}
      <p role="status" class="p-6 text-gray-600 dark:text-gray-300">Loading jobs…</p>
    {:else if jobsError && jobs.length === 0}
      <!-- error alert shown above -->
    {:else if jobs.length === 0}
      <div class="p-6">
        <p class="font-medium text-gray-900 dark:text-white">{t('No jobs yet.')}</p>
        <p class="mt-1 text-sm text-gray-600 dark:text-gray-300">
          Use “Run System Info Job” to enqueue a supported operation.
        </p>
      </div>
    {:else}
      <div class="overflow-x-auto">
        <table class="min-w-full divide-y divide-gray-200 text-left dark:divide-gray-700">
          <thead class="bg-gray-50 text-xs uppercase tracking-wide text-gray-500 dark:bg-gray-900 dark:text-gray-400">
            <tr>
              <th scope="col" class="px-5 py-3">{t('Job')}</th>
              <th scope="col" class="px-5 py-3">{t('Status')}</th>
              <th scope="col" class="px-5 py-3">{t('Created')}</th>
              <th scope="col" class="px-5 py-3">{t('Worker')}</th>
              <th scope="col" class="px-5 py-3"><span class="sr-only">{t('Actions')}</span></th>
            </tr>
          </thead>
          <tbody class="divide-y divide-gray-200 dark:divide-gray-700">
            {#each jobs as job (job.id)}
              <tr class={selectedJobId === job.id ? 'bg-blue-50 dark:bg-gray-700/50' : undefined}>
                <td class="px-5 py-4">
                  <div class="font-medium text-gray-900 dark:text-white">{job.kind}</div>
                  <div class="mt-1 font-mono text-xs text-gray-500 dark:text-gray-400">{job.id}</div>
                </td>
                <td class="px-5 py-4">{@render jobStatus(job.state)}</td>
                <td class="px-5 py-4 text-sm text-gray-700 dark:text-gray-200">{formatDate(job.created_at)}</td>
                <td class="px-5 py-4 text-sm text-gray-700 dark:text-gray-200">
                  {job.worker_id || '—'}
                  {#if typeof job.claim_epoch === 'number' && job.claim_epoch > 0}
                    <span class="ml-1.5 text-xs text-gray-400">#{job.claim_epoch}</span>
                  {/if}
                </td>
                <td class="px-5 py-4 text-right space-x-3">
                  {#if job.state === 'running' || job.state === 'failed'}
                    <button
                      type="button"
                      onclick={() => void api.reconcileJob(job.id, true, true).then(loadJobs)}
                      class="text-xs font-medium text-amber-700 underline dark:text-amber-300"
                    >
                      Reconcile &amp; Retry
                    </button>
                  {/if}
                  <button
                    type="button"
                    onclick={() => selectJob(job)}
                    class="text-sm font-medium text-blue-700 underline dark:text-blue-300"
                  >
                    View details
                  </button>
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/if}
  </section>

  {#if selectedJobId}
    <section
      aria-labelledby="job-details-heading"
      class="rounded-lg border border-gray-200 bg-white p-5 shadow-sm dark:border-gray-700 dark:bg-gray-800"
    >
      <div class="flex flex-wrap items-start justify-between gap-3">
        <div>
          <h2 id="job-details-heading" class="font-semibold text-gray-900 dark:text-white">Job details</h2>
          <p class="mt-1 break-all font-mono text-xs text-gray-500 dark:text-gray-400">{selectedJobId}</p>
        </div>
        {#if selectedJob}
          {@render jobStatus(selectedJob.state)}
        {/if}
      </div>

      {#if detailsLoading && !selectedJob}
        <p role="status" class="mt-4 text-sm text-gray-600 dark:text-gray-300">Loading job details…</p>
      {/if}
      {#if detailsError}
        <div role="alert" class="mt-4 text-sm text-red-700 dark:text-red-300">
          <p>{detailsError}</p>
          <button type="button" onclick={() => (detailsRetry += 1)} class="mt-1 underline">
            Retry details
          </button>
        </div>
      {/if}
      {#if selectedJob}
        <div class="mt-4 grid gap-5 md:grid-cols-2">
          <div class="space-y-3">
            <div>
              <span class="text-sm text-gray-500 dark:text-gray-400">{t('State')}</span>
              <div class="mt-1">{@render jobStatus(selectedJob.state)}</div>
            </div>
            <div>
              <span class="text-sm text-gray-500 dark:text-gray-400">{t('Worker')}</span>
              <p class="mt-1 break-all text-sm text-gray-900 dark:text-white">
                {selectedJob.worker_id || 'Not claimed'}
              </p>
            </div>
            <div>
              <span class="text-sm text-gray-500 dark:text-gray-400">{t('Updated')}</span>
              <p class="mt-1 text-sm text-gray-900 dark:text-white">{formatDate(selectedJob.updated_at)}</p>
            </div>
            {#if selectedJob.error_text}
              <div role="alert">
                <span class="text-sm text-gray-500 dark:text-gray-400">{t('Error')}</span>
                <p class="mt-1 whitespace-pre-wrap text-sm text-red-700 dark:text-red-300">{selectedJob.error_text}</p>
              </div>
            {/if}
            <div>
              <span class="text-sm text-gray-500 dark:text-gray-400">Request</span>
              <pre class="mt-1 overflow-x-auto rounded bg-gray-50 p-3 text-xs text-gray-800 dark:bg-gray-900 dark:text-gray-200">{JSON.stringify(selectedJob.payload, null, 2)}</pre>
            </div>
          </div>

          <div>
            <h3 class="text-sm font-medium text-gray-900 dark:text-white">Execution logs</h3>
            {#if detailsError}
              <!-- error shown above -->
            {:else if detailsLoading && logs.length === 0}
              <p role="status" class="mt-2 text-sm text-gray-600 dark:text-gray-300">Loading logs…</p>
            {:else if logs.length === 0}
              <p class="mt-2 text-sm text-gray-600 dark:text-gray-300">No logs have been reported for this job.</p>
            {:else}
              <ol class="mt-2 max-h-96 space-y-3 overflow-auto rounded bg-gray-50 p-3 dark:bg-gray-900">
                {#each logs as log (log.sequence)}
                  <li class="border-b border-gray-200 pb-3 last:border-0 last:pb-0 dark:border-gray-700">
                    <div class="mb-1 flex flex-wrap justify-between gap-2 text-xs text-gray-500 dark:text-gray-400">
                      <span class="font-medium uppercase">{log.stream}</span>
                      <time dateTime={log.created_at}>{formatDate(log.created_at)}</time>
                    </div>
                    <pre class="whitespace-pre-wrap break-words text-xs text-gray-800 dark:text-gray-200">{log.text}</pre>
                  </li>
                {/each}
              </ol>
            {/if}
          </div>
        </div>
      {/if}
      {#if selectedJob && activeStates.includes(selectedJob.state)}
        <p class="mt-4 text-xs text-gray-500 dark:text-gray-400">
          Status and logs refresh automatically while this job is queued or running.
        </p>
      {/if}
    </section>
  {/if}
</main>

<script lang="ts">
  import { page } from '$app/stores';
  import { api } from '$lib/api';
  import type { PublicStatusPageResponse } from '$lib/types/telemetry';

  function overallBanner(overall: string): { label: string; classes: string } {
    if (overall === 'operational') {
      return {
        label: 'All Systems Operational',
        classes:
          'bg-green-100 text-green-900 border-green-300 dark:bg-green-900/40 dark:text-green-200 dark:border-green-700',
      };
    }
    if (overall === 'major_outage') {
      return {
        label: 'Service Disruption Detected',
        classes:
          'bg-red-100 text-red-900 border-red-300 dark:bg-red-900/40 dark:text-red-200 dark:border-red-700',
      };
    }
    return {
      label: 'Status Unknown',
      classes:
        'bg-yellow-100 text-yellow-900 border-yellow-300 dark:bg-yellow-900/40 dark:text-yellow-200 dark:border-yellow-700',
    };
  }

  let slug = $derived($page.params.slug ?? '');
  let data = $state<PublicStatusPageResponse | null>(null);
  let loading = $state(true);
  let error = $state<string | null>(null);

  $effect(() => {
    const currentSlug = slug;
    if (!currentSlug) {
      data = null;
      loading = false;
      error = 'Status page not found.';
      return;
    }

    let active = true;
    loading = true;
    error = null;

    api
      .getPublicStatusPage(currentSlug)
      .then((res) => {
        if (active) {
          data = res;
        }
      })
      .catch(() => {
        if (active) {
          data = null;
          error = 'Status page not found or disabled.';
        }
      })
      .finally(() => {
        if (active) {
          loading = false;
        }
      });

    return () => {
      active = false;
    };
  });

  let banner = $derived(data ? overallBanner(data.overall) : null);
</script>

{#if loading}
  <div class="min-h-screen bg-gray-50 dark:bg-gray-900 flex items-center justify-center p-6">
    <p class="text-gray-600 dark:text-gray-300">Loading status page...</p>
  </div>
{:else if error || !data}
  <div class="min-h-screen bg-gray-50 dark:bg-gray-900 flex items-center justify-center p-6">
    <div class="max-w-md w-full p-6 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 text-center">
      <h1 class="text-xl font-semibold text-gray-900 dark:text-white mb-2">Status Unavailable</h1>
      <p class="text-sm text-gray-500 dark:text-gray-400">{error || 'Status page not found.'}</p>
    </div>
  </div>
{:else}
  <div class="min-h-screen bg-gray-50 dark:bg-gray-900 py-10 px-4">
    <div class="max-w-3xl mx-auto space-y-6">
      <header>
        <h1 class="text-3xl font-bold text-gray-900 dark:text-white">{data.title}</h1>
      </header>

      {#if banner}
        <div class={`p-4 rounded-lg border font-medium ${banner.classes}`}>{banner.label}</div>
      {/if}

      <section class="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
        <h2 class="text-lg font-semibold text-gray-900 dark:text-white">Components</h2>
        {#if data.components.length === 0}
          <p class="text-sm text-gray-500 dark:text-gray-400">No public components listed.</p>
        {:else}
          <ul class="divide-y dark:divide-gray-700">
            {#each data.components as comp (comp.name)}
              <li class="py-2.5 flex items-center justify-between text-sm">
                <span class="font-medium text-gray-900 dark:text-white">{comp.name}</span>
                <span
                  class={`px-2 py-0.5 rounded text-xs font-medium ${
                    comp.status === 'up'
                      ? 'bg-green-100 text-green-800 dark:bg-green-900/40 dark:text-green-300'
                      : comp.status === 'down'
                        ? 'bg-red-100 text-red-800 dark:bg-red-900/40 dark:text-red-300'
                        : 'bg-yellow-100 text-yellow-800 dark:bg-yellow-900/40 dark:text-yellow-300'
                  }`}
                >
                  {comp.status}
                </span>
              </li>
            {/each}
          </ul>
        {/if}
      </section>

      <section class="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
        <h2 class="text-lg font-semibold text-gray-900 dark:text-white">Recent Incidents</h2>
        {#if data.incidents.length === 0}
          <p class="text-sm text-gray-500 dark:text-gray-400">No recent incidents.</p>
        {:else}
          <ul class="space-y-2 text-sm">
            {#each data.incidents as inc, idx (`${inc.component}-${inc.started_at}-${idx}`)}
              <li class="p-3 rounded border dark:border-gray-700">
                <div class="flex items-center justify-between">
                  <span class="font-medium text-gray-900 dark:text-white">{inc.component}</span>
                  <span class="text-xs uppercase text-gray-500 dark:text-gray-400">{inc.state}</span>
                </div>
                <div class="text-xs text-gray-500 dark:text-gray-400 mt-1">
                  Started: {new Date(inc.started_at).toLocaleString()}
                  {#if inc.resolved_at}
                    {` · Resolved: ${new Date(inc.resolved_at).toLocaleString()}`}
                  {/if}
                </div>
              </li>
            {/each}
          </ul>
        {/if}
      </section>
    </div>
  </div>
{/if}

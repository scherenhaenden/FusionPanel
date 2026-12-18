<script lang="ts">
  import { onMount } from 'svelte';
  import { t } from '$lib/localization';
  import { api } from '$lib/api';
  import type { NodeRecord } from '$lib/types';
  import Sprint29Panels from '$lib/components/Sprint29Panels.svelte';
  import Sprint33Panels from '$lib/components/Sprint33Panels.svelte';

  function messageFromError(error: unknown): string {
    const value = error as {
      response?: { data?: { error?: { message?: string } } };
      message?: string;
    };
    return value.response?.data?.error?.message || value.message || 'Could not load nodes.';
  }

  function formatDate(value: string): string {
    const date = new Date(value);
    return Number.isNaN(date.getTime()) ? value : date.toLocaleString();
  }

  let nodes = $state<NodeRecord[]>([]);
  let isLoading = $state(true);
  let error = $state<string | null>(null);

  async function loadNodes() {
    isLoading = true;
    error = null;
    try {
      nodes = await api.getNodes();
    } catch (loadError) {
      error = messageFromError(loadError);
    } finally {
      isLoading = false;
    }
  }

  onMount(() => {
    void loadNodes();
  });
</script>

<main class="space-y-6">
  <header class="flex flex-wrap items-center justify-between gap-3">
    <div>
      <h1 class="text-2xl font-semibold text-gray-900 dark:text-white">{t('Nodes')}</h1>
      <p class="mt-1 text-sm text-gray-600 dark:text-gray-300">
        Registered agents and their most recent heartbeat.
      </p>
    </div>
    <button
      type="button"
      onclick={() => void loadNodes()}
      disabled={isLoading}
      class="rounded bg-blue-600 px-4 py-2 text-white hover:bg-blue-700 disabled:cursor-not-allowed disabled:opacity-50"
    >
      {isLoading ? 'Refreshing…' : 'Refresh nodes'}
    </button>
  </header>

  {#if error}
    <div
      role="alert"
      class="rounded border border-red-300 bg-red-50 px-4 py-3 text-red-800 dark:border-red-800 dark:bg-red-950 dark:text-red-200"
    >
      <p>{error}</p>
      <button type="button" onclick={() => void loadNodes()} class="mt-2 underline">
        {t('Retry')}
      </button>
    </div>
  {/if}

  <section
    aria-labelledby="nodes-list-heading"
    class="overflow-hidden rounded-lg border border-gray-200 bg-white shadow-sm dark:border-gray-700 dark:bg-gray-800"
  >
    <h2 id="nodes-list-heading" class="sr-only">Registered nodes</h2>
    {#if isLoading && nodes.length === 0}
      <p role="status" class="p-6 text-gray-600 dark:text-gray-300">Loading nodes…</p>
    {:else if error && nodes.length === 0}
      <!-- error alert shown above -->
    {:else if nodes.length === 0}
      <div class="p-6">
        <p class="font-medium text-gray-900 dark:text-white">{t('No nodes registered yet.')}</p>
        <p class="mt-1 text-sm text-gray-600 dark:text-gray-300">
          A running FusionPanel agent will appear here after it registers with the API.
        </p>
      </div>
    {:else}
      <div class="overflow-x-auto">
        <table class="min-w-full divide-y divide-gray-200 text-left dark:divide-gray-700">
          <thead class="bg-gray-50 text-xs uppercase tracking-wide text-gray-500 dark:bg-gray-900 dark:text-gray-400">
            <tr>
              <th scope="col" class="px-5 py-3">{t('Node')}</th>
              <th scope="col" class="px-5 py-3">{t('Status')}</th>
              <th scope="col" class="px-5 py-3">Scope &amp; Eligibility</th>
              <th scope="col" class="px-5 py-3">{t('Last heartbeat')}</th>
              <th scope="col" class="px-5 py-3">{t('Registered')}</th>
              <th scope="col" class="px-5 py-3"><span class="sr-only">{t('Actions')}</span></th>
            </tr>
          </thead>
          <tbody class="divide-y divide-gray-200 dark:divide-gray-700">
            {#each nodes as node (node.node_id)}
              {@const isRevoked = Boolean(node.revoked || node.state === 'revoked')}
              {@const isEligible = node.eligible !== false && !isRevoked}
              <tr>
                <td class="px-5 py-4">
                  <div class="font-medium text-gray-900 dark:text-white">{node.name}</div>
                  <div class="mt-1 font-mono text-xs text-gray-500 dark:text-gray-400">{node.node_id}</div>
                </td>
                <td class="px-5 py-4">
                  <span
                    class={`inline-flex rounded-full px-2.5 py-1 text-xs font-medium ${
                      isRevoked
                        ? 'bg-red-100 text-red-800 dark:bg-red-900 dark:text-red-200'
                        : node.state === 'online'
                          ? 'bg-green-100 text-green-800 dark:bg-green-900 dark:text-green-200'
                          : 'bg-gray-100 text-gray-700 dark:bg-gray-700 dark:text-gray-200'
                    }`}
                  >
                    {node.state}
                  </span>
                </td>
                <td class="px-5 py-4 text-xs text-gray-700 dark:text-gray-200">
                  <span class="rounded bg-gray-100 px-2 py-0.5 font-mono dark:bg-gray-700">
                    {node.scope ?? 'general'}
                  </span>{' '}
                  <span class={isEligible ? 'text-green-700 dark:text-green-300' : 'text-amber-700 dark:text-amber-300'}>
                    {isEligible ? 'eligible' : 'drained'}
                  </span>
                </td>
                <td class="px-5 py-4 text-sm text-gray-700 dark:text-gray-200">{formatDate(node.last_heartbeat)}</td>
                <td class="px-5 py-4 text-sm text-gray-700 dark:text-gray-200">{formatDate(node.created_at)}</td>
                <td class="px-5 py-4 text-right space-x-2">
                  {#if !isRevoked}
                    <button
                      type="button"
                      onclick={() => void api.setNodeEligibility(node.node_id, !isEligible).then(loadNodes)}
                      class="rounded border border-gray-300 px-2.5 py-1 text-xs font-medium text-gray-700 hover:bg-gray-50 dark:border-gray-600 dark:text-gray-200 dark:hover:bg-gray-700"
                    >
                      {isEligible ? 'Drain' : 'Enable'}
                    </button>
                    <button
                      type="button"
                      onclick={() => void api.revokeNode(node.node_id).then(loadNodes)}
                      class="rounded border border-red-300 px-2.5 py-1 text-xs font-medium text-red-700 hover:bg-red-50 dark:border-red-800 dark:text-red-300 dark:hover:bg-red-950"
                    >
                      {t('Revoke')}
                    </button>
                  {/if}
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/if}
  </section>

  <Sprint29Panels panel="ha" />
  <Sprint33Panels />
</main>

<script lang="ts">
  import { locale, t } from '$lib/localization';
  import type { WebsiteRecord } from '$lib/api';

  interface Props {
    sites: WebsiteRecord[];
    pendingSiteIds: string[];
    onSelectSite: (site: WebsiteRecord) => void;
    onDeleteSite: (site: WebsiteRecord) => void;
  }

  let { sites, pendingSiteIds, onSelectSite, onDeleteSite }: Props = $props();

  const siteStateLabel: Record<WebsiteRecord['state'], string> = {
    provisioning: 'Provisioning',
    active: 'Active',
    failed: 'Failed',
    deleting: 'Deleting',
  };

  let confirmingSiteId = $state<string | null>(null);
</script>

{#if sites.length === 0}
  <p class="py-8 text-center text-gray-600 dark:text-gray-300">No websites found.</p>
{:else}
  <div class="overflow-x-auto rounded-lg border border-gray-200 bg-white dark:border-gray-700 dark:bg-gray-800">
    <table class="min-w-full divide-y divide-gray-200 dark:divide-gray-700">
      <thead class="bg-gray-50 dark:bg-gray-900">
        <tr>
          <th scope="col" class="px-4 py-3 text-left text-sm font-semibold">Domain</th>
          <th scope="col" class="px-4 py-3 text-left text-sm font-semibold">Type</th>
          <th scope="col" class="px-4 py-3 text-left text-sm font-semibold">Configuration</th>
          <th scope="col" class="px-4 py-3 text-left text-sm font-semibold">TLS / SSL</th>
          <th scope="col" class="px-4 py-3 text-left text-sm font-semibold">PHP-FPM</th>
          <th scope="col" class="px-4 py-3 text-left text-sm font-semibold">{t('State', $locale)}</th>
          <th scope="col" class="px-4 py-3 text-left text-sm font-semibold">{t('Actions', $locale)}</th>
        </tr>
      </thead>
      <tbody class="divide-y divide-gray-200 dark:divide-gray-700">
        {#each sites as site (site.id)}
          {@const isPending =
            pendingSiteIds.includes(site.id) ||
            site.state === 'provisioning' ||
            site.state === 'deleting'}
          {@const isConfirmingDelete = confirmingSiteId === site.id}
          {@const configuration =
            site.kind === 'static'
              ? `Document root: ${site.document_root}`
              : site.kind === 'managed_runtime'
                ? `Runtime: ${site.runtime} ${site.runtime_version} (:${site.port})`
                : `Upstream: ${site.upstream_url}`}
          <tr>
            <th scope="row" class="px-4 py-4 text-left font-medium text-gray-900 dark:text-white">
              {site.domain}
            </th>
            <td class="px-4 py-4 text-sm text-gray-700 dark:text-gray-200">
              {site.kind === 'static'
                ? 'Static'
                : site.kind === 'managed_runtime'
                  ? 'Managed runtime'
                  : 'Reverse proxy'}
            </td>
            <td class="max-w-sm break-all px-4 py-4 text-sm text-gray-700 dark:text-gray-200">
              {configuration}
            </td>
            <td class="px-4 py-4 text-sm text-gray-600 dark:text-gray-300">Deferred to Sprint 4</td>
            <td class="px-4 py-4 text-sm text-gray-600 dark:text-gray-300">Deferred</td>
            <td class="px-4 py-4 text-sm">
              <span
                role="status"
                aria-label={`${site.domain} state: ${siteStateLabel[site.state]}`}
                class={`rounded-full px-2.5 py-1 text-xs font-medium ${
                  site.state === 'active'
                    ? 'bg-green-100 text-green-800 dark:bg-green-900 dark:text-green-200'
                    : site.state === 'failed'
                      ? 'bg-red-100 text-red-800 dark:bg-red-900 dark:text-red-200'
                      : 'bg-blue-100 text-blue-800 dark:bg-blue-900 dark:text-blue-200'
                }`}
              >
                {siteStateLabel[site.state]}
              </span>
              {#if site.last_error}
                <p class="mt-2 max-w-sm text-sm text-red-700 dark:text-red-300">{site.last_error}</p>
              {/if}
            </td>
            <td class="px-4 py-4">
              {#if isConfirmingDelete}
                <div
                  role="group"
                  aria-label={`Confirm deletion of ${site.domain}`}
                  class="flex flex-wrap gap-2"
                >
                  <button
                    type="button"
                    onclick={() => {
                      confirmingSiteId = null;
                      onDeleteSite(site);
                    }}
                    disabled={isPending}
                    class="rounded bg-red-700 px-3 py-2 text-sm font-medium text-white hover:bg-red-800 disabled:cursor-not-allowed disabled:opacity-50"
                  >
                    Confirm delete
                  </button>
                  <button
                    type="button"
                    onclick={() => (confirmingSiteId = null)}
                    class="rounded border border-gray-300 px-3 py-2 text-sm hover:bg-gray-50 dark:border-gray-600 dark:hover:bg-gray-700"
                  >
                    {t('Cancel', $locale)}
                  </button>
                </div>
              {:else}
                <div class="flex flex-wrap gap-2">
                  <button
                    type="button"
                    onclick={() => onSelectSite(site)}
                    class="rounded border border-gray-300 px-3 py-2 text-sm hover:bg-gray-50 dark:border-gray-600 dark:hover:bg-gray-700"
                  >
                    View details for {site.domain}
                  </button>
                  <button
                    type="button"
                    onclick={() => (confirmingSiteId = site.id)}
                    disabled={isPending}
                    class="rounded border border-red-300 px-3 py-2 text-sm text-red-700 hover:bg-red-50 disabled:cursor-not-allowed disabled:opacity-50 dark:border-red-800 dark:text-red-300 dark:hover:bg-red-950"
                  >
                    Delete {site.domain}
                  </button>
                </div>
              {/if}
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
{/if}

<script lang="ts">
  import { locale, t } from '$lib/localization';
  import type {
    BackupRecord,
    BackupState,
    DatabaseRecord,
    WebsiteRecord,
  } from '$lib/api';

  interface Props {
    backups: BackupRecord[];
    sites: WebsiteRecord[];
    databases: DatabaseRecord[];
    onRestoreClick: (backup: BackupRecord) => void;
    loading?: boolean;
  }

  let { backups, sites, databases, onRestoreClick, loading = false }: Props = $props();

  const STATE_BADGE_CLASSES: Record<BackupState, string> = {
    creating: 'bg-amber-950/60 text-amber-300 border-amber-800',
    ready: 'bg-emerald-950/60 text-emerald-300 border-emerald-800',
    restoring: 'bg-sky-950/60 text-sky-300 border-sky-800',
    failed: 'bg-red-950/60 text-red-300 border-red-800',
  };

  function formatTargetSummary(
    backup: BackupRecord,
    siteList: WebsiteRecord[],
    dbList: DatabaseRecord[],
  ): string {
    const { target } = backup;
    if (!target) return 'Unknown target';
    if (target.kind === 'site') {
      const site = siteList.find((item) => item.id === target.site_id);
      return `Site: ${site ? site.domain : target.site_id}`;
    }
    if (target.kind === 'database') {
      const db = dbList.find((item) => item.id === target.database_id);
      return `Database: ${db ? `${db.name} (${db.engine})` : target.database_id}`;
    }
    const site = siteList.find((item) => item.id === target.site_id);
    const db = dbList.find((item) => item.id === target.database_id);
    return `Bundle: ${site ? site.domain : target.site_id} + ${db ? db.name : target.database_id}`;
  }
</script>

{#if loading}
  <div class="p-8 text-center text-slate-400">Loading backup archives...</div>
{:else if backups.length === 0}
  <div class="p-12 text-center bg-slate-900 border border-slate-800 rounded-lg">
    <p class="text-slate-400 mb-2">No backups found.</p>
    <p class="text-slate-500 text-sm">
      Create an on-demand backup of a site, database, or bundle to get started.
    </p>
  </div>
{:else}
  <div class="bg-slate-900 border border-slate-800 rounded-lg overflow-hidden">
    <table class="w-full text-left border-collapse">
      <thead>
        <tr class="border-b border-slate-800 bg-slate-950/50 text-xs font-medium text-slate-400 uppercase tracking-wider">
          <th class="py-3 px-4">Archive</th>
          <th class="py-3 px-4">Target</th>
          <th class="py-3 px-4">Destination</th>
          <th class="py-3 px-4">{t('State', $locale)}</th>
          <th class="py-3 px-4">Manifest SHA-256</th>
          <th class="py-3 px-4">{t('Created', $locale)}</th>
          <th class="py-3 px-4 text-right">{t('Actions', $locale)}</th>
        </tr>
      </thead>
      <tbody class="divide-y divide-slate-800/60 text-sm">
        {#each backups as backup (backup.id)}
          <tr class="hover:bg-slate-800/30 transition-colors">
            <td class="py-3 px-4 font-mono text-xs text-slate-200">
              <div>{backup.archive_key}</div>
              <div class="text-[11px] text-slate-500">{backup.id}</div>
            </td>
            <td class="py-3 px-4 text-slate-200">
              {formatTargetSummary(backup, sites, databases)}
            </td>
            <td class="py-3 px-4">
              <div class="flex flex-col gap-0.5">
                <span class="inline-flex w-fit items-center px-2 py-0.5 rounded text-xs font-medium bg-slate-800 text-slate-200 border border-slate-700 uppercase">
                  {backup.destination_kind}
                </span>
                <span class="text-xs text-slate-400 font-mono truncate max-w-xs" title={backup.destination_summary}>
                  {backup.destination_summary}
                </span>
              </div>
            </td>
            <td class="py-3 px-4">
              <span
                class={`inline-flex items-center px-2 py-0.5 rounded text-xs font-medium border ${STATE_BADGE_CLASSES[backup.state]}`}
              >
                {backup.state}
              </span>
              {#if backup.last_error}
                <p class="text-xs text-red-400 mt-1 max-w-xs" title={backup.last_error}>
                  {backup.last_error}
                </p>
              {/if}
            </td>
            <td class="py-3 px-4 font-mono text-xs text-slate-400">
              {#if backup.manifest_sha256}
                <span title={backup.manifest_sha256}>
                  {backup.manifest_sha256.slice(0, 12)}...
                </span>
              {:else}
                <span class="text-slate-600">—</span>
              {/if}
            </td>
            <td class="py-3 px-4 text-slate-400 text-xs">
              {backup.created_at ? new Date(backup.created_at).toLocaleString() : '—'}
            </td>
            <td class="py-3 px-4 text-right">
              <button
                type="button"
                disabled={backup.state !== 'ready'}
                onclick={() => onRestoreClick(backup)}
                class="text-xs font-medium px-3 py-1.5 rounded bg-slate-800 hover:bg-slate-700 disabled:opacity-40 disabled:cursor-not-allowed text-slate-200 border border-slate-700 transition-colors"
              >
                Restore
              </button>
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
{/if}

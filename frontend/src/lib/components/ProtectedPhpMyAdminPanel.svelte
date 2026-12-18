<script lang="ts">
  import { api, type DatabaseRecord } from '$lib/api';
  import { locale, t } from '$lib/localization';
  import type { PhpMyAdminAuditEntry, PhpMyAdminSessionRecord } from '$lib/types/php_ext';

  interface Props {
    databases: DatabaseRecord[];
  }

  let { databases }: Props = $props();

  let mariaDbs = $derived(databases.filter((db) => db.engine === 'mariadb'));
  let selectedDbId = $state('');
  let allowedCidr = $state('203.0.113.0/24');
  let ttlMinutes = $state(15);
  let sessions = $state<PhpMyAdminSessionRecord[]>([]);
  let auditLogs = $state<PhpMyAdminAuditEntry[]>([]);
  let launchToken = $state<string | null>(null);
  let err = $state<string | null>(null);

  function loadSessions() {
    api
      .listPhpMyAdminSessions()
      .then((res) => {
        sessions = res.sessions;
        auditLogs = res.audit_logs;
      })
      .catch(() => {
        sessions = [];
        auditLogs = [];
      });
  }

  $effect(() => {
    const dbs = mariaDbs;
    if (!selectedDbId && dbs.length > 0) {
      selectedDbId = dbs[0].id;
    }
    if (databases.length >= 0) {
      loadSessions();
    }
  });

  async function handleCreateSession(e: SubmitEvent) {
    e.preventDefault();
    if (!selectedDbId) return;
    err = null;
    launchToken = null;
    try {
      const res = await api.createPhpMyAdminSession(selectedDbId, {
        allowed_cidr: allowedCidr,
        ttl_minutes: ttlMinutes,
      });
      launchToken = res.launch_token;
      loadSessions();
    } catch (e) {
      err = e instanceof Error ? e.message : 'Failed to create phpMyAdmin session.';
    }
  }

  async function handleRevoke(sessionId: string) {
    err = null;
    try {
      await api.revokePhpMyAdminSession(sessionId);
      loadSessions();
    } catch (e) {
      err = e instanceof Error ? e.message : 'Failed to revoke session.';
    }
  }
</script>

{#if mariaDbs.length > 0}
  <section class="mt-6 p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
    <h2 class="text-lg font-semibold text-gray-900 dark:text-white">
      Protected phpMyAdmin Access
    </h2>

    {#if err}
      <div class="text-xs text-red-600 dark:text-red-400">{err}</div>
    {/if}

    {#if launchToken}
      <div class="p-2.5 rounded border border-amber-300 bg-amber-50 dark:bg-amber-950 text-xs text-amber-900 dark:text-amber-200">
        One-time Launch Token (shown once): <code class="font-mono font-bold">{launchToken}</code>
      </div>
    {/if}

    <form onsubmit={handleCreateSession} class="flex flex-wrap gap-2 items-end">
      <select
        aria-label="phpMyAdmin Database"
        bind:value={selectedDbId}
        class="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      >
        {#each mariaDbs as db (db.id)}
          <option value={db.id}>
            {db.name} ({db.engine})
          </option>
        {/each}
      </select>
      <input
        type="text"
        aria-label="Allowed CIDR"
        bind:value={allowedCidr}
        placeholder="203.0.113.0/24"
        class="px-2.5 py-1.5 text-sm font-mono rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      />
      <input
        type="number"
        aria-label="TTL Minutes"
        bind:value={ttlMinutes}
        min={1}
        max={240}
        class="w-24 px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      />
      <button
        type="submit"
        class="px-3 py-1.5 text-sm font-medium rounded brand-button text-white"
      >
        Create Session
      </button>
    </form>

    {#if sessions.length > 0}
      <ul class="divide-y divide-gray-200 dark:divide-gray-700 text-xs">
        {#each sessions as s (s.id)}
          <li class="py-2 flex flex-wrap items-center justify-between gap-2">
            <span class="text-gray-800 dark:text-gray-200">
              <strong>{s.database_name}</strong> · {s.allowed_cidr} · {s.status} · {s.token_hint}
            </span>
            {#if s.status === 'active'}
              <button
                type="button"
                onclick={() => void handleRevoke(s.id)}
                class="px-2 py-1 rounded bg-red-600 text-white hover:bg-red-700"
              >{t('Revoke', $locale)}</button>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}

    {#if auditLogs.length > 0}
      <div class="text-xs text-gray-600 dark:text-gray-400">
        Recent Audit Events: {auditLogs.slice(0, 3).map((a) => `${a.action} (${a.detail})`).join(' · ')}
      </div>
    {/if}
  </section>
{/if}

<script lang="ts">
  import { api } from '$lib/api';
  import type { MailDomainRecord } from '$lib/types';
  import type { MailDeliveryLog, MailSecurityPolicy } from '$lib/types/net_db_ext';

  interface Props {
    domains: MailDomainRecord[];
  }

  let { domains }: Props = $props();

  let selectedDomainId = $state('');
  let policy = $state<MailSecurityPolicy | null>(null);
  let logs = $state<MailDeliveryLog[]>([]);
  let rspamd = $state(true);
  let relayHost = $state('');
  let webmailUrl = $state('');
  let notice = $state<string | null>(null);

  $effect(() => {
    if (!selectedDomainId && domains.length > 0) {
      selectedDomainId = domains[0].id;
    }
  });

  $effect(() => {
    const domainId = selectedDomainId;
    if (!domainId) return;
    api
      .getMailPolicy(domainId)
      .then((p) => {
        policy = p;
        if (p) {
          rspamd = p.rspamd_enabled;
          relayHost = p.relay_host ?? '';
          webmailUrl = p.webmail_url ?? '';
        }
      })
      .catch(() => {
        policy = null;
      });
    api.listMailLogs(domainId).then((res) => (logs = res)).catch(() => (logs = []));
  });

  async function handleSavePolicy(e: SubmitEvent) {
    e.preventDefault();
    if (!selectedDomainId) return;
    const updated = await api.updateMailPolicy(selectedDomainId, {
      rspamd_enabled: rspamd,
      spam_reject_score: policy?.spam_reject_score ?? 15,
      greylist_enabled: policy?.greylist_enabled ?? true,
      relay_host: relayHost.trim() || undefined,
      webmail_url: webmailUrl.trim() || undefined,
    });
    policy = updated;
    notice = 'Mail security & relay policy saved.';
  }
</script>

{#if domains.length > 0}
  <section class="mt-6 p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h2 class="text-lg font-semibold text-gray-900 dark:text-white">
        Antispam (Rspamd), SMTP Relay, Webmail & Logs
      </h2>
      <select
        bind:value={selectedDomainId}
        class="px-2.5 py-1 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      >
        {#each domains as d (d.id)}
          <option value={d.id}>
            {d.domain}
          </option>
        {/each}
      </select>
    </div>

    {#if notice}
      <div class="text-xs text-green-600 dark:text-green-400">{notice}</div>
    {/if}

    <form onsubmit={handleSavePolicy} class="grid grid-cols-1 sm:grid-cols-4 gap-2 items-center">
      <label class="inline-flex items-center gap-2 text-xs text-gray-700 dark:text-gray-300">
        <input type="checkbox" bind:checked={rspamd} />
        Rspamd Antispam
      </label>
      <input
        type="text"
        bind:value={relayHost}
        placeholder="SMTP Relay Host"
        class="px-2.5 py-1 text-xs rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      />
      <input
        type="url"
        bind:value={webmailUrl}
        placeholder="https://webmail.example.com"
        class="px-2.5 py-1 text-xs rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      />
      <button
        type="submit"
        class="px-3 py-1 text-xs font-medium rounded brand-button text-white"
      >
        Save Mail Policy
      </button>
    </form>

    <div class="text-xs text-gray-500 dark:text-gray-400">
      {logs.length === 0 ? 'No mail delivery logs recorded.' : `${logs.length} delivery log entries.`}
    </div>
  </section>
{/if}

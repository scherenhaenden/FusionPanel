<script lang="ts">
  import { onMount } from 'svelte';
  import { api, type DatabaseRecord, type DnsZoneRecord } from '$lib/api';
  import type { MailDomainRecord } from '$lib/types';
  import type {
    DatabaseSchemaResponse,
    DnssecKeyRecord,
    DnsZoneTemplate,
    MailDeliveryLog,
    MailSecurityPolicy,
  } from '$lib/types/net_db_ext';

  interface Props {
    panel?: 'database' | 'dnssec' | 'mail' | 'all';
    databases?: DatabaseRecord[];
    zones?: DnsZoneRecord[];
    domains?: MailDomainRecord[];
  }

  let { panel = 'all', databases = [], zones = [], domains = [] }: Props = $props();

  // DatabaseExplorerPanel state
  let selectedDbId = $state('');
  let schema = $state<DatabaseSchemaResponse | null>(null);
  let query = $state('SELECT 1');
  let rows = $state<Array<Record<string, unknown>>>([]);
  let dbErr = $state<string | null>(null);

  $effect(() => {
    if (!selectedDbId && databases.length > 0) {
      selectedDbId = databases[0].id;
    }
  });

  async function handleLoadSchema() {
    if (!selectedDbId) return;
    dbErr = null;
    try {
      schema = await api.getDatabaseSchema(selectedDbId);
    } catch (e) {
      dbErr = e instanceof Error ? e.message : 'Failed to load schema.';
    }
  }

  async function handleRunQuery(e: SubmitEvent) {
    e.preventDefault();
    if (!selectedDbId) return;
    dbErr = null;
    try {
      const res = await api.runReadonlyDatabaseQuery(selectedDbId, query);
      rows = res.rows;
    } catch (e) {
      dbErr = e instanceof Error ? e.message : 'Query rejected.';
    }
  }

  // DnssecTemplatesPanel state
  let selectedZoneId = $state('');
  let keys = $state<DnssecKeyRecord[]>([]);
  let templates = $state<DnsZoneTemplate[]>([]);
  let tplName = $state('');
  let dnsNotice = $state<string | null>(null);

  onMount(() => {
    if (panel === 'dnssec' || panel === 'all') {
      api
        .listDnsTemplates()
        .then((res) => {
          templates = res;
        })
        .catch(() => {
          templates = [];
        });
    }
  });

  $effect(() => {
    if (!selectedZoneId && zones.length > 0) {
      selectedZoneId = zones[0].id;
    }
  });

  $effect(() => {
    const zoneId = selectedZoneId;
    if (!zoneId) return;
    api
      .listDnssecKeys(zoneId)
      .then((res) => {
        keys = res;
      })
      .catch(() => {
        keys = [];
      });
  });

  async function handleSignZone() {
    if (!selectedZoneId) return;
    const k = await api.signDnsZone(selectedZoneId);
    keys = [k, ...keys];
    dnsNotice = `Zone signed (tag ${k.key_tag}).`;
  }

  async function handleRolloverKey() {
    if (!selectedZoneId) return;
    const k = await api.rolloverDnssecKey(selectedZoneId);
    keys = [k, ...keys];
    dnsNotice = `DNSSEC key rolled over (new tag ${k.key_tag}).`;
  }

  async function handleSaveTemplate(e: SubmitEvent) {
    e.preventDefault();
    const tpl = await api.createDnsTemplate({
      name: tplName.trim(),
      records: [{ record_type: 'A', name: '@', value: '203.0.113.10', ttl: 300 }],
    });
    templates = [tpl, ...templates];
    tplName = '';
    dnsNotice = `Template ${tpl.name} saved.`;
  }

  async function handleApplyTemplate(tpl: DnsZoneTemplate) {
    if (!selectedZoneId) return;
    const r = await api.applyDnsTemplate(selectedZoneId, tpl.id);
    dnsNotice = `Applied ${tpl.name} (${r.records_count} records).`;
  }

  // MailPolicyLogsPanel state
  let selectedDomainId = $state('');
  let policy = $state<MailSecurityPolicy | null>(null);
  let logs = $state<MailDeliveryLog[]>([]);
  let rspamd = $state(true);
  let relayHost = $state('');
  let webmailUrl = $state('');
  let mailNotice = $state<string | null>(null);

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
    api
      .listMailLogs(domainId)
      .then((res) => {
        logs = res;
      })
      .catch(() => {
        logs = [];
      });
  });

  async function handleSaveMailPolicy(e: SubmitEvent) {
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
    mailNotice = 'Mail security & relay policy saved.';
  }
</script>

{#if (panel === 'database' || panel === 'all') && databases.length > 0}
  <section class="mt-6 p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h2 class="text-lg font-semibold text-gray-900 dark:text-white">Read-Only SQL &amp; Schema Explorer</h2>
      <div class="flex items-center gap-2">
        <select
          bind:value={selectedDbId}
          class="px-2.5 py-1 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        >
          {#each databases as db (db.id)}
            <option value={db.id}>
              {db.name} ({db.engine})
            </option>
          {/each}
        </select>
        <button
          type="button"
          onclick={() => void handleLoadSchema()}
          class="px-3 py-1 text-sm rounded bg-gray-100 hover:bg-gray-200 dark:bg-gray-700 dark:text-white"
        >
          Inspect Schema
        </button>
      </div>
    </div>

    {#if dbErr}
      <div class="text-xs text-red-600 dark:text-red-400">{dbErr}</div>
    {/if}

    {#if schema}
      <div class="text-xs text-gray-600 dark:text-gray-300">
        Tables ({schema.tables.length}): {schema.tables.map((t) => t.table_name).join(', ')}
      </div>
    {/if}

    <form onsubmit={handleRunQuery} class="flex gap-2">
      <input
        type="text"
        bind:value={query}
        placeholder="SELECT 1"
        class="flex-1 px-3 py-1.5 text-sm font-mono rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      />
      <button
        type="submit"
        class="px-3 py-1.5 text-sm font-medium rounded brand-button text-white"
      >
        Run Read-Only
      </button>
    </form>

    {#if rows.length > 0}
      <pre class="p-2 rounded bg-gray-50 dark:bg-gray-900 text-xs overflow-x-auto text-gray-800 dark:text-gray-200">{JSON.stringify(rows, null, 2)}</pre>
    {/if}
  </section>
{/if}

{#if (panel === 'dnssec' || panel === 'all') && zones.length > 0}
  <section class="mt-6 p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h2 class="text-lg font-semibold text-gray-900 dark:text-white">DNSSEC &amp; Zone Templates</h2>
      <select
        bind:value={selectedZoneId}
        class="px-2.5 py-1 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      >
        {#each zones as z (z.id)}
          <option value={z.id}>
            {z.domain}
          </option>
        {/each}
      </select>
    </div>

    {#if dnsNotice}
      <div class="text-xs text-green-600 dark:text-green-400">{dnsNotice}</div>
    {/if}

    <div class="flex flex-wrap gap-2">
      <button
        type="button"
        onclick={() => void handleSignZone()}
        class="px-3 py-1.5 text-xs font-medium rounded bg-blue-600 text-white hover:bg-blue-700"
      >
        Sign Zone (DNSSEC)
      </button>
      <button
        type="button"
        onclick={() => void handleRolloverKey()}
        class="px-3 py-1.5 text-xs font-medium rounded bg-indigo-600 text-white hover:bg-indigo-700"
      >
        Rollover Key
      </button>
    </div>

    {#if keys.length > 0}
      <div class="text-xs space-y-1">
        {#each keys.slice(0, 3) as k (k.id)}
          <div class="font-mono text-gray-700 dark:text-gray-300">
            [{k.state}] {k.algorithm} tag={k.key_tag}
          </div>
        {/each}
      </div>
    {/if}

    <form onsubmit={handleSaveTemplate} class="flex gap-2 pt-2 border-t dark:border-gray-700">
      <input
        type="text"
        required
        bind:value={tplName}
        placeholder="New template name"
        class="px-2.5 py-1 text-xs rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      />
      <button
        type="submit"
        class="px-3 py-1 text-xs font-medium rounded bg-gray-700 text-white hover:bg-gray-600"
      >
        Save Template
      </button>
    </form>

    {#if templates.length > 0}
      <div class="flex flex-wrap gap-2 text-xs">
        {#each templates as t (t.id)}
          <button
            type="button"
            onclick={() => void handleApplyTemplate(t)}
            class="px-2 py-1 rounded border border-gray-300 dark:border-gray-600 text-gray-800 dark:text-gray-200 hover:bg-gray-100 dark:hover:bg-gray-700"
          >
            Apply: {t.name}
          </button>
        {/each}
      </div>
    {/if}
  </section>
{/if}

{#if (panel === 'mail' || panel === 'all') && domains.length > 0}
  <section class="mt-6 p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h2 class="text-lg font-semibold text-gray-900 dark:text-white">
        Antispam (Rspamd), SMTP Relay, Webmail &amp; Logs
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

    {#if mailNotice}
      <div class="text-xs text-green-600 dark:text-green-400">{mailNotice}</div>
    {/if}

    <form onsubmit={handleSaveMailPolicy} class="grid grid-cols-1 sm:grid-cols-4 gap-2 items-center">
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

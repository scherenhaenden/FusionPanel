<script lang="ts">
  import { onMount } from 'svelte';
  import { api, type DnsZoneRecord } from '$lib/api';
  import type { DnssecKeyRecord, DnsZoneTemplate } from '$lib/types/net_db_ext';

  interface Props {
    zones: DnsZoneRecord[];
  }

  let { zones }: Props = $props();

  let selectedZoneId = $state('');
  let keys = $state<DnssecKeyRecord[]>([]);
  let templates = $state<DnsZoneTemplate[]>([]);
  let tplName = $state('');
  let notice = $state<string | null>(null);

  onMount(() => {
    api.listDnsTemplates().then((res) => (templates = res)).catch(() => (templates = []));
  });

  $effect(() => {
    if (!selectedZoneId && zones.length > 0) {
      selectedZoneId = zones[0].id;
    }
  });

  $effect(() => {
    const zId = selectedZoneId;
    if (!zId) return;
    api.listDnssecKeys(zId).then((res) => (keys = res)).catch(() => (keys = []));
  });

  async function handleSignZone() {
    if (!selectedZoneId) return;
    const k = await api.signDnsZone(selectedZoneId);
    keys = [k, ...keys];
    notice = `Zone signed (tag ${k.key_tag}).`;
  }

  async function handleRolloverKey() {
    if (!selectedZoneId) return;
    const k = await api.rolloverDnssecKey(selectedZoneId);
    keys = [k, ...keys];
    notice = `DNSSEC key rolled over (new tag ${k.key_tag}).`;
  }

  async function handleCreateTemplate(e: SubmitEvent) {
    e.preventDefault();
    const tpl = await api.createDnsTemplate({
      name: tplName.trim(),
      records: [{ record_type: 'A', name: '@', value: '203.0.113.10', ttl: 300 }],
    });
    templates = [tpl, ...templates];
    tplName = '';
    notice = `Template ${tpl.name} saved.`;
  }

  async function handleApplyTemplate(tpl: DnsZoneTemplate) {
    if (!selectedZoneId) return;
    const r = await api.applyDnsTemplate(selectedZoneId, tpl.id);
    notice = `Applied ${tpl.name} (${r.records_count} records).`;
  }
</script>

{#if zones.length > 0}
  <section class="mt-6 p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h2 class="text-lg font-semibold text-gray-900 dark:text-white">DNSSEC & Zone Templates</h2>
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

    {#if notice}
      <div class="text-xs text-green-600 dark:text-green-400">{notice}</div>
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

    <form onsubmit={handleCreateTemplate} class="flex gap-2 pt-2 border-t dark:border-gray-700">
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
        {#each templates as tpl (tpl.id)}
          <button
            type="button"
            onclick={() => void handleApplyTemplate(tpl)}
            class="px-2 py-1 rounded border border-gray-300 dark:border-gray-600 text-gray-800 dark:text-gray-200 hover:bg-gray-100 dark:hover:bg-gray-700"
          >
            Apply: {tpl.name}
          </button>
        {/each}
      </div>
    {/if}
  </section>
{/if}

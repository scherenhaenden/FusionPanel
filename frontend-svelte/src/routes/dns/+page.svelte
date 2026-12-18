<script lang="ts">
  import { onMount } from 'svelte';
  import {
    api,
    type DnsRecordEntry,
    type DnsRecordType,
    type DnsZoneRecord,
    type DnsZoneState,
  } from '$lib/api';
  import { locale, t } from '$lib/localization';
  import DnssecTemplatesPanel from '$lib/components/DnssecTemplatesPanel.svelte';

  const STATE_BADGE: Record<DnsZoneState, string> = {
    provisioning: 'bg-amber-950/60 text-amber-300 border-amber-800',
    ready: 'bg-emerald-950/60 text-emerald-300 border-emerald-800',
    failed: 'bg-red-950/60 text-red-300 border-red-800',
    deleting: 'bg-slate-800 text-slate-300 border-slate-700',
  };

  let zones = $state<DnsZoneRecord[]>([]);
  let selectedZoneId = $state<string | null>(null);
  let selectedZone = $state<DnsZoneRecord | null>(null);
  let records = $state<DnsRecordEntry[]>([]);
  let loading = $state(true);
  let error = $state<string | null>(null);

  // Create zone form
  let isCreateOpen = $state(false);
  let newDomain = $state('');
  let newDefaultTtl = $state('300');

  // Record form (create or edit)
  let editingRecordId = $state<string | null>(null);
  let recName = $state('@');
  let recType = $state<DnsRecordType>('A');
  let recValue = $state('');
  let recTtl = $state('300');
  let recPriority = $state('10');

  // DKIM quick-sync form
  let dkimSelector = $state('default');
  let dkimValue = $state('');
  let dkimTtl = $state('300');

  // Propagation probe form
  let probeName = $state('default._domainkey');
  let probeType = $state<DnsRecordType>('TXT');
  let probeSubstring = $state('v=DKIM1;');

  async function loadZones() {
    try {
      const list = await api.getDnsZones();
      const normalized = Array.isArray(list) ? list : [];
      zones = normalized;
      error = null;
      selectedZoneId = selectedZoneId ?? (normalized[0]?.id ?? null);
    } catch (err) {
      error = err instanceof Error ? err.message : 'Failed to load DNS zones.';
    } finally {
      loading = false;
    }
  }

  async function loadZoneDetail(zoneId: string) {
    try {
      const detail = await api.getDnsZone(zoneId);
      selectedZone = detail.zone;
      records = Array.isArray(detail.records) ? detail.records : [];
      zones = zones.map((z) => (z.id === detail.zone.id ? detail.zone : z));
    } catch (err) {
      error = err instanceof Error ? err.message : 'Failed to load DNS zone details.';
    }
  }

  onMount(() => {
    void loadZones();
  });

  $effect(() => {
    const zoneId = selectedZoneId;
    if (zoneId) {
      void loadZoneDetail(zoneId);
    } else {
      selectedZone = null;
      records = [];
    }
  });

  let hasPendingZone = $derived(
    zones.some((z) => z.state === 'provisioning' || z.state === 'deleting'),
  );

  $effect(() => {
    if (!hasPendingZone) return;
    const zoneId = selectedZoneId;
    const timer = window.setInterval(() => {
      void loadZones();
      if (zoneId) {
        void loadZoneDetail(zoneId);
      }
    }, 1500);
    return () => window.clearInterval(timer);
  });

  async function handleCreateZone(e: SubmitEvent) {
    e.preventDefault();
    error = null;
    try {
      const res = await api.createDnsZone({
        domain: newDomain.trim(),
        default_ttl: Number(newDefaultTtl) || 300,
      });
      newDomain = '';
      isCreateOpen = false;
      zones = [res.zone, ...zones];
      selectedZoneId = res.zone.id;
      selectedZone = res.zone;
      records = res.records ?? [];
    } catch (err) {
      error = err instanceof Error ? err.message : 'Failed to create DNS zone.';
    }
  }

  async function handleDeleteZone(zoneId: string) {
    error = null;
    try {
      await api.deleteDnsZone(zoneId);
      await loadZones();
      if (selectedZoneId === zoneId) {
        selectedZoneId = null;
      }
    } catch (err) {
      error = err instanceof Error ? err.message : 'Failed to delete DNS zone.';
    }
  }

  async function handleSubmitRecord(e: SubmitEvent) {
    e.preventDefault();
    if (!selectedZoneId) return;
    error = null;
    const payload = {
      name: recName.trim(),
      record_type: recType,
      value: recValue.trim(),
      ttl: Number(recTtl) || 300,
      ...(recType === 'MX' ? { priority: Number(recPriority) || 10 } : {}),
    };
    try {
      const res = editingRecordId
        ? await api.updateDnsRecord(selectedZoneId, editingRecordId, payload)
        : await api.createDnsRecord(selectedZoneId, payload);
      selectedZone = res.zone;
      if (res.records) records = res.records;
      editingRecordId = null;
      recName = '@';
      recValue = '';
      await loadZones();
    } catch (err) {
      error = err instanceof Error ? err.message : 'Failed to save DNS record.';
    }
  }

  async function handleDeleteRecord(recordId: string) {
    if (!selectedZoneId) return;
    error = null;
    try {
      const res = await api.deleteDnsRecord(selectedZoneId, recordId);
      selectedZone = res.zone;
      if (res.records) records = res.records;
      await loadZones();
    } catch (err) {
      error = err instanceof Error ? err.message : 'Failed to delete DNS record.';
    }
  }

  async function handleSyncDkim(e: SubmitEvent) {
    e.preventDefault();
    if (!selectedZoneId) return;
    error = null;
    try {
      const res = await api.upsertDkimRecord(selectedZoneId, {
        selector: dkimSelector.trim(),
        value: dkimValue.trim(),
        ttl: Number(dkimTtl) || 300,
      });
      selectedZone = res.zone;
      if (res.records) records = res.records;
      await loadZones();
    } catch (err) {
      error = err instanceof Error ? err.message : 'Failed to sync DKIM TXT record.';
    }
  }

  async function handleProbe(e: SubmitEvent) {
    e.preventDefault();
    if (!selectedZoneId) return;
    const zoneId = selectedZoneId;
    error = null;
    try {
      await api.probeDnsZone(zoneId, {
        record_name: probeName.trim(),
        record_type: probeType,
        ...(probeSubstring.trim() ? { expected_substring: probeSubstring.trim() } : {}),
      });
      window.setTimeout(() => {
        void loadZoneDetail(zoneId);
      }, 1500);
    } catch (err) {
      error = err instanceof Error ? err.message : 'Failed to probe DNS propagation.';
    }
  }
</script>

<div class="space-y-6">
  <div class="flex justify-between items-center">
    <div>
      <h2 class="text-xl font-semibold text-white">DNS Zones & DKIM Sync</h2>
      <p class="text-sm text-slate-400">
        Manage authoritative DNS zones, A/AAAA/CNAME/MX/TXT records, DKIM keys, and live propagation probes.
      </p>
    </div>
    <button
      type="button"
      onclick={() => (isCreateOpen = true)}
      class="px-4 py-2 bg-sky-600 hover:bg-sky-500 text-white text-sm font-medium rounded-md"
    >
      Create Zone
    </button>
  </div>

  {#if error}
    <div class="p-3 bg-red-950/60 border border-red-800 rounded text-sm text-red-300">
      {error}
    </div>
  {/if}

  {#if isCreateOpen}
    <div
      class="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4"
      role="dialog"
      aria-modal="true"
      aria-labelledby="create-dns-zone-title"
    >
      <div class="bg-slate-900 border border-slate-800 rounded-lg max-w-md w-full p-6">
        <h3 id="create-dns-zone-title" class="text-lg font-medium text-white mb-4">
          Create DNS Zone
        </h3>
        <form onsubmit={handleCreateZone} class="space-y-4">
          <div>
            <label for="dns-zone-domain" class="block text-sm text-slate-300 mb-1">
              Domain
            </label>
            <input
              id="dns-zone-domain"
              type="text"
              bind:value={newDomain}
              placeholder="example.com"
              required
              class="w-full px-3 py-2 bg-slate-950 border border-slate-800 rounded text-slate-200 text-sm font-mono"
            />
          </div>
          <div>
            <label for="dns-zone-ttl" class="block text-sm text-slate-300 mb-1">
              Default TTL (seconds)
            </label>
            <input
              id="dns-zone-ttl"
              type="number"
              min={30}
              bind:value={newDefaultTtl}
              class="w-full px-3 py-2 bg-slate-950 border border-slate-800 rounded text-slate-200 text-sm font-mono"
            />
          </div>
          <div class="flex justify-end gap-3 pt-2">
            <button
              type="button"
              onclick={() => (isCreateOpen = false)}
              class="px-4 py-2 text-sm text-slate-400 hover:text-slate-200"
            >
              {t('Cancel', $locale)}
            </button>
            <button
              type="submit"
              class="px-4 py-2 bg-sky-600 hover:bg-sky-500 text-white text-sm font-medium rounded"
            >
              Save Zone
            </button>
          </div>
        </form>
      </div>
    </div>
  {/if}

  {#if loading}
    <div class="p-8 text-center text-slate-400">Loading DNS zones...</div>
  {:else if zones.length === 0}
    <div class="p-10 text-center bg-slate-900 border border-slate-800 rounded-lg text-slate-400">
      No DNS zones configured yet.
    </div>
  {:else}
    <div class="grid grid-cols-1 lg:grid-cols-4 gap-6">
      <div class="bg-slate-900 border border-slate-800 rounded-lg p-3 space-y-2">
        <h3 class="text-xs font-semibold text-slate-400 uppercase tracking-wider px-2">
          Zones
        </h3>
        <ul class="space-y-1">
          {#each zones as zone (zone.id)}
            <li>
              <button
                type="button"
                onclick={() => (selectedZoneId = zone.id)}
                class={`w-full text-left px-3 py-2 rounded text-sm flex items-center justify-between ${
                  selectedZoneId === zone.id
                    ? 'bg-slate-800 text-white'
                    : 'text-slate-300 hover:bg-slate-800/50'
                }`}
              >
                <span class="font-mono truncate">{zone.domain}</span>
                <span class={`text-[11px] px-1.5 py-0.5 rounded border ${STATE_BADGE[zone.state]}`}>
                  {zone.state}
                </span>
              </button>
            </li>
          {/each}
        </ul>
      </div>

      {#if selectedZone}
        <div class="lg:col-span-3 space-y-6">
          <div class="bg-slate-900 border border-slate-800 rounded-lg p-4 flex flex-wrap items-center justify-between gap-4">
            <div>
              <div class="flex items-center gap-3">
                <h3 class="text-lg font-mono font-semibold text-white">
                  {selectedZone.domain}
                </h3>
                <span class={`text-xs px-2 py-0.5 rounded border ${STATE_BADGE[selectedZone.state]}`}>
                  {selectedZone.state}
                </span>
              </div>
              <p class="text-xs text-slate-400 mt-1">
                SOA Serial: <span class="font-mono text-slate-200">{selectedZone.serial}</span>
                {' · '}Default TTL: <span class="font-mono text-slate-200">{selectedZone.default_ttl}s</span>
              </p>
              {#if selectedZone.last_probe_result}
                <p class="text-xs text-emerald-300 font-mono mt-1">
                  Last Probe: {selectedZone.last_probe_result}
                </p>
              {/if}
              {#if selectedZone.last_error}
                <p class="text-xs text-red-400 mt-1">{selectedZone.last_error}</p>
              {/if}
            </div>
            <button
              type="button"
              onclick={() => selectedZone && void handleDeleteZone(selectedZone.id)}
              class="px-3 py-1.5 text-xs bg-red-950/60 hover:bg-red-900/70 text-red-300 border border-red-800 rounded"
            >
              Delete Zone
            </button>
          </div>

          <div class="bg-slate-900 border border-slate-800 rounded-lg overflow-hidden">
            <table class="w-full text-left border-collapse">
              <thead>
                <tr class="border-b border-slate-800 bg-slate-950/50 text-xs font-medium text-slate-400 uppercase">
                  <th class="py-2.5 px-4">{t('Name', $locale)}</th>
                  <th class="py-2.5 px-4">Type</th>
                  <th class="py-2.5 px-4">Value</th>
                  <th class="py-2.5 px-4">TTL</th>
                  <th class="py-2.5 px-4 text-right">{t('Actions', $locale)}</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-slate-800/60 text-sm">
                {#if records.length === 0}
                  <tr>
                    <td colspan={5} class="py-6 text-center text-slate-500">
                      No records in this zone yet.
                    </td>
                  </tr>
                {:else}
                  {#each records as rec (rec.id)}
                    <tr class="hover:bg-slate-800/30">
                      <td class="py-2.5 px-4 font-mono text-xs text-slate-200">{rec.name}</td>
                      <td class="py-2.5 px-4 font-mono text-xs text-sky-300">
                        {rec.record_type}{rec.priority !== null ? ` (${rec.priority})` : ''}
                      </td>
                      <td class="py-2.5 px-4 font-mono text-xs text-slate-300 break-all">
                        {rec.value}
                      </td>
                      <td class="py-2.5 px-4 font-mono text-xs text-slate-400">{rec.ttl}s</td>
                      <td class="py-2.5 px-4 text-right space-x-2">
                        <button
                          type="button"
                          onclick={() => {
                            editingRecordId = rec.id;
                            recName = rec.name;
                            recType = rec.record_type;
                            recValue = rec.value;
                            recTtl = String(rec.ttl);
                            if (rec.priority !== null) recPriority = String(rec.priority);
                          }}
                          class="text-xs text-sky-400 hover:text-sky-300"
                        >
                          {t('Edit', $locale)}
                        </button>
                        <button
                          type="button"
                          onclick={() => void handleDeleteRecord(rec.id)}
                          class="text-xs text-red-400 hover:text-red-300"
                        >
                          {t('Delete', $locale)}
                        </button>
                      </td>
                    </tr>
                  {/each}
                {/if}
              </tbody>
            </table>
          </div>

          <div class="grid grid-cols-1 md:grid-cols-2 gap-6">
            <form
              onsubmit={handleSubmitRecord}
              class="bg-slate-900 border border-slate-800 rounded-lg p-4 space-y-3"
            >
              <h4 class="text-sm font-semibold text-white">
                {editingRecordId ? 'Update DNS Record' : 'Add DNS Record'}
              </h4>
              <div class="grid grid-cols-2 gap-3">
                <div>
                  <label for="dns-rec-name" class="block text-xs text-slate-400 mb-1">
                    Record Name
                  </label>
                  <input
                    id="dns-rec-name"
                    type="text"
                    bind:value={recName}
                    placeholder="@ or www"
                    required
                    class="w-full px-2.5 py-1.5 bg-slate-950 border border-slate-800 rounded text-slate-200 text-sm font-mono"
                  />
                </div>
                <div>
                  <label for="dns-rec-type" class="block text-xs text-slate-400 mb-1">
                    Record Type
                  </label>
                  <select
                    id="dns-rec-type"
                    bind:value={recType}
                    class="w-full px-2.5 py-1.5 bg-slate-950 border border-slate-800 rounded text-slate-200 text-sm"
                  >
                    <option value="A">A</option>
                    <option value="AAAA">AAAA</option>
                    <option value="CNAME">CNAME</option>
                    <option value="MX">MX</option>
                    <option value="TXT">TXT</option>
                  </select>
                </div>
              </div>
              <div>
                <label for="dns-rec-value" class="block text-xs text-slate-400 mb-1">
                  Record Value
                </label>
                <input
                  id="dns-rec-value"
                  type="text"
                  bind:value={recValue}
                  placeholder="203.0.113.10"
                  required
                  class="w-full px-2.5 py-1.5 bg-slate-950 border border-slate-800 rounded text-slate-200 text-sm font-mono"
                />
              </div>
              <div class="grid grid-cols-2 gap-3">
                <div>
                  <label for="dns-rec-ttl" class="block text-xs text-slate-400 mb-1">
                    TTL
                  </label>
                  <input
                    id="dns-rec-ttl"
                    type="number"
                    min={30}
                    bind:value={recTtl}
                    class="w-full px-2.5 py-1.5 bg-slate-950 border border-slate-800 rounded text-slate-200 text-sm font-mono"
                  />
                </div>
                {#if recType === 'MX'}
                  <div>
                    <label for="dns-rec-priority" class="block text-xs text-slate-400 mb-1">
                      MX Priority
                    </label>
                    <input
                      id="dns-rec-priority"
                      type="number"
                      min={0}
                      bind:value={recPriority}
                      class="w-full px-2.5 py-1.5 bg-slate-950 border border-slate-800 rounded text-slate-200 text-sm font-mono"
                    />
                  </div>
                {/if}
              </div>
              <div class="flex gap-2">
                <button
                  type="submit"
                  class="px-3 py-1.5 bg-sky-600 hover:bg-sky-500 text-white text-xs font-medium rounded"
                >
                  {editingRecordId ? 'Save Record' : 'Add Record'}
                </button>
                {#if editingRecordId}
                  <button
                    type="button"
                    onclick={() => {
                      editingRecordId = null;
                      recName = '@';
                      recValue = '';
                    }}
                    class="px-3 py-1.5 text-xs text-slate-400 hover:text-slate-200"
                  >
                    Cancel Edit
                  </button>
                {/if}
              </div>
            </form>

            <div class="space-y-6">
              <form
                onsubmit={handleSyncDkim}
                class="bg-slate-900 border border-slate-800 rounded-lg p-4 space-y-3"
              >
                <h4 class="text-sm font-semibold text-white">DKIM TXT Sync</h4>
                <div class="grid grid-cols-2 gap-3">
                  <div>
                    <label for="dkim-selector" class="block text-xs text-slate-400 mb-1">
                      DKIM Selector
                    </label>
                    <input
                      id="dkim-selector"
                      type="text"
                      bind:value={dkimSelector}
                      required
                      class="w-full px-2.5 py-1.5 bg-slate-950 border border-slate-800 rounded text-slate-200 text-sm font-mono"
                    />
                  </div>
                  <div>
                    <label for="dkim-ttl" class="block text-xs text-slate-400 mb-1">
                      DKIM TTL
                    </label>
                    <input
                      id="dkim-ttl"
                      type="number"
                      min={30}
                      bind:value={dkimTtl}
                      class="w-full px-2.5 py-1.5 bg-slate-950 border border-slate-800 rounded text-slate-200 text-sm font-mono"
                    />
                  </div>
                </div>
                <div>
                  <label for="dkim-value" class="block text-xs text-slate-400 mb-1">
                    DKIM TXT Record
                  </label>
                  <input
                    id="dkim-value"
                    type="text"
                    bind:value={dkimValue}
                    placeholder="v=DKIM1; k=rsa; p=MIIBIjAN..."
                    required
                    class="w-full px-2.5 py-1.5 bg-slate-950 border border-slate-800 rounded text-slate-200 text-sm font-mono"
                  />
                </div>
                <button
                  type="submit"
                  class="px-3 py-1.5 bg-indigo-600 hover:bg-indigo-500 text-white text-xs font-medium rounded"
                >
                  Sync DKIM
                </button>
              </form>

              <form
                onsubmit={handleProbe}
                class="bg-slate-900 border border-slate-800 rounded-lg p-4 space-y-3"
              >
                <h4 class="text-sm font-semibold text-white">Propagation Probe</h4>
                <div class="grid grid-cols-2 gap-3">
                  <div>
                    <label for="probe-name" class="block text-xs text-slate-400 mb-1">
                      Probe Owner
                    </label>
                    <input
                      id="probe-name"
                      type="text"
                      bind:value={probeName}
                      required
                      class="w-full px-2.5 py-1.5 bg-slate-950 border border-slate-800 rounded text-slate-200 text-sm font-mono"
                    />
                  </div>
                  <div>
                    <label for="probe-type" class="block text-xs text-slate-400 mb-1">
                      Probe Type
                    </label>
                    <select
                      id="probe-type"
                      bind:value={probeType}
                      class="w-full px-2.5 py-1.5 bg-slate-950 border border-slate-800 rounded text-slate-200 text-sm"
                    >
                      <option value="A">A</option>
                      <option value="AAAA">AAAA</option>
                      <option value="CNAME">CNAME</option>
                      <option value="MX">MX</option>
                      <option value="TXT">TXT</option>
                    </select>
                  </div>
                </div>
                <div>
                  <label for="probe-expected" class="block text-xs text-slate-400 mb-1">
                    Expected Substring (optional)
                  </label>
                  <input
                    id="probe-expected"
                    type="text"
                    bind:value={probeSubstring}
                    class="w-full px-2.5 py-1.5 bg-slate-950 border border-slate-800 rounded text-slate-200 text-sm font-mono"
                  />
                </div>
                <button
                  type="submit"
                  class="px-3 py-1.5 bg-emerald-600 hover:bg-emerald-500 text-white text-xs font-medium rounded"
                >
                  Probe Propagation
                </button>
              </form>
            </div>
          </div>
        </div>
      {/if}
    </div>
  {/if}

  <DnssecTemplatesPanel {zones} />
</div>

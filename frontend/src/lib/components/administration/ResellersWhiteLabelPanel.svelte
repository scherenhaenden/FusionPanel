<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from '$lib/api';
  import { applyBrand } from '$lib/branding';
  import { locale, t } from '$lib/localization';
  import { extractErrorMessage } from '$lib/utils/error';
  import type { ResellerRecord, WhiteLabelProfile } from '$lib/types/admin_ext';

  let resellers = $state<ResellerRecord[]>([]);
  let name = $state('');
  let email = $state('');
  let parentId = $state('');
  let maxSites = $state(25);

  let profile = $state<WhiteLabelProfile | null>(null);
  let brandName = $state('FusionPanel');
  let primaryColor = $state('#2563eb');
  let customDomain = $state('');
  let notice = $state<string | null>(null);
  let err = $state<string | null>(null);

  async function load() {
    try {
      const [resList, wl] = await Promise.all([api.listResellers(), api.getWhiteLabelProfile()]);
      resellers = resList;
      profile = wl;
      brandName = wl.brand_name;
      primaryColor = wl.primary_color;
      customDomain = wl.custom_domain ?? '';
    } catch (e) {
      err = extractErrorMessage(e, 'Failed to load reseller & branding settings.');
    }
  }

  onMount(() => {
    void load();
  });

  async function handleCreateReseller(e: SubmitEvent) {
    e.preventDefault();
    if (!name.trim() || !email.trim()) return;
    err = null;
    notice = null;
    try {
      await api.createReseller({
        name: name.trim(),
        contact_email: email.trim(),
        parent_reseller_id: parentId || null,
        max_sites: maxSites,
        max_databases: maxSites,
        disk_gb: 100,
        bandwidth_gb: 1000,
      });
      name = '';
      email = '';
      parentId = '';
      notice = 'Reseller account created.';
      await load();
    } catch (e) {
      err = extractErrorMessage(e, 'Failed to create reseller.');
    }
  }

  async function handleDeleteReseller(id: string) {
    err = null;
    try {
      await api.deleteReseller(id);
      await load();
    } catch (e) {
      err = extractErrorMessage(e, 'Failed to delete reseller.');
    }
  }

  async function handleSaveWhiteLabel(e: SubmitEvent) {
    e.preventDefault();
    err = null;
    notice = null;
    try {
      const updated = await api.updateWhiteLabelProfile({
        brand_name: brandName.trim(),
        primary_color: primaryColor.trim(),
        custom_domain: customDomain.trim() || null,
      });
      profile = updated;
      applyBrand(updated);
      notice = 'White-label branding saved.';
    } catch (e) {
      err = extractErrorMessage(e, 'Failed to update white-label branding.');
    }
  }
</script>

<div class="space-y-6">
  {#if err}
    <div class="text-sm text-red-600 dark:text-red-400">{err}</div>
  {/if}
  {#if notice}
    <div class="text-sm text-emerald-600 dark:text-emerald-400">{notice}</div>
  {/if}

  <section class="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-4">
    <h2 class="text-lg font-semibold text-gray-900 dark:text-white">Reseller Hierarchy</h2>
    <form onsubmit={handleCreateReseller} class="grid grid-cols-1 md:grid-cols-5 gap-2">
      <input
        type="text"
        placeholder="Reseller Name"
        bind:value={name}
        class="px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      />
      <input
        type="email"
        placeholder="Contact Email"
        bind:value={email}
        class="px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      />
      <select
        bind:value={parentId}
        class="px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      >
        <option value="">Root Tier (Tier 1)</option>
        {#each resellers as r (r.id)}
          <option value={r.id}>
            Child of {r.name} (Tier {r.tier})
          </option>
        {/each}
      </select>
      <input
        type="number"
        min={1}
        bind:value={maxSites}
        aria-label="Max Sites"
        class="px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      />
      <button type="submit" class="px-3 py-1.5 text-sm font-medium rounded brand-button text-white">
        Add Reseller
      </button>
    </form>

    <div class="space-y-2">
      {#each resellers as r (r.id)}
        <div class="flex items-center justify-between p-2.5 rounded border border-gray-200 dark:border-gray-700 text-sm">
          <div>
            <span class="font-medium text-gray-900 dark:text-white">{r.name}</span>
            <span class="text-xs text-gray-500 dark:text-gray-400">
              (Tier {r.tier} · {r.contact_email} · Sites {r.used_sites}/{r.max_sites})
            </span>
          </div>
          <button
            type="button"
            onclick={() => void handleDeleteReseller(r.id)}
            class="px-2.5 py-1 text-xs rounded border border-red-300 text-red-600 hover:bg-red-50 dark:border-red-800 dark:text-red-400"
          >
            {t('Delete', $locale)}
          </button>
        </div>
      {/each}
    </div>
  </section>

  <section class="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
    <h2 class="text-lg font-semibold text-gray-900 dark:text-white">White-Label Branding</h2>
    {#if profile}
      <div class="text-xs text-gray-500 dark:text-gray-400">
        Active Brand: {profile.brand_name} ({profile.primary_color})
      </div>
    {/if}
    <form onsubmit={handleSaveWhiteLabel} class="grid grid-cols-1 md:grid-cols-4 gap-2">
      <input
        type="text"
        placeholder="Brand Name"
        bind:value={brandName}
        class="px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      />
      <input
        type="text"
        placeholder="#2563eb"
        bind:value={primaryColor}
        class="px-3 py-1.5 text-sm font-mono rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      />
      <input
        type="text"
        placeholder="Custom Domain (optional)"
        bind:value={customDomain}
        class="px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      />
      <button type="submit" class="px-3 py-1.5 text-sm font-medium rounded brand-button text-white">
        Save Branding
      </button>
    </form>
  </section>
</div>

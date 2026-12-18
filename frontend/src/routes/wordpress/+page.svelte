<script lang="ts">
  import { onMount } from 'svelte';
  import { locale, t } from '$lib/localization';
  import { api } from '$lib/api';
  import type { WordPressInstanceRecord, WordPressVersionsResponse } from '$lib/types/wordpress';

  const STATE_BADGES: Record<string, string> = {
    active: 'bg-green-100 text-green-800 dark:bg-green-900 dark:text-green-200',
    provisioning: 'bg-blue-100 text-blue-800 dark:bg-blue-900 dark:text-blue-200',
    updating: 'bg-amber-100 text-amber-800 dark:bg-amber-900 dark:text-amber-200',
    restoring: 'bg-purple-100 text-purple-800 dark:bg-purple-900 dark:text-purple-200',
    failed: 'bg-red-100 text-red-800 dark:bg-red-900 dark:text-red-200',
    deleted: 'bg-gray-100 text-gray-800 dark:bg-gray-700 dark:text-gray-300',
  };

  let instances = $state<WordPressInstanceRecord[]>([]);
  let versions = $state<WordPressVersionsResponse | null>(null);
  let loading = $state(true);
  let error = $state<string | null>(null);
  let submitting = $state(false);

  // Guided setup form state (secrets are cleared immediately on submit)
  let domain = $state('');
  let title = $state('');
  let adminUser = $state('wpadmin');
  let adminEmail = $state('');
  let adminPassword = $state('');
  let dbName = $state('wordpress_db');
  let dbUser = $state('wp_user');
  let dbPassword = $state('');
  let runtimeVersion = $state('6.6.2');

  // Update modal/inline state (secret cleared after submit)
  let updatingId = $state<string | null>(null);
  let updateDbPassword = $state('');

  async function load() {
    loading = true;
    error = null;
    try {
      const [list, ver] = await Promise.all([
        api.listWordPressInstances(),
        api.getWordPressVersions(),
      ]);
      instances = list;
      versions = ver;
    } catch (err: unknown) {
      error = err instanceof Error ? err.message : 'Failed to load WordPress instances';
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    void load();
  });

  async function handleInstall(e: SubmitEvent) {
    e.preventDefault();
    submitting = true;
    error = null;
    const submittedAdminPassword = adminPassword;
    const submittedDbPassword = dbPassword;
    // Clear secrets from UI state immediately
    adminPassword = '';
    dbPassword = '';
    try {
      await api.installWordPress({
        domain: domain.trim(),
        title: title.trim(),
        admin_user: adminUser.trim(),
        admin_email: adminEmail.trim(),
        admin_password: submittedAdminPassword,
        db_name: dbName.trim(),
        db_user: dbUser.trim(),
        db_password: submittedDbPassword,
        runtime_version: runtimeVersion,
      });
      domain = '';
      title = '';
      await load();
    } catch (err: unknown) {
      error = err instanceof Error ? err.message : 'WordPress install failed';
    } finally {
      submitting = false;
    }
  }

  async function handleUpdate(inst: WordPressInstanceRecord) {
    if (!versions) return;
    submitting = true;
    error = null;
    const submittedDbPassword = updateDbPassword;
    updateDbPassword = '';
    try {
      await api.updateWordPress(inst.instance_id, {
        target_version: versions.supported_upgrade_pair.to,
        db_name: dbName.trim(),
        db_user: dbUser.trim(),
        db_password: submittedDbPassword,
      });
      updatingId = null;
      await load();
    } catch (err: unknown) {
      error = err instanceof Error ? err.message : 'WordPress update failed';
    } finally {
      submitting = false;
    }
  }

  async function handleDelete(instanceId: string) {
    submitting = true;
    error = null;
    try {
      await api.deleteWordPress(instanceId);
      await load();
    } catch (err: unknown) {
      error = err instanceof Error ? err.message : 'WordPress delete failed';
    } finally {
      submitting = false;
    }
  }
</script>

<div class="space-y-6">
  <div class="flex flex-wrap items-center justify-between gap-4">
    <div>
      <h1 class="text-2xl font-bold text-gray-900 dark:text-white">Managed WordPress</h1>
      <p class="text-sm text-gray-600 dark:text-gray-400">
        Guided WordPress provisioning, restore-point updates, and lifecycle management.
      </p>
    </div>
    {#if versions}
      <div
        data-testid="wp-compatibility-card"
        class="rounded-lg border border-blue-200 bg-blue-50 px-4 py-2 text-xs text-blue-900 dark:border-blue-800 dark:bg-blue-950 dark:text-blue-200"
      >
        Supported Upgrade Pair:{' '}
        <span class="font-semibold">
          {versions.supported_upgrade_pair.from} → {versions.supported_upgrade_pair.to}
        </span>
      </div>
    {/if}
  </div>

  {#if error}
    <div
      role="alert"
      class="rounded-lg border border-red-200 bg-red-50 p-3 text-sm text-red-700 dark:border-red-800 dark:bg-red-950 dark:text-red-300"
    >
      {error}
    </div>
  {/if}

  <form
    onsubmit={handleInstall}
    class="rounded-lg border border-gray-200 bg-white p-4 shadow-sm dark:border-gray-700 dark:bg-gray-800"
  >
    <h2 class="mb-3 text-lg font-semibold text-gray-900 dark:text-white">New WordPress Site</h2>
    <div class="grid grid-cols-1 gap-3 md:grid-cols-3">
      <input
        aria-label="Domain"
        placeholder="blog.example.com"
        bind:value={domain}
        required
        class="rounded-lg border border-gray-300 p-2 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
      />
      <input
        aria-label="Site Title"
        placeholder="My WordPress Site"
        bind:value={title}
        required
        class="rounded-lg border border-gray-300 p-2 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
      />
      <select
        aria-label="Runtime Version"
        bind:value={runtimeVersion}
        class="rounded-lg border border-gray-300 p-2 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
      >
        {#each versions?.supported_versions ?? ['6.6.2', '6.7.1'] as v (v)}
          <option value={v}>WordPress {v}</option>
        {/each}
      </select>
      <input
        aria-label="Admin User"
        placeholder="wpadmin"
        bind:value={adminUser}
        required
        class="rounded-lg border border-gray-300 p-2 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
      />
      <input
        aria-label="Admin Email"
        type="email"
        placeholder="admin@example.com"
        bind:value={adminEmail}
        required
        class="rounded-lg border border-gray-300 p-2 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
      />
      <input
        aria-label="Admin Password"
        type="password"
        placeholder="Admin password (min 8 chars)"
        bind:value={adminPassword}
        required
        minlength={8}
        class="rounded-lg border border-gray-300 p-2 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
      />
      <input
        aria-label="Database Name"
        placeholder="wordpress_db"
        bind:value={dbName}
        required
        class="rounded-lg border border-gray-300 p-2 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
      />
      <input
        aria-label="Database User"
        placeholder="wp_user"
        bind:value={dbUser}
        required
        class="rounded-lg border border-gray-300 p-2 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
      />
      <input
        aria-label="Database Password"
        type="password"
        placeholder="DB password (min 8 chars)"
        bind:value={dbPassword}
        required
        minlength={8}
        class="rounded-lg border border-gray-300 p-2 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
      />
    </div>
    <div class="mt-3 flex justify-end">
      <button
        type="submit"
        disabled={submitting}
        class="rounded-lg brand-button px-4 py-2 text-sm font-medium text-white disabled:opacity-50"
      >
        {submitting ? 'Provisioning...' : 'Install WordPress'}
      </button>
    </div>
  </form>

  {#if loading}
    <div
      class="rounded-lg border border-gray-200 bg-white p-6 text-center text-sm text-gray-500 dark:border-gray-700 dark:bg-gray-800 dark:text-gray-400"
    >
      Loading WordPress instances...
    </div>
  {:else if instances.length === 0}
    <div
      class="rounded-lg border border-gray-200 bg-white p-6 text-center text-sm text-gray-500 dark:border-gray-700 dark:bg-gray-800 dark:text-gray-400"
    >
      No managed WordPress sites yet. Use the form above to provision your first site.
    </div>
  {:else}
    <div class="space-y-3">
      {#each instances as inst (inst.instance_id)}
        {@const canUpgrade =
          versions &&
          inst.state === 'active' &&
          inst.runtime_version === versions.supported_upgrade_pair.from}
        <div
          class="rounded-lg border border-gray-200 bg-white p-4 shadow-sm dark:border-gray-700 dark:bg-gray-800"
        >
          <div class="flex flex-wrap items-center justify-between gap-3">
            <div>
              <div class="flex items-center gap-2">
                <span class="font-semibold text-gray-900 dark:text-white">{inst.domain}</span>
                <span
                  class={`rounded-full px-2.5 py-0.5 text-xs font-medium ${STATE_BADGES[inst.state] ?? STATE_BADGES.deleted}`}
                >
                  {inst.state}
                </span>
                <span class="text-xs text-gray-500 dark:text-gray-400">
                  v{inst.runtime_version}
                </span>
              </div>
              <div class="mt-1 text-xs text-gray-500 dark:text-gray-400">
                Title: {inst.title} · Admin: {inst.admin_user}
                {#if inst.last_restore_point_id}
                  · Restore point: {inst.last_restore_point_id.slice(0, 8)}
                {/if}
              </div>
              {#if inst.last_error}
                <div class="mt-1 text-xs text-red-600 dark:text-red-400">
                  Last error: {inst.last_error}
                </div>
              {/if}
            </div>
            <div class="flex items-center gap-2">
              {#if inst.wp_admin_url}
                <a
                  href={inst.wp_admin_url}
                  target="_blank"
                  rel="noreferrer"
                  class="rounded-lg border border-gray-300 px-3 py-1.5 text-xs font-medium text-gray-700 hover:bg-gray-50 dark:border-gray-600 dark:text-gray-200 dark:hover:bg-gray-700"
                >
                  wp-admin
                </a>
              {/if}
              {#if canUpgrade}
                <button
                  type="button"
                  onclick={() => (updatingId = inst.instance_id)}
                  class="rounded-lg bg-amber-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-amber-700"
                >
                  Update to {versions?.supported_upgrade_pair.to}
                </button>
              {/if}
              <button
                type="button"
                onclick={() => void handleDelete(inst.instance_id)}
                disabled={submitting}
                class="rounded-lg border border-red-300 px-3 py-1.5 text-xs font-medium text-red-700 hover:bg-red-50 dark:border-red-800 dark:text-red-300 dark:hover:bg-red-950"
              >
                {t('Delete', $locale)}
              </button>
            </div>
          </div>
          {#if updatingId === inst.instance_id}
            <div
              class="mt-3 flex flex-wrap items-center gap-2 border-t border-gray-200 pt-3 dark:border-gray-700"
            >
              <input
                aria-label="Confirm DB Password for Update"
                type="password"
                placeholder="Confirm DB password for restore point"
                bind:value={updateDbPassword}
                class="rounded-lg border border-gray-300 p-1.5 text-xs dark:border-gray-600 dark:bg-gray-700 dark:text-white"
              />
              <button
                type="button"
                disabled={submitting || updateDbPassword.length < 8}
                onclick={() => void handleUpdate(inst)}
                class="rounded-lg bg-blue-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-blue-700 disabled:opacity-50"
              >
                Create Restore Point &amp; Update
              </button>
            </div>
          {/if}
        </div>
      {/each}
    </div>
  {/if}
</div>

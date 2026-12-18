<script lang="ts">
  import { onMount } from 'svelte';
  import { api, type DatabaseCredentials, type DatabaseEngine, type DatabaseRecord } from '$lib/api';
  import { locale, t } from '$lib/localization';
  import DatabaseExplorerPanel from '$lib/components/DatabaseExplorerPanel.svelte';
  import ProtectedPhpMyAdminPanel from '$lib/components/ProtectedPhpMyAdminPanel.svelte';

  const POLL_INTERVAL_MS = 2000;

  let showCreateModal = $state(false);
  let databases = $state<DatabaseRecord[]>([]);
  let isLoading = $state(true);
  let error = $state<string | null>(null);

  let unavailableCaps = $state<string[]>([]);

  let newDbName = $state('');
  let newDbEngine = $state<DatabaseEngine>('mariadb');
  let nameError = $state('');

  let showCredsModal = $state(false);
  let credentials = $state<DatabaseCredentials | null>(null);
  let creatingUserFor = $state<string | null>(null);
  let deletingDbId = $state<string | null>(null);
  let confirmDeleteId = $state<string | null>(null);

  function extractError(e: unknown, fallback: string): string {
    const anyErr = e as {
      response?: { data?: { error?: { message?: string } } };
      message?: string;
    };
    return anyErr?.response?.data?.error?.message || anyErr?.message || fallback;
  }

  async function loadData(showSpinner = true) {
    if (showSpinner) isLoading = true;
    error = null;
    try {
      const [dbData, capsData] = await Promise.all([
        api.getDatabases(),
        api.getCapabilities().catch(() => ({ capabilities: [] as string[], unavailable: [] as string[] })),
      ]);
      databases = dbData || [];
      unavailableCaps = capsData.unavailable || [];
    } catch (e) {
      error = extractError(e, 'Failed to load databases');
    } finally {
      if (showSpinner) isLoading = false;
    }
  }

  onMount(() => {
    void loadData(true);
  });

  let hasPendingDatabases = $derived(
    databases.some((db) => db.state === 'creating' || db.state === 'deleting'),
  );

  $effect(() => {
    if (!hasPendingDatabases) return;
    let active = true;
    const timer = window.setInterval(async () => {
      try {
        const refreshed = await api.getDatabases();
        if (active) databases = refreshed || [];
      } catch {
        // Keep current list until next poll or manual retry
      }
    }, POLL_INTERVAL_MS);
    return () => {
      active = false;
      window.clearInterval(timer);
    };
  });

  function validateIdentifier(id: string) {
    let errorMsg = '';
    if (!id) {
      errorMsg = 'Identifier is required';
    } else if (id.length > 63) {
      errorMsg = 'Identifier must be 1-63 characters';
    } else if (/^\d/.test(id)) {
      errorMsg = 'Identifier cannot start with a digit';
    } else if (!/^[a-zA-Z0-9_]+$/.test(id)) {
      errorMsg = 'Identifier can only contain alphanumeric characters and underscores';
    }
    nameError = errorMsg;
  }

  let isFormValid = $derived(newDbName.length > 0 && !nameError);

  function handleNameInput(e: Event) {
    const val = (e.currentTarget as HTMLInputElement).value;
    newDbName = val;
    validateIdentifier(val);
  }

  async function createDatabase(e: SubmitEvent) {
    e.preventDefault();
    if (!isFormValid) return;
    error = null;
    try {
      await api.createDatabase({ name: newDbName, engine: newDbEngine });
      await loadData(false);
      showCreateModal = false;
      newDbName = '';
      newDbEngine = 'mariadb';
    } catch (e) {
      error = extractError(e, 'Failed to create database');
    }
  }

  async function createUser(db: DatabaseRecord) {
    const dbKey = db.id || db.name;
    creatingUserFor = dbKey;
    error = null;
    try {
      const creds = await api.createDatabaseUser(dbKey);
      credentials = creds;
      showCredsModal = true;
    } catch (e) {
      error = extractError(e, 'Failed to create user');
    } finally {
      creatingUserFor = null;
    }
  }

  async function handleDeleteDatabase(db: DatabaseRecord) {
    const dbKey = db.id || db.name;
    deletingDbId = dbKey;
    error = null;
    try {
      await api.deleteDatabase(dbKey);
      confirmDeleteId = null;
      await loadData(false);
    } catch (e) {
      error = extractError(e, 'Failed to delete database');
    } finally {
      deletingDbId = null;
    }
  }

  function closeCredsModal() {
    showCredsModal = false;
    credentials = null;
  }

  function isCapUnavailable(cap: string): boolean {
    return unavailableCaps.includes(cap);
  }
</script>

<div class="p-5">
  <header class="flex justify-between items-center mb-4">
    <h1 class="text-2xl font-bold text-gray-900 dark:text-zinc-100">{t('Databases', $locale)}</h1>
    <button
      type="button"
      onclick={() => (showCreateModal = true)}
      class="fp-btn-primary font-semibold"
    >
      Create Database
    </button>
  </header>

  {#if error}
    <div class="bg-red-50 border border-red-300 text-red-800 dark:bg-red-950/60 dark:border-red-800 dark:text-red-200 px-4 py-3 rounded-lg mb-4">
      {error}
      <button type="button" onclick={() => void loadData(true)} class="underline ml-2">
        {t('Retry', $locale)}
      </button>
    </div>
  {/if}

  {#if isLoading}
    <div class="text-gray-600 dark:text-zinc-400">{t('Loading...', $locale)}</div>
  {:else}
    <section>
      <ul class="space-y-4">
        {#each databases as db (db.id || db.name)}
          {@const dbKey = db.id || db.name}
          {@const isBusy = db.state === 'creating' || db.state === 'deleting'}
          <li class="fp-card flex flex-col md:flex-row justify-between md:items-center">
            <div>
              <h3 class="text-lg font-semibold text-gray-900 dark:text-zinc-100">{db.name}</h3>
              <div class="text-sm text-gray-600 dark:text-zinc-400">
                Engine: {db.engine || 'unknown'} | State:
                <span
                  class={`font-semibold ${
                    db.state === 'ready'
                      ? 'text-green-600 dark:text-green-400'
                      : db.state === 'failed'
                        ? 'text-red-600 dark:text-red-400'
                        : 'text-yellow-600 dark:text-yellow-400'
                  }`}
                >
                  {db.state || 'ready'}
                </span>
              </div>
              {#if db.last_error}
                <p class="text-xs text-red-600 dark:text-red-400 mt-1">{db.last_error}</p>
              {/if}
            </div>
            <div class="flex flex-wrap gap-2 mt-2 md:mt-0">
              <button
                type="button"
                onclick={() => void createUser(db)}
                disabled={creatingUserFor === dbKey || db.state !== 'ready'}
                class="bg-green-600 hover:bg-green-700 text-white py-1 px-3 rounded-lg text-sm disabled:opacity-50"
              >
                {creatingUserFor === dbKey ? 'Creating...' : 'Create SQL Account'}
              </button>

              <button
                type="button"
                disabled={isCapUnavailable('database.backup')}
                title={isCapUnavailable('database.backup') ? 'Not available yet' : ''}
                class="fp-btn-secondary !py-1 !px-3 !text-sm"
              >
                Backup {isCapUnavailable('database.backup') ? '(Not available yet)' : ''}
              </button>

              <button
                type="button"
                disabled={isCapUnavailable('database.restore')}
                title={isCapUnavailable('database.restore') ? 'Not available yet' : ''}
                class="fp-btn-secondary !py-1 !px-3 !text-sm"
              >
                Restore {isCapUnavailable('database.restore') ? '(Not available yet)' : ''}
              </button>

              {#if confirmDeleteId === dbKey}
                <button
                  type="button"
                  onclick={() => void handleDeleteDatabase(db)}
                  disabled={deletingDbId === dbKey || isBusy}
                  class="bg-red-700 hover:bg-red-800 text-white py-1 px-3 rounded-lg text-sm disabled:opacity-50"
                >
                  {deletingDbId === dbKey ? 'Deleting...' : 'Confirm delete'}
                </button>
                <button
                  type="button"
                  onclick={() => (confirmDeleteId = null)}
                  class="fp-btn-secondary !py-1 !px-3 !text-sm"
                >
                  {t('Cancel', $locale)}
                </button>
              {:else}
                <button
                  type="button"
                  onclick={() => (confirmDeleteId = dbKey)}
                  disabled={isBusy}
                  aria-label={`Delete ${db.name}`}
                  class="bg-red-600 hover:bg-red-700 text-white py-1 px-3 rounded-lg text-sm disabled:opacity-50"
                >
                  {t('Delete', $locale)}
                </button>
              {/if}
            </div>
          </li>
        {/each}
        {#if databases.length === 0}
          <li class="text-gray-500 dark:text-zinc-400">No databases found.</li>
        {/if}
      </ul>
    </section>
  {/if}

  {#if showCreateModal}
    <div
      role="dialog"
      aria-modal="true"
      aria-labelledby="create-db-title"
      class="fixed inset-0 bg-black/60 backdrop-blur-sm flex items-center justify-center z-50 p-4"
    >
      <div class="fp-modal-surface min-w-[300px] w-full max-w-md">
        <h2 id="create-db-title" class="text-xl font-bold mb-4 text-gray-900 dark:text-zinc-100">
          Create New Database
        </h2>
        <form onsubmit={createDatabase} class="flex flex-col gap-4">
          <div>
            <label for="dbEngineSelect" class="block text-sm font-medium text-gray-700 dark:text-zinc-300 mb-1">
              Engine:
            </label>
            <select
              id="dbEngineSelect"
              bind:value={newDbEngine}
              class="fp-select"
            >
              <option value="mariadb">MariaDB</option>
              <option value="postgresql">PostgreSQL</option>
            </select>
          </div>
          <div>
            <label for="dbNameInput" class="block text-sm font-medium text-gray-700 dark:text-zinc-300 mb-1">
              Database Name:
            </label>
            <input
              type="text"
              value={newDbName}
              oninput={handleNameInput}
              id="dbNameInput"
              class="fp-input"
            />
            {#if nameError}
              <span class="text-red-600 dark:text-red-400 text-xs mt-1 block">{nameError}</span>
            {/if}
          </div>
          <div class="flex gap-2 justify-end mt-4">
            <button
              type="button"
              onclick={() => (showCreateModal = false)}
              class="fp-btn-secondary"
            >
              {t('Cancel', $locale)}
            </button>
            <button
              type="submit"
              disabled={!isFormValid}
              class="fp-btn-primary disabled:opacity-50"
            >
              {t('Create', $locale)}
            </button>
          </div>
        </form>
      </div>
    </div>
  {/if}

  {#if showCredsModal && credentials}
    <div
      role="dialog"
      aria-modal="true"
      aria-labelledby="db-creds-title"
      class="fixed inset-0 bg-black/60 backdrop-blur-sm flex items-center justify-center z-50 p-4"
    >
      <div class="fp-modal-surface max-w-md w-full">
        <h2 id="db-creds-title" class="text-xl font-bold mb-2 text-gray-900 dark:text-zinc-100">
          Database Credentials
        </h2>
        <p class="text-red-600 dark:text-red-400 font-semibold mb-4 text-sm">
          Warning: This password is shown exactly once. Please copy it now and store it securely.
        </p>

        <div class="space-y-2 mb-6 text-sm text-gray-800 dark:text-zinc-200">
          <div><span class="font-semibold text-gray-900 dark:text-zinc-100">Host:</span> {credentials.host}</div>
          <div><span class="font-semibold text-gray-900 dark:text-zinc-100">Port:</span> {credentials.port}</div>
          <div><span class="font-semibold text-gray-900 dark:text-zinc-100">Database:</span> {credentials.database}</div>
          <div><span class="font-semibold text-gray-900 dark:text-zinc-100">Username:</span> {credentials.username}</div>
          <div class="mt-2 p-3 bg-gray-100 dark:bg-zinc-900 border border-gray-200 dark:border-zinc-800 rounded-lg break-all flex justify-between items-center text-gray-900 dark:text-zinc-100">
            <span class="font-mono">{credentials.password}</span>
            <button
              type="button"
              onclick={() => navigator.clipboard.writeText(credentials?.password || '')}
              class="ml-2 text-blue-600 hover:text-blue-800 dark:text-blue-400 dark:hover:text-blue-300 text-sm font-semibold"
            >
              Copy
            </button>
          </div>
        </div>

        <div class="flex justify-end">
          <button
            type="button"
            onclick={closeCredsModal}
            class="fp-btn-primary"
          >
            {t('Close', $locale)}
          </button>
        </div>
      </div>
    </div>
  {/if}

  <DatabaseExplorerPanel {databases} />
  <ProtectedPhpMyAdminPanel {databases} />
</div>

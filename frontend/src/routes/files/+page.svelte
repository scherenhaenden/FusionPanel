<script lang="ts">
  import { onMount } from 'svelte';
  import { Folder, FileText, Trash2, Edit3, RefreshCw, ArrowUp, Plus } from 'lucide-svelte';
  import { locale, t } from '$lib/localization';
  import { api, type FileEntry, type WebsiteRecord } from '$lib/api';

  function extractErrorMessage(err: unknown, fallback: string): string {
    if (typeof err === 'object' && err !== null && 'response' in err) {
      const resp = (err as { response?: { data?: { error?: unknown; message?: unknown } } }).response;
      const data = resp?.data;
      if (typeof data?.message === 'string' && data.message) return data.message;
      if (typeof data?.error === 'string' && data.error) return data.error;
      if (
        typeof data?.error === 'object' &&
        data.error !== null &&
        'message' in data.error &&
        typeof (data.error as { message?: unknown }).message === 'string'
      ) {
        return (data.error as { message: string }).message;
      }
    }
    if (err instanceof Error && err.message) return err.message;
    return fallback;
  }

  let sites = $state<WebsiteRecord[]>([]);
  let selectedSiteId = $state('');
  let currentPath = $state('');
  let entries = $state<FileEntry[]>([]);
  let loading = $state(true);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);

  let editorPath = $state('index.html');
  let editorContent = $state('');

  let renameFrom = $state<string | null>(null);
  let renameTo = $state('');

  let staticSites = $derived(sites.filter((s) => s.kind === 'static'));

  async function loadSites() {
    try {
      const list = await api.getSites();
      sites = list;
      const statics = list.filter((s) => s.kind === 'static');
      if (statics.length > 0 && !selectedSiteId) {
        selectedSiteId = statics[0].id;
      }
    } catch (err) {
      error = extractErrorMessage(err, 'Failed to load websites');
    } finally {
      loading = false;
    }
  }

  async function loadEntries(siteId: string, path: string) {
    if (!siteId) {
      entries = [];
      return;
    }
    error = null;
    try {
      const items = await api.listFiles(siteId, path);
      entries = items;
    } catch (err) {
      error = extractErrorMessage(err, 'Failed to list files');
    }
  }

  onMount(() => {
    void loadSites();
  });

  $effect(() => {
    if (selectedSiteId) {
      void loadEntries(selectedSiteId, currentPath);
    }
  });

  async function handleSelectEntry(entry: FileEntry) {
    if (!selectedSiteId) return;
    if (entry.kind === 'dir') {
      currentPath = entry.path;
      return;
    }
    busy = true;
    error = null;
    notice = null;
    try {
      const res = await api.readFile(selectedSiteId, entry.path);
      editorPath = res.path;
      editorContent = res.content;
    } catch (err) {
      error = extractErrorMessage(err, 'Failed to read file');
    } finally {
      busy = false;
    }
  }

  async function handleSaveFile(e: SubmitEvent) {
    e.preventDefault();
    if (!selectedSiteId || !editorPath.trim()) return;
    busy = true;
    error = null;
    notice = null;
    try {
      const res = await api.writeFile(selectedSiteId, editorPath.trim(), editorContent);
      notice = `Saved ${res.path} (${res.size} bytes)`;
      await loadEntries(selectedSiteId, currentPath);
    } catch (err) {
      error = extractErrorMessage(err, 'Failed to save file');
    } finally {
      busy = false;
    }
  }

  async function handleDeleteEntry(entry: FileEntry) {
    if (!selectedSiteId) return;
    busy = true;
    error = null;
    notice = null;
    try {
      await api.deleteFile(selectedSiteId, entry.path);
      notice = `Deleted ${entry.path}`;
      await loadEntries(selectedSiteId, currentPath);
    } catch (err) {
      error = extractErrorMessage(err, 'Failed to delete entry');
    } finally {
      busy = false;
    }
  }

  async function handleRenameSubmit(e: SubmitEvent) {
    e.preventDefault();
    if (!selectedSiteId || !renameFrom || !renameTo.trim()) return;
    busy = true;
    error = null;
    notice = null;
    try {
      const res = await api.renameFile(selectedSiteId, renameFrom, renameTo.trim());
      notice = `Renamed ${res.from} to ${res.to}`;
      renameFrom = null;
      renameTo = '';
      await loadEntries(selectedSiteId, currentPath);
    } catch (err) {
      error = extractErrorMessage(err, 'Failed to rename entry');
    } finally {
      busy = false;
    }
  }

  function handleUpDirectory() {
    if (!currentPath) return;
    const parts = currentPath.split('/').filter(Boolean);
    parts.pop();
    currentPath = parts.join('/');
  }
</script>

<div class="space-y-6">
  <div class="flex flex-col sm:flex-row sm:items-center sm:justify-between gap-4">
    <div>
      <h1 class="text-2xl font-bold text-gray-900 dark:text-white">File Manager</h1>
      <p class="text-sm text-gray-500 dark:text-gray-400">
        Browse and edit files jailed inside each static website document root.
      </p>
    </div>
    <div class="flex items-center gap-3">
      <label class="text-sm font-medium text-gray-700 dark:text-gray-300" for="file-site-select">
        Website
      </label>
      <select
        id="file-site-select"
        aria-label="Website"
        value={selectedSiteId}
        onchange={(e) => {
          selectedSiteId = (e.currentTarget as HTMLSelectElement).value;
          currentPath = '';
        }}
        class="rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-600 dark:bg-gray-800 dark:text-white"
      >
        {#if staticSites.length === 0}
          <option value="">No static websites</option>
        {:else}
          {#each staticSites as site (site.id)}
            <option value={site.id}>
              {site.domain}
            </option>
          {/each}
        {/if}
      </select>
      <button
        type="button"
        onclick={() => selectedSiteId && void loadEntries(selectedSiteId, currentPath)}
        class="inline-flex items-center gap-1.5 rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm font-medium text-gray-700 hover:bg-gray-50 dark:border-gray-600 dark:bg-gray-800 dark:text-gray-200 dark:hover:bg-gray-700"
      >
        <RefreshCw class="w-4 h-4" />{t('Refresh', $locale)}</button>
    </div>
  </div>

  {#if error}
    <div
      role="alert"
      class="rounded-lg border border-red-300 bg-red-50 px-4 py-3 text-sm text-red-800 dark:border-red-800 dark:bg-red-900/30 dark:text-red-200"
    >
      {error}
    </div>
  {/if}

  {#if notice}
    <div
      role="status"
      class="rounded-lg border border-emerald-300 bg-emerald-50 px-4 py-3 text-sm text-emerald-800 dark:border-emerald-800 dark:bg-emerald-900/30 dark:text-emerald-200"
    >
      {notice}
    </div>
  {/if}

  {#if loading}
    <p class="text-sm text-gray-500 dark:text-gray-400">Loading websites...</p>
  {:else if staticSites.length === 0}
    <div class="rounded-lg border border-gray-200 bg-white p-6 text-sm text-gray-600 dark:border-gray-700 dark:bg-gray-800 dark:text-gray-300">
      Create a static website first to manage its files.
    </div>
  {:else}
    <div class="grid grid-cols-1 lg:grid-cols-2 gap-6">
      <div class="rounded-lg border border-gray-200 bg-white dark:border-gray-700 dark:bg-gray-800 overflow-hidden">
        <div class="flex items-center justify-between border-b border-gray-200 px-4 py-3 dark:border-gray-700">
          <div class="flex items-center gap-2 text-sm font-medium text-gray-700 dark:text-gray-200">
            <span>Path:</span>
            <code class="rounded bg-gray-100 px-2 py-0.5 text-xs dark:bg-gray-700">
              /{currentPath}
            </code>
          </div>
          {#if currentPath}
            <button
              type="button"
              onclick={handleUpDirectory}
              class="inline-flex items-center gap-1 rounded border border-gray-300 px-2.5 py-1 text-xs font-medium text-gray-700 hover:bg-gray-50 dark:border-gray-600 dark:text-gray-200"
            >
              <ArrowUp class="w-3.5 h-3.5" />
              Up
            </button>
          {/if}
        </div>

        {#if renameFrom}
          <form
            onsubmit={handleRenameSubmit}
            class="flex items-center gap-2 border-b border-gray-200 bg-gray-50 px-4 py-2 dark:border-gray-700 dark:bg-gray-900/40"
          >
            <input
              type="text"
              aria-label="New path"
              bind:value={renameTo}
              class="flex-1 rounded border border-gray-300 px-2.5 py-1 text-sm dark:border-gray-600 dark:bg-gray-800 dark:text-white"
              placeholder="New relative path"
            />
            <button
              type="submit"
              disabled={busy}
              class="rounded brand-button px-3 py-1 text-xs font-medium text-white"
            >
              Apply Rename
            </button>
            <button
              type="button"
              onclick={() => (renameFrom = null)}
              class="rounded border border-gray-300 px-2.5 py-1 text-xs text-gray-700 dark:border-gray-600 dark:text-gray-300"
            >{t('Cancel', $locale)}</button>
          </form>
        {/if}

        <table class="w-full text-left text-sm">
          <thead class="bg-gray-50 text-xs uppercase text-gray-500 dark:bg-gray-700/50 dark:text-gray-400">
            <tr>
              <th class="px-4 py-2.5">{t('Name', $locale)}</th>
              <th class="px-4 py-2.5">Size</th>
              <th class="px-4 py-2.5 text-right">{t('Actions', $locale)}</th>
            </tr>
          </thead>
          <tbody class="divide-y divide-gray-200 dark:divide-gray-700">
            {#if entries.length === 0}
              <tr>
                <td colspan={3} class="px-4 py-6 text-center text-gray-500 dark:text-gray-400">
                  Directory is empty.
                </td>
              </tr>
            {:else}
              {#each entries as entry (entry.path)}
                <tr class="hover:bg-gray-50 dark:hover:bg-gray-700/40">
                  <td class="px-4 py-2.5">
                    <button
                      type="button"
                      onclick={() => void handleSelectEntry(entry)}
                      class="inline-flex items-center gap-2 font-medium text-blue-600 hover:underline dark:text-blue-400"
                    >
                      {#if entry.kind === 'dir'}
                        <Folder class="w-4 h-4" />
                      {:else}
                        <FileText class="w-4 h-4" />
                      {/if}
                      {entry.name}
                    </button>
                  </td>
                  <td class="px-4 py-2.5 text-gray-600 dark:text-gray-300">
                    {entry.kind === 'dir' ? '-' : `${entry.size} B`}
                  </td>
                  <td class="px-4 py-2.5 text-right space-x-2">
                    <button
                      type="button"
                      aria-label={`Rename ${entry.name}`}
                      onclick={() => {
                        renameFrom = entry.path;
                        renameTo = entry.path;
                      }}
                      class="inline-flex items-center rounded border border-gray-300 px-2 py-1 text-xs text-gray-700 hover:bg-gray-100 dark:border-gray-600 dark:text-gray-200 dark:hover:bg-gray-700"
                    >
                      <Edit3 class="w-3.5 h-3.5" />
                    </button>
                    <button
                      type="button"
                      aria-label={`Delete ${entry.name}`}
                      onclick={() => void handleDeleteEntry(entry)}
                      class="inline-flex items-center rounded border border-red-300 px-2 py-1 text-xs text-red-600 hover:bg-red-50 dark:border-red-800 dark:text-red-400 dark:hover:bg-red-900/30"
                    >
                      <Trash2 class="w-3.5 h-3.5" />
                    </button>
                  </td>
                </tr>
              {/each}
            {/if}
          </tbody>
        </table>
      </div>

      <form
        onsubmit={handleSaveFile}
        class="rounded-lg border border-gray-200 bg-white p-4 space-y-4 dark:border-gray-700 dark:bg-gray-800"
      >
        <div class="flex items-center justify-between">
          <h2 class="text-lg font-semibold text-gray-900 dark:text-white">File Editor</h2>
          <button
            type="button"
            onclick={() => {
              editorPath = currentPath ? `${currentPath}/new-file.txt` : 'new-file.txt';
              editorContent = '';
            }}
            class="inline-flex items-center gap-1 rounded border border-gray-300 px-2.5 py-1 text-xs font-medium text-gray-700 hover:bg-gray-50 dark:border-gray-600 dark:text-gray-200"
          >
            <Plus class="w-3.5 h-3.5" />
            New File
          </button>
        </div>

        <div>
          <label
            for="file-editor-path"
            class="block text-sm font-medium text-gray-700 dark:text-gray-300 mb-1"
          >
            File Path
          </label>
          <input
            id="file-editor-path"
            type="text"
            bind:value={editorPath}
            placeholder="index.html"
            class="w-full rounded-lg border border-gray-300 px-3 py-2 text-sm text-gray-900 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          />
        </div>

        <div>
          <label
            for="file-editor-content"
            class="block text-sm font-medium text-gray-700 dark:text-gray-300 mb-1"
          >
            File Content
          </label>
          <textarea
            id="file-editor-content"
            rows={10}
            bind:value={editorContent}
            class="w-full rounded-lg border border-gray-300 px-3 py-2 font-mono text-sm text-gray-900 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          ></textarea>
        </div>

        <button
          type="submit"
          disabled={busy || !editorPath.trim()}
          class="rounded-lg brand-button px-4 py-2 text-sm font-medium text-white disabled:opacity-50"
        >
          Save File
        </button>
      </form>
    </div>
  {/if}
</div>

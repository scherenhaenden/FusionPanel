<script lang="ts">
  import { api, type DatabaseRecord } from '$lib/api';
  import type { DatabaseSchemaResponse } from '$lib/types/net_db_ext';

  interface Props {
    databases: DatabaseRecord[];
  }

  let { databases }: Props = $props();

  let selectedDbId = $state('');
  let schema = $state<DatabaseSchemaResponse | null>(null);
  let query = $state('SELECT 1');
  let rows = $state<Array<Record<string, unknown>>>([]);
  let err = $state<string | null>(null);

  $effect(() => {
    if (!selectedDbId && databases.length > 0) {
      selectedDbId = databases[0].id;
    }
  });

  async function handleLoadSchema() {
    if (!selectedDbId) return;
    err = null;
    try {
      schema = await api.getDatabaseSchema(selectedDbId);
    } catch (e) {
      err = e instanceof Error ? e.message : 'Failed to load schema.';
    }
  }

  async function handleRunQuery(e: SubmitEvent) {
    e.preventDefault();
    if (!selectedDbId) return;
    err = null;
    try {
      const res = await api.runReadonlyDatabaseQuery(selectedDbId, query);
      rows = res.rows;
    } catch (e) {
      err = e instanceof Error ? e.message : 'Query rejected.';
    }
  }
</script>

{#if databases.length > 0}
  <section class="mt-6 p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h2 class="text-lg font-semibold text-gray-900 dark:text-white">Read-Only SQL & Schema Explorer</h2>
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

    {#if err}
      <div class="text-xs text-red-600 dark:text-red-400">{err}</div>
    {/if}

    {#if schema}
      <div class="text-xs text-gray-600 dark:text-gray-300">
        Tables ({schema.tables.length}): {schema.tables.map((tbl) => tbl.table_name).join(', ')}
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

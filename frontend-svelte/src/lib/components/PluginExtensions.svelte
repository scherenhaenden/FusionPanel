<script lang="ts">
  import { getPluginExtensions, type PluginExtension, type PluginSlot } from '$lib/api/pluginExtensions';

  interface Props {
    slot: PluginSlot;
    siteId?: string;
  }

  let { slot, siteId }: Props = $props();

  interface Loaded {
    scope: string;
    extensions: PluginExtension[];
  }

  let loaded = $state<Loaded | null>(null);
  let scope = $derived(`${slot}:${siteId || ''}`);

  $effect(() => {
    const currentScope = scope;
    const currentSlot = slot;
    const currentSiteId = siteId;
    if (currentSlot === 'site_details' && !currentSiteId) return;

    let current = true;
    void getPluginExtensions(currentSlot, currentSiteId)
      .then((extensions) => {
        if (current) {
          loaded = {
            scope: currentScope,
            extensions: extensions
              .filter(
                (entry) =>
                  entry &&
                  entry.slot === currentSlot &&
                  typeof entry.plugin_id === 'string' &&
                  typeof entry.plugin_name === 'string' &&
                  entry.plugin_name.length <= 80 &&
                  typeof entry.label === 'string' &&
                  entry.label.length <= 80
              )
              .slice(0, 100),
          };
        }
      })
      .catch(() => {
        if (current) loaded = { scope: currentScope, extensions: [] };
      });

    return () => {
      current = false;
    };
  });

  let extensions = $derived(loaded?.scope === scope ? loaded.extensions : []);
</script>

{#if extensions.length > 0}
  <section
    aria-label="Plugin extensions"
    class="space-y-2 rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800"
  >
    <h2 class="font-semibold text-gray-900 dark:text-white">Plugin extensions</h2>
    <ul class="space-y-1">
      {#each extensions as entry, index (`${entry.plugin_id}:${index}`)}
        <li class="text-sm text-gray-700 dark:text-gray-300">
          <span>{entry.label}</span>
          <span class="ms-2 text-gray-500 dark:text-gray-400">({entry.plugin_name})</span>
        </li>
      {/each}
    </ul>
  </section>
{/if}

<script lang="ts">
  import { api, type ContainerRecord } from '$lib/api';
  import type {
    ContainerAutoscaleEvent,
    ContainerAutoscalePolicy,
  } from '$lib/types/ha_mig_ext';

  interface Props {
    containers: ContainerRecord[];
  }

  let { containers }: Props = $props();

  let selectedId = $state('');
  let minReplicas = $state(1);
  let maxReplicas = $state(5);
  let targetCpu = $state(70);
  let targetMem = $state(80);
  let evalCpu = $state(140);
  let evalMem = $state(50);
  let policy = $state<ContainerAutoscalePolicy | null>(null);
  let events = $state<ContainerAutoscaleEvent[]>([]);
  let statusMsg = $state<string | null>(null);
  let err = $state<string | null>(null);

  $effect(() => {
    if (!selectedId && containers.length > 0) {
      selectedId = containers[0].id;
    }
  });

  $effect(() => {
    const id = selectedId;
    if (!id || typeof api.getContainerAutoscale !== 'function') return;
    void api
      .getContainerAutoscale(id)
      .then((res) => {
        policy = res.policy;
        events = res.events;
        if (res.policy) {
          minReplicas = res.policy.min_replicas;
          maxReplicas = res.policy.max_replicas;
          targetCpu = res.policy.target_cpu_pct;
          targetMem = res.policy.target_mem_pct;
        }
      })
      .catch(() => {});
  });

  async function handleSave(e: SubmitEvent) {
    e.preventDefault();
    if (!selectedId) return;
    err = null;
    statusMsg = null;
    try {
      const saved = await api.upsertContainerAutoscale(selectedId, {
        min_replicas: minReplicas,
        max_replicas: maxReplicas,
        target_cpu_pct: targetCpu,
        target_mem_pct: targetMem,
        cooldown_secs: 60,
        enabled: true,
      });
      policy = saved;
      statusMsg = 'Autoscaling policy saved.';
    } catch (error) {
      err = error instanceof Error ? error.message : 'Failed to save autoscaling policy.';
    }
  }

  async function handleEvaluate() {
    if (!selectedId) return;
    err = null;
    statusMsg = null;
    try {
      const res = await api.evaluateContainerAutoscale(selectedId, {
        cpu_pct: evalCpu,
        mem_pct: evalMem,
      });
      policy = res.policy;
      events = [res.event, ...events];
      statusMsg = `Evaluated: ${res.event.action} (${res.event.previous_replicas} -> ${res.event.desired_replicas} replicas).`;
    } catch (error) {
      err = error instanceof Error ? error.message : 'Evaluation failed.';
    }
  }
</script>

{#if containers.length > 0}
  <section class="mt-6 p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-4">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div>
        <h2 class="text-lg font-semibold text-gray-900 dark:text-white">
          Horizontal Container Autoscaling
        </h2>
        <p class="text-xs text-gray-500 dark:text-gray-400">
          Configure replica bounds and CPU/Memory targets, and evaluate scaling decisions.
        </p>
      </div>
      <select
        aria-label="Autoscale Container"
        bind:value={selectedId}
        class="px-2.5 py-1 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      >
        {#each containers as c (c.id)}
          <option value={c.id}>
            {c.name} ({c.state})
          </option>
        {/each}
      </select>
    </div>

    {#if err}
      <div class="text-xs text-red-600 dark:text-red-400">{err}</div>
    {/if}
    {#if statusMsg}
      <div class="text-xs text-green-600 dark:text-green-400">{statusMsg}</div>
    {/if}

    <form onsubmit={handleSave} class="grid grid-cols-2 md:grid-cols-5 gap-2 text-xs">
      <label class="space-y-1">
        <span class="text-gray-600 dark:text-gray-300">Min Replicas</span>
        <input
          type="number"
          min={1}
          max={100}
          bind:value={minReplicas}
          class="w-full px-2 py-1 rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
      </label>
      <label class="space-y-1">
        <span class="text-gray-600 dark:text-gray-300">Max Replicas</span>
        <input
          type="number"
          min={1}
          max={100}
          bind:value={maxReplicas}
          class="w-full px-2 py-1 rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
      </label>
      <label class="space-y-1">
        <span class="text-gray-600 dark:text-gray-300">Target CPU %</span>
        <input
          type="number"
          min={1}
          max={100}
          bind:value={targetCpu}
          class="w-full px-2 py-1 rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
      </label>
      <label class="space-y-1">
        <span class="text-gray-600 dark:text-gray-300">Target Mem %</span>
        <input
          type="number"
          min={1}
          max={100}
          bind:value={targetMem}
          class="w-full px-2 py-1 rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
      </label>
      <div class="flex items-end">
        <button
          type="submit"
          class="w-full px-3 py-1.5 rounded brand-button text-white font-medium"
        >
          Save Autoscale Policy
        </button>
      </div>
    </form>

    <div class="flex flex-wrap items-center gap-2 text-xs">
      <span class="text-gray-600 dark:text-gray-300">
        Current Replicas: {policy?.current_replicas ?? minReplicas}
      </span>
      <input
        type="number"
        aria-label="Eval CPU %"
        bind:value={evalCpu}
        class="w-20 px-2 py-1 rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      />
      <input
        type="number"
        aria-label="Eval Mem %"
        bind:value={evalMem}
        class="w-20 px-2 py-1 rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      />
      <button
        type="button"
        onclick={() => void handleEvaluate()}
        class="px-3 py-1 rounded bg-indigo-600 text-white font-medium hover:bg-indigo-700"
      >
        Evaluate Scaling
      </button>
    </div>

    {#if events.length > 0}
      <div class="text-xs text-gray-600 dark:text-gray-300 space-y-1">
        {#each events.slice(0, 3) as ev (ev.event_id)}
          <div>
            {ev.action}: {ev.previous_replicas} → {ev.desired_replicas} ({ev.reason})
          </div>
        {/each}
      </div>
    {/if}
  </section>
{/if}

<script lang="ts">
  import { onMount } from 'svelte';
  import { locale, t } from '$lib/localization';
  import { api, type ContainerRecord } from '$lib/api';
  import type {
    ComposeStackRecord,
    ContainerSleepPolicyRecord,
    GpuPassthroughRecord,
    HostGpuInventoryResponse,
  } from '$lib/types/containers_adv_ext';

  interface Props {
    containers?: ContainerRecord[];
  }

  let { containers = [] }: Props = $props();

  const DEFAULT_COMPOSE_YAML = `services:
  web:
    image: nginx:1.27
    ports:
      - "8080:80"
    volumes:
      - web_data:/usr/share/nginx/html
  db:
    image: postgres:16
    volumes:
      - pg_data:/var/lib/postgresql/data
volumes:
  web_data:
  pg_data:`;

  function extractApiError(error: unknown, fallback: string): string {
    if (typeof error === 'object' && error !== null && 'response' in error) {
      const data = (
        error as { response?: { data?: { error?: { message?: string } | string; message?: string } } }
      ).response?.data;
      if (typeof data?.message === 'string' && data.message) return data.message;
      if (typeof data?.error === 'string' && data.error) return data.error;
      if (
        typeof data?.error === 'object' &&
        data.error !== null &&
        typeof data.error.message === 'string'
      ) {
        return data.error.message;
      }
    }
    if (error instanceof Error && error.message) return error.message;
    return fallback;
  }

  let stacks = $state<ComposeStackRecord[]>([]);
  let gpuInventory = $state<HostGpuInventoryResponse>({
    gpus: [],
    summary: { gpu_count: 0, total_vram_mb: 0, used_vram_mb: 0, free_vram_mb: 0 },
  });
  let allocations = $state<GpuPassthroughRecord[]>([]);
  let sleepPolicies = $state<ContainerSleepPolicyRecord[]>([]);

  // Compose Stack form
  let stackName = $state('app-stack');
  let composeYaml = $state(DEFAULT_COMPOSE_YAML);
  let allowHostNetwork = $state(false);

  // GPU registration form
  let gpuIndex = $state('0');
  let gpuVendor = $state('nvidia');
  let gpuModel = $state('NVIDIA L4');
  let gpuVramMb = $state('24576');
  let gpuDriver = $state('550.54.14');

  // GPU passthrough form
  let gpuTargetContainerId = $state('');
  let gpuIndicesInput = $state('0');
  let vramLimitMb = $state('8192');

  // Sleep policy form
  let sleepContainerId = $state('');
  let idleTimeoutSecs = $state('300');
  let wakeTimeoutMs = $state('500');
  let sleepEnabled = $state(true);

  let statusMsg = $state<string | null>(null);
  let err = $state<string | null>(null);

  async function loadAll() {
    try {
      if (typeof api.listComposeStacks !== 'function') return;
      const [s, g, a, p] = await Promise.all([
        api.listComposeStacks(),
        api.listHostGpus(),
        api.listGpuAllocations(),
        api.listSleepPolicies(),
      ]);
      stacks = s;
      gpuInventory = g;
      allocations = a;
      sleepPolicies = p;
    } catch {
      // Ignore initial unauthenticated load errors
    }
  }

  onMount(() => {
    void loadAll();
  });

  $effect(() => {
    if (containers.length > 0) {
      if (!gpuTargetContainerId) gpuTargetContainerId = containers[0].id;
      if (!sleepContainerId) sleepContainerId = containers[0].id;
    }
  });

  async function handleCreateStack(e: SubmitEvent) {
    e.preventDefault();
    err = null;
    statusMsg = null;
    try {
      const created = await api.createComposeStack({
        name: stackName,
        compose_yaml: composeYaml,
        allow_host_network: allowHostNetwork,
      });
      statusMsg = `Created Compose stack "${created.name}" on network ${created.isolated_network}.`;
      await loadAll();
    } catch (error) {
      err = extractApiError(error, 'Failed to create Compose stack.');
    }
  }

  async function handleStackAction(stackId: string, action: 'deploy' | 'stop' | 'delete') {
    err = null;
    statusMsg = null;
    try {
      if (action === 'deploy') {
        const res = await api.deployComposeStack(stackId);
        statusMsg = `Stack "${res.name}" deployed (${res.state}).`;
      } else if (action === 'stop') {
        const res = await api.stopComposeStack(stackId);
        statusMsg = `Stack "${res.name}" stopped (${res.state}).`;
      } else {
        await api.deleteComposeStack(stackId);
        statusMsg = 'Compose stack deleted.';
      }
      await loadAll();
    } catch (error) {
      err = extractApiError(error, `Failed to ${action} Compose stack.`);
    }
  }

  async function handleRegisterGpu(e: SubmitEvent) {
    e.preventDefault();
    err = null;
    statusMsg = null;
    try {
      const gpu = await api.registerHostGpu({
        device_index: Number(gpuIndex) || 0,
        vendor: gpuVendor,
        model: gpuModel,
        vram_mb: Number(gpuVramMb) || 16384,
        driver_version: gpuDriver,
        healthy: true,
      });
      statusMsg = `Registered GPU #${gpu.device_index} (${gpu.model}, ${gpu.vram_mb} MB VRAM).`;
      await loadAll();
    } catch (error) {
      err = extractApiError(error, 'Failed to register GPU.');
    }
  }

  async function handleAttachGpu(e: SubmitEvent) {
    e.preventDefault();
    if (!gpuTargetContainerId) return;
    err = null;
    statusMsg = null;
    try {
      const indices = gpuIndicesInput
        .split(',')
        .map((v) => Number(v.trim()))
        .filter((n) => !Number.isNaN(n));
      const alloc = await api.attachContainerGpuPassthrough(gpuTargetContainerId, {
        gpu_indices: indices,
        vram_limit_mb: Number(vramLimitMb) || 1024,
      });
      statusMsg = `Attached GPU(s) [${alloc.gpu_indices.join(', ')}] (${alloc.vram_limit_mb} MB VRAM) to container.`;
      await loadAll();
    } catch (error) {
      err = extractApiError(error, 'Failed to attach GPU passthrough.');
    }
  }

  async function handleDetachGpu(targetId: string) {
    err = null;
    statusMsg = null;
    try {
      await api.detachContainerGpuPassthrough(targetId);
      statusMsg = 'Detached GPU passthrough.';
      await loadAll();
    } catch (error) {
      err = extractApiError(error, 'Failed to detach GPU passthrough.');
    }
  }

  async function handleSaveSleepPolicy(e: SubmitEvent) {
    e.preventDefault();
    if (!sleepContainerId) return;
    err = null;
    statusMsg = null;
    try {
      const policy = await api.upsertContainerSleepPolicy(sleepContainerId, {
        idle_timeout_secs: Number(idleTimeoutSecs) || 300,
        wake_timeout_ms: Number(wakeTimeoutMs) || 500,
        enabled: sleepEnabled,
      });
      statusMsg = `Saved sleep policy for container (${policy.idle_timeout_secs}s idle timeout).`;
      await loadAll();
    } catch (error) {
      err = extractApiError(error, 'Failed to save sleep policy.');
    }
  }

  async function handleCheckSleep(containerId: string, timeoutSecs: number) {
    err = null;
    statusMsg = null;
    try {
      const res = await api.checkContainerSleep(containerId, timeoutSecs);
      statusMsg = res.slept ? 'Container transitioned to sleeping.' : `Container remains ${res.state}.`;
      await loadAll();
    } catch (error) {
      err = extractApiError(error, 'Inactivity check failed.');
    }
  }

  async function handleWake(containerId: string) {
    err = null;
    statusMsg = null;
    try {
      const res = await api.wakeContainer(containerId);
      statusMsg = `Woke container in ${res.woke_in_ms} ms (${res.previous_state} -> ${res.state}).`;
      await loadAll();
    } catch (error) {
      err = extractApiError(error, 'Failed to wake container.');
    }
  }
</script>

<div class="space-y-6 mt-6">
  {#if err}
    <div
      role="alert"
      class="rounded-lg border border-red-200 bg-red-50 px-4 py-3 text-sm text-red-700 dark:border-red-800 dark:bg-red-900/30 dark:text-red-200"
    >
      {err}
    </div>
  {/if}
  {#if statusMsg}
    <div class="rounded-lg border border-green-200 bg-green-50 px-4 py-3 text-sm text-green-700 dark:border-green-800 dark:bg-green-900/30 dark:text-green-200">
      {statusMsg}
    </div>
  {/if}

  <!-- CTR-02: Docker Compose Stacks -->
  <section class="rounded-lg border border-gray-200 bg-white p-5 shadow-sm dark:border-gray-700 dark:bg-gray-800 space-y-4">
    <div>
      <h2 class="text-lg font-semibold text-gray-900 dark:text-white">
        Docker Compose Stacks
      </h2>
      <p class="text-xs text-gray-500 dark:text-gray-400">
        Deploy multi-service stacks with isolated <code>fp-net-{'{stack}'}</code> networks
        and Compose YAML safety validation.
      </p>
    </div>

    <form onsubmit={handleCreateStack} class="space-y-3">
      <div class="grid grid-cols-1 md:grid-cols-2 gap-3">
        <div>
          <label
            for="compose-stack-name"
            class="block text-xs font-medium text-gray-700 dark:text-gray-300 mb-1"
          >
            Stack Name
          </label>
          <input
            id="compose-stack-name"
            type="text"
            bind:value={stackName}
            class="w-full rounded border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
          />
        </div>
        <div class="flex items-end">
          <label class="flex items-center gap-2 text-xs text-gray-700 dark:text-gray-300">
            <input
              type="checkbox"
              bind:checked={allowHostNetwork}
            />
            Allow <code>network_mode: host</code>
          </label>
        </div>
      </div>
      <div>
        <label
          for="compose-yaml-input"
          class="block text-xs font-medium text-gray-700 dark:text-gray-300 mb-1"
        >
          Compose YAML
        </label>
        <textarea
          id="compose-yaml-input"
          rows={5}
          bind:value={composeYaml}
          class="w-full rounded border border-gray-300 bg-white px-3 py-2 font-mono text-xs dark:border-gray-600 dark:bg-gray-700 dark:text-white"
        ></textarea>
      </div>
      <button
        type="submit"
        class="rounded brand-button px-3 py-1.5 text-xs font-medium text-white"
      >
        Create Compose Stack
      </button>
    </form>

    {#if stacks.length > 0}
      <div class="overflow-x-auto">
        <table class="min-w-full text-xs">
          <thead>
            <tr class="border-b border-gray-200 dark:border-gray-700 text-left text-gray-500">
              <th class="py-2 pr-3">Stack</th>
              <th class="py-2 pr-3">Network</th>
              <th class="py-2 pr-3">Services</th>
              <th class="py-2 pr-3">Volumes</th>
              <th class="py-2 pr-3">{t('State', $locale)}</th>
              <th class="py-2">{t('Actions', $locale)}</th>
            </tr>
          </thead>
          <tbody class="divide-y divide-gray-100 dark:divide-gray-700">
            {#each stacks as s (s.id)}
              <tr>
                <td class="py-2 pr-3 font-medium text-gray-900 dark:text-white">
                  {s.name}
                </td>
                <td class="py-2 pr-3 font-mono text-gray-600 dark:text-gray-300">
                  {s.isolated_network}
                </td>
                <td class="py-2 pr-3 text-gray-700 dark:text-gray-300">
                  {s.services.map((svc) => svc.name).join(', ')}
                </td>
                <td class="py-2 pr-3 text-gray-600 dark:text-gray-400">
                  {s.named_volumes.join(', ') || '—'}
                </td>
                <td class="py-2 pr-3">
                  <span class="rounded bg-gray-100 px-2 py-0.5 font-medium text-gray-800 dark:bg-gray-700 dark:text-gray-200">
                    {s.state}
                  </span>
                </td>
                <td class="py-2 flex gap-1.5">
                  <button
                    type="button"
                    onclick={() => void handleStackAction(s.id, 'deploy')}
                    class="rounded bg-green-600 px-2 py-1 text-white hover:bg-green-700"
                  >
                    Deploy
                  </button>
                  <button
                    type="button"
                    onclick={() => void handleStackAction(s.id, 'stop')}
                    class="rounded bg-amber-600 px-2 py-1 text-white hover:bg-amber-700"
                  >
                    {t('Stop', $locale)}
                  </button>
                  <button
                    type="button"
                    onclick={() => void handleStackAction(s.id, 'delete')}
                    class="rounded bg-red-600 px-2 py-1 text-white hover:bg-red-700"
                  >
                    {t('Delete', $locale)}
                  </button>
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/if}
  </section>

  <!-- CTR-07: GPU Passthrough & VRAM Reporting -->
  <section class="rounded-lg border border-gray-200 bg-white p-5 shadow-sm dark:border-gray-700 dark:bg-gray-800 space-y-4">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div>
        <h2 class="text-lg font-semibold text-gray-900 dark:text-white">
          GPU Passthrough &amp; VRAM Reporting
        </h2>
        <p class="text-xs text-gray-500 dark:text-gray-400">
          {gpuInventory.summary.gpu_count} GPUs · {gpuInventory.summary.used_vram_mb} /
          {gpuInventory.summary.total_vram_mb} MB VRAM used ({gpuInventory.summary.free_vram_mb}
          MB free)
        </p>
      </div>
    </div>

    <div class="grid grid-cols-1 lg:grid-cols-2 gap-4">
      <form onsubmit={handleRegisterGpu} class="space-y-2 rounded border border-gray-200 p-3 dark:border-gray-700">
        <h3 class="text-xs font-semibold uppercase tracking-wide text-gray-500">
          Register Host GPU
        </h3>
        <div class="grid grid-cols-2 gap-2">
          <input
            aria-label="GPU Index"
            type="number"
            bind:value={gpuIndex}
            placeholder="Index"
            class="rounded border border-gray-300 px-2 py-1 text-xs dark:border-gray-600 dark:bg-gray-700 dark:text-white"
          />
          <input
            aria-label="GPU Vendor"
            type="text"
            bind:value={gpuVendor}
            placeholder="Vendor"
            class="rounded border border-gray-300 px-2 py-1 text-xs dark:border-gray-600 dark:bg-gray-700 dark:text-white"
          />
          <input
            aria-label="GPU Model"
            type="text"
            bind:value={gpuModel}
            placeholder="Model"
            class="rounded border border-gray-300 px-2 py-1 text-xs dark:border-gray-600 dark:bg-gray-700 dark:text-white"
          />
          <input
            aria-label="GPU VRAM MB"
            type="number"
            bind:value={gpuVramMb}
            placeholder="VRAM MB"
            class="rounded border border-gray-300 px-2 py-1 text-xs dark:border-gray-600 dark:bg-gray-700 dark:text-white"
          />
          <input
            aria-label="Driver Version"
            type="text"
            bind:value={gpuDriver}
            placeholder="Driver Version"
            class="col-span-2 rounded border border-gray-300 px-2 py-1 text-xs dark:border-gray-600 dark:bg-gray-700 dark:text-white"
          />
        </div>
        <button
          type="submit"
          class="rounded bg-indigo-600 px-3 py-1 text-xs font-medium text-white hover:bg-indigo-700"
        >
          Register GPU
        </button>
      </form>

      <form onsubmit={handleAttachGpu} class="space-y-2 rounded border border-gray-200 p-3 dark:border-gray-700">
        <h3 class="text-xs font-semibold uppercase tracking-wide text-gray-500">
          Attach GPU Passthrough
        </h3>
        <select
          aria-label="GPU Target Container"
          bind:value={gpuTargetContainerId}
          class="w-full rounded border border-gray-300 px-2 py-1 text-xs dark:border-gray-600 dark:bg-gray-700 dark:text-white"
        >
          {#if containers.length === 0}
            <option value="">No containers</option>
          {:else}
            {#each containers as c (c.id)}
              <option value={c.id}>
                {c.name} ({c.state})
              </option>
            {/each}
          {/if}
        </select>
        <div class="grid grid-cols-2 gap-2">
          <input
            aria-label="GPU Indices"
            type="text"
            bind:value={gpuIndicesInput}
            placeholder="0,1"
            class="rounded border border-gray-300 px-2 py-1 text-xs dark:border-gray-600 dark:bg-gray-700 dark:text-white"
          />
          <input
            aria-label="VRAM Limit MB"
            type="number"
            bind:value={vramLimitMb}
            placeholder="VRAM Limit MB"
            class="rounded border border-gray-300 px-2 py-1 text-xs dark:border-gray-600 dark:bg-gray-700 dark:text-white"
          />
        </div>
        <button
          type="submit"
          disabled={!gpuTargetContainerId}
          class="rounded brand-button px-3 py-1 text-xs font-medium text-white disabled:opacity-50"
        >
          Attach GPU
        </button>
      </form>
    </div>

    {#if gpuInventory.gpus.length > 0}
      <div class="space-y-1 text-xs">
        {#each gpuInventory.gpus as g (g.id)}
          <div class="flex items-center justify-between rounded bg-gray-50 px-3 py-1.5 dark:bg-gray-700/50">
            <span>
              #{g.device_index} {g.model} ({g.vendor}, driver {g.driver_version})
            </span>
            <span class="font-mono">
              {g.vram_used_mb} / {g.vram_mb} MB
            </span>
          </div>
        {/each}
      </div>
    {/if}

    {#if allocations.length > 0}
      <div class="space-y-1 text-xs">
        {#each allocations as a (a.id)}
          <div class="flex items-center justify-between rounded border border-gray-200 px-3 py-1.5 dark:border-gray-700">
            <span>
              {a.target_kind} {a.target_id} · GPUs [{a.gpu_indices.join(', ')}] ·
              {a.vram_limit_mb} MB
            </span>
            <button
              type="button"
              onclick={() => void handleDetachGpu(a.target_id)}
              class="text-red-600 hover:underline"
            >
              Detach
            </button>
          </div>
        {/each}
      </div>
    {/if}
  </section>

  <!-- CTR-12: Idle Container Sleep / Wake -->
  <section class="rounded-lg border border-gray-200 bg-white p-5 shadow-sm dark:border-gray-700 dark:bg-gray-800 space-y-4">
    <div>
      <h2 class="text-lg font-semibold text-gray-900 dark:text-white">
        Idle Container Sleep &amp; Wake
      </h2>
      <p class="text-xs text-gray-500 dark:text-gray-400">
        Configure inactivity sleep timeouts and sub-second HTTP wake for idle containers.
      </p>
    </div>

    <form onsubmit={handleSaveSleepPolicy} class="grid grid-cols-1 md:grid-cols-4 gap-3 items-end">
      <div>
        <label
          for="sleep-container-select"
          class="block text-xs font-medium text-gray-700 dark:text-gray-300 mb-1"
        >
          {t('Container', $locale)}
        </label>
        <select
          id="sleep-container-select"
          bind:value={sleepContainerId}
          class="w-full rounded border border-gray-300 px-2 py-1.5 text-xs dark:border-gray-600 dark:bg-gray-700 dark:text-white"
        >
          {#if containers.length === 0}
            <option value="">No containers</option>
          {:else}
            {#each containers as c (c.id)}
              <option value={c.id}>
                {c.name} ({c.state})
              </option>
            {/each}
          {/if}
        </select>
      </div>
      <div>
        <label
          for="idle-timeout-secs"
          class="block text-xs font-medium text-gray-700 dark:text-gray-300 mb-1"
        >
          Idle Timeout (s)
        </label>
        <input
          id="idle-timeout-secs"
          type="number"
          bind:value={idleTimeoutSecs}
          class="w-full rounded border border-gray-300 px-2 py-1.5 text-xs dark:border-gray-600 dark:bg-gray-700 dark:text-white"
        />
      </div>
      <div>
        <label
          for="wake-timeout-ms"
          class="block text-xs font-medium text-gray-700 dark:text-gray-300 mb-1"
        >
          Wake Timeout (ms)
        </label>
        <input
          id="wake-timeout-ms"
          type="number"
          bind:value={wakeTimeoutMs}
          class="w-full rounded border border-gray-300 px-2 py-1.5 text-xs dark:border-gray-600 dark:bg-gray-700 dark:text-white"
        />
      </div>
      <div class="flex items-center gap-3">
        <label class="flex items-center gap-1.5 text-xs text-gray-700 dark:text-gray-300">
          <input
            type="checkbox"
            bind:checked={sleepEnabled}
          />
          {t('Enabled', $locale)}
        </label>
        <button
          type="submit"
          disabled={!sleepContainerId}
          class="rounded brand-button px-3 py-1.5 text-xs font-medium text-white disabled:opacity-50"
        >
          Save Sleep Policy
        </button>
      </div>
    </form>

    {#if sleepPolicies.length > 0}
      <div class="space-y-2 text-xs">
        {#each sleepPolicies as p (p.container_id)}
          <div class="flex flex-wrap items-center justify-between gap-2 rounded border border-gray-200 px-3 py-2 dark:border-gray-700">
            <div>
              <span class="font-mono font-medium">{p.container_id}</span> · State:
              <span class="font-semibold">{p.sleep_state}</span> · Timeout:
              {p.idle_timeout_secs}s · Wakes: {p.wake_count}{p.last_woke_in_ms != null ? ` (last ${p.last_woke_in_ms} ms)` : ''}
            </div>
            <div class="flex gap-1.5">
              <button
                type="button"
                onclick={() => void handleCheckSleep(p.container_id, p.idle_timeout_secs)}
                class="rounded bg-amber-600 px-2 py-1 text-white hover:bg-amber-700"
              >
                Check Idle
              </button>
              <button
                type="button"
                onclick={() => void handleWake(p.container_id)}
                class="rounded bg-green-600 px-2 py-1 text-white hover:bg-green-700"
              >
                Wake
              </button>
            </div>
          </div>
        {/each}
      </div>
    {/if}
  </section>
</div>

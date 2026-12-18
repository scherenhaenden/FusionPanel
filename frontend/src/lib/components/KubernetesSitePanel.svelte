<script lang="ts">
  import { onMount } from 'svelte';
  import {
    kubernetesApi,
    type KubernetesCluster,
    type KubernetesSiteStatus,
  } from '$lib/api/kubernetes';

  interface Props {
    siteId: string;
  }

  let { siteId }: Props = $props();

  const message = (err: unknown): string => {
    const value = err as { response?: { data?: { error?: { message?: string } } }; message?: string };
    return value.response?.data?.error?.message || value.message || 'Kubernetes request failed.';
  };

  const fieldClass =
    'rounded border border-gray-300 bg-white px-3 py-2 text-gray-900 dark:border-gray-600 dark:bg-gray-900 dark:text-white';
  const buttonClass =
    'rounded border border-gray-300 px-3 py-2 text-sm disabled:cursor-not-allowed disabled:opacity-50 dark:border-gray-600';

  let clusters = $state<KubernetesCluster[]>([]);
  let clusterId = $state('');
  let status = $state<KubernetesSiteStatus | null>(null);
  let image = $state('');
  let port = $state('8080');
  let replicas = $state('1');
  let tls = $state(false);
  let busy = $state(true);
  let confirmDelete = $state(false);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);

  let cluster = $derived(clusters.find((item) => item.cluster_id === clusterId));
  let deployment = $derived(status?.objects.find((item) => item.kind === 'deployment'));

  onMount(() => {
    let current = true;
    kubernetesApi
      .clusters()
      .then((items) => {
        if (!current) return;
        clusters = items;
        clusterId = items[0]?.cluster_id || '';
      })
      .catch((err) => {
        if (current) error = message(err);
      })
      .finally(() => {
        if (current) busy = false;
      });
    return () => {
      current = false;
    };
  });

  $effect(() => {
    const activeClusterId = clusterId;
    const activeSiteId = siteId;
    let current = true;
    status = null;
    confirmDelete = false;
    tls = false;
    notice = null;
    if (!activeClusterId) {
      return () => {
        current = false;
      };
    }
    busy = true;
    kubernetesApi
      .status(activeClusterId, activeSiteId)
      .then((result) => {
        if (current) status = result;
      })
      .catch((err) => {
        if (current) error = message(err);
      })
      .finally(() => {
        if (current) busy = false;
      });
    return () => {
      current = false;
    };
  });

  async function refresh() {
    if (!clusterId || busy) return;
    busy = true;
    error = null;
    try {
      status = await kubernetesApi.status(clusterId, siteId);
    } catch (err) {
      error = message(err);
    } finally {
      busy = false;
    }
  }

  async function mutate(action: 'deploy' | 'scale' | 'remove') {
    if (!clusterId || busy) return;
    const count = Number(replicas);
    const portNumber = Number(port);
    if (action !== 'remove' && (!/^\d+$/.test(replicas) || count > 10)) {
      error = 'Replicas must be an integer from 0 to 10.';
      return;
    }
    if (
      action === 'deploy' &&
      (!/^\d+$/.test(port) ||
        portNumber < 1024 ||
        portNumber > 65535 ||
        !/^[a-z0-9._/:\-]+@sha256:[a-f0-9]{64}$/.test(image.trim()))
    ) {
      error = 'Enter an approved image with a SHA-256 digest and a valid port.';
      return;
    }
    busy = true;
    error = null;
    notice = null;
    confirmDelete = false;
    try {
      if (action === 'deploy') {
        await kubernetesApi.deploy(clusterId, siteId, {
          image: image.trim(),
          port: portNumber,
          replicas: count,
          tls: !!cluster?.tls_available && tls,
        });
      } else if (action === 'scale') {
        await kubernetesApi.scale(clusterId, siteId, count);
      } else {
        await kubernetesApi.remove(clusterId, siteId);
      }
      notice =
        action === 'remove'
          ? 'Deletion requested.'
          : action === 'scale'
            ? 'Scale requested.'
            : 'Deployment applied.';
      status = await kubernetesApi.status(clusterId, siteId);
    } catch (err) {
      error = message(err) + ' Refresh status before retrying.';
      status = null;
    } finally {
      busy = false;
    }
  }
</script>

<section
  aria-labelledby="kubernetes-site-heading"
  class="mt-5 space-y-4 rounded-lg border border-gray-200 bg-white p-5 dark:border-gray-700 dark:bg-gray-800"
>
  <h2 id="kubernetes-site-heading" class="text-xl font-semibold">Kubernetes deployment</h2>
  <p class="text-sm">
    Select a cluster provisioned by your operator. Images must be approved for that cluster.
  </p>

  {#if error}
    <p role="alert" class="text-red-700 dark:text-red-300">{error}</p>
  {/if}
  {#if notice}
    <p role="status">{notice}</p>
  {/if}
  {#if !busy && !clusters.length && !error}
    <p>No Kubernetes clusters are configured for this tenant.</p>
  {/if}

  {#if clusters.length > 0}
    <label class="flex flex-col gap-1">
      Kubernetes cluster
      <select
        class={fieldClass}
        value={clusterId}
        disabled={busy}
        onchange={(event) => {
          error = null;
          clusterId = event.currentTarget.value;
        }}
      >
        {#each clusters as item (item.cluster_id)}
          <option value={item.cluster_id}>{item.name} ({item.namespace})</option>
        {/each}
      </select>
    </label>

    <div aria-label="Kubernetes resource status">
      {#if status}
        {#if deployment}
          <p>
            Requested replicas: <strong>{deployment.spec?.replicas ?? 'unknown'}</strong> · Ready
            replicas: <strong>{deployment.status?.readyReplicas ?? 0}</strong>
          </p>
        {:else}
          <p>No deployment found.</p>
        {/if}
      {:else}
        <p>{busy ? 'Loading Kubernetes status…' : 'Status unavailable.'}</p>
      {/if}
      <button type="button" class={buttonClass} disabled={busy} onclick={() => void refresh()}>
        Refresh Kubernetes status
      </button>
    </div>

    <label class="flex flex-col gap-1">
      Container image
      <input
        class={fieldClass}
        bind:value={image}
        disabled={busy}
        placeholder="registry.example/app@sha256:…"
      />
    </label>

    <label class="flex flex-col gap-1">
      Container port
      <input
        class={fieldClass}
        type="number"
        min="1024"
        max="65535"
        bind:value={port}
        disabled={busy}
      />
    </label>

    <label class="flex flex-col gap-1">
      Replicas
      <input
        class={fieldClass}
        type="number"
        min="0"
        max="10"
        bind:value={replicas}
        disabled={busy}
      />
    </label>

    <label class="flex gap-2">
      <input
        type="checkbox"
        bind:checked={tls}
        disabled={busy || !cluster?.tls_available}
      />
      Enable TLS
    </label>

    <div class="flex flex-wrap gap-2">
      <button
        type="button"
        class={buttonClass}
        disabled={busy}
        onclick={() => void mutate('deploy')}
      >
        Deploy to Kubernetes
      </button>
      <button
        type="button"
        class={buttonClass}
        disabled={busy || !deployment}
        onclick={() => void mutate('scale')}
      >
        Scale deployment
      </button>
      {#if !confirmDelete}
        <button
          type="button"
          class={buttonClass}
          disabled={busy || !status?.objects.length}
          onclick={() => (confirmDelete = true)}
        >
          Delete deployment
        </button>
      {:else}
        <button
          type="button"
          class={buttonClass}
          disabled={busy}
          onclick={() => void mutate('remove')}
        >
          Confirm Kubernetes deletion
        </button>
        <button
          type="button"
          class={buttonClass}
          onclick={() => (confirmDelete = false)}
        >
          Cancel deletion
        </button>
      {/if}
    </div>

    <p class="text-sm">
      Deployment may wait for rollout and TLS readiness. Scaling reports the requested replica
      count.
    </p>
  {/if}
</section>

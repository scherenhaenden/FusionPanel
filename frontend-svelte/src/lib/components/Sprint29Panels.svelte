<script lang="ts">
  import { onMount } from 'svelte';
  import { api, type ContainerRecord } from '$lib/api';
  import type {
    ContainerAutoscaleEvent,
    ContainerAutoscalePolicy,
    HaClusterStateResponse,
    MigrationManifestRecord,
    MigrationPreflightResponse,
    MigrationTransportMode,
    SourcePanelKind,
  } from '$lib/types/ha_mig_ext';

  interface Props {
    panel?: 'migration' | 'ha' | 'autoscale' | 'all';
    onPlanCreated?: () => void;
    containers?: ContainerRecord[];
  }

  let { panel = 'all', onPlanCreated, containers = [] }: Props = $props();

  // MultiPanelMigrationPanel state
  let manifests = $state<MigrationManifestRecord[]>([]);
  let sourcePanel = $state<SourcePanelKind>('hestiacp');
  let transportMode = $state<MigrationTransportMode>('ssh_pull');
  let manifestText = $state(
    "DOMAIN='migrated.example.test'\nDOCROOT='/home/admin/web/migrated.example.test/public_html'\nDB='migrated_db'\nMAIL='info@migrated.example.test'"
  );
  let sourceHost = $state('legacy-panel.example.test');
  let exporterUrl = $state('https://legacy-panel.example.test:8443/export');
  let localPath = $state('/var/www/legacy');
  let preflight = $state<MigrationPreflightResponse | null>(null);
  let migStatusMsg = $state<string | null>(null);
  let migErr = $state<string | null>(null);

  async function loadManifests() {
    try {
      if (typeof api.listMigrationManifests !== 'function') return;
      manifests = await api.listMigrationManifests();
    } catch {
      // ignore initial load error in case of unauthenticated preview
    }
  }

  async function handleImport(e: SubmitEvent) {
    e.preventDefault();
    migErr = null;
    migStatusMsg = null;
    try {
      const res = await api.importMigrationManifest({
        source_panel: sourcePanel,
        manifest: manifestText,
        transport_mode: transportMode,
      });
      await api.configureMigrationTransport(res.manifest.plan_id, {
        mode: transportMode,
        source_host: transportMode === 'ssh_pull' ? sourceHost : undefined,
        exporter_url: transportMode === 'exporter_bundle' ? exporterUrl : undefined,
        local_source_path: transportMode === 'same_server' ? localPath : undefined,
      });
      migStatusMsg = `Imported ${sourcePanel} manifest for ${res.manifest.domains[0]?.domain ?? 'plan'}.`;
      await loadManifests();
      onPlanCreated?.();
    } catch (e) {
      migErr = e instanceof Error ? e.message : 'Failed to import panel manifest.';
    }
  }

  async function handlePreflight(planId: string) {
    migErr = null;
    try {
      preflight = await api.runMigrationPreflight(planId);
      await loadManifests();
    } catch (e) {
      migErr = e instanceof Error ? e.message : 'Preflight failed.';
    }
  }

  async function handleCutoverAction(
    planId: string,
    action: 'lower_ttl' | 'presync' | 'atomic_cutover'
  ) {
    migErr = null;
    try {
      await api.runMigrationCutoverControl(planId, {
        action,
        target_ttl_secs: action === 'lower_ttl' ? 60 : undefined,
      });
      migStatusMsg = `Executed ${action.replace('_', ' ')}.`;
      await loadManifests();
    } catch (e) {
      migErr = e instanceof Error ? e.message : 'Cutover control failed.';
    }
  }

  async function handleWholeRollback(planId: string) {
    migErr = null;
    try {
      await api.rollbackWholeMigration(planId);
      migStatusMsg = 'Whole-server rollback completed.';
      await loadManifests();
    } catch (e) {
      migErr = e instanceof Error ? e.message : 'Whole-server rollback failed.';
    }
  }

  // HaControlPlanePanel state
  let cluster = $state<HaClusterStateResponse | null>(null);
  let peerName = $state('');
  let peerEndpoint = $state('');
  let peerRole = $state<'leader' | 'follower'>('follower');
  let haStatusMsg = $state<string | null>(null);
  let haErr = $state<string | null>(null);

  async function loadHaCluster() {
    try {
      if (typeof api.getHaClusterState !== 'function') return;
      cluster = await api.getHaClusterState();
    } catch {
      // ignore when unauthenticated
    }
  }

  async function handleAddPeer(e: SubmitEvent) {
    e.preventDefault();
    haErr = null;
    haStatusMsg = null;
    try {
      await api.upsertHaPeer({ name: peerName.trim(), endpoint: peerEndpoint.trim(), role: peerRole });
      peerName = '';
      peerEndpoint = '';
      haStatusMsg = 'HA peer registered.';
      await loadHaCluster();
    } catch (e) {
      haErr = e instanceof Error ? e.message : 'Failed to register HA peer.';
    }
  }

  async function handleFailover(targetPeerId: string, rehearsal: boolean) {
    haErr = null;
    haStatusMsg = null;
    try {
      const res = await api.triggerHaFailover({
        target_peer_id: targetPeerId,
        rehearsal,
        fence_previous_leader: true,
      });
      haStatusMsg = `${res.event.rehearsal ? 'Failover rehearsal' : 'Failover'} promoted peer ${res.event.new_leader_id}.`;
      await loadHaCluster();
    } catch (e) {
      haErr = e instanceof Error ? e.message : 'Failover blocked by split-brain guard.';
    }
  }

  // ContainerAutoscalingPanel state
  let selectedContainerId = $state('');
  let minReplicas = $state(1);
  let maxReplicas = $state(5);
  let targetCpu = $state(70);
  let targetMem = $state(80);
  let evalCpu = $state(140);
  let evalMem = $state(50);
  let policy = $state<ContainerAutoscalePolicy | null>(null);
  let events = $state<ContainerAutoscaleEvent[]>([]);
  let autoStatusMsg = $state<string | null>(null);
  let autoErr = $state<string | null>(null);

  $effect(() => {
    if (!selectedContainerId && containers.length > 0) {
      selectedContainerId = containers[0].id;
    }
  });

  $effect(() => {
    const containerId = selectedContainerId;
    if (!containerId || typeof api.getContainerAutoscale !== 'function') return;
    void api
      .getContainerAutoscale(containerId)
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

  async function handleSaveAutoscale(e: SubmitEvent) {
    e.preventDefault();
    if (!selectedContainerId) return;
    autoErr = null;
    autoStatusMsg = null;
    try {
      const saved = await api.upsertContainerAutoscale(selectedContainerId, {
        min_replicas: Number(minReplicas),
        max_replicas: Number(maxReplicas),
        target_cpu_pct: Number(targetCpu),
        target_mem_pct: Number(targetMem),
        cooldown_secs: 60,
        enabled: true,
      });
      policy = saved;
      autoStatusMsg = 'Autoscaling policy saved.';
    } catch (e) {
      autoErr = e instanceof Error ? e.message : 'Failed to save autoscaling policy.';
    }
  }

  async function handleEvaluateAutoscale() {
    if (!selectedContainerId) return;
    autoErr = null;
    autoStatusMsg = null;
    try {
      const res = await api.evaluateContainerAutoscale(selectedContainerId, {
        cpu_pct: Number(evalCpu),
        mem_pct: Number(evalMem),
      });
      policy = res.policy;
      events = [res.event, ...events];
      autoStatusMsg = `Evaluated: ${res.event.action} (${res.event.previous_replicas} -> ${res.event.desired_replicas} replicas).`;
    } catch (e) {
      autoErr = e instanceof Error ? e.message : 'Evaluation failed.';
    }
  }

  onMount(() => {
    if (panel === 'migration' || panel === 'all') void loadManifests();
    if (panel === 'ha' || panel === 'all') void loadHaCluster();
  });
</script>

{#if panel === 'migration' || panel === 'all'}
  <section class="mt-6 p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-4">
    <div>
      <h2 class="text-lg font-semibold text-gray-900 dark:text-white">
        Multi-Panel Importer, Transport &amp; Cutover Control
      </h2>
      <p class="text-xs text-gray-500 dark:text-gray-400">
        Import HestiaCP, cPanel (cpmove), or Plesk (XML) manifests, configure SSH/Exporter/Same-Server transport, lower DNS TTL, pre-sync, and execute atomic cutover or whole-server rollback.
      </p>
    </div>

    {#if migErr}
      <div class="text-xs text-red-600 dark:text-red-400">{migErr}</div>
    {/if}
    {#if migStatusMsg}
      <div class="text-xs text-green-600 dark:text-green-400">{migStatusMsg}</div>
    {/if}

    <form onsubmit={handleImport} class="space-y-3">
      <div class="grid grid-cols-1 md:grid-cols-3 gap-2">
        <select
          aria-label="Source Panel"
          bind:value={sourcePanel}
          class="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        >
          <option value="hestiacp">HestiaCP</option>
          <option value="cpanel">cPanel (cpmove)</option>
          <option value="plesk">Plesk (XML)</option>
        </select>

        <select
          aria-label="Transport Mode"
          bind:value={transportMode}
          class="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        >
          <option value="ssh_pull">SSH Pull</option>
          <option value="exporter_bundle">Exporter Bundle</option>
          <option value="same_server">Same-Server</option>
        </select>

        {#if transportMode === 'ssh_pull'}
          <input
            type="text"
            bind:value={sourceHost}
            placeholder="Source SSH Host"
            class="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          />
        {:else if transportMode === 'exporter_bundle'}
          <input
            type="text"
            bind:value={exporterUrl}
            placeholder="Exporter URL"
            class="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          />
        {:else if transportMode === 'same_server'}
          <input
            type="text"
            bind:value={localPath}
            placeholder="/var/www/legacy"
            class="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          />
        {/if}
      </div>

      <textarea
        aria-label="Panel Manifest"
        rows={3}
        bind:value={manifestText}
        class="w-full px-3 py-1.5 text-xs font-mono rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      ></textarea>

      <button
        type="submit"
        class="px-3 py-1.5 text-sm font-medium rounded brand-button text-white"
      >
        Import Panel Manifest
      </button>
    </form>

    {#if preflight}
      <div class="p-3 rounded bg-gray-50 dark:bg-gray-900 text-xs space-y-1">
        <div class="font-semibold text-gray-800 dark:text-gray-200">
          Preflight ({preflight.mode}): {preflight.ok ? 'PASS' : 'WARNINGS'} · Dry-Run Items: {preflight.dry_run_diff.length}
        </div>
        {#each preflight.checks as c (c.name)}
          <div class="text-gray-600 dark:text-gray-300">
            {c.ok ? '✓' : '✗'} {c.name}: {c.detail}
          </div>
        {/each}
      </div>
    {/if}

    {#if manifests.length > 0}
      <div class="space-y-2">
        {#each manifests as m (m.plan_id)}
          <div class="p-3 rounded border border-gray-200 dark:border-gray-700 flex flex-wrap items-center justify-between gap-2 text-xs">
            <div>
              <div class="font-semibold text-gray-900 dark:text-white">
                {m.domains[0]?.domain ?? m.plan_id} ({m.source_panel}) · {m.cutover_state}
              </div>
              <div class="text-gray-500 dark:text-gray-400">
                Transport: {m.transport.mode} · DBs: {m.databases.length} · Mail: {m.mail_accounts.length} · Pre-syncs: {m.presync_count} · TTL lowered: {m.ttl_lowered ? 'yes' : 'no'}
              </div>
            </div>
            <div class="flex flex-wrap gap-1.5">
              <button
                type="button"
                onclick={() => void handlePreflight(m.plan_id)}
                class="px-2 py-1 rounded bg-gray-100 hover:bg-gray-200 dark:bg-gray-700 dark:text-white"
              >
                Preflight Dry-Run
              </button>
              <button
                type="button"
                onclick={() => void handleCutoverAction(m.plan_id, 'lower_ttl')}
                class="px-2 py-1 rounded bg-indigo-600 text-white hover:bg-indigo-700"
              >
                Lower TTL
              </button>
              <button
                type="button"
                onclick={() => void handleCutoverAction(m.plan_id, 'presync')}
                class="px-2 py-1 rounded bg-blue-600 text-white hover:bg-blue-700"
              >
                Pre-Sync
              </button>
              <button
                type="button"
                onclick={() => void handleCutoverAction(m.plan_id, 'atomic_cutover')}
                class="px-2 py-1 rounded bg-green-600 text-white hover:bg-green-700"
              >
                Atomic Cutover
              </button>
              {#if m.restore_point_id}
                <button
                  type="button"
                  onclick={() => void handleWholeRollback(m.plan_id)}
                  class="px-2 py-1 rounded border border-red-300 text-red-700 hover:bg-red-50 dark:border-red-800 dark:text-red-300"
                >
                  Whole Rollback
                </button>
              {/if}
            </div>
          </div>
        {/each}
      </div>
    {/if}
  </section>
{/if}

{#if panel === 'ha' || panel === 'all'}
  <section class="mt-6 p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-4">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div>
        <h2 class="text-lg font-semibold text-gray-900 dark:text-white">
          HA Control Plane &amp; Quorum
        </h2>
        <p class="text-xs text-gray-500 dark:text-gray-400">
          Control-plane peer quorum, leader election, and split-brain-guarded failover rehearsal.
        </p>
      </div>
      {#if cluster}
        <span
          class={`px-2.5 py-1 rounded text-xs font-medium ${
            cluster.quorum.quorum_met
              ? 'bg-green-100 text-green-800 dark:bg-green-900 dark:text-green-200'
              : 'bg-amber-100 text-amber-800 dark:bg-amber-900 dark:text-amber-200'
          }`}
        >
          Quorum: {cluster.quorum.healthy_peers}/{cluster.quorum.total_peers} ({cluster.quorum.quorum_met ? 'Met' : 'Not Met'})
        </span>
      {/if}
    </div>

    {#if haErr}
      <div class="text-xs text-red-600 dark:text-red-400">{haErr}</div>
    {/if}
    {#if haStatusMsg}
      <div class="text-xs text-green-600 dark:text-green-400">{haStatusMsg}</div>
    {/if}

    <form onsubmit={handleAddPeer} class="grid grid-cols-1 md:grid-cols-4 gap-2">
      <input
        type="text"
        bind:value={peerName}
        placeholder="Peer Name (e.g. cp-2)"
        required
        class="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      />
      <input
        type="text"
        bind:value={peerEndpoint}
        placeholder="https://cp-2.internal:8443"
        required
        class="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      />
      <select
        aria-label="Peer Role"
        bind:value={peerRole}
        class="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      >
        <option value="follower">Follower</option>
        <option value="leader">Leader</option>
      </select>
      <button
        type="submit"
        class="px-3 py-1.5 text-sm font-medium rounded brand-button text-white"
      >
        Add HA Peer
      </button>
    </form>

    {#if cluster && cluster.peers.length > 0}
      <div class="space-y-2">
        {#each cluster.peers as p (p.peer_id)}
          <div class="p-3 rounded border border-gray-200 dark:border-gray-700 flex flex-wrap items-center justify-between gap-2 text-xs">
            <div>
              <span class="font-semibold text-gray-900 dark:text-white">{p.name}</span>{' '}
              <span class="rounded bg-gray-100 px-2 py-0.5 dark:bg-gray-700 dark:text-gray-200">
                {p.role}
              </span>{' '}
              {#if p.fenced}
                <span class="rounded bg-red-100 px-2 py-0.5 text-red-800 dark:bg-red-900 dark:text-red-200">
                  fenced
                </span>
              {/if}
              <div class="text-gray-500 dark:text-gray-400 mt-0.5">
                {p.endpoint} · priority {p.priority} · {p.healthy ? 'healthy' : 'unhealthy'}
              </div>
            </div>
            {#if p.role !== 'leader'}
              <button
                type="button"
                onclick={() => void handleFailover(p.peer_id, true)}
                class="px-2.5 py-1 rounded bg-indigo-600 text-white hover:bg-indigo-700"
              >
                Failover Rehearsal
              </button>
            {/if}
          </div>
        {/each}
      </div>
    {/if}
  </section>
{/if}

{#if (panel === 'autoscale' || panel === 'all') && containers.length > 0}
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
        bind:value={selectedContainerId}
        class="px-2.5 py-1 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      >
        {#each containers as c (c.id)}
          <option value={c.id}>
            {c.name} ({c.state})
          </option>
        {/each}
      </select>
    </div>

    {#if autoErr}
      <div class="text-xs text-red-600 dark:text-red-400">{autoErr}</div>
    {/if}
    {#if autoStatusMsg}
      <div class="text-xs text-green-600 dark:text-green-400">{autoStatusMsg}</div>
    {/if}

    <form onsubmit={handleSaveAutoscale} class="grid grid-cols-2 md:grid-cols-5 gap-2 text-xs">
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
        onclick={() => void handleEvaluateAutoscale()}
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

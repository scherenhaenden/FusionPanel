<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from '$lib/api';
  import type {
    PlacementCandidate,
    ProvisioningTransactionRecord,
    WorkloadPlacementRecord,
    WorkloadTransferRecord,
  } from '$lib/types/mobility_ext';

  let candidates = $state<PlacementCandidate[]>([]);
  let placements = $state<WorkloadPlacementRecord[]>([]);
  let transfers = $state<WorkloadTransferRecord[]>([]);
  let transactions = $state<ProvisioningTransactionRecord[]>([]);

  // Placement weights
  let cpuWeight = $state(0.35);
  let ramWeight = $state(0.3);
  let diskWeight = $state(0.2);
  let siteWeight = $state(0.15);

  // Atomic provision form
  let domain = $state('app.example.test');
  let dbEngine = $state<'postgresql' | 'mariadb'>('postgresql');
  let dbName = $state('app_db');
  let dbUser = $state('app_user');
  let injectStep = $state('');
  let envPreview = $state<string | null>(null);

  // Transfer form
  let selectedSiteId = $state('');
  let targetNodeId = $state('');
  let transferMode = $state<'move' | 'copy'>('move');
  let targetDomain = $state('');

  let statusMsg = $state<string | null>(null);
  let err = $state<string | null>(null);

  async function loadAll() {
    try {
      if (typeof api.listPlacementProfiles !== 'function') return;
      const [cands, pls, trs, txs] = await Promise.all([
        api.listPlacementProfiles(),
        api.listWorkloadPlacements(),
        api.listWorkloadTransfers(),
        api.listProvisioningTransactions(),
      ]);
      candidates = cands;
      placements = pls;
      transfers = trs;
      transactions = txs;
      if (!selectedSiteId && pls.length > 0) {
        selectedSiteId = pls[0].site_id;
      }
      if (!targetNodeId && cands.length > 0) {
        targetNodeId = cands[0].node_id;
      }
    } catch {
      // ignore initial unauthenticated load errors
    }
  }

  onMount(() => {
    void loadAll();
  });

  async function handleRecommend(e: SubmitEvent) {
    e.preventDefault();
    err = null;
    statusMsg = null;
    try {
      const res = await api.recommendNodePlacement({
        cpu_weight: Number(cpuWeight),
        ram_weight: Number(ramWeight),
        disk_weight: Number(diskWeight),
        site_count_weight: Number(siteWeight),
      });
      candidates = res.candidates;
      const best = res.candidates.find((c) => c.recommended);
      statusMsg = best
        ? `Recommended node: ${best.node_name} (score ${best.score.toFixed(2)})`
        : 'No eligible node available for placement.';
    } catch (e) {
      err = e instanceof Error ? e.message : 'Placement recommendation failed.';
    }
  }

  async function handleAtomicProvision(e: SubmitEvent) {
    e.preventDefault();
    err = null;
    statusMsg = null;
    envPreview = null;
    try {
      const res = await api.atomicProvisionSiteAndDb({
        domain,
        db_engine: dbEngine,
        db_name: dbName,
        db_user: dbUser,
        issue_tls: true,
        inject_failure_step: injectStep || undefined,
      });
      if (res.rolled_back) {
        const trace = res.transaction.compensation_trace
          .map((c) => `${c.order}. ${c.step_name} (${c.compensation_action})`)
          .join(' -> ');
        err = `Rolled back at ${res.transaction.failed_step ?? 'unknown'}: LIFO trace [${trace}]`;
      } else {
        statusMsg = `Provisioned ${res.site?.domain ?? domain} + ${res.database?.name ?? dbName} on node ${res.placement?.node_id ?? 'auto'}.`;
        envPreview = res.env_binding ?? null;
      }
      await loadAll();
    } catch (e) {
      err = e instanceof Error ? e.message : 'Atomic provisioning failed.';
    }
  }

  async function handleTransfer(e: SubmitEvent) {
    e.preventDefault();
    if (!selectedSiteId || !targetNodeId) return;
    err = null;
    statusMsg = null;
    try {
      const res = await api.executeWorkloadTransfer({
        site_id: selectedSiteId,
        target_node_id: targetNodeId,
        mode: transferMode,
        target_domain:
          transferMode === 'copy' && targetDomain.trim() ? targetDomain.trim() : undefined,
      });
      if (res.rolled_back) {
        err = `Transfer rolled back at ${res.transaction.failed_step ?? 'transfer'}.`;
      } else {
        statusMsg = `Workload ${res.transfer.mode} completed for ${res.transfer.domain} (checksum verified: ${res.transfer.checksum_verified}).`;
      }
      await loadAll();
    } catch (e) {
      err = e instanceof Error ? e.message : 'Workload transfer failed.';
    }
  }
</script>

<section class="mt-6 space-y-6">
  <div class="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-4">
    <div>
      <h2 class="text-lg font-semibold text-gray-900 dark:text-white">
        Load-Aware Placement Scheduler
      </h2>
      <p class="text-xs text-gray-500 dark:text-gray-400">
        Score and rank candidate nodes by CPU, RAM, disk, and site-density weights.
      </p>
    </div>

    {#if err}
      <div role="alert" class="text-xs text-red-600 dark:text-red-400">
        {err}
      </div>
    {/if}
    {#if statusMsg}
      <div class="text-xs text-green-600 dark:text-green-400">{statusMsg}</div>
    {/if}

    <form onsubmit={handleRecommend} class="grid grid-cols-2 md:grid-cols-5 gap-2 items-end">
      <label class="text-xs text-gray-700 dark:text-gray-300">
        CPU Weight
        <input
          type="number"
          step="0.05"
          min="0"
          max="1"
          bind:value={cpuWeight}
          class="mt-1 w-full px-2 py-1 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
      </label>
      <label class="text-xs text-gray-700 dark:text-gray-300">
        RAM Weight
        <input
          type="number"
          step="0.05"
          min="0"
          max="1"
          bind:value={ramWeight}
          class="mt-1 w-full px-2 py-1 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
      </label>
      <label class="text-xs text-gray-700 dark:text-gray-300">
        Disk Weight
        <input
          type="number"
          step="0.05"
          min="0"
          max="1"
          bind:value={diskWeight}
          class="mt-1 w-full px-2 py-1 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
      </label>
      <label class="text-xs text-gray-700 dark:text-gray-300">
        Site Density Weight
        <input
          type="number"
          step="0.05"
          min="0"
          max="1"
          bind:value={siteWeight}
          class="mt-1 w-full px-2 py-1 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
      </label>
      <button
        type="submit"
        class="px-3 py-1.5 text-sm font-medium rounded brand-button text-white"
      >
        Recommend Placement
      </button>
    </form>

    {#if candidates.length > 0}
      <div class="space-y-2">
        {#each candidates as c (c.node_id)}
          <div class="p-3 rounded border border-gray-200 dark:border-gray-700 flex flex-wrap items-center justify-between gap-2 text-xs">
            <div>
              <span class="font-semibold text-gray-900 dark:text-white">
                #{c.rank} {c.node_name}
              </span>{' '}
              {#if c.recommended}
                <span class="rounded bg-green-100 px-2 py-0.5 text-green-800 dark:bg-green-900 dark:text-green-200">
                  Recommended
                </span>
              {/if}
              <div class="text-gray-500 dark:text-gray-400 mt-0.5">
                {c.breakdown.explanation}
              </div>
            </div>
            <span class="font-mono font-semibold text-gray-900 dark:text-white">
              {c.score.toFixed(2)}
            </span>
          </div>
        {/each}
      </div>
    {/if}
  </div>

  <div class="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-4">
    <div>
      <h2 class="text-lg font-semibold text-gray-900 dark:text-white">
        Unified Atomic Site + Database Provisioning &amp; LIFO Rollback
      </h2>
      <p class="text-xs text-gray-500 dark:text-gray-400">
        Atomically provision a website, PostgreSQL/MariaDB database, user, and .env binding with strict LIFO compensation on failure.
      </p>
    </div>

    <form onsubmit={handleAtomicProvision} class="grid grid-cols-1 md:grid-cols-3 gap-2">
      <input
        type="text"
        bind:value={domain}
        placeholder="Domain (e.g. app.example.test)"
        aria-label="Provision Domain"
        required
        class="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      />
      <select
        aria-label="Database Engine"
        bind:value={dbEngine}
        class="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      >
        <option value="postgresql">PostgreSQL</option>
        <option value="mariadb">MariaDB</option>
      </select>
      <input
        type="text"
        bind:value={dbName}
        placeholder="Database Name"
        aria-label="Database Name"
        required
        class="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      />
      <input
        type="text"
        bind:value={dbUser}
        placeholder="Database User"
        aria-label="Database User"
        required
        class="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      />
      <select
        aria-label="Inject Failure Step"
        bind:value={injectStep}
        class="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      >
        <option value="">No Failure Injection</option>
        <option value="create_unix_user">Inject Failure: create_unix_user</option>
        <option value="create_db">Inject Failure: create_db</option>
        <option value="create_vhost">Inject Failure: create_vhost</option>
        <option value="issue_tls">Inject Failure: issue_tls</option>
      </select>
      <button
        type="submit"
        class="px-3 py-1.5 text-sm font-medium rounded bg-indigo-600 text-white hover:bg-indigo-700"
      >
        Atomic Provision Site + DB
      </button>
    </form>

    {#if envPreview}
      <pre class="p-2.5 rounded bg-gray-100 dark:bg-gray-900 text-xs font-mono text-gray-800 dark:text-gray-200 overflow-x-auto">{envPreview}</pre>
    {/if}
  </div>

  <div class="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-4">
    <div>
      <h2 class="text-lg font-semibold text-gray-900 dark:text-white">
        Multi-Node Workload Move &amp; Copy
      </h2>
      <p class="text-xs text-gray-500 dark:text-gray-400">
        Move or copy a site and its linked database across nodes with staged transfer, SHA-256 checksum verification, and atomic cutover.
      </p>
    </div>

    <form onsubmit={handleTransfer} class="grid grid-cols-1 md:grid-cols-5 gap-2">
      <select
        aria-label="Source Site"
        bind:value={selectedSiteId}
        class="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      >
        <option value="">Select placed site...</option>
        {#each placements as p (p.site_id)}
          <option value={p.site_id}>
            {p.domain} ({p.database_name ?? 'no db'})
          </option>
        {/each}
      </select>
      <select
        aria-label="Target Node"
        bind:value={targetNodeId}
        class="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      >
        <option value="">Select target node...</option>
        {#each candidates as c (c.node_id)}
          <option value={c.node_id}>
            {c.node_name} (score {c.score.toFixed(1)})
          </option>
        {/each}
      </select>
      <select
        aria-label="Transfer Mode"
        bind:value={transferMode}
        class="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      >
        <option value="move">Move (Cutover)</option>
        <option value="copy">Copy (Clone)</option>
      </select>
      <input
        type="text"
        bind:value={targetDomain}
        placeholder="Copy target domain (optional)"
        aria-label="Copy Target Domain"
        disabled={transferMode !== 'copy'}
        class="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white disabled:opacity-50"
      />
      <button
        type="submit"
        disabled={!selectedSiteId || !targetNodeId}
        class="px-3 py-1.5 text-sm font-medium rounded bg-emerald-600 text-white hover:bg-emerald-700 disabled:opacity-50"
      >
        Execute Transfer
      </button>
    </form>

    {#if transfers.length > 0}
      <div class="space-y-2">
        {#each transfers as tr (tr.transfer_id)}
          <div class="p-3 rounded border border-gray-200 dark:border-gray-700 text-xs space-y-1">
            <div class="flex items-center justify-between">
              <span class="font-semibold text-gray-900 dark:text-white">
                {tr.mode.toUpperCase()} · {tr.domain}
              </span>
              <span class="rounded bg-gray-100 px-2 py-0.5 dark:bg-gray-700 dark:text-gray-200">
                {tr.state} · checksum {tr.checksum_verified ? 'verified' : 'failed'}
              </span>
            </div>
            <div class="text-gray-500 dark:text-gray-400">
              Stages: {tr.staged_steps.map((s) => `${s.step}:${s.status}`).join(' -> ')}
            </div>
          </div>
        {/each}
      </div>
    {/if}

    {#if transactions.length > 0}
      <div class="space-y-2 pt-2 border-t border-gray-200 dark:border-gray-700">
        <h3 class="text-sm font-semibold text-gray-900 dark:text-white">
          Provisioning &amp; LIFO Compensation Trace Log
        </h3>
        {#each transactions as tx (tx.transaction_id)}
          <div class="p-2.5 rounded border border-gray-200 dark:border-gray-700 text-xs space-y-1">
            <div class="flex items-center justify-between">
              <span class="font-semibold text-gray-900 dark:text-white">
                {tx.operation_kind} · {tx.domain}
              </span>
              <span
                class={`rounded px-2 py-0.5 ${
                  tx.status === 'committed'
                    ? 'bg-green-100 text-green-800 dark:bg-green-900 dark:text-green-200'
                    : 'bg-amber-100 text-amber-800 dark:bg-amber-900 dark:text-amber-200'
                }`}
              >
                {tx.status}
              </span>
            </div>
            {#if tx.compensation_trace.length > 0}
              <div class="text-amber-700 dark:text-amber-300">
                LIFO Rollback: {tx.compensation_trace
                  .map((c) => `#${c.order} ${c.step_name} (${c.compensation_action})`)
                  .join(' → ')}
              </div>
            {/if}
          </div>
        {/each}
      </div>
    {/if}
  </div>
</section>

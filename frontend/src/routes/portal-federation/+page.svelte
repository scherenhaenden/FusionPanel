<script lang="ts">
  import { onMount } from 'svelte';
  import { v3v4Api } from '$lib/api';
  import { extractErrorMessage } from '$lib/utils/error';
  import type {
    ActiveRegionPeer,
    CellDirectoryEntry,
    CellScaleSimResult,
    ConsensusWriteFence,
    ConsolidatedOrgInvoice,
    ContinentalSuperCell,
    ControlPlaneCell,
    CrossOrgResourceLink,
    GossipSyncBenchmark,
    OrgRbacDelegation,
    PortalMarketplaceItem,
    PushNotificationSub,
    PwaManifestConfig,
  } from '$lib/types/v3v4';

  type TabId = 'dev_portal' | 'federation' | 'cellular' | 'mesh_50k' | 'active_active';

  const TABS: { id: TabId; label: string; badge: string }[] = [
    { id: 'dev_portal', label: 'Developer Portal & PWA', badge: 'S64' },
    { id: 'federation', label: 'Multi-Org Federation', badge: 'S65' },
    { id: 'cellular', label: 'Cellular 10k-Node', badge: 'S66' },
    { id: 'mesh_50k', label: '50k-Node Super-Cells', badge: 'S86' },
    { id: 'active_active', label: 'Active-Active Consensus', badge: 'S88' },
  ];

  let activeTab = $state<TabId>('dev_portal');
  let loading = $state(true);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);

  // S64: Developer Portal & PWA
  let marketplaceItems = $state<PortalMarketplaceItem[]>([]);
  let pwaManifest = $state<PwaManifestConfig | null>(null);
  let pushSubscriptions = $state<PushNotificationSub[]>([]);

  let itemSlug = $state('');
  let itemTitle = $state('');
  let itemCategory = $state('observability');
  let itemVersion = $state('1.0.0');
  let itemManifestUrl = $state('');
  let itemPublished = $state(true);

  let pwaDomain = $state('');
  let pwaAppName = $state('');
  let pwaShortName = $state('');
  let pwaThemeColor = $state('#0f172a');
  let pwaBackgroundColor = $state('#020617');
  let pwaScope = $state('/');
  let pwaOfflineCache = $state(true);

  let pushUserId = $state('');
  let pushEndpoint = $state('');
  let pushP256dh = $state('');
  let pushAuthSecret = $state('');

  // S65: Multi-Org Federation
  let delegations = $state<OrgRbacDelegation[]>([]);
  let crossOrgLinks = $state<CrossOrgResourceLink[]>([]);
  let invoices = $state<ConsolidatedOrgInvoice[]>([]);

  let delChildOrgId = $state('');
  let delRole = $state('operator');

  let linkTargetOrgId = $state('');
  let linkResourceKind = $state('website');
  let linkResourceId = $state('');
  let linkAccessMode = $state('read_only');

  let invBillingPeriod = $state('2026-12');
  let invChildOrgIds = $state('');
  let invTotalCents = $state(125000);
  let invCurrency = $state('USD');

  // S66: Cellular Architecture
  let cells = $state<ControlPlaneCell[]>([]);
  let directoryEntries = $state<CellDirectoryEntry[]>([]);
  let latestCellSim = $state<CellScaleSimResult | null>(null);

  let cellName = $state('');
  let cellRegion = $state('us-east-1');
  let cellEndpoint = $state('');
  let cellMaxCapacity = $state(1000);
  let cellBlastRadius = $state(10);

  let dirResourceKey = $state('');
  let dirPreferredRegion = $state('us-east-1');

  let simTotalNodes = $state(10000);
  let simMaxNodesPerCell = $state(1000);

  // S86: 50k Mesh
  let superCells = $state<ContinentalSuperCell[]>([]);
  let latestBenchmark = $state<GossipSyncBenchmark | null>(null);

  let scName = $state('');
  let scContinent = $state('north-america');
  let scRegionCells = $state(10);
  let scNodeCapacity = $state(50000);
  let scSiteCapacity = $state(500000);
  let scGossipFanout = $state(6);

  let benchNodes = $state(50000);
  let benchSites = $state(500000);
  let benchRounds = $state(12);
  let benchConvergenceMs = $state(420);
  let benchP99Ms = $state(85);
  let benchConverged = $state(true);

  // S88: Active-Active Consensus
  let consensusRegions = $state<ActiveRegionPeer[]>([]);
  let consensusWrites = $state<ConsensusWriteFence[]>([]);

  let regCode = $state('');
  let regEndpoint = $state('');
  let regRaftTerm = $state(1);
  let regIsLeader = $state(false);

  let writeRegionId = $state('');
  let writeResourceKey = $state('');
  let writePayloadHash = $state('');
  let fenceReason = $state('Split-brain isolation');

  let activeDelegationCount = $derived(delegations.filter((d) => d.active).length);
  let healthyCellCount = $derived(cells.filter((c) => c.healthy).length);
  let activeRegionCount = $derived(consensusRegions.filter((r) => !r.fenced).length);

  async function loadAll() {
    loading = true;
    error = null;
    try {
      const [portalRes, fedRes, cellsRes, superRes, consensusRes] = await Promise.all([
        v3v4Api.listPortalMarketplace(),
        v3v4Api.listFederationDelegations(),
        v3v4Api.listCells(),
        v3v4Api.listSuperCells(),
        v3v4Api.listConsensusRegions(),
      ]);
      marketplaceItems = portalRes.items ?? [];
      delegations = fedRes.delegations ?? [];
      cells = cellsRes.cells ?? [];
      superCells = superRes.super_cells ?? [];
      consensusRegions = consensusRes.regions ?? [];
      if (!writeRegionId && consensusRegions.length > 0) {
        writeRegionId = consensusRegions[0].id;
      }
    } catch (err) {
      error = extractErrorMessage(err, 'Failed to load portal & federation data');
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    void loadAll();
  });

  async function runAction(action: () => Promise<void>, successMessage: string, fallbackError: string) {
    busy = true;
    error = null;
    notice = null;
    try {
      await action();
      notice = successMessage;
    } catch (err) {
      error = extractErrorMessage(err, fallbackError);
    } finally {
      busy = false;
    }
  }

  // S64 handlers
  async function handlePublishItem(e: SubmitEvent) {
    e.preventDefault();
    await runAction(
      async () => {
        const res = await v3v4Api.publishPortalItem({
          slug: itemSlug.trim(),
          title: itemTitle.trim(),
          category: itemCategory.trim(),
          version: itemVersion.trim(),
          manifest_url: itemManifestUrl.trim(),
          published: itemPublished,
        });
        marketplaceItems = [res.item, ...marketplaceItems];
        itemSlug = '';
        itemTitle = '';
        itemManifestUrl = '';
      },
      'Marketplace app published.',
      'Failed to publish marketplace app'
    );
  }

  async function handleUpsertPwa(e: SubmitEvent) {
    e.preventDefault();
    await runAction(
      async () => {
        const res = await v3v4Api.upsertPwaManifest({
          domain: pwaDomain.trim(),
          app_name: pwaAppName.trim(),
          short_name: pwaShortName.trim(),
          theme_color: pwaThemeColor.trim(),
          background_color: pwaBackgroundColor.trim(),
          service_worker_scope: pwaScope.trim() || '/',
          offline_cache_enabled: pwaOfflineCache,
        });
        pwaManifest = res.manifest;
      },
      'PWA manifest saved.',
      'Failed to save PWA manifest'
    );
  }

  async function handleRegisterPush(e: SubmitEvent) {
    e.preventDefault();
    await runAction(
      async () => {
        const res = await v3v4Api.registerPushSubscription({
          user_id: pushUserId.trim() || null,
          endpoint: pushEndpoint.trim(),
          p256dh_key: pushP256dh.trim(),
          auth_secret: pushAuthSecret.trim(),
        });
        pushSubscriptions = [res.subscription, ...pushSubscriptions];
        pushEndpoint = '';
        pushP256dh = '';
        pushAuthSecret = '';
      },
      'Push subscription registered.',
      'Failed to register push subscription'
    );
  }

  // S65 handlers
  async function handleGrantDelegation(e: SubmitEvent) {
    e.preventDefault();
    await runAction(
      async () => {
        const res = await v3v4Api.grantFederationDelegation({
          child_org_id: delChildOrgId.trim(),
          role: delRole.trim(),
        });
        delegations = [res.delegation, ...delegations];
        delChildOrgId = '';
      },
      'RBAC delegation granted.',
      'Failed to grant RBAC delegation'
    );
  }

  async function handleRevokeDelegation(id: string) {
    await runAction(
      async () => {
        const res = await v3v4Api.revokeFederationDelegation(id);
        delegations = delegations.map((d) => (d.id === id ? res.delegation : d));
      },
      'RBAC delegation revoked.',
      'Failed to revoke RBAC delegation'
    );
  }

  async function handleCreateLink(e: SubmitEvent) {
    e.preventDefault();
    await runAction(
      async () => {
        const res = await v3v4Api.createCrossOrgLink({
          target_org_id: linkTargetOrgId.trim(),
          resource_kind: linkResourceKind.trim(),
          resource_id: linkResourceId.trim(),
          access_mode: linkAccessMode.trim(),
        });
        crossOrgLinks = [res.link, ...crossOrgLinks];
        linkTargetOrgId = '';
        linkResourceId = '';
      },
      'Cross-org resource link created.',
      'Failed to create cross-org link'
    );
  }

  async function handleIssueInvoice(e: SubmitEvent) {
    e.preventDefault();
    await runAction(
      async () => {
        const childOrgs = invChildOrgIds
          .split(',')
          .map((s) => s.trim())
          .filter(Boolean);
        const res = await v3v4Api.issueConsolidatedInvoice({
          billing_period: invBillingPeriod.trim(),
          child_org_ids: childOrgs,
          total_amount_cents: Number(invTotalCents),
          currency: invCurrency.trim() || 'USD',
        });
        invoices = [res.invoice, ...invoices];
        invChildOrgIds = '';
      },
      'Consolidated invoice issued.',
      'Failed to issue consolidated invoice'
    );
  }

  // S66 handlers
  async function handleRegisterCell(e: SubmitEvent) {
    e.preventDefault();
    await runAction(
      async () => {
        const res = await v3v4Api.registerCell({
          cell_name: cellName.trim(),
          region: cellRegion.trim(),
          endpoint_url: cellEndpoint.trim(),
          max_node_capacity: Number(cellMaxCapacity),
          blast_radius_pct: Number(cellBlastRadius),
        });
        cells = [res.cell, ...cells];
        cellName = '';
        cellEndpoint = '';
      },
      'Control-plane cell registered.',
      'Failed to register control-plane cell'
    );
  }

  async function handleUpsertDirectory(e: SubmitEvent) {
    e.preventDefault();
    await runAction(
      async () => {
        const res = await v3v4Api.upsertCellDirectoryEntry({
          resource_key: dirResourceKey.trim(),
          preferred_region: dirPreferredRegion.trim(),
        });
        directoryEntries = [res.entry, ...directoryEntries];
        dirResourceKey = '';
      },
      'Cell directory entry updated.',
      'Failed to update cell directory entry'
    );
  }

  async function handleSimulate10k(e: SubmitEvent) {
    e.preventDefault();
    await runAction(
      async () => {
        const res = await v3v4Api.simulateCells10k({
          total_nodes: Number(simTotalNodes),
          max_nodes_per_cell: Number(simMaxNodesPerCell),
        });
        latestCellSim = res.simulation;
      },
      '10k-node cellular simulation completed.',
      'Failed to run 10k-node simulation'
    );
  }

  // S86 handlers
  async function handleRegisterSuperCell(e: SubmitEvent) {
    e.preventDefault();
    await runAction(
      async () => {
        const res = await v3v4Api.registerSuperCell({
          name: scName.trim(),
          continent: scContinent.trim(),
          region_cells: Number(scRegionCells),
          node_capacity: Number(scNodeCapacity),
          site_capacity: Number(scSiteCapacity),
          gossip_fanout: Number(scGossipFanout),
        });
        superCells = [res.super_cell, ...superCells];
        scName = '';
      },
      'Continental super-cell registered.',
      'Failed to register continental super-cell'
    );
  }

  async function handleRunBenchmark50k(e: SubmitEvent) {
    e.preventDefault();
    await runAction(
      async () => {
        const res = await v3v4Api.runBenchmark50k({
          nodes_simulated: Number(benchNodes),
          sites_simulated: Number(benchSites),
          gossip_rounds: Number(benchRounds),
          convergence_ms: Number(benchConvergenceMs),
          p99_sync_latency_ms: Number(benchP99Ms),
          converged: benchConverged,
        });
        latestBenchmark = res.benchmark;
      },
      '50k-node gossip benchmark recorded.',
      'Failed to run 50k-node benchmark'
    );
  }

  // S88 handlers
  async function handleRegisterRegion(e: SubmitEvent) {
    e.preventDefault();
    await runAction(
      async () => {
        const res = await v3v4Api.registerConsensusRegion({
          region_code: regCode.trim(),
          endpoint_url: regEndpoint.trim(),
          raft_term: Number(regRaftTerm),
          is_leader: regIsLeader,
        });
        consensusRegions = [res.region, ...consensusRegions];
        if (!writeRegionId) {
          writeRegionId = res.region.id;
        }
        regCode = '';
        regEndpoint = '';
      },
      'Consensus region peer registered.',
      'Failed to register consensus region peer'
    );
  }

  async function handleCommitWrite(e: SubmitEvent) {
    e.preventDefault();
    await runAction(
      async () => {
        const res = await v3v4Api.commitConsensusWrite({
          region_id: writeRegionId.trim(),
          resource_key: writeResourceKey.trim(),
          payload_hash: writePayloadHash.trim(),
        });
        consensusWrites = [res.write, ...consensusWrites];
        writeResourceKey = '';
        writePayloadHash = '';
      },
      'Consensus write committed.',
      'Failed to commit consensus write'
    );
  }

  async function handleFenceRegion(id: string) {
    await runAction(
      async () => {
        const res = await v3v4Api.fenceConsensusRegion(id, {
          reason: fenceReason.trim() || 'Operator fence',
        });
        consensusRegions = consensusRegions.map((r) => (r.id === id ? res.region : r));
      },
      'Consensus region fenced.',
      'Failed to fence consensus region'
    );
  }
</script>

<div class="space-y-6">
  <div class="flex flex-wrap items-start justify-between gap-4">
    <div>
      <h1 class="text-2xl font-bold text-gray-900 dark:text-white">
        Developer Portal, Federation &amp; Planet-Scale Mesh
      </h1>
      <p class="mt-1 text-sm text-gray-600 dark:text-gray-400">
        Marketplace apps &amp; PWA manifests (S64), multi-org federation (S65), 10k-node cellular routing (S66), 50k-node super-cells (S86), and active-active consensus (S88).
      </p>
    </div>
    <button
      type="button"
      onclick={() => void loadAll()}
      disabled={loading || busy}
      class="rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm font-medium text-gray-700 hover:bg-gray-50 disabled:opacity-50 dark:border-gray-700 dark:bg-gray-800 dark:text-gray-200 dark:hover:bg-gray-700"
    >
      Refresh
    </button>
  </div>

  <!-- Summary KPIs -->
  <div class="grid grid-cols-2 gap-3 sm:grid-cols-5">
    <div class="rounded-lg border border-gray-200 bg-white p-3 dark:border-gray-700 dark:bg-gray-800">
      <div class="text-xs text-gray-500 dark:text-gray-400">Marketplace Apps</div>
      <div class="mt-1 text-xl font-semibold text-gray-900 dark:text-white">{marketplaceItems.length}</div>
    </div>
    <div class="rounded-lg border border-gray-200 bg-white p-3 dark:border-gray-700 dark:bg-gray-800">
      <div class="text-xs text-gray-500 dark:text-gray-400">Active Delegations</div>
      <div class="mt-1 text-xl font-semibold text-gray-900 dark:text-white">{activeDelegationCount}</div>
    </div>
    <div class="rounded-lg border border-gray-200 bg-white p-3 dark:border-gray-700 dark:bg-gray-800">
      <div class="text-xs text-gray-500 dark:text-gray-400">Healthy Cells</div>
      <div class="mt-1 text-xl font-semibold text-gray-900 dark:text-white">{healthyCellCount} / {cells.length}</div>
    </div>
    <div class="rounded-lg border border-gray-200 bg-white p-3 dark:border-gray-700 dark:bg-gray-800">
      <div class="text-xs text-gray-500 dark:text-gray-400">Super-Cells (50k)</div>
      <div class="mt-1 text-xl font-semibold text-gray-900 dark:text-white">{superCells.length}</div>
    </div>
    <div class="rounded-lg border border-gray-200 bg-white p-3 dark:border-gray-700 dark:bg-gray-800">
      <div class="text-xs text-gray-500 dark:text-gray-400">Active Consensus Regions</div>
      <div class="mt-1 text-xl font-semibold text-gray-900 dark:text-white">{activeRegionCount} / {consensusRegions.length}</div>
    </div>
  </div>

  {#if error}
    <div
      role="alert"
      class="rounded-lg border border-red-300 bg-red-50 px-4 py-3 text-sm text-red-700 dark:border-red-800 dark:bg-red-950/60 dark:text-red-300"
    >
      {error}
    </div>
  {/if}

  {#if notice}
    <div
      role="status"
      class="rounded-lg border border-emerald-300 bg-emerald-50 px-4 py-3 text-sm text-emerald-800 dark:border-emerald-800 dark:bg-emerald-950/60 dark:text-emerald-300"
    >
      {notice}
    </div>
  {/if}

  {#if loading}
    <div class="rounded-lg border border-gray-200 bg-white p-6 text-sm text-gray-500 dark:border-gray-700 dark:bg-gray-800 dark:text-gray-400">
      Loading portal &amp; federation telemetry...
    </div>
  {/if}

  <!-- Module Tabs -->
  <div role="tablist" aria-label="Portal and federation modules" class="flex flex-wrap gap-2 border-b border-gray-200 pb-2 dark:border-gray-700">
    {#each TABS as tab (tab.id)}
      <button
        type="button"
        role="tab"
        aria-selected={activeTab === tab.id}
        onclick={() => (activeTab = tab.id)}
        class={`inline-flex items-center gap-2 rounded-lg px-3 py-2 text-sm font-medium transition ${
          activeTab === tab.id
            ? 'bg-indigo-600 text-white shadow-sm'
            : 'bg-gray-100 text-gray-700 hover:bg-gray-200 dark:bg-gray-800 dark:text-gray-300 dark:hover:bg-gray-700'
        }`}
      >
        <span>{tab.label}</span>
        <span class="rounded bg-black/15 px-1.5 py-0.5 text-xs">{tab.badge}</span>
      </button>
    {/each}
  </div>

  <!-- Tab 1: Developer Portal & PWA (S64) -->
  {#if activeTab === 'dev_portal'}
    <div role="tabpanel" aria-label="Developer Portal & PWA" class="space-y-6">
      <div class="rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800">
        <h2 class="text-lg font-semibold text-gray-900 dark:text-white">Marketplace Apps</h2>
        {#if marketplaceItems.length === 0}
          <p class="mt-2 text-sm text-gray-500 dark:text-gray-400">No marketplace apps published yet.</p>
        {:else}
          <div class="mt-3 overflow-x-auto">
            <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-700">
              <thead>
                <tr class="text-left text-xs uppercase text-gray-500 dark:text-gray-400">
                  <th class="py-2 pr-4">Title</th>
                  <th class="py-2 pr-4">Slug</th>
                  <th class="py-2 pr-4">Category</th>
                  <th class="py-2 pr-4">Version</th>
                  <th class="py-2 pr-4">Manifest URL</th>
                  <th class="py-2">Status</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-gray-200 dark:divide-gray-700">
                {#each marketplaceItems as item (item.id)}
                  <tr class="text-gray-800 dark:text-gray-200">
                    <td class="py-2 pr-4 font-medium">{item.title}</td>
                    <td class="py-2 pr-4 font-mono text-xs">{item.slug}</td>
                    <td class="py-2 pr-4">{item.category}</td>
                    <td class="py-2 pr-4 font-mono text-xs">{item.version}</td>
                    <td class="py-2 pr-4 font-mono text-xs">{item.manifest_url}</td>
                    <td class="py-2">
                      <span class={`rounded px-2 py-0.5 text-xs ${item.published ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-900/50 dark:text-emerald-300' : 'bg-gray-100 text-gray-700 dark:bg-gray-700 dark:text-gray-300'}`}>
                        {item.published ? 'published' : 'draft'}
                      </span>
                    </td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        {/if}

        <form onsubmit={handlePublishItem} class="mt-4 grid grid-cols-1 gap-3 border-t border-gray-200 pt-4 dark:border-gray-700 md:grid-cols-3">
          <div>
            <label for="portal-slug" class="block text-xs font-medium text-gray-700 dark:text-gray-300">App Slug</label>
            <input id="portal-slug" bind:value={itemSlug} required placeholder="grafana-observability" class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
          </div>
          <div>
            <label for="portal-title" class="block text-xs font-medium text-gray-700 dark:text-gray-300">App Title</label>
            <input id="portal-title" bind:value={itemTitle} required placeholder="Grafana Observability" class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
          </div>
          <div>
            <label for="portal-category" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Category</label>
            <input id="portal-category" bind:value={itemCategory} required class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
          </div>
          <div>
            <label for="portal-version" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Version</label>
            <input id="portal-version" bind:value={itemVersion} required class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
          </div>
          <div>
            <label for="portal-manifest-url" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Manifest URL</label>
            <input id="portal-manifest-url" bind:value={itemManifestUrl} required placeholder="https://apps.example.com/grafana/manifest.json" class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
          </div>
          <div class="flex items-end justify-between gap-3">
            <label class="inline-flex items-center gap-2 text-sm text-gray-700 dark:text-gray-300">
              <input type="checkbox" bind:checked={itemPublished} />
              <span>Published</span>
            </label>
            <button type="submit" disabled={busy} class="rounded bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-50">
              Publish App
            </button>
          </div>
        </form>
      </div>

      <div class="grid grid-cols-1 gap-6 lg:grid-cols-2">
        <!-- PWA Manifest -->
        <div class="rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800">
          <h3 class="text-base font-semibold text-gray-900 dark:text-white">PWA Manifest Configuration</h3>
          {#if pwaManifest}
            <div class="mt-2 rounded bg-gray-50 p-3 text-xs text-gray-700 dark:bg-gray-900 dark:text-gray-300">
              <div><span class="font-semibold">Domain:</span> {pwaManifest.domain}</div>
              <div><span class="font-semibold">App:</span> {pwaManifest.app_name} ({pwaManifest.short_name})</div>
              <div><span class="font-semibold">Scope:</span> {pwaManifest.service_worker_scope} | Offline Cache: {pwaManifest.offline_cache_enabled ? 'enabled' : 'disabled'}</div>
            </div>
          {/if}
          <form onsubmit={handleUpsertPwa} class="mt-3 grid grid-cols-1 gap-3 sm:grid-cols-2">
            <div>
              <label for="pwa-domain" class="block text-xs font-medium text-gray-700 dark:text-gray-300">PWA Domain</label>
              <input id="pwa-domain" bind:value={pwaDomain} required placeholder="panel.example.com" class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
            </div>
            <div>
              <label for="pwa-app-name" class="block text-xs font-medium text-gray-700 dark:text-gray-300">App Name</label>
              <input id="pwa-app-name" bind:value={pwaAppName} required placeholder="FusionPanel Console" class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
            </div>
            <div>
              <label for="pwa-short-name" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Short Name</label>
              <input id="pwa-short-name" bind:value={pwaShortName} required placeholder="FusionPanel" class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
            </div>
            <div>
              <label for="pwa-scope" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Service Worker Scope</label>
              <input id="pwa-scope" bind:value={pwaScope} class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
            </div>
            <div>
              <label for="pwa-theme" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Theme Color</label>
              <input id="pwa-theme" bind:value={pwaThemeColor} required class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm font-mono dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
            </div>
            <div>
              <label for="pwa-bg" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Background Color</label>
              <input id="pwa-bg" bind:value={pwaBackgroundColor} required class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm font-mono dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
            </div>
            <div class="sm:col-span-2 flex items-center justify-between pt-1">
              <label class="inline-flex items-center gap-2 text-sm text-gray-700 dark:text-gray-300">
                <input type="checkbox" bind:checked={pwaOfflineCache} />
                <span>Enable Offline Cache</span>
              </label>
              <button type="submit" disabled={busy} class="rounded bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-50">
                Save PWA Manifest
              </button>
            </div>
          </form>
        </div>

        <!-- Push Subscriptions -->
        <div class="rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800">
          <h3 class="text-base font-semibold text-gray-900 dark:text-white">Web Push Subscriptions</h3>
          <form onsubmit={handleRegisterPush} class="mt-3 grid grid-cols-1 gap-3">
            <div>
              <label for="push-user-id" class="block text-xs font-medium text-gray-700 dark:text-gray-300">User ID (optional)</label>
              <input id="push-user-id" bind:value={pushUserId} placeholder="user-1" class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
            </div>
            <div>
              <label for="push-endpoint" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Push Endpoint</label>
              <input id="push-endpoint" bind:value={pushEndpoint} required placeholder="https://push.example.com/sub/123" class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
            </div>
            <div class="grid grid-cols-1 gap-3 sm:grid-cols-2">
              <div>
                <label for="push-p256dh" class="block text-xs font-medium text-gray-700 dark:text-gray-300">P-256DH Key</label>
                <input id="push-p256dh" bind:value={pushP256dh} required placeholder="BOr..." class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm font-mono dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
              </div>
              <div>
                <label for="push-auth" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Auth Secret</label>
                <input id="push-auth" bind:value={pushAuthSecret} required placeholder="sec..." class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm font-mono dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
              </div>
            </div>
            <div class="flex justify-end">
              <button type="submit" disabled={busy} class="rounded bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-50">
                Register Push Subscription
              </button>
            </div>
          </form>
          {#if pushSubscriptions.length > 0}
            <ul class="mt-3 space-y-2 border-t border-gray-200 pt-3 text-xs dark:border-gray-700">
              {#each pushSubscriptions as sub (sub.id)}
                <li class="flex items-center justify-between rounded bg-gray-50 px-3 py-2 text-gray-700 dark:bg-gray-900 dark:text-gray-300">
                  <span class="font-mono truncate">{sub.endpoint}</span>
                  <span class="ml-2 shrink-0 rounded bg-emerald-100 px-2 py-0.5 text-emerald-800 dark:bg-emerald-900/50 dark:text-emerald-300">
                    {sub.active ? 'active' : 'inactive'}
                  </span>
                </li>
              {/each}
            </ul>
          {/if}
        </div>
      </div>
    </div>
  {/if}

  <!-- Tab 2: Multi-Org Federation (S65) -->
  {#if activeTab === 'federation'}
    <div role="tabpanel" aria-label="Multi-Org Federation" class="space-y-6">
      <div class="rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800">
        <h2 class="text-lg font-semibold text-gray-900 dark:text-white">Org RBAC Delegations</h2>
        {#if delegations.length === 0}
          <p class="mt-2 text-sm text-gray-500 dark:text-gray-400">No RBAC delegations configured.</p>
        {:else}
          <div class="mt-3 overflow-x-auto">
            <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-700">
              <thead>
                <tr class="text-left text-xs uppercase text-gray-500 dark:text-gray-400">
                  <th class="py-2 pr-4">Parent Org</th>
                  <th class="py-2 pr-4">Child Org</th>
                  <th class="py-2 pr-4">Role</th>
                  <th class="py-2 pr-4">Status</th>
                  <th class="py-2">Action</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-gray-200 dark:divide-gray-700">
                {#each delegations as del (del.id)}
                  <tr class="text-gray-800 dark:text-gray-200">
                    <td class="py-2 pr-4 font-mono text-xs">{del.parent_org_id}</td>
                    <td class="py-2 pr-4 font-mono text-xs">{del.child_org_id}</td>
                    <td class="py-2 pr-4">{del.role}</td>
                    <td class="py-2 pr-4">
                      <span class={`rounded px-2 py-0.5 text-xs ${del.active ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-900/50 dark:text-emerald-300' : 'bg-red-100 text-red-800 dark:bg-red-900/50 dark:text-red-300'}`}>
                        {del.active ? 'active' : 'revoked'}
                      </span>
                    </td>
                    <td class="py-2">
                      {#if del.active}
                        <button
                          type="button"
                          disabled={busy}
                          onclick={() => void handleRevokeDelegation(del.id)}
                          class="rounded border border-red-300 px-2.5 py-1 text-xs font-medium text-red-700 hover:bg-red-50 disabled:opacity-50 dark:border-red-800 dark:text-red-300 dark:hover:bg-red-950"
                        >
                          Revoke
                        </button>
                      {/if}
                    </td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        {/if}

        <form onsubmit={handleGrantDelegation} class="mt-4 grid grid-cols-1 gap-3 border-t border-gray-200 pt-4 dark:border-gray-700 sm:grid-cols-3">
          <div>
            <label for="fed-child-org" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Child Org ID</label>
            <input id="fed-child-org" bind:value={delChildOrgId} required placeholder="org-eu-west" class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
          </div>
          <div>
            <label for="fed-role" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Delegated Role</label>
            <input id="fed-role" bind:value={delRole} required placeholder="operator" class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
          </div>
          <div class="flex items-end">
            <button type="submit" disabled={busy} class="w-full rounded bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-50">
              Grant Delegation
            </button>
          </div>
        </form>
      </div>

      <div class="grid grid-cols-1 gap-6 lg:grid-cols-2">
        <!-- Cross-Org Links -->
        <div class="rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800">
          <h3 class="text-base font-semibold text-gray-900 dark:text-white">Cross-Org Resource Links</h3>
          <form onsubmit={handleCreateLink} class="mt-3 grid grid-cols-1 gap-3 sm:grid-cols-2">
            <div>
              <label for="link-target-org" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Target Org ID</label>
              <input id="link-target-org" bind:value={linkTargetOrgId} required placeholder="org-partner-1" class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
            </div>
            <div>
              <label for="link-kind" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Resource Kind</label>
              <input id="link-kind" bind:value={linkResourceKind} required class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
            </div>
            <div>
              <label for="link-res-id" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Resource ID</label>
              <input id="link-res-id" bind:value={linkResourceId} required placeholder="site-42" class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
            </div>
            <div>
              <label for="link-mode" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Access Mode</label>
              <input id="link-mode" bind:value={linkAccessMode} required class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
            </div>
            <div class="sm:col-span-2 flex justify-end">
              <button type="submit" disabled={busy} class="rounded bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-50">
                Create Cross-Org Link
              </button>
            </div>
          </form>
          {#if crossOrgLinks.length > 0}
            <ul class="mt-3 space-y-2 border-t border-gray-200 pt-3 text-xs dark:border-gray-700">
              {#each crossOrgLinks as link (link.id)}
                <li class="flex items-center justify-between rounded bg-gray-50 px-3 py-2 text-gray-700 dark:bg-gray-900 dark:text-gray-300">
                  <span>{link.resource_kind}:{link.resource_id} &rarr; {link.target_org_id}</span>
                  <span class="rounded bg-indigo-100 px-2 py-0.5 text-indigo-800 dark:bg-indigo-900/50 dark:text-indigo-300">{link.access_mode}</span>
                </li>
              {/each}
            </ul>
          {/if}
        </div>

        <!-- Consolidated Invoices -->
        <div class="rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800">
          <h3 class="text-base font-semibold text-gray-900 dark:text-white">Consolidated Org Billing</h3>
          <form onsubmit={handleIssueInvoice} class="mt-3 grid grid-cols-1 gap-3 sm:grid-cols-2">
            <div>
              <label for="inv-period" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Billing Period</label>
              <input id="inv-period" bind:value={invBillingPeriod} required placeholder="2026-12" class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
            </div>
            <div>
              <label for="inv-child-orgs" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Child Org IDs (comma-separated)</label>
              <input id="inv-child-orgs" bind:value={invChildOrgIds} required placeholder="org-1, org-2" class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
            </div>
            <div>
              <label for="inv-cents" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Total Amount (cents)</label>
              <input id="inv-cents" type="number" min="0" bind:value={invTotalCents} required class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
            </div>
            <div>
              <label for="inv-currency" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Currency</label>
              <input id="inv-currency" bind:value={invCurrency} required class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
            </div>
            <div class="sm:col-span-2 flex justify-end">
              <button type="submit" disabled={busy} class="rounded bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-50">
                Issue Consolidated Invoice
              </button>
            </div>
          </form>
          {#if invoices.length > 0}
            <ul class="mt-3 space-y-2 border-t border-gray-200 pt-3 text-xs dark:border-gray-700">
              {#each invoices as inv (inv.id)}
                <li class="flex items-center justify-between rounded bg-gray-50 px-3 py-2 text-gray-700 dark:bg-gray-900 dark:text-gray-300">
                  <span>{inv.billing_period} ({inv.child_org_ids.join(', ')})</span>
                  <span class="font-semibold">{inv.total_amount_cents} {inv.currency} [{inv.status}]</span>
                </li>
              {/each}
            </ul>
          {/if}
        </div>
      </div>
    </div>
  {/if}

  <!-- Tab 3: Cellular 10k-Node Architecture (S66) -->
  {#if activeTab === 'cellular'}
    <div role="tabpanel" aria-label="Cellular 10k-Node" class="space-y-6">
      <div class="rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800">
        <h2 class="text-lg font-semibold text-gray-900 dark:text-white">Control-Plane Cells</h2>
        {#if cells.length === 0}
          <p class="mt-2 text-sm text-gray-500 dark:text-gray-400">No control-plane cells registered.</p>
        {:else}
          <div class="mt-3 overflow-x-auto">
            <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-700">
              <thead>
                <tr class="text-left text-xs uppercase text-gray-500 dark:text-gray-400">
                  <th class="py-2 pr-4">Cell Name</th>
                  <th class="py-2 pr-4">Region</th>
                  <th class="py-2 pr-4">Endpoint</th>
                  <th class="py-2 pr-4">Nodes</th>
                  <th class="py-2 pr-4">Blast Radius</th>
                  <th class="py-2">Health</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-gray-200 dark:divide-gray-700">
                {#each cells as cell (cell.id)}
                  <tr class="text-gray-800 dark:text-gray-200">
                    <td class="py-2 pr-4 font-medium">{cell.cell_name}</td>
                    <td class="py-2 pr-4">{cell.region}</td>
                    <td class="py-2 pr-4 font-mono text-xs">{cell.endpoint_url}</td>
                    <td class="py-2 pr-4">{cell.active_nodes} / {cell.max_node_capacity}</td>
                    <td class="py-2 pr-4">{cell.blast_radius_pct}%</td>
                    <td class="py-2">
                      <span class={`rounded px-2 py-0.5 text-xs ${cell.healthy ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-900/50 dark:text-emerald-300' : 'bg-red-100 text-red-800 dark:bg-red-900/50 dark:text-red-300'}`}>
                        {cell.healthy ? 'healthy' : 'degraded'}
                      </span>
                    </td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        {/if}

        <form onsubmit={handleRegisterCell} class="mt-4 grid grid-cols-1 gap-3 border-t border-gray-200 pt-4 dark:border-gray-700 md:grid-cols-3">
          <div>
            <label for="cell-name" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Cell Name</label>
            <input id="cell-name" bind:value={cellName} required placeholder="cell-iad-01" class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
          </div>
          <div>
            <label for="cell-region" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Cell Region</label>
            <input id="cell-region" bind:value={cellRegion} required class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
          </div>
          <div>
            <label for="cell-endpoint" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Cell Endpoint URL</label>
            <input id="cell-endpoint" bind:value={cellEndpoint} required placeholder="https://cell-iad-01.internal" class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
          </div>
          <div>
            <label for="cell-cap" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Max Node Capacity</label>
            <input id="cell-cap" type="number" min="1" bind:value={cellMaxCapacity} required class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
          </div>
          <div>
            <label for="cell-blast" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Blast Radius %</label>
            <input id="cell-blast" type="number" min="1" max="100" bind:value={cellBlastRadius} class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
          </div>
          <div class="flex items-end">
            <button type="submit" disabled={busy} class="w-full rounded bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-50">
              Register Cell
            </button>
          </div>
        </form>
      </div>

      <div class="grid grid-cols-1 gap-6 lg:grid-cols-2">
        <!-- Cell Directory -->
        <div class="rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800">
          <h3 class="text-base font-semibold text-gray-900 dark:text-white">Cell Directory Routing</h3>
          <form onsubmit={handleUpsertDirectory} class="mt-3 grid grid-cols-1 gap-3 sm:grid-cols-2">
            <div>
              <label for="dir-key" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Resource Key</label>
              <input id="dir-key" bind:value={dirResourceKey} required placeholder="tenant:acme/site-1" class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
            </div>
            <div>
              <label for="dir-region" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Preferred Region</label>
              <input id="dir-region" bind:value={dirPreferredRegion} required class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
            </div>
            <div class="sm:col-span-2 flex justify-end">
              <button type="submit" disabled={busy} class="rounded bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-50">
                Upsert Directory Entry
              </button>
            </div>
          </form>
          {#if directoryEntries.length > 0}
            <ul class="mt-3 space-y-2 border-t border-gray-200 pt-3 text-xs dark:border-gray-700">
              {#each directoryEntries as entry (entry.id)}
                <li class="flex items-center justify-between rounded bg-gray-50 px-3 py-2 text-gray-700 dark:bg-gray-900 dark:text-gray-300">
                  <span class="font-mono">{entry.resource_key}</span>
                  <span>Cell: {entry.assigned_cell_id} (epoch {entry.sync_epoch})</span>
                </li>
              {/each}
            </ul>
          {/if}
        </div>

        <!-- 10k Scale Simulation -->
        <div class="rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800">
          <h3 class="text-base font-semibold text-gray-900 dark:text-white">10k-Node Scale Simulation</h3>
          <form onsubmit={handleSimulate10k} class="mt-3 grid grid-cols-1 gap-3 sm:grid-cols-2">
            <div>
              <label for="sim-nodes" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Total Nodes</label>
              <input id="sim-nodes" type="number" min="1" bind:value={simTotalNodes} required class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
            </div>
            <div>
              <label for="sim-max-per-cell" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Max Nodes Per Cell</label>
              <input id="sim-max-per-cell" type="number" min="1" bind:value={simMaxNodesPerCell} required class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
            </div>
            <div class="sm:col-span-2 flex justify-end">
              <button type="submit" disabled={busy} class="rounded bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-50">
                Run 10k Simulation
              </button>
            </div>
          </form>
          {#if latestCellSim}
            <div class="mt-3 rounded bg-gray-50 p-3 text-xs text-gray-700 dark:bg-gray-900 dark:text-gray-300">
              <div><span class="font-semibold">Simulated:</span> {latestCellSim.total_nodes} nodes across {latestCellSim.cell_count} cells</div>
              <div><span class="font-semibold">P99 Routing Latency:</span> {latestCellSim.p99_routing_latency_ms} ms</div>
              <div><span class="font-semibold">Capacity / Blast Radius OK:</span> {latestCellSim.all_cells_within_capacity ? 'Yes' : 'No'} / {latestCellSim.all_cells_within_blast_radius ? 'Yes' : 'No'}</div>
            </div>
          {/if}
        </div>
      </div>
    </div>
  {/if}

  <!-- Tab 4: 50k-Node Super-Cells (S86) -->
  {#if activeTab === 'mesh_50k'}
    <div role="tabpanel" aria-label="50k-Node Super-Cells" class="space-y-6">
      <div class="rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800">
        <h2 class="text-lg font-semibold text-gray-900 dark:text-white">Continental Super-Cells (50k Nodes / 500k Sites)</h2>
        {#if superCells.length === 0}
          <p class="mt-2 text-sm text-gray-500 dark:text-gray-400">No continental super-cells registered.</p>
        {:else}
          <div class="mt-3 overflow-x-auto">
            <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-700">
              <thead>
                <tr class="text-left text-xs uppercase text-gray-500 dark:text-gray-400">
                  <th class="py-2 pr-4">Name</th>
                  <th class="py-2 pr-4">Continent</th>
                  <th class="py-2 pr-4">Region Cells</th>
                  <th class="py-2 pr-4">Node Capacity</th>
                  <th class="py-2 pr-4">Site Capacity</th>
                  <th class="py-2">Gossip Fanout</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-gray-200 dark:divide-gray-700">
                {#each superCells as sc (sc.id)}
                  <tr class="text-gray-800 dark:text-gray-200">
                    <td class="py-2 pr-4 font-medium">{sc.name}</td>
                    <td class="py-2 pr-4">{sc.continent}</td>
                    <td class="py-2 pr-4">{sc.region_cells}</td>
                    <td class="py-2 pr-4">{sc.node_capacity.toLocaleString()}</td>
                    <td class="py-2 pr-4">{sc.site_capacity.toLocaleString()}</td>
                    <td class="py-2">{sc.gossip_fanout}</td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        {/if}

        <form onsubmit={handleRegisterSuperCell} class="mt-4 grid grid-cols-1 gap-3 border-t border-gray-200 pt-4 dark:border-gray-700 md:grid-cols-3">
          <div>
            <label for="sc-name" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Super-Cell Name</label>
            <input id="sc-name" bind:value={scName} required placeholder="na-supercell-1" class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
          </div>
          <div>
            <label for="sc-continent" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Continent</label>
            <input id="sc-continent" bind:value={scContinent} required class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
          </div>
          <div>
            <label for="sc-region-cells" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Region Cells</label>
            <input id="sc-region-cells" type="number" min="1" bind:value={scRegionCells} required class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
          </div>
          <div>
            <label for="sc-node-cap" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Node Capacity</label>
            <input id="sc-node-cap" type="number" min="1" bind:value={scNodeCapacity} required class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
          </div>
          <div>
            <label for="sc-site-cap" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Site Capacity</label>
            <input id="sc-site-cap" type="number" min="1" bind:value={scSiteCapacity} required class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
          </div>
          <div class="flex items-end gap-3">
            <div class="flex-1">
              <label for="sc-fanout" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Gossip Fanout</label>
              <input id="sc-fanout" type="number" min="1" bind:value={scGossipFanout} class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
            </div>
            <button type="submit" disabled={busy} class="rounded bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-50">
              Register Super-Cell
            </button>
          </div>
        </form>
      </div>

      <!-- 50k Benchmark -->
      <div class="rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800">
        <h3 class="text-base font-semibold text-gray-900 dark:text-white">50k-Node Gossip Sync Benchmark</h3>
        <form onsubmit={handleRunBenchmark50k} class="mt-3 grid grid-cols-1 gap-3 md:grid-cols-3">
          <div>
            <label for="bench-nodes" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Nodes Simulated</label>
            <input id="bench-nodes" type="number" min="1" bind:value={benchNodes} required class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
          </div>
          <div>
            <label for="bench-sites" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Sites Simulated</label>
            <input id="bench-sites" type="number" min="1" bind:value={benchSites} required class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
          </div>
          <div>
            <label for="bench-rounds" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Gossip Rounds</label>
            <input id="bench-rounds" type="number" min="1" bind:value={benchRounds} required class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
          </div>
          <div>
            <label for="bench-conv-ms" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Convergence (ms)</label>
            <input id="bench-conv-ms" type="number" min="1" bind:value={benchConvergenceMs} required class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
          </div>
          <div>
            <label for="bench-p99-ms" class="block text-xs font-medium text-gray-700 dark:text-gray-300">P99 Sync Latency (ms)</label>
            <input id="bench-p99-ms" type="number" min="1" bind:value={benchP99Ms} required class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
          </div>
          <div class="flex items-end justify-between gap-3">
            <label class="inline-flex items-center gap-2 text-sm text-gray-700 dark:text-gray-300">
              <input type="checkbox" bind:checked={benchConverged} />
              <span>Converged</span>
            </label>
            <button type="submit" disabled={busy} class="rounded bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-50">
              Run 50k Benchmark
            </button>
          </div>
        </form>
        {#if latestBenchmark}
          <div class="mt-3 rounded bg-gray-50 p-3 text-xs text-gray-700 dark:bg-gray-900 dark:text-gray-300">
            <div><span class="font-semibold">Result:</span> {latestBenchmark.passed ? 'PASSED' : 'FAILED'} ({latestBenchmark.nodes_simulated.toLocaleString()} nodes / {latestBenchmark.sites_simulated.toLocaleString()} sites)</div>
            <div><span class="font-semibold">Convergence:</span> {latestBenchmark.convergence_ms} ms | P99 Sync: {latestBenchmark.p99_sync_latency_ms} ms</div>
          </div>
        {/if}
      </div>
    </div>
  {/if}

  <!-- Tab 5: Active-Active Consensus (S88) -->
  {#if activeTab === 'active_active'}
    <div role="tabpanel" aria-label="Active-Active Consensus" class="space-y-6">
      <div class="rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800">
        <div class="flex flex-wrap items-center justify-between gap-3">
          <h2 class="text-lg font-semibold text-gray-900 dark:text-white">Active-Active Region Peers</h2>
          <div class="flex items-center gap-2">
            <label for="fence-reason" class="text-xs font-medium text-gray-700 dark:text-gray-300">Fence Reason</label>
            <input id="fence-reason" bind:value={fenceReason} class="rounded border border-gray-300 px-2.5 py-1 text-xs dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
          </div>
        </div>
        {#if consensusRegions.length === 0}
          <p class="mt-2 text-sm text-gray-500 dark:text-gray-400">No consensus region peers registered.</p>
        {:else}
          <div class="mt-3 overflow-x-auto">
            <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-700">
              <thead>
                <tr class="text-left text-xs uppercase text-gray-500 dark:text-gray-400">
                  <th class="py-2 pr-4">Region Code</th>
                  <th class="py-2 pr-4">Endpoint</th>
                  <th class="py-2 pr-4">Raft Term</th>
                  <th class="py-2 pr-4">Role</th>
                  <th class="py-2 pr-4">Status</th>
                  <th class="py-2">Action</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-gray-200 dark:divide-gray-700">
                {#each consensusRegions as reg (reg.id)}
                  <tr class="text-gray-800 dark:text-gray-200">
                    <td class="py-2 pr-4 font-medium">{reg.region_code}</td>
                    <td class="py-2 pr-4 font-mono text-xs">{reg.endpoint_url}</td>
                    <td class="py-2 pr-4">{reg.raft_term}</td>
                    <td class="py-2 pr-4">{reg.is_leader ? 'leader' : 'follower'}</td>
                    <td class="py-2 pr-4">
                      <span class={`rounded px-2 py-0.5 text-xs ${reg.fenced ? 'bg-red-100 text-red-800 dark:bg-red-900/50 dark:text-red-300' : 'bg-emerald-100 text-emerald-800 dark:bg-emerald-900/50 dark:text-emerald-300'}`}>
                        {reg.fenced ? `fenced (${reg.fence_reason ?? 'isolated'})` : 'active'}
                      </span>
                    </td>
                    <td class="py-2">
                      {#if !reg.fenced}
                        <button
                          type="button"
                          disabled={busy}
                          onclick={() => void handleFenceRegion(reg.id)}
                          class="rounded border border-red-300 px-2.5 py-1 text-xs font-medium text-red-700 hover:bg-red-50 disabled:opacity-50 dark:border-red-800 dark:text-red-300 dark:hover:bg-red-950"
                        >
                          Fence Region
                        </button>
                      {/if}
                    </td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        {/if}

        <form onsubmit={handleRegisterRegion} class="mt-4 grid grid-cols-1 gap-3 border-t border-gray-200 pt-4 dark:border-gray-700 md:grid-cols-4">
          <div>
            <label for="reg-code" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Region Code</label>
            <input id="reg-code" bind:value={regCode} required placeholder="eu-central-1" class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
          </div>
          <div>
            <label for="reg-endpoint" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Peer Endpoint URL</label>
            <input id="reg-endpoint" bind:value={regEndpoint} required placeholder="https://raft-eu.internal" class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
          </div>
          <div>
            <label for="reg-term" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Raft Term</label>
            <input id="reg-term" type="number" min="1" bind:value={regRaftTerm} class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
          </div>
          <div class="flex items-end justify-between gap-3">
            <label class="inline-flex items-center gap-2 text-sm text-gray-700 dark:text-gray-300">
              <input type="checkbox" bind:checked={regIsLeader} />
              <span>Leader</span>
            </label>
            <button type="submit" disabled={busy} class="rounded bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-50">
              Register Region
            </button>
          </div>
        </form>
      </div>

      <!-- Consensus Writes -->
      <div class="rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800">
        <h3 class="text-base font-semibold text-gray-900 dark:text-white">Commit Consensus Write</h3>
        <form onsubmit={handleCommitWrite} class="mt-3 grid grid-cols-1 gap-3 md:grid-cols-4">
          <div>
            <label for="write-region-id" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Region ID</label>
            <input id="write-region-id" bind:value={writeRegionId} required placeholder="reg-1" class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
          </div>
          <div>
            <label for="write-key" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Write Resource Key</label>
            <input id="write-key" bind:value={writeResourceKey} required placeholder="dns:zone-1" class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
          </div>
          <div>
            <label for="write-hash" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Payload Hash</label>
            <input id="write-hash" bind:value={writePayloadHash} required placeholder="sha256:abcd" class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm font-mono dark:border-gray-600 dark:bg-gray-900 dark:text-white" />
          </div>
          <div class="flex items-end">
            <button type="submit" disabled={busy} class="w-full rounded bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-50">
              Commit Write
            </button>
          </div>
        </form>
        {#if consensusWrites.length > 0}
          <ul class="mt-3 space-y-2 border-t border-gray-200 pt-3 text-xs dark:border-gray-700">
            {#each consensusWrites as w (w.id)}
              <li class="flex items-center justify-between rounded bg-gray-50 px-3 py-2 text-gray-700 dark:bg-gray-900 dark:text-gray-300">
                <span class="font-mono">{w.resource_key} ({w.payload_hash})</span>
                <span>acks {w.quorum_acks}/{w.quorum_required} | term {w.raft_term}</span>
              </li>
            {/each}
          </ul>
        {/if}
      </div>
    </div>
  {/if}
</div>

<script lang="ts">
  import { onMount } from 'svelte';
  import { v3v4Api } from '$lib/api';
  import { extractErrorMessage } from '$lib/utils/error';
  import type {
    AiopsAnomalyRecord,
    BillingCommitment,
    CapacityForecast,
    CapacityListing,
    CapacityReservationBid,
    FinOpsCostEntry,
    GreenPlacementDecision,
    GridCarbonTelemetry,
    RightsizingAdvice,
    SelfHealingExecution,
    SpotPlacementHook,
    UsageMetricKind,
    UsageRatingInvoice,
  } from '$lib/types/v3v4';

  type TabId = 'finops' | 'aiops' | 'carbon' | 'marketplace' | 'billing';

  const tabs: { id: TabId; label: string }[] = [
    { id: 'finops', label: 'FinOps (S62)' },
    { id: 'aiops', label: 'AIOps (S63)' },
    { id: 'carbon', label: 'Carbon-Aware (S79)' },
    { id: 'marketplace', label: 'Capacity Market (S80)' },
    { id: 'billing', label: 'Billing v2 (S85)' },
  ];

  const metricKinds: UsageMetricKind[] = [
    'inference_tokens',
    'storage_iops',
    'egress_gb',
    'cpu_seconds',
  ];

  let activeTab = $state<TabId>('finops');
  let loading = $state(true);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);

  // S62: FinOps state
  let costs = $state<FinOpsCostEntry[]>([]);
  let totalCostCents = $state(0);
  let rightsizing = $state<RightsizingAdvice[]>([]);
  let totalMonthlySavingsCents = $state(0);
  let spotPlacements = $state<SpotPlacementHook[]>([]);

  // S63: AIOps state
  let anomalies = $state<AiopsAnomalyRecord[]>([]);
  let forecasts = $state<CapacityForecast[]>([]);
  let selfHeals = $state<SelfHealingExecution[]>([]);

  // S79: Carbon-Aware state
  let carbonTelemetry = $state<GridCarbonTelemetry[]>([]);
  let placementDecisions = $state<GreenPlacementDecision[]>([]);

  // S80: Capacity Marketplace state
  let capacityListings = $state<CapacityListing[]>([]);
  let capacityBids = $state<CapacityReservationBid[]>([]);

  // S85: Billing v2 state
  let commitments = $state<BillingCommitment[]>([]);
  let invoices = $state<UsageRatingInvoice[]>([]);

  // S62 forms
  let costProject = $state('');
  let costKind = $state('gpu_instance');
  let costResourceId = $state('');
  let costProvider = $state('aws');
  let costCents = $state(12500);
  let costCurrency = $state('USD');
  let costPeriodStart = $state('2026-12-01T00:00:00Z');
  let costPeriodEnd = $state('2026-12-31T23:59:59Z');

  let spotWorkload = $state('');
  let spotPrimaryProvider = $state('aws');
  let spotPrimaryRegion = $state('us-east-1');
  let spotOnDemandCents = $state(320);
  let spotProvider = $state('gcp');
  let spotRegion = $state('us-central1');
  let spotCents = $state(110);
  let spotMinSavingsPct = $state(25);

  let rsWorkload = $state('');
  let rsCurrentType = $state('g5.4xlarge');
  let rsRecommendedType = $state('g5.2xlarge');
  let rsCpuPct = $state(22);
  let rsMemPct = $state(35);
  let rsCurrentMonthlyCents = $state(120000);

  // S63 forms
  let anomalyTarget = $state('');
  let anomalyMetric = $state('gpu_temp_c');
  let anomalyMean = $state(62);
  let anomalyStddev = $state(4);
  let anomalyObserved = $state(86);

  let forecastTarget = $state('');
  let forecastKind = $state('vram');
  let forecastUtilPct = $state(74);
  let forecastGrowthRate = $state(2.5);
  let forecastThresholdPct = $state(95);

  let healTarget = $state('');
  let healPlaybook = $state('restart_unhealthy_worker');
  let healCooldown = $state(300);

  // S79 forms
  let carbonRegion = $state('eu-north-1');
  let carbonIntensity = $state(42);
  let carbonRenewablePct = $state(91);
  let carbonWindowAt = $state('');

  let schedWorkload = $state('');
  let schedMaxIntensity = $state(100);
  let schedDeferrable = $state(true);

  // S80 forms
  let marketNodeId = $state('');
  let marketGpuModel = $state('NVIDIA H100');
  let marketTotalUnits = $state(8);
  let marketPriceCents = $state(280);
  let marketRegion = $state('us-west-2');

  let bidListingId = $state('');
  let bidUnits = $state(2);
  let bidMaxPriceCents = $state(300);

  // S85 forms
  let commitPlanName = $state('');
  let commitCents = $state(500000);
  let commitDiscountPct = $state(15);

  let rateCommitmentId = $state('');
  let rateMetricKind = $state<UsageMetricKind>('inference_tokens');
  let rateQuantity = $state(100000);
  let rateUnitPriceCents = $state<number | ''>(2);

  let anomalyCount = $derived(anomalies.filter((a) => a.is_anomalous).length);
  let totalInvoiceNetCents = $derived(invoices.reduce((acc, inv) => acc + inv.net_cents, 0));

  function formatCents(cents: number): string {
    return `$${(cents / 100).toFixed(2)}`;
  }

  function clearFeedback() {
    error = null;
    notice = null;
  }

  async function loadAll() {
    loading = true;
    error = null;
    try {
      const [costsRes, rsRes, anomaliesRes, carbonRes, marketRes, invoicesRes] = await Promise.all([
        v3v4Api.listFinOpsCosts(),
        v3v4Api.listRightsizing(),
        v3v4Api.listAnomalies(),
        v3v4Api.listCarbonTelemetry(),
        v3v4Api.listCapacityListings(),
        v3v4Api.listBillingInvoices(),
      ]);

      costs = costsRes.costs ?? [];
      totalCostCents = costsRes.total_cents ?? costs.reduce((sum, c) => sum + c.cost_cents, 0);
      rightsizing = rsRes.advice ?? [];
      totalMonthlySavingsCents =
        rsRes.total_monthly_savings_cents ??
        rightsizing.reduce((sum, r) => sum + r.estimated_monthly_savings_cents, 0);
      anomalies = anomaliesRes.anomalies ?? [];
      carbonTelemetry = carbonRes.telemetry ?? [];
      capacityListings = marketRes.listings ?? [];
      if (!bidListingId && capacityListings.length > 0) {
        bidListingId = capacityListings[0].id;
      }
      invoices = invoicesRes.invoices ?? [];
    } catch (err: unknown) {
      error = extractErrorMessage(err, 'Failed to load FinOps & Green console data.');
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    void loadAll();
  });

  async function handleRecordCost(e: SubmitEvent) {
    e.preventDefault();
    clearFeedback();
    busy = true;
    try {
      const res = await v3v4Api.recordFinOpsCost({
        project_name: costProject.trim(),
        resource_kind: costKind.trim(),
        resource_id: costResourceId.trim(),
        provider: costProvider.trim(),
        cost_cents: Number(costCents),
        currency: costCurrency.trim() || 'USD',
        period_start: costPeriodStart.trim(),
        period_end: costPeriodEnd.trim(),
      });
      costs = [res.entry, ...costs];
      totalCostCents += res.entry.cost_cents;
      costProject = '';
      costResourceId = '';
      notice = `Recorded cost entry ${res.entry.id}.`;
    } catch (err: unknown) {
      error = extractErrorMessage(err, 'Failed to record FinOps cost.');
    } finally {
      busy = false;
    }
  }

  async function handleRegisterSpot(e: SubmitEvent) {
    e.preventDefault();
    clearFeedback();
    busy = true;
    try {
      const res = await v3v4Api.registerSpotPlacement({
        workload_name: spotWorkload.trim(),
        primary_provider: spotPrimaryProvider.trim(),
        primary_region: spotPrimaryRegion.trim(),
        on_demand_cents_per_hour: Number(spotOnDemandCents),
        spot_provider: spotProvider.trim(),
        spot_region: spotRegion.trim(),
        spot_cents_per_hour: Number(spotCents),
        min_savings_pct: Number(spotMinSavingsPct),
      });
      spotPlacements = [res.placement, ...spotPlacements];
      spotWorkload = '';
      notice = `Registered spot placement for ${res.placement.workload_name} (${res.placement.arbitrage_savings_pct.toFixed(1)}% savings).`;
    } catch (err: unknown) {
      error = extractErrorMessage(err, 'Failed to register spot placement.');
    } finally {
      busy = false;
    }
  }

  async function handleGenerateRightsizing(e: SubmitEvent) {
    e.preventDefault();
    clearFeedback();
    busy = true;
    try {
      const res = await v3v4Api.generateRightsizing({
        workload_name: rsWorkload.trim(),
        current_instance_type: rsCurrentType.trim(),
        recommended_instance_type: rsRecommendedType.trim() || undefined,
        cpu_utilization_pct: Number(rsCpuPct),
        memory_utilization_pct: Number(rsMemPct),
        current_monthly_cents: Number(rsCurrentMonthlyCents),
      });
      rightsizing = [res.advice, ...rightsizing];
      totalMonthlySavingsCents += res.advice.estimated_monthly_savings_cents;
      rsWorkload = '';
      notice = `Generated rightsizing recommendation for ${res.advice.workload_name}.`;
    } catch (err: unknown) {
      error = extractErrorMessage(err, 'Failed to generate rightsizing advice.');
    } finally {
      busy = false;
    }
  }

  async function handleRecordAnomaly(e: SubmitEvent) {
    e.preventDefault();
    clearFeedback();
    busy = true;
    try {
      const res = await v3v4Api.recordAnomaly({
        target_id: anomalyTarget.trim(),
        metric_name: anomalyMetric.trim(),
        baseline_mean: Number(anomalyMean),
        baseline_stddev: Number(anomalyStddev),
        observed_value: Number(anomalyObserved),
      });
      anomalies = [res.anomaly, ...anomalies];
      anomalyTarget = '';
      notice = `Recorded metric observation for ${res.anomaly.target_id} (z=${res.anomaly.z_score.toFixed(2)}).`;
    } catch (err: unknown) {
      error = extractErrorMessage(err, 'Failed to record anomaly.');
    } finally {
      busy = false;
    }
  }

  async function handleForecastCapacity(e: SubmitEvent) {
    e.preventDefault();
    clearFeedback();
    busy = true;
    try {
      const res = await v3v4Api.forecastCapacity({
        target_id: forecastTarget.trim(),
        resource_kind: forecastKind.trim(),
        current_utilization_pct: Number(forecastUtilPct),
        growth_rate_pct_per_hour: Number(forecastGrowthRate),
        threshold_pct: Number(forecastThresholdPct),
      });
      forecasts = [res.forecast, ...forecasts];
      forecastTarget = '';
      notice = `Generated capacity forecast for ${res.forecast.target_id}.`;
    } catch (err: unknown) {
      error = extractErrorMessage(err, 'Failed to forecast capacity.');
    } finally {
      busy = false;
    }
  }

  async function handleExecuteSelfHeal(e: SubmitEvent) {
    e.preventDefault();
    clearFeedback();
    busy = true;
    try {
      const res = await v3v4Api.executeSelfHeal({
        target_id: healTarget.trim(),
        playbook: healPlaybook.trim(),
        cooldown_seconds: Number(healCooldown),
      });
      selfHeals = [res.execution, ...selfHeals];
      healTarget = '';
      notice = res.execution.executed
        ? `Executed self-heal playbook ${res.execution.playbook} on ${res.execution.target_id}.`
        : `Self-heal blocked by guardrail: ${res.execution.guardrail_reason ?? 'cooldown active'}.`;
    } catch (err: unknown) {
      error = extractErrorMessage(err, 'Failed to execute self-heal playbook.');
    } finally {
      busy = false;
    }
  }

  async function handleRecordCarbon(e: SubmitEvent) {
    e.preventDefault();
    clearFeedback();
    busy = true;
    try {
      const res = await v3v4Api.recordCarbonTelemetry({
        region: carbonRegion.trim(),
        gco2_per_kwh: Number(carbonIntensity),
        renewable_pct: Number(carbonRenewablePct),
        green_window_available_at: carbonWindowAt.trim() || null,
      });
      carbonTelemetry = [res.telemetry, ...carbonTelemetry];
      notice = `Recorded grid carbon telemetry for ${res.telemetry.region}.`;
    } catch (err: unknown) {
      error = extractErrorMessage(err, 'Failed to record carbon telemetry.');
    } finally {
      busy = false;
    }
  }

  async function handleScheduleCarbon(e: SubmitEvent) {
    e.preventDefault();
    clearFeedback();
    busy = true;
    try {
      const res = await v3v4Api.scheduleCarbonWorkload({
        workload_name: schedWorkload.trim(),
        max_gco2_per_kwh: Number(schedMaxIntensity),
        deferrable: schedDeferrable,
      });
      placementDecisions = [res.decision, ...placementDecisions];
      schedWorkload = '';
      notice = `Scheduled ${res.decision.workload_name} in ${res.decision.selected_region}.`;
    } catch (err: unknown) {
      error = extractErrorMessage(err, 'Failed to schedule carbon-aware workload.');
    } finally {
      busy = false;
    }
  }

  async function handlePublishListing(e: SubmitEvent) {
    e.preventDefault();
    clearFeedback();
    busy = true;
    try {
      const res = await v3v4Api.publishCapacityListing({
        node_id: marketNodeId.trim(),
        gpu_model: marketGpuModel.trim(),
        total_units: Number(marketTotalUnits),
        price_cents_per_unit_hour: Number(marketPriceCents),
        region: marketRegion.trim(),
      });
      capacityListings = [res.listing, ...capacityListings];
      bidListingId = res.listing.id;
      marketNodeId = '';
      notice = `Published capacity listing ${res.listing.id} (${res.listing.gpu_model}).`;
    } catch (err: unknown) {
      error = extractErrorMessage(err, 'Failed to publish capacity listing.');
    } finally {
      busy = false;
    }
  }

  async function handleSubmitBid(e: SubmitEvent) {
    e.preventDefault();
    if (!bidListingId.trim()) {
      error = 'Select a capacity listing to bid on.';
      return;
    }
    clearFeedback();
    busy = true;
    try {
      const res = await v3v4Api.submitCapacityBid(bidListingId.trim(), {
        requested_units: Number(bidUnits),
        max_price_cents_per_unit_hour: Number(bidMaxPriceCents),
      });
      capacityBids = [res.bid, ...capacityBids];
      capacityListings = capacityListings.map((l) => (l.id === res.listing.id ? res.listing : l));
      notice = `Submitted bid ${res.bid.id} (${res.bid.status}).`;
    } catch (err: unknown) {
      error = extractErrorMessage(err, 'Failed to submit capacity bid.');
    } finally {
      busy = false;
    }
  }

  async function handleCreateCommitment(e: SubmitEvent) {
    e.preventDefault();
    clearFeedback();
    busy = true;
    try {
      const res = await v3v4Api.createBillingCommitment({
        plan_name: commitPlanName.trim(),
        committed_cents: Number(commitCents),
        tier_discount_pct: Number(commitDiscountPct),
      });
      commitments = [res.commitment, ...commitments];
      rateCommitmentId = res.commitment.id;
      commitPlanName = '';
      notice = `Created billing commitment ${res.commitment.plan_name}.`;
    } catch (err: unknown) {
      error = extractErrorMessage(err, 'Failed to create billing commitment.');
    } finally {
      busy = false;
    }
  }

  async function handleRateUsage(e: SubmitEvent) {
    e.preventDefault();
    clearFeedback();
    busy = true;
    try {
      const unitPrice =
        rateUnitPriceCents === '' || rateUnitPriceCents === null ? null : Number(rateUnitPriceCents);
      const res = await v3v4Api.rateUsage({
        commitment_id: rateCommitmentId.trim() || null,
        metric_kind: rateMetricKind,
        quantity: Number(rateQuantity),
        unit_price_cents: unitPrice,
      });
      invoices = [res.invoice, ...invoices];
      notice = `Rated usage invoice ${res.invoice.id} (${formatCents(res.invoice.payable_cents)} payable).`;
    } catch (err: unknown) {
      error = extractErrorMessage(err, 'Failed to rate usage.');
    } finally {
      busy = false;
    }
  }
</script>

<div class="space-y-6">
  <div class="flex flex-wrap items-start justify-between gap-4">
    <div>
      <h1 class="text-2xl font-bold text-gray-900 dark:text-white">FinOps &amp; Green Console</h1>
      <p class="text-sm text-gray-600 dark:text-gray-400">
        FinOps cost attribution &amp; rightsizing, AIOps anomaly detection &amp; self-healing, Carbon-Aware scheduling, GPU Capacity Marketplace, and Billing v2.
      </p>
    </div>
    <button
      type="button"
      onclick={() => void loadAll()}
      disabled={loading || busy}
      class="rounded-md border border-gray-300 bg-white px-3 py-2 text-sm font-medium text-gray-700 hover:bg-gray-50 disabled:opacity-50 dark:border-gray-600 dark:bg-gray-800 dark:text-gray-200 dark:hover:bg-gray-700"
    >
      {loading ? 'Refreshing...' : 'Refresh All'}
    </button>
  </div>

  <!-- Summary KPI Row -->
  <div class="grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-6">
    <div class="rounded-lg border border-gray-200 bg-white p-3 dark:border-gray-700 dark:bg-gray-800">
      <div class="text-xs text-gray-500 dark:text-gray-400">Total FinOps Cost</div>
      <div class="mt-1 text-lg font-semibold text-gray-900 dark:text-white">{formatCents(totalCostCents)}</div>
    </div>
    <div class="rounded-lg border border-gray-200 bg-white p-3 dark:border-gray-700 dark:bg-gray-800">
      <div class="text-xs text-gray-500 dark:text-gray-400">Est. Monthly Savings</div>
      <div class="mt-1 text-lg font-semibold text-emerald-600 dark:text-emerald-400">{formatCents(totalMonthlySavingsCents)}</div>
    </div>
    <div class="rounded-lg border border-gray-200 bg-white p-3 dark:border-gray-700 dark:bg-gray-800">
      <div class="text-xs text-gray-500 dark:text-gray-400">Active Anomalies</div>
      <div class="mt-1 text-lg font-semibold text-amber-600 dark:text-amber-400">{anomalyCount}</div>
    </div>
    <div class="rounded-lg border border-gray-200 bg-white p-3 dark:border-gray-700 dark:bg-gray-800">
      <div class="text-xs text-gray-500 dark:text-gray-400">Carbon Telemetry</div>
      <div class="mt-1 text-lg font-semibold text-gray-900 dark:text-white">{carbonTelemetry.length}</div>
    </div>
    <div class="rounded-lg border border-gray-200 bg-white p-3 dark:border-gray-700 dark:bg-gray-800">
      <div class="text-xs text-gray-500 dark:text-gray-400">Capacity Listings</div>
      <div class="mt-1 text-lg font-semibold text-gray-900 dark:text-white">{capacityListings.length}</div>
    </div>
    <div class="rounded-lg border border-gray-200 bg-white p-3 dark:border-gray-700 dark:bg-gray-800">
      <div class="text-xs text-gray-500 dark:text-gray-400">Net Billed</div>
      <div class="mt-1 text-lg font-semibold text-gray-900 dark:text-white">{formatCents(totalInvoiceNetCents)}</div>
    </div>
  </div>

  {#if error}
    <div
      role="alert"
      class="rounded-md border border-red-300 bg-red-50 p-3 text-sm text-red-800 dark:border-red-800 dark:bg-red-950/60 dark:text-red-200"
    >
      {error}
    </div>
  {/if}

  {#if notice}
    <div
      role="status"
      class="rounded-md border border-emerald-300 bg-emerald-50 p-3 text-sm text-emerald-800 dark:border-emerald-800 dark:bg-emerald-950/60 dark:text-emerald-200"
    >
      {notice}
    </div>
  {/if}

  <!-- Module Tabs -->
  <div role="tablist" aria-label="FinOps and Green modules" class="flex flex-wrap gap-2 border-b border-gray-200 pb-2 dark:border-gray-700">
    {#each tabs as tab (tab.id)}
      <button
        type="button"
        role="tab"
        aria-selected={activeTab === tab.id}
        onclick={() => {
          activeTab = tab.id;
        }}
        class="rounded-md px-3 py-1.5 text-sm font-medium transition-colors {activeTab === tab.id
          ? 'bg-indigo-600 text-white'
          : 'bg-gray-100 text-gray-700 hover:bg-gray-200 dark:bg-gray-800 dark:text-gray-300 dark:hover:bg-gray-700'}"
      >
        {tab.label}
      </button>
    {/each}
  </div>

  {#if loading}
    <div class="rounded-lg border border-gray-200 bg-white p-6 text-sm text-gray-500 dark:border-gray-700 dark:bg-gray-800 dark:text-gray-400">
      Loading FinOps &amp; Green telemetry...
    </div>
  {:else if activeTab === 'finops'}
    <div class="space-y-6">
      <!-- Record Cost Form -->
      <section class="rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800">
        <h2 class="mb-3 text-base font-semibold text-gray-900 dark:text-white">Record FinOps Cost</h2>
        <form onsubmit={handleRecordCost} class="grid grid-cols-1 gap-3 md:grid-cols-4">
          <div>
            <label for="cost-project" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Project Name</label>
            <input id="cost-project" bind:value={costProject} required placeholder="ml-training" class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
          </div>
          <div>
            <label for="cost-kind" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Resource Kind</label>
            <input id="cost-kind" bind:value={costKind} required class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
          </div>
          <div>
            <label for="cost-resource-id" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Resource ID</label>
            <input id="cost-resource-id" bind:value={costResourceId} required placeholder="i-0abc123" class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
          </div>
          <div>
            <label for="cost-provider" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Provider</label>
            <input id="cost-provider" bind:value={costProvider} required class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
          </div>
          <div>
            <label for="cost-cents" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Cost (cents)</label>
            <input id="cost-cents" type="number" min="0" bind:value={costCents} required class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
          </div>
          <div>
            <label for="cost-currency" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Currency</label>
            <input id="cost-currency" bind:value={costCurrency} class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
          </div>
          <div>
            <label for="cost-start" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Period Start</label>
            <input id="cost-start" bind:value={costPeriodStart} required class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
          </div>
          <div class="flex items-end gap-2">
            <div class="flex-1">
              <label for="cost-end" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Period End</label>
              <input id="cost-end" bind:value={costPeriodEnd} required class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
            </div>
            <button type="submit" disabled={busy} class="rounded bg-indigo-600 px-3 py-1.5 text-sm font-medium text-white hover:bg-indigo-500 disabled:opacity-50">
              Record Cost
            </button>
          </div>
        </form>

        <div class="mt-4 overflow-x-auto">
          <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-700">
            <thead>
              <tr class="text-left text-xs font-medium uppercase text-gray-500 dark:text-gray-400">
                <th class="py-2 pr-3">Project</th>
                <th class="py-2 pr-3">Resource</th>
                <th class="py-2 pr-3">Provider</th>
                <th class="py-2 pr-3">Cost</th>
                <th class="py-2">Period</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-gray-200 dark:divide-gray-700">
              {#if costs.length === 0}
                <tr>
                  <td colspan="5" class="py-4 text-center text-gray-500 dark:text-gray-400">No FinOps cost entries recorded.</td>
                </tr>
              {:else}
                {#each costs as c (c.id)}
                  <tr>
                    <td class="py-2 pr-3 font-medium text-gray-900 dark:text-white">{c.project_name}</td>
                    <td class="py-2 pr-3 text-gray-600 dark:text-gray-300">{c.resource_kind} / {c.resource_id}</td>
                    <td class="py-2 pr-3 text-gray-600 dark:text-gray-300">{c.provider}</td>
                    <td class="py-2 pr-3 font-mono text-gray-900 dark:text-white">{formatCents(c.cost_cents)} {c.currency}</td>
                    <td class="py-2 text-xs text-gray-500 dark:text-gray-400">{c.period_start} → {c.period_end}</td>
                  </tr>
                {/each}
              {/if}
            </tbody>
          </table>
        </div>
      </section>

      <!-- Spot Placement Arbitrage -->
      <section class="rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800">
        <h2 class="mb-3 text-base font-semibold text-gray-900 dark:text-white">Spot Placement Arbitrage</h2>
        <form onsubmit={handleRegisterSpot} class="grid grid-cols-1 gap-3 md:grid-cols-4">
          <div>
            <label for="spot-workload" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Spot Workload</label>
            <input id="spot-workload" bind:value={spotWorkload} required placeholder="batch-encoder" class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
          </div>
          <div>
            <label for="spot-primary-provider" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Primary Provider</label>
            <input id="spot-primary-provider" bind:value={spotPrimaryProvider} required class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
          </div>
          <div>
            <label for="spot-primary-region" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Primary Region</label>
            <input id="spot-primary-region" bind:value={spotPrimaryRegion} required class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
          </div>
          <div>
            <label for="spot-ondemand-cents" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">On-Demand (cents/hr)</label>
            <input id="spot-ondemand-cents" type="number" min="1" bind:value={spotOnDemandCents} required class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
          </div>
          <div>
            <label for="spot-provider" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Spot Provider</label>
            <input id="spot-provider" bind:value={spotProvider} required class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
          </div>
          <div>
            <label for="spot-region" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Spot Region</label>
            <input id="spot-region" bind:value={spotRegion} required class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
          </div>
          <div>
            <label for="spot-cents" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Spot Price (cents/hr)</label>
            <input id="spot-cents" type="number" min="1" bind:value={spotCents} required class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
          </div>
          <div class="flex items-end gap-2">
            <div class="flex-1">
              <label for="spot-min-savings" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Min Savings %</label>
              <input id="spot-min-savings" type="number" min="0" max="100" bind:value={spotMinSavingsPct} class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
            </div>
            <button type="submit" disabled={busy} class="rounded bg-indigo-600 px-3 py-1.5 text-sm font-medium text-white hover:bg-indigo-500 disabled:opacity-50">
              Register Spot
            </button>
          </div>
        </form>

        {#if spotPlacements.length > 0}
          <div class="mt-4 overflow-x-auto">
            <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-700">
              <thead>
                <tr class="text-left text-xs font-medium uppercase text-gray-500 dark:text-gray-400">
                  <th class="py-2 pr-3">Workload</th>
                  <th class="py-2 pr-3">Primary</th>
                  <th class="py-2 pr-3">Spot</th>
                  <th class="py-2 pr-3">Savings</th>
                  <th class="py-2">Triggered</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-gray-200 dark:divide-gray-700">
                {#each spotPlacements as sp (sp.id)}
                  <tr>
                    <td class="py-2 pr-3 font-medium text-gray-900 dark:text-white">{sp.workload_name}</td>
                    <td class="py-2 pr-3 text-gray-600 dark:text-gray-300">{sp.primary_provider}/{sp.primary_region} ({formatCents(sp.on_demand_cents_per_hour)}/hr)</td>
                    <td class="py-2 pr-3 text-gray-600 dark:text-gray-300">{sp.spot_provider}/{sp.spot_region} ({formatCents(sp.spot_cents_per_hour)}/hr)</td>
                    <td class="py-2 pr-3 font-mono text-emerald-600 dark:text-emerald-400">{sp.arbitrage_savings_pct.toFixed(1)}%</td>
                    <td class="py-2 text-xs">{sp.arbitrage_triggered ? 'Yes' : 'No'}</td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        {/if}
      </section>

      <!-- Rightsizing Advice -->
      <section class="rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800">
        <h2 class="mb-3 text-base font-semibold text-gray-900 dark:text-white">Rightsizing Recommendations</h2>
        <form onsubmit={handleGenerateRightsizing} class="grid grid-cols-1 gap-3 md:grid-cols-3">
          <div>
            <label for="rs-workload" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Rightsizing Workload</label>
            <input id="rs-workload" bind:value={rsWorkload} required placeholder="api-gateway" class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
          </div>
          <div>
            <label for="rs-current" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Current Instance</label>
            <input id="rs-current" bind:value={rsCurrentType} required class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
          </div>
          <div>
            <label for="rs-recommended" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Recommended Instance</label>
            <input id="rs-recommended" bind:value={rsRecommendedType} class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
          </div>
          <div>
            <label for="rs-cpu" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">CPU Util %</label>
            <input id="rs-cpu" type="number" min="0" max="100" bind:value={rsCpuPct} required class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
          </div>
          <div>
            <label for="rs-mem" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Memory Util %</label>
            <input id="rs-mem" type="number" min="0" max="100" bind:value={rsMemPct} required class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
          </div>
          <div class="flex items-end gap-2">
            <div class="flex-1">
              <label for="rs-monthly-cents" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Monthly Cost (cents)</label>
              <input id="rs-monthly-cents" type="number" min="0" bind:value={rsCurrentMonthlyCents} required class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
            </div>
            <button type="submit" disabled={busy} class="rounded bg-indigo-600 px-3 py-1.5 text-sm font-medium text-white hover:bg-indigo-500 disabled:opacity-50">
              Generate Advice
            </button>
          </div>
        </form>

        <div class="mt-4 overflow-x-auto">
          <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-700">
            <thead>
              <tr class="text-left text-xs font-medium uppercase text-gray-500 dark:text-gray-400">
                <th class="py-2 pr-3">Workload</th>
                <th class="py-2 pr-3">Shape Change</th>
                <th class="py-2 pr-3">CPU / Mem</th>
                <th class="py-2 pr-3">Kind</th>
                <th class="py-2">Est. Savings/mo</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-gray-200 dark:divide-gray-700">
              {#if rightsizing.length === 0}
                <tr>
                  <td colspan="5" class="py-4 text-center text-gray-500 dark:text-gray-400">No rightsizing recommendations yet.</td>
                </tr>
              {:else}
                {#each rightsizing as r (r.id)}
                  <tr>
                    <td class="py-2 pr-3 font-medium text-gray-900 dark:text-white">{r.workload_name}</td>
                    <td class="py-2 pr-3 text-gray-600 dark:text-gray-300">{r.current_instance_type} → {r.recommended_instance_type}</td>
                    <td class="py-2 pr-3 text-gray-600 dark:text-gray-300">{r.cpu_utilization_pct}% / {r.memory_utilization_pct}%</td>
                    <td class="py-2 pr-3 text-gray-600 dark:text-gray-300">{r.recommendation_kind}</td>
                    <td class="py-2 font-mono text-emerald-600 dark:text-emerald-400">{formatCents(r.estimated_monthly_savings_cents)}</td>
                  </tr>
                {/each}
              {/if}
            </tbody>
          </table>
        </div>
      </section>
    </div>
  {:else if activeTab === 'aiops'}
    <div class="space-y-6">
      <!-- Anomaly Detection -->
      <section class="rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800">
        <h2 class="mb-3 text-base font-semibold text-gray-900 dark:text-white">Anomaly Detection</h2>
        <form onsubmit={handleRecordAnomaly} class="grid grid-cols-1 gap-3 md:grid-cols-5">
          <div>
            <label for="anom-target" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Target ID</label>
            <input id="anom-target" bind:value={anomalyTarget} required placeholder="node-gpu-04" class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
          </div>
          <div>
            <label for="anom-metric" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Metric Name</label>
            <input id="anom-metric" bind:value={anomalyMetric} required class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
          </div>
          <div>
            <label for="anom-mean" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Baseline Mean</label>
            <input id="anom-mean" type="number" step="any" bind:value={anomalyMean} required class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
          </div>
          <div>
            <label for="anom-stddev" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Baseline Stddev</label>
            <input id="anom-stddev" type="number" step="any" bind:value={anomalyStddev} required class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
          </div>
          <div class="flex items-end gap-2">
            <div class="flex-1">
              <label for="anom-observed" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Observed</label>
              <input id="anom-observed" type="number" step="any" bind:value={anomalyObserved} required class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
            </div>
            <button type="submit" disabled={busy} class="rounded bg-indigo-600 px-3 py-1.5 text-sm font-medium text-white hover:bg-indigo-500 disabled:opacity-50">
              Detect
            </button>
          </div>
        </form>

        <div class="mt-4 overflow-x-auto">
          <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-700">
            <thead>
              <tr class="text-left text-xs font-medium uppercase text-gray-500 dark:text-gray-400">
                <th class="py-2 pr-3">Target</th>
                <th class="py-2 pr-3">Metric</th>
                <th class="py-2 pr-3">Observed</th>
                <th class="py-2 pr-3">Z-Score</th>
                <th class="py-2">Severity</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-gray-200 dark:divide-gray-700">
              {#if anomalies.length === 0}
                <tr>
                  <td colspan="5" class="py-4 text-center text-gray-500 dark:text-gray-400">No anomaly observations recorded.</td>
                </tr>
              {:else}
                {#each anomalies as a (a.id)}
                  <tr>
                    <td class="py-2 pr-3 font-medium text-gray-900 dark:text-white">{a.target_id}</td>
                    <td class="py-2 pr-3 text-gray-600 dark:text-gray-300">{a.metric_name}</td>
                    <td class="py-2 pr-3 font-mono text-gray-900 dark:text-white">{a.observed_value}</td>
                    <td class="py-2 pr-3 font-mono text-gray-600 dark:text-gray-300">{a.z_score.toFixed(2)}</td>
                    <td class="py-2">
                      <span class="rounded px-2 py-0.5 text-xs font-medium {a.is_anomalous ? 'bg-red-100 text-red-800 dark:bg-red-900/60 dark:text-red-200' : 'bg-gray-100 text-gray-700 dark:bg-gray-700 dark:text-gray-200'}">
                        {a.severity}
                      </span>
                    </td>
                  </tr>
                {/each}
              {/if}
            </tbody>
          </table>
        </div>
      </section>

      <!-- Capacity Forecast & Self-Heal -->
      <div class="grid grid-cols-1 gap-6 lg:grid-cols-2">
        <section class="rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800">
          <h2 class="mb-3 text-base font-semibold text-gray-900 dark:text-white">Capacity Exhaustion Forecast</h2>
          <form onsubmit={handleForecastCapacity} class="grid grid-cols-1 gap-3 sm:grid-cols-2">
            <div>
              <label for="fc-target" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Forecast Target</label>
              <input id="fc-target" bind:value={forecastTarget} required placeholder="cluster-a" class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
            </div>
            <div>
              <label for="fc-kind" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Resource Kind</label>
              <input id="fc-kind" bind:value={forecastKind} required class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
            </div>
            <div>
              <label for="fc-util" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Current Util %</label>
              <input id="fc-util" type="number" step="any" bind:value={forecastUtilPct} required class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
            </div>
            <div>
              <label for="fc-growth" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Growth %/hr</label>
              <input id="fc-growth" type="number" step="any" bind:value={forecastGrowthRate} required class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
            </div>
            <div>
              <label for="fc-threshold" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Threshold %</label>
              <input id="fc-threshold" type="number" step="any" bind:value={forecastThresholdPct} class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
            </div>
            <div class="flex items-end">
              <button type="submit" disabled={busy} class="w-full rounded bg-indigo-600 px-3 py-1.5 text-sm font-medium text-white hover:bg-indigo-500 disabled:opacity-50">
                Forecast Capacity
              </button>
            </div>
          </form>

          {#if forecasts.length > 0}
            <ul class="mt-4 space-y-2 text-sm">
              {#each forecasts as f (f.id)}
                <li class="rounded border border-gray-200 p-2.5 dark:border-gray-700">
                  <div class="flex items-center justify-between font-medium text-gray-900 dark:text-white">
                    <span>{f.target_id} ({f.resource_kind})</span>
                    <span class={f.exhaustion_imminent ? 'text-red-500' : 'text-emerald-500'}>
                      {f.hours_to_exhaustion !== null ? `${f.hours_to_exhaustion.toFixed(1)}h left` : 'Stable'}
                    </span>
                  </div>
                </li>
              {/each}
            </ul>
          {/if}
        </section>

        <section class="rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800">
          <h2 class="mb-3 text-base font-semibold text-gray-900 dark:text-white">Self-Healing Execution</h2>
          <form onsubmit={handleExecuteSelfHeal} class="grid grid-cols-1 gap-3">
            <div>
              <label for="heal-target" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Heal Target ID</label>
              <input id="heal-target" bind:value={healTarget} required placeholder="node-gpu-04" class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
            </div>
            <div>
              <label for="heal-playbook" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Playbook</label>
              <input id="heal-playbook" bind:value={healPlaybook} required class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
            </div>
            <div class="flex items-end gap-2">
              <div class="flex-1">
                <label for="heal-cooldown" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Cooldown (sec)</label>
                <input id="heal-cooldown" type="number" min="0" bind:value={healCooldown} class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
              </div>
              <button type="submit" disabled={busy} class="rounded bg-indigo-600 px-3 py-1.5 text-sm font-medium text-white hover:bg-indigo-500 disabled:opacity-50">
                Execute Self-Heal
              </button>
            </div>
          </form>

          {#if selfHeals.length > 0}
            <ul class="mt-4 space-y-2 text-sm">
              {#each selfHeals as sh (sh.id)}
                <li class="rounded border border-gray-200 p-2.5 dark:border-gray-700">
                  <div class="flex items-center justify-between font-medium text-gray-900 dark:text-white">
                    <span>{sh.target_id} · {sh.playbook}</span>
                    <span class={sh.executed ? 'text-emerald-500' : 'text-amber-500'}>
                      {sh.executed ? 'Executed' : 'Guardrailed'}
                    </span>
                  </div>
                  {#if sh.guardrail_reason}
                    <div class="mt-1 text-xs text-gray-500 dark:text-gray-400">{sh.guardrail_reason}</div>
                  {/if}
                </li>
              {/each}
            </ul>
          {/if}
        </section>
      </div>
    </div>
  {:else if activeTab === 'carbon'}
    <div class="space-y-6">
      <section class="rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800">
        <h2 class="mb-3 text-base font-semibold text-gray-900 dark:text-white">Grid Carbon Telemetry</h2>
        <form onsubmit={handleRecordCarbon} class="grid grid-cols-1 gap-3 md:grid-cols-4">
          <div>
            <label for="carbon-region" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Region</label>
            <input id="carbon-region" bind:value={carbonRegion} required class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
          </div>
          <div>
            <label for="carbon-intensity" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">gCO2 / kWh</label>
            <input id="carbon-intensity" type="number" step="any" bind:value={carbonIntensity} required class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
          </div>
          <div>
            <label for="carbon-renewable" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Renewable %</label>
            <input id="carbon-renewable" type="number" min="0" max="100" step="any" bind:value={carbonRenewablePct} required class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
          </div>
          <div class="flex items-end gap-2">
            <div class="flex-1">
              <label for="carbon-window" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Green Window</label>
              <input id="carbon-window" bind:value={carbonWindowAt} placeholder="optional ISO" class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
            </div>
            <button type="submit" disabled={busy} class="rounded bg-indigo-600 px-3 py-1.5 text-sm font-medium text-white hover:bg-indigo-500 disabled:opacity-50">
              Record Telemetry
            </button>
          </div>
        </form>

        <div class="mt-4 overflow-x-auto">
          <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-700">
            <thead>
              <tr class="text-left text-xs font-medium uppercase text-gray-500 dark:text-gray-400">
                <th class="py-2 pr-3">Region</th>
                <th class="py-2 pr-3">gCO2 / kWh</th>
                <th class="py-2 pr-3">Renewable %</th>
                <th class="py-2">Green Window</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-gray-200 dark:divide-gray-700">
              {#if carbonTelemetry.length === 0}
                <tr>
                  <td colspan="4" class="py-4 text-center text-gray-500 dark:text-gray-400">No carbon telemetry recorded.</td>
                </tr>
              {:else}
                {#each carbonTelemetry as ct (ct.id)}
                  <tr>
                    <td class="py-2 pr-3 font-medium text-gray-900 dark:text-white">{ct.region}</td>
                    <td class="py-2 pr-3 font-mono text-gray-900 dark:text-white">{ct.gco2_per_kwh}</td>
                    <td class="py-2 pr-3 text-emerald-600 dark:text-emerald-400">{ct.renewable_pct}%</td>
                    <td class="py-2 text-xs text-gray-500 dark:text-gray-400">{ct.green_window_available_at ?? 'Now'}</td>
                  </tr>
                {/each}
              {/if}
            </tbody>
          </table>
        </div>
      </section>

      <section class="rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800">
        <h2 class="mb-3 text-base font-semibold text-gray-900 dark:text-white">Carbon-Aware Workload Placement</h2>
        <form onsubmit={handleScheduleCarbon} class="grid grid-cols-1 gap-3 md:grid-cols-4">
          <div>
            <label for="sched-workload" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Carbon Workload</label>
            <input id="sched-workload" bind:value={schedWorkload} required placeholder="nightly-embeddings" class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
          </div>
          <div>
            <label for="sched-max-gco2" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Max gCO2 / kWh</label>
            <input id="sched-max-gco2" type="number" step="any" bind:value={schedMaxIntensity} required class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
          </div>
          <div class="flex items-center gap-2 pt-5">
            <input id="sched-deferrable" type="checkbox" bind:checked={schedDeferrable} class="h-4 w-4 rounded border-gray-300" />
            <label for="sched-deferrable" class="text-sm text-gray-700 dark:text-gray-300">Deferrable</label>
          </div>
          <div class="flex items-end">
            <button type="submit" disabled={busy} class="w-full rounded bg-indigo-600 px-3 py-1.5 text-sm font-medium text-white hover:bg-indigo-500 disabled:opacity-50">
              Schedule Green Workload
            </button>
          </div>
        </form>

        {#if placementDecisions.length > 0}
          <div class="mt-4 overflow-x-auto">
            <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-700">
              <thead>
                <tr class="text-left text-xs font-medium uppercase text-gray-500 dark:text-gray-400">
                  <th class="py-2 pr-3">Workload</th>
                  <th class="py-2 pr-3">Selected Region</th>
                  <th class="py-2 pr-3">Intensity</th>
                  <th class="py-2 pr-3">Deferred</th>
                  <th class="py-2">Scheduled For</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-gray-200 dark:divide-gray-700">
                {#each placementDecisions as d (d.id)}
                  <tr>
                    <td class="py-2 pr-3 font-medium text-gray-900 dark:text-white">{d.workload_name}</td>
                    <td class="py-2 pr-3 text-gray-600 dark:text-gray-300">{d.selected_region}</td>
                    <td class="py-2 pr-3 font-mono text-gray-900 dark:text-white">{d.gco2_per_kwh} gCO2/kWh</td>
                    <td class="py-2 pr-3 text-xs">{d.deferred ? 'Yes' : 'No'}</td>
                    <td class="py-2 text-xs text-gray-500 dark:text-gray-400">{d.scheduled_for}</td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        {/if}
      </section>
    </div>
  {:else if activeTab === 'marketplace'}
    <div class="space-y-6">
      <section class="rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800">
        <h2 class="mb-3 text-base font-semibold text-gray-900 dark:text-white">Publish GPU Capacity Listing</h2>
        <form onsubmit={handlePublishListing} class="grid grid-cols-1 gap-3 md:grid-cols-5">
          <div>
            <label for="mkt-node" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Node ID</label>
            <input id="mkt-node" bind:value={marketNodeId} required placeholder="gpu-node-09" class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
          </div>
          <div>
            <label for="mkt-gpu" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">GPU Model</label>
            <input id="mkt-gpu" bind:value={marketGpuModel} required class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
          </div>
          <div>
            <label for="mkt-units" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Total Units</label>
            <input id="mkt-units" type="number" min="1" bind:value={marketTotalUnits} required class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
          </div>
          <div>
            <label for="mkt-price" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Price (cents/unit-hr)</label>
            <input id="mkt-price" type="number" min="1" bind:value={marketPriceCents} required class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
          </div>
          <div class="flex items-end gap-2">
            <div class="flex-1">
              <label for="mkt-region" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Region</label>
              <input id="mkt-region" bind:value={marketRegion} required class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
            </div>
            <button type="submit" disabled={busy} class="rounded bg-indigo-600 px-3 py-1.5 text-sm font-medium text-white hover:bg-indigo-500 disabled:opacity-50">
              Publish Listing
            </button>
          </div>
        </form>

        <div class="mt-4 overflow-x-auto">
          <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-700">
            <thead>
              <tr class="text-left text-xs font-medium uppercase text-gray-500 dark:text-gray-400">
                <th class="py-2 pr-3">ID</th>
                <th class="py-2 pr-3">Node / GPU</th>
                <th class="py-2 pr-3">Available</th>
                <th class="py-2 pr-3">Price</th>
                <th class="py-2 pr-3">Region</th>
                <th class="py-2">Status</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-gray-200 dark:divide-gray-700">
              {#if capacityListings.length === 0}
                <tr>
                  <td colspan="6" class="py-4 text-center text-gray-500 dark:text-gray-400">No capacity listings published.</td>
                </tr>
              {:else}
                {#each capacityListings as l (l.id)}
                  <tr>
                    <td class="py-2 pr-3 font-mono text-xs text-gray-500 dark:text-gray-400">{l.id}</td>
                    <td class="py-2 pr-3 font-medium text-gray-900 dark:text-white">{l.node_id} · {l.gpu_model}</td>
                    <td class="py-2 pr-3 text-gray-600 dark:text-gray-300">{l.available_units} / {l.total_units}</td>
                    <td class="py-2 pr-3 font-mono text-gray-900 dark:text-white">{formatCents(l.price_cents_per_unit_hour)}/hr</td>
                    <td class="py-2 pr-3 text-gray-600 dark:text-gray-300">{l.region}</td>
                    <td class="py-2 text-xs">{l.status}</td>
                  </tr>
                {/each}
              {/if}
            </tbody>
          </table>
        </div>
      </section>

      <section class="rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800">
        <h2 class="mb-3 text-base font-semibold text-gray-900 dark:text-white">Submit Capacity Reservation Bid</h2>
        <form onsubmit={handleSubmitBid} class="grid grid-cols-1 gap-3 md:grid-cols-4">
          <div>
            <label for="bid-listing" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Listing ID</label>
            <input id="bid-listing" bind:value={bidListingId} required placeholder="listing-1" class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
          </div>
          <div>
            <label for="bid-units" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Requested Units</label>
            <input id="bid-units" type="number" min="1" bind:value={bidUnits} required class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
          </div>
          <div>
            <label for="bid-max-price" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Max Price (cents/unit-hr)</label>
            <input id="bid-max-price" type="number" min="1" bind:value={bidMaxPriceCents} required class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
          </div>
          <div class="flex items-end">
            <button type="submit" disabled={busy} class="w-full rounded bg-indigo-600 px-3 py-1.5 text-sm font-medium text-white hover:bg-indigo-500 disabled:opacity-50">
              Submit Bid
            </button>
          </div>
        </form>

        {#if capacityBids.length > 0}
          <div class="mt-4 overflow-x-auto">
            <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-700">
              <thead>
                <tr class="text-left text-xs font-medium uppercase text-gray-500 dark:text-gray-400">
                  <th class="py-2 pr-3">Bid ID</th>
                  <th class="py-2 pr-3">Listing</th>
                  <th class="py-2 pr-3">Units</th>
                  <th class="py-2 pr-3">Total Cost/hr</th>
                  <th class="py-2">Status</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-gray-200 dark:divide-gray-700">
                {#each capacityBids as b (b.id)}
                  <tr>
                    <td class="py-2 pr-3 font-mono text-xs text-gray-500 dark:text-gray-400">{b.id}</td>
                    <td class="py-2 pr-3 text-gray-600 dark:text-gray-300">{b.listing_id}</td>
                    <td class="py-2 pr-3 text-gray-900 dark:text-white">{b.requested_units}</td>
                    <td class="py-2 pr-3 font-mono text-gray-900 dark:text-white">{formatCents(b.total_cost_cents_per_hour)}</td>
                    <td class="py-2 text-xs">{b.status}</td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        {/if}
      </section>
    </div>
  {:else if activeTab === 'billing'}
    <div class="space-y-6">
      <section class="rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800">
        <h2 class="mb-3 text-base font-semibold text-gray-900 dark:text-white">Create Billing Commitment</h2>
        <form onsubmit={handleCreateCommitment} class="grid grid-cols-1 gap-3 md:grid-cols-4">
          <div>
            <label for="commit-plan" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Plan Name</label>
            <input id="commit-plan" bind:value={commitPlanName} required placeholder="enterprise-annual" class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
          </div>
          <div>
            <label for="commit-cents" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Committed (cents)</label>
            <input id="commit-cents" type="number" min="1" bind:value={commitCents} required class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
          </div>
          <div>
            <label for="commit-discount" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Tier Discount %</label>
            <input id="commit-discount" type="number" min="0" max="100" step="any" bind:value={commitDiscountPct} class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
          </div>
          <div class="flex items-end">
            <button type="submit" disabled={busy} class="w-full rounded bg-indigo-600 px-3 py-1.5 text-sm font-medium text-white hover:bg-indigo-500 disabled:opacity-50">
              Create Commitment
            </button>
          </div>
        </form>

        {#if commitments.length > 0}
          <div class="mt-4 overflow-x-auto">
            <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-700">
              <thead>
                <tr class="text-left text-xs font-medium uppercase text-gray-500 dark:text-gray-400">
                  <th class="py-2 pr-3">Plan</th>
                  <th class="py-2 pr-3">Committed</th>
                  <th class="py-2 pr-3">Remaining</th>
                  <th class="py-2">Discount %</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-gray-200 dark:divide-gray-700">
                {#each commitments as cm (cm.id)}
                  <tr>
                    <td class="py-2 pr-3 font-medium text-gray-900 dark:text-white">{cm.plan_name}</td>
                    <td class="py-2 pr-3 font-mono text-gray-900 dark:text-white">{formatCents(cm.committed_cents)}</td>
                    <td class="py-2 pr-3 font-mono text-emerald-600 dark:text-emerald-400">{formatCents(cm.remaining_cents)}</td>
                    <td class="py-2 text-gray-600 dark:text-gray-300">{cm.tier_discount_pct}%</td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        {/if}
      </section>

      <section class="rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800">
        <h2 class="mb-3 text-base font-semibold text-gray-900 dark:text-white">Rate Usage &amp; Invoices</h2>
        <form onsubmit={handleRateUsage} class="grid grid-cols-1 gap-3 md:grid-cols-5">
          <div>
            <label for="rate-commitment" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Commitment ID</label>
            <input id="rate-commitment" bind:value={rateCommitmentId} placeholder="optional" class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
          </div>
          <div>
            <label for="rate-metric" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Metric Kind</label>
            <select id="rate-metric" bind:value={rateMetricKind} class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white">
              {#each metricKinds as kind (kind)}
                <option value={kind}>{kind}</option>
              {/each}
            </select>
          </div>
          <div>
            <label for="rate-qty" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Quantity</label>
            <input id="rate-qty" type="number" min="1" bind:value={rateQuantity} required class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
          </div>
          <div>
            <label for="rate-unit-price" class="mb-1 block text-xs font-medium text-gray-700 dark:text-gray-300">Unit Price (cents)</label>
            <input id="rate-unit-price" type="number" min="0" bind:value={rateUnitPriceCents} class="w-full rounded border border-gray-300 px-2.5 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
          </div>
          <div class="flex items-end">
            <button type="submit" disabled={busy} class="w-full rounded bg-indigo-600 px-3 py-1.5 text-sm font-medium text-white hover:bg-indigo-500 disabled:opacity-50">
              Rate Usage
            </button>
          </div>
        </form>

        <div class="mt-4 overflow-x-auto">
          <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-700">
            <thead>
              <tr class="text-left text-xs font-medium uppercase text-gray-500 dark:text-gray-400">
                <th class="py-2 pr-3">Invoice</th>
                <th class="py-2 pr-3">Metric</th>
                <th class="py-2 pr-3">Quantity</th>
                <th class="py-2 pr-3">Gross / Net</th>
                <th class="py-2">Payable</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-gray-200 dark:divide-gray-700">
              {#if invoices.length === 0}
                <tr>
                  <td colspan="5" class="py-4 text-center text-gray-500 dark:text-gray-400">No usage rating invoices yet.</td>
                </tr>
              {:else}
                {#each invoices as inv (inv.id)}
                  <tr>
                    <td class="py-2 pr-3 font-mono text-xs text-gray-500 dark:text-gray-400">{inv.id}</td>
                    <td class="py-2 pr-3 font-medium text-gray-900 dark:text-white">{inv.metric_kind}</td>
                    <td class="py-2 pr-3 text-gray-600 dark:text-gray-300">{inv.quantity}</td>
                    <td class="py-2 pr-3 font-mono text-gray-600 dark:text-gray-300">{formatCents(inv.gross_cents)} / {formatCents(inv.net_cents)}</td>
                    <td class="py-2 font-mono text-gray-900 dark:text-white">{formatCents(inv.payable_cents)}</td>
                  </tr>
                {/each}
              {/if}
            </tbody>
          </table>
        </div>
      </section>
    </div>
  {/if}
</div>

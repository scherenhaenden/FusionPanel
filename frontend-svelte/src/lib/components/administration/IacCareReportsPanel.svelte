<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from '$lib/api';
  import { extractErrorMessage } from '$lib/utils/error';
  import type {
    CarePlanRecord,
    IacExportResponse,
    IacPlanResponse,
    MonthlyClientReportRecord,
  } from '$lib/types/admin_ext';

  let iacExport = $state<IacExportResponse | null>(null);
  let iacPlan = $state<IacPlanResponse | null>(null);
  let carePlans = $state<CarePlanRecord[]>([]);
  let reports = $state<MonthlyClientReportRecord[]>([]);

  let cpName = $state('');
  let cpClient = $state('');
  let repClient = $state('');
  let repMonth = $state('2026-12');
  let err = $state<string | null>(null);

  async function load() {
    try {
      const [cpList, repList] = await Promise.all([api.listCarePlans(), api.listMonthlyReports()]);
      carePlans = cpList;
      reports = repList;
    } catch (e) {
      err = extractErrorMessage(e, 'Failed to load care plans and reports.');
    }
  }

  onMount(() => {
    void load();
  });

  async function handleExportIac() {
    err = null;
    try {
      iacExport = await api.exportIac('hcl');
    } catch (e) {
      err = extractErrorMessage(e, 'Failed to export IaC.');
    }
  }

  async function handlePlanIac() {
    if (!iacExport) return;
    err = null;
    try {
      iacPlan = await api.planIac('hcl', iacExport.hcl);
    } catch (e) {
      err = extractErrorMessage(e, 'IaC plan failed.');
    }
  }

  async function handleCreateCarePlan(e: SubmitEvent) {
    e.preventDefault();
    if (!cpName.trim() || !cpClient.trim()) return;
    err = null;
    try {
      await api.createCarePlan({
        name: cpName.trim(),
        tier: 'growth',
        sla_uptime_pct: 99.95,
        backup_frequency: 'daily',
        security_scan_cadence: 'weekly',
        monthly_hours: 4,
        client_name: cpClient.trim(),
      });
      cpName = '';
      cpClient = '';
      await load();
    } catch (e) {
      err = extractErrorMessage(e, 'Failed to create care plan.');
    }
  }

  async function handleGenerateReport(e: SubmitEvent) {
    e.preventDefault();
    if (!repClient.trim()) return;
    err = null;
    try {
      await api.generateMonthlyReport({
        client_name: repClient.trim(),
        period_month: repMonth.trim(),
        care_plan_id: carePlans[0]?.id ?? null,
      });
      repClient = '';
      await load();
    } catch (e) {
      err = extractErrorMessage(e, 'Failed to generate report.');
    }
  }
</script>

<div class="space-y-6">
  {#if err}
    <div class="text-sm text-red-600 dark:text-red-400">{err}</div>
  {/if}

  <section class="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h2 class="text-lg font-semibold text-gray-900 dark:text-white">
        Infrastructure as Code (Terraform / HCL)
      </h2>
      <div class="flex gap-2">
        <button
          type="button"
          onclick={() => void handleExportIac()}
          class="px-3 py-1.5 text-sm rounded bg-blue-600 text-white hover:bg-blue-700"
        >
          Export HCL
        </button>
        {#if iacExport}
          <button
            type="button"
            onclick={() => void handlePlanIac()}
            class="px-3 py-1.5 text-sm rounded bg-emerald-600 text-white hover:bg-emerald-700"
          >
            Dry-Run Plan
          </button>
        {/if}
      </div>
    </div>
    {#if iacPlan}
      <div class="text-xs text-emerald-600 dark:text-emerald-400">{iacPlan.summary}</div>
    {/if}
    {#if iacExport}
      <pre class="p-2.5 rounded bg-gray-50 dark:bg-gray-900 text-xs font-mono overflow-x-auto text-gray-800 dark:text-gray-200">{iacExport.hcl}</pre>
    {/if}
  </section>

  <section class="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
    <h2 class="text-lg font-semibold text-gray-900 dark:text-white">Care Plans &amp; Client Reports</h2>
    <form onsubmit={handleCreateCarePlan} class="grid grid-cols-1 md:grid-cols-3 gap-2">
      <input
        type="text"
        placeholder="Care Plan Name"
        bind:value={cpName}
        class="px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      />
      <input
        type="text"
        placeholder="Client Name"
        bind:value={cpClient}
        class="px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      />
      <button type="submit" class="px-3 py-1.5 text-sm font-medium rounded brand-button text-white">
        Create Care Plan
      </button>
    </form>

    <form onsubmit={handleGenerateReport} class="grid grid-cols-1 md:grid-cols-3 gap-2">
      <input
        type="text"
        placeholder="Report Client Name"
        bind:value={repClient}
        class="px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      />
      <input
        type="text"
        placeholder="2026-12"
        bind:value={repMonth}
        class="px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      />
      <button type="submit" class="px-3 py-1.5 text-sm font-medium rounded bg-indigo-600 text-white hover:bg-indigo-700">
        Generate Monthly Report
      </button>
    </form>

    <div class="space-y-1.5 text-xs text-gray-600 dark:text-gray-300">
      <div>Active Care Plans: {carePlans.length}</div>
      {#each reports as rep (rep.id)}
        <div class="p-2 rounded border border-gray-200 dark:border-gray-700">
          <span class="font-semibold">{rep.client_name}</span> ({rep.period_month}) — {rep.summary}
        </div>
      {/each}
    </div>
  </section>
</div>

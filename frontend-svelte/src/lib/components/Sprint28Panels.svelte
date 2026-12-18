<script lang="ts">
  import { onMount } from 'svelte';
  import { applyBrand } from '$lib/branding';
  import { t } from '$lib/localization';
  import { api } from '$lib/api';
  import type {
    CarePlanRecord,
    IacExportResponse,
    IacPlanResponse,
    MonthlyClientReportRecord,
    OsUpdateJobRecord,
    OsUpdatePackageRecord,
    ResellerRecord,
    SshCommandAuditRecord,
    SystemdServiceRecord,
    WebSshSessionRecord,
    WhiteLabelProfile,
  } from '$lib/types/admin_ext';

  interface Props {
    panel?: 'resellers' | 'ssh' | 'iac' | 'all';
  }

  let { panel = 'all' }: Props = $props();

  // ResellersWhiteLabelPanel state
  let resellers = $state<ResellerRecord[]>([]);
  let resellerName = $state('');
  let resellerEmail = $state('');
  let parentId = $state('');
  let maxSites = $state(25);
  let profile = $state<WhiteLabelProfile | null>(null);
  let brandName = $state('FusionPanel');
  let primaryColor = $state('#2563eb');
  let customDomain = $state('');
  let resellerNotice = $state<string | null>(null);
  let resellerErr = $state<string | null>(null);

  async function loadResellers() {
    try {
      const [resList, wl] = await Promise.all([api.listResellers(), api.getWhiteLabelProfile()]);
      resellers = resList;
      profile = wl;
      brandName = wl.brand_name;
      primaryColor = wl.primary_color;
      customDomain = wl.custom_domain ?? '';
    } catch (e) {
      resellerErr = e instanceof Error ? e.message : 'Failed to load reseller & branding settings.';
    }
  }

  async function handleCreateReseller(e: SubmitEvent) {
    e.preventDefault();
    if (!resellerName.trim() || !resellerEmail.trim()) return;
    resellerErr = null;
    resellerNotice = null;
    try {
      await api.createReseller({
        name: resellerName.trim(),
        contact_email: resellerEmail.trim(),
        parent_reseller_id: parentId || null,
        max_sites: Number(maxSites) || 1,
        max_databases: Number(maxSites) || 1,
        disk_gb: 100,
        bandwidth_gb: 1000,
      });
      resellerName = '';
      resellerEmail = '';
      parentId = '';
      resellerNotice = 'Reseller account created.';
      await loadResellers();
    } catch (e) {
      resellerErr = e instanceof Error ? e.message : 'Failed to create reseller.';
    }
  }

  async function handleDeleteReseller(id: string) {
    resellerErr = null;
    try {
      await api.deleteReseller(id);
      await loadResellers();
    } catch (e) {
      resellerErr = e instanceof Error ? e.message : 'Failed to delete reseller.';
    }
  }

  async function handleSaveWhiteLabel(e: SubmitEvent) {
    e.preventDefault();
    resellerErr = null;
    resellerNotice = null;
    try {
      const updated = await api.updateWhiteLabelProfile({
        brand_name: brandName.trim(),
        primary_color: primaryColor.trim(),
        custom_domain: customDomain.trim() || null,
      });
      profile = updated;
      applyBrand(updated);
      resellerNotice = 'White-label branding saved.';
    } catch (e) {
      resellerErr = e instanceof Error ? e.message : 'Failed to update white-label branding.';
    }
  }

  // WebSshSystemdPanel state
  let sessions = $state<WebSshSessionRecord[]>([]);
  let selectedSessionId = $state('');
  let targetHost = $state('node-1.internal');
  let targetUser = $state('deploy');
  let command = $state('uptime');
  let output = $state('');
  let audit = $state<SshCommandAuditRecord[]>([]);
  let services = $state<SystemdServiceRecord[]>([]);
  let packages = $state<OsUpdatePackageRecord[]>([]);
  let osJobs = $state<OsUpdateJobRecord[]>([]);
  let sshErr = $state<string | null>(null);

  async function loadHostOps() {
    try {
      const [sessList, svcData, osData] = await Promise.all([
        api.listSshSessions(),
        api.listSystemdServices(),
        api.listOsUpdates(),
      ]);
      sessions = sessList;
      if (!selectedSessionId && sessList.length > 0) {
        selectedSessionId = sessList[0].id;
      }
      services = svcData.services;
      packages = osData.packages;
      osJobs = osData.jobs;
    } catch (e) {
      sshErr = e instanceof Error ? e.message : 'Failed to load host operations.';
    }
  }

  async function handleOpenSession(e: SubmitEvent) {
    e.preventDefault();
    sshErr = null;
    try {
      const s = await api.createSshSession({ target_host: targetHost, target_user: targetUser });
      selectedSessionId = s.id;
      await loadHostOps();
    } catch (e) {
      sshErr = e instanceof Error ? e.message : 'Failed to open SSH session.';
    }
  }

  async function handleExec(e: SubmitEvent) {
    e.preventDefault();
    if (!selectedSessionId) return;
    sshErr = null;
    try {
      const res = await api.execSshCommand(selectedSessionId, command);
      output = res.output;
      audit = await api.listSshAudit(selectedSessionId);
    } catch (e) {
      sshErr = e instanceof Error ? e.message : 'Command blocked.';
    }
  }

  async function handleServiceAction(unit: string, action: 'start' | 'stop' | 'restart' | 'reload') {
    sshErr = null;
    try {
      await api.runSystemdAction(unit, action);
      const svcData = await api.listSystemdServices();
      services = svcData.services;
    } catch (e) {
      sshErr = e instanceof Error ? e.message : 'Service action failed.';
    }
  }

  async function handleOsUpdate(mode: 'dry_run' | 'apply') {
    sshErr = null;
    try {
      const res = await api.runOsUpdates(mode, true);
      packages = res.packages;
      osJobs = [res.job, ...osJobs];
    } catch (e) {
      sshErr = e instanceof Error ? e.message : 'OS update run failed.';
    }
  }

  // IacCareReportsPanel state
  let iacExport = $state<IacExportResponse | null>(null);
  let iacPlan = $state<IacPlanResponse | null>(null);
  let carePlans = $state<CarePlanRecord[]>([]);
  let reports = $state<MonthlyClientReportRecord[]>([]);
  let cpName = $state('');
  let cpClient = $state('');
  let repClient = $state('');
  let repMonth = $state('2026-12');
  let iacErr = $state<string | null>(null);

  async function loadIacCare() {
    try {
      const [cpList, repList] = await Promise.all([api.listCarePlans(), api.listMonthlyReports()]);
      carePlans = cpList;
      reports = repList;
    } catch (e) {
      iacErr = e instanceof Error ? e.message : 'Failed to load care plans and reports.';
    }
  }

  async function handleExportIac() {
    iacErr = null;
    try {
      iacExport = await api.exportIac('hcl');
    } catch (e) {
      iacErr = e instanceof Error ? e.message : 'Failed to export IaC.';
    }
  }

  async function handlePlanIac() {
    if (!iacExport) return;
    iacErr = null;
    try {
      iacPlan = await api.planIac('hcl', iacExport.hcl);
    } catch (e) {
      iacErr = e instanceof Error ? e.message : 'IaC plan failed.';
    }
  }

  async function handleCreateCarePlan(e: SubmitEvent) {
    e.preventDefault();
    if (!cpName.trim() || !cpClient.trim()) return;
    iacErr = null;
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
      await loadIacCare();
    } catch (e) {
      iacErr = e instanceof Error ? e.message : 'Failed to create care plan.';
    }
  }

  async function handleGenerateReport(e: SubmitEvent) {
    e.preventDefault();
    if (!repClient.trim()) return;
    iacErr = null;
    try {
      await api.generateMonthlyReport({
        client_name: repClient.trim(),
        period_month: repMonth.trim(),
        care_plan_id: carePlans[0]?.id ?? null,
      });
      repClient = '';
      await loadIacCare();
    } catch (e) {
      iacErr = e instanceof Error ? e.message : 'Failed to generate report.';
    }
  }

  onMount(() => {
    if (panel === 'resellers' || panel === 'all') void loadResellers();
    if (panel === 'ssh' || panel === 'all') void loadHostOps();
    if (panel === 'iac' || panel === 'all') void loadIacCare();
  });
</script>

{#if panel === 'resellers' || panel === 'all'}
  <div class="space-y-6">
    {#if resellerErr}
      <div class="text-sm text-red-600 dark:text-red-400">{resellerErr}</div>
    {/if}
    {#if resellerNotice}
      <div class="text-sm text-emerald-600 dark:text-emerald-400">{resellerNotice}</div>
    {/if}

    <section class="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-4">
      <h2 class="text-lg font-semibold text-gray-900 dark:text-white">Reseller Hierarchy</h2>
      <form onsubmit={handleCreateReseller} class="grid grid-cols-1 md:grid-cols-5 gap-2">
        <input
          type="text"
          placeholder="Reseller Name"
          bind:value={resellerName}
          class="px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
        <input
          type="email"
          placeholder="Contact Email"
          bind:value={resellerEmail}
          class="px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
        <select
          bind:value={parentId}
          class="px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        >
          <option value="">Root Tier (Tier 1)</option>
          {#each resellers as r (r.id)}
            <option value={r.id}>
              Child of {r.name} (Tier {r.tier})
            </option>
          {/each}
        </select>
        <input
          type="number"
          min={1}
          bind:value={maxSites}
          aria-label="Max Sites"
          class="px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
        <button
          type="submit"
          class="px-3 py-1.5 text-sm font-medium rounded brand-button text-white"
        >
          Add Reseller
        </button>
      </form>

      <div class="space-y-2">
        {#each resellers as r (r.id)}
          <div class="flex items-center justify-between p-2.5 rounded border border-gray-200 dark:border-gray-700 text-sm">
            <div>
              <span class="font-medium text-gray-900 dark:text-white">{r.name}</span>{' '}
              <span class="text-xs text-gray-500 dark:text-gray-400">
                (Tier {r.tier} · {r.contact_email} · Sites {r.used_sites}/{r.max_sites})
              </span>
            </div>
            <button
              type="button"
              onclick={() => void handleDeleteReseller(r.id)}
              class="px-2.5 py-1 text-xs rounded border border-red-300 text-red-600 hover:bg-red-50 dark:border-red-800 dark:text-red-400"
            >
              {t('Delete')}
            </button>
          </div>
        {/each}
      </div>
    </section>

    <section class="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
      <h2 class="text-lg font-semibold text-gray-900 dark:text-white">White-Label Branding</h2>
      {#if profile}
        <div class="text-xs text-gray-500 dark:text-gray-400">
          Active Brand: {profile.brand_name} ({profile.primary_color})
        </div>
      {/if}
      <form onsubmit={handleSaveWhiteLabel} class="grid grid-cols-1 md:grid-cols-4 gap-2">
        <input
          type="text"
          placeholder="Brand Name"
          bind:value={brandName}
          class="px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
        <input
          type="text"
          placeholder="#2563eb"
          bind:value={primaryColor}
          class="px-3 py-1.5 text-sm font-mono rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
        <input
          type="text"
          placeholder="Custom Domain (optional)"
          bind:value={customDomain}
          class="px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
        <button
          type="submit"
          class="px-3 py-1.5 text-sm font-medium rounded brand-button text-white"
        >
          Save Branding
        </button>
      </form>
    </section>
  </div>
{/if}

{#if panel === 'ssh' || panel === 'all'}
  <div class="space-y-6">
    {#if sshErr}
      <div class="text-sm text-red-600 dark:text-red-400">{sshErr}</div>
    {/if}

    <section class="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
      <h2 class="text-lg font-semibold text-gray-900 dark:text-white">Restricted Web SSH Terminal</h2>
      <form onsubmit={handleOpenSession} class="flex flex-wrap gap-2">
        <input
          type="text"
          bind:value={targetHost}
          placeholder="Target Host"
          class="px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
        <input
          type="text"
          bind:value={targetUser}
          placeholder="Jailed User"
          class="px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
        <button
          type="submit"
          class="px-3 py-1.5 text-sm font-medium rounded brand-button text-white"
        >
          Open SSH Session
        </button>
      </form>

      {#if sessions.length > 0}
        <form onsubmit={handleExec} class="flex gap-2">
          <select
            bind:value={selectedSessionId}
            class="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          >
            {#each sessions as s (s.id)}
              <option value={s.id}>
                {s.target_user}@{s.target_host} ({s.status})
              </option>
            {/each}
          </select>
          <input
            type="text"
            bind:value={command}
            placeholder="uptime"
            class="flex-1 px-3 py-1.5 text-sm font-mono rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          />
          <button
            type="submit"
            class="px-3 py-1.5 text-sm font-medium rounded bg-emerald-600 text-white hover:bg-emerald-700"
          >
            Run Jailed
          </button>
        </form>
      {/if}

      {#if output}
        <pre class="p-2.5 rounded bg-gray-50 dark:bg-gray-900 text-xs font-mono text-gray-800 dark:text-gray-200">{output}</pre>
      {/if}
      {#if audit.length > 0}
        <div class="text-xs text-gray-500 dark:text-gray-400">
          Audited commands: {audit.length}
        </div>
      {/if}
    </section>

    <section class="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
      <h2 class="text-lg font-semibold text-gray-900 dark:text-white">Systemd Services</h2>
      <div class="space-y-2">
        {#each services as svc (svc.unit)}
          <div class="flex flex-wrap items-center justify-between gap-2 p-2.5 rounded border border-gray-200 dark:border-gray-700 text-sm">
            <div>
              <span class="font-mono font-medium text-gray-900 dark:text-white">{svc.unit}</span>{' '}
              <span class="text-xs text-gray-500 dark:text-gray-400">
                ({svc.active_state}/{svc.sub_state})
              </span>
            </div>
            <div class="flex gap-1.5">
              {#each ['restart', 'reload', 'stop'] as const as act (act)}
                <button
                  type="button"
                  onclick={() => void handleServiceAction(svc.unit, act)}
                  class="px-2 py-1 text-xs rounded border border-gray-300 dark:border-gray-600 hover:bg-gray-100 dark:hover:bg-gray-700 dark:text-white"
                >
                  {act}
                </button>
              {/each}
            </div>
          </div>
        {/each}
      </div>
    </section>

    <section class="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h2 class="text-lg font-semibold text-gray-900 dark:text-white">OS Updates</h2>
        <div class="flex gap-2">
          <button
            type="button"
            onclick={() => void handleOsUpdate('dry_run')}
            class="px-3 py-1.5 text-xs rounded bg-gray-100 hover:bg-gray-200 dark:bg-gray-700 dark:text-white"
          >
            Pre-Check (Dry Run)
          </button>
          <button
            type="button"
            onclick={() => void handleOsUpdate('apply')}
            class="px-3 py-1.5 text-xs rounded bg-blue-600 text-white hover:bg-blue-700"
          >
            Apply Security Updates
          </button>
        </div>
      </div>
      <div class="text-xs text-gray-600 dark:text-gray-300">
        Pending packages: {packages.filter((p) => p.status === 'pending').length} · Jobs run: {osJobs.length}
      </div>
    </section>
  </div>
{/if}

{#if panel === 'iac' || panel === 'all'}
  <div class="space-y-6">
    {#if iacErr}
      <div class="text-sm text-red-600 dark:text-red-400">{iacErr}</div>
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
        <button
          type="submit"
          class="px-3 py-1.5 text-sm font-medium rounded brand-button text-white"
        >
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
        <button
          type="submit"
          class="px-3 py-1.5 text-sm font-medium rounded bg-indigo-600 text-white hover:bg-indigo-700"
        >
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
{/if}

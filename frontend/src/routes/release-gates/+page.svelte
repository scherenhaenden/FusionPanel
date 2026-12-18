<script lang="ts">
  import { onMount } from 'svelte';
  import { v3v4Api } from '$lib/api';
  import { extractErrorMessage } from '$lib/utils/error';
  import type {
    ChaosCertificationDrill,
    ChaosGameDayV2,
    FindingSeverity,
    GaV3ContinentDrDrill,
    GaV3ReleaseSignoff,
    GaV3ScaleBenchmark,
    GaV3StatusSummary,
    GaV4PlanetBenchmark,
    GaV4ReleaseSignoff,
    GaV4StatusSummary,
    PentestFinding,
    RedTeamExercise,
    SecuritySignoffReport,
    V4HardeningGateReport,
  } from '$lib/types/v3v4';

  type TabId = 'chaos_pentest' | 'ga_v3' | 'gameday_redteam' | 'ga_v4';

  const TABS: { id: TabId; label: string; subtitle: string }[] = [
    { id: 'chaos_pentest', label: 'Chaos & Pentest (S69)', subtitle: 'Chaos certifications, pentest findings & security signoff' },
    { id: 'ga_v3', label: 'GA v3.0 Gate (S70)', subtitle: 'v3.0.0 scale benchmarks, continent DR drills & release signoff' },
    { id: 'gameday_redteam', label: 'GameDays & Red-Team (S89)', subtitle: 'Autonomous GameDays v2, red-team exercises & v4 hardening gate' },
    { id: 'ga_v4', label: 'GA v4.0 Gate (S90)', subtitle: 'v4.0.0 planet-scale benchmarks & release signoff' },
  ];

  let activeTab = $state<TabId>('chaos_pentest');
  let loading = $state(true);
  let submitting = $state(false);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);

  // S69: Chaos & Pentest Signoff
  let securitySignoff = $state<SecuritySignoffReport | null>(null);
  let chaosDrills = $state<ChaosCertificationDrill[]>([]);
  let pentestFindings = $state<PentestFinding[]>([]);

  let chaosDrillName = $state('');
  let chaosTargetCells = $state('cell-us-east-1, cell-eu-west-1');
  let chaosFaultInjected = $state('network_partition');
  let chaosRtoSeconds = $state(18);
  let chaosMaxAllowedRto = $state(30);
  let chaosPassed = $state(true);

  let findingCveId = $state('');
  let findingTitle = $state('');
  let findingComponent = $state('control-plane-api');
  let findingSeverity = $state<FindingSeverity>('high');

  let remediateFindingId = $state('');
  let remediateNote = $state('');

  // S70: GA v3.0 Release Gate
  let gaV3Status = $state<GaV3StatusSummary | null>(null);
  let gaV3Benchmarks = $state<GaV3ScaleBenchmark[]>([]);
  let gaV3DrDrills = $state<GaV3ContinentDrDrill[]>([]);
  let gaV3Signoffs = $state<GaV3ReleaseSignoff[]>([]);

  let v3NodesSimulated = $state(10000);
  let v3SitesSimulated = $state(250);
  let v3P99LatencyMs = $state(42);

  let v3DrContinents = $state('na, eu, apac');
  let v3DrRtoSeconds = $state(25);
  let v3DrRpoSeconds = $state(5);
  let v3DrDataLoss = $state(false);

  let v3SignoffVersion = $state('3.0.0');
  let v3SignoffBy = $state('');
  let v3SignoffPentestRemediated = $state(true);

  // S89: GameDay & Red-Team v4 Hardening
  let v4HardeningGate = $state<V4HardeningGateReport | null>(null);
  let gameDays = $state<ChaosGameDayV2[]>([]);
  let redTeamExercises = $state<RedTeamExercise[]>([]);

  let gdScenarioName = $state('');
  let gdScenarioType = $state('active_active_region_loss');
  let gdTargetRegions = $state('us-east-1, eu-central-1');
  let gdRtoSeconds = $state(15);
  let gdRpoSeconds = $state(0);
  let gdDataLoss = $state(false);
  let gdAutoRecovered = $state(true);

  let rtExerciseName = $state('');
  let rtDomain = $state('adversarial_ai');
  let rtAttackVector = $state('prompt_injection_sandbox_escape');
  let rtCriticalCves = $state(0);
  let rtHighCves = $state(0);
  let rtMediumCves = $state(0);
  let rtLowCves = $state(0);
  let rtRemediated = $state(true);
  let rtFindingsSummary = $state('');

  // S90: GA v4.0 Planet-Scale Release Gate
  let gaV4Status = $state<GaV4StatusSummary | null>(null);
  let gaV4Benchmarks = $state<GaV4PlanetBenchmark[]>([]);
  let gaV4Signoffs = $state<GaV4ReleaseSignoff[]>([]);

  let v4NodesSimulated = $state(50000);
  let v4SitesSimulated = $state(1200);
  let v4P99LatencyMs = $state(38);
  let v4BenchDrVerified = $state(true);

  let v4SignoffVersion = $state('4.0.0');
  let v4SignoffBy = $state('');
  let v4SignoffDrVerified = $state(true);

  function parseCsvList(raw: string): string[] {
    return raw
      .split(',')
      .map((s) => s.trim())
      .filter(Boolean);
  }

  function upsertById<T extends { id: string }>(list: T[], item: T): T[] {
    const idx = list.findIndex((existing) => existing.id === item.id);
    if (idx === -1) return [item, ...list];
    const next = [...list];
    next[idx] = item;
    return next;
  }

  function badgeClass(ok: boolean): string {
    return ok
      ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-900/50 dark:text-emerald-300'
      : 'bg-red-100 text-red-800 dark:bg-red-900/50 dark:text-red-300';
  }

  function severityBadgeClass(severity: FindingSeverity): string {
    switch (severity) {
      case 'critical':
        return 'bg-red-100 text-red-800 dark:bg-red-900/60 dark:text-red-300';
      case 'high':
        return 'bg-orange-100 text-orange-800 dark:bg-orange-900/60 dark:text-orange-300';
      case 'medium':
        return 'bg-amber-100 text-amber-800 dark:bg-amber-900/60 dark:text-amber-300';
      case 'low':
        return 'bg-sky-100 text-sky-800 dark:bg-sky-900/60 dark:text-sky-300';
    }
  }

  async function refreshStatuses() {
    const [secRes, v3Res, v4GateRes, v4Res] = await Promise.all([
      v3v4Api.getSecuritySignoff(),
      v3v4Api.getGaV3Status(),
      v3v4Api.getV4HardeningGate(),
      v3v4Api.getGaV4Status(),
    ]);

    securitySignoff = secRes.signoff;
    gaV3Status = v3Res.status;
    v4HardeningGate = v4GateRes.gate;
    gaV4Status = v4Res.status;

    if (v3Res.status.latest_benchmark) {
      gaV3Benchmarks = upsertById(gaV3Benchmarks, v3Res.status.latest_benchmark);
    }
    if (v3Res.status.latest_dr_drill) {
      gaV3DrDrills = upsertById(gaV3DrDrills, v3Res.status.latest_dr_drill);
    }
    if (v3Res.status.latest_signoff) {
      gaV3Signoffs = upsertById(gaV3Signoffs, v3Res.status.latest_signoff);
    }
    if (v4Res.status.latest_benchmark) {
      gaV4Benchmarks = upsertById(gaV4Benchmarks, v4Res.status.latest_benchmark);
    }
    if (v4Res.status.latest_signoff) {
      gaV4Signoffs = upsertById(gaV4Signoffs, v4Res.status.latest_signoff);
    }
  }

  async function loadAll() {
    loading = true;
    error = null;
    try {
      await refreshStatuses();
    } catch (err) {
      error = extractErrorMessage(err, 'Failed to load release gate statuses');
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    void loadAll();
  });

  async function runMutation(
    action: () => Promise<void>,
    successMessage: string,
    fallbackError: string,
  ) {
    submitting = true;
    error = null;
    notice = null;
    try {
      await action();
      await refreshStatuses();
      notice = successMessage;
    } catch (err) {
      error = extractErrorMessage(err, fallbackError);
    } finally {
      submitting = false;
    }
  }

  // S69 Handlers
  async function handleRecordChaosCert(e: SubmitEvent) {
    e.preventDefault();
    await runMutation(
      async () => {
        const res = await v3v4Api.recordChaosCert({
          drill_name: chaosDrillName.trim(),
          target_cells: parseCsvList(chaosTargetCells),
          fault_injected: chaosFaultInjected.trim(),
          rto_seconds: Number(chaosRtoSeconds),
          max_allowed_rto_seconds: Number(chaosMaxAllowedRto),
          passed: chaosPassed,
        });
        chaosDrills = upsertById(chaosDrills, res.drill);
        chaosDrillName = '';
      },
      'Chaos certification drill recorded.',
      'Failed to record chaos certification drill',
    );
  }

  async function handleRecordPentestFinding(e: SubmitEvent) {
    e.preventDefault();
    await runMutation(
      async () => {
        const res = await v3v4Api.recordPentestFinding({
          cve_id: findingCveId.trim(),
          title: findingTitle.trim(),
          component: findingComponent.trim(),
          severity: findingSeverity,
        });
        pentestFindings = upsertById(pentestFindings, res.finding);
        remediateFindingId = res.finding.id;
        findingCveId = '';
        findingTitle = '';
      },
      'Pentest finding recorded.',
      'Failed to record pentest finding',
    );
  }

  async function handleRemediateFinding(e: SubmitEvent) {
    e.preventDefault();
    const id = remediateFindingId.trim();
    if (!id) return;
    await runMutation(
      async () => {
        const res = await v3v4Api.remediatePentestFinding(id, {
          remediation_note: remediateNote.trim(),
        });
        pentestFindings = upsertById(pentestFindings, res.finding);
        remediateNote = '';
      },
      `Finding ${id} marked as remediated.`,
      'Failed to remediate pentest finding',
    );
  }

  // S70 Handlers
  async function handleRecordGaV3Benchmark(e: SubmitEvent) {
    e.preventDefault();
    await runMutation(
      async () => {
        const res = await v3v4Api.recordGaV3Benchmark({
          nodes_simulated: Number(v3NodesSimulated),
          sites_simulated: Number(v3SitesSimulated),
          p99_latency_ms: Number(v3P99LatencyMs),
        });
        gaV3Benchmarks = upsertById(gaV3Benchmarks, res.benchmark);
      },
      'GA v3.0 scale benchmark recorded.',
      'Failed to record GA v3.0 benchmark',
    );
  }

  async function handleRecordGaV3DrDrill(e: SubmitEvent) {
    e.preventDefault();
    await runMutation(
      async () => {
        const res = await v3v4Api.recordGaV3DrDrill({
          continents: parseCsvList(v3DrContinents),
          rto_seconds: Number(v3DrRtoSeconds),
          rpo_seconds: Number(v3DrRpoSeconds),
          data_loss_detected: v3DrDataLoss,
        });
        gaV3DrDrills = upsertById(gaV3DrDrills, res.dr_drill);
      },
      'GA v3.0 continent DR drill recorded.',
      'Failed to record GA v3.0 DR drill',
    );
  }

  async function handleRecordGaV3Signoff(e: SubmitEvent) {
    e.preventDefault();
    await runMutation(
      async () => {
        const res = await v3v4Api.recordGaV3Signoff({
          version: v3SignoffVersion.trim() || undefined,
          signed_by: v3SignoffBy.trim(),
          pentest_remediated: v3SignoffPentestRemediated,
        });
        gaV3Signoffs = upsertById(gaV3Signoffs, res.signoff);
        v3SignoffBy = '';
      },
      'GA v3.0 release signoff recorded.',
      'Failed to record GA v3.0 signoff',
    );
  }

  // S89 Handlers
  async function handleRecordGameDayV2(e: SubmitEvent) {
    e.preventDefault();
    await runMutation(
      async () => {
        const res = await v3v4Api.recordGameDayV2({
          scenario_name: gdScenarioName.trim(),
          scenario_type: gdScenarioType.trim(),
          target_regions: parseCsvList(gdTargetRegions),
          rto_seconds: Number(gdRtoSeconds),
          rpo_seconds: Number(gdRpoSeconds),
          data_loss_detected: gdDataLoss,
          auto_recovered: gdAutoRecovered,
        });
        gameDays = upsertById(gameDays, res.gameday);
        gdScenarioName = '';
      },
      'Autonomous GameDay v2 recorded.',
      'Failed to record GameDay v2',
    );
  }

  async function handleRecordRedTeam(e: SubmitEvent) {
    e.preventDefault();
    await runMutation(
      async () => {
        const res = await v3v4Api.recordRedTeamExercise({
          exercise_name: rtExerciseName.trim(),
          domain: rtDomain.trim(),
          attack_vector: rtAttackVector.trim(),
          critical_cves_found: Number(rtCriticalCves),
          high_cves_found: Number(rtHighCves),
          medium_cves_found: Number(rtMediumCves),
          low_cves_found: Number(rtLowCves),
          remediated: rtRemediated,
          findings_summary: rtFindingsSummary.trim(),
        });
        redTeamExercises = upsertById(redTeamExercises, res.exercise);
        rtExerciseName = '';
        rtFindingsSummary = '';
      },
      'Red-team exercise recorded.',
      'Failed to record red-team exercise',
    );
  }

  // S90 Handlers
  async function handleRecordGaV4Benchmark(e: SubmitEvent) {
    e.preventDefault();
    await runMutation(
      async () => {
        const res = await v3v4Api.recordGaV4Benchmark({
          nodes_simulated: Number(v4NodesSimulated),
          sites_simulated: Number(v4SitesSimulated),
          p99_latency_ms: Number(v4P99LatencyMs),
          active_active_dr_verified: v4BenchDrVerified,
        });
        gaV4Benchmarks = upsertById(gaV4Benchmarks, res.benchmark);
      },
      'GA v4.0 planet-scale benchmark recorded.',
      'Failed to record GA v4.0 benchmark',
    );
  }

  async function handleRecordGaV4Signoff(e: SubmitEvent) {
    e.preventDefault();
    await runMutation(
      async () => {
        const res = await v3v4Api.recordGaV4Signoff({
          version: v4SignoffVersion.trim() || undefined,
          signed_by: v4SignoffBy.trim(),
          active_active_dr_verified: v4SignoffDrVerified,
        });
        gaV4Signoffs = upsertById(gaV4Signoffs, res.signoff);
        v4SignoffBy = '';
      },
      'GA v4.0 release signoff recorded.',
      'Failed to record GA v4.0 signoff',
    );
  }
</script>

<div class="space-y-6">
  <div class="flex flex-wrap items-start justify-between gap-4">
    <div>
      <h1 class="text-2xl font-bold text-gray-900 dark:text-white">
        Release Gates, Chaos &amp; GameDays Console
      </h1>
      <p class="mt-1 text-sm text-gray-600 dark:text-gray-400">
        Chaos &amp; Pentest Signoff (S69), GA v3.0 Release Gate (S70), GameDay v2 &amp; Red-Team Hardening (S89), and GA v4.0 Planet-Scale Release Gate (S90).
      </p>
    </div>
    <button
      type="button"
      onclick={() => void loadAll()}
      disabled={loading || submitting}
      class="rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm font-medium text-gray-700 hover:bg-gray-50 disabled:opacity-50 dark:border-gray-700 dark:bg-gray-800 dark:text-gray-200 dark:hover:bg-gray-700"
    >
      {loading ? 'Refreshing...' : 'Refresh Statuses'}
    </button>
  </div>

  {#if loading}
    <div
      role="status"
      class="rounded-lg border border-blue-200 bg-blue-50 p-3 text-sm text-blue-800 dark:border-blue-800 dark:bg-blue-950/60 dark:text-blue-200"
    >
      Loading release gate telemetry and signoff reports...
    </div>
  {/if}

  {#if error}
    <div
      role="alert"
      class="rounded-lg border border-red-300 bg-red-50 p-3 text-sm text-red-800 dark:border-red-800 dark:bg-red-950/70 dark:text-red-200"
    >
      {error}
    </div>
  {/if}

  {#if notice}
    <div
      role="status"
      class="rounded-lg border border-emerald-300 bg-emerald-50 p-3 text-sm text-emerald-800 dark:border-emerald-800 dark:bg-emerald-950/70 dark:text-emerald-200"
    >
      {notice}
    </div>
  {/if}

  <!-- Cross-Gate Summary Strip -->
  <div class="grid grid-cols-1 gap-4 sm:grid-cols-2 xl:grid-cols-4">
    <div class="rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800">
      <div class="flex items-center justify-between">
        <span class="text-xs font-medium uppercase tracking-wider text-gray-500 dark:text-gray-400">S69 Security Signoff</span>
        {#if securitySignoff}
          <span class={`rounded px-2 py-0.5 text-xs font-semibold ${badgeClass(securitySignoff.approved)}`}>
            {securitySignoff.approved ? 'APPROVED' : 'BLOCKED'}
          </span>
        {/if}
      </div>
      <div class="mt-2 text-lg font-semibold text-gray-900 dark:text-white">
        {#if securitySignoff}
          {securitySignoff.chaos_drills_passed}/{securitySignoff.chaos_drills_total} Drills Passed
        {:else}
          —
        {/if}
      </div>
      <div class="mt-1 text-xs text-gray-500 dark:text-gray-400">
        {#if securitySignoff}
          Open Crit/High: {securitySignoff.open_critical_findings} / {securitySignoff.open_high_findings}
        {:else}
          Awaiting report
        {/if}
      </div>
    </div>

    <div class="rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800">
      <div class="flex items-center justify-between">
        <span class="text-xs font-medium uppercase tracking-wider text-gray-500 dark:text-gray-400">S70 GA v3.0 Gate</span>
        {#if gaV3Status}
          <span class={`rounded px-2 py-0.5 text-xs font-semibold ${badgeClass(gaV3Status.signed_off)}`}>
            {gaV3Status.signed_off ? 'SIGNED OFF' : 'PENDING'}
          </span>
        {/if}
      </div>
      <div class="mt-2 text-lg font-semibold text-gray-900 dark:text-white">
        {gaV3Status?.target_version ?? 'v3.0.0'}
      </div>
      <div class="mt-1 text-xs text-gray-500 dark:text-gray-400">
        {#if gaV3Status}
          Scale: {gaV3Status.scale_benchmark_passed ? 'Pass' : 'Fail'} · DR: {gaV3Status.dr_drill_passed ? 'Pass' : 'Fail'}
        {:else}
          Awaiting status
        {/if}
      </div>
    </div>

    <div class="rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800">
      <div class="flex items-center justify-between">
        <span class="text-xs font-medium uppercase tracking-wider text-gray-500 dark:text-gray-400">S89 v4 Hardening</span>
        {#if v4HardeningGate}
          <span class={`rounded px-2 py-0.5 text-xs font-semibold ${badgeClass(v4HardeningGate.v4_gate_passed)}`}>
            {v4HardeningGate.v4_gate_passed ? 'PASSED' : 'BLOCKED'}
          </span>
        {/if}
      </div>
      <div class="mt-2 text-lg font-semibold text-gray-900 dark:text-white">
        {#if v4HardeningGate}
          {v4HardeningGate.gamedays_passed}/{v4HardeningGate.gamedays_total} GameDays
        {:else}
          —
        {/if}
      </div>
      <div class="mt-1 text-xs text-gray-500 dark:text-gray-400">
        {#if v4HardeningGate}
          Zero-CVE: {v4HardeningGate.zero_cve_hardened ? 'Yes' : 'No'} · RedTeam: {v4HardeningGate.redteam_exercises_total}
        {:else}
          Awaiting report
        {/if}
      </div>
    </div>

    <div class="rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800">
      <div class="flex items-center justify-between">
        <span class="text-xs font-medium uppercase tracking-wider text-gray-500 dark:text-gray-400">S90 GA v4.0 Gate</span>
        {#if gaV4Status}
          <span class={`rounded px-2 py-0.5 text-xs font-semibold ${badgeClass(gaV4Status.signed_off)}`}>
            {gaV4Status.signed_off ? 'SIGNED OFF' : 'PENDING'}
          </span>
        {/if}
      </div>
      <div class="mt-2 text-lg font-semibold text-gray-900 dark:text-white">
        {gaV4Status?.target_version ?? 'v4.0.0'}
      </div>
      <div class="mt-1 text-xs text-gray-500 dark:text-gray-400">
        {#if gaV4Status}
          Planet: {gaV4Status.planet_benchmark_passed ? 'Pass' : 'Fail'} · AA DR: {gaV4Status.active_active_dr_verified ? 'Verified' : 'Pending'}
        {:else}
          Awaiting status
        {/if}
      </div>
    </div>
  </div>

  <!-- Tabs -->
  <div
    role="tablist"
    aria-label="Release gate modules"
    class="flex flex-wrap gap-2 border-b border-gray-200 pb-2 dark:border-gray-700"
  >
    {#each TABS as tab (tab.id)}
      <button
        type="button"
        role="tab"
        id={`tab-${tab.id}`}
        aria-selected={activeTab === tab.id}
        aria-controls={`panel-${tab.id}`}
        onclick={() => (activeTab = tab.id)}
        class={`rounded-lg px-4 py-2 text-sm font-medium transition-colors ${
          activeTab === tab.id
            ? 'bg-indigo-600 text-white'
            : 'bg-gray-100 text-gray-700 hover:bg-gray-200 dark:bg-gray-800 dark:text-gray-300 dark:hover:bg-gray-700'
        }`}
      >
        {tab.label}
      </button>
    {/each}
  </div>

  <!-- TAB 1: S69 Chaos & Pentest Signoff -->
  {#if activeTab === 'chaos_pentest'}
    <div
      id="panel-chaos_pentest"
      role="tabpanel"
      aria-labelledby="tab-chaos_pentest"
      class="space-y-6"
    >
      {#if securitySignoff}
        <div class="rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <h2 class="text-lg font-semibold text-gray-900 dark:text-white">
              Security Signoff Report
            </h2>
            <span class={`rounded px-2.5 py-1 text-xs font-semibold ${badgeClass(securitySignoff.approved)}`}>
              {securitySignoff.approved ? 'Signoff Approved' : 'Signoff Blocked'}
            </span>
          </div>
          <div class="mt-3 grid grid-cols-2 gap-3 text-sm sm:grid-cols-4">
            <div>
              <span class="text-gray-500 dark:text-gray-400">Chaos Passed:</span>
              <span class="ml-1 font-medium text-gray-900 dark:text-white">
                {securitySignoff.chaos_drills_passed}/{securitySignoff.chaos_drills_total}
              </span>
            </div>
            <div>
              <span class="text-gray-500 dark:text-gray-400">Open Critical:</span>
              <span class="ml-1 font-medium text-gray-900 dark:text-white">{securitySignoff.open_critical_findings}</span>
            </div>
            <div>
              <span class="text-gray-500 dark:text-gray-400">Open High:</span>
              <span class="ml-1 font-medium text-gray-900 dark:text-white">{securitySignoff.open_high_findings}</span>
            </div>
            <div>
              <span class="text-gray-500 dark:text-gray-400">Remediated:</span>
              <span class="ml-1 font-medium text-gray-900 dark:text-white">{securitySignoff.remediated_findings}</span>
            </div>
          </div>
          {#if securitySignoff.blocking_reasons.length > 0}
            <div class="mt-3 rounded border border-amber-300 bg-amber-50 p-3 text-xs text-amber-900 dark:border-amber-800 dark:bg-amber-950/50 dark:text-amber-200">
              <span class="font-semibold">Blocking Reasons:</span>
              <ul class="mt-1 list-disc pl-5">
                {#each securitySignoff.blocking_reasons as reason}
                  <li>{reason}</li>
                {/each}
              </ul>
            </div>
          {/if}
        </div>
      {/if}

      <div class="grid grid-cols-1 gap-6 lg:grid-cols-3">
        <!-- Record Chaos Cert -->
        <form
          onsubmit={handleRecordChaosCert}
          class="space-y-3 rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800"
        >
          <h3 class="text-base font-semibold text-gray-900 dark:text-white">Record Chaos Certification</h3>
          <div>
            <label for="chaos-drill-name" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Drill Name</label>
            <input
              id="chaos-drill-name"
              bind:value={chaosDrillName}
              required
              placeholder="az-blackout-drill"
              class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
            />
          </div>
          <div>
            <label for="chaos-target-cells" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Target Cells (comma-separated)</label>
            <input
              id="chaos-target-cells"
              bind:value={chaosTargetCells}
              required
              class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
            />
          </div>
          <div>
            <label for="chaos-fault" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Fault Injected</label>
            <input
              id="chaos-fault"
              bind:value={chaosFaultInjected}
              required
              class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
            />
          </div>
          <div class="grid grid-cols-2 gap-3">
            <div>
              <label for="chaos-rto" class="block text-xs font-medium text-gray-700 dark:text-gray-300">RTO (s)</label>
              <input
                id="chaos-rto"
                type="number"
                min="0"
                bind:value={chaosRtoSeconds}
                required
                class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
              />
            </div>
            <div>
              <label for="chaos-max-rto" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Max RTO (s)</label>
              <input
                id="chaos-max-rto"
                type="number"
                min="1"
                bind:value={chaosMaxAllowedRto}
                class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
              />
            </div>
          </div>
          <label class="flex items-center gap-2 text-xs text-gray-700 dark:text-gray-300">
            <input type="checkbox" bind:checked={chaosPassed} class="rounded border-gray-300 dark:border-gray-600" />
            Certification passed
          </label>
          <button
            type="submit"
            disabled={submitting}
            class="w-full rounded bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-50"
          >
            Record Chaos Drill
          </button>
        </form>

        <!-- Record Pentest Finding -->
        <form
          onsubmit={handleRecordPentestFinding}
          class="space-y-3 rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800"
        >
          <h3 class="text-base font-semibold text-gray-900 dark:text-white">Record Pentest Finding</h3>
          <div>
            <label for="finding-cve" class="block text-xs font-medium text-gray-700 dark:text-gray-300">CVE / Advisory ID</label>
            <input
              id="finding-cve"
              bind:value={findingCveId}
              required
              placeholder="CVE-2026-1001"
              class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
            />
          </div>
          <div>
            <label for="finding-title" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Finding Title</label>
            <input
              id="finding-title"
              bind:value={findingTitle}
              required
              placeholder="Header injection in edge proxy"
              class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
            />
          </div>
          <div>
            <label for="finding-component" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Component</label>
            <input
              id="finding-component"
              bind:value={findingComponent}
              required
              class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
            />
          </div>
          <div>
            <label for="finding-severity" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Severity</label>
            <select
              id="finding-severity"
              bind:value={findingSeverity}
              class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
            >
              <option value="critical">critical</option>
              <option value="high">high</option>
              <option value="medium">medium</option>
              <option value="low">low</option>
            </select>
          </div>
          <button
            type="submit"
            disabled={submitting}
            class="w-full rounded bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-50"
          >
            Record Pentest Finding
          </button>
        </form>

        <!-- Remediate Pentest Finding -->
        <form
          onsubmit={handleRemediateFinding}
          class="space-y-3 rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800"
        >
          <h3 class="text-base font-semibold text-gray-900 dark:text-white">Remediate Pentest Finding</h3>
          <div>
            <label for="remediate-id" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Finding ID</label>
            <input
              id="remediate-id"
              bind:value={remediateFindingId}
              required
              placeholder="finding-uuid"
              class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 font-mono text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
            />
          </div>
          <div>
            <label for="remediate-note" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Remediation Note</label>
            <textarea
              id="remediate-note"
              rows={3}
              bind:value={remediateNote}
              required
              placeholder="Patched in v2.9.4 and verified with regression test"
              class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
            ></textarea>
          </div>
          <button
            type="submit"
            disabled={submitting}
            class="w-full rounded bg-emerald-600 px-4 py-2 text-sm font-medium text-white hover:bg-emerald-700 disabled:opacity-50"
          >
            Remediate Finding
          </button>
        </form>
      </div>

      <!-- Chaos Drills Table -->
      <div class="rounded-lg border border-gray-200 bg-white dark:border-gray-700 dark:bg-gray-800">
        <div class="border-b border-gray-200 px-4 py-3 dark:border-gray-700">
          <h3 class="text-sm font-semibold text-gray-900 dark:text-white">Chaos Certification Drills</h3>
        </div>
        {#if chaosDrills.length === 0}
          <p class="p-4 text-sm text-gray-500 dark:text-gray-400">No chaos certification drills recorded in this session.</p>
        {:else}
          <div class="overflow-x-auto">
            <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-700">
              <thead class="bg-gray-50 text-left text-xs uppercase text-gray-500 dark:bg-gray-900/40 dark:text-gray-400">
                <tr>
                  <th class="px-4 py-2">Drill</th>
                  <th class="px-4 py-2">Fault</th>
                  <th class="px-4 py-2">Target Cells</th>
                  <th class="px-4 py-2">RTO / Max</th>
                  <th class="px-4 py-2">Status</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-gray-200 dark:divide-gray-700">
                {#each chaosDrills as drill (drill.id)}
                  <tr>
                    <td class="px-4 py-2 font-medium text-gray-900 dark:text-white">{drill.drill_name}</td>
                    <td class="px-4 py-2 text-gray-600 dark:text-gray-300">{drill.fault_injected}</td>
                    <td class="px-4 py-2 text-gray-600 dark:text-gray-300">{drill.target_cells.join(', ')}</td>
                    <td class="px-4 py-2 text-gray-600 dark:text-gray-300">{drill.rto_seconds}s / {drill.max_allowed_rto_seconds}s</td>
                    <td class="px-4 py-2">
                      <span class={`rounded px-2 py-0.5 text-xs font-semibold ${badgeClass(drill.passed)}`}>
                        {drill.passed ? 'PASS' : 'FAIL'}
                      </span>
                    </td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        {/if}
      </div>

      <!-- Pentest Findings Table -->
      <div class="rounded-lg border border-gray-200 bg-white dark:border-gray-700 dark:bg-gray-800">
        <div class="border-b border-gray-200 px-4 py-3 dark:border-gray-700">
          <h3 class="text-sm font-semibold text-gray-900 dark:text-white">Pentest Findings</h3>
        </div>
        {#if pentestFindings.length === 0}
          <p class="p-4 text-sm text-gray-500 dark:text-gray-400">No pentest findings recorded in this session.</p>
        {:else}
          <div class="overflow-x-auto">
            <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-700">
              <thead class="bg-gray-50 text-left text-xs uppercase text-gray-500 dark:bg-gray-900/40 dark:text-gray-400">
                <tr>
                  <th class="px-4 py-2">CVE</th>
                  <th class="px-4 py-2">Title</th>
                  <th class="px-4 py-2">Component</th>
                  <th class="px-4 py-2">Severity</th>
                  <th class="px-4 py-2">Status</th>
                  <th class="px-4 py-2">Action</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-gray-200 dark:divide-gray-700">
                {#each pentestFindings as finding (finding.id)}
                  <tr>
                    <td class="px-4 py-2 font-mono text-xs text-gray-900 dark:text-white">{finding.cve_id}</td>
                    <td class="px-4 py-2 text-gray-900 dark:text-white">{finding.title}</td>
                    <td class="px-4 py-2 text-gray-600 dark:text-gray-300">{finding.component}</td>
                    <td class="px-4 py-2">
                      <span class={`rounded px-2 py-0.5 text-xs font-semibold ${severityBadgeClass(finding.severity)}`}>
                        {finding.severity}
                      </span>
                    </td>
                    <td class="px-4 py-2">
                      <span class={`rounded px-2 py-0.5 text-xs font-semibold ${badgeClass(finding.remediated)}`}>
                        {finding.remediated ? 'REMEDIATED' : 'OPEN'}
                      </span>
                    </td>
                    <td class="px-4 py-2">
                      {#if !finding.remediated}
                        <button
                          type="button"
                          onclick={() => {
                            remediateFindingId = finding.id;
                            if (!remediateNote) remediateNote = 'Verified fix deployed';
                          }}
                          class="rounded bg-emerald-600 px-2.5 py-1 text-xs font-medium text-white hover:bg-emerald-700"
                        >
                          Select to Remediate
                        </button>
                      {:else}
                        <span class="text-xs text-gray-500 dark:text-gray-400">{finding.remediation_note ?? 'Closed'}</span>
                      {/if}
                    </td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        {/if}
      </div>
    </div>
  {/if}

  <!-- TAB 2: S70 GA v3.0 Release Gate -->
  {#if activeTab === 'ga_v3'}
    <div
      id="panel-ga_v3"
      role="tabpanel"
      aria-labelledby="tab-ga_v3"
      class="space-y-6"
    >
      {#if gaV3Status}
        <div class="rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <h2 class="text-lg font-semibold text-gray-900 dark:text-white">
              GA v3.0 Status ({gaV3Status.target_version})
            </h2>
            <span class={`rounded px-2.5 py-1 text-xs font-semibold ${badgeClass(gaV3Status.signed_off)}`}>
              {gaV3Status.signed_off ? 'GA v3.0 Signed Off' : 'Not Signed Off'}
            </span>
          </div>
          <div class="mt-3 grid grid-cols-1 gap-3 text-sm sm:grid-cols-3">
            <div>
              <span class="text-gray-500 dark:text-gray-400">Scale Benchmark:</span>
              <span class="ml-1 font-medium text-gray-900 dark:text-white">
                {gaV3Status.scale_benchmark_passed ? 'Passed' : 'Not Passed'}
              </span>
            </div>
            <div>
              <span class="text-gray-500 dark:text-gray-400">Continent DR Drill:</span>
              <span class="ml-1 font-medium text-gray-900 dark:text-white">
                {gaV3Status.dr_drill_passed ? 'Passed' : 'Not Passed'}
              </span>
            </div>
            <div>
              <span class="text-gray-500 dark:text-gray-400">Latest Signoff By:</span>
              <span class="ml-1 font-medium text-gray-900 dark:text-white">
                {gaV3Status.latest_signoff?.signed_by ?? '—'}
              </span>
            </div>
          </div>
        </div>
      {/if}

      <div class="grid grid-cols-1 gap-6 lg:grid-cols-3">
        <!-- Benchmark Form -->
        <form
          onsubmit={handleRecordGaV3Benchmark}
          class="space-y-3 rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800"
        >
          <h3 class="text-base font-semibold text-gray-900 dark:text-white">Record GA v3.0 Benchmark</h3>
          <div>
            <label for="v3-nodes" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Nodes Simulated</label>
            <input
              id="v3-nodes"
              type="number"
              min="1"
              bind:value={v3NodesSimulated}
              required
              class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
            />
          </div>
          <div>
            <label for="v3-sites" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Sites Simulated</label>
            <input
              id="v3-sites"
              type="number"
              min="1"
              bind:value={v3SitesSimulated}
              required
              class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
            />
          </div>
          <div>
            <label for="v3-p99" class="block text-xs font-medium text-gray-700 dark:text-gray-300">p99 Latency (ms)</label>
            <input
              id="v3-p99"
              type="number"
              min="0"
              step="0.1"
              bind:value={v3P99LatencyMs}
              required
              class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
            />
          </div>
          <button
            type="submit"
            disabled={submitting}
            class="w-full rounded bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-50"
          >
            Record v3.0 Benchmark
          </button>
        </form>

        <!-- DR Drill Form -->
        <form
          onsubmit={handleRecordGaV3DrDrill}
          class="space-y-3 rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800"
        >
          <h3 class="text-base font-semibold text-gray-900 dark:text-white">Record Continent DR Drill</h3>
          <div>
            <label for="v3-dr-continents" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Continents (comma-separated)</label>
            <input
              id="v3-dr-continents"
              bind:value={v3DrContinents}
              required
              class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
            />
          </div>
          <div class="grid grid-cols-2 gap-3">
            <div>
              <label for="v3-dr-rto" class="block text-xs font-medium text-gray-700 dark:text-gray-300">RTO (s)</label>
              <input
                id="v3-dr-rto"
                type="number"
                min="0"
                bind:value={v3DrRtoSeconds}
                required
                class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
              />
            </div>
            <div>
              <label for="v3-dr-rpo" class="block text-xs font-medium text-gray-700 dark:text-gray-300">RPO (s)</label>
              <input
                id="v3-dr-rpo"
                type="number"
                min="0"
                bind:value={v3DrRpoSeconds}
                required
                class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
              />
            </div>
          </div>
          <label class="flex items-center gap-2 text-xs text-gray-700 dark:text-gray-300">
            <input type="checkbox" bind:checked={v3DrDataLoss} class="rounded border-gray-300 dark:border-gray-600" />
            Data loss detected
          </label>
          <button
            type="submit"
            disabled={submitting}
            class="w-full rounded bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-50"
          >
            Record v3.0 DR Drill
          </button>
        </form>

        <!-- Signoff Form -->
        <form
          onsubmit={handleRecordGaV3Signoff}
          class="space-y-3 rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800"
        >
          <h3 class="text-base font-semibold text-gray-900 dark:text-white">Record GA v3.0 Signoff</h3>
          <div>
            <label for="v3-signoff-version" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Target Version</label>
            <input
              id="v3-signoff-version"
              bind:value={v3SignoffVersion}
              placeholder="3.0.0"
              class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
            />
          </div>
          <div>
            <label for="v3-signoff-by" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Signed By</label>
            <input
              id="v3-signoff-by"
              bind:value={v3SignoffBy}
              required
              placeholder="release-lead@fusionpanel.io"
              class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
            />
          </div>
          <label class="flex items-center gap-2 text-xs text-gray-700 dark:text-gray-300">
            <input type="checkbox" bind:checked={v3SignoffPentestRemediated} class="rounded border-gray-300 dark:border-gray-600" />
            Pentest findings remediated
          </label>
          <button
            type="submit"
            disabled={submitting}
            class="w-full rounded bg-emerald-600 px-4 py-2 text-sm font-medium text-white hover:bg-emerald-700 disabled:opacity-50"
          >
            Sign Off GA v3.0
          </button>
        </form>
      </div>

      <!-- GA v3.0 Tables -->
      <div class="grid grid-cols-1 gap-6 lg:grid-cols-2">
        <div class="rounded-lg border border-gray-200 bg-white dark:border-gray-700 dark:bg-gray-800">
          <div class="border-b border-gray-200 px-4 py-3 dark:border-gray-700">
            <h3 class="text-sm font-semibold text-gray-900 dark:text-white">GA v3.0 Benchmarks</h3>
          </div>
          {#if gaV3Benchmarks.length === 0}
            <p class="p-4 text-sm text-gray-500 dark:text-gray-400">No GA v3.0 benchmarks recorded yet.</p>
          {:else}
            <div class="overflow-x-auto">
              <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-700">
                <thead class="bg-gray-50 text-left text-xs uppercase text-gray-500 dark:bg-gray-900/40 dark:text-gray-400">
                  <tr>
                    <th class="px-4 py-2">Nodes</th>
                    <th class="px-4 py-2">Sites</th>
                    <th class="px-4 py-2">p99</th>
                    <th class="px-4 py-2">Result</th>
                  </tr>
                </thead>
                <tbody class="divide-y divide-gray-200 dark:divide-gray-700">
                  {#each gaV3Benchmarks as bench (bench.id)}
                    <tr>
                      <td class="px-4 py-2 text-gray-900 dark:text-white">{bench.nodes_simulated}</td>
                      <td class="px-4 py-2 text-gray-600 dark:text-gray-300">{bench.sites_simulated}</td>
                      <td class="px-4 py-2 text-gray-600 dark:text-gray-300">{bench.p99_latency_ms} ms</td>
                      <td class="px-4 py-2">
                        <span class={`rounded px-2 py-0.5 text-xs font-semibold ${badgeClass(bench.passed)}`}>
                          {bench.passed ? 'PASS' : 'FAIL'}
                        </span>
                      </td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            </div>
          {/if}
        </div>

        <div class="rounded-lg border border-gray-200 bg-white dark:border-gray-700 dark:bg-gray-800">
          <div class="border-b border-gray-200 px-4 py-3 dark:border-gray-700">
            <h3 class="text-sm font-semibold text-gray-900 dark:text-white">GA v3.0 DR Drills</h3>
          </div>
          {#if gaV3DrDrills.length === 0}
            <p class="p-4 text-sm text-gray-500 dark:text-gray-400">No GA v3.0 DR drills recorded yet.</p>
          {:else}
            <div class="overflow-x-auto">
              <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-700">
                <thead class="bg-gray-50 text-left text-xs uppercase text-gray-500 dark:bg-gray-900/40 dark:text-gray-400">
                  <tr>
                    <th class="px-4 py-2">Continents</th>
                    <th class="px-4 py-2">RTO / RPO</th>
                    <th class="px-4 py-2">Data Loss</th>
                    <th class="px-4 py-2">Result</th>
                  </tr>
                </thead>
                <tbody class="divide-y divide-gray-200 dark:divide-gray-700">
                  {#each gaV3DrDrills as drill (drill.id)}
                    <tr>
                      <td class="px-4 py-2 text-gray-900 dark:text-white">{drill.continents.join(', ')}</td>
                      <td class="px-4 py-2 text-gray-600 dark:text-gray-300">{drill.rto_seconds}s / {drill.rpo_seconds}s</td>
                      <td class="px-4 py-2 text-gray-600 dark:text-gray-300">{drill.data_loss_detected ? 'Yes' : 'No'}</td>
                      <td class="px-4 py-2">
                        <span class={`rounded px-2 py-0.5 text-xs font-semibold ${badgeClass(drill.passed)}`}>
                          {drill.passed ? 'PASS' : 'FAIL'}
                        </span>
                      </td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            </div>
          {/if}
        </div>
      </div>

      {#if gaV3Signoffs.length > 0}
        <div class="rounded-lg border border-gray-200 bg-white dark:border-gray-700 dark:bg-gray-800">
          <div class="border-b border-gray-200 px-4 py-3 dark:border-gray-700">
            <h3 class="text-sm font-semibold text-gray-900 dark:text-white">GA v3.0 Signoffs</h3>
          </div>
          <div class="overflow-x-auto">
            <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-700">
              <thead class="bg-gray-50 text-left text-xs uppercase text-gray-500 dark:bg-gray-900/40 dark:text-gray-400">
                <tr>
                  <th class="px-4 py-2">Version</th>
                  <th class="px-4 py-2">Signed By</th>
                  <th class="px-4 py-2">Pentest Remediated</th>
                  <th class="px-4 py-2">Signed At</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-gray-200 dark:divide-gray-700">
                {#each gaV3Signoffs as s (s.id)}
                  <tr>
                    <td class="px-4 py-2 font-medium text-gray-900 dark:text-white">{s.version}</td>
                    <td class="px-4 py-2 text-gray-600 dark:text-gray-300">{s.signed_by}</td>
                    <td class="px-4 py-2 text-gray-600 dark:text-gray-300">{s.pentest_remediated ? 'Yes' : 'No'}</td>
                    <td class="px-4 py-2 text-xs text-gray-500 dark:text-gray-400">{s.signed_at}</td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        </div>
      {/if}
    </div>
  {/if}

  <!-- TAB 3: S89 GameDay & Red-Team v4 Hardening -->
  {#if activeTab === 'gameday_redteam'}
    <div
      id="panel-gameday_redteam"
      role="tabpanel"
      aria-labelledby="tab-gameday_redteam"
      class="space-y-6"
    >
      {#if v4HardeningGate}
        <div class="rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <h2 class="text-lg font-semibold text-gray-900 dark:text-white">
              v4 Hardening Gate Report
            </h2>
            <span class={`rounded px-2.5 py-1 text-xs font-semibold ${badgeClass(v4HardeningGate.v4_gate_passed)}`}>
              {v4HardeningGate.v4_gate_passed ? 'v4 Gate Passed' : 'v4 Gate Blocked'}
            </span>
          </div>
          <div class="mt-3 grid grid-cols-2 gap-3 text-sm sm:grid-cols-4">
            <div>
              <span class="text-gray-500 dark:text-gray-400">Active-Active GameDay:</span>
              <span class="ml-1 font-medium text-gray-900 dark:text-white">
                {v4HardeningGate.active_active_gameday_passed ? 'Passed' : 'Pending'}
              </span>
            </div>
            <div>
              <span class="text-gray-500 dark:text-gray-400">Adversarial AI Closed:</span>
              <span class="ml-1 font-medium text-gray-900 dark:text-white">
                {v4HardeningGate.adversarial_ai_closed ? 'Yes' : 'No'}
              </span>
            </div>
            <div>
              <span class="text-gray-500 dark:text-gray-400">eBPF Exercise Closed:</span>
              <span class="ml-1 font-medium text-gray-900 dark:text-white">
                {v4HardeningGate.ebpf_exercise_closed ? 'Yes' : 'No'}
              </span>
            </div>
            <div>
              <span class="text-gray-500 dark:text-gray-400">Zero-CVE Hardened:</span>
              <span class="ml-1 font-medium text-gray-900 dark:text-white">
                {v4HardeningGate.zero_cve_hardened ? 'Yes' : 'No'}
              </span>
            </div>
          </div>
          {#if v4HardeningGate.blocking_reasons.length > 0}
            <div class="mt-3 rounded border border-amber-300 bg-amber-50 p-3 text-xs text-amber-900 dark:border-amber-800 dark:bg-amber-950/50 dark:text-amber-200">
              <span class="font-semibold">Blocking Reasons:</span>
              <ul class="mt-1 list-disc pl-5">
                {#each v4HardeningGate.blocking_reasons as reason}
                  <li>{reason}</li>
                {/each}
              </ul>
            </div>
          {/if}
        </div>
      {/if}

      <div class="grid grid-cols-1 gap-6 lg:grid-cols-2">
        <!-- Record GameDay v2 -->
        <form
          onsubmit={handleRecordGameDayV2}
          class="space-y-3 rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800"
        >
          <h3 class="text-base font-semibold text-gray-900 dark:text-white">Record Autonomous GameDay v2</h3>
          <div class="grid grid-cols-1 gap-3 sm:grid-cols-2">
            <div>
              <label for="gd-name" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Scenario Name</label>
              <input
                id="gd-name"
                bind:value={gdScenarioName}
                required
                placeholder="eu-region-blackout"
                class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
              />
            </div>
            <div>
              <label for="gd-type" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Scenario Type</label>
              <input
                id="gd-type"
                bind:value={gdScenarioType}
                required
                class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
              />
            </div>
          </div>
          <div>
            <label for="gd-regions" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Target Regions (comma-separated)</label>
            <input
              id="gd-regions"
              bind:value={gdTargetRegions}
              required
              class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
            />
          </div>
          <div class="grid grid-cols-2 gap-3">
            <div>
              <label for="gd-rto" class="block text-xs font-medium text-gray-700 dark:text-gray-300">RTO (s)</label>
              <input
                id="gd-rto"
                type="number"
                min="0"
                bind:value={gdRtoSeconds}
                required
                class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
              />
            </div>
            <div>
              <label for="gd-rpo" class="block text-xs font-medium text-gray-700 dark:text-gray-300">RPO (s)</label>
              <input
                id="gd-rpo"
                type="number"
                min="0"
                bind:value={gdRpoSeconds}
                required
                class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
              />
            </div>
          </div>
          <div class="flex flex-wrap gap-4">
            <label class="flex items-center gap-2 text-xs text-gray-700 dark:text-gray-300">
              <input type="checkbox" bind:checked={gdAutoRecovered} class="rounded border-gray-300 dark:border-gray-600" />
              Auto-recovered
            </label>
            <label class="flex items-center gap-2 text-xs text-gray-700 dark:text-gray-300">
              <input type="checkbox" bind:checked={gdDataLoss} class="rounded border-gray-300 dark:border-gray-600" />
              Data loss detected
            </label>
          </div>
          <button
            type="submit"
            disabled={submitting}
            class="w-full rounded bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-50"
          >
            Record GameDay v2
          </button>
        </form>

        <!-- Record Red-Team Exercise -->
        <form
          onsubmit={handleRecordRedTeam}
          class="space-y-3 rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800"
        >
          <h3 class="text-base font-semibold text-gray-900 dark:text-white">Record Red-Team Exercise</h3>
          <div class="grid grid-cols-1 gap-3 sm:grid-cols-2">
            <div>
              <label for="rt-name" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Exercise Name</label>
              <input
                id="rt-name"
                bind:value={rtExerciseName}
                required
                placeholder="ai-sandbox-escape-test"
                class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
              />
            </div>
            <div>
              <label for="rt-domain" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Domain</label>
              <input
                id="rt-domain"
                bind:value={rtDomain}
                required
                class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
              />
            </div>
          </div>
          <div>
            <label for="rt-vector" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Attack Vector</label>
            <input
              id="rt-vector"
              bind:value={rtAttackVector}
              required
              class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
            />
          </div>
          <div class="grid grid-cols-4 gap-2">
            <div>
              <label for="rt-crit" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Crit</label>
              <input
                id="rt-crit"
                type="number"
                min="0"
                bind:value={rtCriticalCves}
                class="mt-1 w-full rounded border border-gray-300 px-2 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
              />
            </div>
            <div>
              <label for="rt-high" class="block text-xs font-medium text-gray-700 dark:text-gray-300">High</label>
              <input
                id="rt-high"
                type="number"
                min="0"
                bind:value={rtHighCves}
                class="mt-1 w-full rounded border border-gray-300 px-2 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
              />
            </div>
            <div>
              <label for="rt-med" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Med</label>
              <input
                id="rt-med"
                type="number"
                min="0"
                bind:value={rtMediumCves}
                class="mt-1 w-full rounded border border-gray-300 px-2 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
              />
            </div>
            <div>
              <label for="rt-low" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Low</label>
              <input
                id="rt-low"
                type="number"
                min="0"
                bind:value={rtLowCves}
                class="mt-1 w-full rounded border border-gray-300 px-2 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
              />
            </div>
          </div>
          <div>
            <label for="rt-summary" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Findings Summary</label>
            <input
              id="rt-summary"
              bind:value={rtFindingsSummary}
              required
              placeholder="Zero lateral movement observed"
              class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
            />
          </div>
          <label class="flex items-center gap-2 text-xs text-gray-700 dark:text-gray-300">
            <input type="checkbox" bind:checked={rtRemediated} class="rounded border-gray-300 dark:border-gray-600" />
            All findings remediated
          </label>
          <button
            type="submit"
            disabled={submitting}
            class="w-full rounded bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-50"
          >
            Record Red-Team Exercise
          </button>
        </form>
      </div>

      <!-- GameDays & Red-Team Tables -->
      <div class="grid grid-cols-1 gap-6 lg:grid-cols-2">
        <div class="rounded-lg border border-gray-200 bg-white dark:border-gray-700 dark:bg-gray-800">
          <div class="border-b border-gray-200 px-4 py-3 dark:border-gray-700">
            <h3 class="text-sm font-semibold text-gray-900 dark:text-white">GameDay v2 Runs</h3>
          </div>
          {#if gameDays.length === 0}
            <p class="p-4 text-sm text-gray-500 dark:text-gray-400">No GameDay v2 runs recorded in this session.</p>
          {:else}
            <div class="overflow-x-auto">
              <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-700">
                <thead class="bg-gray-50 text-left text-xs uppercase text-gray-500 dark:bg-gray-900/40 dark:text-gray-400">
                  <tr>
                    <th class="px-4 py-2">Scenario</th>
                    <th class="px-4 py-2">Regions</th>
                    <th class="px-4 py-2">RTO / RPO</th>
                    <th class="px-4 py-2">Result</th>
                  </tr>
                </thead>
                <tbody class="divide-y divide-gray-200 dark:divide-gray-700">
                  {#each gameDays as gd (gd.id)}
                    <tr>
                      <td class="px-4 py-2 font-medium text-gray-900 dark:text-white">{gd.scenario_name}</td>
                      <td class="px-4 py-2 text-gray-600 dark:text-gray-300">{gd.target_regions.join(', ')}</td>
                      <td class="px-4 py-2 text-gray-600 dark:text-gray-300">{gd.rto_seconds}s / {gd.rpo_seconds}s</td>
                      <td class="px-4 py-2">
                        <span class={`rounded px-2 py-0.5 text-xs font-semibold ${badgeClass(gd.passed)}`}>
                          {gd.passed ? 'PASS' : 'FAIL'}
                        </span>
                      </td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            </div>
          {/if}
        </div>

        <div class="rounded-lg border border-gray-200 bg-white dark:border-gray-700 dark:bg-gray-800">
          <div class="border-b border-gray-200 px-4 py-3 dark:border-gray-700">
            <h3 class="text-sm font-semibold text-gray-900 dark:text-white">Red-Team Exercises</h3>
          </div>
          {#if redTeamExercises.length === 0}
            <p class="p-4 text-sm text-gray-500 dark:text-gray-400">No red-team exercises recorded in this session.</p>
          {:else}
            <div class="overflow-x-auto">
              <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-700">
                <thead class="bg-gray-50 text-left text-xs uppercase text-gray-500 dark:bg-gray-900/40 dark:text-gray-400">
                  <tr>
                    <th class="px-4 py-2">Exercise</th>
                    <th class="px-4 py-2">Domain</th>
                    <th class="px-4 py-2">Crit/High</th>
                    <th class="px-4 py-2">Status</th>
                  </tr>
                </thead>
                <tbody class="divide-y divide-gray-200 dark:divide-gray-700">
                  {#each redTeamExercises as ex (ex.id)}
                    <tr>
                      <td class="px-4 py-2 font-medium text-gray-900 dark:text-white">{ex.exercise_name}</td>
                      <td class="px-4 py-2 text-gray-600 dark:text-gray-300">{ex.domain}</td>
                      <td class="px-4 py-2 text-gray-600 dark:text-gray-300">{ex.critical_cves_found} / {ex.high_cves_found}</td>
                      <td class="px-4 py-2">
                        <span class={`rounded px-2 py-0.5 text-xs font-semibold ${badgeClass(ex.remediated)}`}>
                          {ex.remediated ? 'CLOSED' : 'OPEN'}
                        </span>
                      </td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            </div>
          {/if}
        </div>
      </div>
    </div>
  {/if}

  <!-- TAB 4: S90 GA v4.0 Planet-Scale Release Gate -->
  {#if activeTab === 'ga_v4'}
    <div
      id="panel-ga_v4"
      role="tabpanel"
      aria-labelledby="tab-ga_v4"
      class="space-y-6"
    >
      {#if gaV4Status}
        <div class="rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <h2 class="text-lg font-semibold text-gray-900 dark:text-white">
              GA v4.0 Planet-Scale Status ({gaV4Status.target_version})
            </h2>
            <span class={`rounded px-2.5 py-1 text-xs font-semibold ${badgeClass(gaV4Status.signed_off)}`}>
              {gaV4Status.signed_off ? 'GA v4.0 Signed Off' : 'Not Signed Off'}
            </span>
          </div>
          <div class="mt-3 grid grid-cols-1 gap-3 text-sm sm:grid-cols-3">
            <div>
              <span class="text-gray-500 dark:text-gray-400">Planet Benchmark:</span>
              <span class="ml-1 font-medium text-gray-900 dark:text-white">
                {gaV4Status.planet_benchmark_passed ? 'Passed' : 'Not Passed'}
              </span>
            </div>
            <div>
              <span class="text-gray-500 dark:text-gray-400">Active-Active DR:</span>
              <span class="ml-1 font-medium text-gray-900 dark:text-white">
                {gaV4Status.active_active_dr_verified ? 'Verified' : 'Pending'}
              </span>
            </div>
            <div>
              <span class="text-gray-500 dark:text-gray-400">Latest Signoff By:</span>
              <span class="ml-1 font-medium text-gray-900 dark:text-white">
                {gaV4Status.latest_signoff?.signed_by ?? '—'}
              </span>
            </div>
          </div>
        </div>
      {/if}

      <div class="grid grid-cols-1 gap-6 lg:grid-cols-2">
        <!-- Planet Benchmark Form -->
        <form
          onsubmit={handleRecordGaV4Benchmark}
          class="space-y-3 rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800"
        >
          <h3 class="text-base font-semibold text-gray-900 dark:text-white">Record GA v4.0 Planet Benchmark</h3>
          <div class="grid grid-cols-1 gap-3 sm:grid-cols-3">
            <div>
              <label for="v4-nodes" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Nodes Simulated</label>
              <input
                id="v4-nodes"
                type="number"
                min="1"
                bind:value={v4NodesSimulated}
                required
                class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
              />
            </div>
            <div>
              <label for="v4-sites" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Sites Simulated</label>
              <input
                id="v4-sites"
                type="number"
                min="1"
                bind:value={v4SitesSimulated}
                required
                class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
              />
            </div>
            <div>
              <label for="v4-p99" class="block text-xs font-medium text-gray-700 dark:text-gray-300">p99 Latency (ms)</label>
              <input
                id="v4-p99"
                type="number"
                min="0"
                step="0.1"
                bind:value={v4P99LatencyMs}
                required
                class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
              />
            </div>
          </div>
          <label class="flex items-center gap-2 text-xs text-gray-700 dark:text-gray-300">
            <input type="checkbox" bind:checked={v4BenchDrVerified} class="rounded border-gray-300 dark:border-gray-600" />
            Active-active DR verified
          </label>
          <button
            type="submit"
            disabled={submitting}
            class="w-full rounded bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-50"
          >
            Record v4.0 Benchmark
          </button>
        </form>

        <!-- GA v4.0 Signoff Form -->
        <form
          onsubmit={handleRecordGaV4Signoff}
          class="space-y-3 rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800"
        >
          <h3 class="text-base font-semibold text-gray-900 dark:text-white">Record GA v4.0 Signoff</h3>
          <div>
            <label for="v4-signoff-version" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Target Version</label>
            <input
              id="v4-signoff-version"
              bind:value={v4SignoffVersion}
              placeholder="4.0.0"
              class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
            />
          </div>
          <div>
            <label for="v4-signoff-by" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Signed By</label>
            <input
              id="v4-signoff-by"
              bind:value={v4SignoffBy}
              required
              placeholder="vp-eng@fusionpanel.io"
              class="mt-1 w-full rounded border border-gray-300 px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
            />
          </div>
          <label class="flex items-center gap-2 text-xs text-gray-700 dark:text-gray-300">
            <input type="checkbox" bind:checked={v4SignoffDrVerified} class="rounded border-gray-300 dark:border-gray-600" />
            Active-active DR verified
          </label>
          <button
            type="submit"
            disabled={submitting}
            class="w-full rounded bg-emerald-600 px-4 py-2 text-sm font-medium text-white hover:bg-emerald-700 disabled:opacity-50"
          >
            Sign Off GA v4.0
          </button>
        </form>
      </div>

      <!-- GA v4.0 Tables -->
      <div class="grid grid-cols-1 gap-6 lg:grid-cols-2">
        <div class="rounded-lg border border-gray-200 bg-white dark:border-gray-700 dark:bg-gray-800">
          <div class="border-b border-gray-200 px-4 py-3 dark:border-gray-700">
            <h3 class="text-sm font-semibold text-gray-900 dark:text-white">GA v4.0 Planet Benchmarks</h3>
          </div>
          {#if gaV4Benchmarks.length === 0}
            <p class="p-4 text-sm text-gray-500 dark:text-gray-400">No GA v4.0 benchmarks recorded yet.</p>
          {:else}
            <div class="overflow-x-auto">
              <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-700">
                <thead class="bg-gray-50 text-left text-xs uppercase text-gray-500 dark:bg-gray-900/40 dark:text-gray-400">
                  <tr>
                    <th class="px-4 py-2">Nodes</th>
                    <th class="px-4 py-2">Sites</th>
                    <th class="px-4 py-2">p99</th>
                    <th class="px-4 py-2">AA DR</th>
                    <th class="px-4 py-2">Result</th>
                  </tr>
                </thead>
                <tbody class="divide-y divide-gray-200 dark:divide-gray-700">
                  {#each gaV4Benchmarks as bench (bench.id)}
                    <tr>
                      <td class="px-4 py-2 text-gray-900 dark:text-white">{bench.nodes_simulated}</td>
                      <td class="px-4 py-2 text-gray-600 dark:text-gray-300">{bench.sites_simulated}</td>
                      <td class="px-4 py-2 text-gray-600 dark:text-gray-300">{bench.p99_latency_ms} ms</td>
                      <td class="px-4 py-2 text-gray-600 dark:text-gray-300">{bench.active_active_dr_verified ? 'Yes' : 'No'}</td>
                      <td class="px-4 py-2">
                        <span class={`rounded px-2 py-0.5 text-xs font-semibold ${badgeClass(bench.passed)}`}>
                          {bench.passed ? 'PASS' : 'FAIL'}
                        </span>
                      </td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            </div>
          {/if}
        </div>

        <div class="rounded-lg border border-gray-200 bg-white dark:border-gray-700 dark:bg-gray-800">
          <div class="border-b border-gray-200 px-4 py-3 dark:border-gray-700">
            <h3 class="text-sm font-semibold text-gray-900 dark:text-white">GA v4.0 Signoffs</h3>
          </div>
          {#if gaV4Signoffs.length === 0}
            <p class="p-4 text-sm text-gray-500 dark:text-gray-400">No GA v4.0 signoffs recorded yet.</p>
          {:else}
            <div class="overflow-x-auto">
              <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-700">
                <thead class="bg-gray-50 text-left text-xs uppercase text-gray-500 dark:bg-gray-900/40 dark:text-gray-400">
                  <tr>
                    <th class="px-4 py-2">Version</th>
                    <th class="px-4 py-2">Signed By</th>
                    <th class="px-4 py-2">AA DR Verified</th>
                    <th class="px-4 py-2">Signed At</th>
                  </tr>
                </thead>
                <tbody class="divide-y divide-gray-200 dark:divide-gray-700">
                  {#each gaV4Signoffs as s (s.id)}
                    <tr>
                      <td class="px-4 py-2 font-medium text-gray-900 dark:text-white">{s.version}</td>
                      <td class="px-4 py-2 text-gray-600 dark:text-gray-300">{s.signed_by}</td>
                      <td class="px-4 py-2 text-gray-600 dark:text-gray-300">{s.active_active_dr_verified ? 'Yes' : 'No'}</td>
                      <td class="px-4 py-2 text-xs text-gray-500 dark:text-gray-400">{s.signed_at}</td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            </div>
          {/if}
        </div>
      </div>
    </div>
  {/if}
</div>

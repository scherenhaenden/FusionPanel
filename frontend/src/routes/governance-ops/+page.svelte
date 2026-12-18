<script lang="ts">
  import { onMount } from 'svelte';
  import { v3v4Api } from '$lib/api';
  import DashboardLayout from '$lib/components/layout/DashboardLayout.svelte';
  import { extractErrorMessage } from '$lib/utils/error';
  import type {
    AdmissionPolicy,
    ContinuousProfileSample,
    IacDriftCheck,
    IacEngine,
    IacResourceState,
    LiveVolumeMigration,
    PolicyEnforcement,
    PolicyEvaluationResult,
    PolicyLanguage,
    ReplicationMirrorDriver,
    SloBurnEvaluation,
    SloBurnPolicy,
    SlsaAttestationL4,
    SupplyChainGateDecision,
    VexAdvisory,
    VexTriageStatus,
  } from '$lib/types/v3v4';

  type TabId = 'iac' | 'policy' | 'observability' | 'migration' | 'slsa';

  let activeTab = $state<TabId>('iac');
  let loading = $state(true);
  let busy = $state(false);
  let errorMsg = $state<string | null>(null);
  let noticeMsg = $state<string | null>(null);

  // S81: IaC Parity state
  let iacResources = $state<IacResourceState[]>([]);
  let lastDriftCheck = $state<IacDriftCheck | null>(null);
  let iacEngine = $state<IacEngine>('open_tofu');
  let iacKind = $state('');
  let iacName = $state('');
  let iacApiVersion = $state('v1');
  let iacDesiredHash = $state('');
  let iacAutoReconcile = $state(true);
  let driftResourceId = $state('');
  let driftObservedHash = $state('');
  let driftApplyFix = $state(false);

  // S82: Policy Engine state
  let policies = $state<AdmissionPolicy[]>([]);
  let lastPolicyEval = $state<PolicyEvaluationResult | null>(null);
  let policyName = $state('');
  let policyLang = $state<PolicyLanguage>('opa_rego');
  let policyEnforcement = $state<PolicyEnforcement>('enforce');
  let policySurface = $state('deployments');
  let policyExpression = $state('');
  let evalPolicyId = $state('');
  let evalSurface = $state('deployments');
  let evalInputJson = $state('{}');

  // S83: Deep Observability state
  let profiles = $state<ContinuousProfileSample[]>([]);
  let filterService = $state('');
  let filterTraceId = $state('');
  let profService = $state('');
  let profTraceId = $state('');
  let profSpanId = $state('');
  let profType = $state('cpu');
  let profStackFrames = $state('');
  let profCpuNs = $state('125000');
  let sloService = $state('');
  let sloObjectivePct = $state('99.9');
  let sloFastBurn = $state('14.4');
  let sloSlowBurn = $state('6.0');
  let sloWindowMinutes = $state('60');
  let sloObservedErrorPct = $state('');
  let lastSloPolicy = $state<SloBurnPolicy | null>(null);
  let lastSloEval = $state<SloBurnEvaluation | null>(null);

  // S84: Live Volume Migration state
  let migrations = $state<LiveVolumeMigration[]>([]);
  let migWorkload = $state('');
  let migVolume = $state('');
  let migSourceRegion = $state('us-east-1');
  let migTargetRegion = $state('eu-central-1');
  let migDriver = $state<ReplicationMirrorDriver>('ceph_rbd_mirror');
  let migSizeGb = $state('50');
  let cutoverMigrationId = $state('');
  let cutoverInSync = $state(true);
  let cutoverLagBytes = $state('0');

  // S87: SLSA L4 & VEX state
  let attestations = $state<SlsaAttestationL4[]>([]);
  let advisories = $state<VexAdvisory[]>([]);
  let lastGateDecision = $state<SupplyChainGateDecision | null>(null);
  let slsaDigest = $state('');
  let slsaBuilderId = $state('https://github.com/slsa-framework/slsa-github-generator');
  let slsaSourceUri = $state('');
  let slsaPredicateType = $state('https://slsa.dev/provenance/v1');
  let slsaHermetic = $state(true);
  let slsaReproducible = $state(true);
  let slsaTwoPerson = $state(true);
  let vexDigest = $state('');
  let vexCveId = $state('');
  let vexStatus = $state<VexTriageStatus>('not_affected');
  let vexJustification = $state('');
  let verifyDigest = $state('');

  const driftedCount = $derived(iacResources.filter((r) => r.drifted).length);

  function clearBanners() {
    errorMsg = null;
    noticeMsg = null;
  }

  async function loadAll() {
    loading = true;
    errorMsg = null;
    try {
      const [iacRes, polRes, profRes, migRes] = await Promise.all([
        v3v4Api.listIacResources(),
        v3v4Api.listAdmissionPolicies(),
        v3v4Api.listProfiles({
          service_name: filterService.trim() || undefined,
          trace_id: filterTraceId.trim() || undefined,
        }),
        v3v4Api.listLiveVolumeMigrations(),
      ]);
      iacResources = iacRes.resources ?? [];
      policies = polRes.policies ?? [];
      profiles = profRes.profiles ?? [];
      migrations = migRes.migrations ?? [];

      if (!driftResourceId && iacResources.length > 0) {
        driftResourceId = iacResources[0].id;
      }
      if (!evalPolicyId && policies.length > 0) {
        evalPolicyId = policies[0].id;
      }
      if (!cutoverMigrationId && migrations.length > 0) {
        cutoverMigrationId = migrations[0].id;
      }
    } catch (err) {
      errorMsg = extractErrorMessage(err, 'Failed to load governance operations data');
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    void loadAll();
  });

  // S81 handlers
  async function handleApplyIac(e: SubmitEvent) {
    e.preventDefault();
    clearBanners();
    busy = true;
    try {
      const res = await v3v4Api.applyIacResource({
        engine: iacEngine,
        resource_kind: iacKind.trim(),
        resource_name: iacName.trim(),
        api_version: iacApiVersion.trim() || 'v1',
        desired_spec_hash: iacDesiredHash.trim(),
        auto_reconcile: iacAutoReconcile,
      });
      iacResources = [res.resource, ...iacResources.filter((r) => r.id !== res.resource.id)];
      driftResourceId = res.resource.id;
      iacKind = '';
      iacName = '';
      iacDesiredHash = '';
      noticeMsg = `Applied IaC resource ${res.resource.resource_kind}/${res.resource.resource_name}.`;
    } catch (err) {
      errorMsg = extractErrorMessage(err, 'Failed to apply IaC resource');
    } finally {
      busy = false;
    }
  }

  async function handleDetectDrift(e: SubmitEvent) {
    e.preventDefault();
    if (!driftResourceId) {
      errorMsg = 'Select an IaC resource to check for drift.';
      return;
    }
    clearBanners();
    busy = true;
    try {
      const res = await v3v4Api.detectIacDrift(driftResourceId, {
        observed_spec_hash: driftObservedHash.trim(),
        apply_fix: driftApplyFix,
      });
      lastDriftCheck = res.drift;
      iacResources = iacResources.map((r) => (r.id === res.resource.id ? res.resource : r));
      noticeMsg = res.drift.drift_detected
        ? `Drift detected on ${res.resource.resource_name} (${res.drift.plan_action}).`
        : `No drift detected on ${res.resource.resource_name}.`;
    } catch (err) {
      errorMsg = extractErrorMessage(err, 'Failed to detect IaC drift');
    } finally {
      busy = false;
    }
  }

  // S82 handlers
  async function handleUpsertPolicy(e: SubmitEvent) {
    e.preventDefault();
    clearBanners();
    busy = true;
    try {
      const res = await v3v4Api.upsertAdmissionPolicy({
        name: policyName.trim(),
        language: policyLang,
        enforcement: policyEnforcement,
        target_surface: policySurface.trim(),
        expression: policyExpression.trim(),
      });
      policies = [res.policy, ...policies.filter((p) => p.id !== res.policy.id)];
      evalPolicyId = res.policy.id;
      policyName = '';
      policyExpression = '';
      noticeMsg = `Saved admission policy ${res.policy.name}.`;
    } catch (err) {
      errorMsg = extractErrorMessage(err, 'Failed to save admission policy');
    } finally {
      busy = false;
    }
  }

  async function handleEvaluatePolicy(e: SubmitEvent) {
    e.preventDefault();
    if (!evalPolicyId) {
      errorMsg = 'Select a policy to evaluate.';
      return;
    }
    clearBanners();
    let parsedInput: Record<string, unknown> | undefined;
    const raw = evalInputJson.trim();
    if (raw) {
      try {
        parsedInput = JSON.parse(raw) as Record<string, unknown>;
      } catch {
        errorMsg = 'Evaluation input must be valid JSON.';
        return;
      }
    }
    busy = true;
    try {
      const res = await v3v4Api.evaluateAdmissionPolicy({
        policy_id: evalPolicyId,
        surface: evalSurface.trim(),
        input: parsedInput,
      });
      lastPolicyEval = res.evaluation;
      noticeMsg = `Policy evaluation completed: ${res.evaluation.allowed ? 'ALLOWED' : 'DENIED'}.`;
    } catch (err) {
      errorMsg = extractErrorMessage(err, 'Failed to evaluate admission policy');
    } finally {
      busy = false;
    }
  }

  // S83 handlers
  async function handleFilterProfiles(e: SubmitEvent) {
    e.preventDefault();
    clearBanners();
    busy = true;
    try {
      const res = await v3v4Api.listProfiles({
        service_name: filterService.trim() || undefined,
        trace_id: filterTraceId.trim() || undefined,
      });
      profiles = res.profiles ?? [];
      noticeMsg = `Loaded ${profiles.length} continuous profile sample(s).`;
    } catch (err) {
      errorMsg = extractErrorMessage(err, 'Failed to filter profiles');
    } finally {
      busy = false;
    }
  }

  async function handleRecordProfile(e: SubmitEvent) {
    e.preventDefault();
    clearBanners();
    busy = true;
    try {
      const res = await v3v4Api.recordProfile({
        service_name: profService.trim(),
        trace_id: profTraceId.trim(),
        span_id: profSpanId.trim(),
        profile_type: profType.trim() || 'cpu',
        stack_frames: profStackFrames.trim(),
        cpu_ns: Number(profCpuNs) || 0,
      });
      profiles = [res.profile, ...profiles];
      profTraceId = '';
      profSpanId = '';
      profStackFrames = '';
      noticeMsg = `Recorded eBPF profile sample for ${res.profile.service_name}.`;
    } catch (err) {
      errorMsg = extractErrorMessage(err, 'Failed to record eBPF profile');
    } finally {
      busy = false;
    }
  }

  async function handleEvaluateSloBurn(e: SubmitEvent) {
    e.preventDefault();
    clearBanners();
    busy = true;
    try {
      const observed = String(sloObservedErrorPct ?? '').trim();
      const res = await v3v4Api.evaluateSloBurn({
        service_name: sloService.trim(),
        objective_pct: Number(sloObjectivePct) || 99.9,
        fast_burn_threshold: Number(sloFastBurn) || 14.4,
        slow_burn_threshold: Number(sloSlowBurn) || 6.0,
        window_minutes: Number(sloWindowMinutes) || 60,
        observed_error_rate_pct: observed ? Number(observed) : null,
      });
      lastSloPolicy = res.policy;
      lastSloEval = res.evaluation;
      noticeMsg = `Evaluated SLO burn for ${res.evaluation.service_name} (rate ${res.evaluation.burn_rate.toFixed(2)}x).`;
    } catch (err) {
      errorMsg = extractErrorMessage(err, 'Failed to evaluate SLO burn');
    } finally {
      busy = false;
    }
  }

  // S84 handlers
  async function handleStartMigration(e: SubmitEvent) {
    e.preventDefault();
    clearBanners();
    busy = true;
    try {
      const res = await v3v4Api.startLiveVolumeMigration({
        workload_name: migWorkload.trim(),
        volume_name: migVolume.trim(),
        source_region: migSourceRegion.trim(),
        target_region: migTargetRegion.trim(),
        driver: migDriver,
        volume_size_gb: Number(migSizeGb) || 1,
      });
      migrations = [res.migration, ...migrations];
      cutoverMigrationId = res.migration.id;
      migWorkload = '';
      migVolume = '';
      noticeMsg = `Started live migration for volume ${res.migration.volume_name}.`;
    } catch (err) {
      errorMsg = extractErrorMessage(err, 'Failed to start live volume migration');
    } finally {
      busy = false;
    }
  }

  async function handleCutoverMigration(e: SubmitEvent) {
    e.preventDefault();
    if (!cutoverMigrationId) {
      errorMsg = 'Select a live migration to cut over.';
      return;
    }
    clearBanners();
    busy = true;
    try {
      const res = await v3v4Api.cutoverLiveVolumeMigration(cutoverMigrationId, {
        mirror_in_sync: cutoverInSync,
        mirror_lag_bytes: Number(cutoverLagBytes) || 0,
      });
      migrations = migrations.map((m) => (m.id === res.migration.id ? res.migration : m));
      noticeMsg = `Cutover triggered for ${res.migration.volume_name} (status: ${res.migration.status}).`;
    } catch (err) {
      errorMsg = extractErrorMessage(err, 'Failed to cut over live volume migration');
    } finally {
      busy = false;
    }
  }

  // S87 handlers
  async function handleRecordSlsa(e: SubmitEvent) {
    e.preventDefault();
    clearBanners();
    busy = true;
    try {
      const res = await v3v4Api.recordSlsaL4({
        artifact_digest: slsaDigest.trim(),
        builder_id: slsaBuilderId.trim(),
        source_uri: slsaSourceUri.trim(),
        in_toto_predicate_type: slsaPredicateType.trim() || undefined,
        hermetic: slsaHermetic,
        reproducible: slsaReproducible,
        two_person_reviewed: slsaTwoPerson,
      });
      attestations = [res.attestation, ...attestations];
      if (!verifyDigest) verifyDigest = res.attestation.artifact_digest;
      if (!vexDigest) vexDigest = res.attestation.artifact_digest;
      slsaDigest = '';
      slsaSourceUri = '';
      noticeMsg = `Recorded SLSA L${res.attestation.slsa_level} attestation for ${res.attestation.artifact_digest}.`;
    } catch (err) {
      errorMsg = extractErrorMessage(err, 'Failed to record SLSA L4 attestation');
    } finally {
      busy = false;
    }
  }

  async function handleRecordVex(e: SubmitEvent) {
    e.preventDefault();
    clearBanners();
    busy = true;
    try {
      const res = await v3v4Api.recordVex({
        artifact_digest: vexDigest.trim(),
        cve_id: vexCveId.trim(),
        status: vexStatus,
        justification: vexJustification.trim() || undefined,
      });
      advisories = [res.advisory, ...advisories];
      vexCveId = '';
      vexJustification = '';
      noticeMsg = `Recorded VEX advisory ${res.advisory.cve_id} (${res.advisory.status}).`;
    } catch (err) {
      errorMsg = extractErrorMessage(err, 'Failed to record VEX advisory');
    } finally {
      busy = false;
    }
  }

  async function handleVerifySupplyChain(e: SubmitEvent) {
    e.preventDefault();
    clearBanners();
    busy = true;
    try {
      const res = await v3v4Api.verifySupplyChain({
        artifact_digest: verifyDigest.trim(),
      });
      lastGateDecision = res.decision;
      noticeMsg = `Supply-chain gate: ${res.decision.allowed ? 'ALLOWED' : 'BLOCKED'}.`;
    } catch (err) {
      errorMsg = extractErrorMessage(err, 'Failed to verify supply chain');
    } finally {
      busy = false;
    }
  }

  const tabs: { id: TabId; label: string }[] = [
    { id: 'iac', label: 'IaC Parity (S81)' },
    { id: 'policy', label: 'Policy Engine (S82)' },
    { id: 'observability', label: 'Deep Observability (S83)' },
    { id: 'migration', label: 'Live Migration (S84)' },
    { id: 'slsa', label: 'SLSA L4 & VEX (S87)' },
  ];
</script>

<DashboardLayout>
  <div class="space-y-6">
    <!-- Header -->
    <div class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
      <div>
        <h1 class="text-2xl font-bold text-gray-900 dark:text-white">Governance &amp; Ops Console</h1>
        <p class="text-sm text-gray-600 dark:text-gray-400">
          OpenTofu/Crossplane IaC Parity, OPA/CEL Policy Engine, eBPF Deep Observability &amp; SLO Burn, RBD/DRBD Live Volume Migration, and SLSA L4 &amp; VEX.
        </p>
      </div>
      <button
        type="button"
        onclick={() => void loadAll()}
        disabled={loading || busy}
        class="inline-flex items-center justify-center rounded-lg border border-gray-300 bg-white px-4 py-2 text-sm font-medium text-gray-700 hover:bg-gray-50 disabled:opacity-50 dark:border-gray-700 dark:bg-gray-800 dark:text-gray-200 dark:hover:bg-gray-700"
      >
        {loading ? 'Refreshing...' : 'Refresh All'}
      </button>
    </div>

    <!-- Summary Cards -->
    <div class="grid grid-cols-2 gap-4 lg:grid-cols-5">
      <div class="rounded-xl border border-gray-200 bg-white p-4 dark:border-gray-800 dark:bg-gray-900">
        <p class="text-xs font-medium uppercase text-gray-500 dark:text-gray-400">IaC Resources</p>
        <p class="mt-1 text-2xl font-semibold text-gray-900 dark:text-white">{iacResources.length}</p>
        <p class="text-xs text-amber-600 dark:text-amber-400">{driftedCount} drifted</p>
      </div>
      <div class="rounded-xl border border-gray-200 bg-white p-4 dark:border-gray-800 dark:bg-gray-900">
        <p class="text-xs font-medium uppercase text-gray-500 dark:text-gray-400">Admission Policies</p>
        <p class="mt-1 text-2xl font-semibold text-gray-900 dark:text-white">{policies.length}</p>
      </div>
      <div class="rounded-xl border border-gray-200 bg-white p-4 dark:border-gray-800 dark:bg-gray-900">
        <p class="text-xs font-medium uppercase text-gray-500 dark:text-gray-400">eBPF Profiles</p>
        <p class="mt-1 text-2xl font-semibold text-gray-900 dark:text-white">{profiles.length}</p>
      </div>
      <div class="rounded-xl border border-gray-200 bg-white p-4 dark:border-gray-800 dark:bg-gray-900">
        <p class="text-xs font-medium uppercase text-gray-500 dark:text-gray-400">Live Migrations</p>
        <p class="mt-1 text-2xl font-semibold text-gray-900 dark:text-white">{migrations.length}</p>
      </div>
      <div class="rounded-xl border border-gray-200 bg-white p-4 dark:border-gray-800 dark:bg-gray-900">
        <p class="text-xs font-medium uppercase text-gray-500 dark:text-gray-400">SLSA / VEX</p>
        <p class="mt-1 text-2xl font-semibold text-gray-900 dark:text-white">
          {attestations.length} / {advisories.length}
        </p>
      </div>
    </div>

    <!-- Banners -->
    {#if loading}
      <div
        role="status"
        class="rounded-lg border border-blue-200 bg-blue-50 px-4 py-3 text-sm text-blue-800 dark:border-blue-900/50 dark:bg-blue-950/40 dark:text-blue-200"
      >
        Loading governance and observability resources...
      </div>
    {/if}

    {#if errorMsg}
      <div
        role="alert"
        class="rounded-lg border border-red-200 bg-red-50 px-4 py-3 text-sm text-red-800 dark:border-red-900/50 dark:bg-red-950/40 dark:text-red-200"
      >
        {errorMsg}
      </div>
    {/if}

    {#if noticeMsg}
      <div
        role="status"
        class="rounded-lg border border-emerald-200 bg-emerald-50 px-4 py-3 text-sm text-emerald-800 dark:border-emerald-900/50 dark:bg-emerald-950/40 dark:text-emerald-200"
      >
        {noticeMsg}
      </div>
    {/if}

    <!-- Tabs -->
    <div role="tablist" aria-label="Governance Operations Modules" class="flex flex-wrap gap-2 border-b border-gray-200 pb-2 dark:border-gray-800">
      {#each tabs as tab}
        <button
          type="button"
          role="tab"
          aria-selected={activeTab === tab.id}
          onclick={() => {
            activeTab = tab.id;
          }}
          class="rounded-lg px-3.5 py-2 text-sm font-medium transition-colors {activeTab === tab.id
            ? 'bg-indigo-600 text-white'
            : 'bg-gray-100 text-gray-700 hover:bg-gray-200 dark:bg-gray-800 dark:text-gray-300 dark:hover:bg-gray-700'}"
        >
          {tab.label}
        </button>
      {/each}
    </div>

    <!-- S81: IaC Parity -->
    {#if activeTab === 'iac'}
      <section aria-label="IaC Parity" class="space-y-6">
        <div class="grid gap-6 lg:grid-cols-2">
          <form
            onsubmit={handleApplyIac}
            class="space-y-4 rounded-xl border border-gray-200 bg-white p-5 dark:border-gray-800 dark:bg-gray-900"
          >
            <h2 class="text-lg font-semibold text-gray-900 dark:text-white">Apply IaC Resource</h2>
            <div class="grid gap-3 sm:grid-cols-2">
              <div>
                <label for="iac-engine" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Engine</label>
                <select
                  id="iac-engine"
                  bind:value={iacEngine}
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                >
                  <option value="open_tofu">open_tofu</option>
                  <option value="crossplane">crossplane</option>
                </select>
              </div>
              <div>
                <label for="iac-api-version" class="block text-xs font-medium text-gray-700 dark:text-gray-300">API Version</label>
                <input
                  id="iac-api-version"
                  type="text"
                  bind:value={iacApiVersion}
                  required
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label for="iac-kind" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Resource Kind</label>
                <input
                  id="iac-kind"
                  type="text"
                  bind:value={iacKind}
                  placeholder="TenantCluster"
                  required
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label for="iac-name" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Resource Name</label>
                <input
                  id="iac-name"
                  type="text"
                  bind:value={iacName}
                  placeholder="prod-eu-1"
                  required
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
            </div>
            <div>
              <label for="iac-hash" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Desired Spec Hash</label>
              <input
                id="iac-hash"
                type="text"
                bind:value={iacDesiredHash}
                placeholder="sha256:..."
                required
                class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <label class="flex items-center gap-2 text-sm text-gray-700 dark:text-gray-300">
              <input type="checkbox" bind:checked={iacAutoReconcile} class="rounded border-gray-300 dark:border-gray-700" />
              Auto-reconcile drift
            </label>
            <button
              type="submit"
              disabled={busy}
              class="rounded-lg bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-500 disabled:opacity-50"
            >
              Apply IaC Resource
            </button>
          </form>

          <form
            onsubmit={handleDetectDrift}
            class="space-y-4 rounded-xl border border-gray-200 bg-white p-5 dark:border-gray-800 dark:bg-gray-900"
          >
            <h2 class="text-lg font-semibold text-gray-900 dark:text-white">Detect IaC Drift</h2>
            <div>
              <label for="drift-resource" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Target Resource</label>
              <select
                id="drift-resource"
                bind:value={driftResourceId}
                class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              >
                <option value="">-- Select resource --</option>
                {#each iacResources as res}
                  <option value={res.id}>{res.resource_kind}/{res.resource_name} ({res.engine})</option>
                {/each}
              </select>
            </div>
            <div>
              <label for="drift-observed" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Observed Spec Hash</label>
              <input
                id="drift-observed"
                type="text"
                bind:value={driftObservedHash}
                placeholder="sha256:..."
                required
                class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <label class="flex items-center gap-2 text-sm text-gray-700 dark:text-gray-300">
              <input type="checkbox" bind:checked={driftApplyFix} class="rounded border-gray-300 dark:border-gray-700" />
              Apply remediation fix if drifted
            </label>
            <button
              type="submit"
              disabled={busy}
              class="rounded-lg bg-amber-600 px-4 py-2 text-sm font-medium text-white hover:bg-amber-500 disabled:opacity-50"
            >
              Run Drift Check
            </button>

            {#if lastDriftCheck}
              <div class="rounded-lg border border-gray-200 bg-gray-50 p-3 text-xs dark:border-gray-700 dark:bg-gray-800">
                <p class="font-semibold text-gray-900 dark:text-white">
                  Drift Result: {lastDriftCheck.drift_detected ? 'DRIFTED' : 'IN SYNC'} ({lastDriftCheck.plan_action})
                </p>
                <p class="text-gray-600 dark:text-gray-300">
                  Applied: {lastDriftCheck.applied ? 'Yes' : 'No'} | Resulting Hash: {lastDriftCheck.resulting_live_spec_hash}
                </p>
              </div>
            {/if}
          </form>
        </div>

        <div class="overflow-x-auto rounded-xl border border-gray-200 bg-white dark:border-gray-800 dark:bg-gray-900">
          <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-800">
            <thead class="bg-gray-50 dark:bg-gray-800/60">
              <tr>
                <th class="px-4 py-3 text-left font-medium text-gray-600 dark:text-gray-300">Engine</th>
                <th class="px-4 py-3 text-left font-medium text-gray-600 dark:text-gray-300">Resource</th>
                <th class="px-4 py-3 text-left font-medium text-gray-600 dark:text-gray-300">Desired / Live Hash</th>
                <th class="px-4 py-3 text-left font-medium text-gray-600 dark:text-gray-300">Status</th>
                <th class="px-4 py-3 text-left font-medium text-gray-600 dark:text-gray-300">Gen</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-gray-200 dark:divide-gray-800">
              {#if iacResources.length === 0}
                <tr>
                  <td colspan="5" class="px-4 py-6 text-center text-gray-500 dark:text-gray-400">
                    No IaC resources tracked yet.
                  </td>
                </tr>
              {:else}
                {#each iacResources as res}
                  <tr>
                    <td class="px-4 py-3 font-mono text-xs text-gray-700 dark:text-gray-300">{res.engine}</td>
                    <td class="px-4 py-3 text-gray-900 dark:text-white">
                      {res.resource_kind}/{res.resource_name}
                      <span class="ml-1 text-xs text-gray-500">({res.api_version})</span>
                    </td>
                    <td class="px-4 py-3 font-mono text-xs text-gray-600 dark:text-gray-400">
                      {res.desired_spec_hash} / {res.live_spec_hash}
                    </td>
                    <td class="px-4 py-3">
                      <span
                        class="inline-flex rounded-full px-2 py-0.5 text-xs font-medium {res.drifted
                          ? 'bg-red-100 text-red-800 dark:bg-red-900/40 dark:text-red-300'
                          : 'bg-emerald-100 text-emerald-800 dark:bg-emerald-900/40 dark:text-emerald-300'}"
                      >
                        {res.drifted ? 'Drifted' : 'Synced'}
                      </span>
                    </td>
                    <td class="px-4 py-3 text-gray-700 dark:text-gray-300">{res.generation}</td>
                  </tr>
                {/each}
              {/if}
            </tbody>
          </table>
        </div>
      </section>
    {/if}

    <!-- S82: Policy Engine -->
    {#if activeTab === 'policy'}
      <section aria-label="Policy Engine" class="space-y-6">
        <div class="grid gap-6 lg:grid-cols-2">
          <form
            onsubmit={handleUpsertPolicy}
            class="space-y-4 rounded-xl border border-gray-200 bg-white p-5 dark:border-gray-800 dark:bg-gray-900"
          >
            <h2 class="text-lg font-semibold text-gray-900 dark:text-white">Upsert Admission Policy</h2>
            <div class="grid gap-3 sm:grid-cols-2">
              <div>
                <label for="pol-name" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Policy Name</label>
                <input
                  id="pol-name"
                  type="text"
                  bind:value={policyName}
                  placeholder="require-signed-images"
                  required
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label for="pol-surface" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Target Surface</label>
                <input
                  id="pol-surface"
                  type="text"
                  bind:value={policySurface}
                  required
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label for="pol-lang" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Policy Language</label>
                <select
                  id="pol-lang"
                  bind:value={policyLang}
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                >
                  <option value="opa_rego">opa_rego</option>
                  <option value="cel">cel</option>
                </select>
              </div>
              <div>
                <label for="pol-enforcement" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Enforcement</label>
                <select
                  id="pol-enforcement"
                  bind:value={policyEnforcement}
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                >
                  <option value="enforce">enforce</option>
                  <option value="dry_run">dry_run</option>
                </select>
              </div>
            </div>
            <div>
              <label for="pol-expr" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Expression</label>
              <textarea
                id="pol-expr"
                rows="3"
                bind:value={policyExpression}
                placeholder="input.signed == true"
                required
                class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 font-mono text-xs dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              ></textarea>
            </div>
            <button
              type="submit"
              disabled={busy}
              class="rounded-lg bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-500 disabled:opacity-50"
            >
              Save Policy
            </button>
          </form>

          <form
            onsubmit={handleEvaluatePolicy}
            class="space-y-4 rounded-xl border border-gray-200 bg-white p-5 dark:border-gray-800 dark:bg-gray-900"
          >
            <h2 class="text-lg font-semibold text-gray-900 dark:text-white">Evaluate Admission Policy</h2>
            <div class="grid gap-3 sm:grid-cols-2">
              <div>
                <label for="eval-policy" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Policy</label>
                <select
                  id="eval-policy"
                  bind:value={evalPolicyId}
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                >
                  <option value="">-- Select policy --</option>
                  {#each policies as pol}
                    <option value={pol.id}>{pol.name} ({pol.language})</option>
                  {/each}
                </select>
              </div>
              <div>
                <label for="eval-surface" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Surface</label>
                <input
                  id="eval-surface"
                  type="text"
                  bind:value={evalSurface}
                  required
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
            </div>
            <div>
              <label for="eval-input" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Input JSON</label>
              <textarea
                id="eval-input"
                rows="3"
                bind:value={evalInputJson}
                class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 font-mono text-xs dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              ></textarea>
            </div>
            <button
              type="submit"
              disabled={busy}
              class="rounded-lg bg-emerald-600 px-4 py-2 text-sm font-medium text-white hover:bg-emerald-500 disabled:opacity-50"
            >
              Evaluate Policy
            </button>

            {#if lastPolicyEval}
              <div class="rounded-lg border border-gray-200 bg-gray-50 p-3 text-xs dark:border-gray-700 dark:bg-gray-800">
                <p class="font-semibold text-gray-900 dark:text-white">
                  Decision: {lastPolicyEval.allowed ? 'ALLOWED' : 'DENIED'} (violated: {lastPolicyEval.violated ? 'yes' : 'no'})
                </p>
                <p class="text-gray-600 dark:text-gray-300">{lastPolicyEval.reason}</p>
              </div>
            {/if}
          </form>
        </div>

        <div class="overflow-x-auto rounded-xl border border-gray-200 bg-white dark:border-gray-800 dark:bg-gray-900">
          <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-800">
            <thead class="bg-gray-50 dark:bg-gray-800/60">
              <tr>
                <th class="px-4 py-3 text-left font-medium text-gray-600 dark:text-gray-300">Name</th>
                <th class="px-4 py-3 text-left font-medium text-gray-600 dark:text-gray-300">Language</th>
                <th class="px-4 py-3 text-left font-medium text-gray-600 dark:text-gray-300">Enforcement</th>
                <th class="px-4 py-3 text-left font-medium text-gray-600 dark:text-gray-300">Surface</th>
                <th class="px-4 py-3 text-left font-medium text-gray-600 dark:text-gray-300">Expression</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-gray-200 dark:divide-gray-800">
              {#if policies.length === 0}
                <tr>
                  <td colspan="5" class="px-4 py-6 text-center text-gray-500 dark:text-gray-400">
                    No admission policies configured.
                  </td>
                </tr>
              {:else}
                {#each policies as pol}
                  <tr>
                    <td class="px-4 py-3 font-medium text-gray-900 dark:text-white">{pol.name}</td>
                    <td class="px-4 py-3 font-mono text-xs text-gray-700 dark:text-gray-300">{pol.language}</td>
                    <td class="px-4 py-3 text-gray-700 dark:text-gray-300">{pol.enforcement}</td>
                    <td class="px-4 py-3 text-gray-700 dark:text-gray-300">{pol.target_surface}</td>
                    <td class="px-4 py-3 font-mono text-xs text-gray-600 dark:text-gray-400">{pol.expression}</td>
                  </tr>
                {/each}
              {/if}
            </tbody>
          </table>
        </div>
      </section>
    {/if}

    <!-- S83: Deep Observability -->
    {#if activeTab === 'observability'}
      <section aria-label="Deep Observability" class="space-y-6">
        <div class="grid gap-6 lg:grid-cols-2">
          <form
            onsubmit={handleRecordProfile}
            class="space-y-4 rounded-xl border border-gray-200 bg-white p-5 dark:border-gray-800 dark:bg-gray-900"
          >
            <h2 class="text-lg font-semibold text-gray-900 dark:text-white">Record eBPF Continuous Profile</h2>
            <div class="grid gap-3 sm:grid-cols-2">
              <div>
                <label for="prof-service" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Service Name</label>
                <input
                  id="prof-service"
                  type="text"
                  bind:value={profService}
                  placeholder="control-plane"
                  required
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label for="prof-type" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Profile Type</label>
                <input
                  id="prof-type"
                  type="text"
                  bind:value={profType}
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label for="prof-trace" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Trace ID</label>
                <input
                  id="prof-trace"
                  type="text"
                  bind:value={profTraceId}
                  required
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label for="prof-span" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Span ID</label>
                <input
                  id="prof-span"
                  type="text"
                  bind:value={profSpanId}
                  required
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label for="prof-cpu" class="block text-xs font-medium text-gray-700 dark:text-gray-300">CPU (ns)</label>
                <input
                  id="prof-cpu"
                  type="number"
                  min="0"
                  bind:value={profCpuNs}
                  required
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label for="prof-frames" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Stack Frames</label>
                <input
                  id="prof-frames"
                  type="text"
                  bind:value={profStackFrames}
                  placeholder="main;dispatch;handle_req"
                  required
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
            </div>
            <button
              type="submit"
              disabled={busy}
              class="rounded-lg bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-500 disabled:opacity-50"
            >
              Record Profile
            </button>
          </form>

          <form
            onsubmit={handleEvaluateSloBurn}
            class="space-y-4 rounded-xl border border-gray-200 bg-white p-5 dark:border-gray-800 dark:bg-gray-900"
          >
            <h2 class="text-lg font-semibold text-gray-900 dark:text-white">Evaluate SLO Burn</h2>
            <div class="grid gap-3 sm:grid-cols-2">
              <div>
                <label for="slo-service" class="block text-xs font-medium text-gray-700 dark:text-gray-300">SLO Service</label>
                <input
                  id="slo-service"
                  type="text"
                  bind:value={sloService}
                  placeholder="control-plane"
                  required
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label for="slo-obj" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Objective (%)</label>
                <input
                  id="slo-obj"
                  type="number"
                  step="0.01"
                  bind:value={sloObjectivePct}
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label for="slo-fast" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Fast Burn Threshold</label>
                <input
                  id="slo-fast"
                  type="number"
                  step="0.1"
                  bind:value={sloFastBurn}
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label for="slo-slow" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Slow Burn Threshold</label>
                <input
                  id="slo-slow"
                  type="number"
                  step="0.1"
                  bind:value={sloSlowBurn}
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label for="slo-window" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Window (min)</label>
                <input
                  id="slo-window"
                  type="number"
                  bind:value={sloWindowMinutes}
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label for="slo-observed" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Observed Error Rate (%)</label>
                <input
                  id="slo-observed"
                  type="number"
                  step="0.001"
                  bind:value={sloObservedErrorPct}
                  placeholder="0.5"
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
            </div>
            <button
              type="submit"
              disabled={busy}
              class="rounded-lg bg-amber-600 px-4 py-2 text-sm font-medium text-white hover:bg-amber-500 disabled:opacity-50"
            >
              Evaluate SLO Burn
            </button>

            {#if lastSloEval && lastSloPolicy}
              <div class="rounded-lg border border-gray-200 bg-gray-50 p-3 text-xs dark:border-gray-700 dark:bg-gray-800">
                <p class="font-semibold text-gray-900 dark:text-white">
                  {lastSloEval.service_name} — Burn Rate: {lastSloEval.burn_rate.toFixed(2)}x
                  (Fast Alert: {lastSloEval.fast_burn_alert ? 'YES' : 'NO'}, Slow Alert: {lastSloEval.slow_burn_alert ? 'YES' : 'NO'})
                </p>
                <p class="text-gray-600 dark:text-gray-300">
                  Budget: {lastSloEval.error_budget_pct}% | Correlated Profiles: {lastSloEval.correlated_profiles.length}
                </p>
              </div>
            {/if}
          </form>
        </div>

        <form
          onsubmit={handleFilterProfiles}
          class="flex flex-wrap items-end gap-3 rounded-xl border border-gray-200 bg-white p-4 dark:border-gray-800 dark:bg-gray-900"
        >
          <div>
            <label for="filter-svc" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Filter Service</label>
            <input
              id="filter-svc"
              type="text"
              bind:value={filterService}
              class="mt-1 rounded-lg border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
            />
          </div>
          <div>
            <label for="filter-trace" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Filter Trace ID</label>
            <input
              id="filter-trace"
              type="text"
              bind:value={filterTraceId}
              class="mt-1 rounded-lg border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
            />
          </div>
          <button
            type="submit"
            disabled={busy}
            class="rounded-lg bg-gray-800 px-3.5 py-1.5 text-sm font-medium text-white hover:bg-gray-700 dark:bg-gray-700 dark:hover:bg-gray-600"
          >
            Filter Profiles
          </button>
        </form>

        <div class="overflow-x-auto rounded-xl border border-gray-200 bg-white dark:border-gray-800 dark:bg-gray-900">
          <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-800">
            <thead class="bg-gray-50 dark:bg-gray-800/60">
              <tr>
                <th class="px-4 py-3 text-left font-medium text-gray-600 dark:text-gray-300">Service</th>
                <th class="px-4 py-3 text-left font-medium text-gray-600 dark:text-gray-300">Trace / Span</th>
                <th class="px-4 py-3 text-left font-medium text-gray-600 dark:text-gray-300">Type</th>
                <th class="px-4 py-3 text-left font-medium text-gray-600 dark:text-gray-300">CPU (ns)</th>
                <th class="px-4 py-3 text-left font-medium text-gray-600 dark:text-gray-300">Stack Frames</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-gray-200 dark:divide-gray-800">
              {#if profiles.length === 0}
                <tr>
                  <td colspan="5" class="px-4 py-6 text-center text-gray-500 dark:text-gray-400">
                    No continuous profiles recorded.
                  </td>
                </tr>
              {:else}
                {#each profiles as prof}
                  <tr>
                    <td class="px-4 py-3 font-medium text-gray-900 dark:text-white">{prof.service_name}</td>
                    <td class="px-4 py-3 font-mono text-xs text-gray-600 dark:text-gray-400">
                      {prof.trace_id} / {prof.span_id}
                    </td>
                    <td class="px-4 py-3 text-gray-700 dark:text-gray-300">{prof.profile_type}</td>
                    <td class="px-4 py-3 text-gray-700 dark:text-gray-300">{prof.cpu_ns}</td>
                    <td class="px-4 py-3 font-mono text-xs text-gray-600 dark:text-gray-400">{prof.stack_frames}</td>
                  </tr>
                {/each}
              {/if}
            </tbody>
          </table>
        </div>
      </section>
    {/if}

    <!-- S84: Live Volume Migration -->
    {#if activeTab === 'migration'}
      <section aria-label="Live Volume Migration" class="space-y-6">
        <div class="grid gap-6 lg:grid-cols-2">
          <form
            onsubmit={handleStartMigration}
            class="space-y-4 rounded-xl border border-gray-200 bg-white p-5 dark:border-gray-800 dark:bg-gray-900"
          >
            <h2 class="text-lg font-semibold text-gray-900 dark:text-white">Start Live Volume Migration</h2>
            <div class="grid gap-3 sm:grid-cols-2">
              <div>
                <label for="mig-workload" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Workload Name</label>
                <input
                  id="mig-workload"
                  type="text"
                  bind:value={migWorkload}
                  placeholder="pg-primary"
                  required
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label for="mig-volume" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Volume Name</label>
                <input
                  id="mig-volume"
                  type="text"
                  bind:value={migVolume}
                  placeholder="vol-pg-01"
                  required
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label for="mig-src" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Source Region</label>
                <input
                  id="mig-src"
                  type="text"
                  bind:value={migSourceRegion}
                  required
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label for="mig-dst" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Target Region</label>
                <input
                  id="mig-dst"
                  type="text"
                  bind:value={migTargetRegion}
                  required
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label for="mig-driver" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Mirror Driver</label>
                <select
                  id="mig-driver"
                  bind:value={migDriver}
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                >
                  <option value="ceph_rbd_mirror">ceph_rbd_mirror</option>
                  <option value="drbd">drbd</option>
                </select>
              </div>
              <div>
                <label for="mig-size" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Volume Size (GB)</label>
                <input
                  id="mig-size"
                  type="number"
                  min="1"
                  bind:value={migSizeGb}
                  required
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
            </div>
            <button
              type="submit"
              disabled={busy}
              class="rounded-lg bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-500 disabled:opacity-50"
            >
              Start Migration
            </button>
          </form>

          <form
            onsubmit={handleCutoverMigration}
            class="space-y-4 rounded-xl border border-gray-200 bg-white p-5 dark:border-gray-800 dark:bg-gray-900"
          >
            <h2 class="text-lg font-semibold text-gray-900 dark:text-white">Cutover Live Migration</h2>
            <div>
              <label for="cutover-mig" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Migration</label>
              <select
                id="cutover-mig"
                bind:value={cutoverMigrationId}
                class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              >
                <option value="">-- Select migration --</option>
                {#each migrations as mig}
                  <option value={mig.id}>{mig.workload_name} / {mig.volume_name} ({mig.status})</option>
                {/each}
              </select>
            </div>
            <div>
              <label for="cutover-lag" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Mirror Lag (bytes)</label>
              <input
                id="cutover-lag"
                type="number"
                min="0"
                bind:value={cutoverLagBytes}
                class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <label class="flex items-center gap-2 text-sm text-gray-700 dark:text-gray-300">
              <input type="checkbox" bind:checked={cutoverInSync} class="rounded border-gray-300 dark:border-gray-700" />
              Mirror in sync
            </label>
            <button
              type="submit"
              disabled={busy}
              class="rounded-lg bg-emerald-600 px-4 py-2 text-sm font-medium text-white hover:bg-emerald-500 disabled:opacity-50"
            >
              Execute Cutover
            </button>
          </form>
        </div>

        <div class="overflow-x-auto rounded-xl border border-gray-200 bg-white dark:border-gray-800 dark:bg-gray-900">
          <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-800">
            <thead class="bg-gray-50 dark:bg-gray-800/60">
              <tr>
                <th class="px-4 py-3 text-left font-medium text-gray-600 dark:text-gray-300">Workload / Volume</th>
                <th class="px-4 py-3 text-left font-medium text-gray-600 dark:text-gray-300">Driver</th>
                <th class="px-4 py-3 text-left font-medium text-gray-600 dark:text-gray-300">Route</th>
                <th class="px-4 py-3 text-left font-medium text-gray-600 dark:text-gray-300">Size / Lag</th>
                <th class="px-4 py-3 text-left font-medium text-gray-600 dark:text-gray-300">Status</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-gray-200 dark:divide-gray-800">
              {#if migrations.length === 0}
                <tr>
                  <td colspan="5" class="px-4 py-6 text-center text-gray-500 dark:text-gray-400">
                    No live volume migrations found.
                  </td>
                </tr>
              {:else}
                {#each migrations as mig}
                  <tr>
                    <td class="px-4 py-3 font-medium text-gray-900 dark:text-white">
                      {mig.workload_name} / {mig.volume_name}
                    </td>
                    <td class="px-4 py-3 font-mono text-xs text-gray-700 dark:text-gray-300">{mig.driver}</td>
                    <td class="px-4 py-3 text-gray-700 dark:text-gray-300">
                      {mig.source_region} &rarr; {mig.target_region}
                    </td>
                    <td class="px-4 py-3 text-gray-700 dark:text-gray-300">
                      {mig.volume_size_gb} GB ({mig.mirror_lag_bytes} B lag)
                    </td>
                    <td class="px-4 py-3 text-gray-700 dark:text-gray-300">
                      {mig.status} ({mig.downtime_ms} ms)
                    </td>
                  </tr>
                {/each}
              {/if}
            </tbody>
          </table>
        </div>
      </section>
    {/if}

    <!-- S87: SLSA L4 & VEX -->
    {#if activeTab === 'slsa'}
      <section aria-label="SLSA L4 and VEX" class="space-y-6">
        <div class="grid gap-6 lg:grid-cols-3">
          <form
            onsubmit={handleRecordSlsa}
            class="space-y-4 rounded-xl border border-gray-200 bg-white p-5 dark:border-gray-800 dark:bg-gray-900"
          >
            <h2 class="text-lg font-semibold text-gray-900 dark:text-white">Record SLSA L4 Attestation</h2>
            <div>
              <label for="slsa-digest" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Artifact Digest</label>
              <input
                id="slsa-digest"
                type="text"
                bind:value={slsaDigest}
                placeholder="sha256:abcd..."
                required
                class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <div>
              <label for="slsa-builder" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Builder ID</label>
              <input
                id="slsa-builder"
                type="text"
                bind:value={slsaBuilderId}
                required
                class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <div>
              <label for="slsa-source" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Source URI</label>
              <input
                id="slsa-source"
                type="text"
                bind:value={slsaSourceUri}
                placeholder="git+https://github.com/org/repo@main"
                required
                class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <div class="space-y-1.5 text-sm text-gray-700 dark:text-gray-300">
              <label class="flex items-center gap-2">
                <input type="checkbox" bind:checked={slsaHermetic} />
                Hermetic build
              </label>
              <label class="flex items-center gap-2">
                <input type="checkbox" bind:checked={slsaReproducible} />
                Reproducible
              </label>
              <label class="flex items-center gap-2">
                <input type="checkbox" bind:checked={slsaTwoPerson} />
                Two-person reviewed
              </label>
            </div>
            <button
              type="submit"
              disabled={busy}
              class="rounded-lg bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-500 disabled:opacity-50"
            >
              Record Attestation
            </button>
          </form>

          <form
            onsubmit={handleRecordVex}
            class="space-y-4 rounded-xl border border-gray-200 bg-white p-5 dark:border-gray-800 dark:bg-gray-900"
          >
            <h2 class="text-lg font-semibold text-gray-900 dark:text-white">Record VEX Advisory</h2>
            <div>
              <label for="vex-digest" class="block text-xs font-medium text-gray-700 dark:text-gray-300">VEX Artifact Digest</label>
              <input
                id="vex-digest"
                type="text"
                bind:value={vexDigest}
                placeholder="sha256:abcd..."
                required
                class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <div>
              <label for="vex-cve" class="block text-xs font-medium text-gray-700 dark:text-gray-300">CVE ID</label>
              <input
                id="vex-cve"
                type="text"
                bind:value={vexCveId}
                placeholder="CVE-2026-1234"
                required
                class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <div>
              <label for="vex-status" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Triage Status</label>
              <select
                id="vex-status"
                bind:value={vexStatus}
                class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              >
                <option value="not_affected">not_affected</option>
                <option value="affected">affected</option>
                <option value="fixed">fixed</option>
              </select>
            </div>
            <div>
              <label for="vex-just" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Justification</label>
              <input
                id="vex-just"
                type="text"
                bind:value={vexJustification}
                placeholder="vulnerable_code_not_in_execute_path"
                class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <button
              type="submit"
              disabled={busy}
              class="rounded-lg bg-amber-600 px-4 py-2 text-sm font-medium text-white hover:bg-amber-500 disabled:opacity-50"
            >
              Record VEX
            </button>
          </form>

          <form
            onsubmit={handleVerifySupplyChain}
            class="space-y-4 rounded-xl border border-gray-200 bg-white p-5 dark:border-gray-800 dark:bg-gray-900"
          >
            <h2 class="text-lg font-semibold text-gray-900 dark:text-white">Verify Supply Chain Gate</h2>
            <div>
              <label for="verify-digest" class="block text-xs font-medium text-gray-700 dark:text-gray-300">Verify Artifact Digest</label>
              <input
                id="verify-digest"
                type="text"
                bind:value={verifyDigest}
                placeholder="sha256:abcd..."
                required
                class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <button
              type="submit"
              disabled={busy}
              class="rounded-lg bg-emerald-600 px-4 py-2 text-sm font-medium text-white hover:bg-emerald-500 disabled:opacity-50"
            >
              Verify Artifact
            </button>

            {#if lastGateDecision}
              <div class="rounded-lg border border-gray-200 bg-gray-50 p-3 text-xs dark:border-gray-700 dark:bg-gray-800">
                <p class="font-semibold text-gray-900 dark:text-white">
                  Gate: {lastGateDecision.allowed ? 'ALLOWED' : 'BLOCKED'} | SLSA L4: {lastGateDecision.slsa_l4_verified ? 'Verified' : 'Unverified'}
                </p>
                <p class="text-gray-600 dark:text-gray-300">{lastGateDecision.reason}</p>
                {#if lastGateDecision.blocking_cves.length > 0}
                  <p class="text-red-600 dark:text-red-400">Blocking CVEs: {lastGateDecision.blocking_cves.join(', ')}</p>
                {/if}
              </div>
            {/if}
          </form>
        </div>

        <div class="grid gap-6 lg:grid-cols-2">
          <div class="overflow-x-auto rounded-xl border border-gray-200 bg-white dark:border-gray-800 dark:bg-gray-900">
            <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-800">
              <thead class="bg-gray-50 dark:bg-gray-800/60">
                <tr>
                  <th class="px-4 py-3 text-left font-medium text-gray-600 dark:text-gray-300">Digest</th>
                  <th class="px-4 py-3 text-left font-medium text-gray-600 dark:text-gray-300">Level</th>
                  <th class="px-4 py-3 text-left font-medium text-gray-600 dark:text-gray-300">Source</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-gray-200 dark:divide-gray-800">
                {#if attestations.length === 0}
                  <tr>
                    <td colspan="3" class="px-4 py-6 text-center text-gray-500 dark:text-gray-400">
                      No SLSA L4 attestations recorded in this session.
                    </td>
                  </tr>
                {:else}
                  {#each attestations as att}
                    <tr>
                      <td class="px-4 py-3 font-mono text-xs text-gray-900 dark:text-white">{att.artifact_digest}</td>
                      <td class="px-4 py-3 text-gray-700 dark:text-gray-300">L{att.slsa_level}</td>
                      <td class="px-4 py-3 text-xs text-gray-600 dark:text-gray-400">{att.source_uri}</td>
                    </tr>
                  {/each}
                {/if}
              </tbody>
            </table>
          </div>

          <div class="overflow-x-auto rounded-xl border border-gray-200 bg-white dark:border-gray-800 dark:bg-gray-900">
            <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-800">
              <thead class="bg-gray-50 dark:bg-gray-800/60">
                <tr>
                  <th class="px-4 py-3 text-left font-medium text-gray-600 dark:text-gray-300">CVE</th>
                  <th class="px-4 py-3 text-left font-medium text-gray-600 dark:text-gray-300">Status</th>
                  <th class="px-4 py-3 text-left font-medium text-gray-600 dark:text-gray-300">Digest</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-gray-200 dark:divide-gray-800">
                {#if advisories.length === 0}
                  <tr>
                    <td colspan="3" class="px-4 py-6 text-center text-gray-500 dark:text-gray-400">
                      No VEX advisories recorded in this session.
                    </td>
                  </tr>
                {:else}
                  {#each advisories as adv}
                    <tr>
                      <td class="px-4 py-3 font-medium text-gray-900 dark:text-white">{adv.cve_id}</td>
                      <td class="px-4 py-3 text-gray-700 dark:text-gray-300">{adv.status}</td>
                      <td class="px-4 py-3 font-mono text-xs text-gray-600 dark:text-gray-400">{adv.artifact_digest}</td>
                    </tr>
                  {/each}
                {/if}
              </tbody>
            </table>
          </div>
        </div>
      </section>
    {/if}
  </div>
</DashboardLayout>

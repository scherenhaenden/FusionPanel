<script lang="ts">
  import { onMount } from 'svelte';
  import DashboardLayout from '$lib/components/layout/DashboardLayout.svelte';
  import { v3v4Api } from '$lib/api/v3v4';
  import { extractErrorMessage } from '$lib/utils/error';
  import type {
    AirgapBundle,
    ConfidentialEnclave,
    EbpfBlockedEvent,
    EbpfPolicyMode,
    EbpfRuntimePolicy,
    ForensicsSnapshot,
    KernelLivepatchRecord,
    NodeDrainOperation,
    OfflineSyncReceipt,
    PqKemAlgorithm,
    PqSpiffeCertRotation,
    PqTlsPolicy,
    SiemConnector,
    SiemPlatform,
    TeeArchitecture,
    TeeAttestationReport,
  } from '$lib/types/v3v4';

  type TabId = 'livepatch' | 'siem' | 'pq' | 'tee' | 'airgap' | 'ebpf';

  const TABS: Array<{ id: TabId; label: string; badge: string }> = [
    { id: 'livepatch', label: 'Livepatch & Drains', badge: 'S67' },
    { id: 'siem', label: 'SIEM & Forensics', badge: 'S68' },
    { id: 'pq', label: 'Post-Quantum Crypto', badge: 'S71' },
    { id: 'tee', label: 'Confidential TEE', badge: 'S72' },
    { id: 'airgap', label: 'Airgap Sync', badge: 'S73' },
    { id: 'ebpf', label: 'eBPF Guard', badge: 'S74' },
  ];

  let activeTab = $state<TabId>('livepatch');
  let isLoading = $state(true);
  let isSubmitting = $state(false);
  let apiError = $state<string | null>(null);
  let notice = $state<string | null>(null);

  // Loaded data
  let livepatches = $state<KernelLivepatchRecord[]>([]);
  let drains = $state<NodeDrainOperation[]>([]);
  let siemConnectors = $state<SiemConnector[]>([]);
  let forensicsSnapshots = $state<ForensicsSnapshot[]>([]);
  let pqPolicy = $state<PqTlsPolicy | null>(null);
  let pqRotations = $state<PqSpiffeCertRotation[]>([]);
  let enclaves = $state<ConfidentialEnclave[]>([]);
  let attestationReports = $state<TeeAttestationReport[]>([]);
  let airgapBundles = $state<AirgapBundle[]>([]);
  let syncReceipts = $state<OfflineSyncReceipt[]>([]);
  let ebpfPolicies = $state<EbpfRuntimePolicy[]>([]);
  let ebpfEvents = $state<EbpfBlockedEvent[]>([]);

  // S67: Livepatch & Drain form state
  let lpNodeName = $state('');
  let lpKernelVersion = $state('');
  let lpPatchId = $state('');
  let lpCveIds = $state('');
  let lpRebootRequired = $state(false);

  let drainNodeName = $state('');
  let drainReason = $state('');
  let drainWorkloads = $state('0');

  let completeDrainId = $state('');
  let completeDrainPassed = $state(true);
  let completeDrainSummary = $state('');

  // S68: SIEM & Forensics form state
  let siemName = $state('');
  let siemPlatform = $state<SiemPlatform>('splunk');
  let siemEndpoint = $state('');
  let siemOcsfVersion = $state('1.1.0');
  let siemAuthToken = $state('');

  let snapWorkloadId = $state('');
  let snapIncidentRef = $state('');
  let snapMemoryPayload = $state('');
  let snapDiskPayload = $state('');
  let snapLegalHoldUntil = $state('2027-12-31T00:00:00Z');

  // S71: PQ Crypto form state
  let pqKemAlg = $state<PqKemAlgorithm>('ml_kem768_x25519');
  let pqRequireHybrid = $state(true);
  let pqAllowClassical = $state(false);
  let pqMinTlsVersion = $state('1.3');

  let rotSpiffeId = $state('');
  let rotKemAlg = $state<PqKemAlgorithm>('ml_kem768_x25519');
  let rotPrevSerial = $state('');
  let rotNewSerial = $state('');

  // S72: Confidential TEE form state
  let teeName = $state('');
  let teeArch = $state<TeeArchitecture>('amd_sev_snp');
  let teeExpectedMeas = $state('');
  let teeSecretRef = $state('');

  let attestEnclaveId = $state('');
  let attestObservedMeas = $state('');
  let attestSigValid = $state(true);
  let attestTcbVersion = $state('');

  // S73: Airgap Sync form state
  let agBundleName = $state('');
  let agSourceCluster = $state('');
  let agTargetCluster = $state('');
  let agPayloadJson = $state('{"policies":[]}');
  let agSigningKeyId = $state('');

  let importBundleId = $state('');
  let importPayloadSha = $state('');
  let importSignatureSha = $state('');
  let importByNode = $state('');

  // S74: eBPF Guard form state
  let ebpfWorkloadId = $state('');
  let ebpfMode = $state<EbpfPolicyMode>('enforce');
  let ebpfBlockedSyscalls = $state('ptrace, kexec_load');
  let ebpfAllowedSpiffe = $state('');
  let ebpfL7Methods = $state('GET, POST');

  let evWorkloadId = $state('');
  let evSyscall = $state('');
  let evPeerSpiffe = $state('');
  let evL7Method = $state('');

  function parseCsv(raw: string): string[] {
    return raw
      .split(',')
      .map((s) => s.trim())
      .filter(Boolean);
  }

  function clearBanners() {
    apiError = null;
    notice = null;
  }

  async function loadAll() {
    isLoading = true;
    apiError = null;
    try {
      const results = await Promise.allSettled([
        v3v4Api.listLivepatches(),
        v3v4Api.listSiemConnectors(),
        v3v4Api.listForensicsSnapshots(),
        v3v4Api.getPqTlsPolicy(),
        v3v4Api.listPqSpiffeRotations(),
        v3v4Api.listConfidentialEnclaves(),
        v3v4Api.listAirgapBundles(),
        v3v4Api.listEbpfPolicies(),
      ]);

      const errors: string[] = [];

      if (results[0].status === 'fulfilled') {
        livepatches = results[0].value.livepatches ?? [];
      } else {
        errors.push(extractErrorMessage(results[0].reason, 'Failed to load livepatches'));
      }

      if (results[1].status === 'fulfilled') {
        siemConnectors = results[1].value.connectors ?? [];
      } else {
        errors.push(extractErrorMessage(results[1].reason, 'Failed to load SIEM connectors'));
      }

      if (results[2].status === 'fulfilled') {
        forensicsSnapshots = results[2].value.snapshots ?? [];
      } else {
        errors.push(extractErrorMessage(results[2].reason, 'Failed to load forensics snapshots'));
      }

      if (results[3].status === 'fulfilled') {
        const policy = results[3].value.policy ?? null;
        pqPolicy = policy;
        if (policy) {
          pqKemAlg = policy.kem_algorithm;
          pqRequireHybrid = policy.require_hybrid_pq;
          pqAllowClassical = policy.allow_classical_fallback;
          pqMinTlsVersion = policy.min_tls_version;
        }
      } else {
        errors.push(extractErrorMessage(results[3].reason, 'Failed to load PQ TLS policy'));
      }

      if (results[4].status === 'fulfilled') {
        pqRotations = results[4].value.rotations ?? [];
      } else {
        errors.push(extractErrorMessage(results[4].reason, 'Failed to load PQ SPIFFE rotations'));
      }

      if (results[5].status === 'fulfilled') {
        enclaves = results[5].value.enclaves ?? [];
        if (!attestEnclaveId && enclaves.length > 0) {
          attestEnclaveId = enclaves[0].id;
        }
      } else {
        errors.push(extractErrorMessage(results[5].reason, 'Failed to load confidential enclaves'));
      }

      if (results[6].status === 'fulfilled') {
        airgapBundles = results[6].value.bundles ?? [];
        if (!importBundleId && airgapBundles.length > 0) {
          importBundleId = airgapBundles[0].id;
        }
      } else {
        errors.push(extractErrorMessage(results[6].reason, 'Failed to load airgap bundles'));
      }

      if (results[7].status === 'fulfilled') {
        ebpfPolicies = results[7].value.policies ?? [];
      } else {
        errors.push(extractErrorMessage(results[7].reason, 'Failed to load eBPF policies'));
      }

      if (errors.length > 0) {
        apiError = errors.join('; ');
      }
    } finally {
      isLoading = false;
    }
  }

  onMount(() => {
    void loadAll();
  });

  // S67 Handlers
  async function handleApplyLivepatch(e: SubmitEvent) {
    e.preventDefault();
    clearBanners();
    isSubmitting = true;
    try {
      const res = await v3v4Api.applyLivepatch({
        node_name: lpNodeName.trim(),
        kernel_version: lpKernelVersion.trim(),
        patch_id: lpPatchId.trim(),
        cve_ids: parseCsv(lpCveIds),
        reboot_required: lpRebootRequired,
      });
      livepatches = [res.livepatch, ...livepatches];
      notice = `Applied livepatch ${res.livepatch.patch_id} on ${res.livepatch.node_name}.`;
      lpNodeName = '';
      lpKernelVersion = '';
      lpPatchId = '';
      lpCveIds = '';
      lpRebootRequired = false;
    } catch (err) {
      apiError = extractErrorMessage(err, 'Failed to apply livepatch');
    } finally {
      isSubmitting = false;
    }
  }

  async function handleStartDrain(e: SubmitEvent) {
    e.preventDefault();
    clearBanners();
    isSubmitting = true;
    try {
      const res = await v3v4Api.startNodeDrain({
        node_name: drainNodeName.trim(),
        reason: drainReason.trim(),
        workloads_evacuated: Number(drainWorkloads) || 0,
      });
      drains = [res.drain, ...drains];
      completeDrainId = res.drain.id;
      notice = `Started drain ${res.drain.id} for node ${res.drain.node_name}.`;
      drainNodeName = '';
      drainReason = '';
      drainWorkloads = '0';
    } catch (err) {
      apiError = extractErrorMessage(err, 'Failed to start node drain');
    } finally {
      isSubmitting = false;
    }
  }

  async function handleCompleteDrain(e: SubmitEvent) {
    e.preventDefault();
    clearBanners();
    isSubmitting = true;
    try {
      const res = await v3v4Api.completeNodeDrain(completeDrainId.trim(), {
        health_gate_passed: completeDrainPassed,
        health_summary: completeDrainSummary.trim(),
      });
      const exists = drains.some((d) => d.id === res.drain.id);
      drains = exists
        ? drains.map((d) => (d.id === res.drain.id ? res.drain : d))
        : [res.drain, ...drains];
      notice = `Completed drain ${res.drain.id} (${res.drain.status}).`;
      completeDrainSummary = '';
    } catch (err) {
      apiError = extractErrorMessage(err, 'Failed to complete node drain');
    } finally {
      isSubmitting = false;
    }
  }

  // S68 Handlers
  async function handleConfigureSiem(e: SubmitEvent) {
    e.preventDefault();
    clearBanners();
    isSubmitting = true;
    const token = siemAuthToken;
    siemAuthToken = '';
    try {
      const res = await v3v4Api.configureSiemConnector({
        name: siemName.trim(),
        platform: siemPlatform,
        endpoint_url: siemEndpoint.trim(),
        ocsf_version: siemOcsfVersion.trim() || undefined,
        auth_token: token,
      });
      siemConnectors = [res.connector, ...siemConnectors];
      notice = `Configured SIEM connector ${res.connector.name} (${res.connector.platform}).`;
      siemName = '';
      siemEndpoint = '';
    } catch (err) {
      apiError = extractErrorMessage(err, 'Failed to configure SIEM connector');
    } finally {
      isSubmitting = false;
    }
  }

  async function handleLockSnapshot(e: SubmitEvent) {
    e.preventDefault();
    clearBanners();
    isSubmitting = true;
    try {
      const res = await v3v4Api.lockForensicsSnapshot({
        workload_id: snapWorkloadId.trim(),
        incident_ref: snapIncidentRef.trim(),
        memory_payload: snapMemoryPayload,
        disk_payload: snapDiskPayload,
        legal_hold_until: snapLegalHoldUntil.trim(),
      });
      forensicsSnapshots = [res.snapshot, ...forensicsSnapshots];
      notice = `Locked immutable forensics snapshot for ${res.snapshot.workload_id} (${res.snapshot.incident_ref}).`;
      snapWorkloadId = '';
      snapIncidentRef = '';
      snapMemoryPayload = '';
      snapDiskPayload = '';
    } catch (err) {
      apiError = extractErrorMessage(err, 'Failed to lock forensics snapshot');
    } finally {
      isSubmitting = false;
    }
  }

  // S71 Handlers
  async function handleUpsertPqPolicy(e: SubmitEvent) {
    e.preventDefault();
    clearBanners();
    isSubmitting = true;
    try {
      const res = await v3v4Api.upsertPqTlsPolicy({
        kem_algorithm: pqKemAlg,
        require_hybrid_pq: pqRequireHybrid,
        allow_classical_fallback: pqAllowClassical,
        min_tls_version: pqMinTlsVersion.trim() || '1.3',
      });
      pqPolicy = res.policy;
      notice = `Updated PQ-mTLS policy (${res.policy.kem_algorithm}).`;
    } catch (err) {
      apiError = extractErrorMessage(err, 'Failed to update PQ TLS policy');
    } finally {
      isSubmitting = false;
    }
  }

  async function handleRotateSpiffe(e: SubmitEvent) {
    e.preventDefault();
    clearBanners();
    isSubmitting = true;
    try {
      const res = await v3v4Api.rotatePqSpiffeCert({
        spiffe_id: rotSpiffeId.trim(),
        kem_algorithm: rotKemAlg,
        previous_serial: rotPrevSerial.trim(),
        new_serial: rotNewSerial.trim(),
      });
      pqRotations = [res.rotation, ...pqRotations];
      notice = `Rotated PQ SPIFFE cert for ${res.rotation.spiffe_id}.`;
      rotSpiffeId = '';
      rotPrevSerial = '';
      rotNewSerial = '';
    } catch (err) {
      apiError = extractErrorMessage(err, 'Failed to rotate PQ SPIFFE certificate');
    } finally {
      isSubmitting = false;
    }
  }

  // S72 Handlers
  async function handleRegisterEnclave(e: SubmitEvent) {
    e.preventDefault();
    clearBanners();
    isSubmitting = true;
    try {
      const res = await v3v4Api.registerConfidentialEnclave({
        name: teeName.trim(),
        architecture: teeArch,
        expected_measurement: teeExpectedMeas.trim(),
        sealed_secret_ref: teeSecretRef.trim(),
      });
      enclaves = [res.enclave, ...enclaves];
      attestEnclaveId = res.enclave.id;
      notice = `Registered confidential enclave ${res.enclave.name} (${res.enclave.architecture}).`;
      teeName = '';
      teeExpectedMeas = '';
      teeSecretRef = '';
    } catch (err) {
      apiError = extractErrorMessage(err, 'Failed to register confidential enclave');
    } finally {
      isSubmitting = false;
    }
  }

  async function handleAttestEnclave(e: SubmitEvent) {
    e.preventDefault();
    clearBanners();
    isSubmitting = true;
    try {
      const res = await v3v4Api.attestConfidentialEnclave(attestEnclaveId.trim(), {
        observed_measurement: attestObservedMeas.trim(),
        quote_signature_valid: attestSigValid,
        tcb_version: attestTcbVersion.trim(),
      });
      enclaves = enclaves.map((enc) => (enc.id === res.enclave.id ? res.enclave : enc));
      attestationReports = [res.report, ...attestationReports];
      notice = res.report.verified
        ? `Attestation verified for enclave ${res.enclave.name}.`
        : `Attestation failed for enclave ${res.enclave.name}: ${res.report.failure_reason ?? 'mismatch'}.`;
      attestObservedMeas = '';
      attestTcbVersion = '';
    } catch (err) {
      apiError = extractErrorMessage(err, 'Failed to attest confidential enclave');
    } finally {
      isSubmitting = false;
    }
  }

  // S73 Handlers
  async function handleExportBundle(e: SubmitEvent) {
    e.preventDefault();
    clearBanners();
    isSubmitting = true;
    try {
      const res = await v3v4Api.exportAirgapBundle({
        bundle_name: agBundleName.trim(),
        source_cluster: agSourceCluster.trim(),
        target_cluster: agTargetCluster.trim(),
        payload_json: agPayloadJson,
        signing_key_id: agSigningKeyId.trim(),
      });
      airgapBundles = [res.bundle, ...airgapBundles];
      importBundleId = res.bundle.id;
      importPayloadSha = res.bundle.payload_sha256;
      importSignatureSha = res.bundle.signature_sha256;
      notice = `Exported airgap bundle ${res.bundle.bundle_name}.`;
      agBundleName = '';
      agSourceCluster = '';
      agTargetCluster = '';
      agSigningKeyId = '';
    } catch (err) {
      apiError = extractErrorMessage(err, 'Failed to export airgap bundle');
    } finally {
      isSubmitting = false;
    }
  }

  async function handleImportBundle(e: SubmitEvent) {
    e.preventDefault();
    clearBanners();
    isSubmitting = true;
    try {
      const res = await v3v4Api.importAirgapBundle(importBundleId.trim(), {
        observed_payload_sha256: importPayloadSha.trim(),
        observed_signature_sha256: importSignatureSha.trim(),
        imported_by_node: importByNode.trim(),
      });
      airgapBundles = airgapBundles.map((b) => (b.id === res.bundle.id ? res.bundle : b));
      syncReceipts = [res.receipt, ...syncReceipts];
      notice = `Imported airgap bundle ${res.bundle.bundle_name} (${res.receipt.status}).`;
      importByNode = '';
    } catch (err) {
      apiError = extractErrorMessage(err, 'Failed to import airgap bundle');
    } finally {
      isSubmitting = false;
    }
  }

  // S74 Handlers
  async function handleUpsertEbpfPolicy(e: SubmitEvent) {
    e.preventDefault();
    clearBanners();
    isSubmitting = true;
    try {
      const res = await v3v4Api.upsertEbpfPolicy({
        workload_id: ebpfWorkloadId.trim(),
        mode: ebpfMode,
        blocked_syscalls: parseCsv(ebpfBlockedSyscalls),
        allowed_spiffe_ids: parseCsv(ebpfAllowedSpiffe),
        l7_allowed_methods: parseCsv(ebpfL7Methods),
      });
      const exists = ebpfPolicies.some((p) => p.id === res.policy.id);
      ebpfPolicies = exists
        ? ebpfPolicies.map((p) => (p.id === res.policy.id ? res.policy : p))
        : [res.policy, ...ebpfPolicies];
      notice = `Saved eBPF policy for ${res.policy.workload_id} (${res.policy.mode}).`;
      ebpfWorkloadId = '';
    } catch (err) {
      apiError = extractErrorMessage(err, 'Failed to save eBPF policy');
    } finally {
      isSubmitting = false;
    }
  }

  async function handleRecordEbpfEvent(e: SubmitEvent) {
    e.preventDefault();
    clearBanners();
    isSubmitting = true;
    try {
      const res = await v3v4Api.recordEbpfEvent({
        workload_id: evWorkloadId.trim(),
        syscall_name: evSyscall.trim(),
        peer_spiffe_id: evPeerSpiffe.trim() || null,
        l7_method: evL7Method.trim() || null,
      });
      ebpfEvents = [res.event, ...ebpfEvents];
      notice = `Recorded eBPF event for ${res.event.workload_id}: ${res.event.syscall_name} (${res.event.blocked ? 'blocked' : 'audited'}).`;
      evWorkloadId = '';
      evSyscall = '';
      evPeerSpiffe = '';
      evL7Method = '';
    } catch (err) {
      apiError = extractErrorMessage(err, 'Failed to record eBPF event');
    } finally {
      isSubmitting = false;
    }
  }

  const inputClass =
    'w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 placeholder-gray-400 focus:border-indigo-500 focus:outline-none dark:border-gray-700 dark:bg-gray-950 dark:text-white dark:placeholder-gray-500';
  const labelClass = 'block text-xs font-medium text-gray-700 dark:text-gray-300 mb-1';
  const cardClass =
    'rounded-xl border border-gray-200 bg-white p-5 shadow-sm dark:border-gray-800 dark:bg-gray-900';
  const btnPrimary =
    'inline-flex items-center justify-center rounded-lg bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-500 disabled:opacity-50';
</script>

<DashboardLayout>
  <div class="space-y-6">
    <!-- Header -->
    <div class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
      <div>
        <h1 class="text-2xl font-bold text-gray-900 dark:text-white">Fleet &amp; PQ Security</h1>
        <p class="mt-1 text-sm text-gray-600 dark:text-gray-400">
          Kernel Livepatching &amp; Drains, SIEM &amp; Immutable Forensics, Post-Quantum TLS &amp; SPIFFE,
          Confidential TEE Enclaves, Airgap Sync, and eBPF Guard.
        </p>
      </div>
      <button
        type="button"
        onclick={() => void loadAll()}
        disabled={isLoading}
        class="inline-flex items-center rounded-lg border border-gray-300 bg-white px-3.5 py-2 text-sm font-medium text-gray-700 hover:bg-gray-50 disabled:opacity-50 dark:border-gray-700 dark:bg-gray-900 dark:text-gray-200 dark:hover:bg-gray-800"
      >
        {isLoading ? 'Refreshing...' : 'Refresh All'}
      </button>
    </div>

    <!-- Summary KPIs -->
    <div class="grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-6">
      <div class="rounded-xl border border-gray-200 bg-white p-3.5 dark:border-gray-800 dark:bg-gray-900">
        <div class="text-xs text-gray-500 dark:text-gray-400">Livepatches</div>
        <div class="mt-1 text-xl font-semibold text-gray-900 dark:text-white">{livepatches.length}</div>
      </div>
      <div class="rounded-xl border border-gray-200 bg-white p-3.5 dark:border-gray-800 dark:bg-gray-900">
        <div class="text-xs text-gray-500 dark:text-gray-400">SIEM / Snapshots</div>
        <div class="mt-1 text-xl font-semibold text-gray-900 dark:text-white">
          {siemConnectors.length} / {forensicsSnapshots.length}
        </div>
      </div>
      <div class="rounded-xl border border-gray-200 bg-white p-3.5 dark:border-gray-800 dark:bg-gray-900">
        <div class="text-xs text-gray-500 dark:text-gray-400">PQ KEM</div>
        <div class="mt-1 truncate text-sm font-semibold text-gray-900 dark:text-white">
          {pqPolicy ? pqPolicy.kem_algorithm : 'Not configured'}
        </div>
      </div>
      <div class="rounded-xl border border-gray-200 bg-white p-3.5 dark:border-gray-800 dark:bg-gray-900">
        <div class="text-xs text-gray-500 dark:text-gray-400">TEE Enclaves</div>
        <div class="mt-1 text-xl font-semibold text-gray-900 dark:text-white">{enclaves.length}</div>
      </div>
      <div class="rounded-xl border border-gray-200 bg-white p-3.5 dark:border-gray-800 dark:bg-gray-900">
        <div class="text-xs text-gray-500 dark:text-gray-400">Airgap Bundles</div>
        <div class="mt-1 text-xl font-semibold text-gray-900 dark:text-white">{airgapBundles.length}</div>
      </div>
      <div class="rounded-xl border border-gray-200 bg-white p-3.5 dark:border-gray-800 dark:bg-gray-900">
        <div class="text-xs text-gray-500 dark:text-gray-400">eBPF Policies</div>
        <div class="mt-1 text-xl font-semibold text-gray-900 dark:text-white">{ebpfPolicies.length}</div>
      </div>
    </div>

    <!-- Banners -->
    {#if isLoading}
      <div
        role="status"
        class="rounded-lg border border-blue-200 bg-blue-50 px-4 py-3 text-sm text-blue-800 dark:border-blue-900/60 dark:bg-blue-950/40 dark:text-blue-200"
      >
        Loading Fleet &amp; PQ Security state...
      </div>
    {/if}

    {#if apiError}
      <div
        role="alert"
        class="rounded-lg border border-red-200 bg-red-50 px-4 py-3 text-sm text-red-800 dark:border-red-900/60 dark:bg-red-950/40 dark:text-red-200"
      >
        {apiError}
      </div>
    {/if}

    {#if notice}
      <div
        role="status"
        class="rounded-lg border border-emerald-200 bg-emerald-50 px-4 py-3 text-sm text-emerald-800 dark:border-emerald-900/60 dark:bg-emerald-950/40 dark:text-emerald-200"
      >
        {notice}
      </div>
    {/if}

    <!-- Tabs -->
    <div
      role="tablist"
      aria-label="Fleet & PQ Security Modules"
      class="flex flex-wrap gap-2 border-b border-gray-200 pb-3 dark:border-gray-800"
    >
      {#each TABS as tab}
        <button
          type="button"
          role="tab"
          aria-selected={activeTab === tab.id}
          onclick={() => {
            activeTab = tab.id;
            clearBanners();
          }}
          class="inline-flex items-center gap-2 rounded-lg px-3.5 py-2 text-sm font-medium transition-colors {activeTab ===
          tab.id
            ? 'bg-indigo-600 text-white'
            : 'bg-gray-100 text-gray-700 hover:bg-gray-200 dark:bg-gray-800 dark:text-gray-300 dark:hover:bg-gray-700'}"
        >
          <span>{tab.label}</span>
          <span
            class="rounded px-1.5 py-0.5 text-[10px] font-semibold {activeTab === tab.id
              ? 'bg-indigo-500 text-white'
              : 'bg-gray-200 text-gray-600 dark:bg-gray-700 dark:text-gray-300'}"
          >
            {tab.badge}
          </span>
        </button>
      {/each}
    </div>

    <!-- S67: Kernel Livepatch & Drains -->
    {#if activeTab === 'livepatch'}
      <div class="grid gap-6 lg:grid-cols-2">
        <form onsubmit={handleApplyLivepatch} class={cardClass}>
          <h2 class="text-base font-semibold text-gray-900 dark:text-white">Apply Kernel Livepatch</h2>
          <div class="mt-4 grid gap-3 sm:grid-cols-2">
            <div>
              <label for="lp-node" class={labelClass}>Node Name</label>
              <input id="lp-node" bind:value={lpNodeName} required placeholder="node-eu-1" class={inputClass} />
            </div>
            <div>
              <label for="lp-kernel" class={labelClass}>Kernel Version</label>
              <input id="lp-kernel" bind:value={lpKernelVersion} required placeholder="6.8.0-45-generic" class={inputClass} />
            </div>
            <div>
              <label for="lp-patch" class={labelClass}>Patch ID</label>
              <input id="lp-patch" bind:value={lpPatchId} required placeholder="lp-2026-12-01" class={inputClass} />
            </div>
            <div>
              <label for="lp-cves" class={labelClass}>CVE IDs (comma-separated)</label>
              <input id="lp-cves" bind:value={lpCveIds} placeholder="CVE-2026-1234, CVE-2026-5678" class={inputClass} />
            </div>
          </div>
          <div class="mt-3 flex items-center gap-2">
            <input
              id="lp-reboot"
              type="checkbox"
              bind:checked={lpRebootRequired}
              class="h-4 w-4 rounded border-gray-300 text-indigo-600 dark:border-gray-700 dark:bg-gray-950"
            />
            <label for="lp-reboot" class="text-sm text-gray-700 dark:text-gray-300">Reboot required</label>
          </div>
          <div class="mt-4">
            <button type="submit" disabled={isSubmitting} class={btnPrimary}>Apply Livepatch</button>
          </div>
        </form>

        <div class="space-y-6">
          <form onsubmit={handleStartDrain} class={cardClass}>
            <h2 class="text-base font-semibold text-gray-900 dark:text-white">Start Rolling Node Drain</h2>
            <div class="mt-4 grid gap-3 sm:grid-cols-3">
              <div>
                <label for="drain-node" class={labelClass}>Node Name</label>
                <input id="drain-node" bind:value={drainNodeName} required placeholder="node-eu-1" class={inputClass} />
              </div>
              <div>
                <label for="drain-reason" class={labelClass}>Reason</label>
                <input id="drain-reason" bind:value={drainReason} required placeholder="kernel-upgrade" class={inputClass} />
              </div>
              <div>
                <label for="drain-workloads" class={labelClass}>Workloads Evacuated</label>
                <input id="drain-workloads" type="number" min="0" bind:value={drainWorkloads} class={inputClass} />
              </div>
            </div>
            <div class="mt-4">
              <button type="submit" disabled={isSubmitting} class={btnPrimary}>Start Drain</button>
            </div>
          </form>

          <form onsubmit={handleCompleteDrain} class={cardClass}>
            <h2 class="text-base font-semibold text-gray-900 dark:text-white">Complete Node Drain</h2>
            <div class="mt-4 grid gap-3 sm:grid-cols-2">
              <div>
                <label for="complete-drain-id" class={labelClass}>Drain ID</label>
                <input id="complete-drain-id" bind:value={completeDrainId} required placeholder="drain-1" class={inputClass} />
              </div>
              <div>
                <label for="complete-drain-summary" class={labelClass}>Health Summary</label>
                <input
                  id="complete-drain-summary"
                  bind:value={completeDrainSummary}
                  required
                  placeholder="All pods healthy"
                  class={inputClass}
                />
              </div>
            </div>
            <div class="mt-3 flex items-center gap-2">
              <input
                id="complete-drain-passed"
                type="checkbox"
                bind:checked={completeDrainPassed}
                class="h-4 w-4 rounded border-gray-300 text-indigo-600 dark:border-gray-700 dark:bg-gray-950"
              />
              <label for="complete-drain-passed" class="text-sm text-gray-700 dark:text-gray-300">
                Health gate passed
              </label>
            </div>
            <div class="mt-4">
              <button type="submit" disabled={isSubmitting} class={btnPrimary}>Complete Drain</button>
            </div>
          </form>
        </div>
      </div>

      <!-- Livepatches Table -->
      <div class={cardClass}>
        <h3 class="text-base font-semibold text-gray-900 dark:text-white">Applied Kernel Livepatches</h3>
        <div class="mt-3 overflow-x-auto">
          <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-800">
            <thead class="text-left text-xs uppercase text-gray-500 dark:text-gray-400">
              <tr>
                <th class="py-2 pr-4">Node</th>
                <th class="py-2 pr-4">Kernel</th>
                <th class="py-2 pr-4">Patch ID</th>
                <th class="py-2 pr-4">CVEs</th>
                <th class="py-2 pr-4">Reboot</th>
                <th class="py-2">Status</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-gray-200 dark:divide-gray-800">
              {#if livepatches.length === 0}
                <tr><td colspan="6" class="py-4 text-center text-gray-500">No livepatches recorded.</td></tr>
              {:else}
                {#each livepatches as lp}
                  <tr>
                    <td class="py-2 pr-4 font-medium text-gray-900 dark:text-white">{lp.node_name}</td>
                    <td class="py-2 pr-4 text-gray-600 dark:text-gray-300">{lp.kernel_version}</td>
                    <td class="py-2 pr-4 font-mono text-xs text-gray-700 dark:text-gray-300">{lp.patch_id}</td>
                    <td class="py-2 pr-4 text-gray-600 dark:text-gray-300">{lp.cve_ids.join(', ') || '—'}</td>
                    <td class="py-2 pr-4 text-gray-600 dark:text-gray-300">{lp.reboot_required ? 'Yes' : 'No'}</td>
                    <td class="py-2"><span class="rounded bg-emerald-100 px-2 py-0.5 text-xs text-emerald-800 dark:bg-emerald-900/40 dark:text-emerald-300">{lp.status}</span></td>
                  </tr>
                {/each}
              {/if}
            </tbody>
          </table>
        </div>
      </div>

      <!-- Drains Table -->
      {#if drains.length > 0}
        <div class={cardClass}>
          <h3 class="text-base font-semibold text-gray-900 dark:text-white">Node Drain Operations</h3>
          <div class="mt-3 overflow-x-auto">
            <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-800">
              <thead class="text-left text-xs uppercase text-gray-500 dark:text-gray-400">
                <tr>
                  <th class="py-2 pr-4">Drain ID</th>
                  <th class="py-2 pr-4">Node</th>
                  <th class="py-2 pr-4">Reason</th>
                  <th class="py-2 pr-4">Evacuated</th>
                  <th class="py-2">Status</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-gray-200 dark:divide-gray-800">
                {#each drains as d}
                  <tr>
                    <td class="py-2 pr-4 font-mono text-xs text-gray-700 dark:text-gray-300">{d.id}</td>
                    <td class="py-2 pr-4 font-medium text-gray-900 dark:text-white">{d.node_name}</td>
                    <td class="py-2 pr-4 text-gray-600 dark:text-gray-300">{d.reason}</td>
                    <td class="py-2 pr-4 text-gray-600 dark:text-gray-300">{d.workloads_evacuated}</td>
                    <td class="py-2 text-gray-700 dark:text-gray-200">{d.status}</td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        </div>
      {/if}
    {/if}

    <!-- S68: SIEM & Forensics -->
    {#if activeTab === 'siem'}
      <div class="grid gap-6 lg:grid-cols-2">
        <form onsubmit={handleConfigureSiem} class={cardClass}>
          <h2 class="text-base font-semibold text-gray-900 dark:text-white">Configure SIEM OCSF Connector</h2>
          <div class="mt-4 grid gap-3 sm:grid-cols-2">
            <div>
              <label for="siem-name" class={labelClass}>Connector Name</label>
              <input id="siem-name" bind:value={siemName} required placeholder="prod-splunk" class={inputClass} />
            </div>
            <div>
              <label for="siem-platform" class={labelClass}>Platform</label>
              <select id="siem-platform" bind:value={siemPlatform} class={inputClass}>
                <option value="splunk">Splunk</option>
                <option value="elastic">Elastic</option>
                <option value="sentinel">Microsoft Sentinel</option>
              </select>
            </div>
            <div>
              <label for="siem-endpoint" class={labelClass}>Endpoint URL</label>
              <input id="siem-endpoint" bind:value={siemEndpoint} required placeholder="https://siem.example.com/hec" class={inputClass} />
            </div>
            <div>
              <label for="siem-ocsf" class={labelClass}>OCSF Version</label>
              <input id="siem-ocsf" bind:value={siemOcsfVersion} placeholder="1.1.0" class={inputClass} />
            </div>
            <div class="sm:col-span-2">
              <label for="siem-token" class={labelClass}>Auth Token</label>
              <input id="siem-token" type="password" bind:value={siemAuthToken} required placeholder="hec-token" class={inputClass} />
            </div>
          </div>
          <div class="mt-4">
            <button type="submit" disabled={isSubmitting} class={btnPrimary}>Save SIEM Connector</button>
          </div>
        </form>

        <form onsubmit={handleLockSnapshot} class={cardClass}>
          <h2 class="text-base font-semibold text-gray-900 dark:text-white">Lock Immutable Forensics Snapshot</h2>
          <div class="mt-4 grid gap-3 sm:grid-cols-2">
            <div>
              <label for="snap-workload" class={labelClass}>Workload ID</label>
              <input id="snap-workload" bind:value={snapWorkloadId} required placeholder="ctr-api-01" class={inputClass} />
            </div>
            <div>
              <label for="snap-incident" class={labelClass}>Incident Ref</label>
              <input id="snap-incident" bind:value={snapIncidentRef} required placeholder="INC-2026-042" class={inputClass} />
            </div>
            <div>
              <label for="snap-memory" class={labelClass}>Memory Payload</label>
              <input id="snap-memory" bind:value={snapMemoryPayload} required placeholder="mem-dump-base64" class={inputClass} />
            </div>
            <div>
              <label for="snap-disk" class={labelClass}>Disk Payload</label>
              <input id="snap-disk" bind:value={snapDiskPayload} required placeholder="disk-image-ref" class={inputClass} />
            </div>
            <div class="sm:col-span-2">
              <label for="snap-hold" class={labelClass}>Legal Hold Until (ISO-8601)</label>
              <input id="snap-hold" bind:value={snapLegalHoldUntil} required class={inputClass} />
            </div>
          </div>
          <div class="mt-4">
            <button type="submit" disabled={isSubmitting} class={btnPrimary}>Lock Snapshot</button>
          </div>
        </form>
      </div>

      <div class="grid gap-6 lg:grid-cols-2">
        <div class={cardClass}>
          <h3 class="text-base font-semibold text-gray-900 dark:text-white">SIEM Connectors</h3>
          <div class="mt-3 overflow-x-auto">
            <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-800">
              <thead class="text-left text-xs uppercase text-gray-500 dark:text-gray-400">
                <tr>
                  <th class="py-2 pr-4">Name</th>
                  <th class="py-2 pr-4">Platform</th>
                  <th class="py-2 pr-4">OCSF</th>
                  <th class="py-2">Token</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-gray-200 dark:divide-gray-800">
                {#if siemConnectors.length === 0}
                  <tr><td colspan="4" class="py-4 text-center text-gray-500">No SIEM connectors configured.</td></tr>
                {:else}
                  {#each siemConnectors as c}
                    <tr>
                      <td class="py-2 pr-4 font-medium text-gray-900 dark:text-white">{c.name}</td>
                      <td class="py-2 pr-4 text-gray-600 dark:text-gray-300">{c.platform}</td>
                      <td class="py-2 pr-4 text-gray-600 dark:text-gray-300">{c.ocsf_version}</td>
                      <td class="py-2 font-mono text-xs text-gray-500">{c.token_redacted}</td>
                    </tr>
                  {/each}
                {/if}
              </tbody>
            </table>
          </div>
        </div>

        <div class={cardClass}>
          <h3 class="text-base font-semibold text-gray-900 dark:text-white">Forensics Snapshots</h3>
          <div class="mt-3 overflow-x-auto">
            <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-800">
              <thead class="text-left text-xs uppercase text-gray-500 dark:text-gray-400">
                <tr>
                  <th class="py-2 pr-4">Workload</th>
                  <th class="py-2 pr-4">Incident</th>
                  <th class="py-2 pr-4">Bundle SHA-256</th>
                  <th class="py-2">Locked</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-gray-200 dark:divide-gray-800">
                {#if forensicsSnapshots.length === 0}
                  <tr><td colspan="4" class="py-4 text-center text-gray-500">No forensics snapshots locked.</td></tr>
                {:else}
                  {#each forensicsSnapshots as s}
                    <tr>
                      <td class="py-2 pr-4 font-medium text-gray-900 dark:text-white">{s.workload_id}</td>
                      <td class="py-2 pr-4 text-gray-600 dark:text-gray-300">{s.incident_ref}</td>
                      <td class="py-2 pr-4 font-mono text-xs text-gray-500">{s.bundle_sha256}</td>
                      <td class="py-2 text-emerald-600 dark:text-emerald-400">{s.immutable_locked ? 'Immutable' : 'Unlocked'}</td>
                    </tr>
                  {/each}
                {/if}
              </tbody>
            </table>
          </div>
        </div>
      </div>
    {/if}

    <!-- S71: Post-Quantum Cryptography -->
    {#if activeTab === 'pq'}
      <div class="grid gap-6 lg:grid-cols-2">
        <form onsubmit={handleUpsertPqPolicy} class={cardClass}>
          <h2 class="text-base font-semibold text-gray-900 dark:text-white">PQ-mTLS Policy</h2>
          <div class="mt-4 grid gap-3 sm:grid-cols-2">
            <div>
              <label for="pq-kem" class={labelClass}>KEM Algorithm</label>
              <select id="pq-kem" bind:value={pqKemAlg} class={inputClass}>
                <option value="ml_kem768_x25519">ML-KEM-768 + X25519</option>
                <option value="ml_kem1024_x25519">ML-KEM-1024 + X25519</option>
              </select>
            </div>
            <div>
              <label for="pq-min-tls" class={labelClass}>Minimum TLS Version</label>
              <input id="pq-min-tls" bind:value={pqMinTlsVersion} class={inputClass} />
            </div>
          </div>
          <div class="mt-3 space-y-2">
            <div class="flex items-center gap-2">
              <input
                id="pq-hybrid"
                type="checkbox"
                bind:checked={pqRequireHybrid}
                class="h-4 w-4 rounded border-gray-300 text-indigo-600 dark:border-gray-700 dark:bg-gray-950"
              />
              <label for="pq-hybrid" class="text-sm text-gray-700 dark:text-gray-300">Require Hybrid PQ KEM</label>
            </div>
            <div class="flex items-center gap-2">
              <input
                id="pq-classical"
                type="checkbox"
                bind:checked={pqAllowClassical}
                class="h-4 w-4 rounded border-gray-300 text-indigo-600 dark:border-gray-700 dark:bg-gray-950"
              />
              <label for="pq-classical" class="text-sm text-gray-700 dark:text-gray-300">Allow Classical Fallback</label>
            </div>
          </div>
          <div class="mt-4">
            <button type="submit" disabled={isSubmitting} class={btnPrimary}>Save PQ-mTLS Policy</button>
          </div>
        </form>

        <form onsubmit={handleRotateSpiffe} class={cardClass}>
          <h2 class="text-base font-semibold text-gray-900 dark:text-white">Rotate PQ SPIFFE Certificate</h2>
          <div class="mt-4 grid gap-3 sm:grid-cols-2">
            <div>
              <label for="rot-spiffe" class={labelClass}>SPIFFE ID</label>
              <input id="rot-spiffe" bind:value={rotSpiffeId} required placeholder="spiffe://fp/ns/prod/sa/api" class={inputClass} />
            </div>
            <div>
              <label for="rot-kem" class={labelClass}>KEM Algorithm</label>
              <select id="rot-kem" bind:value={rotKemAlg} class={inputClass}>
                <option value="ml_kem768_x25519">ML-KEM-768 + X25519</option>
                <option value="ml_kem1024_x25519">ML-KEM-1024 + X25519</option>
              </select>
            </div>
            <div>
              <label for="rot-prev" class={labelClass}>Previous Serial</label>
              <input id="rot-prev" bind:value={rotPrevSerial} required placeholder="0x1001" class={inputClass} />
            </div>
            <div>
              <label for="rot-new" class={labelClass}>New Serial</label>
              <input id="rot-new" bind:value={rotNewSerial} required placeholder="0x1002" class={inputClass} />
            </div>
          </div>
          <div class="mt-4">
            <button type="submit" disabled={isSubmitting} class={btnPrimary}>Rotate SPIFFE Cert</button>
          </div>
        </form>
      </div>

      <div class={cardClass}>
        <h3 class="text-base font-semibold text-gray-900 dark:text-white">PQ SPIFFE Certificate Rotations</h3>
        <div class="mt-3 overflow-x-auto">
          <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-800">
            <thead class="text-left text-xs uppercase text-gray-500 dark:text-gray-400">
              <tr>
                <th class="py-2 pr-4">SPIFFE ID</th>
                <th class="py-2 pr-4">KEM</th>
                <th class="py-2 pr-4">Previous Serial</th>
                <th class="py-2 pr-4">New Serial</th>
                <th class="py-2">Hybrid</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-gray-200 dark:divide-gray-800">
              {#if pqRotations.length === 0}
                <tr><td colspan="5" class="py-4 text-center text-gray-500">No PQ SPIFFE rotations recorded.</td></tr>
              {:else}
                {#each pqRotations as r}
                  <tr>
                    <td class="py-2 pr-4 font-mono text-xs text-gray-900 dark:text-white">{r.spiffe_id}</td>
                    <td class="py-2 pr-4 text-gray-600 dark:text-gray-300">{r.kem_algorithm}</td>
                    <td class="py-2 pr-4 font-mono text-xs text-gray-500">{r.previous_serial}</td>
                    <td class="py-2 pr-4 font-mono text-xs text-gray-700 dark:text-gray-200">{r.new_serial}</td>
                    <td class="py-2 text-emerald-600 dark:text-emerald-400">{r.hybrid_enforced ? 'Enforced' : 'Optional'}</td>
                  </tr>
                {/each}
              {/if}
            </tbody>
          </table>
        </div>
      </div>
    {/if}

    <!-- S72: Confidential Computing TEE -->
    {#if activeTab === 'tee'}
      <div class="grid gap-6 lg:grid-cols-2">
        <form onsubmit={handleRegisterEnclave} class={cardClass}>
          <h2 class="text-base font-semibold text-gray-900 dark:text-white">Register Confidential TEE Enclave</h2>
          <div class="mt-4 grid gap-3 sm:grid-cols-2">
            <div>
              <label for="tee-name" class={labelClass}>Enclave Name</label>
              <input id="tee-name" bind:value={teeName} required placeholder="kms-enclave-1" class={inputClass} />
            </div>
            <div>
              <label for="tee-arch" class={labelClass}>TEE Architecture</label>
              <select id="tee-arch" bind:value={teeArch} class={inputClass}>
                <option value="amd_sev_snp">AMD SEV-SNP</option>
                <option value="intel_tdx">Intel TDX</option>
              </select>
            </div>
            <div>
              <label for="tee-meas" class={labelClass}>Expected Measurement</label>
              <input id="tee-meas" bind:value={teeExpectedMeas} required placeholder="sha384:abcd..." class={inputClass} />
            </div>
            <div>
              <label for="tee-secret" class={labelClass}>Sealed Secret Ref</label>
              <input id="tee-secret" bind:value={teeSecretRef} required placeholder="vault://keys/root" class={inputClass} />
            </div>
          </div>
          <div class="mt-4">
            <button type="submit" disabled={isSubmitting} class={btnPrimary}>Register Enclave</button>
          </div>
        </form>

        <form onsubmit={handleAttestEnclave} class={cardClass}>
          <h2 class="text-base font-semibold text-gray-900 dark:text-white">Attest Confidential Enclave</h2>
          <div class="mt-4 grid gap-3 sm:grid-cols-2">
            <div>
              <label for="attest-id" class={labelClass}>Enclave ID</label>
              <input id="attest-id" bind:value={attestEnclaveId} required placeholder="enc-1" class={inputClass} />
            </div>
            <div>
              <label for="attest-tcb" class={labelClass}>TCB Version</label>
              <input id="attest-tcb" bind:value={attestTcbVersion} required placeholder="1.55.0" class={inputClass} />
            </div>
            <div class="sm:col-span-2">
              <label for="attest-meas" class={labelClass}>Observed Measurement</label>
              <input id="attest-meas" bind:value={attestObservedMeas} required placeholder="sha384:abcd..." class={inputClass} />
            </div>
          </div>
          <div class="mt-3 flex items-center gap-2">
            <input
              id="attest-sig"
              type="checkbox"
              bind:checked={attestSigValid}
              class="h-4 w-4 rounded border-gray-300 text-indigo-600 dark:border-gray-700 dark:bg-gray-950"
            />
            <label for="attest-sig" class="text-sm text-gray-700 dark:text-gray-300">Quote signature valid</label>
          </div>
          <div class="mt-4">
            <button type="submit" disabled={isSubmitting} class={btnPrimary}>Attest Enclave</button>
          </div>
        </form>
      </div>

      <div class={cardClass}>
        <h3 class="text-base font-semibold text-gray-900 dark:text-white">Confidential Enclaves</h3>
        <div class="mt-3 overflow-x-auto">
          <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-800">
            <thead class="text-left text-xs uppercase text-gray-500 dark:text-gray-400">
              <tr>
                <th class="py-2 pr-4">Name</th>
                <th class="py-2 pr-4">Architecture</th>
                <th class="py-2 pr-4">Expected Measurement</th>
                <th class="py-2 pr-4">TCB</th>
                <th class="py-2">Attested</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-gray-200 dark:divide-gray-800">
              {#if enclaves.length === 0}
                <tr><td colspan="5" class="py-4 text-center text-gray-500">No confidential enclaves registered.</td></tr>
              {:else}
                {#each enclaves as enc}
                  <tr>
                    <td class="py-2 pr-4 font-medium text-gray-900 dark:text-white">{enc.name}</td>
                    <td class="py-2 pr-4 text-gray-600 dark:text-gray-300">{enc.architecture}</td>
                    <td class="py-2 pr-4 font-mono text-xs text-gray-500">{enc.expected_measurement}</td>
                    <td class="py-2 pr-4 text-gray-600 dark:text-gray-300">{enc.last_tcb_version ?? '—'}</td>
                    <td class="py-2">
                      <span
                        class="rounded px-2 py-0.5 text-xs {enc.attested
                          ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-900/40 dark:text-emerald-300'
                          : 'bg-amber-100 text-amber-800 dark:bg-amber-900/40 dark:text-amber-300'}"
                      >
                        {enc.attested ? 'Attested' : 'Pending'}
                      </span>
                    </td>
                  </tr>
                {/each}
              {/if}
            </tbody>
          </table>
        </div>
      </div>

      {#if attestationReports.length > 0}
        <div class={cardClass}>
          <h3 class="text-base font-semibold text-gray-900 dark:text-white">Recent Attestation Reports</h3>
          <ul class="mt-3 space-y-2 text-sm">
            {#each attestationReports as rep}
              <li class="flex items-center justify-between rounded-lg border border-gray-200 px-3 py-2 dark:border-gray-800">
                <span class="font-mono text-xs text-gray-700 dark:text-gray-300">{rep.enclave_id} · TCB {rep.tcb_version}</span>
                <span class="text-xs font-medium {rep.verified ? 'text-emerald-600 dark:text-emerald-400' : 'text-red-600 dark:text-red-400'}">
                  {rep.verified ? 'Verified (Secret Unsealed)' : `Failed: ${rep.failure_reason ?? 'invalid'}`}
                </span>
              </li>
            {/each}
          </ul>
        </div>
      {/if}
    {/if}

    <!-- S73: Airgap Sync -->
    {#if activeTab === 'airgap'}
      <div class="grid gap-6 lg:grid-cols-2">
        <form onsubmit={handleExportBundle} class={cardClass}>
          <h2 class="text-base font-semibold text-gray-900 dark:text-white">Export Airgap Sync Bundle</h2>
          <div class="mt-4 grid gap-3 sm:grid-cols-2">
            <div>
              <label for="ag-name" class={labelClass}>Bundle Name</label>
              <input id="ag-name" bind:value={agBundleName} required placeholder="policy-sync-2026-12" class={inputClass} />
            </div>
            <div>
              <label for="ag-key" class={labelClass}>Signing Key ID</label>
              <input id="ag-key" bind:value={agSigningKeyId} required placeholder="key-offline-01" class={inputClass} />
            </div>
            <div>
              <label for="ag-src" class={labelClass}>Source Cluster</label>
              <input id="ag-src" bind:value={agSourceCluster} required placeholder="hub-online" class={inputClass} />
            </div>
            <div>
              <label for="ag-dst" class={labelClass}>Target Cluster</label>
              <input id="ag-dst" bind:value={agTargetCluster} required placeholder="scif-airgap-1" class={inputClass} />
            </div>
            <div class="sm:col-span-2">
              <label for="ag-payload" class={labelClass}>Payload JSON</label>
              <textarea id="ag-payload" rows="2" bind:value={agPayloadJson} required class={inputClass}></textarea>
            </div>
          </div>
          <div class="mt-4">
            <button type="submit" disabled={isSubmitting} class={btnPrimary}>Export Bundle</button>
          </div>
        </form>

        <form onsubmit={handleImportBundle} class={cardClass}>
          <h2 class="text-base font-semibold text-gray-900 dark:text-white">Import Airgap Sync Bundle</h2>
          <div class="mt-4 grid gap-3 sm:grid-cols-2">
            <div>
              <label for="imp-id" class={labelClass}>Bundle ID</label>
              <input id="imp-id" bind:value={importBundleId} required placeholder="bundle-1" class={inputClass} />
            </div>
            <div>
              <label for="imp-node" class={labelClass}>Imported By Node</label>
              <input id="imp-node" bind:value={importByNode} required placeholder="airgap-node-1" class={inputClass} />
            </div>
            <div>
              <label for="imp-payload-sha" class={labelClass}>Observed Payload SHA-256</label>
              <input id="imp-payload-sha" bind:value={importPayloadSha} required placeholder="sha256..." class={inputClass} />
            </div>
            <div>
              <label for="imp-sig-sha" class={labelClass}>Observed Signature SHA-256</label>
              <input id="imp-sig-sha" bind:value={importSignatureSha} required placeholder="sha256..." class={inputClass} />
            </div>
          </div>
          <div class="mt-4">
            <button type="submit" disabled={isSubmitting} class={btnPrimary}>Import Bundle</button>
          </div>
        </form>
      </div>

      <div class={cardClass}>
        <h3 class="text-base font-semibold text-gray-900 dark:text-white">Airgap Sync Bundles</h3>
        <div class="mt-3 overflow-x-auto">
          <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-800">
            <thead class="text-left text-xs uppercase text-gray-500 dark:text-gray-400">
              <tr>
                <th class="py-2 pr-4">Bundle</th>
                <th class="py-2 pr-4">Route</th>
                <th class="py-2 pr-4">Payload SHA-256</th>
                <th class="py-2 pr-4">Signing Key</th>
                <th class="py-2">Status</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-gray-200 dark:divide-gray-800">
              {#if airgapBundles.length === 0}
                <tr><td colspan="5" class="py-4 text-center text-gray-500">No airgap bundles exported.</td></tr>
              {:else}
                {#each airgapBundles as b}
                  <tr>
                    <td class="py-2 pr-4 font-medium text-gray-900 dark:text-white">{b.bundle_name}</td>
                    <td class="py-2 pr-4 text-gray-600 dark:text-gray-300">{b.source_cluster} → {b.target_cluster}</td>
                    <td class="py-2 pr-4 font-mono text-xs text-gray-500">{b.payload_sha256}</td>
                    <td class="py-2 pr-4 text-gray-600 dark:text-gray-300">{b.signing_key_id}</td>
                    <td class="py-2">
                      <span
                        class="rounded px-2 py-0.5 text-xs {b.imported
                          ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-900/40 dark:text-emerald-300'
                          : 'bg-gray-100 text-gray-700 dark:bg-gray-800 dark:text-gray-300'}"
                      >
                        {b.imported ? 'Imported' : 'Exported'}
                      </span>
                    </td>
                  </tr>
                {/each}
              {/if}
            </tbody>
          </table>
        </div>
      </div>

      {#if syncReceipts.length > 0}
        <div class={cardClass}>
          <h3 class="text-base font-semibold text-gray-900 dark:text-white">Offline Sync Receipts</h3>
          <ul class="mt-3 space-y-2 text-sm">
            {#each syncReceipts as r}
              <li class="flex items-center justify-between rounded-lg border border-gray-200 px-3 py-2 dark:border-gray-800">
                <span class="font-mono text-xs text-gray-700 dark:text-gray-300">{r.bundle_id} · {r.imported_by_node}</span>
                <span class="text-xs font-medium text-emerald-600 dark:text-emerald-400">{r.status}</span>
              </li>
            {/each}
          </ul>
        </div>
      {/if}
    {/if}

    <!-- S74: eBPF Guard -->
    {#if activeTab === 'ebpf'}
      <div class="grid gap-6 lg:grid-cols-2">
        <form onsubmit={handleUpsertEbpfPolicy} class={cardClass}>
          <h2 class="text-base font-semibold text-gray-900 dark:text-white">Upsert eBPF LSM/L7 Policy</h2>
          <div class="mt-4 grid gap-3 sm:grid-cols-2">
            <div>
              <label for="ebpf-workload" class={labelClass}>Workload ID</label>
              <input id="ebpf-workload" bind:value={ebpfWorkloadId} required placeholder="svc-payments" class={inputClass} />
            </div>
            <div>
              <label for="ebpf-mode" class={labelClass}>Enforcement Mode</label>
              <select id="ebpf-mode" bind:value={ebpfMode} class={inputClass}>
                <option value="enforce">Enforce</option>
                <option value="audit">Audit</option>
              </select>
            </div>
            <div>
              <label for="ebpf-syscalls" class={labelClass}>Blocked Syscalls</label>
              <input id="ebpf-syscalls" bind:value={ebpfBlockedSyscalls} class={inputClass} />
            </div>
            <div>
              <label for="ebpf-l7" class={labelClass}>Allowed L7 Methods</label>
              <input id="ebpf-l7" bind:value={ebpfL7Methods} class={inputClass} />
            </div>
            <div class="sm:col-span-2">
              <label for="ebpf-spiffe" class={labelClass}>Allowed Peer SPIFFE IDs</label>
              <input id="ebpf-spiffe" bind:value={ebpfAllowedSpiffe} placeholder="spiffe://fp/ns/prod/sa/gateway" class={inputClass} />
            </div>
          </div>
          <div class="mt-4">
            <button type="submit" disabled={isSubmitting} class={btnPrimary}>Save eBPF Policy</button>
          </div>
        </form>

        <form onsubmit={handleRecordEbpfEvent} class={cardClass}>
          <h2 class="text-base font-semibold text-gray-900 dark:text-white">Record eBPF Guard Event</h2>
          <div class="mt-4 grid gap-3 sm:grid-cols-2">
            <div>
              <label for="ev-workload" class={labelClass}>Workload ID</label>
              <input id="ev-workload" bind:value={evWorkloadId} required placeholder="svc-payments" class={inputClass} />
            </div>
            <div>
              <label for="ev-syscall" class={labelClass}>Syscall Name</label>
              <input id="ev-syscall" bind:value={evSyscall} required placeholder="ptrace" class={inputClass} />
            </div>
            <div>
              <label for="ev-spiffe" class={labelClass}>Peer SPIFFE ID (optional)</label>
              <input id="ev-spiffe" bind:value={evPeerSpiffe} placeholder="spiffe://fp/ns/prod/sa/rogue" class={inputClass} />
            </div>
            <div>
              <label for="ev-l7" class={labelClass}>L7 Method (optional)</label>
              <input id="ev-l7" bind:value={evL7Method} placeholder="DELETE" class={inputClass} />
            </div>
          </div>
          <div class="mt-4">
            <button type="submit" disabled={isSubmitting} class={btnPrimary}>Record eBPF Event</button>
          </div>
        </form>
      </div>

      <div class={cardClass}>
        <h3 class="text-base font-semibold text-gray-900 dark:text-white">eBPF Runtime Policies</h3>
        <div class="mt-3 overflow-x-auto">
          <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-800">
            <thead class="text-left text-xs uppercase text-gray-500 dark:text-gray-400">
              <tr>
                <th class="py-2 pr-4">Workload</th>
                <th class="py-2 pr-4">Mode</th>
                <th class="py-2 pr-4">Blocked Syscalls</th>
                <th class="py-2 pr-4">L7 Methods</th>
                <th class="py-2">Allowed SPIFFE</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-gray-200 dark:divide-gray-800">
              {#if ebpfPolicies.length === 0}
                <tr><td colspan="5" class="py-4 text-center text-gray-500">No eBPF policies configured.</td></tr>
              {:else}
                {#each ebpfPolicies as p}
                  <tr>
                    <td class="py-2 pr-4 font-medium text-gray-900 dark:text-white">{p.workload_id}</td>
                    <td class="py-2 pr-4">
                      <span
                        class="rounded px-2 py-0.5 text-xs {p.mode === 'enforce'
                          ? 'bg-red-100 text-red-800 dark:bg-red-900/40 dark:text-red-300'
                          : 'bg-blue-100 text-blue-800 dark:bg-blue-900/40 dark:text-blue-300'}"
                      >
                        {p.mode}
                      </span>
                    </td>
                    <td class="py-2 pr-4 font-mono text-xs text-gray-600 dark:text-gray-300">
                      {p.blocked_syscalls.join(', ') || '—'}
                    </td>
                    <td class="py-2 pr-4 text-gray-600 dark:text-gray-300">
                      {p.l7_allowed_methods.join(', ') || '—'}
                    </td>
                    <td class="py-2 font-mono text-xs text-gray-500">{p.allowed_spiffe_ids.join(', ') || '—'}</td>
                  </tr>
                {/each}
              {/if}
            </tbody>
          </table>
        </div>
      </div>

      {#if ebpfEvents.length > 0}
        <div class={cardClass}>
          <h3 class="text-base font-semibold text-gray-900 dark:text-white">Recorded eBPF Events</h3>
          <ul class="mt-3 space-y-2 text-sm">
            {#each ebpfEvents as ev}
              <li class="flex items-center justify-between rounded-lg border border-gray-200 px-3 py-2 dark:border-gray-800">
                <span class="font-mono text-xs text-gray-700 dark:text-gray-300">
                  {ev.workload_id} · {ev.syscall_name} ({ev.reason})
                </span>
                <span class="text-xs font-medium {ev.blocked ? 'text-red-600 dark:text-red-400' : 'text-blue-600 dark:text-blue-400'}">
                  {ev.blocked ? 'Blocked' : 'Audited'}
                </span>
              </li>
            {/each}
          </ul>
        </div>
      {/if}
    {/if}
  </div>
</DashboardLayout>

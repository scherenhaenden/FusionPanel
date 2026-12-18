<script lang="ts">
  import { onMount } from 'svelte';
  import {
    Globe,
    ShieldCheck,
    HardDrive,
    FileCheck2,
    Server,
    Network,
    RefreshCw,
  } from 'lucide-svelte';
  import DashboardLayout from '$lib/components/layout/DashboardLayout.svelte';
  import { v3v4Api } from '$lib/api/v3v4';
  import { extractErrorMessage } from '$lib/utils/error';
  import type * as T from '$lib/types/v3v4';

  type EdgeCloudTab =
    | 'geo_dns'
    | 'zero_trust'
    | 'object_storage'
    | 'compliance_auto'
    | 'baremetal'
    | 'sovereign_edge';

  const tabs: { id: EdgeCloudTab; label: string; badge: string }[] = [
    { id: 'geo_dns', label: 'Geo-DNS & POPs', badge: 'S51' },
    { id: 'zero_trust', label: 'Zero-Trust & Bastion', badge: 'S52' },
    { id: 'object_storage', label: 'S3 WORM Storage', badge: 'S53' },
    { id: 'compliance_auto', label: 'Compliance', badge: 'S54' },
    { id: 'baremetal', label: 'Bare-Metal & PXE', badge: 'S55' },
    { id: 'sovereign_edge', label: 'Sovereign Edge', badge: 'S75' },
  ];

  let activeTab = $state<EdgeCloudTab>('geo_dns');
  let loading = $state(true);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);

  // 1. Geo-DNS state
  let geoPolicies = $state<T.GeoDnsPolicy[]>([]);
  let popProbes = $state<T.PopHealthProbe[]>([]);
  let geoDecision = $state<T.GeoResolveDecision | null>(null);

  let geoZoneId = $state('zone-prod');
  let geoFqdn = $state('api.fusionpanel.io');
  let geoMode = $state<T.GeoDnsFailoverMode>('weighted_healthy');
  let geoThresholdMs = $state(150);
  let geoTargetPopId = $state('fra-1');
  let geoTargetRegion = $state('eu-central');
  let geoTargetCountries = $state('DE,FR,NL');
  let geoTargetIp = $state('203.0.113.10');
  let geoTargetWeight = $state(100);
  let geoTargetFallback = $state(false);

  let probePopId = $state('fra-1');
  let probeRegion = $state('eu-central');
  let probeHealthy = $state(true);
  let probeLatencyMs = $state(14);

  let resolveFqdn = $state('api.fusionpanel.io');
  let resolveRegion = $state('eu-central');
  let resolveCountry = $state('DE');

  // 2. Zero-Trust state
  let spiffeIdentities = $state<T.SpiffeWorkloadIdentity[]>([]);
  let hardwarePolicy = $state<T.HardwareAuthPolicy | null>(null);
  let bastionSessions = $state<T.BastionSession[]>([]);

  let spiffeId = $state('spiffe://fusionpanel.internal/ns/prod/sa/edge-gateway');
  let spiffeTrustDomain = $state('fusionpanel.internal');
  let spiffeCertSerial = $state('0x4a8f10');
  let spiffeMtlsEnforced = $state(true);
  let spiffeTtlHours = $state(24);

  let hwRequireFido2 = $state(true);
  let hwRequirePkcs11 = $state(false);
  let hwAllowedAaguids = $state('2fc0579f-8113-47ea-b116-bb5a8db9202a');
  let hwMaxSessionTtl = $state(3600);

  let bastionOperatorId = $state('op-alice');
  let bastionTargetNodeId = $state('node-edge-01');
  let bastionReason = $state('Emergency BGP inspection');
  let bastionTtlSeconds = $state(900);
  let bastionHardwareVerified = $state(true);

  // 3. Object Storage state
  let buckets = $state<T.ObjectBucket[]>([]);
  let selectedBucketId = $state<string>('');
  let bucketKeys = $state<T.ObjectBucketKey[]>([]);
  let lastIssuedSecret = $state<string | null>(null);

  let bucketName = $state('audit-worm-eu');
  let bucketDriver = $state<T.ObjectDriver>('minio');
  let bucketRegion = $state('eu-central');
  let bucketWormDays = $state(365);
  let bucketExpireDays = $state(730);
  let bucketReplRegion = $state('eu-west');
  let bucketVersioning = $state(true);

  let lifecycleWormDays = $state(365);
  let lifecycleExpireDays = $state(730);
  let lifecycleReplRegion = $state('eu-west');

  let keyLabel = $state('backup-writer');
  let keyPermission = $state<T.ObjectKeyPermission>('read_write');

  // 4. Compliance Automation state
  let complianceControls = $state<T.ComplianceControlEvaluation[]>([]);
  let complianceBundles = $state<T.ComplianceEvidenceBundle[]>([]);

  let ctrlFramework = $state<T.ComplianceFramework>('soc2');
  let ctrlCode = $state('CC6.1');
  let ctrlTitle = $state('Logical Access & Hardware MFA');
  let ctrlStatus = $state<T.ControlEvalStatus>('pass');
  let ctrlEvidence = $state('SPIFFE mTLS and FIDO2 enforced on all bastion sessions');

  let bundleFramework = $state<T.ComplianceFramework>('soc2');

  // 5. Bare-Metal & Immutable OS state
  let osProfiles = $state<T.ImmutableOsProfile[]>([]);
  let enrollments = $state<T.BareMetalEnrollRecord[]>([]);

  let osName = $state('flatcar-edge-lts');
  let osImageUri = $state('oci://ghcr.io/fusionpanel/flatcar:4081.2.1');
  let osSha256 = $state('e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855');
  let osFormat = $state<T.OsProvisionFormat>('ignition');

  let ciProfileId = $state('');
  let ciHostname = $state('bm-fra-01');
  let ciMacAddress = $state('02:42:ac:11:00:08');
  let ciControlPlaneUrl = $state('https://cp.fusionpanel.internal');
  let completeNodeId = $state('node-bm-fra-01');

  // 6. Sovereign Edge state
  let sovereignPops = $state<T.SovereignEdgePop[]>([]);
  let lastResync = $state<T.EdgePartitionResync | null>(null);

  let sovPopCode = $state('zur-1');
  let sovRegion = $state('ch-zurich');
  let sovCacheMb = $state(4096);
  let sovTtlSeconds = $state(86400);

  let partCachedEntries = $state(128);
  let partPendingMutations = $state(14);
  let resyncTargetRevision = $state(42);
  let resyncConflictCount = $state(0);
  let resyncDigest = $state('sha256:9f86d081884c7d659a2feaa0c55ad015');

  // Derived summaries
  const healthyProbeCount = $derived(popProbes.filter((p) => p.healthy).length);
  const activeIdentityCount = $derived(spiffeIdentities.filter((i) => !i.revoked).length);
  const activeSessionCount = $derived(bastionSessions.filter((s) => !s.revoked).length);
  const driftControlCount = $derived(complianceControls.filter((c) => c.drift_detected).length);
  const partitionedPopCount = $derived(
    sovereignPops.filter((p) => p.state === 'partitioned_autonomous').length,
  );
  const selectedBucket = $derived(buckets.find((b) => b.id === selectedBucketId) ?? null);

  function setStatus(msg: string) {
    error = null;
    notice = msg;
  }

  function setError(err: unknown, fallback: string) {
    notice = null;
    error = extractErrorMessage(err, fallback);
  }

  async function loadAll() {
    loading = true;
    error = null;
    try {
      const [
        policiesRes,
        probesRes,
        identitiesRes,
        hwRes,
        sessionsRes,
        bucketsRes,
        controlsRes,
        bundlesRes,
        profilesRes,
        popsRes,
      ] = await Promise.all([
        v3v4Api.listGeoPolicies(),
        v3v4Api.listPopProbes(),
        v3v4Api.listSpiffeIdentities(),
        v3v4Api.getHardwarePolicy(),
        v3v4Api.listBastionSessions(),
        v3v4Api.listBuckets(),
        v3v4Api.listComplianceControls(),
        v3v4Api.listComplianceBundles(),
        v3v4Api.listOsProfiles(),
        v3v4Api.listSovereignPops(),
      ]);

      geoPolicies = policiesRes.policies ?? [];
      popProbes = probesRes.probes ?? [];
      spiffeIdentities = identitiesRes.identities ?? [];
      hardwarePolicy = hwRes.policy ?? null;
      if (hardwarePolicy) {
        hwRequireFido2 = hardwarePolicy.require_fido2_for_root;
        hwRequirePkcs11 = hardwarePolicy.require_pkcs11_hsm;
        hwAllowedAaguids = (hardwarePolicy.allowed_aaguids ?? []).join(', ');
        hwMaxSessionTtl = hardwarePolicy.max_session_ttl_seconds;
      }
      bastionSessions = sessionsRes.sessions ?? [];
      buckets = bucketsRes.buckets ?? [];
      if (buckets.length > 0 && !selectedBucketId) {
        selectedBucketId = buckets[0].id;
      }
      complianceControls = controlsRes.controls ?? [];
      complianceBundles = bundlesRes.bundles ?? [];
      osProfiles = profilesRes.profiles ?? [];
      if (osProfiles.length > 0 && !ciProfileId) {
        ciProfileId = osProfiles[0].id;
      }
      sovereignPops = popsRes.pops ?? [];

      if (selectedBucketId) {
        const keysRes = await v3v4Api.listBucketKeys(selectedBucketId);
        bucketKeys = keysRes.keys ?? [];
      }
    } catch (err) {
      error = extractErrorMessage(err, 'Failed to load Edge Cloud console data');
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    void loadAll();
  });

  // 1. Geo-DNS handlers
  async function handleUpsertGeoPolicy(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    try {
      const countries = geoTargetCountries
        .split(',')
        .map((c) => c.trim())
        .filter(Boolean);
      const res = await v3v4Api.upsertGeoPolicy({
        zone_id: geoZoneId.trim(),
        fqdn: geoFqdn.trim(),
        mode: geoMode,
        failover_threshold_ms: Number(geoThresholdMs),
        targets: [
          {
            pop_id: geoTargetPopId.trim(),
            region: geoTargetRegion.trim(),
            countries,
            endpoint_ip: geoTargetIp.trim(),
            weight: Number(geoTargetWeight),
            fallback: geoTargetFallback,
          },
        ],
      });
      const idx = geoPolicies.findIndex((p) => p.id === res.policy.id);
      if (idx >= 0) {
        geoPolicies[idx] = res.policy;
      } else {
        geoPolicies = [res.policy, ...geoPolicies];
      }
      setStatus(`Geo-DNS policy saved for ${res.policy.fqdn}`);
    } catch (err) {
      setError(err, 'Failed to save Geo-DNS policy');
    } finally {
      busy = false;
    }
  }

  async function handleRecordProbe(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    try {
      const res = await v3v4Api.recordPopProbe({
        pop_id: probePopId.trim(),
        region: probeRegion.trim(),
        healthy: probeHealthy,
        latency_ms: Number(probeLatencyMs),
      });
      popProbes = [res.probe, ...popProbes.filter((p) => p.pop_id !== res.probe.pop_id)];
      setStatus(`Recorded POP probe for ${res.probe.pop_id} (${res.probe.latency_ms} ms)`);
    } catch (err) {
      setError(err, 'Failed to record POP probe');
    } finally {
      busy = false;
    }
  }

  async function handleResolveGeo(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    try {
      const res = await v3v4Api.resolveGeoDns({
        fqdn: resolveFqdn.trim(),
        client_region: resolveRegion.trim() || null,
        client_country: resolveCountry.trim() || null,
      });
      geoDecision = res.decision;
      setStatus(`Resolved ${res.decision.fqdn} to ${res.decision.selected_pop_id}`);
    } catch (err) {
      setError(err, 'Failed to resolve Geo-DNS');
    } finally {
      busy = false;
    }
  }

  // 2. Zero-Trust handlers
  async function handleRegisterSpiffe(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    try {
      const res = await v3v4Api.registerSpiffeIdentity({
        spiffe_id: spiffeId.trim(),
        trust_domain: spiffeTrustDomain.trim(),
        mtls_enforced: spiffeMtlsEnforced,
        cert_serial: spiffeCertSerial.trim(),
        ttl_hours: Number(spiffeTtlHours),
      });
      spiffeIdentities = [res.identity, ...spiffeIdentities];
      setStatus(`Registered SPIFFE identity ${res.identity.spiffe_id}`);
    } catch (err) {
      setError(err, 'Failed to register SPIFFE identity');
    } finally {
      busy = false;
    }
  }

  async function handleRevokeSpiffe(id: string) {
    busy = true;
    try {
      const res = await v3v4Api.revokeSpiffeIdentity(id);
      spiffeIdentities = spiffeIdentities.map((item) => (item.id === id ? res.identity : item));
      setStatus(`Revoked SPIFFE identity ${res.identity.spiffe_id}`);
    } catch (err) {
      setError(err, 'Failed to revoke SPIFFE identity');
    } finally {
      busy = false;
    }
  }

  async function handleSaveHardwarePolicy(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    try {
      const aaguids = hwAllowedAaguids
        .split(',')
        .map((a) => a.trim())
        .filter(Boolean);
      const res = await v3v4Api.upsertHardwarePolicy({
        require_fido2_for_root: hwRequireFido2,
        require_pkcs11_hsm: hwRequirePkcs11,
        allowed_aaguids: aaguids,
        max_session_ttl_seconds: Number(hwMaxSessionTtl),
      });
      hardwarePolicy = res.policy;
      setStatus('Hardware authentication policy updated');
    } catch (err) {
      setError(err, 'Failed to update hardware policy');
    } finally {
      busy = false;
    }
  }

  async function handleIssueBastion(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    try {
      const res = await v3v4Api.issueBastionSession({
        operator_id: bastionOperatorId.trim(),
        target_node_id: bastionTargetNodeId.trim(),
        reason: bastionReason.trim(),
        ttl_seconds: Number(bastionTtlSeconds),
        hardware_verified: bastionHardwareVerified,
      });
      bastionSessions = [res.session, ...bastionSessions];
      setStatus(`Issued bastion session for ${res.session.operator_id}`);
    } catch (err) {
      setError(err, 'Failed to issue bastion session');
    } finally {
      busy = false;
    }
  }

  async function handleRevokeBastion(id: string) {
    busy = true;
    try {
      const res = await v3v4Api.revokeBastionSession(id);
      bastionSessions = bastionSessions.map((s) => (s.id === id ? res.session : s));
      setStatus(`Revoked bastion session ${res.session.id}`);
    } catch (err) {
      setError(err, 'Failed to revoke bastion session');
    } finally {
      busy = false;
    }
  }

  // 3. Object Storage handlers
  async function handleSelectBucket(id: string) {
    selectedBucketId = id;
    busy = true;
    try {
      const res = await v3v4Api.listBucketKeys(id);
      bucketKeys = res.keys ?? [];
      const b = buckets.find((x) => x.id === id);
      if (b) {
        lifecycleWormDays = b.worm_retention_days;
        lifecycleExpireDays = b.lifecycle_expire_days ?? 0;
        lifecycleReplRegion = b.replication_target_region ?? '';
      }
    } catch (err) {
      setError(err, 'Failed to load bucket keys');
    } finally {
      busy = false;
    }
  }

  async function handleCreateBucket(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    try {
      const res = await v3v4Api.createBucket({
        name: bucketName.trim(),
        driver: bucketDriver,
        region: bucketRegion.trim(),
        worm_retention_days: Number(bucketWormDays),
        lifecycle_expire_days: bucketExpireDays > 0 ? Number(bucketExpireDays) : null,
        replication_target_region: bucketReplRegion.trim() || null,
        versioning_enabled: bucketVersioning,
      });
      buckets = [res.bucket, ...buckets];
      selectedBucketId = res.bucket.id;
      bucketKeys = [];
      setStatus(`Created S3 WORM bucket ${res.bucket.name}`);
    } catch (err) {
      setError(err, 'Failed to create bucket');
    } finally {
      busy = false;
    }
  }

  async function handleUpdateLifecycle(e: SubmitEvent) {
    e.preventDefault();
    if (!selectedBucketId) return;
    busy = true;
    try {
      const res = await v3v4Api.updateBucketLifecycle(selectedBucketId, {
        worm_retention_days: Number(lifecycleWormDays),
        lifecycle_expire_days: lifecycleExpireDays > 0 ? Number(lifecycleExpireDays) : null,
        replication_target_region: lifecycleReplRegion.trim() || null,
      });
      buckets = buckets.map((b) => (b.id === selectedBucketId ? res.bucket : b));
      setStatus(`Updated lifecycle for bucket ${res.bucket.name}`);
    } catch (err) {
      setError(err, 'Failed to update bucket lifecycle');
    } finally {
      busy = false;
    }
  }

  async function handleIssueBucketKey(e: SubmitEvent) {
    e.preventDefault();
    if (!selectedBucketId) return;
    busy = true;
    try {
      const res = await v3v4Api.issueBucketKey(selectedBucketId, {
        label: keyLabel.trim(),
        permission: keyPermission,
      });
      bucketKeys = [res.key, ...bucketKeys];
      lastIssuedSecret = res.secret_key;
      setStatus(`Issued IAM key ${res.key.access_key}`);
    } catch (err) {
      setError(err, 'Failed to issue bucket IAM key');
    } finally {
      busy = false;
    }
  }

  async function handleRevokeBucketKey(keyId: string) {
    busy = true;
    try {
      const res = await v3v4Api.revokeBucketKey(keyId);
      bucketKeys = bucketKeys.map((k) => (k.id === keyId ? res.key : k));
      setStatus(`Revoked bucket key ${res.key.access_key}`);
    } catch (err) {
      setError(err, 'Failed to revoke bucket key');
    } finally {
      busy = false;
    }
  }

  // 4. Compliance handlers
  async function handleRecordControl(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    try {
      const res = await v3v4Api.recordComplianceControl({
        framework: ctrlFramework,
        control_code: ctrlCode.trim(),
        title: ctrlTitle.trim(),
        status: ctrlStatus,
        evidence_summary: ctrlEvidence.trim(),
      });
      complianceControls = [res.control, ...complianceControls];
      setStatus(`Recorded control evaluation ${res.control.control_code}`);
    } catch (err) {
      setError(err, 'Failed to record compliance control');
    } finally {
      busy = false;
    }
  }

  async function handleGenerateBundle(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    try {
      const res = await v3v4Api.generateComplianceBundle({ framework: bundleFramework });
      complianceBundles = [res.bundle, ...complianceBundles];
      setStatus(`Generated signed ${res.bundle.framework.toUpperCase()} evidence bundle`);
    } catch (err) {
      setError(err, 'Failed to generate compliance bundle');
    } finally {
      busy = false;
    }
  }

  // 5. Bare-Metal handlers
  async function handleCreateOsProfile(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    try {
      const res = await v3v4Api.createOsProfile({
        name: osName.trim(),
        image_uri: osImageUri.trim(),
        sha256: osSha256.trim(),
        provision_format: osFormat,
      });
      osProfiles = [res.profile, ...osProfiles];
      if (!ciProfileId) ciProfileId = res.profile.id;
      setStatus(`Created immutable OS profile ${res.profile.name}`);
    } catch (err) {
      setError(err, 'Failed to create OS profile');
    } finally {
      busy = false;
    }
  }

  async function handleRollbackProfile(id: string) {
    busy = true;
    try {
      const res = await v3v4Api.rollbackOsProfile(id);
      osProfiles = osProfiles.map((p) => (p.id === id ? res.profile : p));
      setStatus(`Rolled back profile ${res.profile.name} to slot ${res.profile.active_slot}`);
    } catch (err) {
      setError(err, 'Failed to rollback OS profile');
    } finally {
      busy = false;
    }
  }

  async function handleGenerateCloudInit(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    try {
      const res = await v3v4Api.generateCloudInit({
        profile_id: ciProfileId,
        hostname: ciHostname.trim(),
        mac_address: ciMacAddress.trim(),
        control_plane_url: ciControlPlaneUrl.trim(),
      });
      enrollments = [res.enrollment, ...enrollments];
      setStatus(`Generated PXE/Cloud-Init payload for ${res.enrollment.hostname}`);
    } catch (err) {
      setError(err, 'Failed to generate Cloud-Init payload');
    } finally {
      busy = false;
    }
  }

  async function handleCompleteEnroll(enrollId: string) {
    busy = true;
    try {
      const res = await v3v4Api.completeBareMetalEnroll(enrollId, {
        node_id: completeNodeId.trim(),
      });
      enrollments = enrollments.map((item) => (item.id === enrollId ? res.enrollment : item));
      setStatus(`Completed bare-metal enrollment for ${res.enrollment.hostname}`);
    } catch (err) {
      setError(err, 'Failed to complete bare-metal enrollment');
    } finally {
      busy = false;
    }
  }

  // 6. Sovereign Edge handlers
  async function handleRegisterSovereignPop(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    try {
      const res = await v3v4Api.registerSovereignPop({
        pop_code: sovPopCode.trim(),
        region: sovRegion.trim(),
        cache_capacity_mb: Number(sovCacheMb),
        autonomous_ttl_seconds: Number(sovTtlSeconds),
      });
      sovereignPops = [res.pop, ...sovereignPops];
      setStatus(`Registered sovereign edge POP ${res.pop.pop_code}`);
    } catch (err) {
      setError(err, 'Failed to register sovereign POP');
    } finally {
      busy = false;
    }
  }

  async function handlePartitionPop(id: string) {
    busy = true;
    try {
      const res = await v3v4Api.partitionSovereignPop(id, {
        cached_entries: Number(partCachedEntries),
        pending_mutations: Number(partPendingMutations),
      });
      sovereignPops = sovereignPops.map((p) => (p.id === id ? res.pop : p));
      setStatus(`POP ${res.pop.pop_code} entered ${res.pop.state}`);
    } catch (err) {
      setError(err, 'Failed to partition sovereign POP');
    } finally {
      busy = false;
    }
  }

  async function handleResyncPop(id: string) {
    busy = true;
    try {
      const res = await v3v4Api.resyncSovereignPop(id, {
        target_revision: Number(resyncTargetRevision),
        conflict_count: Number(resyncConflictCount),
        deterministic_digest: resyncDigest.trim(),
      });
      sovereignPops = sovereignPops.map((p) => (p.id === id ? res.pop : p));
      lastResync = res.resync;
      setStatus(`Resynced POP ${res.pop.pop_code} to revision ${res.resync.target_revision}`);
    } catch (err) {
      setError(err, 'Failed to resync sovereign POP');
    } finally {
      busy = false;
    }
  }
</script>

<DashboardLayout>
  <div class="space-y-6">
    <!-- Header -->
    <div class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
      <div>
        <h1 class="text-2xl font-bold text-gray-900 dark:text-white">
          Edge Cloud, Zero-Trust &amp; Bare-Metal Console
        </h1>
        <p class="text-sm text-gray-600 dark:text-gray-400">
          Geo-DNS &amp; POP probes (S51), SPIFFE/FIDO2 bastion (S52), S3 WORM &amp; IAM keys (S53),
          Compliance automation (S54), Bare-Metal PXE/OS (S55), and Sovereign Edge POPs (S75).
        </p>
      </div>
      <button
        type="button"
        onclick={() => void loadAll()}
        disabled={loading || busy}
        class="inline-flex items-center gap-2 rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm font-medium text-gray-700 hover:bg-gray-50 disabled:opacity-50 dark:border-gray-700 dark:bg-gray-800 dark:text-gray-200 dark:hover:bg-gray-700"
      >
        <RefreshCw class="h-4 w-4 {loading ? 'animate-spin' : ''}" />
        Refresh
      </button>
    </div>

    <!-- Summary KPI strip -->
    <div class="grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-6">
      <div class="rounded-lg border border-gray-200 bg-white p-3 dark:border-gray-800 dark:bg-gray-900">
        <div class="text-xs text-gray-500 dark:text-gray-400">Geo-DNS Policies</div>
        <div class="mt-1 text-xl font-semibold text-gray-900 dark:text-white">{geoPolicies.length}</div>
        <div class="text-xs text-emerald-600 dark:text-emerald-400">
          {healthyProbeCount}/{popProbes.length} healthy POPs
        </div>
      </div>
      <div class="rounded-lg border border-gray-200 bg-white p-3 dark:border-gray-800 dark:bg-gray-900">
        <div class="text-xs text-gray-500 dark:text-gray-400">SPIFFE Identities</div>
        <div class="mt-1 text-xl font-semibold text-gray-900 dark:text-white">{activeIdentityCount}</div>
        <div class="text-xs text-gray-500 dark:text-gray-400">{activeSessionCount} active bastion</div>
      </div>
      <div class="rounded-lg border border-gray-200 bg-white p-3 dark:border-gray-800 dark:bg-gray-900">
        <div class="text-xs text-gray-500 dark:text-gray-400">S3 WORM Buckets</div>
        <div class="mt-1 text-xl font-semibold text-gray-900 dark:text-white">{buckets.length}</div>
        <div class="text-xs text-gray-500 dark:text-gray-400">{bucketKeys.length} keys loaded</div>
      </div>
      <div class="rounded-lg border border-gray-200 bg-white p-3 dark:border-gray-800 dark:bg-gray-900">
        <div class="text-xs text-gray-500 dark:text-gray-400">Compliance Controls</div>
        <div class="mt-1 text-xl font-semibold text-gray-900 dark:text-white">
          {complianceControls.length}
        </div>
        <div class="text-xs text-amber-600 dark:text-amber-400">
          {driftControlCount} drift detected
        </div>
      </div>
      <div class="rounded-lg border border-gray-200 bg-white p-3 dark:border-gray-800 dark:bg-gray-900">
        <div class="text-xs text-gray-500 dark:text-gray-400">Immutable OS Profiles</div>
        <div class="mt-1 text-xl font-semibold text-gray-900 dark:text-white">{osProfiles.length}</div>
        <div class="text-xs text-gray-500 dark:text-gray-400">{enrollments.length} enrollments</div>
      </div>
      <div class="rounded-lg border border-gray-200 bg-white p-3 dark:border-gray-800 dark:bg-gray-900">
        <div class="text-xs text-gray-500 dark:text-gray-400">Sovereign POPs</div>
        <div class="mt-1 text-xl font-semibold text-gray-900 dark:text-white">{sovereignPops.length}</div>
        <div class="text-xs text-amber-600 dark:text-amber-400">
          {partitionedPopCount} autonomous
        </div>
      </div>
    </div>

    <!-- Banners -->
    {#if loading}
      <div
        role="status"
        class="rounded-lg border border-blue-200 bg-blue-50 px-4 py-3 text-sm text-blue-800 dark:border-blue-900 dark:bg-blue-950/40 dark:text-blue-200"
      >
        Loading Edge Cloud, Zero-Trust &amp; Bare-Metal telemetry...
      </div>
    {/if}

    {#if error}
      <div
        role="alert"
        class="rounded-lg border border-red-200 bg-red-50 px-4 py-3 text-sm text-red-800 dark:border-red-900 dark:bg-red-950/40 dark:text-red-200"
      >
        {error}
      </div>
    {/if}

    {#if notice}
      <div
        role="status"
        class="rounded-lg border border-emerald-200 bg-emerald-50 px-4 py-3 text-sm text-emerald-800 dark:border-emerald-900 dark:bg-emerald-950/40 dark:text-emerald-200"
      >
        {notice}
      </div>
    {/if}

    <!-- Tabs -->
    <div
      role="tablist"
      aria-label="Edge Cloud Console Sections"
      class="flex flex-wrap gap-2 border-b border-gray-200 pb-3 dark:border-gray-800"
    >
      {#each tabs as tab}
        <button
          type="button"
          role="tab"
          aria-selected={activeTab === tab.id}
          onclick={() => (activeTab = tab.id)}
          class="inline-flex items-center gap-2 rounded-lg px-3 py-2 text-sm font-medium transition-colors {activeTab ===
          tab.id
            ? 'bg-indigo-600 text-white'
            : 'bg-gray-100 text-gray-700 hover:bg-gray-200 dark:bg-gray-800 dark:text-gray-300 dark:hover:bg-gray-700'}"
        >
          {#if tab.id === 'geo_dns'}
            <Globe class="h-4 w-4" />
          {:else if tab.id === 'zero_trust'}
            <ShieldCheck class="h-4 w-4" />
          {:else if tab.id === 'object_storage'}
            <HardDrive class="h-4 w-4" />
          {:else if tab.id === 'compliance_auto'}
            <FileCheck2 class="h-4 w-4" />
          {:else if tab.id === 'baremetal'}
            <Server class="h-4 w-4" />
          {:else}
            <Network class="h-4 w-4" />
          {/if}
          <span>{tab.label}</span>
          <span
            class="rounded px-1.5 py-0.5 text-xs {activeTab === tab.id
              ? 'bg-indigo-500 text-white'
              : 'bg-gray-200 text-gray-600 dark:bg-gray-700 dark:text-gray-300'}"
          >
            {tab.badge}
          </span>
        </button>
      {/each}
    </div>

    <!-- Tab 1: Geo-DNS & POPs (S51) -->
    {#if activeTab === 'geo_dns'}
      <div role="tabpanel" aria-label="Geo-DNS and POPs" class="space-y-6">
        <div class="grid gap-6 lg:grid-cols-3">
          <form
            onsubmit={handleUpsertGeoPolicy}
            class="space-y-3 rounded-xl border border-gray-200 bg-white p-4 dark:border-gray-800 dark:bg-gray-900"
          >
            <h2 class="text-base font-semibold text-gray-900 dark:text-white">Upsert Geo-DNS Policy</h2>
            <div>
              <label for="geo-zone" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                >Zone ID</label
              >
              <input
                id="geo-zone"
                bind:value={geoZoneId}
                required
                class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <div>
              <label for="geo-fqdn" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                >FQDN</label
              >
              <input
                id="geo-fqdn"
                bind:value={geoFqdn}
                required
                class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <div class="grid grid-cols-2 gap-2">
              <div>
                <label for="geo-mode" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                  >Failover Mode</label
                >
                <select
                  id="geo-mode"
                  bind:value={geoMode}
                  class="mt-1 w-full rounded-md border border-gray-300 bg-white px-2 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                >
                  <option value="weighted_healthy">weighted_healthy</option>
                  <option value="lowest_latency">lowest_latency</option>
                  <option value="primary_with_fallback">primary_with_fallback</option>
                </select>
              </div>
              <div>
                <label
                  for="geo-threshold"
                  class="block text-xs font-medium text-gray-700 dark:text-gray-300">Threshold (ms)</label
                >
                <input
                  id="geo-threshold"
                  type="number"
                  bind:value={geoThresholdMs}
                  class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
            </div>
            <div class="grid grid-cols-2 gap-2">
              <div>
                <label for="geo-pop" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                  >Target POP ID</label
                >
                <input
                  id="geo-pop"
                  bind:value={geoTargetPopId}
                  required
                  class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label for="geo-region" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                  >Target Region</label
                >
                <input
                  id="geo-region"
                  bind:value={geoTargetRegion}
                  required
                  class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
            </div>
            <div class="grid grid-cols-2 gap-2">
              <div>
                <label for="geo-ip" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                  >Endpoint IP</label
                >
                <input
                  id="geo-ip"
                  bind:value={geoTargetIp}
                  required
                  class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label for="geo-weight" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                  >Weight</label
                >
                <input
                  id="geo-weight"
                  type="number"
                  bind:value={geoTargetWeight}
                  class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
            </div>
            <div>
              <label for="geo-countries" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                >Countries (comma-separated)</label
              >
              <input
                id="geo-countries"
                bind:value={geoTargetCountries}
                class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <label class="flex items-center gap-2 text-xs text-gray-700 dark:text-gray-300">
              <input type="checkbox" bind:checked={geoTargetFallback} />
              Fallback target
            </label>
            <button
              type="submit"
              disabled={busy}
              class="w-full rounded-lg bg-indigo-600 px-3 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-50"
            >
              Save Geo-DNS Policy
            </button>
          </form>

          <form
            onsubmit={handleRecordProbe}
            class="space-y-3 rounded-xl border border-gray-200 bg-white p-4 dark:border-gray-800 dark:bg-gray-900"
          >
            <h2 class="text-base font-semibold text-gray-900 dark:text-white">Record POP Health Probe</h2>
            <div>
              <label for="probe-pop" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                >POP ID</label
              >
              <input
                id="probe-pop"
                bind:value={probePopId}
                required
                class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <div>
              <label for="probe-region" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                >Region</label
              >
              <input
                id="probe-region"
                bind:value={probeRegion}
                required
                class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <div>
              <label for="probe-latency" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                >Latency (ms)</label
              >
              <input
                id="probe-latency"
                type="number"
                bind:value={probeLatencyMs}
                required
                class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <label class="flex items-center gap-2 text-xs text-gray-700 dark:text-gray-300">
              <input type="checkbox" bind:checked={probeHealthy} />
              POP Healthy
            </label>
            <button
              type="submit"
              disabled={busy}
              class="w-full rounded-lg bg-indigo-600 px-3 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-50"
            >
              Record Probe
            </button>
          </form>

          <form
            onsubmit={handleResolveGeo}
            class="space-y-3 rounded-xl border border-gray-200 bg-white p-4 dark:border-gray-800 dark:bg-gray-900"
          >
            <h2 class="text-base font-semibold text-gray-900 dark:text-white">Simulate Geo-DNS Resolve</h2>
            <div>
              <label for="resolve-fqdn" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                >FQDN</label
              >
              <input
                id="resolve-fqdn"
                bind:value={resolveFqdn}
                required
                class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <div class="grid grid-cols-2 gap-2">
              <div>
                <label
                  for="resolve-region"
                  class="block text-xs font-medium text-gray-700 dark:text-gray-300">Client Region</label
                >
                <input
                  id="resolve-region"
                  bind:value={resolveRegion}
                  class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label
                  for="resolve-country"
                  class="block text-xs font-medium text-gray-700 dark:text-gray-300">Client Country</label
                >
                <input
                  id="resolve-country"
                  bind:value={resolveCountry}
                  class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
            </div>
            <button
              type="submit"
              disabled={busy}
              class="w-full rounded-lg bg-slate-800 px-3 py-2 text-sm font-medium text-white hover:bg-slate-900 disabled:opacity-50 dark:bg-slate-700 dark:hover:bg-slate-600"
            >
              Resolve Route
            </button>
            {#if geoDecision}
              <div class="rounded-lg bg-gray-50 p-3 text-xs dark:bg-gray-800">
                <div class="font-semibold text-gray-900 dark:text-white">
                  Selected: {geoDecision.selected_pop_id} ({geoDecision.selected_endpoint_ip})
                </div>
                <div class="text-gray-600 dark:text-gray-300">
                  {geoDecision.reason} • failover={String(geoDecision.failover_active)}
                </div>
              </div>
            {/if}
          </form>
        </div>

        <div class="grid gap-6 lg:grid-cols-2">
          <div class="overflow-x-auto rounded-xl border border-gray-200 bg-white dark:border-gray-800 dark:bg-gray-900">
            <div class="border-b border-gray-200 px-4 py-3 text-sm font-semibold text-gray-900 dark:border-gray-800 dark:text-white">
              Geo-DNS Policies
            </div>
            <table class="w-full text-left text-sm">
              <thead class="bg-gray-50 text-xs uppercase text-gray-500 dark:bg-gray-800 dark:text-gray-400">
                <tr>
                  <th class="px-4 py-2">FQDN</th>
                  <th class="px-4 py-2">Mode</th>
                  <th class="px-4 py-2">Targets</th>
                  <th class="px-4 py-2">Threshold</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-gray-200 dark:divide-gray-800">
                {#each geoPolicies as policy}
                  <tr>
                    <td class="px-4 py-2 font-medium text-gray-900 dark:text-white">{policy.fqdn}</td>
                    <td class="px-4 py-2 text-gray-600 dark:text-gray-300">{policy.mode}</td>
                    <td class="px-4 py-2 text-gray-600 dark:text-gray-300">{policy.targets.length}</td>
                    <td class="px-4 py-2 text-gray-600 dark:text-gray-300">{policy.failover_threshold_ms} ms</td>
                  </tr>
                {:else}
                  <tr>
                    <td colspan="4" class="px-4 py-4 text-center text-gray-500 dark:text-gray-400">
                      No Geo-DNS policies configured.
                    </td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>

          <div class="overflow-x-auto rounded-xl border border-gray-200 bg-white dark:border-gray-800 dark:bg-gray-900">
            <div class="border-b border-gray-200 px-4 py-3 text-sm font-semibold text-gray-900 dark:border-gray-800 dark:text-white">
              POP Health Probes
            </div>
            <table class="w-full text-left text-sm">
              <thead class="bg-gray-50 text-xs uppercase text-gray-500 dark:bg-gray-800 dark:text-gray-400">
                <tr>
                  <th class="px-4 py-2">POP</th>
                  <th class="px-4 py-2">Region</th>
                  <th class="px-4 py-2">Status</th>
                  <th class="px-4 py-2">Latency</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-gray-200 dark:divide-gray-800">
                {#each popProbes as probe}
                  <tr>
                    <td class="px-4 py-2 font-medium text-gray-900 dark:text-white">{probe.pop_id}</td>
                    <td class="px-4 py-2 text-gray-600 dark:text-gray-300">{probe.region}</td>
                    <td class="px-4 py-2">
                      <span
                        class="rounded px-2 py-0.5 text-xs font-medium {probe.healthy
                          ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-900/40 dark:text-emerald-300'
                          : 'bg-red-100 text-red-800 dark:bg-red-900/40 dark:text-red-300'}"
                      >
                        {probe.healthy ? 'healthy' : 'unhealthy'}
                      </span>
                    </td>
                    <td class="px-4 py-2 text-gray-600 dark:text-gray-300">{probe.latency_ms} ms</td>
                  </tr>
                {:else}
                  <tr>
                    <td colspan="4" class="px-4 py-4 text-center text-gray-500 dark:text-gray-400">
                      No POP probes recorded.
                    </td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        </div>
      </div>
    {/if}

    <!-- Tab 2: Zero-Trust & Bastion (S52) -->
    {#if activeTab === 'zero_trust'}
      <div role="tabpanel" aria-label="Zero-Trust and Bastion" class="space-y-6">
        <div class="grid gap-6 lg:grid-cols-3">
          <form
            onsubmit={handleRegisterSpiffe}
            class="space-y-3 rounded-xl border border-gray-200 bg-white p-4 dark:border-gray-800 dark:bg-gray-900"
          >
            <h2 class="text-base font-semibold text-gray-900 dark:text-white">
              Register SPIFFE Workload
            </h2>
            <div>
              <label for="spiffe-id" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                >SPIFFE ID</label
              >
              <input
                id="spiffe-id"
                bind:value={spiffeId}
                required
                class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <div class="grid grid-cols-2 gap-2">
              <div>
                <label
                  for="spiffe-domain"
                  class="block text-xs font-medium text-gray-700 dark:text-gray-300">Trust Domain</label
                >
                <input
                  id="spiffe-domain"
                  bind:value={spiffeTrustDomain}
                  required
                  class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label
                  for="spiffe-serial"
                  class="block text-xs font-medium text-gray-700 dark:text-gray-300">Cert Serial</label
                >
                <input
                  id="spiffe-serial"
                  bind:value={spiffeCertSerial}
                  required
                  class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
            </div>
            <div>
              <label for="spiffe-ttl" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                >TTL (hours)</label
              >
              <input
                id="spiffe-ttl"
                type="number"
                bind:value={spiffeTtlHours}
                class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <label class="flex items-center gap-2 text-xs text-gray-700 dark:text-gray-300">
              <input type="checkbox" bind:checked={spiffeMtlsEnforced} />
              Enforce mTLS
            </label>
            <button
              type="submit"
              disabled={busy}
              class="w-full rounded-lg bg-indigo-600 px-3 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-50"
            >
              Register Workload
            </button>
          </form>

          <form
            onsubmit={handleSaveHardwarePolicy}
            class="space-y-3 rounded-xl border border-gray-200 bg-white p-4 dark:border-gray-800 dark:bg-gray-900"
          >
            <h2 class="text-base font-semibold text-gray-900 dark:text-white">Hardware Auth Policy</h2>
            <label class="flex items-center gap-2 text-xs text-gray-700 dark:text-gray-300">
              <input type="checkbox" bind:checked={hwRequireFido2} />
              Require FIDO2 for Root
            </label>
            <label class="flex items-center gap-2 text-xs text-gray-700 dark:text-gray-300">
              <input type="checkbox" bind:checked={hwRequirePkcs11} />
              Require PKCS#11 HSM
            </label>
            <div>
              <label for="hw-aaguids" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                >Allowed AAGUIDs (comma-separated)</label
              >
              <input
                id="hw-aaguids"
                bind:value={hwAllowedAaguids}
                class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <div>
              <label for="hw-ttl" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                >Max Session TTL (seconds)</label
              >
              <input
                id="hw-ttl"
                type="number"
                bind:value={hwMaxSessionTtl}
                class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <button
              type="submit"
              disabled={busy}
              class="w-full rounded-lg bg-indigo-600 px-3 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-50"
            >
              Update Hardware Policy
            </button>
          </form>

          <form
            onsubmit={handleIssueBastion}
            class="space-y-3 rounded-xl border border-gray-200 bg-white p-4 dark:border-gray-800 dark:bg-gray-900"
          >
            <h2 class="text-base font-semibold text-gray-900 dark:text-white">Issue Bastion Session</h2>
            <div class="grid grid-cols-2 gap-2">
              <div>
                <label
                  for="bastion-op"
                  class="block text-xs font-medium text-gray-700 dark:text-gray-300">Operator ID</label
                >
                <input
                  id="bastion-op"
                  bind:value={bastionOperatorId}
                  required
                  class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label
                  for="bastion-node"
                  class="block text-xs font-medium text-gray-700 dark:text-gray-300">Target Node</label
                >
                <input
                  id="bastion-node"
                  bind:value={bastionTargetNodeId}
                  required
                  class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
            </div>
            <div>
              <label for="bastion-reason" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                >Reason</label
              >
              <input
                id="bastion-reason"
                bind:value={bastionReason}
                required
                class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <div>
              <label for="bastion-ttl" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                >TTL (seconds)</label
              >
              <input
                id="bastion-ttl"
                type="number"
                bind:value={bastionTtlSeconds}
                required
                class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <label class="flex items-center gap-2 text-xs text-gray-700 dark:text-gray-300">
              <input type="checkbox" bind:checked={bastionHardwareVerified} />
              Hardware verified
            </label>
            <button
              type="submit"
              disabled={busy}
              class="w-full rounded-lg bg-indigo-600 px-3 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-50"
            >
              Issue Bastion Session
            </button>
          </form>
        </div>

        <div class="grid gap-6 lg:grid-cols-2">
          <div class="overflow-x-auto rounded-xl border border-gray-200 bg-white dark:border-gray-800 dark:bg-gray-900">
            <div class="border-b border-gray-200 px-4 py-3 text-sm font-semibold text-gray-900 dark:border-gray-800 dark:text-white">
              SPIFFE Workload Identities
            </div>
            <table class="w-full text-left text-sm">
              <thead class="bg-gray-50 text-xs uppercase text-gray-500 dark:bg-gray-800 dark:text-gray-400">
                <tr>
                  <th class="px-4 py-2">SPIFFE ID</th>
                  <th class="px-4 py-2">Serial</th>
                  <th class="px-4 py-2">Status</th>
                  <th class="px-4 py-2">Action</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-gray-200 dark:divide-gray-800">
                {#each spiffeIdentities as ident}
                  <tr>
                    <td class="px-4 py-2 font-mono text-xs text-gray-900 dark:text-white">
                      {ident.spiffe_id}
                    </td>
                    <td class="px-4 py-2 text-gray-600 dark:text-gray-300">{ident.cert_serial}</td>
                    <td class="px-4 py-2">
                      <span
                        class="rounded px-2 py-0.5 text-xs font-medium {ident.revoked
                          ? 'bg-red-100 text-red-800 dark:bg-red-900/40 dark:text-red-300'
                          : 'bg-emerald-100 text-emerald-800 dark:bg-emerald-900/40 dark:text-emerald-300'}"
                      >
                        {ident.revoked ? 'revoked' : 'active'}
                      </span>
                    </td>
                    <td class="px-4 py-2">
                      {#if !ident.revoked}
                        <button
                          type="button"
                          disabled={busy}
                          onclick={() => void handleRevokeSpiffe(ident.id)}
                          class="text-xs font-medium text-red-600 hover:underline dark:text-red-400"
                        >
                          Revoke
                        </button>
                      {/if}
                    </td>
                  </tr>
                {:else}
                  <tr>
                    <td colspan="4" class="px-4 py-4 text-center text-gray-500 dark:text-gray-400">
                      No SPIFFE identities registered.
                    </td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>

          <div class="overflow-x-auto rounded-xl border border-gray-200 bg-white dark:border-gray-800 dark:bg-gray-900">
            <div class="border-b border-gray-200 px-4 py-3 text-sm font-semibold text-gray-900 dark:border-gray-800 dark:text-white">
              Bastion Sessions
            </div>
            <table class="w-full text-left text-sm">
              <thead class="bg-gray-50 text-xs uppercase text-gray-500 dark:bg-gray-800 dark:text-gray-400">
                <tr>
                  <th class="px-4 py-2">Operator</th>
                  <th class="px-4 py-2">Target</th>
                  <th class="px-4 py-2">Status</th>
                  <th class="px-4 py-2">Action</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-gray-200 dark:divide-gray-800">
                {#each bastionSessions as sess}
                  <tr>
                    <td class="px-4 py-2 font-medium text-gray-900 dark:text-white">{sess.operator_id}</td>
                    <td class="px-4 py-2 text-gray-600 dark:text-gray-300">{sess.target_node_id}</td>
                    <td class="px-4 py-2">
                      <span
                        class="rounded px-2 py-0.5 text-xs font-medium {sess.revoked
                          ? 'bg-red-100 text-red-800 dark:bg-red-900/40 dark:text-red-300'
                          : 'bg-emerald-100 text-emerald-800 dark:bg-emerald-900/40 dark:text-emerald-300'}"
                      >
                        {sess.revoked ? 'revoked' : 'active'}
                      </span>
                    </td>
                    <td class="px-4 py-2">
                      {#if !sess.revoked}
                        <button
                          type="button"
                          disabled={busy}
                          onclick={() => void handleRevokeBastion(sess.id)}
                          class="text-xs font-medium text-red-600 hover:underline dark:text-red-400"
                        >
                          Revoke
                        </button>
                      {/if}
                    </td>
                  </tr>
                {:else}
                  <tr>
                    <td colspan="4" class="px-4 py-4 text-center text-gray-500 dark:text-gray-400">
                      No bastion sessions issued.
                    </td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        </div>
      </div>
    {/if}

    <!-- Tab 3: S3 WORM Object Storage (S53) -->
    {#if activeTab === 'object_storage'}
      <div role="tabpanel" aria-label="S3 WORM Object Storage" class="space-y-6">
        {#if lastIssuedSecret}
          <div
            role="status"
            class="rounded-lg border border-amber-300 bg-amber-50 px-4 py-3 text-sm text-amber-900 dark:border-amber-800 dark:bg-amber-950/40 dark:text-amber-200"
          >
            New IAM Secret Key (copy now): <code class="font-mono font-semibold">{lastIssuedSecret}</code>
          </div>
        {/if}

        <div class="grid gap-6 lg:grid-cols-3">
          <form
            onsubmit={handleCreateBucket}
            class="space-y-3 rounded-xl border border-gray-200 bg-white p-4 dark:border-gray-800 dark:bg-gray-900"
          >
            <h2 class="text-base font-semibold text-gray-900 dark:text-white">Create S3 WORM Bucket</h2>
            <div>
              <label for="bucket-name" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                >Bucket Name</label
              >
              <input
                id="bucket-name"
                bind:value={bucketName}
                required
                class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <div class="grid grid-cols-2 gap-2">
              <div>
                <label
                  for="bucket-driver"
                  class="block text-xs font-medium text-gray-700 dark:text-gray-300">Driver</label
                >
                <select
                  id="bucket-driver"
                  bind:value={bucketDriver}
                  class="mt-1 w-full rounded-md border border-gray-300 bg-white px-2 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                >
                  <option value="minio">minio</option>
                  <option value="ceph_rgw">ceph_rgw</option>
                </select>
              </div>
              <div>
                <label
                  for="bucket-region"
                  class="block text-xs font-medium text-gray-700 dark:text-gray-300">Region</label
                >
                <input
                  id="bucket-region"
                  bind:value={bucketRegion}
                  required
                  class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
            </div>
            <div class="grid grid-cols-2 gap-2">
              <div>
                <label for="bucket-worm" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                  >WORM Retention (days)</label
                >
                <input
                  id="bucket-worm"
                  type="number"
                  bind:value={bucketWormDays}
                  class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label
                  for="bucket-expire"
                  class="block text-xs font-medium text-gray-700 dark:text-gray-300">Expire (days)</label
                >
                <input
                  id="bucket-expire"
                  type="number"
                  bind:value={bucketExpireDays}
                  class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
            </div>
            <label class="flex items-center gap-2 text-xs text-gray-700 dark:text-gray-300">
              <input type="checkbox" bind:checked={bucketVersioning} />
              Enable versioning
            </label>
            <button
              type="submit"
              disabled={busy}
              class="w-full rounded-lg bg-indigo-600 px-3 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-50"
            >
              Create Bucket
            </button>
          </form>

          <form
            onsubmit={handleUpdateLifecycle}
            class="space-y-3 rounded-xl border border-gray-200 bg-white p-4 dark:border-gray-800 dark:bg-gray-900"
          >
            <h2 class="text-base font-semibold text-gray-900 dark:text-white">
              Update Bucket Lifecycle
            </h2>
            <div class="text-xs text-gray-500 dark:text-gray-400">
              Target: {selectedBucket ? selectedBucket.name : 'Select a bucket below'}
            </div>
            <div>
              <label for="lc-worm" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                >WORM Retention (days)</label
              >
              <input
                id="lc-worm"
                type="number"
                bind:value={lifecycleWormDays}
                class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <div>
              <label for="lc-expire" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                >Lifecycle Expire (days)</label
              >
              <input
                id="lc-expire"
                type="number"
                bind:value={lifecycleExpireDays}
                class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <div>
              <label for="lc-repl" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                >Replication Region</label
              >
              <input
                id="lc-repl"
                bind:value={lifecycleReplRegion}
                class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <button
              type="submit"
              disabled={busy || !selectedBucketId}
              class="w-full rounded-lg bg-indigo-600 px-3 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-50"
            >
              Update Lifecycle
            </button>
          </form>

          <form
            onsubmit={handleIssueBucketKey}
            class="space-y-3 rounded-xl border border-gray-200 bg-white p-4 dark:border-gray-800 dark:bg-gray-900"
          >
            <h2 class="text-base font-semibold text-gray-900 dark:text-white">Issue Bucket IAM Key</h2>
            <div class="text-xs text-gray-500 dark:text-gray-400">
              Bucket: {selectedBucket ? selectedBucket.name : 'Select a bucket below'}
            </div>
            <div>
              <label for="key-label" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                >Key Label</label
              >
              <input
                id="key-label"
                bind:value={keyLabel}
                required
                class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <div>
              <label for="key-perm" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                >Permission</label
              >
              <select
                id="key-perm"
                bind:value={keyPermission}
                class="mt-1 w-full rounded-md border border-gray-300 bg-white px-2 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              >
                <option value="read_only">read_only</option>
                <option value="read_write">read_write</option>
              </select>
            </div>
            <button
              type="submit"
              disabled={busy || !selectedBucketId}
              class="w-full rounded-lg bg-indigo-600 px-3 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-50"
            >
              Issue IAM Key
            </button>
          </form>
        </div>

        <div class="grid gap-6 lg:grid-cols-2">
          <div class="overflow-x-auto rounded-xl border border-gray-200 bg-white dark:border-gray-800 dark:bg-gray-900">
            <div class="border-b border-gray-200 px-4 py-3 text-sm font-semibold text-gray-900 dark:border-gray-800 dark:text-white">
              S3 WORM Buckets
            </div>
            <table class="w-full text-left text-sm">
              <thead class="bg-gray-50 text-xs uppercase text-gray-500 dark:bg-gray-800 dark:text-gray-400">
                <tr>
                  <th class="px-4 py-2">Name</th>
                  <th class="px-4 py-2">Driver</th>
                  <th class="px-4 py-2">WORM</th>
                  <th class="px-4 py-2">Action</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-gray-200 dark:divide-gray-800">
                {#each buckets as b}
                  <tr class={b.id === selectedBucketId ? 'bg-indigo-50/50 dark:bg-indigo-950/30' : ''}>
                    <td class="px-4 py-2 font-medium text-gray-900 dark:text-white">{b.name}</td>
                    <td class="px-4 py-2 text-gray-600 dark:text-gray-300">{b.driver}</td>
                    <td class="px-4 py-2 text-gray-600 dark:text-gray-300">{b.worm_retention_days}d</td>
                    <td class="px-4 py-2">
                      <button
                        type="button"
                        onclick={() => void handleSelectBucket(b.id)}
                        class="text-xs font-medium text-indigo-600 hover:underline dark:text-indigo-400"
                      >
                        Manage Keys
                      </button>
                    </td>
                  </tr>
                {:else}
                  <tr>
                    <td colspan="4" class="px-4 py-4 text-center text-gray-500 dark:text-gray-400">
                      No buckets created.
                    </td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>

          <div class="overflow-x-auto rounded-xl border border-gray-200 bg-white dark:border-gray-800 dark:bg-gray-900">
            <div class="border-b border-gray-200 px-4 py-3 text-sm font-semibold text-gray-900 dark:border-gray-800 dark:text-white">
              Bucket IAM Keys
            </div>
            <table class="w-full text-left text-sm">
              <thead class="bg-gray-50 text-xs uppercase text-gray-500 dark:bg-gray-800 dark:text-gray-400">
                <tr>
                  <th class="px-4 py-2">Label</th>
                  <th class="px-4 py-2">Access Key</th>
                  <th class="px-4 py-2">Perm</th>
                  <th class="px-4 py-2">Action</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-gray-200 dark:divide-gray-800">
                {#each bucketKeys as k}
                  <tr>
                    <td class="px-4 py-2 font-medium text-gray-900 dark:text-white">{k.label}</td>
                    <td class="px-4 py-2 font-mono text-xs text-gray-600 dark:text-gray-300">{k.access_key}</td>
                    <td class="px-4 py-2 text-gray-600 dark:text-gray-300">{k.permission}</td>
                    <td class="px-4 py-2">
                      {#if !k.revoked}
                        <button
                          type="button"
                          disabled={busy}
                          onclick={() => void handleRevokeBucketKey(k.id)}
                          class="text-xs font-medium text-red-600 hover:underline dark:text-red-400"
                        >
                          Revoke
                        </button>
                      {:else}
                        <span class="text-xs text-gray-400">revoked</span>
                      {/if}
                    </td>
                  </tr>
                {:else}
                  <tr>
                    <td colspan="4" class="px-4 py-4 text-center text-gray-500 dark:text-gray-400">
                      No IAM keys for selected bucket.
                    </td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        </div>
      </div>
    {/if}

    <!-- Tab 4: Compliance Automation (S54) -->
    {#if activeTab === 'compliance_auto'}
      <div role="tabpanel" aria-label="Compliance Automation" class="space-y-6">
        <div class="grid gap-6 lg:grid-cols-2">
          <form
            onsubmit={handleRecordControl}
            class="space-y-3 rounded-xl border border-gray-200 bg-white p-4 dark:border-gray-800 dark:bg-gray-900"
          >
            <h2 class="text-base font-semibold text-gray-900 dark:text-white">
              Record Control Evaluation
            </h2>
            <div class="grid grid-cols-3 gap-2">
              <div>
                <label for="ctrl-fw" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                  >Framework</label
                >
                <select
                  id="ctrl-fw"
                  bind:value={ctrlFramework}
                  class="mt-1 w-full rounded-md border border-gray-300 bg-white px-2 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                >
                  <option value="soc2">soc2</option>
                  <option value="iso27001">iso27001</option>
                  <option value="gdpr">gdpr</option>
                  <option value="hipaa">hipaa</option>
                </select>
              </div>
              <div>
                <label for="ctrl-code" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                  >Control Code</label
                >
                <input
                  id="ctrl-code"
                  bind:value={ctrlCode}
                  required
                  class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label for="ctrl-status" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                  >Status</label
                >
                <select
                  id="ctrl-status"
                  bind:value={ctrlStatus}
                  class="mt-1 w-full rounded-md border border-gray-300 bg-white px-2 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                >
                  <option value="pass">pass</option>
                  <option value="drift">drift</option>
                  <option value="fail">fail</option>
                </select>
              </div>
            </div>
            <div>
              <label for="ctrl-title" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                >Control Title</label
              >
              <input
                id="ctrl-title"
                bind:value={ctrlTitle}
                required
                class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <div>
              <label for="ctrl-ev" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                >Evidence Summary</label
              >
              <input
                id="ctrl-ev"
                bind:value={ctrlEvidence}
                required
                class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <button
              type="submit"
              disabled={busy}
              class="w-full rounded-lg bg-indigo-600 px-3 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-50"
            >
              Record Control
            </button>
          </form>

          <form
            onsubmit={handleGenerateBundle}
            class="space-y-3 rounded-xl border border-gray-200 bg-white p-4 dark:border-gray-800 dark:bg-gray-900"
          >
            <h2 class="text-base font-semibold text-gray-900 dark:text-white">
              Generate Signed Evidence Bundle
            </h2>
            <div>
              <label for="bundle-fw" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                >Framework</label
              >
              <select
                id="bundle-fw"
                bind:value={bundleFramework}
                class="mt-1 w-full rounded-md border border-gray-300 bg-white px-2 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              >
                <option value="soc2">soc2</option>
                <option value="iso27001">iso27001</option>
                <option value="gdpr">gdpr</option>
                <option value="hipaa">hipaa</option>
              </select>
            </div>
            <button
              type="submit"
              disabled={busy}
              class="w-full rounded-lg bg-indigo-600 px-3 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-50"
            >
              Generate Evidence Bundle
            </button>
          </form>
        </div>

        <div class="grid gap-6 lg:grid-cols-2">
          <div class="overflow-x-auto rounded-xl border border-gray-200 bg-white dark:border-gray-800 dark:bg-gray-900">
            <div class="border-b border-gray-200 px-4 py-3 text-sm font-semibold text-gray-900 dark:border-gray-800 dark:text-white">
              Compliance Controls
            </div>
            <table class="w-full text-left text-sm">
              <thead class="bg-gray-50 text-xs uppercase text-gray-500 dark:bg-gray-800 dark:text-gray-400">
                <tr>
                  <th class="px-4 py-2">Code</th>
                  <th class="px-4 py-2">Framework</th>
                  <th class="px-4 py-2">Title</th>
                  <th class="px-4 py-2">Status</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-gray-200 dark:divide-gray-800">
                {#each complianceControls as ctrl}
                  <tr>
                    <td class="px-4 py-2 font-mono text-xs text-gray-900 dark:text-white">
                      {ctrl.control_code}
                    </td>
                    <td class="px-4 py-2 text-gray-600 dark:text-gray-300">{ctrl.framework}</td>
                    <td class="px-4 py-2 text-gray-600 dark:text-gray-300">{ctrl.title}</td>
                    <td class="px-4 py-2">
                      <span
                        class="rounded px-2 py-0.5 text-xs font-medium {ctrl.status === 'pass'
                          ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-900/40 dark:text-emerald-300'
                          : 'bg-amber-100 text-amber-800 dark:bg-amber-900/40 dark:text-amber-300'}"
                      >
                        {ctrl.status}
                      </span>
                    </td>
                  </tr>
                {:else}
                  <tr>
                    <td colspan="4" class="px-4 py-4 text-center text-gray-500 dark:text-gray-400">
                      No compliance controls recorded.
                    </td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>

          <div class="overflow-x-auto rounded-xl border border-gray-200 bg-white dark:border-gray-800 dark:bg-gray-900">
            <div class="border-b border-gray-200 px-4 py-3 text-sm font-semibold text-gray-900 dark:border-gray-800 dark:text-white">
              Signed Evidence Bundles
            </div>
            <table class="w-full text-left text-sm">
              <thead class="bg-gray-50 text-xs uppercase text-gray-500 dark:bg-gray-800 dark:text-gray-400">
                <tr>
                  <th class="px-4 py-2">Framework</th>
                  <th class="px-4 py-2">Passing</th>
                  <th class="px-4 py-2">Drift</th>
                  <th class="px-4 py-2">SHA-256</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-gray-200 dark:divide-gray-800">
                {#each complianceBundles as b}
                  <tr>
                    <td class="px-4 py-2 font-medium uppercase text-gray-900 dark:text-white">
                      {b.framework}
                    </td>
                    <td class="px-4 py-2 text-gray-600 dark:text-gray-300">
                      {b.passing_count}/{b.control_count}
                    </td>
                    <td class="px-4 py-2 text-gray-600 dark:text-gray-300">{b.drift_count}</td>
                    <td class="px-4 py-2 font-mono text-xs text-gray-600 dark:text-gray-300">
                      {b.bundle_sha256.slice(0, 14)}
                    </td>
                  </tr>
                {:else}
                  <tr>
                    <td colspan="4" class="px-4 py-4 text-center text-gray-500 dark:text-gray-400">
                      No evidence bundles generated.
                    </td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        </div>
      </div>
    {/if}

    <!-- Tab 5: Bare-Metal & Immutable OS (S55) -->
    {#if activeTab === 'baremetal'}
      <div role="tabpanel" aria-label="Bare-Metal and PXE" class="space-y-6">
        <div class="grid gap-6 lg:grid-cols-2">
          <form
            onsubmit={handleCreateOsProfile}
            class="space-y-3 rounded-xl border border-gray-200 bg-white p-4 dark:border-gray-800 dark:bg-gray-900"
          >
            <h2 class="text-base font-semibold text-gray-900 dark:text-white">
              Create Immutable OS Profile
            </h2>
            <div class="grid grid-cols-2 gap-2">
              <div>
                <label for="os-name" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                  >Profile Name</label
                >
                <input
                  id="os-name"
                  bind:value={osName}
                  required
                  class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label for="os-format" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                  >Provision Format</label
                >
                <select
                  id="os-format"
                  bind:value={osFormat}
                  class="mt-1 w-full rounded-md border border-gray-300 bg-white px-2 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                >
                  <option value="ignition">ignition</option>
                  <option value="cloud_init">cloud_init</option>
                </select>
              </div>
            </div>
            <div>
              <label for="os-uri" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                >Image URI</label
              >
              <input
                id="os-uri"
                bind:value={osImageUri}
                required
                class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <div>
              <label for="os-sha" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                >Image SHA-256</label
              >
              <input
                id="os-sha"
                bind:value={osSha256}
                required
                class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <button
              type="submit"
              disabled={busy}
              class="w-full rounded-lg bg-indigo-600 px-3 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-50"
            >
              Create OS Profile
            </button>
          </form>

          <form
            onsubmit={handleGenerateCloudInit}
            class="space-y-3 rounded-xl border border-gray-200 bg-white p-4 dark:border-gray-800 dark:bg-gray-900"
          >
            <h2 class="text-base font-semibold text-gray-900 dark:text-white">
              Generate PXE / Cloud-Init Enrollment
            </h2>
            <div>
              <label for="ci-profile" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                >OS Profile</label
              >
              <select
                id="ci-profile"
                bind:value={ciProfileId}
                required
                class="mt-1 w-full rounded-md border border-gray-300 bg-white px-2 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              >
                {#each osProfiles as p}
                  <option value={p.id}>{p.name} ({p.active_slot})</option>
                {/each}
              </select>
            </div>
            <div class="grid grid-cols-2 gap-2">
              <div>
                <label for="ci-host" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                  >Hostname</label
                >
                <input
                  id="ci-host"
                  bind:value={ciHostname}
                  required
                  class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label for="ci-mac" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                  >MAC Address</label
                >
                <input
                  id="ci-mac"
                  bind:value={ciMacAddress}
                  required
                  class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
            </div>
            <div>
              <label for="ci-cp" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                >Control Plane URL</label
              >
              <input
                id="ci-cp"
                bind:value={ciControlPlaneUrl}
                required
                class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <button
              type="submit"
              disabled={busy || !ciProfileId}
              class="w-full rounded-lg bg-indigo-600 px-3 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-50"
            >
              Generate Cloud-Init
            </button>
          </form>
        </div>

        <div class="grid gap-6 lg:grid-cols-2">
          <div class="overflow-x-auto rounded-xl border border-gray-200 bg-white dark:border-gray-800 dark:bg-gray-900">
            <div class="border-b border-gray-200 px-4 py-3 text-sm font-semibold text-gray-900 dark:border-gray-800 dark:text-white">
              Immutable OS Profiles
            </div>
            <table class="w-full text-left text-sm">
              <thead class="bg-gray-50 text-xs uppercase text-gray-500 dark:bg-gray-800 dark:text-gray-400">
                <tr>
                  <th class="px-4 py-2">Name</th>
                  <th class="px-4 py-2">Format</th>
                  <th class="px-4 py-2">Slot</th>
                  <th class="px-4 py-2">Action</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-gray-200 dark:divide-gray-800">
                {#each osProfiles as p}
                  <tr>
                    <td class="px-4 py-2 font-medium text-gray-900 dark:text-white">{p.name}</td>
                    <td class="px-4 py-2 text-gray-600 dark:text-gray-300">{p.provision_format}</td>
                    <td class="px-4 py-2 text-gray-600 dark:text-gray-300">{p.active_slot}</td>
                    <td class="px-4 py-2">
                      <button
                        type="button"
                        disabled={busy}
                        onclick={() => void handleRollbackProfile(p.id)}
                        class="text-xs font-medium text-indigo-600 hover:underline dark:text-indigo-400"
                      >
                        Rollback
                      </button>
                    </td>
                  </tr>
                {:else}
                  <tr>
                    <td colspan="4" class="px-4 py-4 text-center text-gray-500 dark:text-gray-400">
                      No OS profiles configured.
                    </td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>

          <div class="overflow-x-auto rounded-xl border border-gray-200 bg-white dark:border-gray-800 dark:bg-gray-900">
            <div class="flex items-center justify-between border-b border-gray-200 px-4 py-3 dark:border-gray-800">
              <span class="text-sm font-semibold text-gray-900 dark:text-white">
                Bare-Metal Enrollments
              </span>
              <div class="flex items-center gap-2">
                <label for="enroll-node-id" class="text-xs text-gray-500 dark:text-gray-400">Node ID</label>
                <input
                  id="enroll-node-id"
                  bind:value={completeNodeId}
                  class="w-32 rounded border border-gray-300 px-2 py-1 text-xs dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
            </div>
            <table class="w-full text-left text-sm">
              <thead class="bg-gray-50 text-xs uppercase text-gray-500 dark:bg-gray-800 dark:text-gray-400">
                <tr>
                  <th class="px-4 py-2">Hostname</th>
                  <th class="px-4 py-2">MAC</th>
                  <th class="px-4 py-2">State</th>
                  <th class="px-4 py-2">Action</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-gray-200 dark:divide-gray-800">
                {#each enrollments as enr}
                  <tr>
                    <td class="px-4 py-2 font-medium text-gray-900 dark:text-white">{enr.hostname}</td>
                    <td class="px-4 py-2 font-mono text-xs text-gray-600 dark:text-gray-300">
                      {enr.mac_address}
                    </td>
                    <td class="px-4 py-2 text-gray-600 dark:text-gray-300">
                      {enr.enrolled ? `enrolled (${enr.enrolled_node_id})` : 'pending'}
                    </td>
                    <td class="px-4 py-2">
                      {#if !enr.enrolled}
                        <button
                          type="button"
                          disabled={busy}
                          onclick={() => void handleCompleteEnroll(enr.id)}
                          class="text-xs font-medium text-emerald-600 hover:underline dark:text-emerald-400"
                        >
                          Complete Enroll
                        </button>
                      {/if}
                    </td>
                  </tr>
                {:else}
                  <tr>
                    <td colspan="4" class="px-4 py-4 text-center text-gray-500 dark:text-gray-400">
                      Generate a Cloud-Init payload to stage an enrollment.
                    </td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        </div>
      </div>
    {/if}

    <!-- Tab 6: Sovereign Edge (S75) -->
    {#if activeTab === 'sovereign_edge'}
      <div role="tabpanel" aria-label="Sovereign Edge" class="space-y-6">
        <div class="grid gap-6 lg:grid-cols-2">
          <form
            onsubmit={handleRegisterSovereignPop}
            class="space-y-3 rounded-xl border border-gray-200 bg-white p-4 dark:border-gray-800 dark:bg-gray-900"
          >
            <h2 class="text-base font-semibold text-gray-900 dark:text-white">
              Register Sovereign Edge POP
            </h2>
            <div class="grid grid-cols-2 gap-2">
              <div>
                <label for="sov-code" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                  >POP Code</label
                >
                <input
                  id="sov-code"
                  bind:value={sovPopCode}
                  required
                  class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label for="sov-region" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                  >Residency Region</label
                >
                <input
                  id="sov-region"
                  bind:value={sovRegion}
                  required
                  class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
            </div>
            <div class="grid grid-cols-2 gap-2">
              <div>
                <label for="sov-cache" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                  >Cache Capacity (MB)</label
                >
                <input
                  id="sov-cache"
                  type="number"
                  bind:value={sovCacheMb}
                  required
                  class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label for="sov-ttl" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                  >Autonomous TTL (s)</label
                >
                <input
                  id="sov-ttl"
                  type="number"
                  bind:value={sovTtlSeconds}
                  class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
            </div>
            <button
              type="submit"
              disabled={busy}
              class="w-full rounded-lg bg-indigo-600 px-3 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-50"
            >
              Register Sovereign POP
            </button>
          </form>

          <div class="space-y-3 rounded-xl border border-gray-200 bg-white p-4 dark:border-gray-800 dark:bg-gray-900">
            <h2 class="text-base font-semibold text-gray-900 dark:text-white">
              Partition &amp; Resync Parameters
            </h2>
            <div class="grid grid-cols-2 gap-2">
              <div>
                <label for="part-cached" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                  >Cached Entries</label
                >
                <input
                  id="part-cached"
                  type="number"
                  bind:value={partCachedEntries}
                  class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label for="part-mut" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                  >Pending Mutations</label
                >
                <input
                  id="part-mut"
                  type="number"
                  bind:value={partPendingMutations}
                  class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
            </div>
            <div class="grid grid-cols-2 gap-2">
              <div>
                <label for="resync-rev" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                  >Target Revision</label
                >
                <input
                  id="resync-rev"
                  type="number"
                  bind:value={resyncTargetRevision}
                  class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label for="resync-dig" class="block text-xs font-medium text-gray-700 dark:text-gray-300"
                  >Deterministic Digest</label
                >
                <input
                  id="resync-dig"
                  bind:value={resyncDigest}
                  class="mt-1 w-full rounded-md border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
            </div>
            {#if lastResync}
              <div class="rounded-lg bg-gray-50 p-3 text-xs text-gray-700 dark:bg-gray-800 dark:text-gray-300">
                Last resync: rev {lastResync.target_revision}, replayed {lastResync.replayed_mutations}
                mutations, conflicts {lastResync.conflict_count}
              </div>
            {/if}
          </div>
        </div>

        <div class="overflow-x-auto rounded-xl border border-gray-200 bg-white dark:border-gray-800 dark:bg-gray-900">
          <div class="border-b border-gray-200 px-4 py-3 text-sm font-semibold text-gray-900 dark:border-gray-800 dark:text-white">
            Sovereign Edge POPs &amp; Residency Gates
          </div>
          <table class="w-full text-left text-sm">
            <thead class="bg-gray-50 text-xs uppercase text-gray-500 dark:bg-gray-800 dark:text-gray-400">
              <tr>
                <th class="px-4 py-2">POP Code</th>
                <th class="px-4 py-2">Region</th>
                <th class="px-4 py-2">State</th>
                <th class="px-4 py-2">Revision</th>
                <th class="px-4 py-2">Actions</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-gray-200 dark:divide-gray-800">
              {#each sovereignPops as pop}
                <tr>
                  <td class="px-4 py-2 font-medium text-gray-900 dark:text-white">{pop.pop_code}</td>
                  <td class="px-4 py-2 text-gray-600 dark:text-gray-300">{pop.region}</td>
                  <td class="px-4 py-2">
                    <span
                      class="rounded px-2 py-0.5 text-xs font-medium {pop.state === 'connected'
                        ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-900/40 dark:text-emerald-300'
                        : 'bg-amber-100 text-amber-800 dark:bg-amber-900/40 dark:text-amber-300'}"
                    >
                      {pop.state}
                    </span>
                  </td>
                  <td class="px-4 py-2 text-gray-600 dark:text-gray-300">
                    rev {pop.last_synced_revision} ({pop.pending_mutations} pending)
                  </td>
                  <td class="flex gap-3 px-4 py-2">
                    <button
                      type="button"
                      disabled={busy}
                      onclick={() => void handlePartitionPop(pop.id)}
                      class="text-xs font-medium text-amber-600 hover:underline dark:text-amber-400"
                    >
                      Partition
                    </button>
                    <button
                      type="button"
                      disabled={busy}
                      onclick={() => void handleResyncPop(pop.id)}
                      class="text-xs font-medium text-indigo-600 hover:underline dark:text-indigo-400"
                    >
                      Resync
                    </button>
                  </td>
                </tr>
              {:else}
                <tr>
                  <td colspan="5" class="px-4 py-4 text-center text-gray-500 dark:text-gray-400">
                    No sovereign edge POPs registered.
                  </td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      </div>
    {/if}
  </div>
</DashboardLayout>

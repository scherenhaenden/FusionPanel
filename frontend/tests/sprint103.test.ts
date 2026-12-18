import { describe, it, expect, beforeEach, vi } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/svelte';
import { v3v4Api } from '$lib/api/v3v4';
import EdgeCloudPage from '../src/routes/edge-cloud/+page.svelte';

function mockInitialLoad() {
  vi.spyOn(v3v4Api, 'listGeoPolicies').mockResolvedValue({
    policies: [
      {
        id: 'pol-1',
        tenant_id: 't-1',
        zone_id: 'zone-prod',
        fqdn: 'edge.example.com',
        mode: 'weighted_healthy',
        targets: [
          {
            pop_id: 'fra-1',
            region: 'eu-central',
            countries: ['DE'],
            endpoint_ip: '203.0.113.10',
            weight: 100,
            fallback: false,
          },
        ],
        failover_threshold_ms: 150,
        created_at: '2026-12-18T00:00:00Z',
        updated_at: '2026-12-18T00:00:00Z',
      },
    ],
  });
  vi.spyOn(v3v4Api, 'listPopProbes').mockResolvedValue({
    probes: [
      {
        tenant_id: 't-1',
        pop_id: 'fra-1',
        region: 'eu-central',
        healthy: true,
        latency_ms: 12,
        checked_at: '2026-12-18T00:00:00Z',
      },
    ],
  });
  vi.spyOn(v3v4Api, 'listSpiffeIdentities').mockResolvedValue({
    identities: [
      {
        id: 'sp-1',
        tenant_id: 't-1',
        spiffe_id: 'spiffe://fp.internal/ns/prod/sa/api',
        trust_domain: 'fp.internal',
        mtls_enforced: true,
        cert_serial: '0x01',
        expires_at: '2026-12-19T00:00:00Z',
        revoked: false,
        created_at: '2026-12-18T00:00:00Z',
      },
    ],
  });
  vi.spyOn(v3v4Api, 'getHardwarePolicy').mockResolvedValue({
    policy: {
      tenant_id: 't-1',
      require_fido2_for_root: true,
      require_pkcs11_hsm: false,
      allowed_aaguids: ['aaguid-1'],
      max_session_ttl_seconds: 3600,
      updated_at: '2026-12-18T00:00:00Z',
    },
  });
  vi.spyOn(v3v4Api, 'listBastionSessions').mockResolvedValue({
    sessions: [
      {
        id: 'bs-1',
        tenant_id: 't-1',
        operator_id: 'op-alice',
        target_node_id: 'node-1',
        reason: 'audit',
        ttl_seconds: 900,
        hardware_verified: true,
        expires_at: '2026-12-18T01:00:00Z',
        revoked: false,
        created_at: '2026-12-18T00:00:00Z',
      },
    ],
  });
  vi.spyOn(v3v4Api, 'listBuckets').mockResolvedValue({
    buckets: [
      {
        id: 'bkt-1',
        tenant_id: 't-1',
        name: 'worm-logs',
        driver: 'minio',
        region: 'eu-central',
        worm_retention_days: 365,
        lifecycle_expire_days: 730,
        replication_target_region: 'eu-west',
        versioning_enabled: true,
        created_at: '2026-12-18T00:00:00Z',
        updated_at: '2026-12-18T00:00:00Z',
      },
    ],
  });
  vi.spyOn(v3v4Api, 'listBucketKeys').mockResolvedValue({
    keys: [
      {
        id: 'key-1',
        bucket_id: 'bkt-1',
        tenant_id: 't-1',
        label: 'ci-reader',
        access_key: 'AKIAEXAMPLE1',
        permission: 'read_only',
        revoked: false,
        created_at: '2026-12-18T00:00:00Z',
      },
    ],
  });
  vi.spyOn(v3v4Api, 'listComplianceControls').mockResolvedValue({
    controls: [
      {
        id: 'ctrl-1',
        tenant_id: 't-1',
        framework: 'soc2',
        control_code: 'CC6.1',
        title: 'Access Control',
        status: 'pass',
        drift_detected: false,
        evidence_summary: 'Verified',
        evaluated_at: '2026-12-18T00:00:00Z',
      },
    ],
  });
  vi.spyOn(v3v4Api, 'listComplianceBundles').mockResolvedValue({
    bundles: [
      {
        id: 'bnd-1',
        tenant_id: 't-1',
        framework: 'soc2',
        control_count: 1,
        passing_count: 1,
        drift_count: 0,
        bundle_sha256: 'abcdef1234567890',
        manifest_json: '{}',
        signed_at: '2026-12-18T00:00:00Z',
      },
    ],
  });
  vi.spyOn(v3v4Api, 'listOsProfiles').mockResolvedValue({
    profiles: [
      {
        id: 'os-1',
        tenant_id: 't-1',
        name: 'flatcar-lts',
        image_uri: 'oci://os:1',
        sha256: 'sha256abc',
        provision_format: 'ignition',
        active_slot: 'A',
        rollback_slot: 'B',
        created_at: '2026-12-18T00:00:00Z',
        updated_at: '2026-12-18T00:00:00Z',
      },
    ],
  });
  vi.spyOn(v3v4Api, 'listSovereignPops').mockResolvedValue({
    pops: [
      {
        id: 'sov-1',
        tenant_id: 't-1',
        pop_code: 'zur-1',
        region: 'ch-zurich',
        state: 'connected',
        cache_capacity_mb: 4096,
        autonomous_ttl_seconds: 86400,
        cached_entries: 10,
        pending_mutations: 0,
        last_synced_revision: 1,
        created_at: '2026-12-18T00:00:00Z',
        updated_at: '2026-12-18T00:00:00Z',
      },
    ],
  });
}

describe('Sprint 103: /edge-cloud Console (S51-S55 & S75)', () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    localStorage.clear();
  });

  it('renders header, loads initial data across all 6 modules, and displays Geo-DNS tab', async () => {
    mockInitialLoad();
    render(EdgeCloudPage);

    expect(
      screen.getByRole('heading', { name: /Edge Cloud, Zero-Trust & Bare-Metal Console/i }),
    ).toBeInTheDocument();

    await waitFor(() => {
      expect(screen.getByText('edge.example.com')).toBeInTheDocument();
      expect(screen.getByText('fra-1')).toBeInTheDocument();
    });

    expect(v3v4Api.listGeoPolicies).toHaveBeenCalledTimes(1);
    expect(v3v4Api.listPopProbes).toHaveBeenCalledTimes(1);
    expect(v3v4Api.listSpiffeIdentities).toHaveBeenCalledTimes(1);
    expect(v3v4Api.getHardwarePolicy).toHaveBeenCalledTimes(1);
    expect(v3v4Api.listBastionSessions).toHaveBeenCalledTimes(1);
    expect(v3v4Api.listBuckets).toHaveBeenCalledTimes(1);
    expect(v3v4Api.listBucketKeys).toHaveBeenCalledWith('bkt-1');
    expect(v3v4Api.listComplianceControls).toHaveBeenCalledTimes(1);
    expect(v3v4Api.listComplianceBundles).toHaveBeenCalledTimes(1);
    expect(v3v4Api.listOsProfiles).toHaveBeenCalledTimes(1);
    expect(v3v4Api.listSovereignPops).toHaveBeenCalledTimes(1);
  });

  it('displays an error alert when initial data loading fails', async () => {
    vi.spyOn(v3v4Api, 'listGeoPolicies').mockRejectedValue(new Error('Control plane unreachable'));
    vi.spyOn(v3v4Api, 'listPopProbes').mockResolvedValue({ probes: [] });
    vi.spyOn(v3v4Api, 'listSpiffeIdentities').mockResolvedValue({ identities: [] });
    vi.spyOn(v3v4Api, 'getHardwarePolicy').mockResolvedValue({ policy: null as never });
    vi.spyOn(v3v4Api, 'listBastionSessions').mockResolvedValue({ sessions: [] });
    vi.spyOn(v3v4Api, 'listBuckets').mockResolvedValue({ buckets: [] });
    vi.spyOn(v3v4Api, 'listComplianceControls').mockResolvedValue({ controls: [] });
    vi.spyOn(v3v4Api, 'listComplianceBundles').mockResolvedValue({ bundles: [] });
    vi.spyOn(v3v4Api, 'listOsProfiles').mockResolvedValue({ profiles: [] });
    vi.spyOn(v3v4Api, 'listSovereignPops').mockResolvedValue({ pops: [] });

    render(EdgeCloudPage);

    await waitFor(() => {
      expect(screen.getByRole('alert')).toHaveTextContent('Control plane unreachable');
    });
  });

  it('executes Geo-DNS upsert, POP probe record, and route resolution (S51)', async () => {
    mockInitialLoad();
    const upsertSpy = vi.spyOn(v3v4Api, 'upsertGeoPolicy').mockResolvedValue({
      policy: {
        id: 'pol-2',
        tenant_id: 't-1',
        zone_id: 'zone-prod',
        fqdn: 'api.fusionpanel.io',
        mode: 'weighted_healthy',
        targets: [],
        failover_threshold_ms: 150,
        created_at: '2026-12-18T00:00:00Z',
        updated_at: '2026-12-18T00:00:00Z',
      },
    });
    const resolveSpy = vi.spyOn(v3v4Api, 'resolveGeoDns').mockResolvedValue({
      decision: {
        fqdn: 'api.fusionpanel.io',
        mode: 'weighted_healthy',
        selected_pop_id: 'fra-1',
        selected_region: 'eu-central',
        selected_endpoint_ip: '203.0.113.10',
        reason: 'healthy geo match',
        failover_active: false,
        candidates: [],
      },
    });

    render(EdgeCloudPage);
    await waitFor(() => expect(screen.getByText('edge.example.com')).toBeInTheDocument());

    await fireEvent.click(screen.getByRole('button', { name: 'Save Geo-DNS Policy' }));
    await waitFor(() => {
      expect(upsertSpy).toHaveBeenCalledTimes(1);
      expect(screen.getByText('api.fusionpanel.io')).toBeInTheDocument();
    });

    await fireEvent.click(screen.getByRole('button', { name: 'Resolve Route' }));
    await waitFor(() => {
      expect(resolveSpy).toHaveBeenCalledTimes(1);
      expect(screen.getByText(/Selected: fra-1/)).toBeInTheDocument();
    });
  });

  it('manages Zero-Trust SPIFFE identities, hardware policy, and bastion sessions (S52)', async () => {
    mockInitialLoad();
    const regSpy = vi.spyOn(v3v4Api, 'registerSpiffeIdentity').mockResolvedValue({
      identity: {
        id: 'sp-2',
        tenant_id: 't-1',
        spiffe_id: 'spiffe://fusionpanel.internal/ns/prod/sa/edge-gateway',
        trust_domain: 'fusionpanel.internal',
        mtls_enforced: true,
        cert_serial: '0x4a8f10',
        expires_at: '2026-12-19T00:00:00Z',
        revoked: false,
        created_at: '2026-12-18T00:00:00Z',
      },
    });
    const hwSpy = vi.spyOn(v3v4Api, 'upsertHardwarePolicy').mockResolvedValue({
      policy: {
        tenant_id: 't-1',
        require_fido2_for_root: true,
        require_pkcs11_hsm: false,
        allowed_aaguids: ['aaguid-1'],
        max_session_ttl_seconds: 3600,
        updated_at: '2026-12-18T00:00:00Z',
      },
    });

    render(EdgeCloudPage);
    await waitFor(() => expect(screen.getByText('edge.example.com')).toBeInTheDocument());

    await fireEvent.click(screen.getByRole('tab', { name: /Zero-Trust & Bastion/i }));
    await waitFor(() =>
      expect(screen.getByText('spiffe://fp.internal/ns/prod/sa/api')).toBeInTheDocument(),
    );

    await fireEvent.click(screen.getByRole('button', { name: 'Register Workload' }));
    await waitFor(() => {
      expect(regSpy).toHaveBeenCalledTimes(1);
      expect(
        screen.getByText('spiffe://fusionpanel.internal/ns/prod/sa/edge-gateway'),
      ).toBeInTheDocument();
    });

    await fireEvent.click(screen.getByRole('button', { name: 'Update Hardware Policy' }));
    await waitFor(() => expect(hwSpy).toHaveBeenCalledTimes(1));
  });

  it('creates S3 WORM bucket and issues IAM key with secret notice (S53)', async () => {
    mockInitialLoad();
    const createBucketSpy = vi.spyOn(v3v4Api, 'createBucket').mockResolvedValue({
      bucket: {
        id: 'bkt-2',
        tenant_id: 't-1',
        name: 'audit-worm-eu',
        driver: 'minio',
        region: 'eu-central',
        worm_retention_days: 365,
        lifecycle_expire_days: 730,
        replication_target_region: 'eu-west',
        versioning_enabled: true,
        created_at: '2026-12-18T00:00:00Z',
        updated_at: '2026-12-18T00:00:00Z',
      },
    });
    const issueKeySpy = vi.spyOn(v3v4Api, 'issueBucketKey').mockResolvedValue({
      key: {
        id: 'key-2',
        bucket_id: 'bkt-2',
        tenant_id: 't-1',
        label: 'backup-writer',
        access_key: 'AKIANEWKEY99',
        permission: 'read_write',
        revoked: false,
        created_at: '2026-12-18T00:00:00Z',
      },
      secret_key: 'super-secret-value-xyz',
    });

    render(EdgeCloudPage);
    await waitFor(() => expect(screen.getByText('edge.example.com')).toBeInTheDocument());

    await fireEvent.click(screen.getByRole('tab', { name: /S3 WORM Storage/i }));
    await waitFor(() => expect(screen.getByText('worm-logs')).toBeInTheDocument());

    await fireEvent.click(screen.getByRole('button', { name: 'Create Bucket' }));
    await waitFor(() => {
      expect(createBucketSpy).toHaveBeenCalledTimes(1);
      expect(screen.getByText('audit-worm-eu')).toBeInTheDocument();
    });

    await fireEvent.click(screen.getByRole('button', { name: 'Issue IAM Key' }));
    await waitFor(() => {
      expect(issueKeySpy).toHaveBeenCalledWith('bkt-2', {
        label: 'backup-writer',
        permission: 'read_write',
      });
      expect(screen.getByText('super-secret-value-xyz')).toBeInTheDocument();
    });
  });

  it('records compliance control and generates signed evidence bundle (S54)', async () => {
    mockInitialLoad();
    const recordCtrlSpy = vi.spyOn(v3v4Api, 'recordComplianceControl').mockResolvedValue({
      control: {
        id: 'ctrl-2',
        tenant_id: 't-1',
        framework: 'soc2',
        control_code: 'CC7.2',
        title: 'Anomaly Monitoring',
        status: 'pass',
        drift_detected: false,
        evidence_summary: 'Verified',
        evaluated_at: '2026-12-18T00:00:00Z',
      },
    });
    const genBundleSpy = vi.spyOn(v3v4Api, 'generateComplianceBundle').mockResolvedValue({
      bundle: {
        id: 'bnd-2',
        tenant_id: 't-1',
        framework: 'soc2',
        control_count: 2,
        passing_count: 2,
        drift_count: 0,
        bundle_sha256: 'deadbeef12345678',
        manifest_json: '{}',
        signed_at: '2026-12-18T00:00:00Z',
      },
    });

    render(EdgeCloudPage);
    await waitFor(() => expect(screen.getByText('edge.example.com')).toBeInTheDocument());

    await fireEvent.click(screen.getByRole('tab', { name: /Compliance/i }));
    await waitFor(() => expect(screen.getByText('CC6.1')).toBeInTheDocument());

    await fireEvent.click(screen.getByRole('button', { name: 'Record Control' }));
    await waitFor(() => {
      expect(recordCtrlSpy).toHaveBeenCalledTimes(1);
      expect(screen.getByText('CC7.2')).toBeInTheDocument();
    });

    await fireEvent.click(screen.getByRole('button', { name: 'Generate Evidence Bundle' }));
    await waitFor(() => {
      expect(genBundleSpy).toHaveBeenCalledWith({ framework: 'soc2' });
      expect(screen.getByText('deadbeef123456')).toBeInTheDocument();
    });
  });

  it('creates OS profile, generates Cloud-Init, and completes bare-metal enrollment (S55)', async () => {
    mockInitialLoad();
    const createOsSpy = vi.spyOn(v3v4Api, 'createOsProfile').mockResolvedValue({
      profile: {
        id: 'os-2',
        tenant_id: 't-1',
        name: 'flatcar-edge-lts',
        image_uri: 'oci://ghcr.io/fusionpanel/flatcar:4081.2.1',
        sha256: 'e3b0c442',
        provision_format: 'ignition',
        active_slot: 'A',
        rollback_slot: null,
        created_at: '2026-12-18T00:00:00Z',
        updated_at: '2026-12-18T00:00:00Z',
      },
    });
    const genCiSpy = vi.spyOn(v3v4Api, 'generateCloudInit').mockResolvedValue({
      enrollment: {
        id: 'enr-1',
        tenant_id: 't-1',
        profile_id: 'os-1',
        hostname: 'bm-fra-01',
        mac_address: '02:42:ac:11:00:08',
        rendered_userdata: '#cloud-config',
        enrolled: false,
        enrolled_node_id: null,
        created_at: '2026-12-18T00:00:00Z',
        updated_at: '2026-12-18T00:00:00Z',
      },
    });
    const completeSpy = vi.spyOn(v3v4Api, 'completeBareMetalEnroll').mockResolvedValue({
      enrollment: {
        id: 'enr-1',
        tenant_id: 't-1',
        profile_id: 'os-1',
        hostname: 'bm-fra-01',
        mac_address: '02:42:ac:11:00:08',
        rendered_userdata: '#cloud-config',
        enrolled: true,
        enrolled_node_id: 'node-bm-fra-01',
        created_at: '2026-12-18T00:00:00Z',
        updated_at: '2026-12-18T00:00:00Z',
      },
    });

    render(EdgeCloudPage);
    await waitFor(() => expect(screen.getByText('edge.example.com')).toBeInTheDocument());

    await fireEvent.click(screen.getByRole('tab', { name: /Bare-Metal & PXE/i }));
    await waitFor(() => expect(screen.getByText('flatcar-lts')).toBeInTheDocument());

    await fireEvent.click(screen.getByRole('button', { name: 'Create OS Profile' }));
    await waitFor(() => {
      expect(createOsSpy).toHaveBeenCalledTimes(1);
      expect(screen.getByText('flatcar-edge-lts')).toBeInTheDocument();
    });

    await fireEvent.click(screen.getByRole('button', { name: 'Generate Cloud-Init' }));
    await waitFor(() => {
      expect(genCiSpy).toHaveBeenCalledTimes(1);
      expect(screen.getByText('bm-fra-01')).toBeInTheDocument();
    });

    await fireEvent.click(screen.getByRole('button', { name: 'Complete Enroll' }));
    await waitFor(() => {
      expect(completeSpy).toHaveBeenCalledWith('enr-1', { node_id: 'node-bm-fra-01' });
      expect(screen.getByText('enrolled (node-bm-fra-01)')).toBeInTheDocument();
    });
  });

  it('registers, partitions, and resyncs Sovereign Edge POPs (S75)', async () => {
    mockInitialLoad();
    const regPopSpy = vi.spyOn(v3v4Api, 'registerSovereignPop').mockResolvedValue({
      pop: {
        id: 'sov-2',
        tenant_id: 't-1',
        pop_code: 'gva-1',
        region: 'ch-geneva',
        state: 'connected',
        cache_capacity_mb: 4096,
        autonomous_ttl_seconds: 86400,
        cached_entries: 0,
        pending_mutations: 0,
        last_synced_revision: 1,
        created_at: '2026-12-18T00:00:00Z',
        updated_at: '2026-12-18T00:00:00Z',
      },
    });
    const partSpy = vi.spyOn(v3v4Api, 'partitionSovereignPop').mockResolvedValue({
      pop: {
        id: 'sov-1',
        tenant_id: 't-1',
        pop_code: 'zur-1',
        region: 'ch-zurich',
        state: 'partitioned_autonomous',
        cache_capacity_mb: 4096,
        autonomous_ttl_seconds: 86400,
        cached_entries: 128,
        pending_mutations: 14,
        last_synced_revision: 1,
        created_at: '2026-12-18T00:00:00Z',
        updated_at: '2026-12-18T00:00:00Z',
      },
    });
    const resyncSpy = vi.spyOn(v3v4Api, 'resyncSovereignPop').mockResolvedValue({
      resync: {
        id: 'res-1',
        pop_id: 'sov-1',
        tenant_id: 't-1',
        replayed_mutations: 14,
        conflict_count: 0,
        target_revision: 42,
        deterministic_digest: 'sha256:9f86d081884c7d659a2feaa0c55ad015',
        completed_at: '2026-12-18T00:00:00Z',
      },
      pop: {
        id: 'sov-1',
        tenant_id: 't-1',
        pop_code: 'zur-1',
        region: 'ch-zurich',
        state: 'connected',
        cache_capacity_mb: 4096,
        autonomous_ttl_seconds: 86400,
        cached_entries: 128,
        pending_mutations: 0,
        last_synced_revision: 42,
        created_at: '2026-12-18T00:00:00Z',
        updated_at: '2026-12-18T00:00:00Z',
      },
    });

    render(EdgeCloudPage);
    await waitFor(() => expect(screen.getByText('edge.example.com')).toBeInTheDocument());

    await fireEvent.click(screen.getByRole('tab', { name: /Sovereign Edge/i }));
    await waitFor(() => expect(screen.getByText('zur-1')).toBeInTheDocument());

    await fireEvent.click(screen.getByRole('button', { name: 'Register Sovereign POP' }));
    await waitFor(() => {
      expect(regPopSpy).toHaveBeenCalledTimes(1);
      expect(screen.getByText('gva-1')).toBeInTheDocument();
    });

    const partitionBtns = screen.getAllByRole('button', { name: 'Partition' });
    await fireEvent.click(partitionBtns[partitionBtns.length - 1]);
    await waitFor(() => {
      expect(partSpy).toHaveBeenCalledWith('sov-1', {
        cached_entries: 128,
        pending_mutations: 14,
      });
      expect(screen.getByText('partitioned_autonomous')).toBeInTheDocument();
    });

    const resyncBtns = screen.getAllByRole('button', { name: 'Resync' });
    await fireEvent.click(resyncBtns[resyncBtns.length - 1]);
    await waitFor(() => {
      expect(resyncSpy).toHaveBeenCalledTimes(1);
      expect(screen.getByText(/Last resync: rev 42/)).toBeInTheDocument();
    });
  });
});

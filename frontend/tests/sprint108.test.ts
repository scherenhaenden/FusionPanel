import { describe, it, expect, beforeEach, vi } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/svelte';
import { v3v4Api } from '$lib/api/v3v4';
import FleetSecurityPage from '../src/routes/fleet-security/+page.svelte';

function mockInitialGets() {
  vi.spyOn(v3v4Api, 'listLivepatches').mockResolvedValue({
    livepatches: [
      {
        id: 'lp-1',
        tenant_id: 't-1',
        node_name: 'node-eu-1',
        kernel_version: '6.8.0-45-generic',
        patch_id: 'lp-2026-12-01',
        cve_ids: ['CVE-2026-1001'],
        reboot_required: false,
        status: 'applied',
        applied_at: '2026-12-18T00:00:00Z',
      },
    ],
  });

  vi.spyOn(v3v4Api, 'listSiemConnectors').mockResolvedValue({
    connectors: [
      {
        id: 'siem-1',
        tenant_id: 't-1',
        name: 'prod-splunk',
        platform: 'splunk',
        endpoint_url: 'https://splunk.local/hec',
        ocsf_version: '1.1.0',
        token_sha256: 'abc123',
        token_redacted: 'hec-***',
        enabled: true,
        created_at: '2026-12-18T00:00:00Z',
        updated_at: '2026-12-18T00:00:00Z',
      },
    ],
  });

  vi.spyOn(v3v4Api, 'listForensicsSnapshots').mockResolvedValue({
    snapshots: [
      {
        id: 'snap-1',
        tenant_id: 't-1',
        workload_id: 'ctr-api-01',
        incident_ref: 'INC-2026-001',
        memory_sha256: 'mem-sha',
        disk_sha256: 'disk-sha',
        bundle_sha256: 'bundle-sha',
        memory_bytes: 1024,
        disk_bytes: 2048,
        immutable_locked: true,
        legal_hold_until: '2027-12-31T00:00:00Z',
        locked_at: '2026-12-18T00:00:00Z',
      },
    ],
  });

  vi.spyOn(v3v4Api, 'getPqTlsPolicy').mockResolvedValue({
    policy: {
      tenant_id: 't-1',
      kem_algorithm: 'ml_kem768_x25519',
      require_hybrid_pq: true,
      allow_classical_fallback: false,
      min_tls_version: '1.3',
      updated_at: '2026-12-18T00:00:00Z',
    },
  });

  vi.spyOn(v3v4Api, 'listPqSpiffeRotations').mockResolvedValue({
    rotations: [
      {
        id: 'rot-1',
        tenant_id: 't-1',
        spiffe_id: 'spiffe://fp/ns/prod/sa/api',
        kem_algorithm: 'ml_kem768_x25519',
        previous_serial: '0x1000',
        new_serial: '0x1001',
        hybrid_enforced: true,
        rotated_at: '2026-12-18T00:00:00Z',
      },
    ],
  });

  vi.spyOn(v3v4Api, 'listConfidentialEnclaves').mockResolvedValue({
    enclaves: [
      {
        id: 'enc-1',
        tenant_id: 't-1',
        name: 'kms-enclave-1',
        architecture: 'amd_sev_snp',
        expected_measurement: 'sha384:expected',
        sealed_secret_ref: 'vault://keys/root',
        attested: false,
        last_tcb_version: null,
        created_at: '2026-12-18T00:00:00Z',
        updated_at: '2026-12-18T00:00:00Z',
      },
    ],
  });

  vi.spyOn(v3v4Api, 'listAirgapBundles').mockResolvedValue({
    bundles: [
      {
        id: 'bundle-1',
        tenant_id: 't-1',
        bundle_name: 'policy-sync-01',
        source_cluster: 'hub-online',
        target_cluster: 'scif-1',
        payload_json: '{"policies":[]}',
        payload_sha256: 'payload-sha-1',
        signing_key_id: 'key-1',
        signature_sha256: 'sig-sha-1',
        imported: false,
        created_at: '2026-12-18T00:00:00Z',
        updated_at: '2026-12-18T00:00:00Z',
      },
    ],
  });

  vi.spyOn(v3v4Api, 'listEbpfPolicies').mockResolvedValue({
    policies: [
      {
        id: 'ebpf-1',
        tenant_id: 't-1',
        workload_id: 'svc-payments',
        mode: 'enforce',
        blocked_syscalls: ['ptrace'],
        allowed_spiffe_ids: ['spiffe://fp/ns/prod/sa/gateway'],
        l7_allowed_methods: ['GET', 'POST'],
        created_at: '2026-12-18T00:00:00Z',
        updated_at: '2026-12-18T00:00:00Z',
      },
    ],
  });
}

describe('Sprint 108: /fleet-security Console (S67-S68, S71-S74)', () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    localStorage.clear();
  });

  it('renders and loads initial data across all 6 modules', async () => {
    mockInitialGets();
    render(FleetSecurityPage);

    expect(screen.getByRole('heading', { name: /Fleet & PQ Security/i })).toBeInTheDocument();

    await waitFor(() => {
      expect(screen.getByText('node-eu-1')).toBeInTheDocument();
    });

    expect(screen.getByText('ml_kem768_x25519')).toBeInTheDocument();
    expect(screen.getByText('lp-2026-12-01')).toBeInTheDocument();
  });

  it('surfaces an error banner when initial data loading fails', async () => {
    mockInitialGets();
    vi.spyOn(v3v4Api, 'listLivepatches').mockRejectedValue(new Error('Fleet backend unreachable'));

    render(FleetSecurityPage);

    await waitFor(() => {
      expect(screen.getByRole('alert')).toHaveTextContent('Fleet backend unreachable');
    });
  });

  it('S67: applies kernel livepatch and starts/completes rolling node drain', async () => {
    mockInitialGets();
    const applySpy = vi.spyOn(v3v4Api, 'applyLivepatch').mockResolvedValue({
      livepatch: {
        id: 'lp-2',
        tenant_id: 't-1',
        node_name: 'node-us-2',
        kernel_version: '6.8.0-49-generic',
        patch_id: 'lp-2026-12-02',
        cve_ids: ['CVE-2026-9999'],
        reboot_required: false,
        status: 'applied',
        applied_at: '2026-12-18T01:00:00Z',
      },
    });
    const startDrainSpy = vi.spyOn(v3v4Api, 'startNodeDrain').mockResolvedValue({
      drain: {
        id: 'drain-42',
        tenant_id: 't-1',
        node_name: 'node-us-2',
        reason: 'kernel-upgrade',
        workloads_evacuated: 5,
        status: 'draining',
        health_gate_passed: null,
        undrained: false,
        health_check_summary: null,
        started_at: '2026-12-18T01:05:00Z',
        completed_at: null,
      },
    });
    const completeDrainSpy = vi.spyOn(v3v4Api, 'completeNodeDrain').mockResolvedValue({
      drain: {
        id: 'drain-42',
        tenant_id: 't-1',
        node_name: 'node-us-2',
        reason: 'kernel-upgrade',
        workloads_evacuated: 5,
        status: 'completed',
        health_gate_passed: true,
        undrained: true,
        health_check_summary: 'All pods healthy',
        started_at: '2026-12-18T01:05:00Z',
        completed_at: '2026-12-18T01:06:00Z',
      },
    });

    render(FleetSecurityPage);
    await waitFor(() => expect(screen.getByText('node-eu-1')).toBeInTheDocument());

    await fireEvent.input(screen.getByLabelText('Node Name', { selector: '#lp-node' }), {
      target: { value: 'node-us-2' },
    });
    await fireEvent.input(screen.getByLabelText('Kernel Version'), {
      target: { value: '6.8.0-49-generic' },
    });
    await fireEvent.input(screen.getByLabelText('Patch ID'), {
      target: { value: 'lp-2026-12-02' },
    });
    await fireEvent.input(screen.getByLabelText(/CVE IDs/i), {
      target: { value: 'CVE-2026-9999' },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Apply Livepatch' }));

    await waitFor(() => expect(applySpy).toHaveBeenCalledWith({
      node_name: 'node-us-2',
      kernel_version: '6.8.0-49-generic',
      patch_id: 'lp-2026-12-02',
      cve_ids: ['CVE-2026-9999'],
      reboot_required: false,
    }));
    expect(screen.getByText('lp-2026-12-02')).toBeInTheDocument();

    await fireEvent.input(screen.getByLabelText('Node Name', { selector: '#drain-node' }), {
      target: { value: 'node-us-2' },
    });
    await fireEvent.input(screen.getByLabelText('Reason'), {
      target: { value: 'kernel-upgrade' },
    });
    await fireEvent.input(screen.getByLabelText('Workloads Evacuated'), {
      target: { value: '5' },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Start Drain' }));

    await waitFor(() => expect(startDrainSpy).toHaveBeenCalledTimes(1));
    expect(screen.getByText('drain-42')).toBeInTheDocument();

    await fireEvent.input(screen.getByLabelText('Health Summary'), {
      target: { value: 'All pods healthy' },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Complete Drain' }));

    await waitFor(() =>
      expect(completeDrainSpy).toHaveBeenCalledWith('drain-42', {
        health_gate_passed: true,
        health_summary: 'All pods healthy',
      }),
    );
    expect(screen.getByText('completed')).toBeInTheDocument();
  });

  it('S68: configures SIEM connector and locks immutable forensics snapshot', async () => {
    mockInitialGets();
    const siemSpy = vi.spyOn(v3v4Api, 'configureSiemConnector').mockResolvedValue({
      connector: {
        id: 'siem-2',
        tenant_id: 't-1',
        name: 'sec-elastic',
        platform: 'elastic',
        endpoint_url: 'https://elastic.local/ingest',
        ocsf_version: '1.1.0',
        token_sha256: 'def456',
        token_redacted: 'tok-***',
        enabled: true,
        created_at: '2026-12-18T02:00:00Z',
        updated_at: '2026-12-18T02:00:00Z',
      },
    });
    const snapSpy = vi.spyOn(v3v4Api, 'lockForensicsSnapshot').mockResolvedValue({
      snapshot: {
        id: 'snap-2',
        tenant_id: 't-1',
        workload_id: 'ctr-db-02',
        incident_ref: 'INC-2026-099',
        memory_sha256: 'm2',
        disk_sha256: 'd2',
        bundle_sha256: 'bundle-sha-99',
        memory_bytes: 512,
        disk_bytes: 1024,
        immutable_locked: true,
        legal_hold_until: '2027-12-31T00:00:00Z',
        locked_at: '2026-12-18T02:05:00Z',
      },
    });

    render(FleetSecurityPage);
    await waitFor(() => expect(screen.getByText('node-eu-1')).toBeInTheDocument());

    await fireEvent.click(screen.getByRole('tab', { name: /SIEM & Forensics/i }));
    expect(screen.getByText('prod-splunk')).toBeInTheDocument();

    await fireEvent.input(screen.getByLabelText('Connector Name'), { target: { value: 'sec-elastic' } });
    await fireEvent.change(screen.getByLabelText('Platform'), { target: { value: 'elastic' } });
    await fireEvent.input(screen.getByLabelText('Endpoint URL'), {
      target: { value: 'https://elastic.local/ingest' },
    });
    await fireEvent.input(screen.getByLabelText('Auth Token'), { target: { value: 'secret-tok' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Save SIEM Connector' }));

    await waitFor(() => expect(siemSpy).toHaveBeenCalledTimes(1));
    expect(screen.getByText('sec-elastic')).toBeInTheDocument();

    await fireEvent.input(screen.getByLabelText('Workload ID'), { target: { value: 'ctr-db-02' } });
    await fireEvent.input(screen.getByLabelText('Incident Ref'), { target: { value: 'INC-2026-099' } });
    await fireEvent.input(screen.getByLabelText('Memory Payload'), { target: { value: 'mem-bytes' } });
    await fireEvent.input(screen.getByLabelText('Disk Payload'), { target: { value: 'disk-bytes' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Lock Snapshot' }));

    await waitFor(() => expect(snapSpy).toHaveBeenCalledTimes(1));
    expect(screen.getByText('INC-2026-099')).toBeInTheDocument();
  });

  it('S71: updates PQ-mTLS policy and rotates PQ SPIFFE certificate', async () => {
    mockInitialGets();
    const policySpy = vi.spyOn(v3v4Api, 'upsertPqTlsPolicy').mockResolvedValue({
      policy: {
        tenant_id: 't-1',
        kem_algorithm: 'ml_kem1024_x25519',
        require_hybrid_pq: true,
        allow_classical_fallback: false,
        min_tls_version: '1.3',
        updated_at: '2026-12-18T03:00:00Z',
      },
    });
    const rotateSpy = vi.spyOn(v3v4Api, 'rotatePqSpiffeCert').mockResolvedValue({
      rotation: {
        id: 'rot-2',
        tenant_id: 't-1',
        spiffe_id: 'spiffe://fp/ns/prod/sa/worker',
        kem_algorithm: 'ml_kem1024_x25519',
        previous_serial: '0x2001',
        new_serial: '0x2002',
        hybrid_enforced: true,
        rotated_at: '2026-12-18T03:05:00Z',
      },
    });

    render(FleetSecurityPage);
    await waitFor(() => expect(screen.getByText('node-eu-1')).toBeInTheDocument());

    await fireEvent.click(screen.getByRole('tab', { name: /Post-Quantum Crypto/i }));
    expect(screen.getByText('spiffe://fp/ns/prod/sa/api')).toBeInTheDocument();

    await fireEvent.change(screen.getByLabelText('KEM Algorithm', { selector: '#pq-kem' }), {
      target: { value: 'ml_kem1024_x25519' },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Save PQ-mTLS Policy' }));

    await waitFor(() =>
      expect(policySpy).toHaveBeenCalledWith({
        kem_algorithm: 'ml_kem1024_x25519',
        require_hybrid_pq: true,
        allow_classical_fallback: false,
        min_tls_version: '1.3',
      }),
    );

    await fireEvent.input(screen.getByLabelText('SPIFFE ID'), {
      target: { value: 'spiffe://fp/ns/prod/sa/worker' },
    });
    await fireEvent.change(screen.getByLabelText('KEM Algorithm', { selector: '#rot-kem' }), {
      target: { value: 'ml_kem1024_x25519' },
    });
    await fireEvent.input(screen.getByLabelText('Previous Serial'), { target: { value: '0x2001' } });
    await fireEvent.input(screen.getByLabelText('New Serial'), { target: { value: '0x2002' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Rotate SPIFFE Cert' }));

    await waitFor(() => expect(rotateSpy).toHaveBeenCalledTimes(1));
    expect(screen.getByText('spiffe://fp/ns/prod/sa/worker')).toBeInTheDocument();
  });

  it('S72: registers and attests confidential TEE enclave', async () => {
    mockInitialGets();
    const regSpy = vi.spyOn(v3v4Api, 'registerConfidentialEnclave').mockResolvedValue({
      enclave: {
        id: 'enc-2',
        tenant_id: 't-1',
        name: 'tdx-signer-1',
        architecture: 'intel_tdx',
        expected_measurement: 'sha384:tdxmeas',
        sealed_secret_ref: 'vault://keys/tdx',
        attested: false,
        last_tcb_version: null,
        created_at: '2026-12-18T04:00:00Z',
        updated_at: '2026-12-18T04:00:00Z',
      },
    });
    const attestSpy = vi.spyOn(v3v4Api, 'attestConfidentialEnclave').mockResolvedValue({
      report: {
        id: 'rep-1',
        enclave_id: 'enc-2',
        tenant_id: 't-1',
        architecture: 'intel_tdx',
        observed_measurement: 'sha384:tdxmeas',
        quote_signature_valid: true,
        tcb_version: '2.1.0',
        verified: true,
        secret_unsealed: true,
        failure_reason: null,
        attested_at: '2026-12-18T04:05:00Z',
      },
      enclave: {
        id: 'enc-2',
        tenant_id: 't-1',
        name: 'tdx-signer-1',
        architecture: 'intel_tdx',
        expected_measurement: 'sha384:tdxmeas',
        sealed_secret_ref: 'vault://keys/tdx',
        attested: true,
        last_tcb_version: '2.1.0',
        created_at: '2026-12-18T04:00:00Z',
        updated_at: '2026-12-18T04:05:00Z',
      },
    });

    render(FleetSecurityPage);
    await waitFor(() => expect(screen.getByText('node-eu-1')).toBeInTheDocument());

    await fireEvent.click(screen.getByRole('tab', { name: /Confidential TEE/i }));
    expect(screen.getByText('kms-enclave-1')).toBeInTheDocument();

    await fireEvent.input(screen.getByLabelText('Enclave Name'), { target: { value: 'tdx-signer-1' } });
    await fireEvent.change(screen.getByLabelText('TEE Architecture'), { target: { value: 'intel_tdx' } });
    await fireEvent.input(screen.getByLabelText('Expected Measurement'), {
      target: { value: 'sha384:tdxmeas' },
    });
    await fireEvent.input(screen.getByLabelText('Sealed Secret Ref'), {
      target: { value: 'vault://keys/tdx' },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Register Enclave' }));

    await waitFor(() => expect(regSpy).toHaveBeenCalledTimes(1));
    expect(screen.getByText('tdx-signer-1')).toBeInTheDocument();

    await fireEvent.input(screen.getByLabelText('TCB Version'), { target: { value: '2.1.0' } });
    await fireEvent.input(screen.getByLabelText('Observed Measurement'), {
      target: { value: 'sha384:tdxmeas' },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Attest Enclave' }));

    await waitFor(() =>
      expect(attestSpy).toHaveBeenCalledWith('enc-2', {
        observed_measurement: 'sha384:tdxmeas',
        quote_signature_valid: true,
        tcb_version: '2.1.0',
      }),
    );
    expect(screen.getByText('Verified (Secret Unsealed)')).toBeInTheDocument();
  });

  it('S73: exports and imports airgap sync bundles', async () => {
    mockInitialGets();
    const exportSpy = vi.spyOn(v3v4Api, 'exportAirgapBundle').mockResolvedValue({
      bundle: {
        id: 'bundle-2',
        tenant_id: 't-1',
        bundle_name: 'policy-sync-02',
        source_cluster: 'hub-online',
        target_cluster: 'scif-2',
        payload_json: '{"policies":[]}',
        payload_sha256: 'psha-2',
        signing_key_id: 'key-2',
        signature_sha256: 'ssha-2',
        imported: false,
        created_at: '2026-12-18T05:00:00Z',
        updated_at: '2026-12-18T05:00:00Z',
      },
    });
    const importSpy = vi.spyOn(v3v4Api, 'importAirgapBundle').mockResolvedValue({
      receipt: {
        id: 'rcpt-1',
        bundle_id: 'bundle-2',
        tenant_id: 't-1',
        verified_payload_sha256: 'psha-2',
        verified_signature_sha256: 'ssha-2',
        status: 'verified_imported',
        imported_by_node: 'airgap-node-2',
        imported_at: '2026-12-18T05:05:00Z',
      },
      bundle: {
        id: 'bundle-2',
        tenant_id: 't-1',
        bundle_name: 'policy-sync-02',
        source_cluster: 'hub-online',
        target_cluster: 'scif-2',
        payload_json: '{"policies":[]}',
        payload_sha256: 'psha-2',
        signing_key_id: 'key-2',
        signature_sha256: 'ssha-2',
        imported: true,
        created_at: '2026-12-18T05:00:00Z',
        updated_at: '2026-12-18T05:05:00Z',
      },
    });

    render(FleetSecurityPage);
    await waitFor(() => expect(screen.getByText('node-eu-1')).toBeInTheDocument());

    await fireEvent.click(screen.getByRole('tab', { name: /Airgap Sync/i }));
    expect(screen.getByText('policy-sync-01')).toBeInTheDocument();

    await fireEvent.input(screen.getByLabelText('Bundle Name'), { target: { value: 'policy-sync-02' } });
    await fireEvent.input(screen.getByLabelText('Signing Key ID'), { target: { value: 'key-2' } });
    await fireEvent.input(screen.getByLabelText('Source Cluster'), { target: { value: 'hub-online' } });
    await fireEvent.input(screen.getByLabelText('Target Cluster'), { target: { value: 'scif-2' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Export Bundle' }));

    await waitFor(() => expect(exportSpy).toHaveBeenCalledTimes(1));
    expect(screen.getByText('policy-sync-02')).toBeInTheDocument();

    await fireEvent.input(screen.getByLabelText('Imported By Node'), { target: { value: 'airgap-node-2' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Import Bundle' }));

    await waitFor(() =>
      expect(importSpy).toHaveBeenCalledWith('bundle-2', {
        observed_payload_sha256: 'psha-2',
        observed_signature_sha256: 'ssha-2',
        imported_by_node: 'airgap-node-2',
      }),
    );
    expect(screen.getByText('verified_imported')).toBeInTheDocument();
  });

  it('S74: upserts eBPF runtime policy and records eBPF guard event', async () => {
    mockInitialGets();
    const policySpy = vi.spyOn(v3v4Api, 'upsertEbpfPolicy').mockResolvedValue({
      policy: {
        id: 'ebpf-2',
        tenant_id: 't-1',
        workload_id: 'svc-auth',
        mode: 'enforce',
        blocked_syscalls: ['ptrace', 'kexec_load'],
        allowed_spiffe_ids: ['spiffe://fp/ns/prod/sa/gateway'],
        l7_allowed_methods: ['GET', 'POST'],
        created_at: '2026-12-18T06:00:00Z',
        updated_at: '2026-12-18T06:00:00Z',
      },
    });
    const eventSpy = vi.spyOn(v3v4Api, 'recordEbpfEvent').mockResolvedValue({
      event: {
        id: 'ev-1',
        tenant_id: 't-1',
        policy_id: 'ebpf-2',
        workload_id: 'svc-auth',
        syscall_name: 'ptrace',
        peer_spiffe_id: null,
        l7_method: 'DELETE',
        mode: 'enforce',
        blocked: true,
        reason: 'blocked_syscall:ptrace',
        recorded_at: '2026-12-18T06:05:00Z',
      },
    });

    render(FleetSecurityPage);
    await waitFor(() => expect(screen.getByText('node-eu-1')).toBeInTheDocument());

    await fireEvent.click(screen.getByRole('tab', { name: /eBPF Guard/i }));
    expect(screen.getByText('svc-payments')).toBeInTheDocument();

    await fireEvent.input(screen.getByLabelText('Workload ID', { selector: '#ebpf-workload' }), {
      target: { value: 'svc-auth' },
    });
    await fireEvent.input(screen.getByLabelText('Allowed Peer SPIFFE IDs'), {
      target: { value: 'spiffe://fp/ns/prod/sa/gateway' },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Save eBPF Policy' }));

    await waitFor(() => expect(policySpy).toHaveBeenCalledTimes(1));
    expect(screen.getByText('svc-auth')).toBeInTheDocument();

    await fireEvent.input(screen.getByLabelText('Workload ID', { selector: '#ev-workload' }), {
      target: { value: 'svc-auth' },
    });
    await fireEvent.input(screen.getByLabelText('Syscall Name'), { target: { value: 'ptrace' } });
    await fireEvent.input(screen.getByLabelText('L7 Method (optional)'), { target: { value: 'DELETE' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Record eBPF Event' }));

    await waitFor(() =>
      expect(eventSpy).toHaveBeenCalledWith({
        workload_id: 'svc-auth',
        syscall_name: 'ptrace',
        peer_spiffe_id: null,
        l7_method: 'DELETE',
      }),
    );
    expect(screen.getByText(/blocked_syscall:ptrace/)).toBeInTheDocument();
  });
});

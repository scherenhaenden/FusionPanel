import { describe, it, expect, beforeEach, vi } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/svelte';
import { v3v4Api } from '$lib/api';
import GovernanceOpsPage from '../src/routes/governance-ops/+page.svelte';

describe('Sprint 109: Governance, IaC Parity, Policy Engine, Deep Observability & SLSA L4 Console', () => {
  const sampleIac = {
    id: 'iac-1',
    tenant_id: 't-1',
    engine: 'open_tofu' as const,
    resource_kind: 'TenantCluster',
    resource_name: 'prod-eu-1',
    api_version: 'v1',
    desired_spec_hash: 'sha256:aaa',
    live_spec_hash: 'sha256:aaa',
    auto_reconcile: true,
    parity_v3_covered: true,
    drifted: false,
    generation: 1,
    created_at: '2026-12-18T00:00:00Z',
    updated_at: '2026-12-18T00:00:00Z',
  };

  const samplePolicy = {
    id: 'pol-1',
    tenant_id: 't-1',
    name: 'require-signed',
    language: 'opa_rego' as const,
    enforcement: 'enforce' as const,
    target_surface: 'deployments',
    expression: 'input.signed == true',
    created_at: '2026-12-18T00:00:00Z',
    updated_at: '2026-12-18T00:00:00Z',
  };

  const sampleProfile = {
    id: 'prof-1',
    tenant_id: 't-1',
    service_name: 'control-plane',
    trace_id: 'tr-100',
    span_id: 'sp-100',
    profile_type: 'cpu',
    stack_frames: 'main;dispatch',
    cpu_ns: 250000,
    recorded_at: '2026-12-18T00:00:00Z',
  };

  const sampleMigration = {
    id: 'mig-1',
    tenant_id: 't-1',
    workload_name: 'pg-primary',
    volume_name: 'vol-pg-01',
    source_region: 'us-east-1',
    target_region: 'eu-central-1',
    driver: 'ceph_rbd_mirror' as const,
    volume_size_gb: 100,
    mirror_in_sync: true,
    mirror_lag_bytes: 0,
    status: 'mirroring',
    downtime_ms: 0,
    created_at: '2026-12-18T00:00:00Z',
    updated_at: '2026-12-18T00:00:00Z',
  };

  function mockInitialLoads() {
    vi.spyOn(v3v4Api, 'listIacResources').mockResolvedValue({ resources: [sampleIac] });
    vi.spyOn(v3v4Api, 'listAdmissionPolicies').mockResolvedValue({ policies: [samplePolicy] });
    vi.spyOn(v3v4Api, 'listProfiles').mockResolvedValue({ profiles: [sampleProfile] });
    vi.spyOn(v3v4Api, 'listLiveVolumeMigrations').mockResolvedValue({ migrations: [sampleMigration] });
  }

  beforeEach(() => {
    vi.restoreAllMocks();
    localStorage.clear();
  });

  it('renders header, loads initial resources, and displays error banner on API failure', async () => {
    vi.spyOn(v3v4Api, 'listIacResources').mockRejectedValue(new Error('backend unavailable'));
    vi.spyOn(v3v4Api, 'listAdmissionPolicies').mockResolvedValue({ policies: [] });
    vi.spyOn(v3v4Api, 'listProfiles').mockResolvedValue({ profiles: [] });
    vi.spyOn(v3v4Api, 'listLiveVolumeMigrations').mockResolvedValue({ migrations: [] });

    render(GovernanceOpsPage);

    expect(screen.getByText('Governance & Ops Console')).toBeTruthy();
    await waitFor(() => {
      expect(screen.getByRole('alert')).toHaveTextContent('backend unavailable');
    });
  });

  it('S81 IaC Parity: applies resource and detects drift', async () => {
    mockInitialLoads();
    const createdIac = {
      ...sampleIac,
      id: 'iac-2',
      engine: 'crossplane' as const,
      resource_kind: 'Bucket',
      resource_name: 'logs-eu',
      desired_spec_hash: 'sha256:bbb',
      live_spec_hash: 'sha256:bbb',
    };
    const applySpy = vi.spyOn(v3v4Api, 'applyIacResource').mockResolvedValue({ resource: createdIac });
    const driftSpy = vi.spyOn(v3v4Api, 'detectIacDrift').mockResolvedValue({
      drift: {
        resource_id: 'iac-2',
        tenant_id: 't-1',
        engine: 'crossplane',
        desired_spec_hash: 'sha256:bbb',
        observed_spec_hash: 'sha256:ccc',
        drift_detected: true,
        plan_action: 'reconcile',
        applied: true,
        resulting_live_spec_hash: 'sha256:bbb',
        checked_at: '2026-12-18T00:01:00Z',
      },
      resource: { ...createdIac, drifted: true, generation: 2 },
    });

    render(GovernanceOpsPage);
    await waitFor(() => expect(screen.getAllByText(/TenantCluster\/prod-eu-1/).length).toBeGreaterThan(0));

    await fireEvent.change(screen.getByLabelText('Engine'), { target: { value: 'crossplane' } });
    await fireEvent.input(screen.getByLabelText('Resource Kind'), { target: { value: 'Bucket' } });
    await fireEvent.input(screen.getByLabelText('Resource Name'), { target: { value: 'logs-eu' } });
    await fireEvent.input(screen.getByLabelText('Desired Spec Hash'), { target: { value: 'sha256:bbb' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Apply IaC Resource' }));

    await waitFor(() => {
      expect(applySpy).toHaveBeenCalledWith({
        engine: 'crossplane',
        resource_kind: 'Bucket',
        resource_name: 'logs-eu',
        api_version: 'v1',
        desired_spec_hash: 'sha256:bbb',
        auto_reconcile: true,
      });
      expect(screen.getAllByText(/Bucket\/logs-eu/).length).toBeGreaterThan(0);
    });

    await fireEvent.input(screen.getByLabelText('Observed Spec Hash'), { target: { value: 'sha256:ccc' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Run Drift Check' }));

    await waitFor(() => {
      expect(driftSpy).toHaveBeenCalledWith('iac-2', {
        observed_spec_hash: 'sha256:ccc',
        apply_fix: false,
      });
      expect(screen.getByText(/Drift Result: DRIFTED/)).toBeTruthy();
    });
  });

  it('S82 Policy Engine: upserts and evaluates an admission policy', async () => {
    mockInitialLoads();
    const newPol = {
      ...samplePolicy,
      id: 'pol-2',
      name: 'cel-cpu-limit',
      language: 'cel' as const,
      expression: 'request.cpu <= 4',
    };
    const upsertSpy = vi.spyOn(v3v4Api, 'upsertAdmissionPolicy').mockResolvedValue({ policy: newPol });
    const evalSpy = vi.spyOn(v3v4Api, 'evaluateAdmissionPolicy').mockResolvedValue({
      evaluation: {
        id: 'eval-1',
        policy_id: 'pol-2',
        tenant_id: 't-1',
        surface: 'deployments',
        allowed: true,
        violated: false,
        enforcement: 'enforce',
        reason: 'Policy passed',
        evaluated_at: '2026-12-18T00:02:00Z',
      },
    });

    render(GovernanceOpsPage);
    await fireEvent.click(screen.getByRole('tab', { name: 'Policy Engine (S82)' }));

    await waitFor(() => expect(screen.getByText('require-signed')).toBeTruthy());

    await fireEvent.input(screen.getByLabelText('Policy Name'), { target: { value: 'cel-cpu-limit' } });
    await fireEvent.change(screen.getByLabelText('Policy Language'), { target: { value: 'cel' } });
    await fireEvent.input(screen.getByLabelText('Expression'), { target: { value: 'request.cpu <= 4' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Save Policy' }));

    await waitFor(() => {
      expect(upsertSpy).toHaveBeenCalledWith({
        name: 'cel-cpu-limit',
        language: 'cel',
        enforcement: 'enforce',
        target_surface: 'deployments',
        expression: 'request.cpu <= 4',
      });
    });

    await fireEvent.input(screen.getByLabelText('Input JSON'), { target: { value: '{"cpu":2}' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Evaluate Policy' }));

    await waitFor(() => {
      expect(evalSpy).toHaveBeenCalledWith({
        policy_id: 'pol-2',
        surface: 'deployments',
        input: { cpu: 2 },
      });
      expect(screen.getByText(/Decision: ALLOWED/)).toBeTruthy();
    });
  });

  it('S83 Deep Observability: records profile, filters profiles, and evaluates SLO burn', async () => {
    mockInitialLoads();
    const newProf = {
      ...sampleProfile,
      id: 'prof-2',
      service_name: 'edge-proxy',
      trace_id: 'tr-200',
      span_id: 'sp-200',
      cpu_ns: 500000,
    };
    const recordSpy = vi.spyOn(v3v4Api, 'recordProfile').mockResolvedValue({ profile: newProf });
    const sloSpy = vi.spyOn(v3v4Api, 'evaluateSloBurn').mockResolvedValue({
      policy: {
        id: 'slo-1',
        tenant_id: 't-1',
        service_name: 'edge-proxy',
        objective_pct: 99.9,
        fast_burn_threshold: 14.4,
        slow_burn_threshold: 6.0,
        window_minutes: 60,
        updated_at: '2026-12-18T00:03:00Z',
      },
      evaluation: {
        policy_id: 'slo-1',
        tenant_id: 't-1',
        service_name: 'edge-proxy',
        objective_pct: 99.9,
        error_budget_pct: 0.1,
        observed_error_rate_pct: 1.5,
        burn_rate: 15.0,
        fast_burn_alert: true,
        slow_burn_alert: true,
        window_minutes: 60,
        correlated_profiles: [newProf],
      },
    });

    render(GovernanceOpsPage);
    await fireEvent.click(screen.getByRole('tab', { name: 'Deep Observability (S83)' }));

    await waitFor(() => expect(screen.getByText('control-plane')).toBeTruthy());

    await fireEvent.input(screen.getByLabelText('Service Name'), { target: { value: 'edge-proxy' } });
    await fireEvent.input(screen.getByLabelText('Trace ID'), { target: { value: 'tr-200' } });
    await fireEvent.input(screen.getByLabelText('Span ID'), { target: { value: 'sp-200' } });
    await fireEvent.input(screen.getByLabelText('CPU (ns)'), { target: { value: '500000' } });
    await fireEvent.input(screen.getByLabelText('Stack Frames'), { target: { value: 'main;proxy' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Record Profile' }));

    await waitFor(() => {
      expect(recordSpy).toHaveBeenCalledWith({
        service_name: 'edge-proxy',
        trace_id: 'tr-200',
        span_id: 'sp-200',
        profile_type: 'cpu',
        stack_frames: 'main;proxy',
        cpu_ns: 500000,
      });
      expect(screen.getByText('edge-proxy')).toBeTruthy();
    });

    await fireEvent.input(screen.getByLabelText('SLO Service'), { target: { value: 'edge-proxy' } });
    await fireEvent.input(screen.getByLabelText('Observed Error Rate (%)'), { target: { value: '1.5' } });
    const evalSloBtn = screen.getByRole('button', { name: 'Evaluate SLO Burn' });
    await waitFor(() => expect(evalSloBtn).not.toBeDisabled());
    await fireEvent.click(evalSloBtn);

    await waitFor(() => {
      expect(sloSpy).toHaveBeenCalled();
      expect(screen.getByText(/Burn Rate: 15.00x/)).toBeTruthy();
    });
  });

  it('S84 Live Volume Migration: starts migration and triggers cutover', async () => {
    mockInitialLoads();
    const startedMig = {
      ...sampleMigration,
      id: 'mig-2',
      workload_name: 'redis-ha',
      volume_name: 'vol-redis-02',
      driver: 'drbd' as const,
      volume_size_gb: 25,
    };
    const startSpy = vi.spyOn(v3v4Api, 'startLiveVolumeMigration').mockResolvedValue({ migration: startedMig });
    const cutoverSpy = vi.spyOn(v3v4Api, 'cutoverLiveVolumeMigration').mockResolvedValue({
      migration: { ...startedMig, status: 'cutover_complete', downtime_ms: 12 },
    });

    render(GovernanceOpsPage);
    await fireEvent.click(screen.getByRole('tab', { name: 'Live Migration (S84)' }));

    await waitFor(() => expect(screen.getAllByText(/pg-primary \/ vol-pg-01/).length).toBeGreaterThan(0));

    await fireEvent.input(screen.getByLabelText('Workload Name'), { target: { value: 'redis-ha' } });
    await fireEvent.input(screen.getByLabelText('Volume Name'), { target: { value: 'vol-redis-02' } });
    await fireEvent.change(screen.getByLabelText('Mirror Driver'), { target: { value: 'drbd' } });
    await fireEvent.input(screen.getByLabelText('Volume Size (GB)'), { target: { value: '25' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Start Migration' }));

    await waitFor(() => {
      expect(startSpy).toHaveBeenCalledWith({
        workload_name: 'redis-ha',
        volume_name: 'vol-redis-02',
        source_region: 'us-east-1',
        target_region: 'eu-central-1',
        driver: 'drbd',
        volume_size_gb: 25,
      });
    });

    await fireEvent.click(screen.getByRole('button', { name: 'Execute Cutover' }));

    await waitFor(() => {
      expect(cutoverSpy).toHaveBeenCalledWith('mig-2', {
        mirror_in_sync: true,
        mirror_lag_bytes: 0,
      });
      expect(screen.getByText(/cutover_complete \(12 ms\)/)).toBeTruthy();
    });
  });

  it('S87 SLSA L4 & VEX: records attestation, records VEX, and verifies supply chain gate', async () => {
    mockInitialLoads();
    const slsaSpy = vi.spyOn(v3v4Api, 'recordSlsaL4').mockResolvedValue({
      attestation: {
        id: 'att-1',
        tenant_id: 't-1',
        artifact_digest: 'sha256:deadbeef',
        builder_id: 'https://github.com/slsa-framework/slsa-github-generator',
        source_uri: 'git+https://github.com/fp/api@main',
        in_toto_predicate_type: 'https://slsa.dev/provenance/v1',
        hermetic: true,
        reproducible: true,
        two_person_reviewed: true,
        slsa_level: 4,
        attested_at: '2026-12-18T00:04:00Z',
      },
    });
    const vexSpy = vi.spyOn(v3v4Api, 'recordVex').mockResolvedValue({
      advisory: {
        id: 'vex-1',
        tenant_id: 't-1',
        artifact_digest: 'sha256:deadbeef',
        cve_id: 'CVE-2026-9999',
        status: 'not_affected',
        justification: 'unused_code_path',
        triaged_at: '2026-12-18T00:04:10Z',
      },
    });
    const verifySpy = vi.spyOn(v3v4Api, 'verifySupplyChain').mockResolvedValue({
      decision: {
        artifact_digest: 'sha256:deadbeef',
        allowed: true,
        slsa_l4_verified: true,
        blocking_cves: [],
        reason: 'SLSA L4 verified and no affected CVEs',
      },
    });

    render(GovernanceOpsPage);
    await fireEvent.click(screen.getByRole('tab', { name: 'SLSA L4 & VEX (S87)' }));

    await fireEvent.input(screen.getByLabelText('Artifact Digest'), { target: { value: 'sha256:deadbeef' } });
    await fireEvent.input(screen.getByLabelText('Source URI'), {
      target: { value: 'git+https://github.com/fp/api@main' },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Record Attestation' }));

    await waitFor(() => {
      expect(slsaSpy).toHaveBeenCalled();
      expect(screen.getByText('L4')).toBeTruthy();
    });

    await fireEvent.input(screen.getByLabelText('CVE ID'), { target: { value: 'CVE-2026-9999' } });
    await fireEvent.input(screen.getByLabelText('Justification'), { target: { value: 'unused_code_path' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Record VEX' }));

    await waitFor(() => {
      expect(vexSpy).toHaveBeenCalledWith({
        artifact_digest: 'sha256:deadbeef',
        cve_id: 'CVE-2026-9999',
        status: 'not_affected',
        justification: 'unused_code_path',
      });
      expect(screen.getByText('CVE-2026-9999')).toBeTruthy();
    });

    await fireEvent.click(screen.getByRole('button', { name: 'Verify Artifact' }));

    await waitFor(() => {
      expect(verifySpy).toHaveBeenCalledWith({ artifact_digest: 'sha256:deadbeef' });
      expect(screen.getByText(/Gate: ALLOWED \| SLSA L4: Verified/)).toBeTruthy();
    });
  });
});

import { describe, it, expect, beforeEach, vi } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/svelte';
import { v3v4Api } from '$lib/api';
import ReleaseGatesPage from '../src/routes/release-gates/+page.svelte';

function mockAllStatuses() {
  const secSpy = vi.spyOn(v3v4Api, 'getSecuritySignoff').mockResolvedValue({
    signoff: {
      tenant_id: 't-1',
      chaos_drills_total: 2,
      chaos_drills_passed: 2,
      open_critical_findings: 0,
      open_high_findings: 1,
      open_medium_or_low_findings: 0,
      remediated_findings: 3,
      approved: false,
      blocking_reasons: ['1 open high finding'],
      evaluated_at: '2026-12-18T00:00:00Z',
    },
  });

  const v3Spy = vi.spyOn(v3v4Api, 'getGaV3Status').mockResolvedValue({
    status: {
      tenant_id: 't-1',
      target_version: '3.0.0',
      scale_benchmark_passed: true,
      dr_drill_passed: true,
      signed_off: false,
      latest_benchmark: {
        id: 'bench-v3-1',
        tenant_id: 't-1',
        nodes_simulated: 10000,
        sites_simulated: 250,
        p99_latency_ms: 41,
        passed: true,
        recorded_at: '2026-12-18T00:00:00Z',
      },
      latest_dr_drill: {
        id: 'dr-v3-1',
        tenant_id: 't-1',
        continents: ['na', 'eu', 'apac'],
        rto_seconds: 22,
        rpo_seconds: 4,
        data_loss_detected: false,
        passed: true,
        executed_at: '2026-12-18T00:00:00Z',
      },
      latest_signoff: null,
    },
  });

  const v4GateSpy = vi.spyOn(v3v4Api, 'getV4HardeningGate').mockResolvedValue({
    gate: {
      tenant_id: 't-1',
      gamedays_total: 1,
      gamedays_passed: 1,
      active_active_gameday_passed: true,
      redteam_exercises_total: 2,
      adversarial_ai_closed: true,
      ebpf_exercise_closed: true,
      open_critical_cves: 0,
      open_high_cves: 0,
      zero_cve_hardened: true,
      v4_gate_passed: true,
      blocking_reasons: [],
      evaluated_at: '2026-12-18T00:00:00Z',
    },
  });

  const v4Spy = vi.spyOn(v3v4Api, 'getGaV4Status').mockResolvedValue({
    status: {
      tenant_id: 't-1',
      target_version: '4.0.0',
      planet_benchmark_passed: true,
      active_active_dr_verified: true,
      signed_off: false,
      latest_benchmark: {
        id: 'bench-v4-1',
        tenant_id: 't-1',
        nodes_simulated: 50000,
        sites_simulated: 1200,
        p99_latency_ms: 36,
        active_active_dr_verified: true,
        passed: true,
        recorded_at: '2026-12-18T00:00:00Z',
      },
      latest_signoff: null,
    },
  });

  return { secSpy, v3Spy, v4GateSpy, v4Spy };
}

describe('Sprint 110: /release-gates Console (S69, S70, S89, S90)', () => {
  beforeEach(() => {
    vi.restoreAllMocks();
  });

  it('loads all 4 release gate status reports on mount and renders summary cards', async () => {
    const { secSpy, v3Spy, v4GateSpy, v4Spy } = mockAllStatuses();

    render(ReleaseGatesPage);

    await waitFor(() => {
      expect(secSpy).toHaveBeenCalledTimes(1);
      expect(v3Spy).toHaveBeenCalledTimes(1);
      expect(v4GateSpy).toHaveBeenCalledTimes(1);
      expect(v4Spy).toHaveBeenCalledTimes(1);
    });

    expect(screen.getByText('Release Gates, Chaos & GameDays Console')).toBeInTheDocument();
    expect(screen.getByText('2/2 Drills Passed')).toBeInTheDocument();
    expect(screen.getByText('1/1 GameDays')).toBeInTheDocument();
    expect(screen.getByText('1 open high finding')).toBeInTheDocument();
  });

  it('displays an error banner if initial status loading fails', async () => {
    vi.spyOn(v3v4Api, 'getSecuritySignoff').mockRejectedValue(new Error('Control plane unavailable'));
    vi.spyOn(v3v4Api, 'getGaV3Status').mockResolvedValue({} as never);
    vi.spyOn(v3v4Api, 'getV4HardeningGate').mockResolvedValue({} as never);
    vi.spyOn(v3v4Api, 'getGaV4Status').mockResolvedValue({} as never);

    render(ReleaseGatesPage);

    await waitFor(() => {
      expect(screen.getByRole('alert')).toHaveTextContent('Control plane unavailable');
    });
  });

  it('S69 chaos_pentest: records chaos cert, pentest finding, and remediates finding', async () => {
    mockAllStatuses();

    const recordChaosSpy = vi.spyOn(v3v4Api, 'recordChaosCert').mockResolvedValue({
      drill: {
        id: 'drill-1',
        tenant_id: 't-1',
        drill_name: 'az-blackout-drill',
        target_cells: ['cell-us-east-1', 'cell-eu-west-1'],
        fault_injected: 'network_partition',
        rto_seconds: 18,
        max_allowed_rto_seconds: 30,
        passed: true,
        certified_at: '2026-12-18T01:00:00Z',
      },
    });

    const recordFindingSpy = vi.spyOn(v3v4Api, 'recordPentestFinding').mockResolvedValue({
      finding: {
        id: 'find-1',
        tenant_id: 't-1',
        cve_id: 'CVE-2026-1001',
        title: 'Header injection in edge proxy',
        component: 'control-plane-api',
        severity: 'high',
        remediated: false,
        remediation_note: null,
        reported_at: '2026-12-18T01:05:00Z',
        remediated_at: null,
      },
    });

    const remediateSpy = vi.spyOn(v3v4Api, 'remediatePentestFinding').mockResolvedValue({
      finding: {
        id: 'find-1',
        tenant_id: 't-1',
        cve_id: 'CVE-2026-1001',
        title: 'Header injection in edge proxy',
        component: 'control-plane-api',
        severity: 'high',
        remediated: true,
        remediation_note: 'Patched in v2.9.4',
        reported_at: '2026-12-18T01:05:00Z',
        remediated_at: '2026-12-18T01:10:00Z',
      },
    });

    render(ReleaseGatesPage);
    await waitFor(() => expect(screen.getByText('Security Signoff Report')).toBeInTheDocument());

    await fireEvent.input(screen.getByLabelText('Drill Name'), {
      target: { value: 'az-blackout-drill' },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Record Chaos Drill' }));

    await waitFor(() => {
      expect(recordChaosSpy).toHaveBeenCalledWith(
        expect.objectContaining({
          drill_name: 'az-blackout-drill',
          target_cells: ['cell-us-east-1', 'cell-eu-west-1'],
          fault_injected: 'network_partition',
        }),
      );
      expect(screen.getByText('az-blackout-drill')).toBeInTheDocument();
    });

    await fireEvent.input(screen.getByLabelText('CVE / Advisory ID'), {
      target: { value: 'CVE-2026-1001' },
    });
    await fireEvent.input(screen.getByLabelText('Finding Title'), {
      target: { value: 'Header injection in edge proxy' },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Record Pentest Finding' }));

    await waitFor(() => {
      expect(recordFindingSpy).toHaveBeenCalledWith({
        cve_id: 'CVE-2026-1001',
        title: 'Header injection in edge proxy',
        component: 'control-plane-api',
        severity: 'high',
      });
      expect(screen.getByText('CVE-2026-1001')).toBeInTheDocument();
    });

    await fireEvent.input(screen.getByLabelText('Remediation Note'), {
      target: { value: 'Patched in v2.9.4' },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Remediate Finding' }));

    await waitFor(() => {
      expect(remediateSpy).toHaveBeenCalledWith('find-1', {
        remediation_note: 'Patched in v2.9.4',
      });
      expect(screen.getByText('REMEDIATED')).toBeInTheDocument();
    });
  });

  it('S70 ga_v3: records benchmark, DR drill, and GA v3.0 signoff', async () => {
    mockAllStatuses();

    const benchSpy = vi.spyOn(v3v4Api, 'recordGaV3Benchmark').mockResolvedValue({
      benchmark: {
        id: 'bench-v3-2',
        tenant_id: 't-1',
        nodes_simulated: 12000,
        sites_simulated: 300,
        p99_latency_ms: 39,
        passed: true,
        recorded_at: '2026-12-18T02:00:00Z',
      },
    });
    const drSpy = vi.spyOn(v3v4Api, 'recordGaV3DrDrill').mockResolvedValue({
      dr_drill: {
        id: 'dr-v3-2',
        tenant_id: 't-1',
        continents: ['na', 'eu', 'apac'],
        rto_seconds: 25,
        rpo_seconds: 5,
        data_loss_detected: false,
        passed: true,
        executed_at: '2026-12-18T02:05:00Z',
      },
    });
    const signoffSpy = vi.spyOn(v3v4Api, 'recordGaV3Signoff').mockResolvedValue({
      signoff: {
        id: 'so-v3-1',
        tenant_id: 't-1',
        version: '3.0.0',
        signed_by: 'release-lead@fusionpanel.io',
        pentest_remediated: true,
        benchmark_id: 'bench-v3-2',
        dr_drill_id: 'dr-v3-2',
        signed_at: '2026-12-18T02:10:00Z',
      },
    });

    render(ReleaseGatesPage);
    await waitFor(() => expect(screen.getByRole('tab', { name: 'GA v3.0 Gate (S70)' })).toBeInTheDocument());

    await fireEvent.click(screen.getByRole('tab', { name: 'GA v3.0 Gate (S70)' }));

    await fireEvent.input(screen.getByLabelText('Nodes Simulated'), { target: { value: '12000' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Record v3.0 Benchmark' }));

    await waitFor(() => {
      expect(benchSpy).toHaveBeenCalledWith({
        nodes_simulated: 12000,
        sites_simulated: 250,
        p99_latency_ms: 42,
      });
    });

    await fireEvent.click(screen.getByRole('button', { name: 'Record v3.0 DR Drill' }));
    await waitFor(() => {
      expect(drSpy).toHaveBeenCalledWith({
        continents: ['na', 'eu', 'apac'],
        rto_seconds: 25,
        rpo_seconds: 5,
        data_loss_detected: false,
      });
    });

    await fireEvent.input(screen.getByLabelText('Signed By'), {
      target: { value: 'release-lead@fusionpanel.io' },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Sign Off GA v3.0' }));

    await waitFor(() => {
      expect(signoffSpy).toHaveBeenCalledWith({
        version: '3.0.0',
        signed_by: 'release-lead@fusionpanel.io',
        pentest_remediated: true,
      });
      expect(screen.getByText('release-lead@fusionpanel.io')).toBeInTheDocument();
    });
  });

  it('S89 gameday_redteam: records GameDay v2 and Red-Team exercise', async () => {
    mockAllStatuses();

    const gdSpy = vi.spyOn(v3v4Api, 'recordGameDayV2').mockResolvedValue({
      gameday: {
        id: 'gd-1',
        tenant_id: 't-1',
        scenario_name: 'eu-region-blackout',
        scenario_type: 'active_active_region_loss',
        target_regions: ['us-east-1', 'eu-central-1'],
        rto_seconds: 15,
        rpo_seconds: 0,
        data_loss_detected: false,
        auto_recovered: true,
        passed: true,
        executed_at: '2026-12-18T03:00:00Z',
      },
    });

    const rtSpy = vi.spyOn(v3v4Api, 'recordRedTeamExercise').mockResolvedValue({
      exercise: {
        id: 'rt-1',
        tenant_id: 't-1',
        exercise_name: 'ai-sandbox-escape-test',
        domain: 'adversarial_ai',
        attack_vector: 'prompt_injection_sandbox_escape',
        critical_cves_found: 0,
        high_cves_found: 0,
        medium_cves_found: 0,
        low_cves_found: 0,
        remediated: true,
        findings_summary: 'Zero lateral movement observed',
        executed_at: '2026-12-18T03:05:00Z',
      },
    });

    render(ReleaseGatesPage);
    await waitFor(() =>
      expect(screen.getByRole('tab', { name: 'GameDays & Red-Team (S89)' })).toBeInTheDocument(),
    );

    await fireEvent.click(screen.getByRole('tab', { name: 'GameDays & Red-Team (S89)' }));

    await fireEvent.input(screen.getByLabelText('Scenario Name'), {
      target: { value: 'eu-region-blackout' },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Record GameDay v2' }));

    await waitFor(() => {
      expect(gdSpy).toHaveBeenCalledWith(
        expect.objectContaining({
          scenario_name: 'eu-region-blackout',
          scenario_type: 'active_active_region_loss',
          target_regions: ['us-east-1', 'eu-central-1'],
        }),
      );
      expect(screen.getByText('eu-region-blackout')).toBeInTheDocument();
    });

    await fireEvent.input(screen.getByLabelText('Exercise Name'), {
      target: { value: 'ai-sandbox-escape-test' },
    });
    await fireEvent.input(screen.getByLabelText('Findings Summary'), {
      target: { value: 'Zero lateral movement observed' },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Record Red-Team Exercise' }));

    await waitFor(() => {
      expect(rtSpy).toHaveBeenCalledWith(
        expect.objectContaining({
          exercise_name: 'ai-sandbox-escape-test',
          domain: 'adversarial_ai',
          findings_summary: 'Zero lateral movement observed',
        }),
      );
      expect(screen.getByText('ai-sandbox-escape-test')).toBeInTheDocument();
    });
  });

  it('S90 ga_v4: records planet-scale benchmark and GA v4.0 signoff', async () => {
    mockAllStatuses();

    const benchSpy = vi.spyOn(v3v4Api, 'recordGaV4Benchmark').mockResolvedValue({
      benchmark: {
        id: 'bench-v4-2',
        tenant_id: 't-1',
        nodes_simulated: 55000,
        sites_simulated: 1200,
        p99_latency_ms: 35,
        active_active_dr_verified: true,
        passed: true,
        recorded_at: '2026-12-18T04:00:00Z',
      },
    });
    const signoffSpy = vi.spyOn(v3v4Api, 'recordGaV4Signoff').mockResolvedValue({
      signoff: {
        id: 'so-v4-1',
        tenant_id: 't-1',
        version: '4.0.0',
        signed_by: 'vp-eng@fusionpanel.io',
        active_active_dr_verified: true,
        benchmark_id: 'bench-v4-2',
        signed_at: '2026-12-18T04:05:00Z',
      },
    });

    render(ReleaseGatesPage);
    await waitFor(() => expect(screen.getByRole('tab', { name: 'GA v4.0 Gate (S90)' })).toBeInTheDocument());

    await fireEvent.click(screen.getByRole('tab', { name: 'GA v4.0 Gate (S90)' }));

    await fireEvent.input(screen.getByLabelText('Nodes Simulated'), { target: { value: '55000' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Record v4.0 Benchmark' }));

    await waitFor(() => {
      expect(benchSpy).toHaveBeenCalledWith({
        nodes_simulated: 55000,
        sites_simulated: 1200,
        p99_latency_ms: 38,
        active_active_dr_verified: true,
      });
      expect(screen.getByText('55000')).toBeInTheDocument();
    });

    await fireEvent.input(screen.getByLabelText('Signed By'), {
      target: { value: 'vp-eng@fusionpanel.io' },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Sign Off GA v4.0' }));

    await waitFor(() => {
      expect(signoffSpy).toHaveBeenCalledWith({
        version: '4.0.0',
        signed_by: 'vp-eng@fusionpanel.io',
        active_active_dr_verified: true,
      });
      expect(screen.getByText('vp-eng@fusionpanel.io')).toBeInTheDocument();
    });
  });
});

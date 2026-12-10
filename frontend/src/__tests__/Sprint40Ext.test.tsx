import React from 'react';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import '@testing-library/jest-dom';
import { EnterpriseGaQualificationPanel } from '../components/Sprint40Panels';
import { api } from '../api';

jest.mock('../api', () => ({
  api: {
    getGaStatus: jest.fn(),
    runGaSoakBenchmark: jest.fn(),
    runGaDrDrill: jest.fn(),
    runGaSecuritySweep: jest.fn(),
    recordGaSignoff: jest.fn(),
  },
}));

const mockedApi = api as jest.Mocked<typeof api>;

const baseAudit = {
  total_features: 162,
  closed_features: 162,
  closure_pct: 100,
  all_gates_100_pct: true,
  domains: [
    {
      domain: 'HOST',
      feature_count: 17,
      closed_count: 17,
      avg_c_gate: 25,
      avg_i_gate: 25,
      avg_e_gate: 25,
      avg_x_gate: 25,
      score_pct: 100,
    },
    {
      domain: 'ADM',
      feature_count: 15,
      closed_count: 15,
      avg_c_gate: 25,
      avg_i_gate: 25,
      avg_e_gate: 25,
      avg_x_gate: 25,
      score_pct: 100,
    },
  ],
  evaluated_at: '2026-12-10T10:00:00Z',
};

describe('Sprint 40 Panels (Enterprise GA 1.0.0 Qualification & 162-Feature Closure)', () => {
  beforeEach(() => {
    jest.clearAllMocks();
  });

  it('runs soak benchmark, multi-region DR drill, security sweep, and signs off 1.0.0 GA', async () => {
    const soakRecord = {
      id: 'soak-1',
      tenant_count: 16,
      ops_total: 800,
      websites_ops: 200,
      databases_ops: 200,
      containers_ops: 200,
      telemetry_ops: 200,
      p95_ms: 4.2,
      p99_ms: 7.8,
      error_rate_pct: 0,
      slo_passed: true,
      executed_by: 'admin',
      executed_at: '2026-12-10T10:01:00Z',
    };

    const drRecord = {
      id: 'dr-1',
      source_region: 'eu-central-1',
      target_region: 'eu-west-1',
      backup_manifest_sha256: 'a'.repeat(64),
      restored_nodes: 3,
      promoted_leader_id: 'ha-leader-eu-west-1-01',
      zero_data_loss: true,
      post_dr_healthy: true,
      rto_seconds: 1.4,
      rpo_seconds: 0,
      passed: true,
      steps: [],
      executed_by: 'admin',
      executed_at: '2026-12-10T10:02:00Z',
    };

    const secRecord = {
      id: 'sec-1',
      checks: [
        {
          name: 'rbac_fail_closed',
          category: 'authorization',
          passed: true,
          detail: 'Viewer denied admin actions',
        },
      ],
      passed_count: 7,
      total_count: 7,
      all_passed: true,
      executed_by: 'admin',
      executed_at: '2026-12-10T10:03:00Z',
    };

    const signoffRecord = {
      id: 'ga-1',
      release_version: '1.0.0',
      soak_benchmark_id: 'soak-1',
      dr_drill_id: 'dr-1',
      security_sweep_id: 'sec-1',
      catalog_total_features: 162,
      catalog_closed_features: 162,
      catalog_closure_pct: 100,
      signed_off_by: 'admin',
      notes: 'Enterprise GA 1.0.0 qualification verified',
      signed_off_at: '2026-12-10T10:04:00Z',
    };

    mockedApi.getGaStatus
      .mockResolvedValueOnce({
        target_release_version: '1.0.0',
        latest_soak_benchmark: null,
        latest_dr_drill: null,
        latest_security_sweep: null,
        readiness_audit: baseAudit,
        latest_signoff: null,
        ready_for_signoff: false,
        blocking_reasons: ['Soak/scale benchmark has not been run'],
      })
      .mockResolvedValueOnce({
        target_release_version: '1.0.0',
        latest_soak_benchmark: soakRecord,
        latest_dr_drill: null,
        latest_security_sweep: null,
        readiness_audit: baseAudit,
        latest_signoff: null,
        ready_for_signoff: false,
        blocking_reasons: ['Multi-region DR drill has not been run'],
      })
      .mockResolvedValueOnce({
        target_release_version: '1.0.0',
        latest_soak_benchmark: soakRecord,
        latest_dr_drill: drRecord,
        latest_security_sweep: null,
        readiness_audit: baseAudit,
        latest_signoff: null,
        ready_for_signoff: false,
        blocking_reasons: ['Security regression sweep has not been run'],
      })
      .mockResolvedValueOnce({
        target_release_version: '1.0.0',
        latest_soak_benchmark: soakRecord,
        latest_dr_drill: drRecord,
        latest_security_sweep: secRecord,
        readiness_audit: baseAudit,
        latest_signoff: null,
        ready_for_signoff: true,
        blocking_reasons: [],
      })
      .mockResolvedValueOnce({
        target_release_version: '1.0.0',
        latest_soak_benchmark: soakRecord,
        latest_dr_drill: drRecord,
        latest_security_sweep: secRecord,
        readiness_audit: baseAudit,
        latest_signoff: signoffRecord,
        ready_for_signoff: true,
        blocking_reasons: [],
      });

    mockedApi.runGaSoakBenchmark.mockResolvedValue(soakRecord);
    mockedApi.runGaDrDrill.mockResolvedValue(drRecord);
    mockedApi.runGaSecuritySweep.mockResolvedValue(secRecord);
    mockedApi.recordGaSignoff.mockResolvedValue(signoffRecord);

    render(<EnterpriseGaQualificationPanel />);

    await waitFor(() => {
      expect(screen.getByText('162/162 (100%)')).toBeInTheDocument();
      expect(screen.getByRole('button', { name: /Sign Off 1\.0\.0 GA/i })).toBeDisabled();
    });

    fireEvent.click(screen.getByRole('button', { name: /Run Soak Benchmark/i }));
    await waitFor(() => {
      expect(screen.getByText(/Soak benchmark completed: 800 ops/i)).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole('button', { name: /Run DR Drill/i }));
    await waitFor(() => {
      expect(screen.getByText('ha-leader-eu-west-1-01')).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole('button', { name: /Run Security Sweep/i }));
    await waitFor(() => {
      expect(screen.getByText(/7\/7 passed/i)).toBeInTheDocument();
      expect(screen.getByRole('button', { name: /Sign Off 1\.0\.0 GA/i })).toBeEnabled();
    });

    fireEvent.click(screen.getByRole('button', { name: /Sign Off 1\.0\.0 GA/i }));
    await waitFor(() => {
      expect(screen.getByText(/Enterprise GA 1\.0\.0 signed off/i)).toBeInTheDocument();
      expect(screen.getByText('GA 1.0.0 Signed Off')).toBeInTheDocument();
    });
  });
});

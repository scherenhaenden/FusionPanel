import React from 'react';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import '@testing-library/jest-dom';
import { WorkloadMobilityAndPlacementPanel } from '../components/Sprint33Panels';
import { api } from '../api';

jest.mock('../api', () => ({
  api: {
    listPlacementProfiles: jest.fn(),
    recommendNodePlacement: jest.fn(),
    listWorkloadPlacements: jest.fn(),
    listWorkloadTransfers: jest.fn(),
    listProvisioningTransactions: jest.fn(),
    atomicProvisionSiteAndDb: jest.fn(),
    executeWorkloadTransfer: jest.fn(),
  },
}));

const mockedApi = api as jest.Mocked<typeof api>;

describe('Sprint 33 Panels (Workload Mobility, Load-Aware Placement & LIFO Compensation)', () => {
  beforeEach(() => {
    jest.clearAllMocks();
  });

  it('ranks candidate nodes, runs atomic provision with LIFO rollback, and executes move/copy', async () => {
    const candidateA = {
      node_id: 'node-1',
      node_name: 'node-heavy',
      eligible: true,
      revoked: false,
      scope: 'general',
      profile: {
        node_id: 'node-1',
        cpu_cores: 8,
        cpu_used_pct: 80,
        ram_total_mb: 16384,
        ram_used_mb: 12288,
        disk_total_gb: 500,
        disk_used_gb: 400,
        site_count: 10,
        region: 'eu-central',
        updated_at: '2026-12-10T00:00:00Z',
      },
      score: 25.5,
      rank: 2,
      recommended: false,
      breakdown: {
        cpu_free_pct: 20,
        ram_free_pct: 25,
        disk_free_pct: 20,
        site_density_score: 50,
        weighted_score: 25.5,
        explanation: 'Score 25.50: CPU free 20.0%',
      },
    };
    const candidateB = {
      node_id: 'node-2',
      node_name: 'node-light',
      eligible: true,
      revoked: false,
      scope: 'general',
      profile: {
        node_id: 'node-2',
        cpu_cores: 8,
        cpu_used_pct: 10,
        ram_total_mb: 16384,
        ram_used_mb: 2048,
        disk_total_gb: 500,
        disk_used_gb: 50,
        site_count: 1,
        region: 'eu-central',
        updated_at: '2026-12-10T00:00:00Z',
      },
      score: 90.25,
      rank: 1,
      recommended: true,
      breakdown: {
        cpu_free_pct: 90,
        ram_free_pct: 87.5,
        disk_free_pct: 90,
        site_density_score: 95,
        weighted_score: 90.25,
        explanation: 'Score 90.25: CPU free 90.0%',
      },
    };

    const placement1 = {
      placement_id: 'pl-1',
      tenant_id: 't-1',
      site_id: 'site-1',
      domain: 'app.example.test',
      database_id: 'db-1',
      database_name: 'app_db',
      database_engine: 'postgresql',
      node_id: 'node-2',
      unix_user: 'fp_app_example_test',
      env_binding_redacted: 'DATABASE_URL=postgres://app_user:***@127.0.0.1:5432/app_db',
      tls_issued: true,
      created_at: '2026-12-10T00:00:00Z',
      updated_at: '2026-12-10T00:00:00Z',
    };

    mockedApi.listPlacementProfiles.mockResolvedValue([candidateB, candidateA]);
    mockedApi.listWorkloadPlacements.mockResolvedValue([placement1]);
    mockedApi.listWorkloadTransfers.mockResolvedValue([]);
    mockedApi.listProvisioningTransactions.mockResolvedValue([]);

    mockedApi.recommendNodePlacement.mockResolvedValue({
      recommended_node_id: 'node-2',
      weights: { cpu_weight: 0.35, ram_weight: 0.3, disk_weight: 0.2, site_count_weight: 0.15 },
      candidates: [candidateB, candidateA],
    });

    mockedApi.atomicProvisionSiteAndDb
      .mockResolvedValueOnce({
        rolled_back: true,
        transaction: {
          transaction_id: 'tx-1',
          tenant_id: 't-1',
          operation_kind: 'atomic_provision',
          node_id: 'node-2',
          domain: 'app.example.test',
          status: 'rolled_back',
          executed_steps: [],
          compensation_trace: [
            {
              order: 1,
              step_name: 'create_vhost',
              compensation_action: 'remove_vhost_and_site',
              resource_ref: 'app.example.test',
              status: 'compensated',
              detail: 'LIFO step #1',
            },
            {
              order: 2,
              step_name: 'create_db',
              compensation_action: 'drop_database_and_user',
              resource_ref: 'postgresql:app_db@app_user',
              status: 'compensated',
              detail: 'LIFO step #2',
            },
          ],
          failed_step: 'issue_tls',
          failure_reason: 'Injected failure at issue_tls',
          created_at: '2026-12-10T00:00:00Z',
          updated_at: '2026-12-10T00:00:00Z',
        },
      })
      .mockResolvedValueOnce({
        rolled_back: false,
        site: { id: 'site-1', domain: 'app.example.test', state: 'active' },
        database: { id: 'db-1', name: 'app_db', engine: 'postgresql', state: 'ready' },
        placement: placement1,
        env_binding: 'DATABASE_URL=postgres://app_user:secret@127.0.0.1:5432/app_db',
        transaction: {
          transaction_id: 'tx-2',
          tenant_id: 't-1',
          operation_kind: 'atomic_provision',
          node_id: 'node-2',
          domain: 'app.example.test',
          status: 'committed',
          executed_steps: [],
          compensation_trace: [],
          failed_step: null,
          failure_reason: null,
          created_at: '2026-12-10T00:01:00Z',
          updated_at: '2026-12-10T00:01:00Z',
        },
      });

    mockedApi.executeWorkloadTransfer.mockResolvedValue({
      rolled_back: false,
      transfer: {
        transfer_id: 'tr-1',
        tenant_id: 't-1',
        site_id: 'site-1',
        domain: 'app.example.test',
        database_id: 'db-1',
        database_name: 'app_db',
        source_node_id: 'node-2',
        target_node_id: 'node-1',
        mode: 'move',
        state: 'completed',
        staged_steps: [
          { step: 'snapshot_site_files', status: 'completed', detail: 'ok', checksum: 'abc' },
          { step: 'verify_checksums', status: 'completed', detail: 'ok', checksum: 'abc' },
          { step: 'atomic_cutover', status: 'completed', detail: 'ok', checksum: 'abc' },
        ],
        source_checksum: 'abc',
        target_checksum: 'abc',
        checksum_verified: true,
        atomic_cutover_completed: true,
        target_site_id: 'site-1',
        target_database_id: 'db-1',
        transaction_id: 'tx-3',
        created_at: '2026-12-10T00:02:00Z',
        completed_at: '2026-12-10T00:02:00Z',
      },
      transaction: {
        transaction_id: 'tx-3',
        tenant_id: 't-1',
        operation_kind: 'workload_move',
        node_id: 'node-1',
        domain: 'app.example.test',
        status: 'committed',
        executed_steps: [],
        compensation_trace: [],
        failed_step: null,
        failure_reason: null,
        created_at: '2026-12-10T00:02:00Z',
        updated_at: '2026-12-10T00:02:00Z',
      },
    });

    render(<WorkloadMobilityAndPlacementPanel />);

    await waitFor(() => {
      expect(screen.getByText(/#1 node-light/)).toBeInTheDocument();
    });

    // 1. Placement recommendation
    fireEvent.click(screen.getByRole('button', { name: 'Recommend Placement' }));
    await waitFor(() => {
      expect(screen.getByText(/Recommended node: node-light \(score 90\.25\)/)).toBeInTheDocument();
    });

    // 2. Atomic provision with injected failure -> LIFO rollback
    fireEvent.change(screen.getByLabelText('Inject Failure Step'), {
      target: { value: 'issue_tls' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Atomic Provision Site + DB' }));
    await waitFor(() => {
      expect(screen.getByRole('alert')).toHaveTextContent(
        'Rolled back at issue_tls: LIFO trace [1. create_vhost (remove_vhost_and_site) -> 2. create_db (drop_database_and_user)]',
      );
    });

    // 3. Successful atomic provision
    fireEvent.change(screen.getByLabelText('Inject Failure Step'), {
      target: { value: '' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Atomic Provision Site + DB' }));
    await waitFor(() => {
      expect(screen.getByText(/Provisioned app\.example\.test \+ app_db/)).toBeInTheDocument();
      expect(screen.getByText(/DATABASE_URL=postgres:\/\/app_user:secret@127\.0\.0\.1:5432\/app_db/)).toBeInTheDocument();
    });

    // 4. Execute workload move
    fireEvent.click(screen.getByRole('button', { name: 'Execute Transfer' }));
    await waitFor(() => {
      expect(screen.getByText(/Workload move completed for app\.example\.test \(checksum verified: true\)/)).toBeInTheDocument();
    });
  });
});

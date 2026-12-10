import React from 'react';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import '@testing-library/jest-dom';
import {
  ContainerAutoscalingPanel,
  HaControlPlanePanel,
  MultiPanelMigrationPanel,
} from '../components/Sprint29Panels';
import { api } from '../api';

jest.mock('../api', () => ({
  api: {
    listMigrationManifests: jest.fn(),
    importMigrationManifest: jest.fn(),
    configureMigrationTransport: jest.fn(),
    runMigrationPreflight: jest.fn(),
    runMigrationCutoverControl: jest.fn(),
    rollbackWholeMigration: jest.fn(),
    getHaClusterState: jest.fn(),
    upsertHaPeer: jest.fn(),
    triggerHaFailover: jest.fn(),
    getContainerAutoscale: jest.fn(),
    upsertContainerAutoscale: jest.fn(),
    evaluateContainerAutoscale: jest.fn(),
  },
}));

const mockedApi = api as jest.Mocked<typeof api>;

describe('Sprint 29 Panels (Multi-Panel Migrations, HA Control Plane, Container Autoscaling)', () => {
  beforeEach(() => {
    jest.clearAllMocks();
  });

  it('imports a panel manifest, runs preflight, and triggers cutover/rollback', async () => {
    const manifestRecord = {
      plan_id: 'plan-1',
      tenant_id: 't-1',
      source_panel: 'hestiacp',
      domains: [{ domain: 'migrated.example.test', docroot: '/var/www/migrated' }],
      databases: ['migrated_db'],
      mail_accounts: ['info@migrated.example.test'],
      dns_records: [],
      conflicts: [],
      warnings: [],
      transport: {
        mode: 'ssh_pull',
        source_host: 'legacy-panel.example.test',
        source_port: 22,
        ssh_username: 'root',
        has_ssh_key: true,
        has_ssh_password: false,
        exporter_url: null,
        has_exporter_token: false,
        local_source_path: null,
      },
      mail_dns_mapping: {
        dkim_selector: 'default',
        dkim_public_key: null,
        preserve_passwords: true,
        mapped_mailboxes: ['info@migrated.example.test'],
        mapped_dns_records: [],
      },
      cutover_state: 'cutover_complete',
      ttl_lowered: true,
      previous_ttl_secs: 300,
      target_ttl_secs: 60,
      presync_count: 1,
      last_presync_at: null,
      maintenance_window_start: null,
      maintenance_window_end: null,
      restore_point_id: 'rp-1',
      cutover_completed_at: '2026-12-10T00:00:00Z',
      rolled_back_at: null,
      created_at: '2026-12-10T00:00:00Z',
      updated_at: '2026-12-10T00:00:00Z',
    };

    mockedApi.listMigrationManifests
      .mockResolvedValueOnce([])
      .mockResolvedValue([manifestRecord]);
    mockedApi.importMigrationManifest.mockResolvedValue({
      plan: { plan_id: 'plan-1' },
      manifest: manifestRecord,
    });
    mockedApi.configureMigrationTransport.mockResolvedValue(manifestRecord);
    mockedApi.runMigrationPreflight.mockResolvedValue({
      ok: true,
      mode: 'ssh_pull',
      checks: [{ name: 'transport_configuration', ok: true, detail: 'mode=ssh_pull' }],
      dry_run_diff: [{ kind: 'website', target: 'migrated.example.test', action: 'create', detail: '/var/www/migrated' }],
      manifest: manifestRecord,
    });
    mockedApi.rollbackWholeMigration.mockResolvedValue({
      ...manifestRecord,
      cutover_state: 'rolled_back',
    });

    render(<MultiPanelMigrationPanel />);

    fireEvent.click(screen.getByRole('button', { name: 'Import Panel Manifest' }));
    await waitFor(() => {
      expect(screen.getByText(/Imported hestiacp manifest for migrated\.example\.test/)).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole('button', { name: 'Preflight Dry-Run' }));
    await waitFor(() => {
      expect(screen.getByText(/Preflight \(ssh_pull\): PASS/)).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole('button', { name: 'Whole Rollback' }));
    await waitFor(() => {
      expect(screen.getByText('Whole-server rollback completed.')).toBeInTheDocument();
    });
  });

  it('displays HA quorum and runs failover rehearsal', async () => {
    mockedApi.getHaClusterState.mockResolvedValue({
      peers: [
        {
          peer_id: 'p-1',
          name: 'cp-1',
          endpoint: 'https://cp-1.internal:8443',
          role: 'leader',
          priority: 10,
          healthy: true,
          fenced: false,
          last_heartbeat: '2026-12-10T00:00:00Z',
          created_at: '2026-12-10T00:00:00Z',
          updated_at: '2026-12-10T00:00:00Z',
        },
        {
          peer_id: 'p-2',
          name: 'cp-2',
          endpoint: 'https://cp-2.internal:8443',
          role: 'follower',
          priority: 20,
          healthy: true,
          fenced: false,
          last_heartbeat: '2026-12-10T00:00:00Z',
          created_at: '2026-12-10T00:00:00Z',
          updated_at: '2026-12-10T00:00:00Z',
        },
      ],
      events: [],
      quorum: {
        total_peers: 2,
        healthy_peers: 2,
        quorum_needed: 2,
        quorum_met: true,
        leader_peer_id: 'p-1',
      },
    });
    mockedApi.triggerHaFailover.mockResolvedValue({
      event: {
        event_id: 'ev-1',
        previous_leader_id: 'p-1',
        new_leader_id: 'p-2',
        rehearsal: true,
        fenced_previous: true,
        quorum_healthy_count: 2,
        quorum_total_count: 2,
        reason: 'Operator-initiated HA failover',
        created_at: '2026-12-10T00:00:00Z',
      },
      peers: [],
    });

    render(<HaControlPlanePanel />);

    await waitFor(() => {
      expect(screen.getByText(/Quorum: 2\/2 \(Met\)/)).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole('button', { name: 'Failover Rehearsal' }));
    await waitFor(() => {
      expect(screen.getByText(/Failover rehearsal promoted peer p-2/)).toBeInTheDocument();
    });
  });

  it('saves container autoscale policy and evaluates scaling', async () => {
    const policy = {
      container_id: 'c-1',
      tenant_id: 't-1',
      min_replicas: 1,
      max_replicas: 5,
      current_replicas: 1,
      target_cpu_pct: 70,
      target_mem_pct: 80,
      cooldown_secs: 60,
      enabled: true,
      last_scaled_at: null,
      updated_at: '2026-12-10T00:00:00Z',
    };
    mockedApi.getContainerAutoscale.mockResolvedValue({ policy: null, events: [] });
    mockedApi.upsertContainerAutoscale.mockResolvedValue(policy);
    mockedApi.evaluateContainerAutoscale.mockResolvedValue({
      policy: { ...policy, current_replicas: 2 },
      event: {
        event_id: 'ev-1',
        container_id: 'c-1',
        tenant_id: 't-1',
        previous_replicas: 1,
        desired_replicas: 2,
        cpu_pct: 140,
        mem_pct: 50,
        action: 'scale_up',
        reason: 'Telemetry exceeded target',
        created_at: '2026-12-10T00:00:00Z',
      },
    });

    render(
      <ContainerAutoscalingPanel
        containers={[{ id: 'c-1', name: 'web-app' } as any]}
      />,
    );

    fireEvent.click(screen.getByRole('button', { name: 'Save Autoscale Policy' }));
    await waitFor(() => {
      expect(screen.getByText('Autoscaling policy saved.')).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole('button', { name: 'Evaluate Scaling' }));
    await waitFor(() => {
      expect(screen.getByText(/Evaluated: scale_up \(1 -> 2 replicas\)/)).toBeInTheDocument();
    });
  });
});

import React from 'react';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import '@testing-library/jest-dom';
import { CloudPanelMigrationPanel } from '../components/Sprint37Panels';
import { api } from '../api';

jest.mock('../api', () => ({
  api: {
    listCloudPanelImports: jest.fn(),
    discoverCloudPanelSource: jest.fn(),
    dryRunCloudPanelSource: jest.fn(),
    importCloudPanelSource: jest.fn(),
    dryRunCloudPanelImport: jest.fn(),
    cutoverCloudPanelImport: jest.fn(),
  },
}));

const mockedApi = api as jest.Mocked<typeof api>;

describe('Sprint 37 Panels (CloudPanel Discovery, Dry-Run Diff & Zero-Downtime Cutover)', () => {
  beforeEach(() => {
    jest.clearAllMocks();
  });

  const sampleDiscovery = {
    source_type: 'sqlite_path',
    source_label: 'db.sq3',
    read_only: true,
    sites: [
      {
        domain: 'shop.cloudpanel.test',
        vhost_type: 'php',
        root_directory: '/home/clp/htdocs/shop.cloudpanel.test/public',
        php_version: '8.3',
        node_port: null,
        system_user: 'shopuser',
      },
    ],
    databases: [
      {
        name: 'shop_prod',
        username: 'shop_user',
        host: 'localhost',
        engine: 'mysql',
        has_password: true,
      },
    ],
    certificates: [
      {
        domain: 'shop.cloudpanel.test',
        issuer: 'letsencrypt',
        expires_at: '2027-03-01T00:00:00Z',
        has_private_key: true,
      },
    ],
    cron_jobs: [
      {
        site_domain: 'shop.cloudpanel.test',
        user: 'shopuser',
        schedule: '*/5 * * * *',
        command: '/usr/bin/php artisan schedule:run',
        enabled: true,
      },
    ],
    warnings: [],
    redacted_secrets_count: 2,
  };

  const sampleDiff = {
    sites_to_create: [
      {
        domain: 'shop.cloudpanel.test',
        vhost_type: 'php',
        root_directory: '/home/clp/htdocs/shop.cloudpanel.test/public',
        php_version: '8.3',
        node_port: null,
        action: 'create',
      },
    ],
    databases_to_create: [
      {
        name: 'shop_prod',
        engine: 'mysql',
        username: 'shop_user',
        action: 'create',
      },
    ],
    crons_to_create: [
      {
        site_domain: 'shop.cloudpanel.test',
        user: 'shopuser',
        schedule: '*/5 * * * *',
        command: '/usr/bin/php artisan schedule:run',
        action: 'create_enabled',
      },
    ],
    tls_certs_count: 1,
    conflicts: [],
    estimated_downtime_secs: 10,
    diff_hash: 'deadbeef00112233445566778899aabbccddeeff00112233445566778899aabb',
  };

  const sampleImport = {
    import_id: 'imp-1',
    plan_id: 'plan-37',
    tenant_id: 't-1',
    source_type: 'sqlite_path',
    source_label: 'db.sq3',
    sites: sampleDiscovery.sites,
    databases: sampleDiscovery.databases,
    certificates: sampleDiscovery.certificates,
    cron_jobs: sampleDiscovery.cron_jobs,
    conflicts: [],
    warnings: [],
    redacted_secrets_count: 2,
    last_diff_hash: sampleDiff.diff_hash,
    state: 'imported',
    created_at: '2026-12-10T00:00:00Z',
    updated_at: '2026-12-10T00:00:00Z',
  };

  it('runs read-only discovery, deterministic dry-run diff, import, and automated rollback on failed health probe', async () => {
    mockedApi.listCloudPanelImports
      .mockResolvedValueOnce([])
      .mockResolvedValue([sampleImport]);
    mockedApi.discoverCloudPanelSource.mockResolvedValue(sampleDiscovery);
    mockedApi.dryRunCloudPanelSource.mockResolvedValue({
      discovery: sampleDiscovery,
      diff: sampleDiff,
    });
    mockedApi.importCloudPanelSource.mockResolvedValue({
      plan: { plan_id: 'plan-37' },
      import: sampleImport,
      diff: sampleDiff,
    });
    mockedApi.cutoverCloudPanelImport.mockResolvedValue({
      import: { ...sampleImport, state: 'rolled_back' },
      cutover: {
        cutover_id: 'cut-1',
        import_id: 'imp-1',
        plan_id: 'plan-37',
        tenant_id: 't-1',
        pre_sync_ok: true,
        health_ok: false,
        health_probe_url: 'https://target.internal/healthz',
        health_status_code: 502,
        dns_ttl_secs: 60,
        rolled_back: true,
        rollback_reason: 'Post-cutover health probe returned HTTP 502',
        final_state: 'rolled_back',
        steps: [
          { step: 'pre_cutover_sync', ok: true, detail: 'Synced' },
          { step: 'dns_proxy_cutover', ok: true, detail: 'Switched' },
          { step: 'post_cutover_health_probe', ok: false, detail: 'HTTP 502' },
          { step: 'automated_rollback', ok: true, detail: 'Reverted' },
        ],
        created_at: '2026-12-10T00:00:00Z',
      },
    });

    render(<CloudPanelMigrationPanel />);

    fireEvent.click(screen.getByRole('button', { name: 'Discover (Read-Only)' }));
    await waitFor(() => {
      expect(screen.getByText(/Read-Only: yes/)).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole('button', { name: 'Dry-Run Diff' }));
    await waitFor(() => {
      expect(screen.getByText(/diff_hash: deadbeef00112233/)).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole('button', { name: 'Import CloudPanel Plan' }));
    await waitFor(() => {
      expect(screen.getByText(/Imported CloudPanel plan imp-1/)).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole('button', { name: 'Test Probe Rollback' }));
    await waitFor(() => {
      expect(
        screen.getByText(/Rollback Reason: Post-cutover health probe returned HTTP 502/),
      ).toBeInTheDocument();
    });
  });
});

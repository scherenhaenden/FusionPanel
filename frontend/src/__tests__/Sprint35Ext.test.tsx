import React from 'react';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import '@testing-library/jest-dom';
import { WordPressFleetOpsPanel } from '../components/Sprint35Panels';
import { api } from '../api';
import type { WordPressInstanceRecord } from '../types/wordpress';

jest.mock('../api', () => ({
  api: {
    getWordPressFleet: jest.fn(),
    listWordPressExtensions: jest.fn(),
    upsertWordPressExtension: jest.fn(),
    toggleWordPressExtension: jest.fn(),
    runWordPressAutoUpdate: jest.fn(),
    listWordPressStagingClones: jest.fn(),
    createWordPressStagingClone: jest.fn(),
    pushWordPressStagingToProd: jest.fn(),
    urlRewriteWordPressRestore: jest.fn(),
    listWordPressCveScans: jest.fn(),
    runWordPressCveScan: jest.fn(),
    verifyAndRepairWordPressChecksums: jest.fn(),
    getWordPressConfig: jest.fn(),
    toggleWordPressRedisCache: jest.fn(),
    applyWordPressHardening: jest.fn(),
  },
}));

const mockedApi = api as jest.Mocked<typeof api>;

const sampleInstance: WordPressInstanceRecord = {
  instance_id: 'wp-1',
  tenant_id: 'ten-1',
  node_id: 'node-1',
  site_id: 'site-1',
  database_id: 'db-1',
  domain: 'shop.example.test',
  title: 'Shop Site',
  admin_user: 'wpadmin',
  admin_email: 'admin@example.test',
  runtime_version: '6.6.2',
  container_image: 'php:8.2-fpm-alpine',
  container_name: 'wp-wp-1',
  host_port: 18080,
  state: 'active',
  last_restore_point_id: null,
  wp_admin_url: 'https://shop.example.test/wp-admin/',
  last_error: null,
  created_at: '2026-12-10T00:00:00Z',
  updated_at: '2026-12-10T00:00:00Z',
  operation_request_id: 'req-1',
  job_id: 'job-1',
};

describe('Sprint 35 Panels (WordPress Fleet Ops, Staging Push & Diagnostics)', () => {
  beforeEach(() => {
    jest.clearAllMocks();
  });

  it('renders fleet summary and executes auto-update isolation, staging push, URL rewrite, CVE scan, checksum repair, Redis, and hardening', async () => {
    mockedApi.getWordPressFleet.mockResolvedValue({
      total_sites: 1,
      active_sites: 1,
      failed_sites: 0,
      outdated_extensions_count: 1,
      isolated_extensions_count: 0,
      vulnerable_sites_count: 1,
      redis_enabled_count: 0,
      hardened_sites_count: 0,
      staging_clones_count: 1,
      sites: [
        {
          instance_id: 'wp-1',
          domain: 'shop.example.test',
          runtime_version: '6.6.2',
          state: 'active',
          plugin_count: 1,
          outdated_count: 1,
          isolated_count: 0,
          cve_risk_level: 'medium',
          cve_count: 1,
          redis_enabled: false,
          hardened: false,
          staging_count: 1,
        },
      ],
    });

    mockedApi.listWordPressExtensions.mockResolvedValue([
      {
        id: 'ext-1',
        tenant_id: 'ten-1',
        instance_id: 'wp-1',
        kind: 'plugin',
        slug: 'broken-addon',
        name: 'Broken Addon',
        version: '1.0.0',
        latest_version: '1.2.0',
        active: true,
        auto_update: true,
        isolated_on_failure: false,
        last_error: null,
        updated_at: '2026-12-10T00:00:00Z',
      },
    ]);

    mockedApi.listWordPressStagingClones.mockResolvedValue([
      {
        id: 'clone-1',
        tenant_id: 'ten-1',
        source_instance_id: 'wp-1',
        staging_domain: 'staging.shop.example.test',
        status: 'ready',
        last_push_files: false,
        last_push_db: false,
        last_push_plugins: false,
        last_pushed_at: null,
        created_at: '2026-12-10T00:00:00Z',
      },
    ]);

    mockedApi.listWordPressCveScans.mockResolvedValue([]);
    mockedApi.getWordPressConfig.mockResolvedValue({
      instance_id: 'wp-1',
      tenant_id: 'ten-1',
      redis_enabled: false,
      redis_hit_rate_pct: 0,
      redis_memory_mb: 0,
      disable_xmlrpc: false,
      disallow_file_edit: false,
      force_ssl_admin: false,
      table_prefix_randomized: false,
      table_prefix: 'wp_',
      updated_at: '2026-12-10T00:00:00Z',
    });

    mockedApi.runWordPressAutoUpdate.mockResolvedValue({
      run: {
        id: 'run-1',
        tenant_id: 'ten-1',
        instance_id: 'wp-1',
        status: 'rolled_back_isolated',
        updated_slugs: [],
        isolated_slugs: ['broken-addon'],
        rolled_back: true,
        health_check_status: 500,
        detail: "Fatal error detected; plugin 'broken-addon' isolated and rolled back",
        created_at: '2026-12-10T00:01:00Z',
      },
      extensions: [
        {
          id: 'ext-1',
          tenant_id: 'ten-1',
          instance_id: 'wp-1',
          kind: 'plugin',
          slug: 'broken-addon',
          name: 'Broken Addon',
          version: '1.0.0',
          latest_version: '1.2.0',
          active: false,
          auto_update: true,
          isolated_on_failure: true,
          last_error: 'HTTP 500',
          updated_at: '2026-12-10T00:01:00Z',
        },
      ],
    });

    mockedApi.pushWordPressStagingToProd.mockResolvedValue({
      id: 'clone-1',
      tenant_id: 'ten-1',
      source_instance_id: 'wp-1',
      staging_domain: 'staging.shop.example.test',
      status: 'pushed',
      last_push_files: true,
      last_push_db: false,
      last_push_plugins: true,
      last_pushed_at: '2026-12-10T00:02:00Z',
      created_at: '2026-12-10T00:00:00Z',
    });

    mockedApi.urlRewriteWordPressRestore.mockResolvedValue({
      rewrite: {
        id: 'rw-1',
        tenant_id: 'ten-1',
        instance_id: 'wp-1',
        old_url: 'https://shop.example.test',
        new_url: 'https://newshop.example.test',
        replaced_count: 45,
        tables_scanned: ['wp_options', 'wp_posts'],
        created_at: '2026-12-10T00:03:00Z',
      },
      instance: sampleInstance,
    });

    mockedApi.runWordPressCveScan.mockResolvedValue({
      id: 'cve-1',
      tenant_id: 'ten-1',
      instance_id: 'wp-1',
      risk_level: 'high',
      findings: [
        {
          component: 'plugin',
          slug: 'broken-addon',
          installed_version: '1.0.0',
          cve_id: 'CVE-2024-1234',
          severity: 'high',
          fixed_in: '1.2.0',
          title: 'Broken Addon advisory',
        },
      ],
      scanned_at: '2026-12-10T00:04:00Z',
    });

    mockedApi.verifyAndRepairWordPressChecksums.mockResolvedValue({
      id: 'chk-1',
      tenant_id: 'ten-1',
      instance_id: 'wp-1',
      wp_version: '6.6.2',
      verified: true,
      mismatched_files: ['wp-includes/version.php', 'wp-login.php'],
      repaired_files: ['wp-includes/version.php', 'wp-login.php'],
      status: 'repaired',
      checked_at: '2026-12-10T00:05:00Z',
    });

    mockedApi.toggleWordPressRedisCache.mockResolvedValue({
      instance_id: 'wp-1',
      tenant_id: 'ten-1',
      redis_enabled: true,
      redis_hit_rate_pct: 94.2,
      redis_memory_mb: 32.5,
      disable_xmlrpc: false,
      disallow_file_edit: false,
      force_ssl_admin: false,
      table_prefix_randomized: false,
      table_prefix: 'wp_',
      updated_at: '2026-12-10T00:06:00Z',
    });

    mockedApi.applyWordPressHardening.mockResolvedValue({
      instance_id: 'wp-1',
      tenant_id: 'ten-1',
      redis_enabled: true,
      redis_hit_rate_pct: 94.2,
      redis_memory_mb: 32.5,
      disable_xmlrpc: true,
      disallow_file_edit: true,
      force_ssl_admin: true,
      table_prefix_randomized: true,
      table_prefix: 'fp_123456_',
      updated_at: '2026-12-10T00:07:00Z',
    });

    render(<WordPressFleetOpsPanel instances={[sampleInstance]} />);

    await waitFor(() => {
      expect(screen.getByTestId('wp-fleet-summary')).toBeInTheDocument();
      expect(screen.getByText('staging.shop.example.test')).toBeInTheDocument();
    });

    // Safe auto-update with fatal plugin isolation
    fireEvent.change(screen.getByLabelText('Inject Fatal Plugin Slug'), {
      target: { value: 'broken-addon' },
    });
    fireEvent.click(screen.getByRole('button', { name: /Run Safe Auto-Update/i }));
    await waitFor(() => {
      expect(screen.getByText('ISOLATED')).toBeInTheDocument();
    });

    // Selective staging push
    fireEvent.click(screen.getByRole('button', { name: /Selective Push to Prod/i }));
    await waitFor(() => {
      expect(mockedApi.pushWordPressStagingToProd).toHaveBeenCalledWith('wp-1', 'clone-1', {
        push_files: true,
        push_db: false,
        push_plugins: true,
      });
    });

    // URL-rewriting restore
    fireEvent.change(screen.getByLabelText('New URL'), {
      target: { value: 'https://newshop.example.test' },
    });
    fireEvent.click(screen.getByRole('button', { name: /Rewrite URLs & Restore/i }));
    await waitFor(() => {
      expect(screen.getByText(/Replaced 45 URLs/i)).toBeInTheDocument();
    });

    // CVE scan & Checksum repair
    fireEvent.click(screen.getByRole('button', { name: /Run WPScan CVE Check/i }));
    await waitFor(() => {
      expect(mockedApi.runWordPressCveScan).toHaveBeenCalledWith('wp-1');
    });

    fireEvent.click(screen.getByRole('button', { name: /Verify & Repair Core Checksums/i }));
    await waitFor(() => {
      expect(screen.getByText(/Status: repaired/i)).toBeInTheDocument();
    });

    // Redis & Hardening
    fireEvent.click(screen.getByRole('button', { name: /Enable Redis Cache/i }));
    await waitFor(() => {
      expect(screen.getAllByText(/94.2% hit rate/i).length).toBeGreaterThan(0);
    });

    fireEvent.click(screen.getByRole('button', { name: /Apply Hardening/i }));
    await waitFor(() => {
      expect(screen.getAllByText(/fp_123456_/i).length).toBeGreaterThan(0);
    });
  });
});

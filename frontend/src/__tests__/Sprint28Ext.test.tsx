import React from 'react';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import '@testing-library/jest-dom';
import {
  IacCareReportsPanel,
  ResellersWhiteLabelPanel,
  WebSshSystemdPanel,
} from '../components/Sprint28Panels';
import { api } from '../api';

jest.mock('../api', () => ({
  api: {
    listResellers: jest.fn(),
    createReseller: jest.fn(),
    deleteReseller: jest.fn(),
    getWhiteLabelProfile: jest.fn(),
    updateWhiteLabelProfile: jest.fn(),
    listSshSessions: jest.fn(),
    createSshSession: jest.fn(),
    execSshCommand: jest.fn(),
    listSshAudit: jest.fn(),
    listSystemdServices: jest.fn(),
    runSystemdAction: jest.fn(),
    listOsUpdates: jest.fn(),
    runOsUpdates: jest.fn(),
    exportIac: jest.fn(),
    planIac: jest.fn(),
    listCarePlans: jest.fn(),
    createCarePlan: jest.fn(),
    listMonthlyReports: jest.fn(),
    generateMonthlyReport: jest.fn(),
  },
}));

const mockedApi = api as jest.Mocked<typeof api>;

describe('Sprint 28 Panels (Resellers, White-Label, Web SSH/Systemd/OS, IaC, Care & Reports)', () => {
  beforeEach(() => {
    jest.clearAllMocks();
  });

  it('creates reseller and updates white-label branding', async () => {
    mockedApi.listResellers.mockResolvedValue([]);
    mockedApi.getWhiteLabelProfile.mockResolvedValue({
      id: 'wl-1',
      tenant_id: 't-1',
      reseller_id: null,
      brand_name: 'FusionPanel',
      logo_url: null,
      primary_color: '#2563eb',
      custom_domain: null,
      support_email: null,
      footer_text: null,
      updated_at: '2026-12-10T00:00:00Z',
    });
    mockedApi.createReseller.mockResolvedValue({
      id: 'res-1',
      tenant_id: 't-1',
      parent_reseller_id: null,
      name: 'Agency One',
      tier: 1,
      contact_email: 'agency@example.test',
      max_sites: 25,
      max_databases: 25,
      disk_gb: 100,
      bandwidth_gb: 1000,
      used_sites: 0,
      used_databases: 0,
      used_disk_gb: 0,
      used_bandwidth_gb: 0,
      status: 'active',
      created_at: '2026-12-10T00:00:00Z',
      updated_at: '2026-12-10T00:00:00Z',
    });
    mockedApi.updateWhiteLabelProfile.mockResolvedValue({
      id: 'wl-1',
      tenant_id: 't-1',
      reseller_id: null,
      brand_name: 'Acme Cloud',
      logo_url: null,
      primary_color: '#0ea5e9',
      custom_domain: null,
      support_email: null,
      footer_text: null,
      updated_at: '2026-12-10T00:00:00Z',
    });

    render(<ResellersWhiteLabelPanel />);

    await waitFor(() => {
      expect(screen.getByText(/Active Brand: FusionPanel/)).toBeInTheDocument();
    });

    fireEvent.change(screen.getByPlaceholderText('Reseller Name'), {
      target: { value: 'Agency One' },
    });
    fireEvent.change(screen.getByPlaceholderText('Contact Email'), {
      target: { value: 'agency@example.test' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Add Reseller' }));

    await waitFor(() => {
      expect(mockedApi.createReseller).toHaveBeenCalled();
      expect(screen.getByText('Reseller account created.')).toBeInTheDocument();
    });

    fireEvent.change(screen.getByPlaceholderText('Brand Name'), {
      target: { value: 'Acme Cloud' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Save Branding' }));

    await waitFor(() => {
      expect(screen.getByText('White-label branding saved.')).toBeInTheDocument();
    });
  });

  it('opens Web SSH session, runs jailed command, reloads systemd service, and pre-checks OS updates', async () => {
    mockedApi.listSshSessions.mockResolvedValue([
      {
        id: 'ssh-1',
        tenant_id: 't-1',
        target_host: 'node-1.internal',
        target_user: 'deploy',
        jail_root: '/srv/jail',
        status: 'open',
        created_by: 'u-1',
        created_at: '2026-12-10T00:00:00Z',
        closed_at: null,
      },
    ]);
    mockedApi.execSshCommand.mockResolvedValue({
      audit: {
        id: 'aud-1',
        tenant_id: 't-1',
        session_id: 'ssh-1',
        command: 'uptime',
        allowed: true,
        exit_code: 0,
        output: 'up 14 days, load average: 0.12',
        executed_at: '2026-12-10T00:00:00Z',
      },
      output: 'up 14 days, load average: 0.12',
    });
    mockedApi.listSshAudit.mockResolvedValue([]);
    mockedApi.listSystemdServices.mockResolvedValue({
      services: [
        {
          unit: 'nginx.service',
          tenant_id: 't-1',
          description: 'Nginx',
          active_state: 'active',
          sub_state: 'running',
          enabled: true,
          last_action: null,
          updated_at: '2026-12-10T00:00:00Z',
        },
      ],
      audit: [],
    });
    mockedApi.runSystemdAction.mockResolvedValue({
      service: {
        unit: 'nginx.service',
        tenant_id: 't-1',
        description: 'Nginx',
        active_state: 'active',
        sub_state: 'running',
        enabled: true,
        last_action: 'reload',
        updated_at: '2026-12-10T00:00:00Z',
      },
      audit: {
        id: 'sa-1',
        tenant_id: 't-1',
        unit: 'nginx.service',
        action: 'reload',
        actor: 'u-1',
        status: 'ok',
        executed_at: '2026-12-10T00:00:00Z',
      },
    });
    mockedApi.listOsUpdates.mockResolvedValue({
      packages: [
        {
          id: 'pkg-1',
          tenant_id: 't-1',
          package_name: 'openssl',
          current_version: '3.0.13',
          candidate_version: '3.0.15',
          is_security: true,
          status: 'pending',
          updated_at: '2026-12-10T00:00:00Z',
        },
      ],
      jobs: [],
    });
    mockedApi.runOsUpdates.mockResolvedValue({
      job: {
        id: 'job-1',
        tenant_id: 't-1',
        mode: 'dry_run',
        security_only: true,
        packages_targeted: 1,
        status: 'preflight_passed',
        summary: 'Pre-check passed for 1 pending package(s)',
        created_at: '2026-12-10T00:00:00Z',
      },
      packages: [],
    });

    render(<WebSshSystemdPanel />);

    await waitFor(() => {
      expect(screen.getByText('nginx.service')).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole('button', { name: 'Run Jailed' }));
    await waitFor(() => {
      expect(screen.getByText(/up 14 days, load average: 0.12/)).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole('button', { name: 'reload' }));
    await waitFor(() => {
      expect(mockedApi.runSystemdAction).toHaveBeenCalledWith('nginx.service', 'reload');
    });

    fireEvent.click(screen.getByRole('button', { name: 'Pre-Check (Dry Run)' }));
    await waitFor(() => {
      expect(mockedApi.runOsUpdates).toHaveBeenCalledWith('dry_run', true);
    });
  });

  it('exports HCL IaC, runs dry-run plan, and generates monthly client report', async () => {
    mockedApi.listCarePlans.mockResolvedValue([]);
    mockedApi.listMonthlyReports.mockResolvedValue([]);
    mockedApi.exportIac.mockResolvedValue({
      format: 'hcl',
      hcl: 'resource "fusionpanel_website" "example_test" {\n  domain = "example.test"\n}',
      json_manifest: {},
      resource_counts: { websites: 1, databases: 0, dns_zones: 0, resellers: 0 },
    });
    mockedApi.planIac.mockResolvedValue({
      valid: true,
      dry_run: true,
      format: 'hcl',
      to_add: 1,
      to_change: 0,
      to_destroy: 0,
      summary: 'Dry-run plan validated: 1 resource block(s) parsed cleanly',
      diagnostics: [],
    });
    mockedApi.generateMonthlyReport.mockResolvedValue({
      id: 'rep-1',
      tenant_id: 't-1',
      care_plan_id: null,
      client_name: 'Acme Corp',
      period_month: '2026-12',
      uptime_pct: 99.95,
      backups_completed: 5,
      security_scans_run: 4,
      incidents_resolved: 0,
      sites_count: 2,
      databases_count: 1,
      dns_zones_count: 1,
      summary: 'Monthly report for Acme Corp (2026-12)',
      created_at: '2026-12-10T00:00:00Z',
    });

    render(<IacCareReportsPanel />);

    fireEvent.click(screen.getByRole('button', { name: 'Export HCL' }));
    await waitFor(() => {
      expect(screen.getByText(/fusionpanel_website/)).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole('button', { name: 'Dry-Run Plan' }));
    await waitFor(() => {
      expect(screen.getByText(/Dry-run plan validated/)).toBeInTheDocument();
    });

    fireEvent.change(screen.getByPlaceholderText('Report Client Name'), {
      target: { value: 'Acme Corp' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Generate Monthly Report' }));
    await waitFor(() => {
      expect(mockedApi.generateMonthlyReport).toHaveBeenCalled();
    });
  });
});

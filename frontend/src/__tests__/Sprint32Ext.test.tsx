import React from 'react';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import '@testing-library/jest-dom';
import {
  SiteQuotasLimitsEdgePanel,
  TenantIsolationPanel,
} from '../components/Sprint32Panels';
import { api } from '../api';

jest.mock('../api', () => ({
  api: {
    getSiteDiskQuota: jest.fn(),
    upsertSiteDiskQuota: jest.fn(),
    checkSiteDiskWrite: jest.fn(),
    getSiteBandwidthLimit: jest.fn(),
    upsertSiteBandwidthLimit: jest.fn(),
    checkSiteBandwidthCap: jest.fn(),
    getSiteEdgeOptimization: jest.fn(),
    upsertSiteEdgeOptimization: jest.fn(),
    previewSiteEdgeOptimization: jest.fn(),
    getTenantIsolationProfile: jest.fn(),
    upsertTenantIsolationProfile: jest.fn(),
    verifyIsolationAccess: jest.fn(),
  },
}));

const mockedApi = api as jest.Mocked<typeof api>;

describe('Sprint 32 Panels (Disk Quotas, Bandwidth Shaping, Edge Optimization & AppArmor Isolation)', () => {
  beforeEach(() => {
    jest.clearAllMocks();
  });

  it('configures disk quota, bandwidth limit, edge optimization, and runs write-check/preview', async () => {
    mockedApi.getSiteDiskQuota.mockResolvedValue({ quota: null, rendered: null });
    mockedApi.getSiteBandwidthLimit.mockResolvedValue({ limit: null, rendered: null });
    mockedApi.getSiteEdgeOptimization.mockResolvedValue({ policy: null, rendered: null });

    mockedApi.upsertSiteDiskQuota.mockResolvedValue({
      quota: {
        id: 'q-1',
        tenant_id: 't-1',
        site_id: 'site-1',
        soft_mb: 500,
        hard_mb: 1000,
        inodes_limit: 50000,
        used_mb: 950,
        used_inodes: 100,
        driver: 'xfs_quota',
        grace_period_days: 7,
        mount_point: '/srv/fusionpanel/sites',
        state: 'soft_exceeded',
        created_at: '2026-12-10T00:00:00Z',
        updated_at: '2026-12-10T00:00:00Z',
      },
      rendered: {
        site_id: 'site-1',
        driver: 'xfs_quota',
        command_snippet: "xfs_quota -x -c 'limit bsoft=500m bhard=1000m ...'",
      },
    });
    mockedApi.checkSiteDiskWrite.mockRejectedValue({
      response: {
        status: 507,
        data: {
          errno: 'EDQUOT',
          error: { message: 'EDQUOT: Disk quota hard limit exceeded' },
        },
      },
    });

    mockedApi.upsertSiteBandwidthLimit.mockResolvedValue({
      limit: {
        id: 'bw-1',
        tenant_id: 't-1',
        site_id: 'site-1',
        rate_limit_kbps: 2048,
        burst_kb: 512,
        monthly_cap_gb: 100,
        used_monthly_gb: 20,
        driver: 'nginx_limit_rate',
        enforce_cap: true,
        state: 'active',
        created_at: '2026-12-10T00:00:00Z',
        updated_at: '2026-12-10T00:00:00Z',
      },
      rendered: {
        site_id: 'site-1',
        driver: 'nginx_limit_rate',
        nginx_snippet: 'limit_rate_after 512k;\nlimit_rate 2048k;\n',
        tc_htb_script: 'tc qdisc replace dev eth0 root handle 1: htb default 10\n',
      },
    });
    mockedApi.checkSiteBandwidthCap.mockResolvedValue({
      allowed: true,
      cap_exceeded: false,
      action: 'allow',
      projected_gb: 25,
      remaining_gb: 80,
      limit: {} as any,
      rendered: {} as any,
    });

    mockedApi.upsertSiteEdgeOptimization.mockResolvedValue({
      policy: {
        id: 'edge-1',
        tenant_id: 't-1',
        site_id: 'site-1',
        webp_enabled: true,
        avif_enabled: true,
        brotli_enabled: true,
        quality: 82,
        max_width_px: 1920,
        state: 'active',
        created_at: '2026-12-10T00:00:00Z',
        updated_at: '2026-12-10T00:00:00Z',
      },
      rendered: {
        site_id: 'site-1',
        nginx_snippet: 'brotli on;\n',
      },
    });
    mockedApi.previewSiteEdgeOptimization.mockResolvedValue({
      site_id: 'site-1',
      negotiated_format: 'avif',
      content_type: 'image/avif',
      content_encoding: 'br',
      vary: 'Accept, Accept-Encoding',
      quality: 82,
      max_width_px: 1920,
      estimated_savings_pct: 52,
      accept_header: 'image/avif,image/webp,image/*',
      accept_encoding_header: 'gzip, deflate, br',
    });

    render(
      <SiteQuotasLimitsEdgePanel
        sites={[
          {
            id: 'site-1',
            domain: 'limits.example.test',
            kind: 'static',
            state: 'active',
            created_at: '2026-12-10T00:00:00Z',
          } as any,
        ]}
      />,
    );

    fireEvent.click(screen.getByRole('button', { name: 'Save Disk Quota' }));
    await waitFor(() => {
      expect(screen.getByText(/xfs_quota -x -c/i)).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole('button', { name: 'Run Write Check' }));
    await waitFor(() => {
      expect(screen.getByText(/EDQUOT \(507\)/i)).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole('button', { name: 'Save Bandwidth Limit' }));
    await waitFor(() => {
      expect(screen.getByText(/limit_rate 2048k;/i)).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole('button', { name: 'Check Monthly Cap' }));
    await waitFor(() => {
      expect(screen.getByText(/Remaining: 80 GB/i)).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole('button', { name: 'Save Edge Optimization' }));
    fireEvent.click(screen.getByRole('button', { name: 'Preview Negotiation' }));
    await waitFor(() => {
      expect(screen.getByText(/image\/avif/i)).toBeInTheDocument();
      expect(screen.getByText(/Encoding:/i)).toBeInTheDocument();
    });
  });

  it('saves tenant isolation profile and verifies cross-tenant access denial', async () => {
    mockedApi.getTenantIsolationProfile.mockResolvedValue({ profile: null, rendered: null });
    mockedApi.upsertTenantIsolationProfile.mockResolvedValue({
      profile: {
        id: 'iso-1',
        tenant_id: 't-1',
        unix_user: 'fp_tenant',
        unix_group: 'fp_tenant',
        systemd_slice: 'fp-tenant.slice',
        apparmor_profile: 'fp-tenant',
        chroot_jail: '/srv/fusionpanel/tenants/default',
        no_new_privileges: true,
        private_tmp: true,
        cpu_quota_pct: 100,
        memory_max_mb: 1024,
        tasks_max: 128,
        state: 'enforced',
        created_at: '2026-12-10T00:00:00Z',
        updated_at: '2026-12-10T00:00:00Z',
      },
      rendered: {
        tenant_id: 't-1',
        systemd_slice_unit: '[Slice]\nNoNewPrivileges=yes\n',
        apparmor_profile_text: 'profile fp-tenant flags=(attach_disconnected) {\n',
      },
    });
    mockedApi.verifyIsolationAccess.mockResolvedValue({
      allowed: false,
      decision: 'deny',
      reason: 'AppArmor & chroot_jail denied access outside tenant jail',
      unix_user: 'fp_tenant',
      apparmor_profile: 'fp-tenant',
      chroot_jail: '/srv/fusionpanel/tenants/default',
      target_path: '/srv/fusionpanel/tenants/other/secrets.env',
    });

    render(<TenantIsolationPanel />);

    fireEvent.click(screen.getByRole('button', { name: 'Save Isolation Profile' }));
    await waitFor(() => {
      expect(screen.getByText(/NoNewPrivileges=yes/i)).toBeInTheDocument();
      expect(screen.getByText(/profile fp-tenant/i)).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole('button', { name: 'Verify Access' }));
    await waitFor(() => {
      expect(screen.getByText(/denied access outside tenant jail/i)).toBeInTheDocument();
    });
  });
});

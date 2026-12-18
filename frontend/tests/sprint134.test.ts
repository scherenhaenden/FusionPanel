import { describe, it, expect, beforeEach, vi } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/svelte';
import MockAdapter from 'axios-mock-adapter';
import { apiClient } from '$lib/api/client';
import { setLocale } from '$lib/localization';
import SecurityPage from '../src/routes/security/+page.svelte';

const mock = new MockAdapter(apiClient);

function setupMocks() {
  mock.onGet('/v1/security/rules').reply(200, {
    rules: [
      { id: 'r-1', port: '443', protocol: 'TCP', sourceCidr: '0.0.0.0/0', action: 'Allow', priority: 10 },
    ],
  });
  mock.onGet('/v1/auth/mfa').reply(200, { enabled: true });
  mock.onGet('/v1/security/policies').reply(200, {
    revisions: [
      {
        revision_id: 'rev-1',
        tenant_id: 'ten-1',
        node_id: 'node-1',
        revision_number: 4,
        rules: [],
        state: 'confirmed',
        confirm_deadline: null,
        last_error: null,
        created_at: '2026-12-05T10:00:00Z',
        updated_at: '2026-12-05T10:00:00Z',
      },
    ],
  });
  mock.onGet('/v1/security/rotations').reply(200, {
    rotations: [
      {
        rotation_id: 'rot-1',
        tenant_id: 'ten-1',
        node_id: 'node-1',
        secret_scope: 'service_token',
        target_name: 'webhook-key',
        recovery_point_id: '12345678-0000-0000-0000-000000000000',
        state: 'completed',
        last_error: null,
        created_at: '2026-12-05T10:00:00Z',
        updated_at: '2026-12-05T10:00:00Z',
      },
    ],
  });
  mock.onGet('/v1/security/isolation/profile').reply(200, {
    profile: {
      unix_user: 'fp_tenant',
      unix_group: 'fp_tenant',
      systemd_slice: 'fp-tenant.slice',
      apparmor_profile: 'fp-tenant',
      chroot_jail: '/srv/fusionpanel/tenants/default',
      no_new_privileges: true,
      private_tmp: true,
    },
    rendered: {
      systemd_slice_unit: '[Slice]\nMemoryAccounting=yes',
      apparmor_profile_text: 'profile fp-tenant {}',
    },
  });
  mock.onGet('/v1/audit/hash-chain').reply(200, { entries: [] });
  mock.onGet('/v1/audit/export-config').reply(200, { config: null });
  mock.onGet('/v1/releases/provenance').reply(200, { provenances: [] });
  mock.onGet('/v1/compliance/agpl-bundles').reply(200, { bundles: [] });
}

describe('Sprint 134: Security UI Hierarchy, Form Controls & Theme', () => {
  beforeEach(() => {
    mock.reset();
    vi.restoreAllMocks();
    setLocale('en');
  });

  it('renders summary status cards with live posture data and clear hierarchy', async () => {
    setupMocks();
    const { container } = render(SecurityPage);

    const summary = screen.getByRole('region', { name: 'Security Posture Summary' });
    expect(summary).toBeInTheDocument();

    expect(screen.getByText('Active Policy Revision')).toBeInTheDocument();
    expect(screen.getByText('MFA / Hardening Posture')).toBeInTheDocument();
    expect(screen.getByText('Secret Rotation Status')).toBeInTheDocument();
    expect(screen.getByText('Tenant Isolation')).toBeInTheDocument();

    await waitFor(() => {
      expect(screen.getByText('Revision 4')).toBeInTheDocument();
      expect(screen.getByText('MFA Enforced')).toBeInTheDocument();
      expect(screen.getByText('1 Rotation')).toBeInTheDocument();
      expect(screen.getByText('fp-tenant')).toBeInTheDocument();
    });

    expect(container.querySelectorAll('.fp-card').length).toBeGreaterThanOrEqual(8);
  });

  it('uses modern .fp-input, .fp-select, .fp-btn-primary, .fp-btn-secondary, and dark/black theme classes', async () => {
    setupMocks();
    const { container } = render(SecurityPage);

    await waitFor(() => {
      expect(screen.getByText('Revision 4')).toBeInTheDocument();
    });

    expect(container.querySelectorAll('.fp-input').length).toBeGreaterThan(5);
    expect(container.querySelectorAll('.fp-select').length).toBeGreaterThanOrEqual(2);
    expect(container.querySelectorAll('.fp-btn-primary').length).toBeGreaterThanOrEqual(4);
    expect(container.querySelectorAll('.fp-btn-secondary').length).toBeGreaterThanOrEqual(4);

    // Light + black dark-mode surface classes
    const html = container.innerHTML;
    expect(html).toContain('dark:bg-black');
    expect(html).toContain('dark:bg-[#09090b]');

    // Modal uses .fp-modal-surface and .fp-input/.fp-select
    await fireEvent.click(screen.getByRole('button', { name: 'Add Rule' }));
    expect(container.querySelector('.fp-modal-surface')).toBeInTheDocument();
  });
});

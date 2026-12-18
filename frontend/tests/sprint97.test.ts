import { describe, it, expect, beforeEach, vi } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/svelte';
import MockAdapter from 'axios-mock-adapter';
import { apiClient } from '$lib/api/client';
import { api } from '$lib/api';
import { setLocale } from '$lib/localization';
import SecurityPage from '../src/routes/security/+page.svelte';
import AdministrationPage from '../src/routes/administration/+page.svelte';
import ObservabilityPage from '../src/routes/observability/+page.svelte';

const mock = new MockAdapter(apiClient);

function setupSecurityMocks() {
  mock.onGet('/v1/security/rules').reply(200, {
    rules: [
      { id: 'r-1', port: '443', protocol: 'TCP', sourceCidr: '0.0.0.0/0', action: 'Allow', priority: 10 },
    ],
  });
  mock.onGet('/v1/auth/mfa').reply(200, { enabled: false });
  mock.onGet('/v1/security/policies').reply(200, {
    revisions: [
      {
        revision_id: 'rev-1',
        tenant_id: 'ten-1',
        node_id: 'node-1',
        revision_number: 1,
        rules: [],
        state: 'pending_confirm',
        confirm_deadline: null,
        last_error: null,
        created_at: '2026-12-05T10:00:00Z',
        updated_at: '2026-12-05T10:00:00Z',
      },
    ],
  });
  mock.onGet('/v1/security/rotations').reply(200, { rotations: [] });
  mock.onGet('/v1/security/isolation').reply(200, { profile: null, rendered: null });
  mock.onGet('/v1/audit/hash-chain').reply(200, { entries: [] });
  mock.onGet('/v1/audit/export-config').reply(200, { config: null });
  mock.onGet('/v1/releases/provenance').reply(200, { provenances: [] });
  mock.onGet('/v1/compliance/agpl-bundles').reply(200, { bundles: [] });
}

function setupAdministrationMocks() {
  mock.onGet('/v1/admin/users').reply(200, {
    users: [
      {
        id: 'user-1',
        username: 'admin',
        email: 'admin@example.com',
        status: 'active',
        roles: ['SuperAdmin'],
        created_at: '2026-11-17T16:00:00Z',
      },
    ],
  });
  mock.onGet('/v1/admin/tokens').reply(200, {
    tokens: [
      {
        id: 'tok-1',
        tenant_id: 'tenant-1',
        user_id: 'user-1',
        name: 'ci-reader',
        scopes: ['sites:read'],
        created_at: '2026-11-17T16:00:00Z',
        revoked_at: null,
      },
    ],
  });
  mock.onGet('/v1/audit').reply(200, {
    audit_logs: [
      {
        id: 'aud-1',
        tenant_id: 'tenant-1',
        actor_id: 'user-1',
        action: 'user.create',
        resource_type: 'user',
        resource_id: 'user-1',
        outcome: 'success',
        detail: 'admin (SuperAdmin)',
        created_at: '2026-11-17T16:00:00Z',
      },
    ],
  });
}

function setupObservabilityMocks() {
  mock.onGet('/v1/nodes').reply(200, {
    nodes: [
      { node_id: 'node-1', name: 'primary-node', state: 'online', created_at: '', last_heartbeat: '' },
    ],
  });
  mock.onGet('/v1/containers').reply(200, { containers: [] });
  mock.onGet('/v1/telemetry/history').reply(200, {
    points: [
      {
        bucket_start: 1_700_000_000,
        cpu_usage_percent: 24.5,
        memory_used_kb: 1024,
        memory_available_kb: 3072,
        disk_io_ops: 12,
        samples: 3,
      },
    ],
  });
  mock.onGet('/v1/telemetry/resources').reply(200, {
    resources: [
      {
        scope_kind: 'container',
        scope_id: 'cont-1',
        cpu_millicores: 250,
        memory_bytes: 128 * 1024 * 1024,
        net_rx_bytes: 4096,
        net_tx_bytes: 2048,
        recorded_at: '2026-12-07T10:00:00Z',
      },
    ],
  });
  mock.onGet('/v1/telemetry/checks').reply(200, {
    checks: [
      {
        id: 'chk-1',
        tenant_id: 'ten-1',
        name: 'Web HTTP',
        kind: 'tcp',
        host: '127.0.0.1',
        port: 80,
        interval_seconds: 60,
        timeout_millis: 2000,
        failure_threshold: 2,
        enabled: true,
        status: 'up',
        consecutive_failures: 0,
        last_checked_at: '2026-12-07T10:00:00Z',
        last_latency_ms: 4,
        last_error_code: null,
        recovery_container_id: null,
        recovery_cooldown_secs: 300,
        last_recovery_at: null,
        show_on_status_page: true,
        created_at: '2026-12-07T09:00:00Z',
      },
    ],
  });
  mock.onGet('/v1/telemetry/incidents').reply(200, {
    incidents: [
      {
        id: 'inc-1',
        tenant_id: 'ten-1',
        check_id: 'chk-1',
        check_name: 'Web HTTP',
        state: 'resolved',
        started_at: '2026-12-07T08:00:00Z',
        resolved_at: '2026-12-07T08:05:00Z',
        last_error_code: 'connection_refused',
      },
    ],
  });
  mock.onGet('/v1/telemetry/connectors').reply(200, {
    connectors: [
      {
        id: 'conn-1',
        tenant_id: 'ten-1',
        kind: 'slack',
        name: 'Ops Slack',
        url: 'https://hooks.slack.com/services/T/B/X',
        has_secret: false,
        enabled: true,
        created_at: '2026-12-07T08:00:00Z',
      },
    ],
  });
  mock.onGet('/v1/telemetry/connectors/deliveries').reply(200, {
    deliveries: [
      {
        connector_id: 'conn-1',
        incident_id: 'inc-1',
        event: 'incident.opened',
        status: 'delivered',
        http_status: 200,
        error_code: null,
        created_at: '2026-12-07T08:00:05Z',
      },
    ],
  });
  mock.onGet('/v1/telemetry/diagnostics').reply(200, {
    generated_at: '2026-12-07T10:00:00Z',
    tenant_id: 'ten-1',
    summary: {
      websites_count: 2,
      containers_count: 1,
      checks_count: 1,
      open_incidents: 0,
    },
    checks: [],
    recent_incidents: [],
  });
  mock.onGet('/v1/telemetry/status-page').reply(200, {
    status_page: {
      tenant_id: 'ten-1',
      slug: 'acme-cloud',
      title: 'Acme Status',
      enabled: true,
      updated_at: '2026-12-07T09:00:00Z',
    },
  });
  mock.onGet(/\/v1\/telemetry\/network\/stream/).reply(200, {
    next_seq: 1,
    latest_by_scope: [],
    total_rx_kbps: 0,
    total_tx_kbps: 0,
    total_active_conns: 0,
    samples: [],
  });
  mock.onGet('/v1/telemetry/prometheus/config').reply(200, {
    config: {
      enabled: true,
      scrape_token_configured: false,
      scrape_token_redacted: null,
      cluster: 'default',
      region: 'local',
      env: 'production',
    },
  });
  mock.onGet('/v1/telemetry/otel/config').reply(200, {
    config: {
      endpoint_url: 'https://otel-collector.example.test:4318',
      protocol: 'http/protobuf',
      sample_rate: 1.0,
      enabled: false,
      service_name: 'fusionpanel-control-plane',
      header_count: 0,
    },
  });
  mock.onGet(/\/v1\/telemetry\/otel\/spans/).reply(200, { spans: [] });
}

describe('Sprint 97: Security, Administration, and Observability', () => {
  beforeEach(() => {
    mock.reset();
    vi.restoreAllMocks();
    setLocale('en');
  });

  describe('Security (+page.svelte)', () => {
    it('shows policy revisions, confirm/rollback actions, and clears secret input on rotation', async () => {
      setupSecurityMocks();
      mock.onPost('/v1/security/rotations').reply(202, {
        rotation: {
          rotation_id: 'rot-1',
          tenant_id: 'ten-1',
          node_id: 'node-1',
          secret_scope: 'service_token',
          target_name: 'webhook-key',
          recovery_point_id: '12345678-0000-0000-0000-000000000000',
          state: 'rotating',
          last_error: null,
          created_at: '2026-12-05T10:00:00Z',
          updated_at: '2026-12-05T10:00:00Z',
        },
      });

      render(SecurityPage);
      await waitFor(() => {
        expect(screen.getByText(/Rev #1/i)).toBeInTheDocument();
        expect(screen.getByRole('button', { name: /Confirm Policy/i })).toBeInTheDocument();
        expect(screen.getByText('443')).toBeInTheDocument();
      });

      const nodeInput = screen.getByLabelText('Node ID') as HTMLInputElement;
      const targetInput = screen.getByLabelText('Target Name') as HTMLInputElement;
      const secretInput = screen.getByLabelText('New Secret') as HTMLInputElement;
      await fireEvent.input(nodeInput, { target: { value: 'node-1' } });
      await fireEvent.input(targetInput, { target: { value: 'webhook-key' } });
      await fireEvent.input(secretInput, { target: { value: 'SuperSecretRotation1!' } });
      await fireEvent.click(screen.getByRole('button', { name: /Rotate Secret/i }));

      await waitFor(() => {
        expect(mock.history.post.some((r) => r.url === '/v1/security/rotations')).toBe(true);
      });
      expect(secretInput.value).toBe('');
    });

    it('enrolls and verifies TOTP MFA and validates SSH port warning on Add Rule', async () => {
      setupSecurityMocks();
      mock.onPost('/v1/auth/mfa/enroll').reply(200, {
        secret: 'JBSWY3DPEHPK3PXP',
        otpauth_url: 'otpauth://totp/FusionPanel:user-1?secret=JBSWY3DPEHPK3PXP',
        enabled: false,
      });
      mock.onPost('/v1/auth/mfa/verify').reply(200, { enabled: true });
      mock.onPost('/v1/security/rules').reply(201, {
        rule: { id: 'r-2', port: '22', protocol: 'TCP', sourceCidr: '10.0.0.0/8', action: 'Allow', priority: 50 },
      });

      render(SecurityPage);

      await waitFor(() => {
        expect(screen.getByRole('button', { name: 'Enable MFA' })).toBeInTheDocument();
      });

      await fireEvent.click(screen.getByRole('button', { name: 'Enable MFA' }));
      await waitFor(() => {
        expect(screen.getByText('JBSWY3DPEHPK3PXP')).toBeInTheDocument();
      });

      await fireEvent.input(screen.getByLabelText('TOTP Code'), { target: { value: '123456' } });
      await fireEvent.click(screen.getByRole('button', { name: 'Verify & Enable' }));

      await waitFor(() => {
        expect(screen.getByRole('status')).toHaveTextContent('Two-factor authentication is now enabled.');
      });

      await fireEvent.click(screen.getByRole('button', { name: 'Add Rule' }));
      const portInput = screen.getByLabelText(/Port \(e\.g\., 80, 8000-8080\)/i);
      await fireEvent.input(portInput, { target: { value: '22' } });
      expect(screen.getByText(/Emergency SSH Lockout Risk/i)).toBeInTheDocument();
      await fireEvent.click(screen.getByRole('button', { name: 'Save Rule' }));

      await waitFor(() => {
        expect(mock.history.post.some((r) => r.url === '/v1/security/rules')).toBe(true);
      });
    });
  });

  describe('Administration (+page.svelte)', () => {
    it('renders Operators, API Tokens, and Audit Logs tabs with live data', async () => {
      setupAdministrationMocks();
      render(AdministrationPage);

      await waitFor(() => {
        expect(screen.getByText('admin@example.com')).toBeInTheDocument();
      });
      expect(screen.getByText('Operators')).toBeInTheDocument();
      expect(screen.getByText('API Tokens')).toBeInTheDocument();
      expect(screen.getByText('Audit Logs')).toBeInTheDocument();

      await fireEvent.click(screen.getByText('API Tokens'));
      expect(screen.getByText('ci-reader')).toBeInTheDocument();

      await fireEvent.click(screen.getByText('Audit Logs'));
      expect(screen.getByText('user.create')).toBeInTheDocument();
      expect(screen.queryByText('Invite Operator')).not.toBeInTheDocument();
    });

    it('opens/closes Invite Operator modal, creates API token, and switches to Contracts & GA tabs', async () => {
      setupAdministrationMocks();
      mock.onPost('/v1/admin/tokens').reply(201, {
        token: 'fp_tok_secret123',
        record: {
          id: 'tok-2',
          tenant_id: 'tenant-1',
          user_id: 'user-1',
          name: 'deploy-key',
          scopes: ['sites:read'],
          created_at: '2026-11-17T16:00:00Z',
          revoked_at: null,
        },
      });
      mock.onGet('/v1/contracts/sdks').reply(200, { contract_version: '3.1.0', sdks: [] });
      mock.onGet('/v1/terraform/state').reply(200, { resources: [] });
      mock.onGet('/v1/ga/status').reply(200, {
        ready_for_signoff: false,
        latest_signoff: null,
        latest_soak_benchmark: null,
        latest_dr_drill: null,
        latest_security_sweep: null,
        readiness_audit: {
          closed_features: 162,
          total_features: 162,
          closure_pct: 100,
          domains: [],
        },
      });

      render(AdministrationPage);

      await waitFor(() => {
        expect(screen.getByText('Invite Operator')).toBeInTheDocument();
      });

      await fireEvent.click(screen.getByText('Invite Operator'));
      expect(screen.getByText('Email Address')).toBeInTheDocument();
      expect(screen.getByRole('button', { name: 'Send Invite' })).toBeInTheDocument();
      await fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));

      await fireEvent.click(screen.getByText('API Tokens'));
      await fireEvent.input(screen.getByLabelText('Token Name'), { target: { value: 'deploy-key' } });
      await fireEvent.click(screen.getByRole('button', { name: 'Create API Token' }));

      await waitFor(() => {
        expect(screen.getByRole('status')).toHaveTextContent('fp_tok_secret123');
      });

      await fireEvent.click(screen.getByText('Contracts, SDKs & Terraform'));
      await waitFor(() => {
        expect(screen.getByText(/OpenAPI 3\.1\.0 Contract & Drift Check/i)).toBeInTheDocument();
      });

      await fireEvent.click(screen.getByText('Enterprise GA 1.0.0'));
      await waitFor(() => {
        expect(screen.getByText(/Enterprise GA 1\.0\.0 Qualification/i)).toBeInTheDocument();
      });
    });
  });

  describe('Observability (+page.svelte)', () => {
    it('renders observability telemetry, checks, incidents, connectors, and runs a check', async () => {
      setupObservabilityMocks();
      vi.spyOn(api, 'runNetworkCheck').mockResolvedValue({
        check: {} as never,
        success: true,
        latency_ms: 3,
        recovery_triggered: false,
      });

      render(ObservabilityPage);

      await waitFor(() => {
        expect(screen.getByText('Observability & Status')).toBeInTheDocument();
        expect(screen.getByText('Ops Slack')).toBeInTheDocument();
        expect(screen.getByText('Open /status/acme-cloud')).toBeInTheDocument();
      });

      await waitFor(() => {
        expect(screen.getByText(/CPU 24\.5%/)).toBeInTheDocument();
        expect(screen.getByText('cont-1')).toBeInTheDocument();
      });

      await fireEvent.click(screen.getByRole('button', { name: 'Run Now' }));
      await waitFor(() => {
        expect(api.runNetworkCheck).toHaveBeenCalledWith('chk-1');
        expect(screen.getByText(/Check probed: UP \(3 ms\)/)).toBeInTheDocument();
      });
    });

    it('creates a check, connector, and updates status page config', async () => {
      setupObservabilityMocks();
      const createCheckSpy = vi.spyOn(api, 'createNetworkCheck').mockResolvedValue({} as never);
      const createConnectorSpy = vi.spyOn(api, 'createConnector').mockResolvedValue({} as never);
      const updateStatusSpy = vi.spyOn(api, 'updateStatusPageConfig').mockResolvedValue({
        tenant_id: 'ten-1',
        slug: 'my-status',
        title: 'My Status',
        enabled: true,
        updated_at: '2026-12-07T10:00:00Z',
      });

      render(ObservabilityPage);

      await waitFor(() => expect(screen.getByText('Network Checks')).toBeInTheDocument());

      await fireEvent.input(screen.getByPlaceholderText('API TCP'), { target: { value: 'Redis TCP' } });
      await fireEvent.click(screen.getByRole('button', { name: 'Add Check' }));
      await waitFor(() => {
        expect(createCheckSpy).toHaveBeenCalledWith(
          expect.objectContaining({ name: 'Redis TCP', kind: 'tcp', host: '127.0.0.1', port: 80 }),
        );
      });

      await fireEvent.input(screen.getByPlaceholderText('Ops Slack'), { target: { value: 'PagerDuty Ops' } });
      await fireEvent.input(screen.getByPlaceholderText('https://hooks.slack.com/...'), {
        target: { value: 'https://events.pagerduty.com/v2/enqueue' },
      });
      await fireEvent.click(screen.getByRole('button', { name: 'Add Connector' }));
      await waitFor(() => {
        expect(createConnectorSpy).toHaveBeenCalledWith(
          expect.objectContaining({
            name: 'PagerDuty Ops',
            url: 'https://events.pagerduty.com/v2/enqueue',
          }),
        );
      });

      await fireEvent.click(screen.getByRole('button', { name: 'Save Status Page' }));
      await waitFor(() => {
        expect(updateStatusSpy).toHaveBeenCalled();
      });
    });
  });
});

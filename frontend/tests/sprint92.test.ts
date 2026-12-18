import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest';
import { render, screen, fireEvent, waitFor, within } from '@testing-library/svelte';
import { writable } from 'svelte/store';
import { goto } from '$app/navigation';
import { page } from '$app/stores';
import { api } from '$lib/api';
import * as pluginExtensionsApi from '$lib/api/pluginExtensions';
import { SessionManager } from '$lib/auth/session';
import { resetBrand } from '$lib/branding';
import { setLocale } from '$lib/localization';
import type {
  AlertDeliveryRecord,
  AlertRuleRecord,
  AlertStateRecord,
  HealthResponse,
  JobRecord,
  NodeMetricSample,
  NodeRecord,
} from '$lib/types';
import LoginPage from '../src/routes/login/+page.svelte';
import DashboardPage from '../src/routes/+page.svelte';
import StatusPage from '../src/routes/status/[slug]/+page.svelte';

vi.mock('$app/stores', async () => {
  const { writable: svelteWritable } = await import('svelte/store');
  return {
    page: svelteWritable({
      url: new URL('http://localhost/'),
      params: {},
      route: { id: '/' },
      status: 200,
      error: null,
      data: {},
      form: null,
    }),
  };
});

const setPageParams = (params: Record<string, string>, pathname = '/') => {
  (page as unknown as ReturnType<typeof writable>).set({
    url: new URL(`http://localhost${pathname}`),
    params,
    route: { id: pathname },
    status: 200,
    error: null,
    data: {},
    form: null,
  });
};

const now = new Date().toISOString();

const node: NodeRecord = {
  node_id: 'node-1',
  name: 'edge-1',
  state: 'online',
  created_at: now,
  last_heartbeat: now,
};

const sample: NodeMetricSample = {
  node_id: node.node_id,
  cpu_usage_percent: 92,
  memory_used_kb: 4096,
  memory_available_kb: 4096,
  disk_io_ops: 42,
  recorded_at: now,
};

const rule: AlertRuleRecord = {
  id: 'rule-1',
  name: 'High CPU',
  metric: 'cpu_usage_percent',
  operator: 'above',
  threshold: 85,
  severity: 'critical',
  webhook_url: 'https://alerts.example.test/hook',
  enabled: true,
  has_secret: true,
  created_at: now,
  updated_at: now,
};

const activeAlert: AlertStateRecord = {
  rule_id: rule.id,
  node_id: node.node_id,
  active: true,
  last_value: 92,
  started_at: now,
  resolved_at: null,
  updated_at: now,
};

const delivery: AlertDeliveryRecord = {
  id: 'delivery-1',
  rule_id: rule.id,
  node_id: node.node_id,
  event: 'triggered',
  status: 'delivered',
  attempt_count: 1,
  http_status: 204,
  last_error: null,
  created_at: now,
  updated_at: now,
};

const health: HealthResponse = { status: 'ok', service: 'fusionpanel-api', version: '0.11.0-dev.1' };
const job: JobRecord = {
  id: 'job-1',
  kind: 'agent_operation',
  payload: {},
  state: 'running',
  worker_id: node.node_id,
  error_text: null,
  created_at: now,
  updated_at: now,
};

const mockDashboardData = (options?: {
  nodes?: NodeRecord[];
  samples?: NodeMetricSample[];
  rules?: AlertRuleRecord[];
  active?: AlertStateRecord[];
  deliveries?: AlertDeliveryRecord[];
}) => {
  vi.spyOn(pluginExtensionsApi, 'getPluginExtensions').mockResolvedValue([]);
  vi.spyOn(api, 'getHealth').mockResolvedValue(health);
  vi.spyOn(api, 'getCapabilities').mockResolvedValue({ capabilities: ['nodes', 'observability'] });
  vi.spyOn(api, 'getNodes').mockResolvedValue(options?.nodes ?? [node]);
  vi.spyOn(api, 'getJobs').mockResolvedValue([job]);
  vi.spyOn(api, 'getLatestMetrics').mockResolvedValue(options?.samples ?? [sample]);
  vi.spyOn(api, 'getNodeMetrics').mockResolvedValue(options?.samples ?? [sample]);
  vi.spyOn(api, 'getActiveAlerts').mockResolvedValue(options?.active ?? []);
  vi.spyOn(api, 'getAlertRules').mockResolvedValue(options?.rules ?? []);
  vi.spyOn(api, 'getAlertDeliveries').mockResolvedValue(options?.deliveries ?? []);
  vi.spyOn(api, 'deleteAlertRule').mockResolvedValue(undefined);
};

describe('Login route (+page.svelte)', () => {
  beforeEach(() => {
    localStorage.clear();
    SessionManager.clear();
    setLocale('en');
    resetBrand();
    vi.restoreAllMocks();
    vi.mocked(goto).mockClear();
  });

  it('submits credentials, marks session authenticated, and navigates to /', async () => {
    const loginSpy = vi.spyOn(api, 'login').mockResolvedValue(undefined);

    render(LoginPage);

    expect(screen.getByText('Sign in to your account')).toBeInTheDocument();
    expect(screen.getByText('FusionPanel')).toBeInTheDocument();

    await fireEvent.input(screen.getByLabelText('Username'), { target: { value: 'admin' } });
    await fireEvent.input(screen.getByLabelText('Password'), { target: { value: 'secret123' } });
    await fireEvent.submit(screen.getByRole('button', { name: 'Sign in' }).closest('form')!);

    await waitFor(() => {
      expect(loginSpy).toHaveBeenCalledWith({ username: 'admin', password: 'secret123' });
      expect(SessionManager.isAuthenticated()).toBe(true);
      expect(goto).toHaveBeenCalledWith('/');
    });
  });

  it('displays API error message on failed login', async () => {
    vi.spyOn(api, 'login').mockRejectedValue({
      response: { data: { error: { message: 'Invalid username or password' } } },
    });

    render(LoginPage);

    await fireEvent.input(screen.getByLabelText('Username'), { target: { value: 'admin' } });
    await fireEvent.input(screen.getByLabelText('Password'), { target: { value: 'wrong' } });
    await fireEvent.submit(screen.getByRole('button', { name: 'Sign in' }).closest('form')!);

    expect(await screen.findByRole('alert')).toHaveTextContent('Invalid username or password');
    expect(SessionManager.isAuthenticated()).toBe(false);
    expect(goto).not.toHaveBeenCalled();
  });
});

describe('Dashboard route (+page.svelte)', () => {
  beforeEach(() => {
    localStorage.clear();
    setLocale('en');
    vi.restoreAllMocks();
    mockDashboardData();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it('shows current telemetry, CPU history, and node/job health', async () => {
    mockDashboardData({ rules: [rule], active: [activeAlert], deliveries: [delivery] });

    render(DashboardPage);

    expect(await screen.findByText('92.0%')).toBeInTheDocument();
    expect(screen.getByText('Fresh')).toBeInTheDocument();
    expect(screen.getByText('50.0% (4 MiB / 8 MiB)')).toBeInTheDocument();
    expect(screen.getByText('42')).toBeInTheDocument();
    expect(screen.getByRole('img', { name: 'CPU history for edge-1' })).toBeInTheDocument();
    expect(screen.getByText('1 active alert')).toBeInTheDocument();
    expect(screen.getByText('Jobs running')).toBeInTheDocument();
    expect(screen.getAllByText('High CPU').length).toBeGreaterThan(0);
    expect(screen.getByText('0.11.0-dev.1')).toBeInTheDocument();
    expect(screen.getByText('nodes, observability')).toBeInTheDocument();
  });

  it('labels stale telemetry and nodes waiting for their first sample', async () => {
    const staleSample = { ...sample, recorded_at: new Date(Date.now() - 120_000).toISOString() };
    const secondNode = { ...node, node_id: 'node-2', name: 'edge-2', state: 'offline' as const };
    mockDashboardData({ nodes: [node, secondNode], samples: [staleSample] });

    render(DashboardPage);

    expect(await screen.findByText('Stale')).toBeInTheDocument();
    const secondNodeRow = screen.getByRole('row', { name: /edge-2/ });
    expect(within(secondNodeRow).getByText('Waiting for first sample')).toBeInTheDocument();
    expect(within(secondNodeRow).getByText('offline')).toBeInTheDocument();
  });

  it('switches node history when selecting a different node', async () => {
    const secondNode = { ...node, node_id: 'node-2', name: 'edge-2', state: 'online' as const };
    const secondSample = { ...sample, node_id: 'node-2', cpu_usage_percent: 33.5 };
    mockDashboardData({ nodes: [node, secondNode], samples: [sample, secondSample] });
    const getNodeMetricsSpy = vi.spyOn(api, 'getNodeMetrics').mockResolvedValue([sample]);

    render(DashboardPage);

    const select = (await screen.findByLabelText('Node history')) as HTMLSelectElement;
    getNodeMetricsSpy.mockResolvedValueOnce([secondSample]);
    await fireEvent.change(select, { target: { value: 'node-2' } });

    await waitFor(() => {
      expect(getNodeMetricsSpy).toHaveBeenCalledWith('node-2');
      expect(screen.getByRole('img', { name: 'CPU history for edge-2' })).toBeInTheDocument();
    });
  });

  it('creates an alert rule and clears the signing secret from the form', async () => {
    const signingSecret = 'unit-test-webhook-secret-with-32-bytes';
    const createSpy = vi.spyOn(api, 'createAlertRule').mockResolvedValue(rule);
    vi.spyOn(api, 'getAlertRules').mockResolvedValueOnce([]).mockResolvedValue([rule]);

    render(DashboardPage);

    await fireEvent.input(await screen.findByLabelText('Name'), { target: { value: 'High CPU' } });
    await fireEvent.input(screen.getByLabelText('Webhook URL'), { target: { value: rule.webhook_url } });
    await fireEvent.input(screen.getByLabelText(/Signing secret/), { target: { value: signingSecret } });
    await fireEvent.submit(screen.getByRole('button', { name: 'Create alert rule' }).closest('form')!);

    await waitFor(() => {
      expect(createSpy).toHaveBeenCalledWith({
        name: 'High CPU',
        metric: 'cpu_usage_percent',
        operator: 'above',
        threshold: 85,
        severity: 'warning',
        webhook_url: rule.webhook_url,
        webhook_secret: signingSecret,
        enabled: true,
      });
    });

    expect(await screen.findByRole('status')).toHaveTextContent('stored encrypted');
    expect(screen.getByLabelText(/Signing secret/)).toHaveValue('');
    expect(screen.queryByText(signingSecret)).not.toBeInTheDocument();
  });

  it('deletes an alert rule from the operator list', async () => {
    mockDashboardData({ rules: [rule], active: [activeAlert], deliveries: [delivery] });
    const deleteSpy = vi.spyOn(api, 'deleteAlertRule').mockResolvedValue(undefined);

    render(DashboardPage);

    const deleteButton = await screen.findByRole('button', { name: 'Delete' });
    await fireEvent.click(deleteButton);

    await waitFor(() => {
      expect(deleteSpy).toHaveBeenCalledWith(rule.id);
    });
    expect(screen.queryByText('High CPU')).not.toBeInTheDocument();
    expect(screen.getByText('Alert rule deleted.')).toBeInTheDocument();
  });

  it('shows a clear authorization error and keeps telemetry unavailable', async () => {
    vi.spyOn(api, 'getLatestMetrics').mockRejectedValue({
      response: { status: 403, data: { error: { message: 'Operator role required' } } },
    });

    render(DashboardPage);

    expect(await screen.findByRole('alert')).toHaveTextContent('Operator role required');
    expect(screen.getByText('No nodes registered yet.')).toBeInTheDocument();
  });
});

describe('StatusPage route (status/[slug]/+page.svelte)', () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    setPageParams({ slug: 'acme-cloud' }, '/status/acme-cloud');
  });

  it('renders public status page for a valid slug', async () => {
    const statusSpy = vi.spyOn(api, 'getPublicStatusPage').mockResolvedValue({
      title: 'Acme Status',
      overall: 'operational',
      components: [
        { name: 'API Gateway', status: 'up', last_checked_at: '2026-12-07T10:00:00Z' },
        { name: 'Mail Relay', status: 'down', last_checked_at: '2026-12-07T10:00:00Z' },
      ],
      incidents: [
        {
          component: 'Mail Relay',
          state: 'investigating',
          started_at: '2026-12-07T09:30:00Z',
          resolved_at: null,
        },
      ],
    });

    render(StatusPage);

    await waitFor(() => {
      expect(statusSpy).toHaveBeenCalledWith('acme-cloud');
      expect(screen.getByText('Acme Status')).toBeInTheDocument();
      expect(screen.getByText('All Systems Operational')).toBeInTheDocument();
      expect(screen.getByText('API Gateway')).toBeInTheDocument();
      expect(screen.getByText('up')).toBeInTheDocument();
      expect(screen.getByText('down')).toBeInTheDocument();
      expect(screen.getByText('investigating')).toBeInTheDocument();
    });
  });

  it('renders major_outage banner when service disruption is reported', async () => {
    vi.spyOn(api, 'getPublicStatusPage').mockResolvedValue({
      title: 'Outage Status',
      overall: 'major_outage',
      components: [],
      incidents: [],
    });

    render(StatusPage);

    await waitFor(() => {
      expect(screen.getByText('Service Disruption Detected')).toBeInTheDocument();
      expect(screen.getByText('No public components listed.')).toBeInTheDocument();
      expect(screen.getByText('No recent incidents.')).toBeInTheDocument();
    });
  });

  it('renders unavailable message when public status page fails', async () => {
    setPageParams({ slug: 'missing' }, '/status/missing');
    vi.spyOn(api, 'getPublicStatusPage').mockRejectedValue(new Error('Not found'));

    render(StatusPage);

    await waitFor(() => {
      expect(screen.getByText('Status Unavailable')).toBeInTheDocument();
      expect(screen.getByText('Status page not found or disabled.')).toBeInTheDocument();
    });
  });
});

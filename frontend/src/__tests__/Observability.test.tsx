import React from 'react';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import '@testing-library/jest-dom';
import { MemoryRouter, Route, Routes } from 'react-router-dom';
import ObservabilityView from '../views/Observability';
import StatusPageView from '../views/StatusPage';
import { api } from '../api';

jest.mock('../api', () => ({
  api: {
    getNodes: jest.fn(),
    getContainers: jest.fn(),
    getTelemetryHistory: jest.fn(),
    getResourceBreakdown: jest.fn(),
    getResourceHistory: jest.fn(),
    listNetworkChecks: jest.fn(),
    createNetworkCheck: jest.fn(),
    deleteNetworkCheck: jest.fn(),
    runNetworkCheck: jest.fn(),
    listTelemetryIncidents: jest.fn(),
    listConnectors: jest.fn(),
    createConnector: jest.fn(),
    deleteConnector: jest.fn(),
    listConnectorDeliveries: jest.fn(),
    getDiagnosticsBundle: jest.fn(),
    getStatusPageConfig: jest.fn(),
    updateStatusPageConfig: jest.fn(),
    getPublicStatusPage: jest.fn(),
  },
}));

const mockedApi = api as jest.Mocked<typeof api>;

describe('ObservabilityView & StatusPageView', () => {
  beforeEach(() => {
    jest.clearAllMocks();
    mockedApi.getNodes.mockResolvedValue([
      { node_id: 'node-1', name: 'primary-node', state: 'online', created_at: '', last_heartbeat: '' },
    ]);
    mockedApi.getContainers.mockResolvedValue([]);
    mockedApi.getTelemetryHistory.mockResolvedValue([
      {
        bucket_start: 1_700_000_000,
        cpu_usage_percent: 24.5,
        memory_used_kb: 1024,
        memory_available_kb: 3072,
        disk_io_ops: 12,
        samples: 3,
      },
    ]);
    mockedApi.getResourceBreakdown.mockResolvedValue([
      {
        scope_kind: 'container',
        scope_id: 'cont-1',
        cpu_millicores: 250,
        memory_bytes: 128 * 1024 * 1024,
        net_rx_bytes: 4096,
        net_tx_bytes: 2048,
        recorded_at: '2026-12-07T10:00:00Z',
      },
    ]);
    mockedApi.getResourceHistory.mockResolvedValue([]);
    mockedApi.listNetworkChecks.mockResolvedValue([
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
    ]);
    mockedApi.listTelemetryIncidents.mockResolvedValue([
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
    ]);
    mockedApi.listConnectors.mockResolvedValue([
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
    ]);
    mockedApi.listConnectorDeliveries.mockResolvedValue([
      {
        connector_id: 'conn-1',
        incident_id: 'inc-1',
        event: 'incident.opened',
        status: 'delivered',
        http_status: 200,
        error_code: null,
        created_at: '2026-12-07T08:00:05Z',
      },
    ]);
    mockedApi.getDiagnosticsBundle.mockResolvedValue({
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
    mockedApi.getStatusPageConfig.mockResolvedValue({
      tenant_id: 'ten-1',
      slug: 'acme-cloud',
      title: 'Acme Status',
      enabled: true,
      updated_at: '2026-12-07T09:00:00Z',
    });
  });

  it('renders observability telemetry, checks, incidents, connectors, and runs a check', async () => {
    mockedApi.runNetworkCheck.mockResolvedValue({
      check: null,
      success: true,
      latency_ms: 3,
      recovery_triggered: false,
    });

    render(
      <MemoryRouter>
        <ObservabilityView />
      </MemoryRouter>,
    );

    await waitFor(() => {
      expect(screen.getByText('Observability & Status')).toBeInTheDocument();
      expect(screen.getByText('Ops Slack')).toBeInTheDocument();
      expect(screen.getByText('Open /status/acme-cloud')).toBeInTheDocument();
    });

    await waitFor(() => {
      expect(screen.getByText(/CPU 24\.5%/)).toBeInTheDocument();
      expect(screen.getByText('cont-1')).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole('button', { name: 'Run Now' }));
    await waitFor(() => {
      expect(mockedApi.runNetworkCheck).toHaveBeenCalledWith('chk-1');
      expect(screen.getByText(/Check probed: UP \(3 ms\)/)).toBeInTheDocument();
    });
  });

  it('creates a check, connector, and updates status page config', async () => {
    mockedApi.createNetworkCheck.mockResolvedValue({} as any);
    mockedApi.createConnector.mockResolvedValue({} as any);
    mockedApi.updateStatusPageConfig.mockResolvedValue({
      tenant_id: 'ten-1',
      slug: 'my-status',
      title: 'My Status',
      enabled: true,
      updated_at: '2026-12-07T10:00:00Z',
    });

    render(
      <MemoryRouter>
        <ObservabilityView />
      </MemoryRouter>,
    );

    await waitFor(() => expect(screen.getByText('Network Checks')).toBeInTheDocument());

    fireEvent.change(screen.getByPlaceholderText('API TCP'), { target: { value: 'Redis TCP' } });
    fireEvent.click(screen.getByRole('button', { name: 'Add Check' }));
    await waitFor(() => {
      expect(mockedApi.createNetworkCheck).toHaveBeenCalledWith(
        expect.objectContaining({ name: 'Redis TCP', kind: 'tcp', host: '127.0.0.1', port: 80 }),
      );
    });

    fireEvent.change(screen.getByPlaceholderText('Ops Slack'), { target: { value: 'PagerDuty Ops' } });
    fireEvent.change(screen.getByPlaceholderText('https://hooks.slack.com/...'), {
      target: { value: 'https://events.pagerduty.com/v2/enqueue' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Add Connector' }));
    await waitFor(() => {
      expect(mockedApi.createConnector).toHaveBeenCalledWith(
        expect.objectContaining({
          name: 'PagerDuty Ops',
          url: 'https://events.pagerduty.com/v2/enqueue',
        }),
      );
    });

    fireEvent.click(screen.getByRole('button', { name: 'Save Status Page' }));
    await waitFor(() => {
      expect(mockedApi.updateStatusPageConfig).toHaveBeenCalled();
    });
  });

  it('renders public status page for a valid slug', async () => {
    mockedApi.getPublicStatusPage.mockResolvedValue({
      title: 'Acme Status',
      overall: 'operational',
      components: [{ name: 'API Gateway', status: 'up', last_checked_at: '2026-12-07T10:00:00Z' }],
      incidents: [],
    });

    render(
      <MemoryRouter initialEntries={['/status/acme-cloud']}>
        <Routes>
          <Route path="/status/:slug" element={<StatusPageView />} />
        </Routes>
      </MemoryRouter>,
    );

    await waitFor(() => {
      expect(screen.getByText('Acme Status')).toBeInTheDocument();
      expect(screen.getByText('All Systems Operational')).toBeInTheDocument();
      expect(screen.getByText('API Gateway')).toBeInTheDocument();
    });
  });

  it('renders unavailable message when public status page fails', async () => {
    mockedApi.getPublicStatusPage.mockRejectedValue(new Error('Not found'));

    render(
      <MemoryRouter initialEntries={['/status/missing']}>
        <Routes>
          <Route path="/status/:slug" element={<StatusPageView />} />
        </Routes>
      </MemoryRouter>,
    );

    await waitFor(() => {
      expect(screen.getByText('Status Unavailable')).toBeInTheDocument();
    });
  });
});

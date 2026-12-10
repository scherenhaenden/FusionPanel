import React from 'react';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import '@testing-library/jest-dom';
import { Sprint38ObservabilityPanels } from '../components/Sprint38Panels';
import { api } from '../api';

jest.mock('../api', () => ({
  api: {
    streamNetworkTraffic: jest.fn(),
    ingestNetworkTraffic: jest.fn(),
    getPrometheusFederationConfig: jest.fn(),
    updatePrometheusFederationConfig: jest.fn(),
    getOtelConfig: jest.fn(),
    updateOtelConfig: jest.fn(),
    listOtelSpans: jest.fn(),
    propagateOtelJob: jest.fn(),
  },
}));

const mockedApi = api as jest.Mocked<typeof api>;

describe('Sprint 38 Panels (OTel OTLP, Prometheus Federation & Live Network Telemetry)', () => {
  beforeEach(() => {
    jest.clearAllMocks();
  });

  it('streams & ingests network traffic, saves Prometheus federation config, and propagates OTel traceparent', async () => {
    mockedApi.streamNetworkTraffic.mockResolvedValue({
      samples: [
        {
          seq: 1,
          sample_id: 's-1',
          scope_kind: 'interface',
          scope_name: 'eth0',
          node_id: null,
          rx_bytes: 102400,
          tx_bytes: 51200,
          rx_kbps: 125.5,
          tx_kbps: 64.2,
          active_conns: 14,
          ts_unix: 1700000001,
          recorded_at: '2026-12-10T00:00:01Z',
        },
      ],
      next_seq: 1,
      latest_by_scope: [
        {
          seq: 1,
          sample_id: 's-1',
          scope_kind: 'interface',
          scope_name: 'eth0',
          node_id: null,
          rx_bytes: 102400,
          tx_bytes: 51200,
          rx_kbps: 125.5,
          tx_kbps: 64.2,
          active_conns: 14,
          ts_unix: 1700000001,
          recorded_at: '2026-12-10T00:00:01Z',
        },
      ],
      total_rx_kbps: 125.5,
      total_tx_kbps: 64.2,
      total_active_conns: 14,
    });

    mockedApi.ingestNetworkTraffic.mockResolvedValue({
      seq: 2,
      sample_id: 's-2',
      scope_kind: 'interface',
      scope_name: 'eth0',
      node_id: null,
      rx_bytes: 128000,
      tx_bytes: 65740,
      rx_kbps: 125.5,
      tx_kbps: 64.2,
      active_conns: 14,
      ts_unix: 1700000002,
      recorded_at: '2026-12-10T00:00:02Z',
    });

    mockedApi.getPrometheusFederationConfig.mockResolvedValue({
      enabled: false,
      scrape_token_configured: false,
      scrape_token_redacted: null,
      cluster: 'default',
      region: 'local',
      env: 'production',
      extra_labels: {},
      updated_at: '',
    });

    mockedApi.updatePrometheusFederationConfig.mockResolvedValue({
      enabled: true,
      scrape_token_configured: true,
      scrape_token_redacted: '***redacted***',
      cluster: 'eu-west-1',
      region: 'fra',
      env: 'prod',
      extra_labels: {},
      updated_at: '2026-12-10T00:00:00Z',
    });

    mockedApi.getOtelConfig.mockResolvedValue({
      endpoint_url: 'https://otel-collector.example.test:4318',
      protocol: 'http/protobuf',
      sample_rate: 1.0,
      enabled: false,
      service_name: 'fusionpanel-control-plane',
      headers_redacted: {},
      header_count: 0,
      updated_at: '',
    });

    mockedApi.updateOtelConfig.mockResolvedValue({
      endpoint_url: 'https://otel-collector.example.test:4318',
      protocol: 'http/protobuf',
      sample_rate: 1.0,
      enabled: true,
      service_name: 'fusionpanel-control-plane',
      headers_redacted: { Authorization: '***redacted***' },
      header_count: 1,
      updated_at: '2026-12-10T00:00:00Z',
    });

    mockedApi.listOtelSpans.mockResolvedValue([]);
    mockedApi.propagateOtelJob.mockResolvedValue({
      job_id: 'job-1',
      incoming_traceparent: '00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01',
      propagated_traceparent: '00-4bf92f3577b34da6a3ce929d0e0e4736-1111222233334444-01',
      api_span: {
        id: 'sp-1',
        trace_id: '4bf92f3577b34da6a3ce929d0e0e4736',
        span_id: 'aaaabbbbccccdddd',
        parent_span_id: '00f067aa0ba902b7',
        traceparent: '00-4bf92f3577b34da6a3ce929d0e0e4736-aaaabbbbccccdddd-01',
        operation_name: 'api.dispatch.nginx.reload',
        service_name: 'fusionpanel-control-plane',
        kind: 'server',
        status_code: 'OK',
        duration_ms: 4,
        job_id: 'job-1',
        attributes: {},
        started_at: '2026-12-10T00:00:00Z',
      },
      agent_span: {
        id: 'sp-2',
        trace_id: '4bf92f3577b34da6a3ce929d0e0e4736',
        span_id: '1111222233334444',
        parent_span_id: 'aaaabbbbccccdddd',
        traceparent: '00-4bf92f3577b34da6a3ce929d0e0e4736-1111222233334444-01',
        operation_name: 'agent.exec.nginx.reload',
        service_name: 'fusionpanel-agent',
        kind: 'consumer',
        status_code: 'OK',
        duration_ms: 12,
        job_id: 'job-1',
        attributes: {},
        started_at: '2026-12-10T00:00:00Z',
      },
    });

    render(<Sprint38ObservabilityPanels />);

    await waitFor(() => {
      expect(screen.getByText('eth0')).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole('button', { name: /Ingest Sample/i }));
    await waitFor(() => {
      expect(mockedApi.ingestNetworkTraffic).toHaveBeenCalled();
    });

    fireEvent.change(screen.getByLabelText('Prometheus Cluster'), { target: { value: 'eu-west-1' } });
    fireEvent.change(screen.getByLabelText('Prometheus Scrape Token'), {
      target: { value: 'my-secret-token' },
    });
    fireEvent.click(screen.getByRole('button', { name: /Save Federation Config/i }));
    await waitFor(() => {
      expect(mockedApi.updatePrometheusFederationConfig).toHaveBeenCalledWith(
        expect.objectContaining({
          cluster: 'eu-west-1',
          scrape_token: 'my-secret-token',
        }),
      );
    });

    fireEvent.click(screen.getByRole('button', { name: /Save OTLP Config/i }));
    await waitFor(() => {
      expect(mockedApi.updateOtelConfig).toHaveBeenCalled();
    });

    fireEvent.click(screen.getByRole('button', { name: /Propagate Trace to Job/i }));
    await waitFor(() => {
      expect(mockedApi.propagateOtelJob).toHaveBeenCalled();
    });
  });
});

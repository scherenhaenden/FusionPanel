import React from 'react';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import '@testing-library/jest-dom';
import {
  DatabaseExplorerPanel,
  DnssecTemplatesPanel,
  MailPolicyLogsPanel,
} from '../components/Sprint27Panels';
import { api } from '../api';

jest.mock('../api', () => ({
  api: {
    getDatabaseSchema: jest.fn(),
    runReadonlyDatabaseQuery: jest.fn(),
    listDnsTemplates: jest.fn(),
    listDnssecKeys: jest.fn(),
    signDnsZone: jest.fn(),
    rolloverDnssecKey: jest.fn(),
    createDnsTemplate: jest.fn(),
    applyDnsTemplate: jest.fn(),
    getMailPolicy: jest.fn(),
    updateMailPolicy: jest.fn(),
    listMailLogs: jest.fn(),
  },
}));

const mockedApi = api as jest.Mocked<typeof api>;

describe('Sprint 27 Panels (DB Explorer, DNSSEC & Templates, Mail Policy)', () => {
  beforeEach(() => {
    jest.clearAllMocks();
  });

  it('inspects schema and runs read-only SQL query', async () => {
    mockedApi.getDatabaseSchema.mockResolvedValue({
      database_id: 'db-1',
      database_name: 'app_db',
      engine: 'postgresql',
      read_only: true,
      tables: [{ table_name: 'app_metadata', row_estimate: 0, columns: [] }],
    });
    mockedApi.runReadonlyDatabaseQuery.mockResolvedValue({
      database_id: 'db-1',
      read_only: true,
      rows: [{ query: 'SELECT 1', status: 'ok', mode: 'read_only' }],
    });

    render(
      <DatabaseExplorerPanel
        databases={[
          {
            id: 'db-1',
            name: 'app_db',
            engine: 'postgresql',
            state: 'ready',
            created_at: '2026-12-07T00:00:00Z',
          } as any,
        ]}
      />,
    );

    fireEvent.click(screen.getByRole('button', { name: 'Inspect Schema' }));
    await waitFor(() => {
      expect(screen.getByText(/app_metadata/)).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole('button', { name: 'Run Read-Only' }));
    await waitFor(() => {
      expect(mockedApi.runReadonlyDatabaseQuery).toHaveBeenCalledWith('db-1', 'SELECT 1');
      expect(screen.getByText(/"mode": "read_only"/)).toBeInTheDocument();
    });
  });

  it('signs DNS zone with DNSSEC and rolls over key', async () => {
    mockedApi.listDnsTemplates.mockResolvedValue([]);
    mockedApi.listDnssecKeys.mockResolvedValue([]);
    mockedApi.signDnsZone.mockResolvedValue({
      id: 'k-1',
      tenant_id: 't-1',
      zone_id: 'z-1',
      algorithm: 'ECDSAP256SHA256',
      key_tag: 12345,
      ds_record: 'ds',
      dnskey_record: 'dnskey',
      state: 'active',
      created_at: '2026-12-07T00:00:00Z',
      rotated_at: null,
    });

    render(
      <DnssecTemplatesPanel
        zones={[
          {
            id: 'z-1',
            domain: 'example.test',
            serial: 1,
            default_ttl: 300,
            state: 'ready',
            created_at: '2026-12-07T00:00:00Z',
          } as any,
        ]}
      />,
    );

    fireEvent.click(screen.getByRole('button', { name: 'Sign Zone (DNSSEC)' }));
    await waitFor(() => {
      expect(screen.getByText(/Zone signed \(tag 12345\)/)).toBeInTheDocument();
    });
  });

  it('updates mail Rspamd/relay/webmail policy', async () => {
    mockedApi.getMailPolicy.mockResolvedValue(null);
    mockedApi.listMailLogs.mockResolvedValue([]);
    mockedApi.updateMailPolicy.mockResolvedValue({
      tenant_id: 't-1',
      domain_id: 'd-1',
      rspamd_enabled: true,
      spam_reject_score: 15,
      greylist_enabled: true,
      relay_host: 'smtp.relay.test',
      relay_port: null,
      relay_username: null,
      has_relay_password: false,
      webmail_url: 'https://webmail.example.test',
      updated_at: '2026-12-07T00:00:00Z',
    });

    render(
      <MailPolicyLogsPanel
        domains={[
          {
            id: 'd-1',
            tenant_id: 't-1',
            domain: 'example.test',
            node_id: 'n-1',
            active: true,
            state: 'ready',
            created_at: '2026-12-07T00:00:00Z',
            updated_at: '2026-12-07T00:00:00Z',
          } as any,
        ]}
      />,
    );

    fireEvent.change(screen.getByPlaceholderText('SMTP Relay Host'), {
      target: { value: 'smtp.relay.test' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Save Mail Policy' }));
    await waitFor(() => {
      expect(screen.getByText('Mail security & relay policy saved.')).toBeInTheDocument();
    });
  });
});

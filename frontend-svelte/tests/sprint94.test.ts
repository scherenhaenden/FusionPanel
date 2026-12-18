import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/svelte';
import MockAdapter from 'axios-mock-adapter';
import { apiClient } from '$lib/api/client';
import DatabasesPage from '../src/routes/databases/+page.svelte';
import DnsPage from '../src/routes/dns/+page.svelte';
import MailPage from '../src/routes/mail/+page.svelte';

describe('Databases route (/databases)', () => {
  let mock: MockAdapter;

  beforeEach(() => {
    mock = new MockAdapter(apiClient);
    mock.onGet('/v1/phpmyadmin/sessions').reply(200, { sessions: [], audit_logs: [] });
  });

  afterEach(() => {
    mock.restore();
    vi.clearAllMocks();
  });

  it('renders a list of databases and capability states', async () => {
    mock.onGet('/v1/databases').reply(200, [
      { id: '1', name: 'db_one', engine: 'mariadb', state: 'ready' },
      { id: '2', name: 'db_two', engine: 'postgresql', state: 'creating' },
    ]);
    mock.onGet('/v1/capabilities').reply(200, {
      capabilities: ['database.create', 'database.delete'],
      unavailable: ['database.backup', 'database.restore'],
    });

    render(DatabasesPage);

    expect(screen.getByText('Loading...')).toBeInTheDocument();

    await waitFor(() => {
      expect(screen.queryByText('Loading...')).not.toBeInTheDocument();
    });

    expect(screen.getByText('db_one')).toBeInTheDocument();
    expect(screen.getByText('db_two')).toBeInTheDocument();
    expect(screen.getAllByText(/Not available yet/).length).toBeGreaterThan(0);
  });

  it('shows error state when fetching fails', async () => {
    mock.onGet('/v1/databases').reply(503, { error: { message: 'dependency_unavailable' } });
    mock.onGet('/v1/capabilities').reply(200, { capabilities: [] });

    render(DatabasesPage);

    await waitFor(() => {
      expect(screen.getByText('dependency_unavailable')).toBeInTheDocument();
    });
  });

  it('validates identifier and handles database creation', async () => {
    mock.onGet('/v1/databases').reply(200, { databases: [] });
    mock.onGet('/v1/capabilities').reply(200, { capabilities: [] });
    mock.onPost('/v1/databases').reply(202, {
      database: { id: '3', name: 'new_db', engine: 'postgresql', state: 'creating' },
      job: {
        id: 'job-1',
        kind: 'agent_operation',
        state: 'queued',
        payload: {},
        worker_id: null,
        error_text: null,
        created_at: '',
        updated_at: '',
      },
    });

    render(DatabasesPage);
    await waitFor(() => expect(screen.queryByText('Loading...')).not.toBeInTheDocument());

    await fireEvent.click(screen.getByText('Create Database'));

    await fireEvent.change(screen.getByLabelText(/Engine:/i), { target: { value: 'postgresql' } });
    const input = screen.getByLabelText(/Database Name:/i);

    await fireEvent.input(input, { target: { value: '1invalid' } });
    expect(screen.getByText('Identifier cannot start with a digit')).toBeInTheDocument();

    await fireEvent.input(input, { target: { value: 'new_db' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Create' }));

    await waitFor(() => {
      expect(mock.history.post.length).toBe(1);
      expect(mock.history.post[0].url).toBe('/v1/databases');
      expect(JSON.parse(mock.history.post[0].data)).toEqual({ name: 'new_db', engine: 'postgresql' });
      expect(mock.history.post[0].headers?.['Idempotency-Key']).toBeTruthy();
    });
  });

  it('shows error when creating database fails with 409', async () => {
    mock.onGet('/v1/databases').reply(200, { databases: [] });
    mock.onGet('/v1/capabilities').reply(200, { capabilities: [] });
    mock.onPost('/v1/databases').reply(409, { error: { message: 'exists_unowned' } });

    render(DatabasesPage);
    await waitFor(() => expect(screen.queryByText('Loading...')).not.toBeInTheDocument());

    await fireEvent.click(screen.getByText('Create Database'));
    await fireEvent.input(screen.getByLabelText(/Database Name:/i), { target: { value: 'dup_db' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Create' }));

    await waitFor(() => {
      expect(screen.getByText('exists_unowned')).toBeInTheDocument();
    });
  });

  it('handles Create SQL account and Delete database flows', async () => {
    mock.onGet('/v1/databases').reply(200, {
      databases: [{ id: 'db-1', name: 'test_db', engine: 'mariadb', state: 'ready' }],
    });
    mock.onGet('/v1/capabilities').reply(200, { capabilities: [] });
    mock.onPost('/v1/databases/db-1/users').reply(202, {
      credentials: {
        host: '127.0.0.1',
        port: 3306,
        database: 'test_db',
        username: 'test_user',
        password: 'one-time-password-123',
      },
    });
    mock.onDelete('/v1/databases/db-1').reply(202, {
      database: { id: 'db-1', name: 'test_db', engine: 'mariadb', state: 'deleting' },
    });

    render(DatabasesPage);
    await waitFor(() => expect(screen.queryByText('Loading...')).not.toBeInTheDocument());

    await fireEvent.click(screen.getByText('Create SQL Account'));

    await waitFor(() => {
      expect(screen.getByText('Database Credentials')).toBeInTheDocument();
      expect(screen.getByText('one-time-password-123')).toBeInTheDocument();
      expect(screen.getByText(/Warning: This password is shown exactly once/)).toBeInTheDocument();
    });

    await fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    expect(screen.queryByText('one-time-password-123')).not.toBeInTheDocument();

    await fireEvent.click(screen.getByRole('button', { name: 'Delete test_db' }));
    await fireEvent.click(screen.getByRole('button', { name: 'Confirm delete' }));
    await waitFor(() => {
      expect(mock.history.delete.length).toBe(1);
      expect(mock.history.delete[0].url).toBe('/v1/databases/db-1');
    });
  });
});

describe('DNS route (/dns)', () => {
  let mock: MockAdapter;

  const baseZone = {
    id: 'zone-1',
    domain: 'example.com',
    serial: 1,
    default_ttl: 300,
    state: 'ready' as const,
    last_error: null,
    last_probe_result: null,
    created_at: '2026-11-17T14:00:00Z',
    updated_at: '2026-11-17T14:00:00Z',
  };

  beforeEach(() => {
    mock = new MockAdapter(apiClient);
    mock.onGet('/v1/dns/templates').reply(200, { templates: [] });
    mock.onGet('/v1/dns/zones/zone-1/dnssec').reply(200, { keys: [] });
  });

  afterEach(() => {
    mock.restore();
    vi.clearAllMocks();
  });

  it('renders empty state and creates a DNS zone', async () => {
    mock.onGet('/v1/dns/zones').reply(200, { zones: [] });
    mock.onPost('/v1/dns/zones').reply(202, {
      zone: baseZone,
      records: [],
    });
    mock.onGet('/v1/dns/zones/zone-1').reply(200, {
      zone: baseZone,
      records: [],
    });

    render(DnsPage);

    await waitFor(() => {
      expect(screen.getByText('No DNS zones configured yet.')).toBeInTheDocument();
    });

    await fireEvent.click(screen.getByRole('button', { name: 'Create Zone' }));
    await fireEvent.input(screen.getByLabelText('Domain'), { target: { value: 'example.com' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Save Zone' }));

    await waitFor(() => {
      expect(mock.history.post.length).toBe(1);
      expect(mock.history.post[0].url).toBe('/v1/dns/zones');
      expect(screen.getAllByText('example.com').length).toBeGreaterThan(0);
    });
  });

  it('renders zones and records, syncs DKIM, and triggers propagation probe', async () => {
    mock.onGet('/v1/dns/zones').reply(200, { zones: [baseZone] });
    mock.onGet('/v1/dns/zones/zone-1').reply(200, {
      zone: baseZone,
      records: [
        {
          id: 'rec-1',
          zone_id: 'zone-1',
          name: 'www',
          record_type: 'A',
          value: '203.0.113.10',
          ttl: 300,
          priority: null,
          created_at: '2026-11-17T14:00:00Z',
          updated_at: '2026-11-17T14:00:00Z',
        },
      ],
    });
    mock.onPost('/v1/dns/zones/zone-1/dkim').reply(202, {
      zone: { ...baseZone, serial: 2 },
      records: [
        {
          id: 'rec-2',
          zone_id: 'zone-1',
          name: 'default._domainkey',
          record_type: 'TXT',
          value: 'v=DKIM1; k=rsa; p=MIIBIjAN',
          ttl: 300,
          priority: null,
          created_at: '2026-11-17T14:01:00Z',
          updated_at: '2026-11-17T14:01:00Z',
        },
      ],
      job: {
        id: 'job-dkim',
        kind: 'agent_operation',
        state: 'queued',
        payload: {},
        worker_id: null,
        error_text: null,
        created_at: '',
        updated_at: '',
      },
    });
    mock.onPost('/v1/dns/zones/zone-1/probe').reply(202, {
      zone: { ...baseZone, serial: 2 },
      job: {
        id: 'job-probe',
        kind: 'agent_operation',
        state: 'queued',
        payload: {},
        worker_id: null,
        error_text: null,
        created_at: '',
        updated_at: '',
      },
    });

    render(DnsPage);

    await waitFor(() => {
      expect(screen.getByText('203.0.113.10')).toBeInTheDocument();
    });

    await fireEvent.input(screen.getByLabelText('DKIM TXT Record'), {
      target: { value: 'v=DKIM1; k=rsa; p=MIIBIjAN' },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Sync DKIM' }));

    await waitFor(() => {
      expect(screen.getByText('default._domainkey')).toBeInTheDocument();
    });

    expect(mock.history.post[0].url).toBe('/v1/dns/zones/zone-1/dkim');
    expect(mock.history.post[0].headers?.['Idempotency-Key']).toBeTruthy();

    await fireEvent.click(screen.getByRole('button', { name: 'Probe Propagation' }));

    await waitFor(() => {
      expect(mock.history.post.length).toBe(2);
    });
    expect(mock.history.post[1].url).toBe('/v1/dns/zones/zone-1/probe');
    expect(mock.history.post[1].headers?.['Idempotency-Key']).toBeTruthy();
  });
});

describe('Mail route (/mail)', () => {
  let mock: MockAdapter;

  const baseDomain = {
    id: 'dom-1',
    tenant_id: 'ten-1',
    node_id: 'node-1',
    domain: 'example.com',
    dns_zone_id: 'zone-1',
    active: true,
    state: 'ready' as const,
    desired_revision: 2,
    queued_revision: null,
    applied_revision: 2,
    failed_revision: null,
    pending_job_id: null,
    last_error: null,
    created_at: '2026-11-27T10:00:00Z',
    updated_at: '2026-11-27T10:05:00Z',
  };

  beforeEach(() => {
    mock = new MockAdapter(apiClient);
    mock.onGet('/v1/capabilities').reply(200, {
      capabilities: ['control-plane.health.read', 'control-plane.capabilities.read'],
      unavailable: [],
    });
    mock.onGet('/v1/nodes').reply(200, {
      nodes: [
        {
          node_id: 'node-1',
          name: 'mail-node-1',
          state: 'online',
          created_at: '2026-11-27T10:00:00Z',
          last_heartbeat: '2026-11-27T10:05:00Z',
        },
      ],
    });
    mock.onGet('/v1/dns/zones').reply(200, {
      zones: [
        {
          id: 'zone-1',
          domain: 'example.com',
          serial: 3,
          default_ttl: 300,
          state: 'ready',
          last_error: null,
          last_probe_result: null,
          created_at: '2026-11-27T10:00:00Z',
          updated_at: '2026-11-27T10:05:00Z',
        },
      ],
    });
    mock.onGet('/v1/mail/domains/dom-1/policy').reply(200, { policy: null });
    mock.onGet('/v1/mail/domains/dom-1/logs').reply(200, { logs: [] });
  });

  afterEach(() => {
    mock.restore();
    vi.clearAllMocks();
  });

  it('renders denied state when operator lacks MailManage permission (403)', async () => {
    mock.onGet('/v1/mail/domains').reply(403, {
      error: { code: 'forbidden', message: 'Missing MailManage permission' },
    });

    render(MailPage);

    await waitFor(() => {
      expect(screen.getByRole('alert')).toHaveTextContent('Access Denied');
    });
    expect(screen.getByText('Missing MailManage permission')).toBeInTheDocument();
  });

  it('renders denied state when mail capability is unavailable', async () => {
    mock.onGet('/v1/capabilities').reply(200, {
      capabilities: [],
      unavailable: ['mail'],
    });
    mock.onGet('/v1/mail/domains').reply(200, { domains: [] });

    render(MailPage);

    await waitFor(() => {
      expect(screen.getByRole('alert')).toHaveTextContent('Access Denied');
    });
    expect(
      screen.getByText('Mail management capability is unavailable for this workspace.'),
    ).toBeInTheDocument();
  });

  it('renders empty state and validates required domain form fields', async () => {
    mock.onGet('/v1/mail/domains').reply(200, { domains: [] });

    render(MailPage);

    expect(screen.getByText('Loading mail domains...')).toBeInTheDocument();

    await waitFor(() => {
      expect(screen.getByText('No mail domains configured yet.')).toBeInTheDocument();
    });

    await fireEvent.click(screen.getByRole('button', { name: 'Create Mail Domain' }));
    await fireEvent.click(screen.getByRole('button', { name: 'Save Domain' }));

    expect(
      screen.getByText('Enter a valid canonical domain name (e.g. example.com).'),
    ).toBeInTheDocument();
    expect(mock.history.post.length).toBe(0);
  });

  it('handles mailbox creation, clears credentials, alias creation, DKIM publication, and confirmed removal', async () => {
    mock.onGet('/v1/mail/domains').reply(200, { domains: [baseDomain] });
    mock.onGet('/v1/mail/domains/dom-1').reply(200, {
      domain: baseDomain,
      mailboxes: [],
      aliases: [],
      dkim: {
        domain_id: 'dom-1',
        tenant_id: 'ten-1',
        selector: 'default',
        enabled: true,
        dns_zone_id: 'zone-1',
        txt_record: 'v=DKIM1; k=rsa; p=MIIBIjAN',
        public_key_pem: null,
        state: 'ready',
        queued_revision: null,
        applied_revision: 2,
        failed_revision: null,
        pending_job_id: null,
        last_error: null,
        created_at: '2026-11-27T10:00:00Z',
        updated_at: '2026-11-27T10:05:00Z',
      },
    });
    mock.onGet('/v1/dns/zones/zone-1').reply(200, {
      zone: {
        id: 'zone-1',
        domain: 'example.com',
        serial: 3,
        default_ttl: 300,
        state: 'ready',
        last_error: null,
        last_probe_result: null,
        created_at: '2026-11-27T10:00:00Z',
        updated_at: '2026-11-27T10:05:00Z',
      },
      records: [
        {
          id: 'rec-dkim',
          zone_id: 'zone-1',
          name: 'default._domainkey',
          record_type: 'TXT',
          value: 'v=DKIM1; k=rsa; p=MIIBIjAN',
          ttl: 300,
          priority: null,
          created_at: '2026-11-27T10:00:00Z',
          updated_at: '2026-11-27T10:05:00Z',
        },
      ],
    });

    const createdMailbox = {
      id: 'mb-1',
      domain_id: 'dom-1',
      tenant_id: 'ten-1',
      address: 'alice@example.com',
      local_part: 'alice',
      quota_bytes: 1024 * 1024 * 1024,
      active: true,
      created_at: '2026-11-27T10:06:00Z',
      updated_at: '2026-11-27T10:06:00Z',
    };

    mock.onPost('/v1/mail/domains/dom-1/mailboxes').reply(202, {
      mailbox: createdMailbox,
      domain: {
        ...baseDomain,
        state: 'provisioning',
        desired_revision: 3,
        queued_revision: 3,
        pending_job_id: 'job-mb-1',
      },
      job: {
        id: 'job-mb-1',
        kind: 'agent_operation',
        state: 'queued',
        payload: {},
        worker_id: null,
        error_text: null,
        created_at: '',
        updated_at: '',
      },
    });

    mock.onPost('/v1/mail/domains/dom-1/aliases').reply(202, {
      alias: {
        id: 'al-1',
        domain_id: 'dom-1',
        tenant_id: 'ten-1',
        source: 'support@example.com',
        destinations: ['alice@example.com'],
        active: true,
        created_at: '2026-11-27T10:07:00Z',
        updated_at: '2026-11-27T10:07:00Z',
      },
      domain: baseDomain,
      job: {
        id: 'job-al-1',
        kind: 'agent_operation',
        state: 'queued',
        payload: {},
        worker_id: null,
        error_text: null,
        created_at: '',
        updated_at: '',
      },
    });

    mock.onDelete('/v1/mail/domains/dom-1').reply(202, {
      domain: { ...baseDomain, state: 'deleting', pending_job_id: 'job-del-1' },
      job: {
        id: 'job-del-1',
        kind: 'agent_operation',
        state: 'queued',
        payload: {},
        worker_id: null,
        error_text: null,
        created_at: '',
        updated_at: '',
      },
    });

    render(MailPage);

    await waitFor(() => {
      expect(screen.getByText('v=DKIM1; k=rsa; p=MIIBIjAN')).toBeInTheDocument();
      expect(screen.getByText('Published in DNS zone')).toBeInTheDocument();
    });

    // Validate short password
    await fireEvent.input(screen.getByLabelText('Mailbox Local Part'), { target: { value: 'alice' } });
    await fireEvent.input(screen.getByLabelText('Mailbox Password'), { target: { value: 'short' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Add Mailbox' }));
    expect(
      screen.getByText('Password must be at least 8 characters without control characters.'),
    ).toBeInTheDocument();
    expect(mock.history.post.length).toBe(0);

    // Valid mailbox submission
    const secretPw = 'Sup3rS3cretMail!';
    await fireEvent.input(screen.getByLabelText('Mailbox Password'), { target: { value: secretPw } });
    await fireEvent.click(screen.getByRole('button', { name: 'Add Mailbox' }));

    await waitFor(() => {
      expect(mock.history.post.length).toBe(1);
    });
    expect(mock.history.post[0].url).toBe('/v1/mail/domains/dom-1/mailboxes');
    expect(mock.history.post[0].headers?.['Idempotency-Key']).toBeTruthy();

    // Password input is cleared immediately after submission succeeds and secret is not in DOM
    await waitFor(() => {
      expect((screen.getByLabelText('Mailbox Password') as HTMLInputElement).value).toBe('');
      expect(screen.getByRole('button', { name: 'Add Alias' })).not.toBeDisabled();
    });
    expect(document.body.textContent).not.toContain(secretPw);

    // Alias submission
    await fireEvent.input(screen.getByLabelText('Alias Local Part'), { target: { value: 'support' } });
    await fireEvent.input(screen.getByLabelText('Destinations (comma-separated)'), {
      target: { value: 'alice@example.com' },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Add Alias' }));

    await waitFor(() => {
      expect(mock.history.post.length).toBe(2);
    });
    expect(mock.history.post[1].url).toBe('/v1/mail/domains/dom-1/aliases');

    // Confirm removal before deleting domain
    await fireEvent.click(screen.getByRole('button', { name: 'Delete Domain' }));
    expect(screen.getByRole('dialog')).toHaveTextContent('Confirm Removal');
    expect(mock.history.delete.length).toBe(0);

    await fireEvent.click(screen.getByRole('button', { name: 'Confirm Delete' }));
    await waitFor(() => {
      expect(mock.history.delete.length).toBe(1);
    });
    expect(mock.history.delete[0].url).toBe('/v1/mail/domains/dom-1');
  });

  it('displays failed agent apply revisions/errors and preserves Idempotency-Key on retry', async () => {
    const failedDomain = {
      ...baseDomain,
      state: 'failed' as const,
      desired_revision: 3,
      queued_revision: null,
      applied_revision: 2,
      failed_revision: 3,
      pending_job_id: null,
      last_error: 'Mail domain configuration could not be applied',
    };

    mock.onGet('/v1/mail/domains').reply(200, { domains: [failedDomain] });
    mock.onGet('/v1/mail/domains/dom-1').reply(200, {
      domain: failedDomain,
      mailboxes: [],
      aliases: [],
      dkim: null,
    });
    mock.onGet('/v1/dns/zones/zone-1').reply(200, {
      zone: {
        id: 'zone-1',
        domain: 'example.com',
        serial: 3,
        default_ttl: 300,
        state: 'ready',
        last_error: null,
        last_probe_result: null,
        created_at: '2026-11-27T10:00:00Z',
        updated_at: '2026-11-27T10:05:00Z',
      },
      records: [],
    });

    mock
      .onPost('/v1/mail/domains/dom-1/dkim')
      .replyOnce(500, { error: { code: 'internal_error', message: 'Transient dispatch error' } })
      .onPost('/v1/mail/domains/dom-1/dkim')
      .replyOnce(202, {
        dkim: {
          domain_id: 'dom-1',
          tenant_id: 'ten-1',
          selector: 's1',
          enabled: true,
          dns_zone_id: 'zone-1',
          txt_record: null,
          public_key_pem: null,
          state: 'provisioning',
          queued_revision: 4,
          applied_revision: null,
          failed_revision: null,
          pending_job_id: 'job-dkim-4',
          last_error: null,
          created_at: '2026-11-27T10:10:00Z',
          updated_at: '2026-11-27T10:10:00Z',
        },
        domain: {
          ...failedDomain,
          state: 'provisioning',
          desired_revision: 4,
          queued_revision: 4,
          pending_job_id: 'job-dkim-4',
        },
        job: {
          id: 'job-dkim-4',
          kind: 'agent_operation',
          state: 'queued',
          payload: {},
          worker_id: null,
          error_text: null,
          created_at: '',
          updated_at: '',
        },
      });

    render(MailPage);

    await waitFor(() => {
      expect(
        screen.getByText('Mail domain configuration could not be applied'),
      ).toBeInTheDocument();
    });
    expect(screen.getByText('Failed Rev: 3')).toBeInTheDocument();

    await fireEvent.input(screen.getByLabelText('DKIM Selector'), { target: { value: 's1' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Save DKIM' }));

    await waitFor(() => {
      expect(screen.getByRole('alert')).toHaveTextContent('Transient dispatch error');
    });

    await fireEvent.click(screen.getByRole('button', { name: 'Save DKIM' }));

    await waitFor(() => {
      expect(mock.history.post.length).toBe(2);
    });

    const firstKey = mock.history.post[0].headers?.['Idempotency-Key'];
    const secondKey = mock.history.post[1].headers?.['Idempotency-Key'];
    expect(firstKey).toBeTruthy();
    expect(secondKey).toBe(firstKey);
  });
});

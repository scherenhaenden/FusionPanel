import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest';
import { render, screen, fireEvent, waitFor, within } from '@testing-library/svelte';
import MockAdapter from 'axios-mock-adapter';
import { api, type WebsiteRecord } from '$lib/api';
import { apiClient } from '$lib/api/client';
import type { JobRecord } from '$lib/types';
import WebsitesPage from '../src/routes/websites/+page.svelte';
import WordPressPage from '../src/routes/wordpress/+page.svelte';
import KubernetesSitePanel from '$lib/components/KubernetesSitePanel.svelte';

vi.mock('$lib/api/pluginExtensions', () => ({
  getPluginExtensions: vi.fn().mockResolvedValue([]),
}));

const makeStaticSite = (state: WebsiteRecord['state'] = 'active'): WebsiteRecord => ({
  id: 'site-1',
  domain: 'app.local',
  kind: 'static',
  document_root: '/srv/fusionpanel/sites/app.local',
  state,
  last_error: null,
  created_at: '2026-11-16T10:00:00Z',
  updated_at: '2026-11-16T10:00:00Z',
});

const makeJob = (state: JobRecord['state'] = 'queued'): JobRecord => ({
  id: 'job-1',
  kind: 'site.apply',
  payload: { site_id: 'site-1' },
  state,
  worker_id: null,
  error_text: null,
  created_at: '2026-11-16T10:00:00Z',
  updated_at: '2026-11-16T10:00:00Z',
});

const headerValue = (headers: unknown, name: string): string | undefined => {
  const value = headers as { get?: (key: string) => string | undefined; [key: string]: unknown };
  return value.get?.(name) || (value[name] as string | undefined);
};

describe('Websites page and API', () => {
  let mock: MockAdapter;

  beforeEach(() => {
    mock = new MockAdapter(apiClient);
    mock.onGet('/v1/kubernetes/clusters').reply(200, { clusters: [] });
  });

  afterEach(() => {
    mock.restore();
  });

  it('uses typed website envelopes and idempotency keys for mutations', async () => {
    const site = makeStaticSite();
    mock.onGet('/v1/websites').reply(200, { websites: [site] });
    mock.onGet('/v1/websites/site%2Fone').reply(200, { website: site });
    mock.onPost('/v1/websites').reply(202, { site, job: makeJob() });
    mock.onDelete('/v1/websites/site%2Fone').reply(202, { site, job: makeJob() });

    await expect(api.getSites()).resolves.toEqual([site]);
    await expect(api.getSite('site/one')).resolves.toEqual(site);
    await expect(
      api.createSite(
        {
          domain: 'app.local',
          kind: 'static',
          document_root: '/srv/fusionpanel/sites/app.local',
        },
        'create-site-key'
      )
    ).resolves.toEqual({ site, job: makeJob() });
    await expect(api.deleteSite('site/one', 'delete-site-key')).resolves.toEqual({
      site,
      job: makeJob(),
    });

    expect(mock.history.get[1].url).toBe('/v1/websites/site%2Fone');
    expect(JSON.parse(mock.history.post[0].data)).toEqual({
      domain: 'app.local',
      kind: 'static',
      document_root: '/srv/fusionpanel/sites/app.local',
    });
    expect(headerValue(mock.history.post[0].headers, 'Idempotency-Key')).toBe('create-site-key');
    expect(mock.history.delete[0].url).toBe('/v1/websites/site%2Fone');
    expect(headerValue(mock.history.delete[0].headers, 'Idempotency-Key')).toBe('delete-site-key');
  });

  it('creates a static site and waits for persisted active state', async () => {
    const provisioningSite = makeStaticSite('provisioning');
    const activeSite = { ...provisioningSite, state: 'active' as const };
    mock.onGet('/v1/websites').reply(200, { websites: [] });
    mock.onPost('/v1/websites').reply(202, { site: provisioningSite, job: makeJob() });
    mock.onGet('/v1/websites/site-1').replyOnce(200, { website: activeSite });
    mock.onGet('/v1/jobs/job-1').replyOnce(200, { job: makeJob('succeeded') });

    render(WebsitesPage);
    await screen.findByText('No websites found.');
    await fireEvent.click(screen.getByRole('button', { name: 'Create website' }));

    const dialog = screen.getByRole('dialog');
    expect(within(dialog).getByRole('checkbox', { name: /PHP-FPM site Deferred/ })).toBeDisabled();
    expect(
      within(dialog).getByText(/PHP provisioning is unavailable in this sprint/i)
    ).toBeInTheDocument();

    await fireEvent.input(within(dialog).getByLabelText('Domain name'), {
      target: { value: 'App.Local' },
    });
    expect(within(dialog).getByLabelText('Document root')).toHaveValue(
      '/srv/fusionpanel/sites/app.local'
    );
    await fireEvent.click(within(dialog).getByRole('button', { name: 'Create website' }));

    expect(
      await screen.findByText(/waiting for the agent to report its persisted state/i)
    ).toBeInTheDocument();
    expect(await screen.findByText('Provisioning')).toBeInTheDocument();
    await waitFor(() => expect(screen.getByText('Active')).toBeInTheDocument(), { timeout: 6500 });
    expect(await screen.findByText('app.local is active.')).toBeInTheDocument();
    expect(screen.getByRole('columnheader', { name: 'TLS / SSL' })).toBeInTheDocument();
    expect(screen.getByRole('columnheader', { name: 'PHP-FPM' })).toBeInTheDocument();
    expect(screen.getByRole('cell', { name: 'Deferred to Sprint 4' })).toBeInTheDocument();
    expect(screen.getByRole('cell', { name: 'Deferred' })).toBeInTheDocument();
    expect(JSON.parse(mock.history.post[0].data)).toEqual({
      domain: 'app.local',
      kind: 'static',
      document_root: '/srv/fusionpanel/sites/app.local',
    });
    expect(headerValue(mock.history.post[0].headers, 'Idempotency-Key')).toBeTruthy();
    expect(mock.history.get.some((request) => request.url === '/v1/jobs/job-1')).toBe(true);
  }, 10000);

  it('reuses a create idempotency key when retrying the same payload after a network error', async () => {
    const site = makeStaticSite();
    mock.onGet('/v1/websites').reply(200, { websites: [] });
    mock
      .onPost('/v1/websites')
      .networkErrorOnce()
      .onPost('/v1/websites')
      .reply(202, { site, job: makeJob() });

    render(WebsitesPage);
    await screen.findByText('No websites found.');
    await fireEvent.click(screen.getByRole('button', { name: 'Create website' }));
    const dialog = screen.getByRole('dialog');
    await fireEvent.input(within(dialog).getByLabelText('Domain name'), {
      target: { value: 'app.local' },
    });
    await fireEvent.click(within(dialog).getByRole('button', { name: 'Create website' }));

    await within(dialog).findByRole('alert');
    await fireEvent.click(within(dialog).getByRole('button', { name: 'Create website' }));
    expect(await screen.findByText('app.local is active.')).toBeInTheDocument();

    expect(mock.history.post).toHaveLength(2);
    expect(headerValue(mock.history.post[0].headers, 'Idempotency-Key')).toBeTruthy();
    expect(headerValue(mock.history.post[1].headers, 'Idempotency-Key')).toBe(
      headerValue(mock.history.post[0].headers, 'Idempotency-Key')
    );
  });

  it('uses a fresh create idempotency key when a retry changes the payload', async () => {
    const site = { ...makeStaticSite(), document_root: '/srv/fusionpanel/sites/app.local/public' };
    mock.onGet('/v1/websites').reply(200, { websites: [] });
    mock
      .onPost('/v1/websites')
      .networkErrorOnce()
      .onPost('/v1/websites')
      .reply(202, { site, job: makeJob() });

    render(WebsitesPage);
    await screen.findByText('No websites found.');
    await fireEvent.click(screen.getByRole('button', { name: 'Create website' }));
    const dialog = screen.getByRole('dialog');
    await fireEvent.input(within(dialog).getByLabelText('Domain name'), {
      target: { value: 'app.local' },
    });
    await fireEvent.click(within(dialog).getByRole('button', { name: 'Create website' }));

    await within(dialog).findByRole('alert');
    await fireEvent.input(within(dialog).getByLabelText('Document root'), {
      target: { value: '/srv/fusionpanel/sites/app.local/public' },
    });
    await fireEvent.click(within(dialog).getByRole('button', { name: 'Create website' }));
    expect(await screen.findByText('app.local is active.')).toBeInTheDocument();

    expect(mock.history.post).toHaveLength(2);
    expect(JSON.parse(mock.history.post[0].data).document_root).toBe(
      '/srv/fusionpanel/sites/app.local'
    );
    expect(JSON.parse(mock.history.post[1].data).document_root).toBe(
      '/srv/fusionpanel/sites/app.local/public'
    );
    expect(headerValue(mock.history.post[0].headers, 'Idempotency-Key')).not.toBe(
      headerValue(mock.history.post[1].headers, 'Idempotency-Key')
    );
  });

  it('loads details from the detail endpoint and renders the site configuration', async () => {
    const site = makeStaticSite();
    mock.onGet('/v1/websites').reply(200, { websites: [site] });
    mock.onGet('/v1/websites/site-1').reply(200, { website: site });
    mock.onGet('/v1/websites/site-1/tls').reply(200, { tls: null });

    render(WebsitesPage);
    await fireEvent.click(await screen.findByRole('button', { name: 'View details for app.local' }));

    expect(await screen.findByRole('heading', { name: 'app.local' })).toBeInTheDocument();
    expect(screen.getByText('/srv/fusionpanel/sites/app.local')).toBeInTheDocument();
    expect(await screen.findByText('Disabled')).toBeInTheDocument();
    expect(screen.getByText('Deferred')).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'Kubernetes deployment' })).toBeInTheDocument();
    expect(mock.history.get.some((request) => request.url === '/v1/websites/site-1')).toBe(true);
    expect(mock.history.get.some((request) => request.url === '/v1/websites/site-1/tls')).toBe(true);
  });

  it('rejects document-root traversal before sending a static-site request', async () => {
    mock.onGet('/v1/websites').reply(200, { websites: [] });
    render(WebsitesPage);
    await screen.findByText('No websites found.');
    await fireEvent.click(screen.getByRole('button', { name: 'Create website' }));
    const dialog = screen.getByRole('dialog');
    await fireEvent.input(within(dialog).getByLabelText('Domain name'), {
      target: { value: 'app.local' },
    });
    await fireEvent.input(within(dialog).getByLabelText('Document root'), {
      target: { value: '/srv/fusionpanel/sites/app.local/../../outside' },
    });
    await fireEvent.click(within(dialog).getByRole('button', { name: 'Create website' }));

    expect(await within(dialog).findByRole('alert')).toHaveTextContent(
      'Document root must not contain traversal segments.'
    );
    expect(mock.history.post).toHaveLength(0);
  });

  it('validates reverse proxy input, submits the typed shape, and displays persisted failure', async () => {
    const failedSite: WebsiteRecord = {
      ...makeStaticSite('failed'),
      kind: 'reverse_proxy',
      upstream_url: 'http://127.0.0.1:8080',
    };
    failedSite.last_error = 'nginx rejected the candidate configuration';
    mock.onGet('/v1/websites').reply(200, { websites: [] });
    mock.onPost('/v1/websites').reply(202, { site: failedSite, job: makeJob('failed') });

    render(WebsitesPage);
    await screen.findByText('No websites found.');
    await fireEvent.click(screen.getByRole('button', { name: 'Create website' }));
    const dialog = screen.getByRole('dialog');
    await fireEvent.input(within(dialog).getByLabelText('Domain name'), {
      target: { value: 'app.local' },
    });
    await fireEvent.click(within(dialog).getByLabelText('Reverse proxy'));

    const upstreamInput = within(dialog).getByLabelText('Upstream URL');
    await fireEvent.input(upstreamInput, { target: { value: 'ftp://127.0.0.1:8080' } });
    await fireEvent.click(within(dialog).getByRole('button', { name: 'Create website' }));
    expect(await within(dialog).findByRole('alert')).toHaveTextContent(
      'Upstream URL must use HTTP or HTTPS.'
    );
    expect(mock.history.post).toHaveLength(0);

    await fireEvent.input(upstreamInput, { target: { value: 'http://127.0.0.1:8080' } });
    await fireEvent.click(within(dialog).getByRole('button', { name: 'Create website' }));

    expect(await screen.findByRole('alert')).toHaveTextContent(
      'nginx rejected the candidate configuration'
    );
    expect(JSON.parse(mock.history.post[0].data)).toEqual({
      domain: 'app.local',
      kind: 'reverse_proxy',
      upstream_url: 'http://127.0.0.1:8080',
    });
    expect(JSON.parse(mock.history.post[0].data)).not.toHaveProperty('isPhpEnabled');
    expect(headerValue(mock.history.post[0].headers, 'Idempotency-Key')).toBeTruthy();
  });

  it('keeps the form open and shows API errors when creation is rejected', async () => {
    mock.onGet('/v1/websites').reply(200, { websites: [] });
    mock.onPost('/v1/websites').reply(409, {
      error: {
        code: 'idempotency_conflict',
        message: 'This request key belongs to a different site.',
      },
    });

    render(WebsitesPage);
    await screen.findByText('No websites found.');
    await fireEvent.click(screen.getByRole('button', { name: 'Create website' }));
    const dialog = screen.getByRole('dialog');
    await fireEvent.input(within(dialog).getByLabelText('Domain name'), {
      target: { value: 'app.local' },
    });
    await fireEvent.click(within(dialog).getByRole('button', { name: 'Create website' }));

    expect(await within(dialog).findByRole('alert')).toHaveTextContent(
      'This request key belongs to a different site.'
    );
    expect(screen.getByRole('dialog')).toBeInTheDocument();
  });

  it('deletes a site with an idempotency key and waits until the detail endpoint returns 404', async () => {
    const site = makeStaticSite();
    const deletingSite = { ...site, state: 'deleting' as const };
    mock.onGet('/v1/websites').reply(200, { websites: [site] });
    mock.onDelete('/v1/websites/site-1').reply(202, { site: deletingSite, job: makeJob() });
    mock
      .onGet('/v1/websites/site-1')
      .replyOnce(404, { error: { code: 'not_found', message: 'Not found' } });

    render(WebsitesPage);
    await fireEvent.click(await screen.findByRole('button', { name: 'Delete app.local' }));
    await fireEvent.click(screen.getByRole('button', { name: 'Confirm delete' }));

    expect(await screen.findByText(/Deletion queued for app.local/)).toBeInTheDocument();
    expect(await screen.findByText('No websites found.', {}, { timeout: 6500 })).toBeInTheDocument();
    expect(screen.getByText('app.local was deleted and is no longer available.')).toBeInTheDocument();
    expect(mock.history.delete).toHaveLength(1);
    expect(mock.history.delete[0].url).toBe('/v1/websites/site-1');
    expect(headerValue(mock.history.delete[0].headers, 'Idempotency-Key')).toBeTruthy();
  }, 10000);

  it('reuses a delete idempotency key after a network error', async () => {
    const site = makeStaticSite();
    const deletingSite = { ...site, state: 'deleting' as const };
    mock.onGet('/v1/websites').reply(200, { websites: [site] });
    mock
      .onDelete('/v1/websites/site-1')
      .networkErrorOnce()
      .onDelete('/v1/websites/site-1')
      .reply(202, { site: deletingSite, job: makeJob() });

    render(WebsitesPage);
    await fireEvent.click(await screen.findByRole('button', { name: 'Delete app.local' }));
    await fireEvent.click(screen.getByRole('button', { name: 'Confirm delete' }));
    await screen.findByRole('alert');

    await fireEvent.click(screen.getByRole('button', { name: 'Delete app.local' }));
    await fireEvent.click(screen.getByRole('button', { name: 'Confirm delete' }));
    expect(await screen.findByText(/Deletion queued for app.local/)).toBeInTheDocument();

    expect(mock.history.delete).toHaveLength(2);
    expect(headerValue(mock.history.delete[0].headers, 'Idempotency-Key')).toBeTruthy();
    expect(headerValue(mock.history.delete[1].headers, 'Idempotency-Key')).toBe(
      headerValue(mock.history.delete[0].headers, 'Idempotency-Key')
    );
  });

  it('configures ACME HTTP-01 TLS and removes active TLS from site details', async () => {
    const site = makeStaticSite('active');
    const tlsProvisioning = {
      site_id: 'site-1',
      tenant_id: 'tenant-1',
      mode: 'acme_http01' as const,
      state: 'provisioning' as const,
      acme_directory_url: 'https://pebble.local/dir',
      contact_email: 'ops@app.local',
      last_error: null,
      created_at: '2026-04-12T00:00:00Z',
      updated_at: '2026-04-12T00:00:01Z',
    };
    const tlsActive = { ...tlsProvisioning, state: 'active' as const };
    const tlsDeleting = { ...tlsProvisioning, state: 'deleting' as const };

    mock.onGet('/v1/websites').reply(200, { websites: [site] });
    mock.onGet('/v1/websites/site-1').reply(200, { website: site });
    mock
      .onGet('/v1/websites/site-1/tls')
      .replyOnce(200, { tls: null })
      .onGet('/v1/websites/site-1/tls')
      .replyOnce(200, { tls: tlsActive })
      .onGet('/v1/websites/site-1/tls')
      .reply(200, { tls: null });
    mock
      .onPost('/v1/websites/site-1/tls')
      .reply(202, { tls: tlsProvisioning, job: makeJob('queued') });
    mock
      .onDelete('/v1/websites/site-1/tls')
      .reply(202, { tls: tlsDeleting, job: makeJob('queued') });

    render(WebsitesPage);
    await fireEvent.click(await screen.findByRole('button', { name: 'View details for app.local' }));
    expect(await screen.findByText('Disabled')).toBeInTheDocument();

    await fireEvent.input(screen.getByLabelText('ACME directory URL'), {
      target: { value: 'https://pebble.local/dir' },
    });
    await fireEvent.input(screen.getByLabelText('Contact email (optional)'), {
      target: { value: 'ops@app.local' },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Enable TLS' }));

    expect(await screen.findByText('TLS provisioning queued for app.local.')).toBeInTheDocument();
    expect(JSON.parse(mock.history.post[0].data)).toEqual({
      mode: 'acme_http01',
      acme_directory_url: 'https://pebble.local/dir',
      contact_email: 'ops@app.local',
    });
    expect(headerValue(mock.history.post[0].headers, 'Idempotency-Key')).toBeTruthy();

    expect(
      await screen.findByText('Active (ACME HTTP-01)', {}, { timeout: 5000 })
    ).toBeInTheDocument();
    expect(screen.getByText('TLS is active for app.local.')).toBeInTheDocument();

    await fireEvent.click(screen.getByRole('button', { name: 'Remove TLS' }));
    expect(await screen.findByText('TLS removal queued for app.local.')).toBeInTheDocument();
    expect(mock.history.delete).toHaveLength(1);
    expect(headerValue(mock.history.delete[0].headers, 'Idempotency-Key')).toBeTruthy();
    expect(await screen.findByText('Disabled', {}, { timeout: 5000 })).toBeInTheDocument();
  }, 10000);

  it('submits Custom PEM TLS and clears key material from inputs after submission', async () => {
    const site = makeStaticSite('active');
    const tlsActive = {
      site_id: 'site-1',
      tenant_id: 'tenant-1',
      mode: 'custom_pem' as const,
      state: 'active' as const,
      acme_directory_url: null,
      contact_email: null,
      last_error: null,
      created_at: '2026-04-12T00:00:00Z',
      updated_at: '2026-04-12T00:00:01Z',
    };

    mock.onGet('/v1/websites').reply(200, { websites: [site] });
    mock.onGet('/v1/websites/site-1').reply(200, { website: site });
    mock.onGet('/v1/websites/site-1/tls').reply(200, { tls: null });
    mock
      .onPost('/v1/websites/site-1/tls')
      .reply(202, { tls: tlsActive, job: makeJob('succeeded') });

    render(WebsitesPage);
    await fireEvent.click(await screen.findByRole('button', { name: 'View details for app.local' }));
    await screen.findByText('Disabled');

    await fireEvent.click(screen.getByLabelText('Custom PEM'));
    const certInput = screen.getByLabelText('Certificate PEM') as HTMLTextAreaElement;
    const keyInput = screen.getByLabelText('Private key PEM') as HTMLTextAreaElement;
    await fireEvent.input(certInput, {
      target: { value: '-----BEGIN CERTIFICATE-----\nCERT\n-----END CERTIFICATE-----' },
    });
    await fireEvent.input(keyInput, {
      target: { value: '-----BEGIN PRIVATE KEY-----\nKEY\n-----END PRIVATE KEY-----' },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Enable TLS' }));

    expect(await screen.findByText('TLS is active for app.local.')).toBeInTheDocument();
    expect(JSON.parse(mock.history.post[0].data)).toEqual({
      mode: 'custom_pem',
      certificate_pem: '-----BEGIN CERTIFICATE-----\nCERT\n-----END CERTIFICATE-----',
      private_key_pem: '-----BEGIN PRIVATE KEY-----\nKEY\n-----END PRIVATE KEY-----',
    });
    expect(certInput.value).toBe('');
    expect(keyInput.value).toBe('');
  });
});

describe('WordPress page', () => {
  let mock: MockAdapter;

  const sampleVersions = {
    supported_versions: ['6.6.2', '6.7.1'],
    supported_upgrade_pair: { from: '6.6.2', to: '6.7.1' },
  };

  const sampleInstance = {
    instance_id: 'wp-1',
    tenant_id: 'ten-1',
    node_id: 'node-1',
    site_id: 'site-1',
    database_id: 'db-1',
    domain: 'blog.example.local',
    title: 'Example Blog',
    admin_user: 'wpadmin',
    admin_email: 'admin@example.local',
    runtime_version: '6.6.2',
    container_image: 'php:8.2-fpm-alpine@sha256:0000',
    container_name: 'wp-wp-1',
    host_port: 18080,
    state: 'active',
    last_restore_point_id: null,
    wp_admin_url: 'https://blog.example.local/wp-admin/',
    last_error: null,
    created_at: '2026-12-05T10:00:00Z',
    updated_at: '2026-12-05T10:00:00Z',
    operation_request_id: 'req-1',
    job_id: 'job-1',
  };

  beforeEach(() => {
    mock = new MockAdapter(apiClient);
  });

  afterEach(() => {
    mock.restore();
  });

  it('renders blank state and supported upgrade pair', async () => {
    mock.onGet('/v1/wordpress').reply(200, { instances: [] });
    mock.onGet('/v1/wordpress/versions').reply(200, sampleVersions);

    render(WordPressPage);
    expect(screen.getByText(/Loading WordPress instances/i)).toBeInTheDocument();

    await waitFor(() => {
      expect(screen.getByText(/No managed WordPress sites yet/i)).toBeInTheDocument();
    });
    expect(screen.getByTestId('wp-compatibility-card').textContent).toContain('6.6.2 → 6.7.1');
  });

  it('clears secret inputs on install submit and shows error state on failure', async () => {
    mock.onGet('/v1/wordpress').reply(200, { instances: [sampleInstance] });
    mock.onGet('/v1/wordpress/versions').reply(200, sampleVersions);
    mock.onPost('/v1/wordpress').reply(500, { error: { message: 'Provisioning failed' } });

    render(WordPressPage);
    await waitFor(() => {
      expect(screen.getByText('blog.example.local')).toBeInTheDocument();
    });

    const domainInput = screen.getByLabelText('Domain') as HTMLInputElement;
    const titleInput = screen.getByLabelText('Site Title') as HTMLInputElement;
    const emailInput = screen.getByLabelText('Admin Email') as HTMLInputElement;
    const adminPassInput = screen.getByLabelText('Admin Password') as HTMLInputElement;
    const dbPassInput = screen.getByLabelText('Database Password') as HTMLInputElement;

    await fireEvent.input(domainInput, { target: { value: 'new.example.local' } });
    await fireEvent.input(titleInput, { target: { value: 'New Site' } });
    await fireEvent.input(emailInput, { target: { value: 'a@example.local' } });
    await fireEvent.input(adminPassInput, { target: { value: 'SuperSecret1!' } });
    await fireEvent.input(dbPassInput, { target: { value: 'SuperSecret2!' } });

    await fireEvent.click(screen.getByRole('button', { name: /Install WordPress/i }));

    await waitFor(() => {
      expect(screen.getByRole('alert')).toBeInTheDocument();
    });
    expect(adminPassInput.value).toBe('');
    expect(dbPassInput.value).toBe('');
  });

  it('updates and deletes a WordPress instance', async () => {
    mock.onGet('/v1/wordpress').reply(200, { instances: [sampleInstance] });
    mock.onGet('/v1/wordpress/versions').reply(200, sampleVersions);
    mock.onPost('/v1/wordpress/wp-1/update').reply(202, {
      instance: { ...sampleInstance, state: 'updating' },
      job_id: 'job-upd-1',
      restore_point_id: 'rp-12345678',
      replayed: false,
    });
    mock.onDelete('/v1/wordpress/wp-1').reply(202, {
      instance: { ...sampleInstance, state: 'deleted' },
      job_id: 'job-del-1',
      replayed: false,
    });

    render(WordPressPage);
    await waitFor(() => {
      expect(screen.getByText('blog.example.local')).toBeInTheDocument();
    });

    await fireEvent.click(screen.getByRole('button', { name: 'Update to 6.7.1' }));
    const confirmDbPass = screen.getByLabelText(
      'Confirm DB Password for Update'
    ) as HTMLInputElement;
    await fireEvent.input(confirmDbPass, { target: { value: 'DbSecret99!' } });
    await fireEvent.click(screen.getByRole('button', { name: /Create Restore Point & Update/i }));

    await waitFor(() => {
      expect(mock.history.post).toHaveLength(1);
    });
    expect(mock.history.post[0].url).toBe('/v1/wordpress/wp-1/update');
    expect(JSON.parse(mock.history.post[0].data)).toMatchObject({
      target_version: '6.7.1',
      db_password: 'DbSecret99!',
    });

    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'Delete' })).not.toBeDisabled();
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Delete' }));
    await waitFor(() => {
      expect(mock.history.delete).toHaveLength(1);
    });
    expect(mock.history.delete[0].url).toBe('/v1/wordpress/wp-1');
  });
});

describe('KubernetesSitePanel', () => {
  let mock: MockAdapter;

  beforeEach(() => {
    mock = new MockAdapter(apiClient);
  });

  afterEach(() => {
    mock.restore();
  });

  it('shows empty state when no clusters are configured', async () => {
    mock.onGet('/v1/kubernetes/clusters').reply(200, { clusters: [] });

    render(KubernetesSitePanel, { props: { siteId: 'site-1' } });
    expect(
      await screen.findByText('No Kubernetes clusters are configured for this tenant.')
    ).toBeInTheDocument();
  });

  it('validates inputs, deploys, scales, and deletes a Kubernetes deployment', async () => {
    const validImage =
      'registry.example/app@sha256:0000000000000000000000000000000000000000000000000000000000000001';
    mock.onGet('/v1/kubernetes/clusters').reply(200, {
      clusters: [
        {
          cluster_id: 'cls-1',
          name: 'prod-k8s',
          namespace: 'tenant-1',
          tls_available: true,
        },
      ],
    });
    mock
      .onGet('/v1/kubernetes/clusters/cls-1/sites/site-1')
      .replyOnce(200, { site_id: 'site-1', objects: [] })
      .onGet('/v1/kubernetes/clusters/cls-1/sites/site-1')
      .replyOnce(200, {
        site_id: 'site-1',
        objects: [
          {
            kind: 'deployment',
            spec: { replicas: 2 },
            status: { readyReplicas: 2, availableReplicas: 2 },
          },
        ],
      })
      .onGet('/v1/kubernetes/clusters/cls-1/sites/site-1')
      .replyOnce(200, {
        site_id: 'site-1',
        objects: [
          {
            kind: 'deployment',
            spec: { replicas: 3 },
            status: { readyReplicas: 3, availableReplicas: 3 },
          },
        ],
      })
      .onGet('/v1/kubernetes/clusters/cls-1/sites/site-1')
      .reply(200, { site_id: 'site-1', objects: [] });

    mock.onPut('/v1/kubernetes/clusters/cls-1/sites/site-1').reply(200, {});
    mock.onPost('/v1/kubernetes/clusters/cls-1/sites/site-1/scale').reply(200, {});
    mock.onDelete('/v1/kubernetes/clusters/cls-1/sites/site-1').reply(200, {});

    render(KubernetesSitePanel, { props: { siteId: 'site-1' } });
    expect(await screen.findByText('No deployment found.')).toBeInTheDocument();

    // Invalid image triggers validation alert
    await fireEvent.input(screen.getByLabelText('Container image'), {
      target: { value: 'nginx:latest' },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Deploy to Kubernetes' }));
    expect(await screen.findByRole('alert')).toHaveTextContent(
      'Enter an approved image with a SHA-256 digest and a valid port.'
    );
    expect(mock.history.put).toHaveLength(0);

    // Valid deploy
    await fireEvent.input(screen.getByLabelText('Container image'), {
      target: { value: validImage },
    });
    await fireEvent.input(screen.getByLabelText('Replicas'), { target: { value: '2' } });
    await fireEvent.click(screen.getByLabelText('Enable TLS'));
    await fireEvent.click(screen.getByRole('button', { name: 'Deploy to Kubernetes' }));

    expect(await screen.findByText('Deployment applied.')).toBeInTheDocument();
    expect(mock.history.put).toHaveLength(1);
    expect(JSON.parse(mock.history.put[0].data)).toEqual({
      image: validImage,
      port: 8080,
      replicas: 2,
      tls: true,
    });

    // Scale
    await fireEvent.input(screen.getByLabelText('Replicas'), { target: { value: '3' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Scale deployment' }));
    expect(await screen.findByText('Scale requested.')).toBeInTheDocument();
    expect(mock.history.post).toHaveLength(1);
    expect(JSON.parse(mock.history.post[0].data)).toEqual({ replicas: 3 });

    // Delete with confirmation
    await fireEvent.click(screen.getByRole('button', { name: 'Delete deployment' }));
    await fireEvent.click(screen.getByRole('button', { name: 'Confirm Kubernetes deletion' }));
    expect(await screen.findByText('Deletion requested.')).toBeInTheDocument();
    expect(mock.history.delete).toHaveLength(1);
  });
});

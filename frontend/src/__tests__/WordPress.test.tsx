import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import MockAdapter from 'axios-mock-adapter';
import { apiClient } from '../api';
import WordPressView from '../views/WordPress';

const mock = new MockAdapter(apiClient);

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

describe('WordPressView', () => {
  beforeEach(() => {
    mock.reset();
  });

  it('renders blank state and supported upgrade pair', async () => {
    mock.onGet('/v1/wordpress').reply(200, { instances: [] });
    mock.onGet('/v1/wordpress/versions').reply(200, sampleVersions);

    render(<WordPressView />);
    expect(screen.getByText(/Loading WordPress instances/i)).toBeTruthy();

    await waitFor(() => {
      expect(screen.getByText(/No managed WordPress sites yet/i)).toBeTruthy();
    });
    expect(screen.getByTestId('wp-compatibility-card').textContent).toContain('6.6.2 → 6.7.1');
  });

  it('clears secret inputs on install submit and shows error state on failure', async () => {
    mock.onGet('/v1/wordpress').reply(200, { instances: [sampleInstance] });
    mock.onGet('/v1/wordpress/versions').reply(200, sampleVersions);
    mock.onPost('/v1/wordpress').reply(500, { error: { message: 'Provisioning failed' } });

    render(<WordPressView />);
    await waitFor(() => {
      expect(screen.getByText('blog.example.local')).toBeTruthy();
    });

    const domainInput = screen.getByLabelText('Domain') as HTMLInputElement;
    const titleInput = screen.getByLabelText('Site Title') as HTMLInputElement;
    const emailInput = screen.getByLabelText('Admin Email') as HTMLInputElement;
    const adminPassInput = screen.getByLabelText('Admin Password') as HTMLInputElement;
    const dbPassInput = screen.getByLabelText('Database Password') as HTMLInputElement;

    fireEvent.change(domainInput, { target: { value: 'new.example.local' } });
    fireEvent.change(titleInput, { target: { value: 'New Site' } });
    fireEvent.change(emailInput, { target: { value: 'a@example.local' } });
    fireEvent.change(adminPassInput, { target: { value: 'SuperSecret1!' } });
    fireEvent.change(dbPassInput, { target: { value: 'SuperSecret2!' } });

    fireEvent.click(screen.getByRole('button', { name: /Install WordPress/i }));

    await waitFor(() => {
      expect(screen.getByRole('alert')).toBeTruthy();
    });
    expect(adminPassInput.value).toBe('');
    expect(dbPassInput.value).toBe('');
  });
});

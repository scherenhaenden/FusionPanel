import React from 'react';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import '@testing-library/jest-dom';
import {
  PhpSitePoolsPanel,
  ProtectedPhpMyAdminPanel,
} from '../components/Sprint30Panels';
import { api } from '../api';

jest.mock('../api', () => ({
  api: {
    listPhpVersions: jest.fn(),
    updatePhpExtensions: jest.fn(),
    getSitePhpPool: jest.fn(),
    upsertSitePhpPool: jest.fn(),
    deleteSitePhpPool: jest.fn(),
    renderSitePhpPool: jest.fn(),
    getSiteFpmProfiler: jest.fn(),
    listPhpMyAdminSessions: jest.fn(),
    createPhpMyAdminSession: jest.fn(),
    revokePhpMyAdminSession: jest.fn(),
  },
}));

const mockedApi = api as jest.Mocked<typeof api>;

describe('Sprint 30 Panels (PHP-FPM Pools, Extensions, Profiler & Protected phpMyAdmin)', () => {
  beforeEach(() => {
    jest.clearAllMocks();
  });

  it('manages PHP extensions, provisions isolated FPM pool, and inspects profiler', async () => {
    mockedApi.listPhpVersions.mockResolvedValue([
      {
        version: '8.3',
        status: 'active',
        enabled_extensions: ['opcache', 'pdo_mysql'],
        available_extensions: ['opcache', 'pdo_mysql', 'redis', 'intl'],
      },
    ]);
    mockedApi.updatePhpExtensions.mockResolvedValue({
      version: '8.3',
      status: 'active',
      enabled_extensions: ['opcache', 'pdo_mysql', 'redis'],
      available_extensions: ['opcache', 'pdo_mysql', 'redis', 'intl'],
    });
    mockedApi.getSitePhpPool.mockResolvedValue({ pool: null, rendered: null });
    mockedApi.upsertSitePhpPool.mockResolvedValue({
      pool: {
        id: 'pool-1',
        tenant_id: 't-1',
        site_id: 'site-1',
        php_version: '8.3',
        pm_mode: 'dynamic',
        pm_max_children: 12,
        pm_start_servers: 2,
        pm_min_spare_servers: 1,
        pm_max_spare_servers: 4,
        memory_limit_mb: 256,
        max_execution_time_secs: 60,
        upload_max_filesize_mb: 64,
        socket_path: '/run/php/fp-site-1.sock',
        pool_user: 'fp_tenant1',
        pool_group: 'fp_tenant1',
        ini_overrides: {},
        state: 'active',
        created_at: '2026-12-10T00:00:00Z',
        updated_at: '2026-12-10T00:00:00Z',
      },
      rendered: {
        site_id: 'site-1',
        php_version: '8.3',
        socket_path: '/run/php/fp-site-1.sock',
        fpm_pool_conf: '[fp-site-site-1]\nlisten = /run/php/fp-site-1.sock\n',
        nginx_fastcgi_snippet: 'fastcgi_pass unix:/run/php/fp-site-1.sock;\n',
      },
    });
    mockedApi.getSiteFpmProfiler.mockResolvedValue({
      site_id: 'site-1',
      php_version: '8.3',
      pool_name: 'fp-site-site-1',
      pm_mode: 'dynamic',
      active_processes: 2,
      idle_processes: 1,
      total_processes: 3,
      max_children: 12,
      max_children_reached: 0,
      slow_requests: 1,
      memory_per_worker_mb: 46.1,
      slow_log_entries: [
        {
          id: 'slow-1',
          timestamp: '2026-12-10T00:00:00Z',
          duration_ms: 2140,
          script_filename: '/var/www/html/index.php',
          trace: ['mysqli_query()'],
        },
      ],
    });

    render(
      <PhpSitePoolsPanel
        sites={[
          {
            id: 'site-1',
            domain: 'php-app.example.test',
            kind: 'static',
            state: 'active',
            created_at: '2026-12-10T00:00:00Z',
          } as any,
        ]}
      />,
    );

    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'Save Extensions' })).toBeInTheDocument();
    });

    fireEvent.click(screen.getByLabelText('redis'));
    fireEvent.click(screen.getByRole('button', { name: 'Save Extensions' }));
    await waitFor(() => {
      expect(mockedApi.updatePhpExtensions).toHaveBeenCalledWith('8.3', [
        'opcache',
        'pdo_mysql',
        'redis',
      ]);
    });

    fireEvent.click(screen.getByRole('button', { name: 'Provision PHP Pool' }));
    await waitFor(() => {
      expect(mockedApi.upsertSitePhpPool).toHaveBeenCalled();
      expect(screen.getByText(/fastcgi_pass unix:\/run\/php\/fp-site-1\.sock;/)).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole('button', { name: 'Inspect FPM Profiler' }));
    await waitFor(() => {
      expect(screen.getByText(/2140ms/)).toBeInTheDocument();
    });
  });

  it('creates and revokes protected phpMyAdmin sessions', async () => {
    mockedApi.listPhpMyAdminSessions.mockResolvedValue({
      sessions: [
        {
          id: 'sess-1',
          tenant_id: 't-1',
          database_id: 'db-1',
          database_name: 'wp_maria',
          allowed_cidr: '203.0.113.0/24',
          ttl_minutes: 15,
          token_hint: 'pma_1234...abcd',
          launch_token_redacted: true,
          status: 'active',
          expires_at: '2026-12-10T01:00:00Z',
          created_at: '2026-12-10T00:45:00Z',
          revoked_at: null,
          consumed_at: null,
        },
      ],
      audit_logs: [],
    });
    mockedApi.createPhpMyAdminSession.mockResolvedValue({
      session: {
        id: 'sess-1',
        tenant_id: 't-1',
        database_id: 'db-1',
        database_name: 'wp_maria',
        allowed_cidr: '203.0.113.0/24',
        ttl_minutes: 15,
        token_hint: 'pma_1234...abcd',
        launch_token_redacted: true,
        status: 'active',
        expires_at: '2026-12-10T01:00:00Z',
        created_at: '2026-12-10T00:45:00Z',
        revoked_at: null,
        consumed_at: null,
      },
      launch_token: 'pma_secret_once_token',
    });
    mockedApi.revokePhpMyAdminSession.mockResolvedValue({
      id: 'sess-1',
      tenant_id: 't-1',
      database_id: 'db-1',
      database_name: 'wp_maria',
      allowed_cidr: '203.0.113.0/24',
      ttl_minutes: 15,
      token_hint: 'pma_1234...abcd',
      launch_token_redacted: true,
      status: 'revoked',
      expires_at: '2026-12-10T01:00:00Z',
      created_at: '2026-12-10T00:45:00Z',
      revoked_at: '2026-12-10T00:46:00Z',
      consumed_at: null,
    });

    render(
      <ProtectedPhpMyAdminPanel
        databases={[
          {
            id: 'db-1',
            name: 'wp_maria',
            engine: 'mariadb',
            state: 'ready',
            created_at: '2026-12-10T00:00:00Z',
          } as any,
        ]}
      />,
    );

    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'Create Session' })).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole('button', { name: 'Create Session' }));
    await waitFor(() => {
      expect(mockedApi.createPhpMyAdminSession).toHaveBeenCalledWith('db-1', {
        allowed_cidr: '203.0.113.0/24',
        ttl_minutes: 15,
      });
      expect(screen.getByText('pma_secret_once_token')).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole('button', { name: 'Revoke' }));
    await waitFor(() => {
      expect(mockedApi.revokePhpMyAdminSession).toHaveBeenCalledWith('sess-1');
    });
  });
});

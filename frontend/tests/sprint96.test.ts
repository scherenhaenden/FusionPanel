import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/svelte';
import MockAdapter from 'axios-mock-adapter';
import { apiClient } from '$lib/api/client';
import BackupsPage from '../src/routes/backups/+page.svelte';
import FilesPage from '../src/routes/files/+page.svelte';
import CronPage from '../src/routes/cron/+page.svelte';

describe('Sprint 96: Backups, Files, and Cron routes', () => {
  let mock: MockAdapter;

  beforeEach(() => {
    mock = new MockAdapter(apiClient);
  });

  afterEach(() => {
    mock.restore();
    vi.clearAllMocks();
  });

  describe('Backups route', () => {
    it('renders backups with resolved site/database targets and SHA-256 manifest', async () => {
      mock.onGet('/v1/backups').reply(200, {
        backups: [
          {
            id: 'bkp-1',
            archive_key: 'backup-2026-001',
            target: { kind: 'bundle', site_id: 'site-1', database_id: 'db-1' },
            destination_kind: 's3',
            destination_summary: 's3://fusionpanel-backups/prod',
            state: 'ready',
            manifest_sha256: 'abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789',
            last_error: null,
            created_at: '2026-11-17T10:00:00Z',
            updated_at: '2026-11-17T10:01:00Z',
          },
        ],
      });
      mock.onGet('/v1/websites').reply(200, {
        websites: [
          {
            id: 'site-1',
            domain: 'example.com',
            kind: 'static',
            document_root: '/srv/fusionpanel/sites/example.com',
            state: 'active',
            last_error: null,
            created_at: '2026-11-17T09:00:00Z',
            updated_at: '2026-11-17T09:00:00Z',
          },
        ],
      });
      mock.onGet('/v1/databases').reply(200, {
        databases: [{ id: 'db-1', name: 'app_db', engine: 'postgresql', state: 'ready' }],
      });
      mock.onGet('/v1/backups/schedules').reply(200, { schedules: [] });
      mock.onGet('/v1/backups/destinations').reply(200, { destinations: [] });
      mock.onGet('/v1/backups/restic/snapshots').reply(200, { snapshots: [] });
      mock.onGet('/v1/backups/confidence').reply(200, { confidence: null });

      render(BackupsPage);

      await waitFor(() => {
        expect(screen.getByText('backup-2026-001')).toBeInTheDocument();
      });

      expect(screen.getByText('Bundle: example.com + app_db')).toBeInTheDocument();
      expect(screen.getByText('s3://fusionpanel-backups/prod')).toBeInTheDocument();
      expect(screen.getByText('ready')).toBeInTheDocument();
      expect(screen.getByText('abcdef012345...')).toBeInTheDocument();
    });

    it('creates a local bundle backup with Idempotency-Key header', async () => {
      mock.onGet('/v1/backups').reply(200, { backups: [] });
      mock.onGet('/v1/websites').reply(200, {
        websites: [
          {
            id: 'site-1',
            domain: 'alpha.local',
            kind: 'static',
            document_root: '/srv/fusionpanel/sites/alpha.local',
            state: 'active',
            last_error: null,
            created_at: '2026-11-17T09:00:00Z',
            updated_at: '2026-11-17T09:00:00Z',
          },
        ],
      });
      mock.onGet('/v1/databases').reply(200, {
        databases: [{ id: 'db-1', name: 'alpha_db', engine: 'postgresql', state: 'ready' }],
      });
      mock.onGet('/v1/backups/schedules').reply(200, { schedules: [] });
      mock.onGet('/v1/backups/destinations').reply(200, { destinations: [] });
      mock.onGet('/v1/backups/restic/snapshots').reply(200, { snapshots: [] });
      mock.onGet('/v1/backups/confidence').reply(200, { confidence: null });
      mock.onPost('/v1/backups').reply(202, {
        backup: {
          id: 'bkp-2',
          archive_key: 'backup-2026-002',
          target: { kind: 'bundle', site_id: 'site-1', database_id: 'db-1' },
          destination_kind: 'local',
          destination_summary: '/var/backups/fusionpanel',
          state: 'creating',
          manifest_sha256: null,
          last_error: null,
          created_at: '2026-11-17T10:00:00Z',
          updated_at: '2026-11-17T10:00:00Z',
        },
        job: {
          id: 'job-2',
          kind: 'agent_operation',
          state: 'queued',
          payload: {},
          worker_id: null,
          error_text: null,
          created_at: '',
          updated_at: '',
        },
      });

      render(BackupsPage);
      await waitFor(() => expect(screen.getByText('No backups found.')).toBeInTheDocument());

      await fireEvent.click(screen.getByRole('button', { name: 'Backup Now' }));
      await fireEvent.change(screen.getByLabelText('Target Scope'), { target: { value: 'bundle' } });
      await fireEvent.click(screen.getByRole('button', { name: 'Start Backup' }));

      await waitFor(() => {
        expect(mock.history.post.length).toBe(1);
      });

      expect(mock.history.post[0].url).toBe('/v1/backups');
      expect(mock.history.post[0].headers?.['Idempotency-Key']).toBeTruthy();
      expect(JSON.parse(mock.history.post[0].data)).toEqual({
        target: { kind: 'bundle', site_id: 'site-1', database_id: 'db-1' },
        destination: { kind: 'local', base_dir: '/var/backups/fusionpanel' },
      });
    });

    it('restores an S3 backup via RestoreWizard with RESTORE confirmation and Idempotency-Key', async () => {
      mock.onGet('/v1/backups').reply(200, {
        backups: [
          {
            id: 'bkp-s3',
            archive_key: 'backup-s3-001',
            target: { kind: 'site', site_id: 'site-1' },
            destination_kind: 's3',
            destination_summary: 's3://fusionpanel-backups/sprint6',
            state: 'ready',
            manifest_sha256: '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef',
            last_error: null,
            created_at: '2026-11-17T10:00:00Z',
            updated_at: '2026-11-17T10:01:00Z',
          },
        ],
      });
      mock.onGet('/v1/websites').reply(200, {
        websites: [
          {
            id: 'site-1',
            domain: 'restore.local',
            kind: 'static',
            document_root: '/srv/fusionpanel/sites/restore.local',
            state: 'active',
            last_error: null,
            created_at: '2026-11-17T09:00:00Z',
            updated_at: '2026-11-17T09:00:00Z',
          },
        ],
      });
      mock.onGet('/v1/databases').reply(200, { databases: [] });
      mock.onGet('/v1/backups/schedules').reply(200, { schedules: [] });
      mock.onGet('/v1/backups/destinations').reply(200, { destinations: [] });
      mock.onGet('/v1/backups/restic/snapshots').reply(200, { snapshots: [] });
      mock.onGet('/v1/backups/confidence').reply(200, { confidence: null });
      mock.onPost('/v1/backups/bkp-s3/restore').reply(202, {
        backup: {
          id: 'bkp-s3',
          archive_key: 'backup-s3-001',
          target: { kind: 'site', site_id: 'site-1' },
          destination_kind: 's3',
          destination_summary: 's3://fusionpanel-backups/sprint6',
          state: 'restoring',
          manifest_sha256: '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef',
          last_error: null,
          created_at: '2026-11-17T10:00:00Z',
          updated_at: '2026-11-17T10:02:00Z',
        },
        job: {
          id: 'job-restore-1',
          kind: 'agent_operation',
          state: 'queued',
          payload: {},
          worker_id: null,
          error_text: null,
          created_at: '',
          updated_at: '',
        },
      });

      render(BackupsPage);
      await waitFor(() => expect(screen.getByText('backup-s3-001')).toBeInTheDocument());

      await fireEvent.click(screen.getByRole('button', { name: 'Restore' }));
      expect(screen.getByText('Restore Backup Archive')).toBeInTheDocument();

      await fireEvent.input(screen.getByLabelText('S3 Endpoint'), {
        target: { value: 'http://minio:9000' },
      });
      await fireEvent.input(screen.getByLabelText('Access Key'), {
        target: { value: 'minioadmin' },
      });
      await fireEvent.input(screen.getByLabelText('Secret Key'), {
        target: { value: 'minioadmin' },
      });
      await fireEvent.input(screen.getByPlaceholderText('RESTORE'), {
        target: { value: 'RESTORE' },
      });

      await fireEvent.click(screen.getByRole('button', { name: 'Confirm Restore' }));

      await waitFor(() => {
        expect(mock.history.post.length).toBe(1);
      });

      expect(mock.history.post[0].url).toBe('/v1/backups/bkp-s3/restore');
      expect(mock.history.post[0].headers?.['Idempotency-Key']).toBeTruthy();
      expect(JSON.parse(mock.history.post[0].data)).toEqual({
        destination: {
          kind: 's3',
          endpoint: 'http://minio:9000',
          bucket: 'fusionpanel-backups',
          region: 'us-east-1',
          access_key: 'minioadmin',
          secret_key: 'minioadmin',
          prefix: 'sprint6',
        },
      });
    });

    it('renders backup schedules and supports independent restore target input', async () => {
      mock.onGet('/v1/backups').reply(200, {
        backups: [
          {
            id: 'bkp-2',
            archive_key: 'backup-2026-002',
            target: { kind: 'database', database_id: 'db-1' },
            destination_kind: 'local',
            destination_summary: '/var/backups/fp',
            state: 'ready',
            manifest_sha256: 'a'.repeat(64),
            last_error: null,
            created_at: '2026-12-05T10:00:00Z',
            updated_at: '2026-12-05T10:01:00Z',
          },
        ],
      });
      mock.onGet('/v1/backups/schedules').reply(200, {
        schedules: [
          {
            id: 'sched-1',
            tenant_id: 'ten-1',
            name: 'nightly-pg',
            cron_expr: '0 2 * * *',
            timezone: 'UTC',
            target: { kind: 'database' },
            destination_kind: 'local',
            destination_summary: '/var/backups/fp',
            retention_count: 5,
            overlap_policy: 'skip',
            enabled: true,
            last_run_at: null,
            next_run_at: '2026-12-06T02:00:00Z',
            last_status: 'idle',
            last_error: null,
            active_job_id: null,
            created_at: '2026-12-05T10:00:00Z',
            updated_at: '2026-12-05T10:00:00Z',
          },
        ],
      });
      mock.onGet('/v1/websites').reply(200, { websites: [] });
      mock.onGet('/v1/databases').reply(200, { databases: [] });
      mock.onGet('/v1/backups/destinations').reply(200, { destinations: [] });
      mock.onGet('/v1/backups/restic/snapshots').reply(200, { snapshots: [] });
      mock.onGet('/v1/backups/confidence').reply(200, { confidence: null });
      mock.onPost('/v1/backups/bkp-2/restore').reply(202, {
        backup: { id: 'bkp-2', state: 'restoring' },
        job: { id: 'job-r2', state: 'pending' },
      });

      render(BackupsPage);
      await waitFor(() => {
        expect(screen.getByText('nightly-pg')).toBeInTheDocument();
        expect(screen.getByText('keep 5')).toBeInTheDocument();
      });

      await fireEvent.click(screen.getByRole('button', { name: /Restore/i }));
      await fireEvent.input(screen.getByLabelText(/Independent Database Name/i), {
        target: { value: 'appdb_restored' },
      });
      await fireEvent.input(screen.getByLabelText(/Type RESTORE to confirm/i), {
        target: { value: 'RESTORE' },
      });
      await fireEvent.click(screen.getByRole('button', { name: /Confirm Restore/i }));

      await waitFor(() => {
        const postReq = mock.history.post.find((r) => r.url === '/v1/backups/bkp-2/restore');
        expect(postReq).toBeTruthy();
        expect(JSON.parse(postReq!.data)).toEqual({ target_database_name: 'appdb_restored' });
      });
    });

    it('renders multi-destination Restic targets, snapshots, and restore confidence', async () => {
      mock.onGet('/v1/backups').reply(200, { backups: [] });
      mock.onGet('/v1/websites').reply(200, { websites: [] });
      mock.onGet('/v1/databases').reply(200, { databases: [] });
      mock.onGet('/v1/backups/schedules').reply(200, { schedules: [] });
      mock.onGet('/v1/backups/destinations').reply(200, {
        destinations: [
          {
            id: 'dest-1',
            tenant_id: 'ten-1',
            name: 'B2 Offsite',
            kind: 'b2',
            endpoint: 'b2://bucket-1',
            bucket_or_path: '/restic',
            username: null,
            has_secret: true,
            restic_enabled: true,
            restic_repo: 'b2:bucket-1:/restic',
            has_restic_password: true,
            enabled: true,
            last_verified_at: null,
            last_status: 'verified',
            created_at: '2026-12-07T10:00:00Z',
          },
        ],
      });
      mock.onGet('/v1/backups/restic/snapshots').reply(200, {
        snapshots: [
          {
            id: 'snap-1',
            tenant_id: 'ten-1',
            destination_id: 'dest-1',
            site_id: null,
            snapshot_tag: 'pre-update-v2',
            pre_update: true,
            encrypted: true,
            checksum_sha256: 'abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789',
            size_bytes: 4096,
            status: 'verified',
            created_at: '2026-12-07T10:05:00Z',
          },
        ],
      });
      mock.onGet('/v1/backups/confidence').reply(200, {
        confidence: {
          total_snapshots: 1,
          verified_snapshots: 1,
          failed_snapshots: 0,
          restore_verifications: 1,
          confidence_percent: 100,
          last_verified_at: '2026-12-07T10:06:00Z',
          recent_verifications: [],
        },
      });
      mock.onPost('/v1/backups/restic/snapshots/snap-1/restore').reply(200, {
        verification: {
          id: 'ver-1',
          tenant_id: 'ten-1',
          snapshot_id: 'snap-1',
          target_domain: 'staging.example.com',
          checksum_ok: true,
          restore_ok: true,
          notes: 'ok',
          verified_at: '2026-12-07T10:07:00Z',
        },
        source_untouched: true,
      });

      render(BackupsPage);

      await waitFor(() => {
        expect(screen.getAllByText('B2 Offsite').length).toBeGreaterThan(0);
        expect(screen.getByText('pre-update-v2')).toBeInTheDocument();
        expect(screen.getByText(/Restore Confidence:/)).toBeInTheDocument();
      });

      await fireEvent.click(screen.getByRole('button', { name: 'Cross-Domain Restore' }));
      await waitFor(() => {
        expect(screen.getByText(/Cross-domain restore verified to staging\.example\.com/)).toBeInTheDocument();
      });
    });
  });

  describe('Files route', () => {
    it('lists, reads, writes files and surfaces path traversal errors', async () => {
      mock.onGet('/v1/websites').reply(200, {
        websites: [
          {
            id: 'site-1',
            domain: 'files.example.com',
            kind: 'static',
            document_root: '/srv/fusionpanel/sites/files.example.com',
            state: 'active',
            last_error: null,
            created_at: '2026-11-17T15:00:00Z',
            updated_at: '2026-11-17T15:00:00Z',
          },
        ],
      });
      mock.onGet('/v1/files/site-1/list').reply(200, {
        entries: [{ name: 'index.html', path: 'index.html', kind: 'file', size: 12 }],
      });
      mock.onGet('/v1/files/site-1/read').reply(200, {
        path: 'index.html',
        content: '<h1>hello</h1>',
      });
      mock.onPut('/v1/files/site-1/write').reply((config) => {
        const body = JSON.parse(config.data as string);
        if (body.path.includes('..')) {
          return [400, { error: 'invalid_path', message: 'path traversal is not allowed' }];
        }
        return [200, { path: body.path, size: body.content.length }];
      });

      render(FilesPage);

      await waitFor(() => {
        expect(screen.getByText('index.html')).toBeInTheDocument();
      });

      await fireEvent.click(screen.getByText('index.html'));
      await waitFor(() => {
        expect(screen.getByLabelText('File Content')).toHaveValue('<h1>hello</h1>');
      });

      await fireEvent.input(screen.getByLabelText('File Path'), {
        target: { value: '../escape.txt' },
      });
      await fireEvent.click(screen.getByRole('button', { name: 'Save File' }));

      await waitFor(() => {
        expect(screen.getByRole('alert')).toHaveTextContent('path traversal is not allowed');
      });
    });

    it('supports directory navigation, rename, and delete', async () => {
      mock.onGet('/v1/websites').reply(200, {
        websites: [
          {
            id: 'site-1',
            domain: 'files.example.com',
            kind: 'static',
            document_root: '/srv/fusionpanel/sites/files.example.com',
            state: 'active',
            last_error: null,
            created_at: '2026-11-17T15:00:00Z',
            updated_at: '2026-11-17T15:00:00Z',
          },
        ],
      });
      mock.onGet('/v1/files/site-1/list').reply((config) => {
        if (config.params?.path === 'assets') {
          return [200, { entries: [{ name: 'app.css', path: 'assets/app.css', kind: 'file', size: 24 }] }];
        }
        return [200, { entries: [{ name: 'assets', path: 'assets', kind: 'dir', size: 0 }] }];
      });
      mock.onPost('/v1/files/site-1/rename').reply(200, {
        from: 'assets/app.css',
        to: 'assets/main.css',
      });
      mock.onDelete('/v1/files/site-1/delete').reply(200, {});

      render(FilesPage);

      await waitFor(() => {
        expect(screen.getByText('assets')).toBeInTheDocument();
      });

      await fireEvent.click(screen.getByText('assets'));
      await waitFor(() => {
        expect(screen.getByText('app.css')).toBeInTheDocument();
      });

      await fireEvent.click(screen.getByRole('button', { name: 'Rename app.css' }));
      await fireEvent.input(screen.getByLabelText('New path'), {
        target: { value: 'assets/main.css' },
      });
      await fireEvent.click(screen.getByRole('button', { name: 'Apply Rename' }));

      await waitFor(() => {
        expect(screen.getByRole('status')).toHaveTextContent('Renamed assets/app.css to assets/main.css');
      });

      await fireEvent.click(screen.getByRole('button', { name: 'Delete app.css' }));
      await waitFor(() => {
        expect(screen.getByRole('status')).toHaveTextContent('Deleted assets/app.css');
      });

      await fireEvent.click(screen.getByRole('button', { name: 'Up' }));
      await waitFor(() => {
        expect(screen.getByText('assets')).toBeInTheDocument();
      });
    });
  });

  describe('Cron route', () => {
    it('creates, runs now, and deletes cron jobs', async () => {
      const jobs = [
        {
          id: 'cron-1',
          tenant_id: 'tenant-1',
          name: 'heartbeat',
          schedule: '* * * * *',
          command: 'echo ok',
          enabled: true,
          state: 'ready',
          last_run_at: null,
          last_run_status: null,
          last_error: null,
          created_at: '2026-11-17T15:00:00Z',
          updated_at: '2026-11-17T15:00:00Z',
        },
      ];

      mock.onGet('/v1/cron').reply(() => [200, { cron_jobs: jobs }]);
      mock.onPost('/v1/cron').reply(202, {
        cron_job: {
          ...jobs[0],
          id: 'cron-2',
          name: 'nightly',
        },
        job: { id: 'job-1', status: 'queued' },
      });
      mock.onPost('/v1/cron/cron-1/run').reply(202, {
        cron_job: jobs[0],
        job: { id: 'job-2', status: 'queued' },
      });
      mock.onDelete('/v1/cron/cron-1').reply(202, {
        cron_job: { ...jobs[0], state: 'deleting' },
        job: { id: 'job-3', status: 'queued' },
      });

      render(CronPage);

      await waitFor(() => {
        expect(screen.getByText('heartbeat')).toBeInTheDocument();
      });

      await fireEvent.click(screen.getByRole('button', { name: /New Cron Job/i }));
      await fireEvent.input(screen.getByLabelText('Name'), { target: { value: 'nightly' } });
      await fireEvent.input(screen.getByLabelText('Command'), { target: { value: 'echo nightly' } });
      await fireEvent.click(screen.getByRole('button', { name: 'Create Cron Job' }));

      await waitFor(() => {
        expect(mock.history.post.some((req) => req.url === '/v1/cron')).toBe(true);
        expect(screen.queryByRole('button', { name: 'Create Cron Job' })).not.toBeInTheDocument();
        expect(screen.getByRole('button', { name: /Run Now/i })).not.toBeDisabled();
      });

      await fireEvent.click(screen.getByRole('button', { name: /Run Now/i }));
      await waitFor(() => {
        expect(mock.history.post.some((req) => req.url === '/v1/cron/cron-1/run')).toBe(true);
        expect(screen.getByRole('button', { name: /Delete/i })).not.toBeDisabled();
      });

      await fireEvent.click(screen.getByRole('button', { name: /Delete/i }));
      await waitFor(() => {
        expect(mock.history.delete.some((req) => req.url === '/v1/cron/cron-1')).toBe(true);
      });
    });

    it('displays error alert when loading cron jobs fails', async () => {
      mock.onGet('/v1/cron').reply(500, { message: 'cron daemon unavailable' });

      render(CronPage);

      await waitFor(() => {
        expect(screen.getByRole('alert')).toHaveTextContent('cron daemon unavailable');
      });
    });
  });
});

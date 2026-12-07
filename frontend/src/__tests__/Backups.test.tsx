import React from 'react';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import '@testing-library/jest-dom';
import MockAdapter from 'axios-mock-adapter';
import { BackupsView } from '../views/Backups';
import { apiClient } from '../api/client';

describe('BackupsView (Unit Evidence)', () => {
  let mock: MockAdapter;

  beforeEach(() => {
    mock = new MockAdapter(apiClient);
  });

  afterEach(() => {
    mock.restore();
    jest.clearAllMocks();
  });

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

    render(<BackupsView />);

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

    render(<BackupsView />);
    await waitFor(() => expect(screen.getByText('No backups found.')).toBeInTheDocument());

    fireEvent.click(screen.getByRole('button', { name: 'Backup Now' }));
    fireEvent.change(screen.getByLabelText('Target Scope'), { target: { value: 'bundle' } });
    fireEvent.click(screen.getByRole('button', { name: 'Start Backup' }));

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

    render(<BackupsView />);
    await waitFor(() => expect(screen.getByText('backup-s3-001')).toBeInTheDocument());

    fireEvent.click(screen.getByRole('button', { name: 'Restore' }));
    expect(screen.getByText('Restore Backup Archive')).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText('S3 Endpoint'), {
      target: { value: 'http://minio:9000' },
    });
    fireEvent.change(screen.getByLabelText('Access Key'), {
      target: { value: 'minioadmin' },
    });
    fireEvent.change(screen.getByLabelText('Secret Key'), {
      target: { value: 'minioadmin' },
    });
    fireEvent.change(screen.getByPlaceholderText('RESTORE'), {
      target: { value: 'RESTORE' },
    });

    fireEvent.click(screen.getByRole('button', { name: 'Confirm Restore' }));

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
    mock.onPost('/v1/backups/bkp-2/restore').reply(202, {
      backup: { id: 'bkp-2', state: 'restoring' },
      job: { id: 'job-r2', state: 'pending' },
    });

    render(<BackupsView />);
    await waitFor(() => {
      expect(screen.getByText('nightly-pg')).toBeInTheDocument();
      expect(screen.getByText('keep 5')).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole('button', { name: /Restore/i }));
    fireEvent.change(screen.getByLabelText(/Independent Database Name/i), {
      target: { value: 'appdb_restored' },
    });
    fireEvent.change(screen.getByLabelText(/Type RESTORE to confirm/i), {
      target: { value: 'RESTORE' },
    });
    fireEvent.click(screen.getByRole('button', { name: /Confirm Restore/i }));

    await waitFor(() => {
      const postReq = mock.history.post.find((r) => r.url === '/v1/backups/bkp-2/restore');
      expect(postReq).toBeTruthy();
      expect(JSON.parse(postReq!.data)).toEqual({ target_database_name: 'appdb_restored' });
    });
  });

  it('renders multi-destination Restic targets, snapshots, and restore confidence (Sprint 26)', async () => {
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

    render(<BackupsView />);

    await waitFor(() => {
      expect(screen.getAllByText('B2 Offsite').length).toBeGreaterThan(0);
      expect(screen.getByText('pre-update-v2')).toBeInTheDocument();
      expect(screen.getByText(/Restore Confidence:/)).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole('button', { name: 'Cross-Domain Restore' }));
    await waitFor(() => {
      expect(screen.getByText(/Cross-domain restore verified to staging\.example\.com/)).toBeInTheDocument();
    });
  });
});

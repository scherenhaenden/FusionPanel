import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest';
import { tick } from 'svelte';
import { render, screen, fireEvent, waitFor, within } from '@testing-library/svelte';
import { api } from '$lib/api';
import type { JobRecord, NodeRecord } from '$lib/types';
import NodesPage from '../src/routes/nodes/+page.svelte';
import JobsPage from '../src/routes/jobs/+page.svelte';
import Sprint27Panels from '$lib/components/Sprint27Panels.svelte';
import Sprint28Panels from '$lib/components/Sprint28Panels.svelte';
import Sprint29Panels from '$lib/components/Sprint29Panels.svelte';
import Sprint30Panels from '$lib/components/Sprint30Panels.svelte';
import Sprint31Panels from '$lib/components/Sprint31Panels.svelte';
import Sprint32Panels from '$lib/components/Sprint32Panels.svelte';
import Sprint33Panels from '$lib/components/Sprint33Panels.svelte';

const baseNode: NodeRecord = {
  node_id: 'node-1',
  name: 'local-node',
  state: 'online',
  created_at: '2026-11-15T12:00:00Z',
  last_heartbeat: '2026-11-15T12:01:00Z',
};

const baseJob: JobRecord = {
  id: 'job-1',
  kind: 'agent_operation',
  payload: { operation: 'system.info', payload: {} },
  state: 'succeeded',
  worker_id: 'node-1',
  error_text: null,
  created_at: '2026-11-15T12:00:00Z',
  updated_at: '2026-11-15T12:01:00Z',
};

describe('Nodes route', () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    vi.spyOn(api, 'getHaClusterState').mockResolvedValue({
      peers: [],
      quorum: { total_peers: 1, healthy_peers: 1, quorum_needed: 1, quorum_met: true, leader_peer_id: 'p1' },
    } as never);
    vi.spyOn(api, 'listPlacementProfiles').mockResolvedValue([]);
    vi.spyOn(api, 'listWorkloadPlacements').mockResolvedValue([]);
    vi.spyOn(api, 'listWorkloadTransfers').mockResolvedValue([]);
    vi.spyOn(api, 'listProvisioningTransactions').mockResolvedValue([]);
  });

  it('shows registered node status, heartbeat, and eligibility actions', async () => {
    vi.spyOn(api, 'getNodes').mockResolvedValue([baseNode]);
    const eligSpy = vi.spyOn(api, 'setNodeEligibility').mockResolvedValue(undefined);
    const revokeSpy = vi.spyOn(api, 'revokeNode').mockResolvedValue(undefined);

    render(NodesPage);

    expect(await screen.findByText('local-node')).toBeInTheDocument();
    expect(screen.getByText('online')).toBeInTheDocument();
    expect(screen.getByText('node-1')).toBeInTheDocument();

    await fireEvent.click(screen.getByRole('button', { name: 'Drain' }));
    await waitFor(() => expect(eligSpy).toHaveBeenCalledWith('node-1', false));

    await fireEvent.click(screen.getByRole('button', { name: 'Revoke' }));
    await waitFor(() => expect(revokeSpy).toHaveBeenCalledWith('node-1'));
  });

  it('shows a node API error and permits a retry', async () => {
    vi.spyOn(api, 'getNodes')
      .mockRejectedValueOnce({ response: { data: { error: { message: 'Node API unavailable' } } } })
      .mockResolvedValueOnce([]);

    render(NodesPage);

    expect(await screen.findByRole('alert')).toHaveTextContent('Node API unavailable');
    expect(screen.queryByText('No nodes registered yet.')).not.toBeInTheDocument();

    await fireEvent.click(screen.getByRole('button', { name: 'Retry' }));
    expect(await screen.findByText('No nodes registered yet.')).toBeInTheDocument();
  });
});

describe('Jobs route', () => {
  beforeEach(() => {
    vi.restoreAllMocks();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it('does not show an empty job history when the initial request fails', async () => {
    vi.spyOn(api, 'getJobs').mockRejectedValue(new Error('Job API unavailable'));

    render(JobsPage);

    expect(await screen.findByRole('alert')).toHaveTextContent('Job API unavailable');
    expect(screen.queryByText('No jobs yet.')).not.toBeInTheDocument();
  });

  it('queues a system info job and displays returned status and logs', async () => {
    vi.spyOn(api, 'getJobs').mockResolvedValue([baseJob]);
    const createSpy = vi.spyOn(api, 'createSystemInfoJob').mockResolvedValue(baseJob);
    const getJobSpy = vi.spyOn(api, 'getJob').mockResolvedValue(baseJob);
    const getLogsSpy = vi.spyOn(api, 'getJobLogs').mockResolvedValue([
      { sequence: 1, stream: 'stdout', text: 'System information collected', created_at: baseJob.updated_at },
    ]);

    render(JobsPage);

    await waitFor(() => expect(api.getJobs).toHaveBeenCalled());
    await fireEvent.click(screen.getByRole('button', { name: 'Run System Info Job' }));

    expect(await screen.findByText('System information collected')).toBeInTheDocument();
    expect(createSpy).toHaveBeenCalledTimes(1);
    expect(getJobSpy).toHaveBeenCalledWith('job-1');
    expect(getLogsSpy).toHaveBeenCalledWith('job-1');
    expect(screen.getAllByText('succeeded').length).toBeGreaterThan(0);
  });

  it('reports enqueue failures instead of showing a completed job', async () => {
    vi.spyOn(api, 'getJobs').mockResolvedValue([]);
    vi.spyOn(api, 'createSystemInfoJob').mockRejectedValue({
      response: { data: { error: { message: 'Agent API unavailable' } } },
    });
    const getJobSpy = vi.spyOn(api, 'getJob');

    render(JobsPage);

    await fireEvent.click(screen.getByRole('button', { name: 'Run System Info Job' }));

    expect(await screen.findByRole('alert')).toHaveTextContent('Agent API unavailable');
    expect(getJobSpy).not.toHaveBeenCalled();
  });

  it('retries transient job detail failures and updates history status', async () => {
    const queuedJob: JobRecord = { ...baseJob, state: 'queued', worker_id: null };
    vi.spyOn(api, 'getJobs').mockResolvedValue([queuedJob]);
    const getJobSpy = vi
      .spyOn(api, 'getJob')
      .mockRejectedValueOnce(new Error('Temporary API error'))
      .mockResolvedValueOnce(baseJob);
    vi.spyOn(api, 'getJobLogs').mockResolvedValue([]);

    vi.useFakeTimers();
    render(JobsPage);

    await vi.advanceTimersByTimeAsync(0);
    await tick();

    await fireEvent.click(screen.getByRole('button', { name: 'View details' }));
    await vi.advanceTimersByTimeAsync(0);
    await tick();

    expect(screen.getByRole('alert')).toHaveTextContent('Temporary API error');

    await vi.advanceTimersByTimeAsync(5000);
    await tick();
    expect(getJobSpy).toHaveBeenCalledTimes(2);
    expect(screen.getByRole('row', { name: /job-1/ })).toHaveTextContent('succeeded');
  });

  it('clears previous job logs when another job detail request fails', async () => {
    const secondJob: JobRecord = { ...baseJob, id: 'job-2' };
    vi.spyOn(api, 'getJobs').mockResolvedValue([baseJob, secondJob]);
    vi.spyOn(api, 'getJob').mockImplementation(async (jobId) => {
      if (jobId === baseJob.id) return baseJob;
      throw new Error('Job details unavailable');
    });
    vi.spyOn(api, 'getJobLogs').mockImplementation(async (jobId) => {
      if (jobId === baseJob.id) {
        return [{ sequence: 1, stream: 'stdout', text: 'previous job log', created_at: baseJob.updated_at }];
      }
      throw new Error('Job logs unavailable');
    });

    render(JobsPage);

    const detailButtons = await screen.findAllByRole('button', { name: 'View details' });
    await fireEvent.click(detailButtons[0]);
    expect(await screen.findByText('previous job log')).toBeInTheDocument();

    const secondJobRow = screen.getByRole('row', { name: /job-2/ });
    await fireEvent.click(within(secondJobRow).getByRole('button', { name: 'View details' }));

    expect(await screen.findByRole('alert')).toHaveTextContent('Job details unavailable');
    expect(screen.queryByText('previous job log')).not.toBeInTheDocument();
    expect(screen.queryByText('No logs have been reported for this job.')).not.toBeInTheDocument();
  });
});

describe('Sprint27Panels.svelte', () => {
  beforeEach(() => {
    vi.restoreAllMocks();
  });

  it('inspects schema and runs read-only SQL query', async () => {
    vi.spyOn(api, 'getDatabaseSchema').mockResolvedValue({
      database_id: 'db-1',
      tables: [{ table_name: 'users', columns: [] }],
    } as never);
    vi.spyOn(api, 'runReadonlyDatabaseQuery').mockResolvedValue({
      columns: ['id'],
      rows: [{ id: 1 }],
      row_count: 1,
    } as never);

    render(Sprint27Panels, {
      props: {
        panel: 'database',
        databases: [{ id: 'db-1', name: 'app_db', engine: 'postgresql', state: 'ready', created_at: '' } as never],
      },
    });

    await fireEvent.click(screen.getByRole('button', { name: 'Inspect Schema' }));
    expect(await screen.findByText(/Tables \(1\): users/)).toBeInTheDocument();

    await fireEvent.click(screen.getByRole('button', { name: 'Run Read-Only' }));
    expect(await screen.findByText(/"id": 1/)).toBeInTheDocument();
  });

  it('signs DNS zone, rolls over key, and manages templates', async () => {
    vi.spyOn(api, 'listDnsTemplates').mockResolvedValue([
      { id: 'tpl-1', name: 'Basic Web', records: [], created_at: '' },
    ] as never);
    vi.spyOn(api, 'listDnssecKeys').mockResolvedValue([]);
    vi.spyOn(api, 'signDnsZone').mockResolvedValue({
      id: 'k1',
      zone_id: 'z1',
      algorithm: 'ECDSAP256SHA256',
      key_tag: 12345,
      state: 'active',
    } as never);
    vi.spyOn(api, 'applyDnsTemplate').mockResolvedValue({ records_count: 3 } as never);

    render(Sprint27Panels, {
      props: {
        panel: 'dnssec',
        zones: [{ id: 'z1', domain: 'example.com', state: 'ready', records: [] } as never],
      },
    });

    await fireEvent.click(await screen.findByRole('button', { name: 'Sign Zone (DNSSEC)' }));
    expect(await screen.findByText('Zone signed (tag 12345).')).toBeInTheDocument();

    await fireEvent.click(await screen.findByRole('button', { name: 'Apply: Basic Web' }));
    expect(await screen.findByText('Applied Basic Web (3 records).')).toBeInTheDocument();
  });

  it('updates mail security policy', async () => {
    vi.spyOn(api, 'getMailPolicy').mockResolvedValue({
      domain_id: 'm1',
      rspamd_enabled: true,
      spam_reject_score: 15,
      greylist_enabled: true,
      relay_host: 'smtp.relay.test',
      webmail_url: 'https://webmail.test',
    } as never);
    vi.spyOn(api, 'listMailLogs').mockResolvedValue([]);
    const updateSpy = vi.spyOn(api, 'updateMailPolicy').mockResolvedValue({
      domain_id: 'm1',
      rspamd_enabled: true,
      spam_reject_score: 15,
      greylist_enabled: true,
      relay_host: 'smtp.relay.test',
      webmail_url: 'https://webmail.test',
    } as never);

    render(Sprint27Panels, {
      props: {
        panel: 'mail',
        domains: [{ id: 'm1', domain: 'example.com' } as never],
      },
    });

    await fireEvent.click(await screen.findByRole('button', { name: 'Save Mail Policy' }));
    await waitFor(() => expect(updateSpy).toHaveBeenCalled());
    expect(await screen.findByText('Mail security & relay policy saved.')).toBeInTheDocument();
  });
});

describe('Sprint28Panels.svelte', () => {
  beforeEach(() => {
    vi.restoreAllMocks();
  });

  it('manages resellers and white-label branding', async () => {
    vi.spyOn(api, 'listResellers').mockResolvedValue([
      { id: 'r1', name: 'PartnerOne', contact_email: 'p@test.io', tier: 1, used_sites: 2, max_sites: 25 } as never,
    ]);
    vi.spyOn(api, 'getWhiteLabelProfile').mockResolvedValue({
      brand_name: 'FusionPanel',
      primary_color: '#2563eb',
      logo_url: null,
      custom_domain: null,
      footer_text: null,
    } as never);
    vi.spyOn(api, 'updateWhiteLabelProfile').mockResolvedValue({
      brand_name: 'PartnerPanel',
      primary_color: '#10b981',
      logo_url: null,
      custom_domain: null,
      footer_text: null,
    } as never);

    render(Sprint28Panels, { props: { panel: 'resellers' } });

    expect(await screen.findByText('PartnerOne')).toBeInTheDocument();
    await fireEvent.click(screen.getByRole('button', { name: 'Save Branding' }));
    expect(await screen.findByText('White-label branding saved.')).toBeInTheDocument();
  });

  it('opens SSH session, runs systemd action, and triggers OS dry-run', async () => {
    vi.spyOn(api, 'listSshSessions').mockResolvedValue([
      { id: 's1', target_host: 'node-1.internal', target_user: 'deploy', status: 'open' } as never,
    ]);
    vi.spyOn(api, 'listSystemdServices').mockResolvedValue({
      services: [{ unit: 'nginx.service', active_state: 'active', sub_state: 'running' }],
    } as never);
    vi.spyOn(api, 'listOsUpdates').mockResolvedValue({
      packages: [{ name: 'openssl', status: 'pending' }],
      jobs: [],
    } as never);
    vi.spyOn(api, 'execSshCommand').mockResolvedValue({ output: 'up 10 days' } as never);
    vi.spyOn(api, 'listSshAudit').mockResolvedValue([{ id: 'a1' }] as never);
    vi.spyOn(api, 'runOsUpdates').mockResolvedValue({
      packages: [],
      job: { id: 'os-1', mode: 'dry_run', status: 'completed' },
    } as never);

    render(Sprint28Panels, { props: { panel: 'ssh' } });

    expect(await screen.findByText('nginx.service')).toBeInTheDocument();
    await fireEvent.click(screen.getByRole('button', { name: 'Run Jailed' }));
    expect(await screen.findByText('up 10 days')).toBeInTheDocument();

    await fireEvent.click(screen.getByRole('button', { name: 'Pre-Check (Dry Run)' }));
    expect(await screen.findByText(/Jobs run: 1/)).toBeInTheDocument();
  });

  it('exports HCL and runs IaC dry-run plan', async () => {
    vi.spyOn(api, 'listCarePlans').mockResolvedValue([]);
    vi.spyOn(api, 'listMonthlyReports').mockResolvedValue([]);
    vi.spyOn(api, 'exportIac').mockResolvedValue({ hcl: 'resource "fp_site" "app" {}' } as never);
    vi.spyOn(api, 'planIac').mockResolvedValue({ summary: 'Plan: 1 to add, 0 to change.' } as never);

    render(Sprint28Panels, { props: { panel: 'iac' } });

    await fireEvent.click(screen.getByRole('button', { name: 'Export HCL' }));
    expect(await screen.findByText('resource "fp_site" "app" {}')).toBeInTheDocument();

    await fireEvent.click(screen.getByRole('button', { name: 'Dry-Run Plan' }));
    expect(await screen.findByText('Plan: 1 to add, 0 to change.')).toBeInTheDocument();
  });
});

describe('Sprint29Panels.svelte', () => {
  beforeEach(() => {
    vi.restoreAllMocks();
  });

  it('adds HA peer and runs failover rehearsal', async () => {
    vi.spyOn(api, 'getHaClusterState').mockResolvedValue({
      peers: [
        { peer_id: 'p1', name: 'cp-1', endpoint: 'https://cp-1:8443', role: 'leader', priority: 100, healthy: true, fenced: false },
        { peer_id: 'p2', name: 'cp-2', endpoint: 'https://cp-2:8443', role: 'follower', priority: 90, healthy: true, fenced: false },
      ],
      quorum: { total_peers: 2, healthy_peers: 2, quorum_met: true, leader_peer_id: 'p1' },
      failover_history: [],
    } as never);
    vi.spyOn(api, 'triggerHaFailover').mockResolvedValue({
      event: { rehearsal: true, new_leader_id: 'p2' },
    } as never);

    render(Sprint29Panels, { props: { panel: 'ha' } });

    expect(await screen.findByText('Quorum: 2/2 (Met)')).toBeInTheDocument();
    await fireEvent.click(screen.getByRole('button', { name: 'Failover Rehearsal' }));
    expect(await screen.findByText('Failover rehearsal promoted peer p2.')).toBeInTheDocument();
  });

  it('evaluates container autoscaling', async () => {
    vi.spyOn(api, 'getContainerAutoscale').mockResolvedValue({ policy: null, events: [] } as never);
    vi.spyOn(api, 'evaluateContainerAutoscale').mockResolvedValue({
      policy: { current_replicas: 3 },
      event: { event_id: 'e1', action: 'scale_out', previous_replicas: 1, desired_replicas: 3, reason: 'CPU > 70%' },
    } as never);

    render(Sprint29Panels, {
      props: {
        panel: 'autoscale',
        containers: [{ id: 'c1', name: 'web-worker', state: 'running' } as never],
      },
    });

    await fireEvent.click(await screen.findByRole('button', { name: 'Evaluate Scaling' }));
    expect(await screen.findByText(/Evaluated: scale_out \(1 -> 3 replicas\)/)).toBeInTheDocument();
  });
});

describe('Sprint30Panels.svelte', () => {
  beforeEach(() => {
    vi.restoreAllMocks();
  });

  it('updates PHP extensions and provisions PHP-FPM pool', async () => {
    vi.spyOn(api, 'listPhpVersions').mockResolvedValue([
      { version: '8.3', status: 'active', available_extensions: ['opcache', 'gd'], enabled_extensions: ['opcache'] },
    ] as never);
    vi.spyOn(api, 'getSitePhpPool').mockResolvedValue({ pool: null, rendered: null } as never);
    vi.spyOn(api, 'updatePhpExtensions').mockResolvedValue({
      version: '8.3',
      status: 'active',
      available_extensions: ['opcache', 'gd'],
      enabled_extensions: ['opcache', 'gd'],
    } as never);
    vi.spyOn(api, 'upsertSitePhpPool').mockResolvedValue({
      pool: { pool_user: 'www-app', socket_path: '/run/php/app.sock' },
      rendered: { fpm_pool_conf: '[app]\nuser = www-app', nginx_fastcgi_snippet: 'fastcgi_pass unix:/run/php/app.sock;' },
    } as never);

    render(Sprint30Panels, {
      props: {
        panel: 'php',
        sites: [{ id: 'site-1', domain: 'php.example.test', kind: 'static' } as never],
      },
    });

    await fireEvent.click(await screen.findByRole('button', { name: 'Save Extensions' }));
    expect(await screen.findByText('Saved extensions for PHP 8.3.')).toBeInTheDocument();

    await fireEvent.click(screen.getByRole('button', { name: 'Provision PHP Pool' }));
    expect(await screen.findByText('Provisioned PHP 8.3 FPM pool.')).toBeInTheDocument();
  });

  it('creates and revokes protected phpMyAdmin sessions', async () => {
    vi.spyOn(api, 'listPhpMyAdminSessions').mockResolvedValue({
      sessions: [{ id: 'pma-1', database_name: 'wp_db', allowed_cidr: '203.0.113.0/24', status: 'active', token_hint: 'pma_***' }],
      audit_logs: [],
    } as never);
    vi.spyOn(api, 'createPhpMyAdminSession').mockResolvedValue({ launch_token: 'tok-once-999' } as never);
    const revokeSpy = vi.spyOn(api, 'revokePhpMyAdminSession').mockResolvedValue(undefined as never);

    render(Sprint30Panels, {
      props: {
        panel: 'phpmyadmin',
        databases: [{ id: 'db-maria', name: 'wp_db', engine: 'mariadb', state: 'ready', created_at: '' } as never],
      },
    });

    await fireEvent.click(await screen.findByRole('button', { name: 'Create Session' }));
    expect(await screen.findByText('tok-once-999')).toBeInTheDocument();

    await fireEvent.click(screen.getByRole('button', { name: 'Revoke' }));
    await waitFor(() => expect(revokeSpy).toHaveBeenCalledWith('pma-1'));
  });
});

describe('Sprint31Panels.svelte', () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    vi.spyOn(api, 'listCicdTargets').mockResolvedValue([
      {
        id: 't1',
        name: 'web-app',
        repo_url: 'https://github.com/org/repo.git',
        branch: 'main',
        provider: 'github',
        build_system: 'nixpacks',
        language: 'nodejs',
        domain: 'app.local',
        webhook_secret_redacted: '****1234',
      } as never,
    ]);
    vi.spyOn(api, 'listCicdBuilds').mockResolvedValue([
      { id: 'b1', target_id: 't1', commit_sha: 'abcdef1234567', build_system: 'nixpacks', language: 'nodejs', status: 'succeeded', exit_code: 0 } as never,
    ]);
    vi.spyOn(api, 'listCicdPreviews').mockResolvedValue([]);
    vi.spyOn(api, 'listCicdWindows').mockResolvedValue([]);
    vi.spyOn(api, 'listCicdPromotions').mockResolvedValue([
      { id: 'pr1', target_environment: 'production', status: 'pending_approval', requested_by: 'alice' } as never,
    ]);
    vi.spyOn(api, 'listCicdOidcBindings').mockResolvedValue([]);
    vi.spyOn(api, 'listCicdOidcArtifacts').mockResolvedValue([]);
  });

  it('triggers builds and approves pending promotions', async () => {
    vi.spyOn(api, 'triggerCicdBuild').mockResolvedValue({
      id: 'b2',
      target_id: 't1',
      commit_sha: '1122334455',
      build_system: 'nixpacks',
      language: 'nodejs',
      status: 'succeeded',
      exit_code: 0,
    } as never);
    vi.spyOn(api, 'approveCicdPromotion').mockResolvedValue({
      id: 'pr1',
      target_environment: 'production',
      status: 'approved',
      requested_by: 'alice',
      approved_by: 'bob',
    } as never);

    render(Sprint31Panels);

    expect((await screen.findAllByText('web-app')).length).toBeGreaterThan(0);

    await fireEvent.input(screen.getByLabelText('Build Commit SHA'), { target: { value: '1122334455' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Trigger Build' }));
    expect(await screen.findByText(/Build 1122334 finished with status succeeded/)).toBeInTheDocument();

    await fireEvent.click(screen.getByRole('button', { name: 'Approve' }));
    expect(await screen.findByText(/approved_by: bob/)).toBeInTheDocument();
  });
});

describe('Sprint32Panels.svelte', () => {
  beforeEach(() => {
    vi.restoreAllMocks();
  });

  it('saves disk quota and handles EDQUOT write check', async () => {
    vi.spyOn(api, 'getSiteDiskQuota').mockResolvedValue({
      quota: { state: 'enforced', used_mb: 400, soft_mb: 500, hard_mb: 1000, inodes_limit: 50000, driver: 'xfs_quota' },
      rendered: { command_snippet: 'xfs_quota -x -c limit ...' },
    } as never);
    vi.spyOn(api, 'getSiteBandwidthLimit').mockResolvedValue({ limit: null, rendered: null } as never);
    vi.spyOn(api, 'getSiteEdgeOptimization').mockResolvedValue({ policy: null, rendered: null } as never);
    vi.spyOn(api, 'checkSiteDiskWrite').mockRejectedValue({
      response: { status: 507, data: { errno: 'EDQUOT', error: { message: 'Hard quota exceeded' } } },
    });

    render(Sprint32Panels, {
      props: {
        panel: 'limits',
        sites: [{ id: 's1', domain: 'quota.test', kind: 'static' } as never],
      },
    });

    await fireEvent.click(await screen.findByRole('button', { name: 'Run Write Check' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('EDQUOT (507): Hard quota exceeded');
  });

  it('saves isolation profile and verifies access decision', async () => {
    vi.spyOn(api, 'getTenantIsolationProfile').mockResolvedValue({ profile: null, rendered: null } as never);
    vi.spyOn(api, 'upsertTenantIsolationProfile').mockResolvedValue({
      profile: {
        unix_user: 'fp_tenant',
        unix_group: 'fp_tenant',
        systemd_slice: 'fp-tenant.slice',
        apparmor_profile: 'fp-tenant',
        chroot_jail: '/srv/fusionpanel/tenants/default',
        no_new_privileges: true,
        private_tmp: true,
      },
      rendered: {
        systemd_slice_unit: '[Slice]\nMemoryAccounting=yes',
        apparmor_profile_text: 'profile fp-tenant {}',
      },
    } as never);
    vi.spyOn(api, 'verifyIsolationAccess').mockResolvedValue({
      decision: 'deny',
      reason: 'Outside tenant chroot jail',
    } as never);

    render(Sprint32Panels, { props: { panel: 'isolation' } });

    await fireEvent.click(screen.getByRole('button', { name: 'Save Isolation Profile' }));
    expect(await screen.findByRole('status')).toHaveTextContent('Saved OS/Systemd/AppArmor isolation profile.');

    await fireEvent.click(screen.getByRole('button', { name: 'Verify Access' }));
    expect(await screen.findByText(/Outside tenant chroot jail/)).toBeInTheDocument();
  });
});

describe('Sprint33Panels.svelte', () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    vi.spyOn(api, 'listPlacementProfiles').mockResolvedValue([]);
    vi.spyOn(api, 'listWorkloadPlacements').mockResolvedValue([]);
    vi.spyOn(api, 'listWorkloadTransfers').mockResolvedValue([]);
    vi.spyOn(api, 'listProvisioningTransactions').mockResolvedValue([]);
  });

  it('recommends node placement and reports LIFO rollback on failure', async () => {
    vi.spyOn(api, 'recommendNodePlacement').mockResolvedValue({
      candidates: [
        {
          node_id: 'n1',
          node_name: 'node-alpha',
          rank: 1,
          score: 0.92,
          recommended: true,
          breakdown: { explanation: 'Low CPU and RAM load' },
        },
      ],
    } as never);
    vi.spyOn(api, 'atomicProvisionSiteAndDb').mockResolvedValue({
      rolled_back: true,
      transaction: {
        failed_step: 'issue_tls',
        compensation_trace: [{ order: 1, step_name: 'create_db', compensation_action: 'drop_db' }],
      },
    } as never);

    render(Sprint33Panels);

    await fireEvent.click(screen.getByRole('button', { name: 'Recommend Placement' }));
    expect(await screen.findByText('Recommended node: node-alpha (score 0.92)')).toBeInTheDocument();

    await fireEvent.click(screen.getByRole('button', { name: 'Atomic Provision Site + DB' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('Rolled back at issue_tls: LIFO trace [1. create_db (drop_db)]');
  });
});

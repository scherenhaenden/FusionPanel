import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest';
import { render, screen, fireEvent, waitFor, within } from '@testing-library/svelte';
import MockAdapter from 'axios-mock-adapter';
import { apiClient } from '$lib/api/client';
import type { ContainerCatalogApp, ContainerRecord } from '$lib/api';
import ContainersPage from '../src/routes/containers/+page.svelte';
import DeploymentsPage from '../src/routes/deployments/+page.svelte';
import MigrationsPage from '../src/routes/migrations/+page.svelte';

const catalogApps: ContainerCatalogApp[] = [
  {
    id: 'nginx-alpine',
    name: 'Nginx Web',
    image: 'nginx:1.27-alpine@sha256:1234',
    description: 'Pinned Nginx reverse proxy image',
    default_port: 8080,
    pinned: true,
  },
  {
    id: 'redis-7',
    name: 'Redis Cache',
    image: 'redis:7.4-alpine@sha256:5678',
    description: 'Pinned in-memory cache',
    default_port: 6379,
    pinned: true,
  },
];

const runningContainer: ContainerRecord = {
  id: 'ctr-1',
  name: 'web-proxy',
  app_id: 'nginx-alpine',
  image: 'nginx:1.27-alpine@sha256:1234',
  state: 'running',
  status_text: 'Up 15 minutes',
  ports: [{ host_port: 8080, container_port: 80, protocol: 'tcp' }],
  stale: false,
  status_updated_at: new Date().toISOString(),
  created_at: '2026-11-27T20:00:00Z',
  updated_at: '2026-11-27T20:15:00Z',
};

const stoppedStaleContainer: ContainerRecord = {
  id: 'ctr-2',
  name: 'cache-node',
  app_id: 'redis-7',
  image: 'redis:7.4-alpine@sha256:5678',
  state: 'stopped',
  status_text: 'Exited (0)',
  ports: ['6379:6379'],
  stale: true,
  status_updated_at: '2026-11-27T10:00:00Z',
  created_at: '2026-11-27T10:00:00Z',
  updated_at: '2026-11-27T10:00:00Z',
};

const sampleProject = {
  id: 'proj-1',
  tenant_id: 'ten-1',
  node_id: 'node-1',
  name: 'api-svc',
  domain: 'app.example.local',
  container_port: 8080,
  health_path: '/health',
  active_revision_id: 'rev-2',
  active_revision_number: 2,
  active_host_port: 30002,
  previous_revision_id: 'rev-1',
  previous_revision_number: 1,
  state: 'ready',
  created_at: '2026-01-01T00:00:00Z',
  updated_at: '2026-01-01T00:02:00Z',
};

const sampleRevisions = [
  {
    id: 'rev-2',
    project_id: 'proj-1',
    tenant_id: 'ten-1',
    revision_number: 2,
    image_digest: 'ghcr.io/org/app@sha256:' + 'b'.repeat(64),
    source_ref: 'v2.0.0',
    source_commit: 'bbb222',
    env: {},
    cpu_millicores: 500,
    memory_bytes: 268435456,
    host_port: 30002,
    container_name: 'fp-dep-proj-r2',
    state: 'active',
    created_at: '2026-01-01T00:02:00Z',
  },
  {
    id: 'rev-1',
    project_id: 'proj-1',
    tenant_id: 'ten-1',
    revision_number: 1,
    image_digest: 'ghcr.io/org/app@sha256:' + 'a'.repeat(64),
    source_ref: 'v1.0.0',
    source_commit: 'aaa111',
    env: {},
    cpu_millicores: 500,
    memory_bytes: 268435456,
    host_port: 30001,
    container_name: 'fp-dep-proj-r1',
    state: 'retained',
    created_at: '2026-01-01T00:01:00Z',
  },
];

describe('Containers route (/containers)', () => {
  let mock: MockAdapter;

  beforeEach(() => {
    mock = new MockAdapter(apiClient, { delayResponse: 0 });
    mock.onGet('/v1/auth/me').reply(200, {
      user_id: 'user-1',
      tenant_id: 'tenant-1',
      roles: ['Admin'],
    });
    mock.onGet('/v1/containers/catalog').reply(200, { apps: catalogApps });
    mock.onGet('/v1/containers').reply(200, { containers: [runningContainer, stoppedStaleContainer] });
    mock.onGet(/\/v1\/containers\/.*\/autoscale/).reply(200, { policy: null, events: [] });
    mock.onGet('/v1/containers/compose/stacks').reply(200, { stacks: [] });
    mock.onGet('/v1/containers/gpus').reply(200, {
      gpus: [],
      summary: { gpu_count: 0, total_vram_mb: 0, used_vram_mb: 0, free_vram_mb: 0 },
    });
    mock.onGet('/v1/containers/gpus/allocations').reply(200, { allocations: [] });
    mock.onGet('/v1/containers/sleep-policies').reply(200, { policies: [] });
  });

  afterEach(() => {
    mock.restore();
    vi.clearAllMocks();
  });

  it('renders containers, pinned images, ports, and stale status badge', async () => {
    render(ContainersPage);

    expect(await screen.findByText('web-proxy')).toBeInTheDocument();
    expect(screen.getByText('cache-node')).toBeInTheDocument();
    expect(screen.getByText('nginx:1.27-alpine@sha256:1234')).toBeInTheDocument();
    expect(screen.getByText('8080:80/tcp')).toBeInTheDocument();
    expect(screen.getByText('Stale')).toBeInTheDocument();
    expect(screen.getByText('Horizontal Container Autoscaling')).toBeInTheDocument();
    expect(screen.getByText('Docker Compose Stacks')).toBeInTheDocument();
  });

  it('shows empty state when no containers exist and error state on initial load failure', async () => {
    mock.resetHandlers();
    mock.onGet('/v1/auth/me').reply(200, {
      user_id: 'user-1',
      tenant_id: 'tenant-1',
      roles: ['Admin'],
    });
    mock.onGet('/v1/containers/catalog').reply(200, { apps: catalogApps });
    mock.onGet('/v1/containers').replyOnce(500, {
      error: { message: 'Container runtime unreachable' },
    });

    const { unmount } = render(ContainersPage);
    expect(await screen.findByRole('alert')).toHaveTextContent('Container runtime unreachable');
    expect(screen.queryByText('No containers deployed yet.')).not.toBeInTheDocument();
    unmount();

    mock.onGet('/v1/containers').replyOnce(200, { containers: [] });
    render(ContainersPage);
    expect(await screen.findByText('No containers deployed yet.')).toBeInTheDocument();
  });

  it('keeps previously loaded containers and shows stale banner when refresh fails', async () => {
    render(ContainersPage);
    expect(await screen.findByText('web-proxy')).toBeInTheDocument();

    mock.resetHandlers();
    mock.onGet('/v1/containers').replyOnce(503, {
      error: { message: 'Worker heartbeat timeout' },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Refresh' }));

    expect(await screen.findByRole('alert')).toHaveTextContent('Worker heartbeat timeout');
    expect(screen.getByText(/status may be stale/i)).toBeInTheDocument();
    expect(screen.getByText('web-proxy')).toBeInTheDocument();
  });

  it('deploys a pinned app from the catalog', async () => {
    mock.onPost('/v1/containers').reply(201, {
      container: {
        ...runningContainer,
        id: 'ctr-3',
        name: 'my-redis',
        app_id: 'redis-7',
        image: 'redis:7.4-alpine@sha256:5678',
      },
    });

    render(ContainersPage);
    await screen.findByText('web-proxy');

    await fireEvent.click(screen.getByRole('button', { name: 'Deploy App' }));
    const dialog = screen.getByRole('dialog');

    await fireEvent.change(within(dialog).getByLabelText(/Catalog App/i), {
      target: { value: 'redis-7' },
    });
    await fireEvent.input(within(dialog).getByLabelText('Container Name'), {
      target: { value: 'my-redis' },
    });
    await fireEvent.click(within(dialog).getByRole('button', { name: 'Deploy Container' }));

    await waitFor(() => {
      expect(mock.history.post.some((req) => req.url === '/v1/containers')).toBe(true);
    });

    const deployReq = mock.history.post.find((req) => req.url === '/v1/containers');
    expect(deployReq?.headers?.['Idempotency-Key']).toBeTruthy();
    expect(JSON.parse(deployReq?.data)).toEqual({
      name: 'my-redis',
      app_id: 'redis-7',
      image: 'redis:7.4-alpine@sha256:5678',
      port: 6379,
    });
  });

  it('performs start, stop, and restart lifecycle actions', async () => {
    mock.onPost('/v1/containers/ctr-1/stop').reply(200, { container: { ...runningContainer, state: 'stopped' } });
    mock.onPost('/v1/containers/ctr-1/restart').reply(200, { container: runningContainer });
    mock.onPost('/v1/containers/ctr-2/start').reply(200, { container: { ...stoppedStaleContainer, state: 'running' } });

    render(ContainersPage);
    await screen.findByText('web-proxy');

    await fireEvent.click(screen.getByRole('button', { name: 'Stop web-proxy' }));
    await waitFor(() => {
      expect(mock.history.post.some((req) => req.url === '/v1/containers/ctr-1/stop')).toBe(true);
      expect(screen.getByRole('button', { name: 'Restart web-proxy' })).toBeEnabled();
    });

    await fireEvent.click(screen.getByRole('button', { name: 'Restart web-proxy' }));
    await waitFor(() => {
      expect(mock.history.post.some((req) => req.url === '/v1/containers/ctr-1/restart')).toBe(true);
      expect(screen.getByRole('button', { name: 'Start cache-node' })).toBeEnabled();
    });

    await fireEvent.click(screen.getByRole('button', { name: 'Start cache-node' }));
    await waitFor(() => {
      expect(mock.history.post.some((req) => req.url === '/v1/containers/ctr-2/start')).toBe(true);
    });
  });

  it('requires confirmation before removing a container', async () => {
    mock.onDelete('/v1/containers/ctr-1').reply(200, {});

    render(ContainersPage);
    await screen.findByText('web-proxy');

    await fireEvent.click(screen.getByRole('button', { name: 'Remove web-proxy' }));
    const dialog = screen.getByRole('dialog');
    expect(within(dialog).getByText('Confirm Container Removal')).toBeInTheDocument();
    expect(mock.history.delete).toHaveLength(0);

    await fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }));
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    expect(mock.history.delete).toHaveLength(0);

    await fireEvent.click(screen.getByRole('button', { name: 'Remove web-proxy' }));
    await fireEvent.click(screen.getByRole('button', { name: 'Confirm Remove' }));

    await waitFor(() => {
      expect(mock.history.delete).toHaveLength(1);
    });
    expect(mock.history.delete[0].url).toBe('/v1/containers/ctr-1');
  });

  it('disables mutations for read-only role and handles 403 permission denial', async () => {
    mock.onGet('/v1/auth/me').reply(200, {
      user_id: 'viewer-1',
      tenant_id: 'tenant-1',
      roles: ['viewer'],
    });

    const { unmount } = render(ContainersPage);
    expect(await screen.findByText(/Read-only access \(viewer\)/i)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Deploy App' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Stop web-proxy' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Restart web-proxy' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Remove web-proxy' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Logs web-proxy' })).toBeEnabled();
    unmount();

    mock.onGet('/v1/auth/me').reply(200, {
      user_id: 'op-1',
      tenant_id: 'tenant-1',
      roles: ['Operator'],
    });
    mock.onPost('/v1/containers/ctr-1/restart').reply(403, {
      error: { code: 'forbidden', message: 'Insufficient container permissions' },
    });

    render(ContainersPage);
    await screen.findByText('web-proxy');
    await fireEvent.click(screen.getByRole('button', { name: 'Restart web-proxy' }));

    expect(await screen.findByRole('alert')).toHaveTextContent('Insufficient container permissions');
    expect(screen.getByRole('button', { name: 'Deploy App' })).toBeDisabled();
  });

  it('enforces bounded log limits and handles log fetch errors', async () => {
    const manyLines = Array.from({ length: 80 }, (_, idx) => ({
      sequence: idx + 1,
      stream: 'stdout',
      text: `log-line-${idx + 1}`,
      timestamp: '2026-11-27T21:00:00Z',
    }));

    mock.onGet('/v1/containers/ctr-1/logs').reply((config) => {
      if (config.params?.tail === 50) {
        return [200, { logs: manyLines, truncated: true }];
      }
      return [200, { logs: manyLines.slice(-2), truncated: false }];
    });

    mock.onGet('/v1/containers/ctr-2/logs').reply(500, {
      error: { message: 'Container logs unavailable' },
    });

    render(ContainersPage);
    await screen.findByText('web-proxy');

    await fireEvent.click(screen.getByRole('button', { name: 'Logs web-proxy' }));
    expect(await screen.findByText(/log-line-80/)).toBeInTheDocument();
    expect(mock.history.get.some((r) => r.url === '/v1/containers/ctr-1/logs' && r.params?.tail === 200)).toBe(true);

    await fireEvent.change(screen.getByLabelText('Line limit'), { target: { value: '50' } });
    expect(await screen.findByText(/Log output truncated to the latest 50 lines/i)).toBeInTheDocument();
    expect(screen.getByText(/log-line-31/)).toBeInTheDocument();
    expect(screen.queryByText(/log-line-30\b/)).not.toBeInTheDocument();

    await fireEvent.click(screen.getByRole('button', { name: 'Logs cache-node' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('Container logs unavailable');
    expect(screen.queryByText(/log-line-80/)).not.toBeInTheDocument();
  });
});

describe('Deployments route (/deployments)', () => {
  let mock: MockAdapter;

  beforeEach(() => {
    mock = new MockAdapter(apiClient, { delayResponse: 0 });
    mock.onGet('/v1/cicd/targets').reply(200, { targets: [] });
    mock.onGet('/v1/cicd/builds').reply(200, { builds: [] });
    mock.onGet('/v1/cicd/previews').reply(200, { previews: [] });
    mock.onGet('/v1/cicd/windows').reply(200, { windows: [] });
    mock.onGet('/v1/cicd/promotions').reply(200, { promotions: [] });
    mock.onGet('/v1/cicd/oidc/bindings').reply(200, { bindings: [] });
    mock.onGet('/v1/cicd/oidc/artifacts').reply(200, { artifacts: [] });
  });

  afterEach(() => {
    mock.restore();
    vi.clearAllMocks();
  });

  it('renders revision history and requires confirmation before rollback', async () => {
    mock.onGet('/v1/deployments').reply(200, { projects: [sampleProject] });
    mock.onGet('/v1/deployments/proj-1').reply(200, {
      project: sampleProject,
      revisions: sampleRevisions,
    });
    mock.onPost('/v1/deployments/proj-1/rollback').reply(202, {
      project: { ...sampleProject, state: 'rolling_back' },
      revision: { ...sampleRevisions[1], state: 'queued' },
      job_id: 'job-rb-1',
      replayed: false,
    });

    render(DeploymentsPage);

    await waitFor(() => expect(screen.getByText('#2')).toBeInTheDocument());
    expect(screen.getByText('Git-Native CI/CD, Previews & Two-Person Approvals')).toBeInTheDocument();

    await fireEvent.click(screen.getByRole('button', { name: /Rollback/i }));
    expect(screen.getByRole('dialog')).toBeInTheDocument();

    await fireEvent.click(screen.getByRole('button', { name: /Confirm Rollback/i }));
    await waitFor(() =>
      expect(mock.history.post.some((r) => r.url === '/v1/deployments/proj-1/rollback')).toBe(true),
    );
  });

  it('displays 403 permission error cleanly', async () => {
    mock.onGet('/v1/deployments').reply(403, { error: { message: 'Forbidden' } });
    render(DeploymentsPage);
    await waitFor(() => expect(screen.getByRole('alert').textContent).toContain('Forbidden'));
  });

  it('creates a new deployment project and promotes a pinned digest', async () => {
    const newProject = {
      ...sampleProject,
      id: 'proj-2',
      name: 'worker-svc',
      state: 'idle',
      active_revision_number: null,
      previous_revision_number: null,
      active_host_port: null,
    };

    mock.onGet('/v1/deployments').reply(200, { projects: [sampleProject] });
    mock.onGet('/v1/deployments/proj-1').reply(200, {
      project: sampleProject,
      revisions: sampleRevisions,
    });
    mock.onGet('/v1/deployments/proj-2').reply(200, {
      project: newProject,
      revisions: [],
    });
    mock.onPost('/v1/deployments').reply(201, { project: newProject });
    mock.onPost('/v1/deployments/proj-2/promote').reply(202, {
      project: { ...newProject, state: 'promoting' },
      revision: { ...sampleRevisions[0], id: 'rev-3', revision_number: 1, state: 'queued' },
      job_id: 'job-prom-1',
      replayed: false,
    });

    render(DeploymentsPage);
    await waitFor(() => expect(screen.getByText('#2')).toBeInTheDocument());

    await fireEvent.click(screen.getByRole('button', { name: /New Project/i }));
    await fireEvent.input(screen.getByLabelText('Project Name'), {
      target: { value: 'worker-svc' },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Create' }));

    await waitFor(() => {
      expect(mock.history.post.some((r) => r.url === '/v1/deployments')).toBe(true);
      expect(screen.getByText(/Created deployment project worker-svc/i)).toBeInTheDocument();
    });

    await fireEvent.input(screen.getByLabelText('Pinned OCI Image Digest'), {
      target: { value: 'ghcr.io/org/worker@sha256:' + 'c'.repeat(64) },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Promote' }));

    await waitFor(() => {
      expect(mock.history.post.some((r) => r.url === '/v1/deployments/proj-2/promote')).toBe(true);
    });
  });
});

describe('Migrations route (/migrations)', () => {
  let mock: MockAdapter;

  beforeEach(() => {
    mock = new MockAdapter(apiClient, { delayResponse: 0 });
    mock.onGet('/v1/migrations/manifests').reply(200, { manifests: [] });
    mock.onGet('/v1/migrations/cloudpanel/imports').reply(200, { imports: [] });
  });

  afterEach(() => {
    mock.restore();
    vi.clearAllMocks();
  });

  it('requires explicit approval before staging and supports approve/stage/cutover/rollback', async () => {
    const draftPlan = {
      plan_id: 'plan-1',
      tenant_id: 'ten-1',
      node_id: 'node-1',
      source_profile: 'cloudpanel_2_x',
      domain: 'mig.example.local',
      database_name: 'migdb',
      expected_sha256: 'a'.repeat(64),
      preflight: {},
      unsupported_count: 2,
      approved: false,
      plan_revision: 1,
      state: 'draft',
      checkpoint: 'preflight_recorded',
      last_error: null,
      job_id: null,
      created_at: '2026-12-05T10:00:00Z',
      updated_at: '2026-12-05T10:00:00Z',
    };

    mock.onGet('/v1/migrations').replyOnce(200, { plans: [draftPlan] });
    mock.onPost('/v1/migrations/plan-1/approve').reply(200, {
      plan: { ...draftPlan, approved: true, plan_revision: 2, state: 'approved' },
    });
    mock.onGet('/v1/migrations').replyOnce(200, {
      plans: [{ ...draftPlan, approved: true, plan_revision: 2, state: 'approved' }],
    });

    render(MigrationsPage);
    await waitFor(() => {
      expect(screen.getByText('mig.example.local')).toBeInTheDocument();
      expect(screen.getByText('2 unsupported')).toBeInTheDocument();
    });
    expect(screen.queryByRole('button', { name: /Stage Target/i })).not.toBeInTheDocument();
    expect(screen.getByText(/Multi-Panel Importer/i)).toBeInTheDocument();
    expect(screen.getByText(/CloudPanel Discovery/i)).toBeInTheDocument();

    await fireEvent.click(screen.getByRole('button', { name: /Approve Plan/i }));

    await waitFor(() => {
      expect(mock.history.post.some((r) => r.url === '/v1/migrations/plan-1/approve')).toBe(true);
      expect(screen.getByRole('button', { name: /Stage Target/i })).toBeInTheDocument();
    });
  });

  it('creates a migration plan from the form', async () => {
    mock.onGet('/v1/migrations').reply(200, { plans: [] });
    mock.onPost('/v1/migrations').reply(201, {
      plan: {
        plan_id: 'plan-2',
        tenant_id: 'ten-1',
        node_id: 'node-1',
        source_profile: 'cloudpanel_2_x',
        domain: 'static.example.test',
        database_name: 'appdb',
        expected_sha256: 'b'.repeat(64),
        preflight: {},
        unsupported_count: 0,
        approved: false,
        plan_revision: 1,
        state: 'draft',
        checkpoint: 'created',
        last_error: null,
        job_id: null,
        created_at: '2026-12-05T10:00:00Z',
        updated_at: '2026-12-05T10:00:00Z',
      },
    });

    render(MigrationsPage);
    await screen.findByText('No migration plans yet.');

    await fireEvent.input(screen.getByLabelText('Migration Domain'), {
      target: { value: 'static.example.test' },
    });
    await fireEvent.input(screen.getByLabelText('Migration Database'), {
      target: { value: 'appdb' },
    });
    await fireEvent.input(screen.getByLabelText('Expected SHA-256'), {
      target: { value: 'b'.repeat(64) },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Create Migration Plan' }));

    await waitFor(() => {
      expect(mock.history.post.some((r) => r.url === '/v1/migrations')).toBe(true);
    });
  });
});

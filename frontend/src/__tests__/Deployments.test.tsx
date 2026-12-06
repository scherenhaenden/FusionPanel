import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import MockAdapter from 'axios-mock-adapter';
import { apiClient } from '../api';
import DeploymentsView from '../views/Deployments';

const mock = new MockAdapter(apiClient);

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

describe('DeploymentsView', () => {
  beforeEach(() => {
    mock.reset();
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

    render(<DeploymentsView />);

    await waitFor(() => expect(screen.getByText('#2')).toBeTruthy());
    fireEvent.click(screen.getByRole('button', { name: /Rollback/i }));
    expect(screen.getByRole('dialog')).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: /Confirm Rollback/i }));
    await waitFor(() =>
      expect(mock.history.post.some((r) => r.url === '/v1/deployments/proj-1/rollback')).toBe(true),
    );
  });

  it('displays 403 permission error cleanly', async () => {
    mock.onGet('/v1/deployments').reply(403, { error: { message: 'Forbidden' } });
    render(<DeploymentsView />);
    await waitFor(() => expect(screen.getByRole('alert').textContent).toContain('Forbidden'));
  });
});

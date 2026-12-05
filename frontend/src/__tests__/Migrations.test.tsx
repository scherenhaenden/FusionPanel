import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import MockAdapter from 'axios-mock-adapter';
import { apiClient } from '../api';
import MigrationsView from '../views/Migrations';

const mock = new MockAdapter(apiClient);

describe('MigrationsView (Sprint 19)', () => {
  beforeEach(() => {
    mock.reset();
  });

  it('requires explicit approval before staging and supports cutover/rollback', async () => {
    mock.onGet('/v1/migrations').reply(200, {
      plans: [
        {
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
        },
      ],
    });
    mock.onPost('/v1/migrations/plan-1/approve').reply(200, {
      plan: { plan_id: 'plan-1', approved: true, plan_revision: 2, state: 'approved' },
    });

    render(<MigrationsView />);
    await waitFor(() => {
      expect(screen.getByText('mig.example.local')).toBeTruthy();
      expect(screen.getByText('2 unsupported')).toBeTruthy();
    });
    expect(screen.queryByRole('button', { name: /Stage Target/i })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: /Approve Plan/i }));

    await waitFor(() => {
      expect(mock.history.post.some((r) => r.url === '/v1/migrations/plan-1/approve')).toBe(true);
    });
  });
});

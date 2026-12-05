import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import MockAdapter from 'axios-mock-adapter';
import { apiClient } from '../api';
import SecurityRulesUI from '../views/Security';

const mock = new MockAdapter(apiClient);

describe('SecurityRulesUI (Sprint 18)', () => {
  beforeEach(() => {
    mock.reset();
  });

  it('shows policy revisions, confirm/rollback actions, and clears secret input on rotation', async () => {
    mock.onGet('/v1/security/rules').reply(200, { rules: [] });
    mock.onGet('/v1/auth/mfa').reply(200, { enabled: false });
    mock.onGet('/v1/security/policies').reply(200, {
      revisions: [
        {
          revision_id: 'rev-1',
          tenant_id: 'ten-1',
          node_id: 'node-1',
          revision_number: 1,
          rules: [],
          state: 'pending_confirm',
          confirm_deadline: null,
          last_error: null,
          created_at: '2026-12-05T10:00:00Z',
          updated_at: '2026-12-05T10:00:00Z',
        },
      ],
    });
    mock.onGet('/v1/security/rotations').reply(200, { rotations: [] });
    mock.onPost('/v1/security/rotations').reply(202, {
      rotation: {
        rotation_id: 'rot-1',
        tenant_id: 'ten-1',
        node_id: 'node-1',
        secret_scope: 'service_token',
        target_name: 'webhook-key',
        recovery_point_id: '12345678-0000-0000-0000-000000000000',
        state: 'rotating',
        last_error: null,
        created_at: '2026-12-05T10:00:00Z',
        updated_at: '2026-12-05T10:00:00Z',
      },
    });

    render(<SecurityRulesUI />);
    await waitFor(() => {
      expect(screen.getByText(/Rev #1/i)).toBeTruthy();
      expect(screen.getByRole('button', { name: /Confirm Policy/i })).toBeTruthy();
    });

    const nodeInput = screen.getByLabelText('Node ID') as HTMLInputElement;
    const targetInput = screen.getByLabelText('Target Name') as HTMLInputElement;
    const secretInput = screen.getByLabelText('New Secret') as HTMLInputElement;
    fireEvent.change(nodeInput, { target: { value: 'node-1' } });
    fireEvent.change(targetInput, { target: { value: 'webhook-key' } });
    fireEvent.change(secretInput, { target: { value: 'SuperSecretRotation1!' } });
    fireEvent.click(screen.getByRole('button', { name: /Rotate Secret/i }));

    await waitFor(() => {
      expect(mock.history.post.some((r) => r.url === '/v1/security/rotations')).toBe(true);
    });
    expect(secretInput.value).toBe('');
  });
});

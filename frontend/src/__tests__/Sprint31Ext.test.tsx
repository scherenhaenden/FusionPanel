import React from 'react';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import '@testing-library/jest-dom';
import { Sprint31CicdPanels } from '../components/Sprint31Panels';
import { api } from '../api';

jest.mock('../api', () => ({
  api: {
    listCicdTargets: jest.fn(),
    createCicdTarget: jest.fn(),
    deleteCicdTarget: jest.fn(),
    listCicdBuilds: jest.fn(),
    triggerCicdBuild: jest.fn(),
    listCicdEligibleNodes: jest.fn(),
    bindCicdWebhookNode: jest.fn(),
    listCicdPreviews: jest.fn(),
    createCicdPreview: jest.fn(),
    cleanupCicdPreview: jest.fn(),
    cleanupExpiredCicdPreviews: jest.fn(),
    listCicdWindows: jest.fn(),
    createCicdWindow: jest.fn(),
    deleteCicdWindow: jest.fn(),
    listCicdPromotions: jest.fn(),
    requestCicdPromotion: jest.fn(),
    approveCicdPromotion: jest.fn(),
    rejectCicdPromotion: jest.fn(),
    listCicdOidcBindings: jest.fn(),
    createCicdOidcBinding: jest.fn(),
    deleteCicdOidcBinding: jest.fn(),
    listCicdOidcArtifacts: jest.fn(),
    registerCicdOidcArtifact: jest.fn(),
  },
}));

const mockedApi = api as jest.Mocked<typeof api>;

describe('Sprint 31 Panels (Git CI/CD, Previews, Two-Person Approvals & OIDC)', () => {
  beforeEach(() => {
    jest.clearAllMocks();
    mockedApi.listCicdEligibleNodes.mockResolvedValue([{ node_id: 'node-1', name: 'Build node' }]);
    mockedApi.bindCicdWebhookNode.mockResolvedValue({ target_id: 'tgt-1', node_id: 'node-1' });
    mockedApi.listCicdTargets.mockResolvedValue([
      {
        id: 'tgt-1',
        tenant_id: 'ten-1',
        project_id: null,
        name: 'web-app',
        repo_url: 'https://github.com/acme/web-app.git',
        branch: 'main',
        provider: 'github',
        build_system: 'nixpacks',
        language: 'nodejs',
        domain: 'acme.local',
        webhook_secret_redacted: '****9999',
        auto_deploy: true,
        created_at: '2026-12-10T00:00:00Z',
        updated_at: '2026-12-10T00:00:00Z',
      },
    ]);
    mockedApi.listCicdBuilds.mockResolvedValue([
      {
        id: 'bld-1',
        tenant_id: 'ten-1',
        target_id: 'tgt-1',
        commit_sha: 'abc1234def5678',
        branch: 'main',
        build_system: 'nixpacks',
        language: 'nodejs',
        trigger_source: 'webhook',
        status: 'succeeded',
        exit_code: 0,
        image_digest: 'registry.fusionpanel.local/web-app@sha256:' + 'a'.repeat(64),
        build_logs: '[1/4] Nixpacks :: OK',
        diagnostics: null,
        duration_ms: 2100,
        created_at: '2026-12-10T00:01:00Z',
      },
      {
        id: 'bld-2',
        tenant_id: 'ten-1',
        target_id: 'tgt-1',
        commit_sha: 'deadbeef1234',
        branch: 'main',
        build_system: 'buildpacks',
        language: 'rust',
        trigger_source: 'manual_push',
        status: 'failed',
        exit_code: 101,
        image_digest: null,
        build_logs: 'ERROR [ERR_COMPILE_FAILED]',
        diagnostics: {
          phase: 'compile',
          error_code: 'ERR_COMPILE_FAILED',
          failing_command: 'cargo build --release --locked',
          root_cause_hint: 'Compilation/build step exited non-zero for rust',
          remediation: 'Inspect the compiler errors in build logs.',
        },
        duration_ms: 1400,
        created_at: '2026-12-10T00:02:00Z',
      },
    ]);
    mockedApi.listCicdPreviews.mockResolvedValue([
      {
        id: 'prv-1',
        tenant_id: 'ten-1',
        target_id: 'tgt-1',
        build_id: 'bld-1',
        commit_sha: 'abc1234def5678',
        short_sha: 'abc1234',
        pr_number: 42,
        preview_url: 'https://pr-abc1234.preview.acme.local',
        status: 'active',
        ttl_hours: 24,
        expires_at: '2026-12-11T00:00:00Z',
        created_at: '2026-12-10T00:01:00Z',
        updated_at: '2026-12-10T00:01:00Z',
      },
    ]);
    mockedApi.listCicdWindows.mockResolvedValue([]);
    mockedApi.listCicdPromotions.mockResolvedValue([
      {
        id: 'prm-1',
        tenant_id: 'ten-1',
        target_id: 'tgt-1',
        build_id: 'bld-1',
        preview_id: 'prv-1',
        target_environment: 'production',
        requested_by: 'alice',
        approved_by: null,
        status: 'pending_approval',
        window_id: null,
        scheduled_for: null,
        rejection_reason: null,
        created_at: '2026-12-10T00:03:00Z',
        updated_at: '2026-12-10T00:03:00Z',
      },
    ]);
    mockedApi.listCicdOidcBindings.mockResolvedValue([]);
    mockedApi.listCicdOidcArtifacts.mockResolvedValue([]);
  });

  it('renders targets, build diagnostics, preview URL, and handles two-person approval', async () => {
    mockedApi.approveCicdPromotion.mockResolvedValue({
      id: 'prm-1',
      tenant_id: 'ten-1',
      target_id: 'tgt-1',
      build_id: 'bld-1',
      preview_id: 'prv-1',
      target_environment: 'production',
      requested_by: 'alice',
      approved_by: 'bob',
      status: 'deployed',
      window_id: null,
      scheduled_for: null,
      rejection_reason: null,
      created_at: '2026-12-10T00:03:00Z',
      updated_at: '2026-12-10T00:04:00Z',
    });

    render(<Sprint31CicdPanels />);

    await waitFor(() => expect(screen.getAllByText('web-app').length).toBeGreaterThan(0));
    expect(screen.getByText(/ERR_COMPILE_FAILED/)).toBeInTheDocument();
    expect(screen.getByText('https://pr-abc1234.preview.acme.local')).toBeInTheDocument();
    expect(screen.getByText(/requested_by: alice/)).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText(/Approver Operator ID/i), {
      target: { value: 'bob' },
    });
    fireEvent.click(screen.getByRole('button', { name: /Approve/i }));

    await waitFor(() =>
      expect(mockedApi.approveCicdPromotion).toHaveBeenCalledWith('prm-1', 'bob'),
    );
    await waitFor(() => expect(screen.getByText(/approved_by: bob/)).toBeInTheDocument());
  });

  it('registers OIDC trust binding and artifact digest', async () => {
    mockedApi.createCicdOidcBinding.mockResolvedValue({
      id: 'oidc-1',
      tenant_id: 'ten-1',
      target_id: null,
      repo: 'acme/web-app',
      branch: 'main',
      oidc_subject: 'repo:acme/web-app:ref:refs/heads/main',
      issuer: 'https://token.actions.githubusercontent.com',
      enabled: true,
      created_at: '2026-12-10T00:05:00Z',
    });
    mockedApi.registerCicdOidcArtifact.mockResolvedValue({
      id: 'art-1',
      tenant_id: 'ten-1',
      binding_id: 'oidc-1',
      target_id: null,
      repo: 'acme/web-app',
      branch: 'main',
      oidc_subject: 'repo:acme/web-app:ref:refs/heads/main',
      artifact_name: 'bundle.tar.gz',
      digest: 'sha256:' + 'b'.repeat(64),
      workflow_run_id: 'run-77',
      verified: true,
      created_at: '2026-12-10T00:06:00Z',
    });

    render(<Sprint31CicdPanels />);

    await waitFor(() => expect(screen.getAllByText('web-app').length).toBeGreaterThan(0));

    fireEvent.change(screen.getByLabelText('OIDC Repo'), {
      target: { value: 'acme/web-app' },
    });
    fireEvent.change(screen.getByLabelText('OIDC Subject'), {
      target: { value: 'repo:acme/web-app:ref:refs/heads/main' },
    });
    fireEvent.click(screen.getByRole('button', { name: /Add OIDC Binding/i }));

    await waitFor(() =>
      expect(mockedApi.createCicdOidcBinding).toHaveBeenCalledWith({
        repo: 'acme/web-app',
        branch: 'main',
        oidc_subject: 'repo:acme/web-app:ref:refs/heads/main',
      }),
    );

    fireEvent.change(screen.getByLabelText('Artifact Name'), {
      target: { value: 'bundle.tar.gz' },
    });
    fireEvent.change(screen.getByLabelText('Artifact Digest'), {
      target: { value: 'sha256:' + 'b'.repeat(64) },
    });
    fireEvent.change(screen.getByLabelText('Workflow Run ID'), {
      target: { value: 'run-77' },
    });
    fireEvent.click(screen.getByRole('button', { name: /Register Artifact/i }));

    await waitFor(() => expect(screen.getByText(/Verified Artifact: bundle.tar.gz/)).toBeInTheDocument());
  });

it('binds a Podman target to an eligible tenant node and reports binding errors', async () => {
  mockedApi.listCicdTargets.mockResolvedValue([{
    id: 'tgt-1', tenant_id: 'ten-1', name: 'web-app', repo_url: 'https://github.com/acme/web-app.git',
    branch: 'main', provider: 'github', build_system: 'podman-dockerfile', language: 'nodejs',
    domain: 'acme.local', webhook_secret_redacted: '****9999', auto_deploy: true,
    created_at: '2026-12-10T00:00:00Z', updated_at: '2026-12-10T00:00:00Z',
  }]);
  render(<Sprint31CicdPanels />);
  await waitFor(() => expect(screen.getByLabelText('Build Target')).toHaveTextContent('web-app'));
  fireEvent.change(screen.getByLabelText('Build Target'), { target: { value: 'tgt-1' } });
  await waitFor(() => expect(screen.getByLabelText('Build node binding')).toHaveTextContent('Build node'));
  expect(screen.getByLabelText('Simulate Failure Phase')).toBeDisabled();
  fireEvent.change(screen.getByLabelText('Build node binding'), { target: { value: 'node-1' } });
  fireEvent.click(screen.getByRole('button', { name: 'Save node binding' }));
  await waitFor(() => expect(mockedApi.bindCicdWebhookNode).toHaveBeenCalledWith('tgt-1', 'node-1'));
  await screen.findByText('Build node node-1 bound to target tgt-1.');
  mockedApi.bindCicdWebhookNode.mockRejectedValueOnce(new Error('Node is not eligible'));
  fireEvent.click(screen.getByRole('button', { name: 'Save node binding' }));
  await screen.findByText('Node is not eligible');
  fireEvent.change(screen.getByLabelText('Build Commit SHA'), { target: { value: 'abc1234' } });
  fireEvent.click(screen.getByRole('button', { name: 'Trigger Build' }));
  await screen.findByText('Host builds require a full 40- or 64-character commit SHA.');
  expect(mockedApi.triggerCicdBuild).not.toHaveBeenCalled();
});

it('opens the host build job stream when the trigger returns an accepted job', async () => {
  mockedApi.triggerCicdBuild.mockResolvedValue({
    job_id: 'job-host-1', request_id: 'request-1', execution_mode: 'host',
  });
  const original = global.EventSource;
  const close = jest.fn();
  const urls: string[] = [];
  global.EventSource = class {
    constructor(url: string) { urls.push(url); }
    addEventListener = jest.fn();
    close = close;
  } as unknown as typeof EventSource;
  try {
    render(<Sprint31CicdPanels />);
    await waitFor(() => expect(screen.getByLabelText('Build Target')).toHaveTextContent('web-app'));
    fireEvent.change(screen.getByLabelText('Build Target'), { target: { value: 'tgt-1' } });
    fireEvent.change(screen.getByLabelText('Build Commit SHA'), { target: { value: 'a'.repeat(40) } });
    fireEvent.click(screen.getByRole('button', { name: 'Trigger Build' }));
    await screen.findByText('Build job job-host-1');
    await waitFor(() => expect(urls).toContain('/v1/realtime/build-jobs/job-host-1'));
    expect(screen.getByText('Host build queued as job job-host-1.')).toBeInTheDocument();
  } finally {
    global.EventSource = original;
  }
});
});

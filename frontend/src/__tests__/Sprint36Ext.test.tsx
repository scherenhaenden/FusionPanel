import React from 'react';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import '@testing-library/jest-dom';
import {
  SecurityCompliancePanel,
  SiteCspPanel,
} from '../components/Sprint36Panels';
import { api } from '../api';

jest.mock('../api', () => ({
  api: {
    listAuditHashChain: jest.fn(),
    appendAuditHashChain: jest.fn(),
    verifyAuditHashChain: jest.fn(),
    getAuditExportConfig: jest.fn(),
    upsertAuditExportConfig: jest.fn(),
    exportAuditHashChain: jest.fn(),
    listReleaseProvenances: jest.fn(),
    registerReleaseProvenance: jest.fn(),
    preflightReleaseProvenance: jest.fn(),
    listAgplBundles: jest.fn(),
    generateAgplBundle: jest.fn(),
    getSiteCspPolicy: jest.fn(),
    upsertSiteCspPolicy: jest.fn(),
    listSiteCspReports: jest.fn(),
  },
}));

const mockedApi = api as jest.Mocked<typeof api>;

describe('Sprint 36 Panels (Audit Hash Chain, SLSA Provenance, CSP & AGPL Compliance)', () => {
  beforeEach(() => {
    jest.clearAllMocks();
  });

  it('appends audit entry, verifies chain, saves redacted WORM/Syslog config, runs SLSA preflight & generates AGPL bundle', async () => {
    const sha = 'a'.repeat(64);
    mockedApi.listAuditHashChain.mockResolvedValue([]);
    mockedApi.getAuditExportConfig.mockResolvedValue(null);
    mockedApi.listReleaseProvenances.mockResolvedValue([]);
    mockedApi.listAgplBundles.mockResolvedValue([]);

    mockedApi.appendAuditHashChain.mockResolvedValue({
      seq: 1,
      id: 'aud-1',
      tenant_id: 't-1',
      prev_hash: '0'.repeat(64),
      entry_hash: sha,
      actor: 'secops@example.test',
      action: 'policy.update',
      resource: 'tenant:security',
      detail: null,
      worm_exported: false,
      created_at: '2026-12-10T00:00:00Z',
    });

    mockedApi.verifyAuditHashChain.mockResolvedValue({
      valid: true,
      checked_count: 1,
      head_hash: sha,
      tampered_seq: null,
      reason: null,
    });

    mockedApi.upsertAuditExportConfig.mockResolvedValue({
      tenant_id: 't-1',
      worm_bucket: 's3://fp-audit-worm/prod',
      worm_retention_days: 365,
      syslog_endpoint: 'tls://siem.example.test:6514',
      syslog_format: 'rfc5424',
      syslog_auth_token_configured: true,
      syslog_auth_token_redacted: '***redacted***',
      enabled: true,
      updated_at: '2026-12-10T00:00:00Z',
    });

    mockedApi.registerReleaseProvenance.mockResolvedValue({
      id: 'prov-1',
      tenant_id: 't-1',
      version: '2.0.0',
      artifact_sha256: sha,
      slsa_level: 3,
      cosign_signature: 'MEUCIQDx9sig==',
      builder_id: 'https://github.com/slsa-framework/slsa-github-generator',
      verified: true,
      created_at: '2026-12-10T00:00:00Z',
    });

    mockedApi.preflightReleaseProvenance.mockResolvedValue({
      allowed: true,
      status_code: 200,
      reason: 'verified',
      version: '2.0.0',
      provenance: null,
    });

    mockedApi.generateAgplBundle.mockResolvedValue({
      id: 'agpl-1',
      tenant_id: 't-1',
      release_version: '1.0.0-sprint36',
      license_spdx: 'AGPL-3.0-only',
      source_tarball_url: 'https://downloads.fusionpanel.local/source/fusionpanel-source.tar.gz',
      source_tarball_sha256: sha,
      dependency_notice_count: 3,
      dependencies: [],
      offer_valid_until: '2029-12-10',
      compliant: true,
      manifest_sha256: sha,
      created_at: '2026-12-10T00:00:00Z',
    });

    render(<SecurityCompliancePanel />);

    fireEvent.click(screen.getByRole('button', { name: /Append Audit Entry/i }));
    await waitFor(() => {
      expect(mockedApi.appendAuditHashChain).toHaveBeenCalled();
    });

    fireEvent.click(screen.getByRole('button', { name: /Verify Hash Chain/i }));
    await waitFor(() => {
      expect(screen.getByTestId('audit-verify-result')).toHaveTextContent('VALID');
    });

    fireEvent.change(screen.getByLabelText('Syslog Auth Token'), {
      target: { value: 'secret-token-value' },
    });
    fireEvent.click(screen.getByRole('button', { name: /Save WORM\/Syslog Config/i }));
    await waitFor(() => {
      expect(screen.getByText('***redacted***')).toBeInTheDocument();
    });

    fireEvent.change(screen.getByLabelText('Artifact SHA-256'), {
      target: { value: sha },
    });
    fireEvent.click(screen.getByRole('button', { name: /Register Provenance/i }));
    await waitFor(() => {
      expect(mockedApi.registerReleaseProvenance).toHaveBeenCalled();
    });

    fireEvent.change(screen.getByLabelText('Preflight SHA-256'), {
      target: { value: sha },
    });
    fireEvent.click(screen.getByRole('button', { name: /Run Update Preflight/i }));
    await waitFor(() => {
      expect(screen.getByTestId('provenance-preflight-result')).toHaveTextContent('ALLOWED');
    });

    fireEvent.click(screen.getByRole('button', { name: /Generate AGPL-3\.0 Bundle/i }));
    await waitFor(() => {
      expect(screen.getByText(/AGPL-3\.0-only/)).toBeInTheDocument();
    });
  });

  it('configures per-site CSP policy and renders header + violation reports', async () => {
    mockedApi.getSiteCspPolicy.mockResolvedValue({ policy: null, rendered: null });
    mockedApi.listSiteCspReports.mockResolvedValue([
      {
        id: 'rep-1',
        tenant_id: 't-1',
        site_id: 'site-1',
        document_uri: 'https://app.example.test/',
        violated_directive: 'script-src',
        effective_directive: 'script-src',
        blocked_uri: 'https://evil.example.test/x.js',
        source_file: '',
        line_number: null,
        disposition: 'report',
        created_at: '2026-12-10T00:00:00Z',
      },
    ]);
    mockedApi.upsertSiteCspPolicy.mockResolvedValue({
      policy: {
        id: 'csp-1',
        tenant_id: 't-1',
        site_id: 'site-1',
        default_src: "'self'",
        script_src: "'self'",
        style_src: "'self' 'unsafe-inline'",
        img_src: "'self' data:",
        connect_src: "'self'",
        report_only: true,
        report_uri: '/v1/websites/site-1/csp/report',
        created_at: '2026-12-10T00:00:00Z',
        updated_at: '2026-12-10T00:00:00Z',
      },
      rendered: {
        site_id: 'site-1',
        header_name: 'Content-Security-Policy-Report-Only',
        header_value: "default-src 'self'; script-src 'self'",
        nginx_snippet: 'add_header Content-Security-Policy-Report-Only ...',
      },
    });

    render(
      <SiteCspPanel
        sites={[
          {
            id: 'site-1',
            tenant_id: 't-1',
            domain: 'app.example.test',
            kind: 'static',
            state: 'active',
            created_at: '2026-12-10T00:00:00Z',
            updated_at: '2026-12-10T00:00:00Z',
          } as any,
        ]}
      />,
    );

    await waitFor(() => {
      expect(screen.getByText(/https:\/\/evil\.example\.test\/x\.js/)).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole('button', { name: /Save CSP Policy/i }));
    await waitFor(() => {
      expect(screen.getByText(/Content-Security-Policy-Report-Only:/)).toBeInTheDocument();
    });
  });
});

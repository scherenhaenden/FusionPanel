import React from 'react';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import '@testing-library/jest-dom';
import { ContractsSdksTerraformPanel } from '../components/Sprint39Panels';
import { api } from '../api';

jest.mock('../api', () => ({
  api: {
    getContractsSdks: jest.fn(),
    getTerraformState: jest.fn(),
    runContractDriftCheck: jest.fn(),
    planTerraform: jest.fn(),
    applyTerraform: jest.fn(),
    destroyTerraform: jest.fn(),
  },
}));

const mockedApi = api as jest.Mocked<typeof api>;

describe('Sprint 39 Panels (OpenAPI 3.1 Contract, Typed SDKs & Terraform Provider)', () => {
  beforeEach(() => {
    jest.clearAllMocks();
  });

  it('displays SDK artifacts and verifies zero OpenAPI route drift', async () => {
    mockedApi.getContractsSdks.mockResolvedValue({
      contract_version: '3.1.0',
      sdks: [
        {
          language: 'typescript',
          package_name: '@fusionpanel/sdk',
          version: '1.0.0',
          entry_point: 'sdks/typescript/src/index.ts',
          sha256: 'a'.repeat(64),
          bytes: 2048,
          endpoints_covered: 49,
        },
        {
          language: 'python',
          package_name: 'fusionpanel-sdk',
          version: '1.0.0',
          entry_point: 'sdks/python/fusionpanel_sdk/__init__.py',
          sha256: 'b'.repeat(64),
          bytes: 1800,
          endpoints_covered: 49,
        },
      ],
      terraform_schema: {
        format_version: '1.0',
        provider: { name: 'fusionpanel', source: 'fusionpanel/controlplane', version: '1.0.0' },
      },
    });
    mockedApi.getTerraformState.mockResolvedValue({
      resources: [],
      supported_resources: ['fusionpanel_node', 'fusionpanel_website'],
    });
    mockedApi.runContractDriftCheck.mockResolvedValue({
      id: 'dc-1',
      zero_drift: true,
      status: 'clean',
      contract_version: '3.1.0',
      checked_routes: 49,
      documented_routes: 49,
      missing_in_spec: [],
      extra_in_spec: [],
      spec_sha256: 'c'.repeat(64),
      checked_at: '2026-12-10T09:30:00Z',
    });

    render(<ContractsSdksTerraformPanel />);

    await waitFor(() => {
      expect(screen.getByText('@fusionpanel/sdk')).toBeInTheDocument();
      expect(screen.getByText('fusionpanel-sdk')).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole('button', { name: /Run Drift Check/i }));

    await waitFor(() => {
      expect(screen.getByText(/Zero drift verified across 49 routes/i)).toBeInTheDocument();
      expect(screen.getByText(/Status: clean/i)).toBeInTheDocument();
    });
  });

  it('executes Terraform plan, apply, and destroy lifecycle', async () => {
    mockedApi.getContractsSdks.mockResolvedValue({
      contract_version: '3.1.0',
      sdks: [],
      terraform_schema: {},
    });
    mockedApi.getTerraformState.mockResolvedValue({
      resources: [],
      supported_resources: ['fusionpanel_website', 'fusionpanel_database'],
    });
    mockedApi.planTerraform.mockResolvedValue({
      plan_id: 'plan-1',
      valid: true,
      format: 'hcl',
      to_add: 2,
      to_change: 0,
      to_destroy: 0,
      no_change: 0,
      summary: 'Plan: 2 to add, 0 to change, 0 to destroy (0 unchanged).',
      changes: [],
      diagnostics: [],
    });
    mockedApi.applyTerraform.mockResolvedValue({
      status: 'applied',
      applied_count: 2,
      created: 2,
      updated: 0,
      state_serial: 2,
      resources: [
        {
          id: 'r-1',
          tenant_id: 't-1',
          address: 'fusionpanel_website.app',
          resource_type: 'fusionpanel_website',
          resource_name: 'app',
          attributes: { domain: 'app.example.test' },
          state_serial: 2,
          status: 'active',
          created_at: '2026-12-10T09:30:00Z',
          updated_at: '2026-12-10T09:30:00Z',
        },
      ],
    });
    mockedApi.destroyTerraform.mockResolvedValue({
      status: 'destroyed',
      destroyed_count: 1,
      destroyed_addresses: ['fusionpanel_website.app'],
      state_serial: 3,
    });

    render(<ContractsSdksTerraformPanel />);

    await waitFor(() => {
      expect(screen.getByText(/Active State \(0 resources\)/i)).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole('button', { name: /Terraform Plan/i }));
    await waitFor(() => {
      expect(screen.getAllByText(/Plan: 2 to add, 0 to change, 0 to destroy/i).length).toBeGreaterThan(0);
    });

    fireEvent.click(screen.getByRole('button', { name: /Terraform Apply/i }));
    await waitFor(() => {
      expect(screen.getByText(/fusionpanel_website\.app \(serial #2\)/i)).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole('button', { name: /Terraform Destroy/i }));
    await waitFor(() => {
      expect(screen.getByText(/Destroyed 1 Terraform resource/i)).toBeInTheDocument();
      expect(screen.getByText(/Active State \(0 resources\)/i)).toBeInTheDocument();
    });
  });
});

import React from 'react';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import '@testing-library/jest-dom';
import { ContainerAdvancedExtPanel } from '../components/Sprint34Panels';
import { api, ContainerRecord } from '../api';

jest.mock('../api', () => ({
  api: {
    listComposeStacks: jest.fn(),
    createComposeStack: jest.fn(),
    deployComposeStack: jest.fn(),
    stopComposeStack: jest.fn(),
    deleteComposeStack: jest.fn(),
    listHostGpus: jest.fn(),
    registerHostGpu: jest.fn(),
    listGpuAllocations: jest.fn(),
    attachContainerGpuPassthrough: jest.fn(),
    detachContainerGpuPassthrough: jest.fn(),
    listSleepPolicies: jest.fn(),
    upsertContainerSleepPolicy: jest.fn(),
    checkContainerSleep: jest.fn(),
    wakeContainer: jest.fn(),
  },
}));

const mockedApi = api as jest.Mocked<typeof api>;

const sampleContainers: ContainerRecord[] = [
  {
    id: 'ctr-1',
    name: 'ml-worker',
    image: 'ghcr.io/fusionpanel/ml@sha256:' + 'a'.repeat(64),
    state: 'running',
    created_at: '2026-12-10T00:00:00Z',
    updated_at: '2026-12-10T00:00:00Z',
  },
];

describe('Sprint 34 Panels (Compose Stacks, GPU Passthrough & Idle Sleep/Wake)', () => {
  beforeEach(() => {
    jest.clearAllMocks();
  });

  it('manages Compose stack lifecycle, GPU passthrough/VRAM, and idle sleep/wake', async () => {
    const stack = {
      id: 'stack-1',
      tenant_id: 't-1',
      name: 'app-stack',
      compose_yaml: 'services:\n  web:\n    image: nginx:1.27\n',
      isolated_network: 'fp-net-app-stack',
      named_volumes: ['web_data', 'pg_data'],
      services: [
        { name: 'web', image: 'nginx:1.27', ports: ['8080:80'] },
        { name: 'db', image: 'postgres:16', ports: [] },
      ],
      allow_host_network: false,
      state: 'created',
      created_at: '2026-12-10T00:00:00Z',
      updated_at: '2026-12-10T00:00:00Z',
    };

    const gpu = {
      id: 'gpu-1',
      device_index: 0,
      vendor: 'nvidia',
      model: 'NVIDIA L4',
      vram_mb: 24576,
      vram_used_mb: 0,
      driver_version: '550.54.14',
      healthy: true,
      created_at: '2026-12-10T00:00:00Z',
      updated_at: '2026-12-10T00:00:00Z',
    };

    const policy = {
      container_id: 'ctr-1',
      tenant_id: 't-1',
      idle_timeout_secs: 300,
      wake_timeout_ms: 500,
      enabled: true,
      sleep_state: 'running',
      last_activity_at: '2026-12-10T00:00:00Z',
      wake_count: 0,
      updated_at: '2026-12-10T00:00:00Z',
    };

    mockedApi.listComposeStacks.mockResolvedValue([stack]);
    mockedApi.createComposeStack.mockResolvedValue(stack);
    mockedApi.deployComposeStack.mockResolvedValue({ ...stack, state: 'running' });
    mockedApi.stopComposeStack.mockResolvedValue({ ...stack, state: 'stopped' });
    mockedApi.deleteComposeStack.mockResolvedValue(undefined);

    mockedApi.listHostGpus.mockResolvedValue({
      gpus: [gpu],
      summary: { gpu_count: 1, total_vram_mb: 24576, used_vram_mb: 8192, free_vram_mb: 16384 },
    });
    mockedApi.registerHostGpu.mockResolvedValue(gpu);
    mockedApi.listGpuAllocations.mockResolvedValue([
      {
        id: 'alloc-1',
        tenant_id: 't-1',
        target_id: 'ctr-1',
        target_kind: 'container',
        gpu_indices: [0],
        vram_limit_mb: 8192,
        created_at: '2026-12-10T00:00:00Z',
        updated_at: '2026-12-10T00:00:00Z',
      },
    ]);
    mockedApi.attachContainerGpuPassthrough.mockResolvedValue({
      id: 'alloc-1',
      tenant_id: 't-1',
      target_id: 'ctr-1',
      target_kind: 'container',
      gpu_indices: [0],
      vram_limit_mb: 8192,
      created_at: '2026-12-10T00:00:00Z',
      updated_at: '2026-12-10T00:00:00Z',
    });

    mockedApi.listSleepPolicies.mockResolvedValue([policy]);
    mockedApi.upsertContainerSleepPolicy.mockResolvedValue(policy);
    mockedApi.checkContainerSleep.mockResolvedValue({
      container_id: 'ctr-1',
      state: 'sleeping',
      slept: true,
      idle_timeout_secs: 300,
      checked_at: '2026-12-10T00:05:00Z',
    });
    mockedApi.wakeContainer.mockResolvedValue({
      container_id: 'ctr-1',
      previous_state: 'sleeping',
      state: 'running',
      woke_in_ms: 42,
      wake_count: 1,
      woken_at: '2026-12-10T00:06:00Z',
    });

    render(<ContainerAdvancedExtPanel containers={sampleContainers} />);

    await waitFor(() => {
      expect(screen.getByText('fp-net-app-stack')).toBeInTheDocument();
      expect(screen.getByText(/8192 \/ 24576 MB VRAM used/)).toBeInTheDocument();
      expect(screen.getByText(/Timeout: 300s/)).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole('button', { name: 'Create Compose Stack' }));
    await waitFor(() => {
      expect(mockedApi.createComposeStack).toHaveBeenCalledTimes(1);
    });

    fireEvent.click(screen.getByRole('button', { name: 'Deploy' }));
    await waitFor(() => {
      expect(mockedApi.deployComposeStack).toHaveBeenCalledWith('stack-1');
    });

    fireEvent.click(screen.getByRole('button', { name: 'Attach GPU' }));
    await waitFor(() => {
      expect(mockedApi.attachContainerGpuPassthrough).toHaveBeenCalledWith('ctr-1', {
        gpu_indices: [0],
        vram_limit_mb: 8192,
      });
    });

    fireEvent.click(screen.getByRole('button', { name: 'Check Idle' }));
    await waitFor(() => {
      expect(mockedApi.checkContainerSleep).toHaveBeenCalledWith('ctr-1', 300);
    });

    fireEvent.click(screen.getByRole('button', { name: 'Wake' }));
    await waitFor(() => {
      expect(mockedApi.wakeContainer).toHaveBeenCalledWith('ctr-1');
      expect(screen.getByText(/Woke container in 42 ms/)).toBeInTheDocument();
    });
  });
});

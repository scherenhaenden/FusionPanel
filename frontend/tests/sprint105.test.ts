import { describe, it, expect, beforeEach, vi } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/svelte';
import { api, v3v4Api } from '$lib/api';
import AiPlatformPage from '../src/routes/ai-platform/+page.svelte';

describe('Sprint 105: AI & GPU Platform Console (/ai-platform)', () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    localStorage.clear();
    vi.spyOn(api, 'getWhiteLabelProfile').mockResolvedValue({} as never);
  });

  function mockEmptyLists() {
    vi.spyOn(v3v4Api, 'listGpuSlices').mockResolvedValue({ slices: [] });
    vi.spyOn(v3v4Api, 'listInferenceEndpoints').mockResolvedValue({ endpoints: [] });
    vi.spyOn(v3v4Api, 'listTrainJobs').mockResolvedValue({ jobs: [] });
    vi.spyOn(v3v4Api, 'listVectorCollections').mockResolvedValue({ collections: [] });
    vi.spyOn(v3v4Api, 'listAgentSandboxes').mockResolvedValue({ sandboxes: [] });
  }

  it('loads all 4 AI & GPU modules on mount and renders summary & tables', async () => {
    vi.spyOn(v3v4Api, 'listGpuSlices').mockResolvedValue({
      slices: [
        {
          id: 'slice-1',
          tenant_id: 't-1',
          node_id: 'gpu-node-01',
          gpu_model: 'NVIDIA H100',
          partition_mode: 'mig',
          mig_profile: '3g.40gb',
          vram_gb: 40,
          compute_units: 4,
          allocated_at: '2026-12-18T00:00:00Z',
        },
      ],
    });
    vi.spyOn(v3v4Api, 'listInferenceEndpoints').mockResolvedValue({
      endpoints: [
        {
          id: 'ep-1',
          tenant_id: 't-1',
          slice_id: 'slice-1',
          name: 'llama-prod',
          engine: 'vllm',
          model_id: 'meta-llama/Llama-3.1-70B-Instruct',
          openai_compat_path: '/v1/chat/completions',
          max_context_tokens: 32768,
          prompt_tokens_total: 100,
          completion_tokens_total: 50,
          total_tokens: 150,
          created_at: '2026-12-18T00:00:00Z',
          updated_at: '2026-12-18T00:00:00Z',
        },
      ],
    });
    vi.spyOn(v3v4Api, 'listTrainJobs').mockResolvedValue({ jobs: [] });
    vi.spyOn(v3v4Api, 'listVectorCollections').mockResolvedValue({ collections: [] });
    vi.spyOn(v3v4Api, 'listAgentSandboxes').mockResolvedValue({ sandboxes: [] });

    render(AiPlatformPage);

    expect(screen.getByRole('heading', { name: 'AI & GPU Platform' })).toBeInTheDocument();
    await waitFor(() => {
      expect(screen.getByText('NVIDIA H100')).toBeInTheDocument();
      expect(screen.getByText('llama-prod')).toBeInTheDocument();
    });
    expect(v3v4Api.listGpuSlices).toHaveBeenCalledTimes(1);
    expect(v3v4Api.listInferenceEndpoints).toHaveBeenCalledTimes(1);
    expect(v3v4Api.listTrainJobs).toHaveBeenCalledTimes(1);
    expect(v3v4Api.listVectorCollections).toHaveBeenCalledTimes(1);
    expect(v3v4Api.listAgentSandboxes).toHaveBeenCalledTimes(1);
  });

  it('displays an error alert when initial loading fails', async () => {
    vi.spyOn(v3v4Api, 'listGpuSlices').mockRejectedValue(new Error('Backend unreachable'));
    vi.spyOn(v3v4Api, 'listInferenceEndpoints').mockResolvedValue({ endpoints: [] });
    vi.spyOn(v3v4Api, 'listTrainJobs').mockResolvedValue({ jobs: [] });
    vi.spyOn(v3v4Api, 'listVectorCollections').mockResolvedValue({ collections: [] });
    vi.spyOn(v3v4Api, 'listAgentSandboxes').mockResolvedValue({ sandboxes: [] });

    render(AiPlatformPage);

    await waitFor(() => {
      expect(screen.getByRole('alert')).toHaveTextContent('Backend unreachable');
    });
  });

  it('S61 GPU Inference: allocates a GPU slice, deploys an endpoint, and meters tokens', async () => {
    mockEmptyLists();

    const allocateSpy = vi.spyOn(v3v4Api, 'allocateGpuSlice').mockResolvedValue({
      slice: {
        id: 'slice-99',
        tenant_id: 't-1',
        node_id: 'gpu-node-02',
        gpu_model: 'NVIDIA B200',
        partition_mode: 'mig',
        mig_profile: '3g.40gb',
        vram_gb: 80,
        compute_units: 8,
        allocated_at: '2026-12-18T01:00:00Z',
      },
    });
    const deploySpy = vi.spyOn(v3v4Api, 'deployInferenceEndpoint').mockResolvedValue({
      endpoint: {
        id: 'ep-99',
        tenant_id: 't-1',
        slice_id: 'slice-99',
        name: 'qwen-coder',
        engine: 'vllm',
        model_id: 'Qwen/Qwen2.5-Coder-32B',
        openai_compat_path: '/v1/chat/completions',
        max_context_tokens: 32768,
        prompt_tokens_total: 0,
        completion_tokens_total: 0,
        total_tokens: 0,
        created_at: '2026-12-18T01:05:00Z',
        updated_at: '2026-12-18T01:05:00Z',
      },
    });
    const meterSpy = vi.spyOn(v3v4Api, 'meterInferenceTokens').mockResolvedValue({
      usage: {
        id: 'usage-1',
        endpoint_id: 'ep-99',
        tenant_id: 't-1',
        request_id: 'req-abc',
        prompt_tokens: 300,
        completion_tokens: 150,
        total_tokens: 450,
        latency_ms: 28,
        recorded_at: '2026-12-18T01:06:00Z',
      },
      endpoint: {
        id: 'ep-99',
        tenant_id: 't-1',
        slice_id: 'slice-99',
        name: 'qwen-coder',
        engine: 'vllm',
        model_id: 'Qwen/Qwen2.5-Coder-32B',
        openai_compat_path: '/v1/chat/completions',
        max_context_tokens: 32768,
        prompt_tokens_total: 300,
        completion_tokens_total: 150,
        total_tokens: 450,
        created_at: '2026-12-18T01:05:00Z',
        updated_at: '2026-12-18T01:06:00Z',
      },
    });

    render(AiPlatformPage);
    await waitFor(() => expect(v3v4Api.listGpuSlices).toHaveBeenCalled());

    await fireEvent.input(screen.getByLabelText('Node ID'), { target: { value: 'gpu-node-02' } });
    await fireEvent.input(screen.getByLabelText('GPU Model'), { target: { value: 'NVIDIA B200' } });
    await fireEvent.input(screen.getByLabelText('VRAM (GB)'), { target: { value: '80' } });
    await fireEvent.input(screen.getByLabelText('Compute Units'), { target: { value: '8' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Allocate Slice' }));

    await waitFor(() => {
      expect(allocateSpy).toHaveBeenCalledWith({
        node_id: 'gpu-node-02',
        gpu_model: 'NVIDIA B200',
        partition_mode: 'mig',
        mig_profile: '3g.40gb',
        vram_gb: 80,
        compute_units: 8,
      });
      expect(screen.getByText('NVIDIA B200')).toBeInTheDocument();
    });

    await fireEvent.input(screen.getByLabelText('Endpoint Name'), { target: { value: 'qwen-coder' } });
    await fireEvent.input(screen.getByLabelText('Model ID'), { target: { value: 'Qwen/Qwen2.5-Coder-32B' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Deploy Endpoint' }));

    await waitFor(() => {
      expect(deploySpy).toHaveBeenCalledWith({
        slice_id: 'slice-99',
        name: 'qwen-coder',
        engine: 'vllm',
        model_id: 'Qwen/Qwen2.5-Coder-32B',
        openai_compat_path: '/v1/chat/completions',
        max_context_tokens: 32768,
      });
      expect(screen.getByText('qwen-coder')).toBeInTheDocument();
    });

    await fireEvent.input(screen.getByLabelText('Request ID'), { target: { value: 'req-abc' } });
    await fireEvent.input(screen.getByLabelText('Prompt'), { target: { value: '300' } });
    await fireEvent.input(screen.getByLabelText('Completion'), { target: { value: '150' } });
    await fireEvent.input(screen.getByLabelText('Latency (ms)'), { target: { value: '28' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Record Token Usage' }));

    await waitFor(() => {
      expect(meterSpy).toHaveBeenCalledWith('ep-99', {
        request_id: 'req-abc',
        prompt_tokens: 300,
        completion_tokens: 150,
        latency_ms: 28,
      });
      expect(screen.getByText(/req-abc/)).toBeInTheDocument();
    });
  });

  it('S76 Distributed GPU Training: submits a training job and records a checkpoint', async () => {
    mockEmptyLists();

    const submitSpy = vi.spyOn(v3v4Api, 'submitTrainJob').mockResolvedValue({
      job: {
        id: 'job-1',
        tenant_id: 't-1',
        name: 'pretrain-70b',
        nodes_required: 4,
        gpus_per_node: 8,
        total_gpus: 32,
        fabric: 'infiniband_rdma',
        nccl_topology: 'ring-allreduce',
        gang_scheduled: true,
        s3_checkpoint_uri: 's3://fp-checkpoints/run-01',
        checkpoint_step: 0,
        status: 'running',
        created_at: '2026-12-18T02:00:00Z',
        updated_at: '2026-12-18T02:00:00Z',
      },
    });
    const ckptSpy = vi.spyOn(v3v4Api, 'recordTrainCheckpoint').mockResolvedValue({
      job: {
        id: 'job-1',
        tenant_id: 't-1',
        name: 'pretrain-70b',
        nodes_required: 4,
        gpus_per_node: 8,
        total_gpus: 32,
        fabric: 'infiniband_rdma',
        nccl_topology: 'ring-allreduce',
        gang_scheduled: true,
        s3_checkpoint_uri: 's3://fp-checkpoints/run-01/step-1000',
        checkpoint_step: 1000,
        status: 'running',
        created_at: '2026-12-18T02:00:00Z',
        updated_at: '2026-12-18T02:10:00Z',
      },
    });

    render(AiPlatformPage);
    await waitFor(() => expect(v3v4Api.listTrainJobs).toHaveBeenCalled());

    await fireEvent.click(screen.getByRole('tab', { name: 'Distributed Training' }));
    await fireEvent.input(screen.getByLabelText('Job Name'), { target: { value: 'pretrain-70b' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Submit Training Job' }));

    await waitFor(() => {
      expect(submitSpy).toHaveBeenCalledWith({
        name: 'pretrain-70b',
        nodes_required: 4,
        available_nodes: 4,
        gpus_per_node: 8,
        fabric: 'infiniband_rdma',
        nccl_topology: 'ring-allreduce',
        s3_checkpoint_uri: 's3://fp-checkpoints/run-01',
      });
      expect(screen.getByText('pretrain-70b')).toBeInTheDocument();
    });

    await fireEvent.click(screen.getByRole('button', { name: 'Record Checkpoint' }));

    await waitFor(() => {
      expect(ckptSpy).toHaveBeenCalledWith('job-1', {
        step: 1000,
        s3_checkpoint_uri: 's3://fp-checkpoints/run-01/step-1000',
      });
      expect(screen.getByText('1000')).toBeInTheDocument();
    });
  });

  it('S77 Vector Store & RAG: creates a vector collection and runs RAG ingestion', async () => {
    mockEmptyLists();

    const createColSpy = vi.spyOn(v3v4Api, 'createVectorCollection').mockResolvedValue({
      collection: {
        id: 'col-1',
        tenant_id: 't-1',
        name: 'docs-kb',
        engine: 'qdrant_ha',
        dimensions: 1536,
        distance_metric: 'cosine',
        replicas: 3,
        hnsw_ef_construct: 128,
        vector_count: 0,
        p99_query_latency_ms: 0,
        created_at: '2026-12-18T03:00:00Z',
        updated_at: '2026-12-18T03:00:00Z',
      },
    });
    const ingestSpy = vi.spyOn(v3v4Api, 'ingestVectorCollection').mockResolvedValue({
      job: {
        id: 'rag-1',
        collection_id: 'col-1',
        tenant_id: 't-1',
        source_uri: 's3://knowledge-base/docs',
        chunks_ingested: 500,
        p99_latency_ms: 12,
        status: 'completed',
        ingested_at: '2026-12-18T03:05:00Z',
      },
      collection: {
        id: 'col-1',
        tenant_id: 't-1',
        name: 'docs-kb',
        engine: 'qdrant_ha',
        dimensions: 1536,
        distance_metric: 'cosine',
        replicas: 3,
        hnsw_ef_construct: 128,
        vector_count: 500,
        p99_query_latency_ms: 12,
        created_at: '2026-12-18T03:00:00Z',
        updated_at: '2026-12-18T03:05:00Z',
      },
    });

    render(AiPlatformPage);
    await waitFor(() => expect(v3v4Api.listVectorCollections).toHaveBeenCalled());

    await fireEvent.click(screen.getByRole('tab', { name: 'Vector Store & RAG' }));
    await fireEvent.input(screen.getByLabelText('Collection Name'), { target: { value: 'docs-kb' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Create Collection' }));

    await waitFor(() => {
      expect(createColSpy).toHaveBeenCalledWith({
        name: 'docs-kb',
        engine: 'qdrant_ha',
        dimensions: 1536,
        distance_metric: 'cosine',
        replicas: 3,
        hnsw_ef_construct: 128,
      });
      expect(screen.getByText('docs-kb')).toBeInTheDocument();
    });

    await fireEvent.click(screen.getByRole('button', { name: 'Run RAG Ingest' }));

    await waitFor(() => {
      expect(ingestSpy).toHaveBeenCalledWith('col-1', {
        source_uri: 's3://knowledge-base/docs',
        chunks_ingested: 500,
        p99_latency_ms: 12,
      });
      expect(screen.getByText(/s3:\/\/knowledge-base\/docs/)).toBeInTheDocument();
    });
  });

  it('S78 Agent Sandboxes: creates a sandbox and executes an MCP tool', async () => {
    mockEmptyLists();

    const createSbxSpy = vi.spyOn(v3v4Api, 'createAgentSandbox').mockResolvedValue({
      sandbox: {
        id: 'sbx-1',
        tenant_id: 't-1',
        name: 'research-vm',
        isolation: 'micro_vm',
        allowed_egress_hosts: ['api.openai.com', 'github.com'],
        token_budget_limit: 50000,
        tokens_used: 0,
        require_human_approval: true,
        created_at: '2026-12-18T04:00:00Z',
        updated_at: '2026-12-18T04:00:00Z',
      },
    });
    const execToolSpy = vi.spyOn(v3v4Api, 'executeAgentTool').mockResolvedValue({
      execution: {
        id: 'exec-1',
        sandbox_id: 'sbx-1',
        tenant_id: 't-1',
        tool_name: 'http_fetch',
        target_host: 'api.openai.com',
        estimated_tokens: 1200,
        human_approved: true,
        allowed: true,
        denial_reason: null,
        executed_at: '2026-12-18T04:05:00Z',
      },
      sandbox: {
        id: 'sbx-1',
        tenant_id: 't-1',
        name: 'research-vm',
        isolation: 'micro_vm',
        allowed_egress_hosts: ['api.openai.com', 'github.com'],
        token_budget_limit: 50000,
        tokens_used: 1200,
        require_human_approval: true,
        created_at: '2026-12-18T04:00:00Z',
        updated_at: '2026-12-18T04:05:00Z',
      },
    });

    render(AiPlatformPage);
    await waitFor(() => expect(v3v4Api.listAgentSandboxes).toHaveBeenCalled());

    await fireEvent.click(screen.getByRole('tab', { name: 'Agent Sandboxes' }));
    await fireEvent.input(screen.getByLabelText('Sandbox Name'), { target: { value: 'research-vm' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Create Sandbox' }));

    await waitFor(() => {
      expect(createSbxSpy).toHaveBeenCalledWith({
        name: 'research-vm',
        isolation: 'micro_vm',
        allowed_egress_hosts: ['api.openai.com', 'github.com'],
        token_budget_limit: 50000,
        require_human_approval: true,
      });
      expect(screen.getByText('research-vm')).toBeInTheDocument();
    });

    await fireEvent.click(screen.getByRole('button', { name: 'Execute Tool' }));

    await waitFor(() => {
      expect(execToolSpy).toHaveBeenCalledWith('sbx-1', {
        tool_name: 'http_fetch',
        target_host: 'api.openai.com',
        estimated_tokens: 1200,
        human_approved: true,
      });
      expect(screen.getByText('Executed MCP tool "http_fetch" (1200 tokens).')).toBeInTheDocument();
    });
  });
});

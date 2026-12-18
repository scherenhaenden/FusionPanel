<script lang="ts">
  import { onMount } from 'svelte';
  import {
    Cpu,
    Network,
    Database,
    Shield,
    RefreshCw,
    Plus,
    Activity,
    Play,
    CheckCircle2,
    AlertCircle,
  } from 'lucide-svelte';
  import DashboardLayout from '$lib/components/layout/DashboardLayout.svelte';
  import { v3v4Api } from '$lib/api';
  import { extractErrorMessage } from '$lib/utils/error';
  import type {
    GpuSlice,
    GpuPartitionMode,
    InferenceEndpoint,
    InferenceEngine,
    InferenceTokenUsage,
    DistributedTrainJob,
    InterconnectFabric,
    VectorCollection,
    VectorEngine,
    RagIngestJob,
    AgentSandboxPolicy,
    SandboxIsolation,
    McpToolExecution,
  } from '$lib/types/v3v4';

  type PlatformTab = 'gpu_inference' | 'distributed_gpu' | 'vector_store' | 'agent_sandbox';

  let activeTab = $state<PlatformTab>('gpu_inference');
  let loading = $state(true);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);

  // Loaded domain collections
  let slices = $state<GpuSlice[]>([]);
  let endpoints = $state<InferenceEndpoint[]>([]);
  let tokenUsages = $state<InferenceTokenUsage[]>([]);
  let trainJobs = $state<DistributedTrainJob[]>([]);
  let collections = $state<VectorCollection[]>([]);
  let ragJobs = $state<RagIngestJob[]>([]);
  let sandboxes = $state<AgentSandboxPolicy[]>([]);
  let toolExecutions = $state<McpToolExecution[]>([]);

  // S61: GPU Slice allocation form
  let sliceNodeId = $state('gpu-node-01');
  let sliceGpuModel = $state('NVIDIA H100');
  let slicePartitionMode = $state<GpuPartitionMode>('mig');
  let sliceMigProfile = $state('3g.40gb');
  let sliceVramGb = $state(40);
  let sliceComputeUnits = $state(4);

  // S61: Inference endpoint deployment form
  let endpointSliceId = $state('');
  let endpointName = $state('');
  let endpointEngine = $state<InferenceEngine>('vllm');
  let endpointModelId = $state('meta-llama/Llama-3.1-70B-Instruct');
  let endpointCompatPath = $state('/v1/chat/completions');
  let endpointMaxContext = $state(32768);

  // S61: Token metering form
  let meterEndpointId = $state('');
  let meterRequestId = $state('req-001');
  let meterPromptTokens = $state(256);
  let meterCompletionTokens = $state(128);
  let meterLatencyMs = $state(42);

  // S76: Distributed training job form
  let trainName = $state('');
  let trainNodesRequired = $state(4);
  let trainAvailableNodes = $state(4);
  let trainGpusPerNode = $state(8);
  let trainFabric = $state<InterconnectFabric>('infiniband_rdma');
  let trainNcclTopology = $state('ring-allreduce');
  let trainCheckpointUri = $state('s3://fp-checkpoints/run-01');

  // S76: Checkpoint recording form
  let checkpointJobId = $state('');
  let checkpointStep = $state(1000);
  let checkpointS3Uri = $state('s3://fp-checkpoints/run-01/step-1000');

  // S77: Vector collection form
  let vecName = $state('');
  let vecEngine = $state<VectorEngine>('qdrant_ha');
  let vecDimensions = $state(1536);
  let vecMetric = $state('cosine');
  let vecReplicas = $state(3);
  let vecHnswEf = $state(128);

  // S77: RAG ingest form
  let ingestCollectionId = $state('');
  let ingestSourceUri = $state('s3://knowledge-base/docs');
  let ingestChunks = $state(500);
  let ingestP99Ms = $state(12);

  // S78: Agent sandbox form
  let sbxName = $state('');
  let sbxIsolation = $state<SandboxIsolation>('micro_vm');
  let sbxEgressHosts = $state('api.openai.com, github.com');
  let sbxTokenBudget = $state(50000);
  let sbxRequireApproval = $state(true);

  // S78: MCP tool execution form
  let toolSandboxId = $state('');
  let toolName = $state('http_fetch');
  let toolTargetHost = $state('api.openai.com');
  let toolEstimatedTokens = $state(1200);
  let toolHumanApproved = $state(true);

  function syncSelections() {
    if (!endpointSliceId && slices.length > 0) endpointSliceId = slices[0].id;
    if (!meterEndpointId && endpoints.length > 0) meterEndpointId = endpoints[0].id;
    if (!checkpointJobId && trainJobs.length > 0) checkpointJobId = trainJobs[0].id;
    if (!ingestCollectionId && collections.length > 0) ingestCollectionId = collections[0].id;
    if (!toolSandboxId && sandboxes.length > 0) toolSandboxId = sandboxes[0].id;
  }

  async function loadAll() {
    loading = true;
    error = null;
    try {
      const [sliceRes, endpointRes, trainRes, vecRes, sbxRes] = await Promise.all([
        v3v4Api.listGpuSlices(),
        v3v4Api.listInferenceEndpoints(),
        v3v4Api.listTrainJobs(),
        v3v4Api.listVectorCollections(),
        v3v4Api.listAgentSandboxes(),
      ]);
      slices = sliceRes.slices ?? [];
      endpoints = endpointRes.endpoints ?? [];
      trainJobs = trainRes.jobs ?? [];
      collections = vecRes.collections ?? [];
      sandboxes = sbxRes.sandboxes ?? [];
      syncSelections();
    } catch (err) {
      error = extractErrorMessage(err, 'Failed to load AI & GPU platform resources');
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    void loadAll();
  });

  async function handleAllocateSlice(e: SubmitEvent) {
    e.preventDefault();
    if (!sliceNodeId.trim() || !sliceGpuModel.trim()) return;
    busy = true;
    error = null;
    notice = null;
    try {
      const res = await v3v4Api.allocateGpuSlice({
        node_id: sliceNodeId.trim(),
        gpu_model: sliceGpuModel.trim(),
        partition_mode: slicePartitionMode,
        mig_profile: slicePartitionMode === 'mig' && sliceMigProfile.trim() ? sliceMigProfile.trim() : null,
        vram_gb: Number(sliceVramGb),
        compute_units: Number(sliceComputeUnits),
      });
      slices = [res.slice, ...slices];
      endpointSliceId = res.slice.id;
      notice = `Allocated GPU slice ${res.slice.gpu_model} on ${res.slice.node_id}.`;
    } catch (err) {
      error = extractErrorMessage(err, 'Failed to allocate GPU slice');
    } finally {
      busy = false;
    }
  }

  async function handleDeployEndpoint(e: SubmitEvent) {
    e.preventDefault();
    if (!endpointSliceId.trim() || !endpointName.trim() || !endpointModelId.trim()) return;
    busy = true;
    error = null;
    notice = null;
    try {
      const res = await v3v4Api.deployInferenceEndpoint({
        slice_id: endpointSliceId.trim(),
        name: endpointName.trim(),
        engine: endpointEngine,
        model_id: endpointModelId.trim(),
        openai_compat_path: endpointCompatPath.trim() || null,
        max_context_tokens: Number(endpointMaxContext),
      });
      endpoints = [res.endpoint, ...endpoints];
      meterEndpointId = res.endpoint.id;
      endpointName = '';
      notice = `Deployed inference endpoint "${res.endpoint.name}" (${res.endpoint.engine}).`;
    } catch (err) {
      error = extractErrorMessage(err, 'Failed to deploy inference endpoint');
    } finally {
      busy = false;
    }
  }

  async function handleMeterTokens(e: SubmitEvent) {
    e.preventDefault();
    if (!meterEndpointId || !meterRequestId.trim()) return;
    busy = true;
    error = null;
    notice = null;
    try {
      const res = await v3v4Api.meterInferenceTokens(meterEndpointId, {
        request_id: meterRequestId.trim(),
        prompt_tokens: Number(meterPromptTokens),
        completion_tokens: Number(meterCompletionTokens),
        latency_ms: Number(meterLatencyMs),
      });
      tokenUsages = [res.usage, ...tokenUsages];
      endpoints = endpoints.map((ep) => (ep.id === res.endpoint.id ? res.endpoint : ep));
      notice = `Metered ${res.usage.total_tokens} tokens on endpoint ${res.endpoint.name}.`;
    } catch (err) {
      error = extractErrorMessage(err, 'Failed to meter inference tokens');
    } finally {
      busy = false;
    }
  }

  async function handleSubmitTrainJob(e: SubmitEvent) {
    e.preventDefault();
    if (!trainName.trim()) return;
    busy = true;
    error = null;
    notice = null;
    try {
      const res = await v3v4Api.submitTrainJob({
        name: trainName.trim(),
        nodes_required: Number(trainNodesRequired),
        available_nodes: Number(trainAvailableNodes),
        gpus_per_node: Number(trainGpusPerNode),
        fabric: trainFabric,
        nccl_topology: trainNcclTopology.trim() || undefined,
        s3_checkpoint_uri: trainCheckpointUri.trim() || null,
      });
      trainJobs = [res.job, ...trainJobs];
      checkpointJobId = res.job.id;
      trainName = '';
      notice = `Submitted distributed training job "${res.job.name}" (${res.job.total_gpus} GPUs).`;
    } catch (err) {
      error = extractErrorMessage(err, 'Failed to submit training job');
    } finally {
      busy = false;
    }
  }

  async function handleRecordCheckpoint(e: SubmitEvent) {
    e.preventDefault();
    if (!checkpointJobId || !checkpointS3Uri.trim()) return;
    busy = true;
    error = null;
    notice = null;
    try {
      const res = await v3v4Api.recordTrainCheckpoint(checkpointJobId, {
        step: Number(checkpointStep),
        s3_checkpoint_uri: checkpointS3Uri.trim(),
      });
      trainJobs = trainJobs.map((job) => (job.id === res.job.id ? res.job : job));
      notice = `Recorded checkpoint at step ${res.job.checkpoint_step} for "${res.job.name}".`;
    } catch (err) {
      error = extractErrorMessage(err, 'Failed to record training checkpoint');
    } finally {
      busy = false;
    }
  }

  async function handleCreateCollection(e: SubmitEvent) {
    e.preventDefault();
    if (!vecName.trim()) return;
    busy = true;
    error = null;
    notice = null;
    try {
      const res = await v3v4Api.createVectorCollection({
        name: vecName.trim(),
        engine: vecEngine,
        dimensions: Number(vecDimensions),
        distance_metric: vecMetric.trim() || undefined,
        replicas: Number(vecReplicas),
        hnsw_ef_construct: Number(vecHnswEf),
      });
      collections = [res.collection, ...collections];
      ingestCollectionId = res.collection.id;
      vecName = '';
      notice = `Created vector collection "${res.collection.name}" (${res.collection.engine}).`;
    } catch (err) {
      error = extractErrorMessage(err, 'Failed to create vector collection');
    } finally {
      busy = false;
    }
  }

  async function handleIngestRag(e: SubmitEvent) {
    e.preventDefault();
    if (!ingestCollectionId || !ingestSourceUri.trim()) return;
    busy = true;
    error = null;
    notice = null;
    try {
      const res = await v3v4Api.ingestVectorCollection(ingestCollectionId, {
        source_uri: ingestSourceUri.trim(),
        chunks_ingested: Number(ingestChunks),
        p99_latency_ms: Number(ingestP99Ms),
      });
      ragJobs = [res.job, ...ragJobs];
      collections = collections.map((col) => (col.id === res.collection.id ? res.collection : col));
      notice = `Ingested ${res.job.chunks_ingested} chunks into "${res.collection.name}".`;
    } catch (err) {
      error = extractErrorMessage(err, 'Failed to ingest RAG documents');
    } finally {
      busy = false;
    }
  }

  async function handleCreateSandbox(e: SubmitEvent) {
    e.preventDefault();
    if (!sbxName.trim()) return;
    busy = true;
    error = null;
    notice = null;
    try {
      const hosts = sbxEgressHosts
        .split(',')
        .map((h) => h.trim())
        .filter(Boolean);
      const res = await v3v4Api.createAgentSandbox({
        name: sbxName.trim(),
        isolation: sbxIsolation,
        allowed_egress_hosts: hosts,
        token_budget_limit: Number(sbxTokenBudget),
        require_human_approval: sbxRequireApproval,
      });
      sandboxes = [res.sandbox, ...sandboxes];
      toolSandboxId = res.sandbox.id;
      sbxName = '';
      notice = `Created agent sandbox "${res.sandbox.name}" (${res.sandbox.isolation}).`;
    } catch (err) {
      error = extractErrorMessage(err, 'Failed to create agent sandbox');
    } finally {
      busy = false;
    }
  }

  async function handleExecuteTool(e: SubmitEvent) {
    e.preventDefault();
    if (!toolSandboxId || !toolName.trim() || !toolTargetHost.trim()) return;
    busy = true;
    error = null;
    notice = null;
    try {
      const res = await v3v4Api.executeAgentTool(toolSandboxId, {
        tool_name: toolName.trim(),
        target_host: toolTargetHost.trim(),
        estimated_tokens: Number(toolEstimatedTokens),
        human_approved: toolHumanApproved,
      });
      toolExecutions = [res.execution, ...toolExecutions];
      sandboxes = sandboxes.map((s) => (s.id === res.sandbox.id ? res.sandbox : s));
      notice = res.execution.allowed
        ? `Executed MCP tool "${res.execution.tool_name}" (${res.execution.estimated_tokens} tokens).`
        : `Blocked MCP tool "${res.execution.tool_name}": ${res.execution.denial_reason ?? 'policy denied'}.`;
    } catch (err) {
      error = extractErrorMessage(err, 'Failed to execute MCP tool');
    } finally {
      busy = false;
    }
  }

  const tabs: { id: PlatformTab; label: string }[] = [
    { id: 'gpu_inference', label: 'GPU Inference' },
    { id: 'distributed_gpu', label: 'Distributed Training' },
    { id: 'vector_store', label: 'Vector Store & RAG' },
    { id: 'agent_sandbox', label: 'Agent Sandboxes' },
  ];
</script>

<DashboardLayout>
  <div class="space-y-6">
    <!-- Header -->
    <div class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
      <div>
        <h1 class="text-2xl font-bold text-gray-900 dark:text-white">AI &amp; GPU Platform</h1>
        <p class="text-sm text-gray-600 dark:text-gray-400">
          GPU MIG/vGPU slicing &amp; OpenAI-compatible inference endpoints, distributed RDMA training,
          Vector Store &amp; RAG ingestion, and MCP Agent Sandboxes.
        </p>
      </div>
      <button
        type="button"
        onclick={() => void loadAll()}
        disabled={loading || busy}
        class="inline-flex items-center gap-2 rounded-lg border border-gray-300 bg-white px-3.5 py-2 text-sm font-medium text-gray-700 shadow-sm hover:bg-gray-50 disabled:opacity-50 dark:border-gray-700 dark:bg-gray-800 dark:text-gray-200 dark:hover:bg-gray-700"
      >
        <RefreshCw class="h-4 w-4 {loading ? 'animate-spin' : ''}" />
        Refresh
      </button>
    </div>

    <!-- Summary KPI Strip -->
    <div class="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-4">
      <div class="rounded-xl border border-gray-200 bg-white p-4 dark:border-gray-800 dark:bg-gray-900">
        <div class="flex items-center justify-between text-xs font-medium text-gray-500 dark:text-gray-400">
          <span>GPU Slices / Endpoints</span>
          <Cpu class="h-4 w-4 text-indigo-500" />
        </div>
        <p class="mt-2 text-2xl font-semibold text-gray-900 dark:text-white">
          {slices.length} <span class="text-sm font-normal text-gray-500">/ {endpoints.length}</span>
        </p>
      </div>
      <div class="rounded-xl border border-gray-200 bg-white p-4 dark:border-gray-800 dark:bg-gray-900">
        <div class="flex items-center justify-between text-xs font-medium text-gray-500 dark:text-gray-400">
          <span>Distributed Train Jobs</span>
          <Network class="h-4 w-4 text-emerald-500" />
        </div>
        <p class="mt-2 text-2xl font-semibold text-gray-900 dark:text-white">{trainJobs.length}</p>
      </div>
      <div class="rounded-xl border border-gray-200 bg-white p-4 dark:border-gray-800 dark:bg-gray-900">
        <div class="flex items-center justify-between text-xs font-medium text-gray-500 dark:text-gray-400">
          <span>Vector Collections</span>
          <Database class="h-4 w-4 text-sky-500" />
        </div>
        <p class="mt-2 text-2xl font-semibold text-gray-900 dark:text-white">{collections.length}</p>
      </div>
      <div class="rounded-xl border border-gray-200 bg-white p-4 dark:border-gray-800 dark:bg-gray-900">
        <div class="flex items-center justify-between text-xs font-medium text-gray-500 dark:text-gray-400">
          <span>Agent Sandboxes</span>
          <Shield class="h-4 w-4 text-amber-500" />
        </div>
        <p class="mt-2 text-2xl font-semibold text-gray-900 dark:text-white">{sandboxes.length}</p>
      </div>
    </div>

    <!-- Status Banners -->
    {#if loading}
      <div
        role="status"
        class="rounded-lg border border-indigo-200 bg-indigo-50 px-4 py-3 text-sm text-indigo-800 dark:border-indigo-900/60 dark:bg-indigo-950/40 dark:text-indigo-200"
      >
        Loading AI &amp; GPU platform resources...
      </div>
    {/if}

    {#if error}
      <div
        role="alert"
        class="flex items-center justify-between gap-3 rounded-lg border border-red-200 bg-red-50 px-4 py-3 text-sm text-red-800 dark:border-red-900/60 dark:bg-red-950/40 dark:text-red-200"
      >
        <div class="flex items-center gap-2">
          <AlertCircle class="h-4 w-4 shrink-0" />
          <span>{error}</span>
        </div>
        <button
          type="button"
          onclick={() => (error = null)}
          class="text-xs font-medium underline hover:no-underline"
        >
          Dismiss
        </button>
      </div>
    {/if}

    {#if notice}
      <div
        role="status"
        class="flex items-center justify-between gap-3 rounded-lg border border-emerald-200 bg-emerald-50 px-4 py-3 text-sm text-emerald-800 dark:border-emerald-900/60 dark:bg-emerald-950/40 dark:text-emerald-200"
      >
        <div class="flex items-center gap-2">
          <CheckCircle2 class="h-4 w-4 shrink-0" />
          <span>{notice}</span>
        </div>
        <button
          type="button"
          onclick={() => (notice = null)}
          class="text-xs font-medium underline hover:no-underline"
        >
          Dismiss
        </button>
      </div>
    {/if}

    <!-- Module Tabs -->
    <div
      role="tablist"
      aria-label="AI and GPU Platform modules"
      class="flex flex-wrap gap-2 border-b border-gray-200 pb-2 dark:border-gray-800"
    >
      {#each tabs as tab}
        <button
          type="button"
          role="tab"
          aria-selected={activeTab === tab.id}
          onclick={() => (activeTab = tab.id)}
          class="rounded-lg px-4 py-2 text-sm font-medium transition-colors {activeTab === tab.id
            ? 'bg-indigo-600 text-white shadow-sm'
            : 'bg-gray-100 text-gray-700 hover:bg-gray-200 dark:bg-gray-800 dark:text-gray-300 dark:hover:bg-gray-700'}"
        >
          {tab.label}
        </button>
      {/each}
    </div>

    <!-- Tab 1: GPU Inference (S61) -->
    {#if activeTab === 'gpu_inference'}
      <div class="space-y-6">
        <div class="grid grid-cols-1 gap-6 lg:grid-cols-3">
          <!-- Allocate GPU Slice Form -->
          <form
            onsubmit={handleAllocateSlice}
            class="space-y-3 rounded-xl border border-gray-200 bg-white p-5 dark:border-gray-800 dark:bg-gray-900"
          >
            <h2 class="flex items-center gap-2 text-base font-semibold text-gray-900 dark:text-white">
              <Plus class="h-4 w-4 text-indigo-500" />
              Allocate GPU Slice
            </h2>
            <div>
              <label for="slice-node-id" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                Node ID
              </label>
              <input
                id="slice-node-id"
                type="text"
                bind:value={sliceNodeId}
                required
                class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <div>
              <label for="slice-gpu-model" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                GPU Model
              </label>
              <input
                id="slice-gpu-model"
                type="text"
                bind:value={sliceGpuModel}
                required
                class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <div class="grid grid-cols-2 gap-3">
              <div>
                <label for="slice-partition-mode" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                  Partition Mode
                </label>
                <select
                  id="slice-partition-mode"
                  bind:value={slicePartitionMode}
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                >
                  <option value="mig">mig</option>
                  <option value="mps">mps</option>
                  <option value="vgpu">vgpu</option>
                </select>
              </div>
              <div>
                <label for="slice-mig-profile" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                  MIG Profile
                </label>
                <input
                  id="slice-mig-profile"
                  type="text"
                  bind:value={sliceMigProfile}
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
            </div>
            <div class="grid grid-cols-2 gap-3">
              <div>
                <label for="slice-vram-gb" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                  VRAM (GB)
                </label>
                <input
                  id="slice-vram-gb"
                  type="number"
                  min="1"
                  bind:value={sliceVramGb}
                  required
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label for="slice-compute-units" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                  Compute Units
                </label>
                <input
                  id="slice-compute-units"
                  type="number"
                  min="1"
                  bind:value={sliceComputeUnits}
                  required
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
            </div>
            <button
              type="submit"
              disabled={busy}
              class="w-full rounded-lg bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-50"
            >
              Allocate Slice
            </button>
          </form>

          <!-- Deploy Inference Endpoint Form -->
          <form
            onsubmit={handleDeployEndpoint}
            class="space-y-3 rounded-xl border border-gray-200 bg-white p-5 dark:border-gray-800 dark:bg-gray-900"
          >
            <h2 class="flex items-center gap-2 text-base font-semibold text-gray-900 dark:text-white">
              <Play class="h-4 w-4 text-emerald-500" />
              Deploy Inference Endpoint
            </h2>
            <div>
              <label for="endpoint-slice-id" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                Target GPU Slice
              </label>
              <select
                id="endpoint-slice-id"
                bind:value={endpointSliceId}
                required
                class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              >
                <option value="" disabled>Select a GPU slice</option>
                {#each slices as slice}
                  <option value={slice.id}>{slice.gpu_model} ({slice.node_id} · {slice.vram_gb}GB)</option>
                {/each}
              </select>
            </div>
            <div class="grid grid-cols-2 gap-3">
              <div>
                <label for="endpoint-name" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                  Endpoint Name
                </label>
                <input
                  id="endpoint-name"
                  type="text"
                  placeholder="llama-prod"
                  bind:value={endpointName}
                  required
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label for="endpoint-engine" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                  Engine
                </label>
                <select
                  id="endpoint-engine"
                  bind:value={endpointEngine}
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                >
                  <option value="vllm">vllm</option>
                  <option value="llama_cpp">llama_cpp</option>
                </select>
              </div>
            </div>
            <div>
              <label for="endpoint-model-id" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                Model ID
              </label>
              <input
                id="endpoint-model-id"
                type="text"
                bind:value={endpointModelId}
                required
                class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <div class="grid grid-cols-2 gap-3">
              <div>
                <label for="endpoint-compat-path" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                  OpenAI Compat Path
                </label>
                <input
                  id="endpoint-compat-path"
                  type="text"
                  bind:value={endpointCompatPath}
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label for="endpoint-max-context" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                  Max Context Tokens
                </label>
                <input
                  id="endpoint-max-context"
                  type="number"
                  min="512"
                  bind:value={endpointMaxContext}
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
            </div>
            <button
              type="submit"
              disabled={busy || slices.length === 0}
              class="w-full rounded-lg bg-emerald-600 px-4 py-2 text-sm font-medium text-white hover:bg-emerald-700 disabled:opacity-50"
            >
              Deploy Endpoint
            </button>
          </form>

          <!-- Meter Inference Tokens Form -->
          <form
            onsubmit={handleMeterTokens}
            class="space-y-3 rounded-xl border border-gray-200 bg-white p-5 dark:border-gray-800 dark:bg-gray-900"
          >
            <h2 class="flex items-center gap-2 text-base font-semibold text-gray-900 dark:text-white">
              <Activity class="h-4 w-4 text-sky-500" />
              Meter Inference Tokens
            </h2>
            <div>
              <label for="meter-endpoint-id" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                Endpoint
              </label>
              <select
                id="meter-endpoint-id"
                bind:value={meterEndpointId}
                required
                class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              >
                <option value="" disabled>Select an endpoint</option>
                {#each endpoints as ep}
                  <option value={ep.id}>{ep.name} ({ep.engine})</option>
                {/each}
              </select>
            </div>
            <div>
              <label for="meter-request-id" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                Request ID
              </label>
              <input
                id="meter-request-id"
                type="text"
                bind:value={meterRequestId}
                required
                class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <div class="grid grid-cols-3 gap-2">
              <div>
                <label for="meter-prompt-tokens" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                  Prompt
                </label>
                <input
                  id="meter-prompt-tokens"
                  type="number"
                  min="0"
                  bind:value={meterPromptTokens}
                  required
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-2.5 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label for="meter-completion-tokens" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                  Completion
                </label>
                <input
                  id="meter-completion-tokens"
                  type="number"
                  min="0"
                  bind:value={meterCompletionTokens}
                  required
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-2.5 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label for="meter-latency-ms" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                  Latency (ms)
                </label>
                <input
                  id="meter-latency-ms"
                  type="number"
                  min="0"
                  bind:value={meterLatencyMs}
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-2.5 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
            </div>
            <button
              type="submit"
              disabled={busy || endpoints.length === 0}
              class="w-full rounded-lg bg-sky-600 px-4 py-2 text-sm font-medium text-white hover:bg-sky-700 disabled:opacity-50"
            >
              Record Token Usage
            </button>
          </form>
        </div>

        <!-- GPU Slices Table -->
        <div class="overflow-hidden rounded-xl border border-gray-200 bg-white dark:border-gray-800 dark:bg-gray-900">
          <div class="border-b border-gray-200 px-5 py-3 dark:border-gray-800">
            <h3 class="text-sm font-semibold text-gray-900 dark:text-white">Allocated GPU Slices</h3>
          </div>
          <div class="overflow-x-auto">
            <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-800">
              <thead class="bg-gray-50 text-left text-xs font-medium uppercase text-gray-500 dark:bg-gray-800/60 dark:text-gray-400">
                <tr>
                  <th class="px-4 py-3">Node</th>
                  <th class="px-4 py-3">GPU Model</th>
                  <th class="px-4 py-3">Partition</th>
                  <th class="px-4 py-3">MIG Profile</th>
                  <th class="px-4 py-3">VRAM</th>
                  <th class="px-4 py-3">Compute Units</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-gray-200 dark:divide-gray-800">
                {#if slices.length === 0}
                  <tr>
                    <td colspan="6" class="px-4 py-6 text-center text-gray-500 dark:text-gray-400">
                      No GPU slices allocated yet.
                    </td>
                  </tr>
                {:else}
                  {#each slices as slice}
                    <tr class="text-gray-700 dark:text-gray-300">
                      <td class="px-4 py-3 font-mono text-xs">{slice.node_id}</td>
                      <td class="px-4 py-3 font-medium text-gray-900 dark:text-white">{slice.gpu_model}</td>
                      <td class="px-4 py-3 uppercase">{slice.partition_mode}</td>
                      <td class="px-4 py-3">{slice.mig_profile ?? '—'}</td>
                      <td class="px-4 py-3">{slice.vram_gb} GB</td>
                      <td class="px-4 py-3">{slice.compute_units}</td>
                    </tr>
                  {/each}
                {/if}
              </tbody>
            </table>
          </div>
        </div>

        <!-- Inference Endpoints Table -->
        <div class="overflow-hidden rounded-xl border border-gray-200 bg-white dark:border-gray-800 dark:bg-gray-900">
          <div class="border-b border-gray-200 px-5 py-3 dark:border-gray-800">
            <h3 class="text-sm font-semibold text-gray-900 dark:text-white">Inference Endpoints</h3>
          </div>
          <div class="overflow-x-auto">
            <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-800">
              <thead class="bg-gray-50 text-left text-xs font-medium uppercase text-gray-500 dark:bg-gray-800/60 dark:text-gray-400">
                <tr>
                  <th class="px-4 py-3">Name</th>
                  <th class="px-4 py-3">Engine</th>
                  <th class="px-4 py-3">Model</th>
                  <th class="px-4 py-3">OpenAI Path</th>
                  <th class="px-4 py-3">Max Context</th>
                  <th class="px-4 py-3">Total Tokens</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-gray-200 dark:divide-gray-800">
                {#if endpoints.length === 0}
                  <tr>
                    <td colspan="6" class="px-4 py-6 text-center text-gray-500 dark:text-gray-400">
                      No inference endpoints deployed yet.
                    </td>
                  </tr>
                {:else}
                  {#each endpoints as ep}
                    <tr class="text-gray-700 dark:text-gray-300">
                      <td class="px-4 py-3 font-medium text-gray-900 dark:text-white">{ep.name}</td>
                      <td class="px-4 py-3">{ep.engine}</td>
                      <td class="px-4 py-3 font-mono text-xs">{ep.model_id}</td>
                      <td class="px-4 py-3 font-mono text-xs">{ep.openai_compat_path}</td>
                      <td class="px-4 py-3">{ep.max_context_tokens.toLocaleString()}</td>
                      <td class="px-4 py-3 font-medium">{ep.total_tokens.toLocaleString()}</td>
                    </tr>
                  {/each}
                {/if}
              </tbody>
            </table>
          </div>
        </div>

        {#if tokenUsages.length > 0}
          <div class="rounded-xl border border-gray-200 bg-white p-4 dark:border-gray-800 dark:bg-gray-900">
            <h3 class="mb-2 text-sm font-semibold text-gray-900 dark:text-white">Recent Token Metering Events</h3>
            <ul class="space-y-1 text-xs text-gray-600 dark:text-gray-400">
              {#each tokenUsages as usage}
                <li>
                  <span class="font-mono text-gray-900 dark:text-gray-200">{usage.request_id}</span> —
                  {usage.total_tokens} tokens ({usage.prompt_tokens} prompt / {usage.completion_tokens} completion) in {usage.latency_ms}ms
                </li>
              {/each}
            </ul>
          </div>
        {/if}
      </div>
    {/if}

    <!-- Tab 2: Distributed GPU Training (S76) -->
    {#if activeTab === 'distributed_gpu'}
      <div class="space-y-6">
        <div class="grid grid-cols-1 gap-6 lg:grid-cols-2">
          <!-- Submit Training Job Form -->
          <form
            onsubmit={handleSubmitTrainJob}
            class="space-y-3 rounded-xl border border-gray-200 bg-white p-5 dark:border-gray-800 dark:bg-gray-900"
          >
            <h2 class="flex items-center gap-2 text-base font-semibold text-gray-900 dark:text-white">
              <Plus class="h-4 w-4 text-emerald-500" />
              Submit Distributed Training Job
            </h2>
            <div>
              <label for="train-name" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                Job Name
              </label>
              <input
                id="train-name"
                type="text"
                placeholder="llm-pretrain-v4"
                bind:value={trainName}
                required
                class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <div class="grid grid-cols-3 gap-3">
              <div>
                <label for="train-nodes-required" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                  Nodes Required
                </label>
                <input
                  id="train-nodes-required"
                  type="number"
                  min="1"
                  bind:value={trainNodesRequired}
                  required
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label for="train-available-nodes" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                  Available Nodes
                </label>
                <input
                  id="train-available-nodes"
                  type="number"
                  min="0"
                  bind:value={trainAvailableNodes}
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label for="train-gpus-per-node" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                  GPUs / Node
                </label>
                <input
                  id="train-gpus-per-node"
                  type="number"
                  min="1"
                  bind:value={trainGpusPerNode}
                  required
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
            </div>
            <div class="grid grid-cols-2 gap-3">
              <div>
                <label for="train-fabric" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                  Interconnect Fabric
                </label>
                <select
                  id="train-fabric"
                  bind:value={trainFabric}
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                >
                  <option value="infiniband_rdma">infiniband_rdma</option>
                  <option value="nvlink">nvlink</option>
                  <option value="roce_v2">roce_v2</option>
                </select>
              </div>
              <div>
                <label for="train-nccl-topology" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                  NCCL Topology
                </label>
                <input
                  id="train-nccl-topology"
                  type="text"
                  bind:value={trainNcclTopology}
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
            </div>
            <div>
              <label for="train-checkpoint-uri" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                Initial S3 Checkpoint URI
              </label>
              <input
                id="train-checkpoint-uri"
                type="text"
                bind:value={trainCheckpointUri}
                class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <button
              type="submit"
              disabled={busy}
              class="w-full rounded-lg bg-emerald-600 px-4 py-2 text-sm font-medium text-white hover:bg-emerald-700 disabled:opacity-50"
            >
              Submit Training Job
            </button>
          </form>

          <!-- Record Checkpoint Form -->
          <form
            onsubmit={handleRecordCheckpoint}
            class="space-y-3 rounded-xl border border-gray-200 bg-white p-5 dark:border-gray-800 dark:bg-gray-900"
          >
            <h2 class="flex items-center gap-2 text-base font-semibold text-gray-900 dark:text-white">
              <Activity class="h-4 w-4 text-indigo-500" />
              Record Training Checkpoint
            </h2>
            <div>
              <label for="ckpt-job-id" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                Training Job
              </label>
              <select
                id="ckpt-job-id"
                bind:value={checkpointJobId}
                required
                class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              >
                <option value="" disabled>Select a training job</option>
                {#each trainJobs as job}
                  <option value={job.id}>{job.name} ({job.total_gpus} GPUs)</option>
                {/each}
              </select>
            </div>
            <div>
              <label for="ckpt-step" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                Checkpoint Step
              </label>
              <input
                id="ckpt-step"
                type="number"
                min="1"
                bind:value={checkpointStep}
                required
                class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <div>
              <label for="ckpt-s3-uri" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                S3 Checkpoint URI
              </label>
              <input
                id="ckpt-s3-uri"
                type="text"
                bind:value={checkpointS3Uri}
                required
                class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <button
              type="submit"
              disabled={busy || trainJobs.length === 0}
              class="w-full rounded-lg bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-50"
            >
              Record Checkpoint
            </button>
          </form>
        </div>

        <!-- Distributed Training Jobs Table -->
        <div class="overflow-hidden rounded-xl border border-gray-200 bg-white dark:border-gray-800 dark:bg-gray-900">
          <div class="border-b border-gray-200 px-5 py-3 dark:border-gray-800">
            <h3 class="text-sm font-semibold text-gray-900 dark:text-white">Distributed Training Jobs</h3>
          </div>
          <div class="overflow-x-auto">
            <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-800">
              <thead class="bg-gray-50 text-left text-xs font-medium uppercase text-gray-500 dark:bg-gray-800/60 dark:text-gray-400">
                <tr>
                  <th class="px-4 py-3">Name</th>
                  <th class="px-4 py-3">Topology</th>
                  <th class="px-4 py-3">Fabric</th>
                  <th class="px-4 py-3">Gang Scheduled</th>
                  <th class="px-4 py-3">Checkpoint Step</th>
                  <th class="px-4 py-3">Status</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-gray-200 dark:divide-gray-800">
                {#if trainJobs.length === 0}
                  <tr>
                    <td colspan="6" class="px-4 py-6 text-center text-gray-500 dark:text-gray-400">
                      No distributed training jobs submitted yet.
                    </td>
                  </tr>
                {:else}
                  {#each trainJobs as job}
                    <tr class="text-gray-700 dark:text-gray-300">
                      <td class="px-4 py-3 font-medium text-gray-900 dark:text-white">{job.name}</td>
                      <td class="px-4 py-3">{job.nodes_required}×{job.gpus_per_node} ({job.total_gpus} GPUs)</td>
                      <td class="px-4 py-3 font-mono text-xs">{job.fabric}</td>
                      <td class="px-4 py-3">{job.gang_scheduled ? 'Yes' : 'No'}</td>
                      <td class="px-4 py-3">{job.checkpoint_step}</td>
                      <td class="px-4 py-3">{job.status}</td>
                    </tr>
                  {/each}
                {/if}
              </tbody>
            </table>
          </div>
        </div>
      </div>
    {/if}

    <!-- Tab 3: Vector Store & RAG (S77) -->
    {#if activeTab === 'vector_store'}
      <div class="space-y-6">
        <div class="grid grid-cols-1 gap-6 lg:grid-cols-2">
          <!-- Create Vector Collection Form -->
          <form
            onsubmit={handleCreateCollection}
            class="space-y-3 rounded-xl border border-gray-200 bg-white p-5 dark:border-gray-800 dark:bg-gray-900"
          >
            <h2 class="flex items-center gap-2 text-base font-semibold text-gray-900 dark:text-white">
              <Plus class="h-4 w-4 text-sky-500" />
              Create Vector Collection
            </h2>
            <div class="grid grid-cols-2 gap-3">
              <div>
                <label for="vec-name" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                  Collection Name
                </label>
                <input
                  id="vec-name"
                  type="text"
                  placeholder="product-docs"
                  bind:value={vecName}
                  required
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label for="vec-engine" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                  Engine
                </label>
                <select
                  id="vec-engine"
                  bind:value={vecEngine}
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                >
                  <option value="qdrant_ha">qdrant_ha</option>
                  <option value="pgvector">pgvector</option>
                </select>
              </div>
            </div>
            <div class="grid grid-cols-2 gap-3">
              <div>
                <label for="vec-dimensions" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                  Dimensions
                </label>
                <input
                  id="vec-dimensions"
                  type="number"
                  min="1"
                  bind:value={vecDimensions}
                  required
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label for="vec-metric" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                  Distance Metric
                </label>
                <input
                  id="vec-metric"
                  type="text"
                  bind:value={vecMetric}
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
            </div>
            <div class="grid grid-cols-2 gap-3">
              <div>
                <label for="vec-replicas" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                  Replicas
                </label>
                <input
                  id="vec-replicas"
                  type="number"
                  min="1"
                  bind:value={vecReplicas}
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label for="vec-hnsw-ef" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                  HNSW ef_construct
                </label>
                <input
                  id="vec-hnsw-ef"
                  type="number"
                  min="8"
                  bind:value={vecHnswEf}
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
            </div>
            <button
              type="submit"
              disabled={busy}
              class="w-full rounded-lg bg-sky-600 px-4 py-2 text-sm font-medium text-white hover:bg-sky-700 disabled:opacity-50"
            >
              Create Collection
            </button>
          </form>

          <!-- Ingest RAG Documents Form -->
          <form
            onsubmit={handleIngestRag}
            class="space-y-3 rounded-xl border border-gray-200 bg-white p-5 dark:border-gray-800 dark:bg-gray-900"
          >
            <h2 class="flex items-center gap-2 text-base font-semibold text-gray-900 dark:text-white">
              <Play class="h-4 w-4 text-indigo-500" />
              Ingest RAG Documents
            </h2>
            <div>
              <label for="ingest-collection-id" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                Target Collection
              </label>
              <select
                id="ingest-collection-id"
                bind:value={ingestCollectionId}
                required
                class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              >
                <option value="" disabled>Select a collection</option>
                {#each collections as col}
                  <option value={col.id}>{col.name} ({col.engine})</option>
                {/each}
              </select>
            </div>
            <div>
              <label for="ingest-source-uri" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                Source URI
              </label>
              <input
                id="ingest-source-uri"
                type="text"
                bind:value={ingestSourceUri}
                required
                class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <div class="grid grid-cols-2 gap-3">
              <div>
                <label for="ingest-chunks" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                  Chunks Ingested
                </label>
                <input
                  id="ingest-chunks"
                  type="number"
                  min="1"
                  bind:value={ingestChunks}
                  required
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label for="ingest-p99-ms" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                  P99 Latency (ms)
                </label>
                <input
                  id="ingest-p99-ms"
                  type="number"
                  min="0"
                  bind:value={ingestP99Ms}
                  required
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
            </div>
            <button
              type="submit"
              disabled={busy || collections.length === 0}
              class="w-full rounded-lg bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-50"
            >
              Run RAG Ingest
            </button>
          </form>
        </div>

        <!-- Vector Collections Table -->
        <div class="overflow-hidden rounded-xl border border-gray-200 bg-white dark:border-gray-800 dark:bg-gray-900">
          <div class="border-b border-gray-200 px-5 py-3 dark:border-gray-800">
            <h3 class="text-sm font-semibold text-gray-900 dark:text-white">Vector Collections</h3>
          </div>
          <div class="overflow-x-auto">
            <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-800">
              <thead class="bg-gray-50 text-left text-xs font-medium uppercase text-gray-500 dark:bg-gray-800/60 dark:text-gray-400">
                <tr>
                  <th class="px-4 py-3">Name</th>
                  <th class="px-4 py-3">Engine</th>
                  <th class="px-4 py-3">Dimensions</th>
                  <th class="px-4 py-3">Metric</th>
                  <th class="px-4 py-3">Vectors</th>
                  <th class="px-4 py-3">P99 Latency</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-gray-200 dark:divide-gray-800">
                {#if collections.length === 0}
                  <tr>
                    <td colspan="6" class="px-4 py-6 text-center text-gray-500 dark:text-gray-400">
                      No vector collections created yet.
                    </td>
                  </tr>
                {:else}
                  {#each collections as col}
                    <tr class="text-gray-700 dark:text-gray-300">
                      <td class="px-4 py-3 font-medium text-gray-900 dark:text-white">{col.name}</td>
                      <td class="px-4 py-3 font-mono text-xs">{col.engine}</td>
                      <td class="px-4 py-3">{col.dimensions}</td>
                      <td class="px-4 py-3">{col.distance_metric}</td>
                      <td class="px-4 py-3">{col.vector_count.toLocaleString()}</td>
                      <td class="px-4 py-3">{col.p99_query_latency_ms} ms</td>
                    </tr>
                  {/each}
                {/if}
              </tbody>
            </table>
          </div>
        </div>

        {#if ragJobs.length > 0}
          <div class="rounded-xl border border-gray-200 bg-white p-4 dark:border-gray-800 dark:bg-gray-900">
            <h3 class="mb-2 text-sm font-semibold text-gray-900 dark:text-white">Recent RAG Ingest Jobs</h3>
            <ul class="space-y-1 text-xs text-gray-600 dark:text-gray-400">
              {#each ragJobs as job}
                <li>
                  <span class="font-mono text-gray-900 dark:text-gray-200">{job.source_uri}</span> —
                  {job.chunks_ingested} chunks ({job.status}, p99 {job.p99_latency_ms}ms)
                </li>
              {/each}
            </ul>
          </div>
        {/if}
      </div>
    {/if}

    <!-- Tab 4: Agent Sandboxes (S78) -->
    {#if activeTab === 'agent_sandbox'}
      <div class="space-y-6">
        <div class="grid grid-cols-1 gap-6 lg:grid-cols-2">
          <!-- Create Agent Sandbox Form -->
          <form
            onsubmit={handleCreateSandbox}
            class="space-y-3 rounded-xl border border-gray-200 bg-white p-5 dark:border-gray-800 dark:bg-gray-900"
          >
            <h2 class="flex items-center gap-2 text-base font-semibold text-gray-900 dark:text-white">
              <Plus class="h-4 w-4 text-amber-500" />
              Create Agent Sandbox
            </h2>
            <div class="grid grid-cols-2 gap-3">
              <div>
                <label for="sbx-name" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                  Sandbox Name
                </label>
                <input
                  id="sbx-name"
                  type="text"
                  placeholder="research-agent-vm"
                  bind:value={sbxName}
                  required
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label for="sbx-isolation" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                  Isolation Mode
                </label>
                <select
                  id="sbx-isolation"
                  bind:value={sbxIsolation}
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                >
                  <option value="micro_vm">micro_vm</option>
                  <option value="wasm_isolate">wasm_isolate</option>
                </select>
              </div>
            </div>
            <div>
              <label for="sbx-egress-hosts" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                Allowed Egress Hosts (comma-separated)
              </label>
              <input
                id="sbx-egress-hosts"
                type="text"
                bind:value={sbxEgressHosts}
                class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              />
            </div>
            <div class="grid grid-cols-2 items-end gap-3">
              <div>
                <label for="sbx-token-budget" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                  Token Budget Limit
                </label>
                <input
                  id="sbx-token-budget"
                  type="number"
                  min="1"
                  bind:value={sbxTokenBudget}
                  required
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <label for="sbx-require-approval" class="flex items-center gap-2 pb-2 text-xs font-medium text-gray-700 dark:text-gray-300">
                <input
                  id="sbx-require-approval"
                  type="checkbox"
                  bind:checked={sbxRequireApproval}
                  class="h-4 w-4 rounded border-gray-300 text-indigo-600"
                />
                Require Human Approval
              </label>
            </div>
            <button
              type="submit"
              disabled={busy}
              class="w-full rounded-lg bg-amber-600 px-4 py-2 text-sm font-medium text-white hover:bg-amber-700 disabled:opacity-50"
            >
              Create Sandbox
            </button>
          </form>

          <!-- Execute MCP Tool Form -->
          <form
            onsubmit={handleExecuteTool}
            class="space-y-3 rounded-xl border border-gray-200 bg-white p-5 dark:border-gray-800 dark:bg-gray-900"
          >
            <h2 class="flex items-center gap-2 text-base font-semibold text-gray-900 dark:text-white">
              <Play class="h-4 w-4 text-indigo-500" />
              Execute MCP Tool
            </h2>
            <div>
              <label for="tool-sandbox-id" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                Target Sandbox
              </label>
              <select
                id="tool-sandbox-id"
                bind:value={toolSandboxId}
                required
                class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
              >
                <option value="" disabled>Select a sandbox</option>
                {#each sandboxes as sbx}
                  <option value={sbx.id}>{sbx.name} ({sbx.isolation})</option>
                {/each}
              </select>
            </div>
            <div class="grid grid-cols-2 gap-3">
              <div>
                <label for="tool-name" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                  Tool Name
                </label>
                <input
                  id="tool-name"
                  type="text"
                  bind:value={toolName}
                  required
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <div>
                <label for="tool-target-host" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                  Target Host
                </label>
                <input
                  id="tool-target-host"
                  type="text"
                  bind:value={toolTargetHost}
                  required
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
            </div>
            <div class="grid grid-cols-2 items-end gap-3">
              <div>
                <label for="tool-estimated-tokens" class="block text-xs font-medium text-gray-700 dark:text-gray-300">
                  Estimated Tokens
                </label>
                <input
                  id="tool-estimated-tokens"
                  type="number"
                  min="1"
                  bind:value={toolEstimatedTokens}
                  required
                  class="mt-1 w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-700 dark:bg-gray-800 dark:text-white"
                />
              </div>
              <label for="tool-human-approved" class="flex items-center gap-2 pb-2 text-xs font-medium text-gray-700 dark:text-gray-300">
                <input
                  id="tool-human-approved"
                  type="checkbox"
                  bind:checked={toolHumanApproved}
                  class="h-4 w-4 rounded border-gray-300 text-indigo-600"
                />
                Human Approved
              </label>
            </div>
            <button
              type="submit"
              disabled={busy || sandboxes.length === 0}
              class="w-full rounded-lg bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-50"
            >
              Execute Tool
            </button>
          </form>
        </div>

        <!-- Agent Sandboxes Table -->
        <div class="overflow-hidden rounded-xl border border-gray-200 bg-white dark:border-gray-800 dark:bg-gray-900">
          <div class="border-b border-gray-200 px-5 py-3 dark:border-gray-800">
            <h3 class="text-sm font-semibold text-gray-900 dark:text-white">MCP Agent Sandboxes</h3>
          </div>
          <div class="overflow-x-auto">
            <table class="min-w-full divide-y divide-gray-200 text-sm dark:divide-gray-800">
              <thead class="bg-gray-50 text-left text-xs font-medium uppercase text-gray-500 dark:bg-gray-800/60 dark:text-gray-400">
                <tr>
                  <th class="px-4 py-3">Name</th>
                  <th class="px-4 py-3">Isolation</th>
                  <th class="px-4 py-3">Allowed Egress Hosts</th>
                  <th class="px-4 py-3">Token Usage</th>
                  <th class="px-4 py-3">Human Approval</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-gray-200 dark:divide-gray-800">
                {#if sandboxes.length === 0}
                  <tr>
                    <td colspan="5" class="px-4 py-6 text-center text-gray-500 dark:text-gray-400">
                      No agent sandboxes configured yet.
                    </td>
                  </tr>
                {:else}
                  {#each sandboxes as sbx}
                    <tr class="text-gray-700 dark:text-gray-300">
                      <td class="px-4 py-3 font-medium text-gray-900 dark:text-white">{sbx.name}</td>
                      <td class="px-4 py-3 font-mono text-xs">{sbx.isolation}</td>
                      <td class="px-4 py-3 font-mono text-xs">
                        {sbx.allowed_egress_hosts.length > 0 ? sbx.allowed_egress_hosts.join(', ') : 'None'}
                      </td>
                      <td class="px-4 py-3">
                        {sbx.tokens_used.toLocaleString()} / {sbx.token_budget_limit.toLocaleString()}
                      </td>
                      <td class="px-4 py-3">{sbx.require_human_approval ? 'Required' : 'Optional'}</td>
                    </tr>
                  {/each}
                {/if}
              </tbody>
            </table>
          </div>
        </div>

        {#if toolExecutions.length > 0}
          <div class="rounded-xl border border-gray-200 bg-white p-4 dark:border-gray-800 dark:bg-gray-900">
            <h3 class="mb-2 text-sm font-semibold text-gray-900 dark:text-white">Recent MCP Tool Executions</h3>
            <ul class="space-y-1 text-xs text-gray-600 dark:text-gray-400">
              {#each toolExecutions as exec}
                <li>
                  <span class="font-mono text-gray-900 dark:text-gray-200">{exec.tool_name}</span>
                  @ {exec.target_host} — {exec.allowed ? 'Allowed' : `Denied (${exec.denial_reason ?? 'policy'})`}
                  ({exec.estimated_tokens} tokens)
                </li>
              {/each}
            </ul>
          </div>
        {/if}
      </div>
    {/if}
  </div>
</DashboardLayout>

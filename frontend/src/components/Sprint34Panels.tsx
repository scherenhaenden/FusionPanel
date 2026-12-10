import React, { FormEvent, useCallback, useEffect, useState } from 'react';
import { api, ContainerRecord } from '../api';
import {
  ComposeStackRecord,
  ContainerSleepPolicyRecord,
  GpuPassthroughRecord,
  HostGpuInventoryResponse,
} from '../types/containers_adv_ext';

const DEFAULT_COMPOSE_YAML = `services:
  web:
    image: nginx:1.27
    ports:
      - "8080:80"
    volumes:
      - web_data:/usr/share/nginx/html
  db:
    image: postgres:16
    volumes:
      - pg_data:/var/lib/postgresql/data
volumes:
  web_data:
  pg_data:`;

function extractApiError(err: unknown, fallback: string): string {
  if (typeof err === 'object' && err !== null && 'response' in err) {
    const data = (
      err as { response?: { data?: { error?: { message?: string } | string; message?: string } } }
    ).response?.data;
    if (typeof data?.message === 'string' && data.message) return data.message;
    if (typeof data?.error === 'string' && data.error) return data.error;
    if (
      typeof data?.error === 'object' &&
      data.error !== null &&
      typeof data.error.message === 'string'
    ) {
      return data.error.message;
    }
  }
  if (err instanceof Error && err.message) return err.message;
  return fallback;
}

export const ContainerAdvancedExtPanel: React.FC<{ containers: ContainerRecord[] }> = ({
  containers,
}) => {
  const [stacks, setStacks] = useState<ComposeStackRecord[]>([]);
  const [gpuInventory, setGpuInventory] = useState<HostGpuInventoryResponse>({
    gpus: [],
    summary: { gpu_count: 0, total_vram_mb: 0, used_vram_mb: 0, free_vram_mb: 0 },
  });
  const [allocations, setAllocations] = useState<GpuPassthroughRecord[]>([]);
  const [sleepPolicies, setSleepPolicies] = useState<ContainerSleepPolicyRecord[]>([]);

  // Compose Stack form
  const [stackName, setStackName] = useState('app-stack');
  const [composeYaml, setComposeYaml] = useState(DEFAULT_COMPOSE_YAML);
  const [allowHostNetwork, setAllowHostNetwork] = useState(false);

  // GPU registration form
  const [gpuIndex, setGpuIndex] = useState('0');
  const [gpuVendor, setGpuVendor] = useState('nvidia');
  const [gpuModel, setGpuModel] = useState('NVIDIA L4');
  const [gpuVramMb, setGpuVramMb] = useState('24576');
  const [gpuDriver, setGpuDriver] = useState('550.54.14');

  // GPU passthrough form
  const [gpuTargetContainerId, setGpuTargetContainerId] = useState('');
  const [gpuIndicesInput, setGpuIndicesInput] = useState('0');
  const [vramLimitMb, setVramLimitMb] = useState('8192');

  // Sleep policy form
  const [sleepContainerId, setSleepContainerId] = useState('');
  const [idleTimeoutSecs, setIdleTimeoutSecs] = useState('300');
  const [wakeTimeoutMs, setWakeTimeoutMs] = useState('500');
  const [sleepEnabled, setSleepEnabled] = useState(true);

  const [statusMsg, setStatusMsg] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);

  const loadAll = useCallback(async () => {
    try {
      if (typeof api.listComposeStacks !== 'function') return;
      const [s, g, a, p] = await Promise.all([
        api.listComposeStacks(),
        api.listHostGpus(),
        api.listGpuAllocations(),
        api.listSleepPolicies(),
      ]);
      setStacks(s);
      setGpuInventory(g);
      setAllocations(a);
      setSleepPolicies(p);
    } catch {
      // Ignore initial unauthenticated load errors
    }
  }, []);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  useEffect(() => {
    if (containers.length > 0) {
      if (!gpuTargetContainerId) setGpuTargetContainerId(containers[0].id);
      if (!sleepContainerId) setSleepContainerId(containers[0].id);
    }
  }, [containers, gpuTargetContainerId, sleepContainerId]);

  const handleCreateStack = async (e: FormEvent) => {
    e.preventDefault();
    setErr(null);
    setStatusMsg(null);
    try {
      const created = await api.createComposeStack({
        name: stackName,
        compose_yaml: composeYaml,
        allow_host_network: allowHostNetwork,
      });
      setStatusMsg(
        `Created Compose stack "${created.name}" on network ${created.isolated_network}.`,
      );
      await loadAll();
    } catch (error) {
      setErr(extractApiError(error, 'Failed to create Compose stack.'));
    }
  };

  const handleStackAction = async (stackId: string, action: 'deploy' | 'stop' | 'delete') => {
    setErr(null);
    setStatusMsg(null);
    try {
      if (action === 'deploy') {
        const res = await api.deployComposeStack(stackId);
        setStatusMsg(`Stack "${res.name}" deployed (${res.state}).`);
      } else if (action === 'stop') {
        const res = await api.stopComposeStack(stackId);
        setStatusMsg(`Stack "${res.name}" stopped (${res.state}).`);
      } else {
        await api.deleteComposeStack(stackId);
        setStatusMsg('Compose stack deleted.');
      }
      await loadAll();
    } catch (error) {
      setErr(extractApiError(error, `Failed to ${action} Compose stack.`));
    }
  };

  const handleRegisterGpu = async (e: FormEvent) => {
    e.preventDefault();
    setErr(null);
    setStatusMsg(null);
    try {
      const gpu = await api.registerHostGpu({
        device_index: Number(gpuIndex) || 0,
        vendor: gpuVendor,
        model: gpuModel,
        vram_mb: Number(gpuVramMb) || 16384,
        driver_version: gpuDriver,
        healthy: true,
      });
      setStatusMsg(`Registered GPU #${gpu.device_index} (${gpu.model}, ${gpu.vram_mb} MB VRAM).`);
      await loadAll();
    } catch (error) {
      setErr(extractApiError(error, 'Failed to register GPU.'));
    }
  };

  const handleAttachGpu = async (e: FormEvent) => {
    e.preventDefault();
    if (!gpuTargetContainerId) return;
    setErr(null);
    setStatusMsg(null);
    try {
      const indices = gpuIndicesInput
        .split(',')
        .map((v) => Number(v.trim()))
        .filter((n) => !Number.isNaN(n));
      const alloc = await api.attachContainerGpuPassthrough(gpuTargetContainerId, {
        gpu_indices: indices,
        vram_limit_mb: Number(vramLimitMb) || 1024,
      });
      setStatusMsg(
        `Attached GPU(s) [${alloc.gpu_indices.join(', ')}] (${alloc.vram_limit_mb} MB VRAM) to container.`,
      );
      await loadAll();
    } catch (error) {
      setErr(extractApiError(error, 'Failed to attach GPU passthrough.'));
    }
  };

  const handleDetachGpu = async (targetId: string) => {
    setErr(null);
    setStatusMsg(null);
    try {
      await api.detachContainerGpuPassthrough(targetId);
      setStatusMsg('Detached GPU passthrough.');
      await loadAll();
    } catch (error) {
      setErr(extractApiError(error, 'Failed to detach GPU passthrough.'));
    }
  };

  const handleSaveSleepPolicy = async (e: FormEvent) => {
    e.preventDefault();
    if (!sleepContainerId) return;
    setErr(null);
    setStatusMsg(null);
    try {
      const policy = await api.upsertContainerSleepPolicy(sleepContainerId, {
        idle_timeout_secs: Number(idleTimeoutSecs) || 300,
        wake_timeout_ms: Number(wakeTimeoutMs) || 500,
        enabled: sleepEnabled,
      });
      setStatusMsg(
        `Saved sleep policy for container (${policy.idle_timeout_secs}s idle timeout).`,
      );
      await loadAll();
    } catch (error) {
      setErr(extractApiError(error, 'Failed to save sleep policy.'));
    }
  };

  const handleCheckSleep = async (containerId: string, timeoutSecs: number) => {
    setErr(null);
    setStatusMsg(null);
    try {
      const res = await api.checkContainerSleep(containerId, timeoutSecs);
      setStatusMsg(
        res.slept
          ? `Container transitioned to sleeping.`
          : `Container remains ${res.state}.`,
      );
      await loadAll();
    } catch (error) {
      setErr(extractApiError(error, 'Inactivity check failed.'));
    }
  };

  const handleWake = async (containerId: string) => {
    setErr(null);
    setStatusMsg(null);
    try {
      const res = await api.wakeContainer(containerId);
      setStatusMsg(`Woke container in ${res.woke_in_ms} ms (${res.previous_state} -> ${res.state}).`);
      await loadAll();
    } catch (error) {
      setErr(extractApiError(error, 'Failed to wake container.'));
    }
  };

  return (
    <div className="space-y-6 mt-6">
      {err && (
        <div
          role="alert"
          className="rounded-lg border border-red-200 bg-red-50 px-4 py-3 text-sm text-red-700 dark:border-red-800 dark:bg-red-900/30 dark:text-red-200"
        >
          {err}
        </div>
      )}
      {statusMsg && (
        <div className="rounded-lg border border-green-200 bg-green-50 px-4 py-3 text-sm text-green-700 dark:border-green-800 dark:bg-green-900/30 dark:text-green-200">
          {statusMsg}
        </div>
      )}

      {/* CTR-02: Docker Compose Stacks */}
      <section className="rounded-lg border border-gray-200 bg-white p-5 shadow-sm dark:border-gray-700 dark:bg-gray-800 space-y-4">
        <div>
          <h2 className="text-lg font-semibold text-gray-900 dark:text-white">
            Docker Compose Stacks
          </h2>
          <p className="text-xs text-gray-500 dark:text-gray-400">
            Deploy multi-service stacks with isolated <code>fp-net-&#123;stack&#125;</code> networks
            and Compose YAML safety validation.
          </p>
        </div>

        <form onSubmit={handleCreateStack} className="space-y-3">
          <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
            <div>
              <label
                htmlFor="compose-stack-name"
                className="block text-xs font-medium text-gray-700 dark:text-gray-300 mb-1"
              >
                Stack Name
              </label>
              <input
                id="compose-stack-name"
                type="text"
                value={stackName}
                onChange={(e) => setStackName(e.target.value)}
                className="w-full rounded border border-gray-300 bg-white px-3 py-1.5 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
              />
            </div>
            <div className="flex items-end">
              <label className="flex items-center gap-2 text-xs text-gray-700 dark:text-gray-300">
                <input
                  type="checkbox"
                  checked={allowHostNetwork}
                  onChange={(e) => setAllowHostNetwork(e.target.checked)}
                />
                Allow <code>network_mode: host</code>
              </label>
            </div>
          </div>
          <div>
            <label
              htmlFor="compose-yaml-input"
              className="block text-xs font-medium text-gray-700 dark:text-gray-300 mb-1"
            >
              Compose YAML
            </label>
            <textarea
              id="compose-yaml-input"
              rows={5}
              value={composeYaml}
              onChange={(e) => setComposeYaml(e.target.value)}
              className="w-full rounded border border-gray-300 bg-white px-3 py-2 font-mono text-xs dark:border-gray-600 dark:bg-gray-700 dark:text-white"
            />
          </div>
          <button
            type="submit"
            className="rounded bg-blue-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-blue-700"
          >
            Create Compose Stack
          </button>
        </form>

        {stacks.length > 0 && (
          <div className="overflow-x-auto">
            <table className="min-w-full text-xs">
              <thead>
                <tr className="border-b border-gray-200 dark:border-gray-700 text-left text-gray-500">
                  <th className="py-2 pr-3">Stack</th>
                  <th className="py-2 pr-3">Network</th>
                  <th className="py-2 pr-3">Services</th>
                  <th className="py-2 pr-3">Volumes</th>
                  <th className="py-2 pr-3">State</th>
                  <th className="py-2">Actions</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-gray-100 dark:divide-gray-700">
                {stacks.map((s) => (
                  <tr key={s.id}>
                    <td className="py-2 pr-3 font-medium text-gray-900 dark:text-white">
                      {s.name}
                    </td>
                    <td className="py-2 pr-3 font-mono text-gray-600 dark:text-gray-300">
                      {s.isolated_network}
                    </td>
                    <td className="py-2 pr-3 text-gray-700 dark:text-gray-300">
                      {s.services.map((svc) => svc.name).join(', ')}
                    </td>
                    <td className="py-2 pr-3 text-gray-600 dark:text-gray-400">
                      {s.named_volumes.join(', ') || '—'}
                    </td>
                    <td className="py-2 pr-3">
                      <span className="rounded bg-gray-100 px-2 py-0.5 font-medium text-gray-800 dark:bg-gray-700 dark:text-gray-200">
                        {s.state}
                      </span>
                    </td>
                    <td className="py-2 flex gap-1.5">
                      <button
                        type="button"
                        onClick={() => void handleStackAction(s.id, 'deploy')}
                        className="rounded bg-green-600 px-2 py-1 text-white hover:bg-green-700"
                      >
                        Deploy
                      </button>
                      <button
                        type="button"
                        onClick={() => void handleStackAction(s.id, 'stop')}
                        className="rounded bg-amber-600 px-2 py-1 text-white hover:bg-amber-700"
                      >
                        Stop
                      </button>
                      <button
                        type="button"
                        onClick={() => void handleStackAction(s.id, 'delete')}
                        className="rounded bg-red-600 px-2 py-1 text-white hover:bg-red-700"
                      >
                        Delete
                      </button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </section>

      {/* CTR-07: GPU Passthrough & VRAM Reporting */}
      <section className="rounded-lg border border-gray-200 bg-white p-5 shadow-sm dark:border-gray-700 dark:bg-gray-800 space-y-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h2 className="text-lg font-semibold text-gray-900 dark:text-white">
              GPU Passthrough &amp; VRAM Reporting
            </h2>
            <p className="text-xs text-gray-500 dark:text-gray-400">
              {gpuInventory.summary.gpu_count} GPUs · {gpuInventory.summary.used_vram_mb} /{' '}
              {gpuInventory.summary.total_vram_mb} MB VRAM used ({gpuInventory.summary.free_vram_mb}{' '}
              MB free)
            </p>
          </div>
        </div>

        <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
          <form onSubmit={handleRegisterGpu} className="space-y-2 rounded border border-gray-200 p-3 dark:border-gray-700">
            <h3 className="text-xs font-semibold uppercase tracking-wide text-gray-500">
              Register Host GPU
            </h3>
            <div className="grid grid-cols-2 gap-2">
              <input
                aria-label="GPU Index"
                type="number"
                value={gpuIndex}
                onChange={(e) => setGpuIndex(e.target.value)}
                placeholder="Index"
                className="rounded border border-gray-300 px-2 py-1 text-xs dark:border-gray-600 dark:bg-gray-700 dark:text-white"
              />
              <input
                aria-label="GPU Vendor"
                type="text"
                value={gpuVendor}
                onChange={(e) => setGpuVendor(e.target.value)}
                placeholder="Vendor"
                className="rounded border border-gray-300 px-2 py-1 text-xs dark:border-gray-600 dark:bg-gray-700 dark:text-white"
              />
              <input
                aria-label="GPU Model"
                type="text"
                value={gpuModel}
                onChange={(e) => setGpuModel(e.target.value)}
                placeholder="Model"
                className="rounded border border-gray-300 px-2 py-1 text-xs dark:border-gray-600 dark:bg-gray-700 dark:text-white"
              />
              <input
                aria-label="GPU VRAM MB"
                type="number"
                value={gpuVramMb}
                onChange={(e) => setGpuVramMb(e.target.value)}
                placeholder="VRAM MB"
                className="rounded border border-gray-300 px-2 py-1 text-xs dark:border-gray-600 dark:bg-gray-700 dark:text-white"
              />
              <input
                aria-label="Driver Version"
                type="text"
                value={gpuDriver}
                onChange={(e) => setGpuDriver(e.target.value)}
                placeholder="Driver Version"
                className="col-span-2 rounded border border-gray-300 px-2 py-1 text-xs dark:border-gray-600 dark:bg-gray-700 dark:text-white"
              />
            </div>
            <button
              type="submit"
              className="rounded bg-indigo-600 px-3 py-1 text-xs font-medium text-white hover:bg-indigo-700"
            >
              Register GPU
            </button>
          </form>

          <form onSubmit={handleAttachGpu} className="space-y-2 rounded border border-gray-200 p-3 dark:border-gray-700">
            <h3 className="text-xs font-semibold uppercase tracking-wide text-gray-500">
              Attach GPU Passthrough
            </h3>
            <select
              aria-label="GPU Target Container"
              value={gpuTargetContainerId}
              onChange={(e) => setGpuTargetContainerId(e.target.value)}
              className="w-full rounded border border-gray-300 px-2 py-1 text-xs dark:border-gray-600 dark:bg-gray-700 dark:text-white"
            >
              {containers.length === 0 ? (
                <option value="">No containers</option>
              ) : (
                containers.map((c) => (
                  <option key={c.id} value={c.id}>
                    {c.name} ({c.state})
                  </option>
                ))
              )}
            </select>
            <div className="grid grid-cols-2 gap-2">
              <input
                aria-label="GPU Indices"
                type="text"
                value={gpuIndicesInput}
                onChange={(e) => setGpuIndicesInput(e.target.value)}
                placeholder="0,1"
                className="rounded border border-gray-300 px-2 py-1 text-xs dark:border-gray-600 dark:bg-gray-700 dark:text-white"
              />
              <input
                aria-label="VRAM Limit MB"
                type="number"
                value={vramLimitMb}
                onChange={(e) => setVramLimitMb(e.target.value)}
                placeholder="VRAM Limit MB"
                className="rounded border border-gray-300 px-2 py-1 text-xs dark:border-gray-600 dark:bg-gray-700 dark:text-white"
              />
            </div>
            <button
              type="submit"
              disabled={!gpuTargetContainerId}
              className="rounded bg-blue-600 px-3 py-1 text-xs font-medium text-white hover:bg-blue-700 disabled:opacity-50"
            >
              Attach GPU
            </button>
          </form>
        </div>

        {gpuInventory.gpus.length > 0 && (
          <div className="space-y-1 text-xs">
            {gpuInventory.gpus.map((g) => (
              <div
                key={g.id}
                className="flex items-center justify-between rounded bg-gray-50 px-3 py-1.5 dark:bg-gray-700/50"
              >
                <span>
                  #{g.device_index} {g.model} ({g.vendor}, driver {g.driver_version})
                </span>
                <span className="font-mono">
                  {g.vram_used_mb} / {g.vram_mb} MB
                </span>
              </div>
            ))}
          </div>
        )}

        {allocations.length > 0 && (
          <div className="space-y-1 text-xs">
            {allocations.map((a) => (
              <div
                key={a.id}
                className="flex items-center justify-between rounded border border-gray-200 px-3 py-1.5 dark:border-gray-700"
              >
                <span>
                  {a.target_kind} {a.target_id} · GPUs [{a.gpu_indices.join(', ')}] ·{' '}
                  {a.vram_limit_mb} MB
                </span>
                <button
                  type="button"
                  onClick={() => void handleDetachGpu(a.target_id)}
                  className="text-red-600 hover:underline"
                >
                  Detach
                </button>
              </div>
            ))}
          </div>
        )}
      </section>

      {/* CTR-12: Idle Container Sleep / Wake */}
      <section className="rounded-lg border border-gray-200 bg-white p-5 shadow-sm dark:border-gray-700 dark:bg-gray-800 space-y-4">
        <div>
          <h2 className="text-lg font-semibold text-gray-900 dark:text-white">
            Idle Container Sleep &amp; Wake
          </h2>
          <p className="text-xs text-gray-500 dark:text-gray-400">
            Configure inactivity sleep timeouts and sub-second HTTP wake for idle containers.
          </p>
        </div>

        <form onSubmit={handleSaveSleepPolicy} className="grid grid-cols-1 md:grid-cols-4 gap-3 items-end">
          <div>
            <label
              htmlFor="sleep-container-select"
              className="block text-xs font-medium text-gray-700 dark:text-gray-300 mb-1"
            >
              Container
            </label>
            <select
              id="sleep-container-select"
              value={sleepContainerId}
              onChange={(e) => setSleepContainerId(e.target.value)}
              className="w-full rounded border border-gray-300 px-2 py-1.5 text-xs dark:border-gray-600 dark:bg-gray-700 dark:text-white"
            >
              {containers.length === 0 ? (
                <option value="">No containers</option>
              ) : (
                containers.map((c) => (
                  <option key={c.id} value={c.id}>
                    {c.name} ({c.state})
                  </option>
                ))
              )}
            </select>
          </div>
          <div>
            <label
              htmlFor="idle-timeout-secs"
              className="block text-xs font-medium text-gray-700 dark:text-gray-300 mb-1"
            >
              Idle Timeout (s)
            </label>
            <input
              id="idle-timeout-secs"
              type="number"
              value={idleTimeoutSecs}
              onChange={(e) => setIdleTimeoutSecs(e.target.value)}
              className="w-full rounded border border-gray-300 px-2 py-1.5 text-xs dark:border-gray-600 dark:bg-gray-700 dark:text-white"
            />
          </div>
          <div>
            <label
              htmlFor="wake-timeout-ms"
              className="block text-xs font-medium text-gray-700 dark:text-gray-300 mb-1"
            >
              Wake Timeout (ms)
            </label>
            <input
              id="wake-timeout-ms"
              type="number"
              value={wakeTimeoutMs}
              onChange={(e) => setWakeTimeoutMs(e.target.value)}
              className="w-full rounded border border-gray-300 px-2 py-1.5 text-xs dark:border-gray-600 dark:bg-gray-700 dark:text-white"
            />
          </div>
          <div className="flex items-center gap-3">
            <label className="flex items-center gap-1.5 text-xs text-gray-700 dark:text-gray-300">
              <input
                type="checkbox"
                checked={sleepEnabled}
                onChange={(e) => setSleepEnabled(e.target.checked)}
              />
              Enabled
            </label>
            <button
              type="submit"
              disabled={!sleepContainerId}
              className="rounded bg-blue-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-blue-700 disabled:opacity-50"
            >
              Save Sleep Policy
            </button>
          </div>
        </form>

        {sleepPolicies.length > 0 && (
          <div className="space-y-2 text-xs">
            {sleepPolicies.map((p) => (
              <div
                key={p.container_id}
                className="flex flex-wrap items-center justify-between gap-2 rounded border border-gray-200 px-3 py-2 dark:border-gray-700"
              >
                <div>
                  <span className="font-mono font-medium">{p.container_id}</span> · State:{' '}
                  <span className="font-semibold">{p.sleep_state}</span> · Timeout:{' '}
                  {p.idle_timeout_secs}s · Wakes: {p.wake_count}
                  {p.last_woke_in_ms != null ? ` (last ${p.last_woke_in_ms} ms)` : ''}
                </div>
                <div className="flex gap-1.5">
                  <button
                    type="button"
                    onClick={() => void handleCheckSleep(p.container_id, p.idle_timeout_secs)}
                    className="rounded bg-amber-600 px-2 py-1 text-white hover:bg-amber-700"
                  >
                    Check Idle
                  </button>
                  <button
                    type="button"
                    onClick={() => void handleWake(p.container_id)}
                    className="rounded bg-green-600 px-2 py-1 text-white hover:bg-green-700"
                  >
                    Wake
                  </button>
                </div>
              </div>
            ))}
          </div>
        )}
      </section>
    </div>
  );
};

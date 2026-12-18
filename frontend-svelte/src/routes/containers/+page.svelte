<script lang="ts">
  import { onMount } from 'svelte';
  import { t } from '$lib/localization';
  import {
    AlertTriangle,
    Box,
    Lock,
    Play,
    Plus,
    RefreshCw,
    RotateCw,
    Square,
    Terminal,
    Trash2,
  } from 'lucide-svelte';
  import {
    api,
    clampContainerLogLimit,
    type ContainerCatalogApp,
    type ContainerLogEntry,
    type ContainerPortMapping,
    type ContainerRecord,
    type ContainerState,
    DEFAULT_CONTAINER_LOG_LINES,
    MAX_CONTAINER_LOG_LINES,
  } from '$lib/api';
  import ContainerAutoscalingPanel from '$lib/components/ContainerAutoscalingPanel.svelte';
  import ContainerAdvancedExtPanel from '$lib/components/ContainerAdvancedExtPanel.svelte';

  const READ_ONLY_ROLES = new Set(['viewer', 'readonly', 'read_only', 'auditor']);
  const STALE_THRESHOLD_MS = 5 * 60 * 1000;
  const POLL_INTERVAL_MS = 2500;
  const LOG_LIMIT_OPTIONS = [50, 100, 200, 500];

  const TRANSITIONAL_STATES = new Set<ContainerState>([
    'creating',
    'provisioning' as ContainerState,
    'starting',
    'stopping',
    'restarting',
    'deleting',
  ]);

  const STATE_STYLES: Record<ContainerState, string> = {
    creating: 'bg-blue-100 text-blue-800 dark:bg-blue-900 dark:text-blue-200',
    starting: 'bg-blue-100 text-blue-800 dark:bg-blue-900 dark:text-blue-200',
    running: 'bg-green-100 text-green-800 dark:bg-green-900 dark:text-green-200',
    stopping: 'bg-yellow-100 text-yellow-800 dark:bg-yellow-900 dark:text-yellow-200',
    stopped: 'bg-gray-100 text-gray-800 dark:bg-gray-700 dark:text-gray-200',
    restarting: 'bg-blue-100 text-blue-800 dark:bg-blue-900 dark:text-blue-200',
    failed: 'bg-red-100 text-red-800 dark:bg-red-900 dark:text-red-200',
    deleting: 'bg-red-100 text-red-800 dark:bg-red-900 dark:text-red-200',
    unknown: 'bg-amber-100 text-amber-800 dark:bg-amber-900 dark:text-amber-200',
  };

  function extractErrorMessage(err: unknown, fallback: string): string {
    if (typeof err === 'object' && err !== null && 'response' in err) {
      const resp = (
        err as { response?: { status?: number; data?: { error?: unknown; message?: unknown } } }
      ).response;
      const data = resp?.data;
      if (typeof data?.message === 'string' && data.message) return data.message;
      if (typeof data?.error === 'string' && data.error) return data.error;
      if (
        typeof data?.error === 'object' &&
        data.error !== null &&
        'message' in data.error &&
        typeof (data.error as { message?: unknown }).message === 'string'
      ) {
        return (data.error as { message: string }).message;
      }
      if (resp?.status === 403) {
        return 'Permission denied: your role does not allow this container action.';
      }
    }
    if (err instanceof Error && err.message) return err.message;
    return fallback;
  }

  function isForbiddenError(err: unknown): boolean {
    if (typeof err === 'object' && err !== null && 'response' in err) {
      const status = (err as { response?: { status?: number } }).response?.status;
      return status === 403;
    }
    return false;
  }

  function isContainerStale(container: ContainerRecord): boolean {
    if (container.stale) return true;
    if (!container.status_updated_at) return false;
    const updatedMs = Date.parse(container.status_updated_at);
    if (Number.isNaN(updatedMs)) return false;
    return Date.now() - updatedMs > STALE_THRESHOLD_MS;
  }

  function formatPort(port: string | ContainerPortMapping): string {
    if (typeof port === 'string') return port;
    const proto = port.protocol ? `/${port.protocol}` : '';
    return `${port.host_port}:${port.container_port}${proto}`;
  }

  function formatTimestamp(value?: string | null): string {
    if (!value) return '—';
    const parsed = new Date(value);
    return Number.isNaN(parsed.getTime()) ? value : parsed.toLocaleString();
  }

  let containers = $state<ContainerRecord[]>([]);
  let catalog = $state<ContainerCatalogApp[]>([]);
  let loading = $state(true);
  let catalogLoading = $state(true);
  let busyId = $state<string | null>(null);
  let deployBusy = $state(false);

  let error = $state<string | null>(null);
  let catalogError = $state<string | null>(null);
  let staleListBanner = $state(false);

  let isReadOnly = $state(false);
  let userRoles = $state<string[]>([]);

  let showDeployModal = $state(false);
  let selectedAppId = $state('');
  let customImage = $state('');
  let containerName = $state('');
  let hostPort = $state('');
  let containerPort = $state('8080');
  let formError = $state<string | null>(null);

  let confirmRemoveTarget = $state<ContainerRecord | null>(null);

  let logsContainer = $state<ContainerRecord | null>(null);
  let logs = $state<ContainerLogEntry[]>([]);
  let logsTruncated = $state(false);
  let logLimit = $state<number>(DEFAULT_CONTAINER_LOG_LINES);
  let logsLoading = $state(false);
  let logsError = $state<string | null>(null);

  async function loadRole() {
    try {
      const me = await api.getMe();
      const roles = Array.isArray(me?.roles) ? me.roles : [];
      userRoles = roles;
      if (roles.length > 0 && roles.every((r) => READ_ONLY_ROLES.has(r.toLowerCase()))) {
        isReadOnly = true;
      }
    } catch {
      // Non-fatal: backend still enforces RBAC and returns 403 on unauthorized mutations
    }
  }

  async function loadContainers(isInitial = false) {
    if (isInitial) loading = true;
    try {
      const list = await api.getContainers();
      containers = list;
      error = null;
      staleListBanner = false;
    } catch (err) {
      error = extractErrorMessage(err, 'Failed to load containers');
      if (containers.length > 0) {
        staleListBanner = true;
      }
    } finally {
      if (isInitial) loading = false;
    }
  }

  async function loadCatalog() {
    catalogLoading = true;
    catalogError = null;
    try {
      const apps = await api.getContainerCatalog();
      catalog = apps;
      if (apps.length > 0 && !selectedAppId) {
        selectedAppId = apps[0].id;
      }
    } catch (err) {
      catalogError = extractErrorMessage(err, 'Failed to load app catalog');
    } finally {
      catalogLoading = false;
    }
  }

  onMount(() => {
    void loadRole();
    void loadContainers(true);
    void loadCatalog();
  });

  let hasTransitional = $derived(containers.some((c) => TRANSITIONAL_STATES.has(c.state)));

  $effect(() => {
    if (!hasTransitional) return;
    const timer = window.setTimeout(() => {
      void loadContainers(false);
    }, POLL_INTERVAL_MS);
    return () => window.clearTimeout(timer);
  });

  let selectedCatalogApp = $derived(catalog.find((app) => app.id === selectedAppId) || null);

  $effect(() => {
    if (selectedCatalogApp && selectedCatalogApp.default_port != null) {
      hostPort = String(selectedCatalogApp.default_port);
    } else {
      hostPort = '';
    }
  });

  async function loadLogs(containerId: string, limit: number) {
    const bounded = clampContainerLogLimit(limit);
    logsLoading = true;
    logsError = null;
    try {
      const res = await api.getContainerLogs(containerId, bounded);
      const entries = res.logs || [];
      const wasClipped = Boolean(res.truncated) || entries.length > bounded;
      logs = entries.slice(-bounded);
      logsTruncated = wasClipped;
    } catch (err) {
      logs = [];
      logsTruncated = false;
      logsError = extractErrorMessage(err, 'Failed to load container logs');
    } finally {
      logsLoading = false;
    }
  }

  function openLogs(container: ContainerRecord) {
    logsContainer = container;
    logs = [];
    logsTruncated = false;
    logsError = null;
    void loadLogs(container.id, logLimit);
  }

  function handleLogLimitChange(newLimit: number) {
    const bounded = clampContainerLogLimit(newLimit);
    logLimit = bounded;
    if (logsContainer) {
      void loadLogs(logsContainer.id, bounded);
    }
  }

  async function handleDeploy(e: SubmitEvent) {
    e.preventDefault();
    if (isReadOnly) return;

    const trimmedName = containerName.trim();
    const effectiveImage = customImage.trim() || selectedCatalogApp?.image || '';
    if (!effectiveImage) {
      formError = 'Please select a pinned app from the catalog or enter a digest-pinned image.';
      return;
    }
    if (!trimmedName || !/^[a-zA-Z0-9][a-zA-Z0-9_.-]*$/.test(trimmedName)) {
      formError =
        'Container name must start with a letter or digit and use only letters, digits, ., _, or -.';
      return;
    }

    let parsedPort: number | undefined;
    if (hostPort.trim() !== '') {
      const portNum = Number(hostPort.trim());
      if (!Number.isInteger(portNum) || portNum < 1 || portNum > 65535) {
        formError = 'Host port must be an integer between 1 and 65535.';
        return;
      }
      parsedPort = portNum;
    }

    const targetPortNum = Number(containerPort.trim() || '8080');
    if (!Number.isInteger(targetPortNum) || targetPortNum < 1 || targetPortNum > 65535) {
      formError = 'Container port must be an integer between 1 and 65535.';
      return;
    }

    deployBusy = true;
    formError = null;
    error = null;
    try {
      const useExplicitPorts = customImage.trim() !== '' || targetPortNum !== 8080;
      await api.createContainer({
        name: trimmedName,
        app_id: selectedCatalogApp?.id ?? 'custom',
        image: effectiveImage,
        ...(parsedPort !== undefined
          ? useExplicitPorts
            ? { ports: [{ host_port: parsedPort, container_port: targetPortNum, protocol: 'tcp' }] }
            : { port: parsedPort }
          : {}),
      });
      containerName = '';
      customImage = '';
      showDeployModal = false;
      await loadContainers(false);
    } catch (err) {
      if (isForbiddenError(err)) isReadOnly = true;
      formError = extractErrorMessage(err, 'Failed to deploy container');
    } finally {
      deployBusy = false;
    }
  }

  async function handleLifecycleAction(
    container: ContainerRecord,
    action: 'start' | 'stop' | 'restart',
  ) {
    if (isReadOnly) return;
    busyId = container.id;
    error = null;
    try {
      if (action === 'start') await api.startContainer(container.id);
      if (action === 'stop') await api.stopContainer(container.id);
      if (action === 'restart') await api.restartContainer(container.id);
      await loadContainers(false);
    } catch (err) {
      if (isForbiddenError(err)) isReadOnly = true;
      error = extractErrorMessage(err, `Failed to ${action} container "${container.name}"`);
    } finally {
      busyId = null;
    }
  }

  async function handleConfirmRemove() {
    if (!confirmRemoveTarget || isReadOnly) return;
    const target = confirmRemoveTarget;
    busyId = target.id;
    error = null;
    try {
      await api.removeContainer(target.id);
      confirmRemoveTarget = null;
      if (logsContainer?.id === target.id) {
        logsContainer = null;
        logs = [];
      }
      await loadContainers(false);
    } catch (err) {
      if (isForbiddenError(err)) isReadOnly = true;
      error = extractErrorMessage(err, `Failed to remove container "${target.name}"`);
      confirmRemoveTarget = null;
    } finally {
      busyId = null;
    }
  }
</script>

<div class="space-y-6">
  <div class="flex flex-col sm:flex-row sm:items-center sm:justify-between gap-4">
    <div>
      <h1 class="text-2xl font-bold text-gray-900 dark:text-white flex items-center gap-2">
        <Box class="w-6 h-6 text-blue-600 dark:text-blue-400" />{t('Containers')}
      </h1>
      <p class="text-sm text-gray-500 dark:text-gray-400">
        Deploy pinned catalog apps, monitor container status, inspect bounded logs, and manage lifecycle actions.
      </p>
    </div>
    <div class="flex items-center gap-3">
      <button
        type="button"
        onclick={() => void loadContainers(false)}
        class="inline-flex items-center gap-1.5 rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm font-medium text-gray-700 hover:bg-gray-50 dark:border-gray-600 dark:bg-gray-800 dark:text-gray-200 dark:hover:bg-gray-700"
      >
        <RefreshCw class="w-4 h-4" />{t('Refresh')}
      </button>
      <button
        type="button"
        disabled={isReadOnly}
        onclick={() => {
          formError = null;
          showDeployModal = true;
        }}
        class="inline-flex items-center gap-1.5 rounded-lg bg-blue-600 px-4 py-2 text-sm font-medium text-white hover:bg-blue-700 disabled:opacity-50 disabled:cursor-not-allowed"
      >
        <Plus class="w-4 h-4" />{t('Deploy App')}
      </button>
    </div>
  </div>

  {#if isReadOnly}
    <div
      role="status"
      class="flex items-center gap-2 rounded-lg border border-amber-300 bg-amber-50 p-3 text-sm text-amber-800 dark:border-amber-700 dark:bg-amber-900/30 dark:text-amber-200"
    >
      <Lock class="w-4 h-4 shrink-0" />
      <span>
        Read-only access{userRoles.length > 0 ? ` (${userRoles.join(', ')})` : ''}: container deployment and lifecycle actions are disabled.
      </span>
    </div>
  {/if}

  {#if staleListBanner}
    <div
      role="status"
      class="flex items-center gap-2 rounded-lg border border-amber-300 bg-amber-50 p-3 text-sm text-amber-800 dark:border-amber-700 dark:bg-amber-900/30 dark:text-amber-200"
    >
      <AlertTriangle class="w-4 h-4 shrink-0" />
      <span>Showing previously loaded container data; status may be stale until refresh succeeds.</span>
    </div>
  {/if}

  {#if error}
    <div
      role="alert"
      class="rounded-lg border border-red-300 bg-red-50 p-3 text-sm text-red-700 dark:border-red-700 dark:bg-red-900/30 dark:text-red-200"
    >
      {error}
    </div>
  {/if}

  <div class="bg-white dark:bg-gray-800 rounded-lg border border-gray-200 dark:border-gray-700 overflow-hidden">
    {#if loading}
      <div class="p-8 text-center text-sm text-gray-500 dark:text-gray-400">
        {t('Loading containers...')}
      </div>
    {:else if containers.length === 0 && !error}
      <div class="p-8 text-center space-y-2">
        <p class="text-sm font-medium text-gray-900 dark:text-white">
          {t('No containers deployed yet.')}
        </p>
        <p class="text-xs text-gray-500 dark:text-gray-400">
          {isReadOnly
            ? 'Contact an administrator to deploy an application from the pinned catalog.'
            : 'Select a pinned image from the app catalog to deploy your first container.'}
        </p>
      </div>
    {:else if containers.length === 0}
      <div class="p-8 text-center">
        <button
          type="button"
          onclick={() => void loadContainers(true)}
          class="inline-flex items-center gap-1.5 rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm font-medium text-gray-700 hover:bg-gray-50 dark:border-gray-600 dark:bg-gray-800 dark:text-gray-200 dark:hover:bg-gray-700"
        >
          <RefreshCw class="w-4 h-4" />{t('Retry')}
        </button>
      </div>
    {:else}
      <div class="overflow-x-auto">
        <table class="w-full text-left text-sm text-gray-600 dark:text-gray-300">
          <thead class="bg-gray-50 dark:bg-gray-700/50 text-xs uppercase text-gray-500 dark:text-gray-400">
            <tr>
              <th class="px-4 py-3">{t('Container')}</th>
              <th class="px-4 py-3">{t('Pinned Image')}</th>
              <th class="px-4 py-3">{t('Status')}</th>
              <th class="px-4 py-3">{t('Ports')}</th>
              <th class="px-4 py-3 text-right">{t('Actions')}</th>
            </tr>
          </thead>
          <tbody class="divide-y divide-gray-200 dark:divide-gray-700">
            {#each containers as container (container.id)}
              {@const stale = isContainerStale(container)}
              {@const isBusy = busyId === container.id}
              {@const isRunning = container.state === 'running'}
              {@const isTransitional = TRANSITIONAL_STATES.has(container.state)}
              {@const badgeStyle = STATE_STYLES[container.state] || STATE_STYLES.unknown}
              <tr class="hover:bg-gray-50 dark:hover:bg-gray-700/30">
                <td class="px-4 py-3">
                  <div class="font-medium text-gray-900 dark:text-white">{container.name}</div>
                  <div class="text-xs text-gray-400 font-mono">{container.id}</div>
                  {#if container.last_error}
                    <div class="mt-1 text-xs text-red-600 dark:text-red-400">
                      {container.last_error}
                    </div>
                  {/if}
                </td>
                <td class="px-4 py-3 font-mono text-xs text-gray-700 dark:text-gray-300">
                  {container.image}
                </td>
                <td class="px-4 py-3">
                  <div class="flex flex-wrap items-center gap-1.5">
                    <span class={`inline-flex rounded-full px-2.5 py-0.5 text-xs font-medium ${badgeStyle}`}>
                      {container.state}
                    </span>
                    {#if stale}
                      <span
                        class="inline-flex items-center gap-1 rounded-full bg-amber-100 px-2 py-0.5 text-xs font-medium text-amber-800 dark:bg-amber-900/60 dark:text-amber-200"
                        title={`Last updated: ${formatTimestamp(container.status_updated_at || container.updated_at)}`}
                      >
                        <AlertTriangle class="w-3 h-3" />{t('Stale')}
                      </span>
                    {/if}
                  </div>
                  {#if container.status_text}
                    <div class="mt-1 text-xs text-gray-500 dark:text-gray-400">
                      {container.status_text}
                    </div>
                  {/if}
                </td>
                <td class="px-4 py-3 text-xs font-mono">
                  {container.ports && container.ports.length > 0
                    ? container.ports.map(formatPort).join(', ')
                    : '—'}
                </td>
                <td class="px-4 py-3">
                  <div class="flex items-center justify-end gap-1.5 flex-wrap">
                    {#if !isRunning}
                      <button
                        type="button"
                        disabled={isReadOnly || isBusy || isTransitional}
                        onclick={() => void handleLifecycleAction(container, 'start')}
                        class="inline-flex items-center gap-1 rounded border border-green-300 px-2 py-1 text-xs font-medium text-green-700 hover:bg-green-50 disabled:opacity-50 disabled:cursor-not-allowed dark:border-green-700 dark:text-green-300 dark:hover:bg-green-900/30"
                        aria-label={`Start ${container.name}`}
                      >
                        <Play class="w-3 h-3" />{t('Start')}
                      </button>
                    {/if}
                    {#if isRunning}
                      <button
                        type="button"
                        disabled={isReadOnly || isBusy || isTransitional}
                        onclick={() => void handleLifecycleAction(container, 'stop')}
                        class="inline-flex items-center gap-1 rounded border border-amber-300 px-2 py-1 text-xs font-medium text-amber-700 hover:bg-amber-50 disabled:opacity-50 disabled:cursor-not-allowed dark:border-amber-700 dark:text-amber-300 dark:hover:bg-amber-900/30"
                        aria-label={`Stop ${container.name}`}
                      >
                        <Square class="w-3 h-3" />{t('Stop')}
                      </button>
                    {/if}
                    <button
                      type="button"
                      disabled={isReadOnly || isBusy || isTransitional}
                      onclick={() => void handleLifecycleAction(container, 'restart')}
                      class="inline-flex items-center gap-1 rounded border border-gray-300 px-2 py-1 text-xs font-medium text-gray-700 hover:bg-gray-50 disabled:opacity-50 disabled:cursor-not-allowed dark:border-gray-600 dark:text-gray-200 dark:hover:bg-gray-700"
                      aria-label={`Restart ${container.name}`}
                    >
                      <RotateCw class="w-3 h-3" />{t('Restart')}
                    </button>
                    <button
                      type="button"
                      onclick={() => openLogs(container)}
                      class="inline-flex items-center gap-1 rounded border border-blue-300 px-2 py-1 text-xs font-medium text-blue-700 hover:bg-blue-50 dark:border-blue-700 dark:text-blue-300 dark:hover:bg-blue-900/30"
                      aria-label={`Logs ${container.name}`}
                    >
                      <Terminal class="w-3 h-3" />{t('Logs')}
                    </button>
                    <button
                      type="button"
                      disabled={isReadOnly || isBusy}
                      onclick={() => (confirmRemoveTarget = container)}
                      class="inline-flex items-center gap-1 rounded border border-red-300 px-2 py-1 text-xs font-medium text-red-700 hover:bg-red-50 disabled:opacity-50 disabled:cursor-not-allowed dark:border-red-700 dark:text-red-300 dark:hover:bg-red-900/30"
                      aria-label={`Remove ${container.name}`}
                    >
                      <Trash2 class="w-3 h-3" />{t('Remove')}
                    </button>
                  </div>
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/if}
  </div>

  <!-- Bounded Logs Viewer -->
  {#if logsContainer}
    <section
      aria-label="Container Logs"
      class="bg-white dark:bg-gray-800 rounded-lg border border-gray-200 dark:border-gray-700 p-4 space-y-3"
    >
      <div class="flex flex-col sm:flex-row sm:items-center sm:justify-between gap-2">
        <div>
          <h2 class="text-base font-semibold text-gray-900 dark:text-white">
            Logs: {logsContainer.name}
          </h2>
          <p class="text-xs text-gray-500 dark:text-gray-400">
            Bounded tail view (max {MAX_CONTAINER_LOG_LINES} lines).
          </p>
        </div>
        <div class="flex items-center gap-2">
          <label for="container-log-limit" class="text-xs text-gray-600 dark:text-gray-300">
            {t('Line limit')}
          </label>
          <select
            id="container-log-limit"
            value={logLimit}
            onchange={(e) => handleLogLimitChange(Number((e.currentTarget as HTMLSelectElement).value))}
            class="rounded border border-gray-300 bg-white px-2 py-1 text-xs text-gray-800 dark:border-gray-600 dark:bg-gray-700 dark:text-gray-100"
          >
            {#each LOG_LIMIT_OPTIONS as opt (opt)}
              <option value={opt}>{opt} lines</option>
            {/each}
          </select>
          <button
            type="button"
            onclick={() => logsContainer && void loadLogs(logsContainer.id, logLimit)}
            class="inline-flex items-center gap-1 rounded border border-gray-300 px-2.5 py-1 text-xs font-medium text-gray-700 hover:bg-gray-50 dark:border-gray-600 dark:text-gray-200 dark:hover:bg-gray-700"
          >
            <RefreshCw class="w-3 h-3" />{t('Reload Logs')}
          </button>
          <button
            type="button"
            onclick={() => {
              logsContainer = null;
              logs = [];
              logsError = null;
            }}
            class="rounded border border-gray-300 px-2.5 py-1 text-xs font-medium text-gray-700 hover:bg-gray-50 dark:border-gray-600 dark:text-gray-200 dark:hover:bg-gray-700"
          >
            {t('Close')}
          </button>
        </div>
      </div>

      {#if logsTruncated}
        <div
          role="status"
          class="rounded border border-amber-300 bg-amber-50 px-3 py-2 text-xs text-amber-800 dark:border-amber-700 dark:bg-amber-900/30 dark:text-amber-200"
        >
          Log output truncated to the latest {logLimit} lines (limit {MAX_CONTAINER_LOG_LINES}).
        </div>
      {/if}

      {#if logsError}
        <div
          role="alert"
          class="rounded border border-red-300 bg-red-50 px-3 py-2 text-xs text-red-700 dark:border-red-700 dark:bg-red-900/30 dark:text-red-200"
        >
          {logsError}
        </div>
      {/if}

      {#if logsLoading}
        <div class="py-4 text-xs text-gray-500 dark:text-gray-400">Loading logs...</div>
      {:else if logs.length === 0}
        <div class="py-4 text-xs text-gray-500 dark:text-gray-400">No log output available.</div>
      {:else}
        <pre class="max-h-72 overflow-y-auto rounded bg-gray-900 p-3 text-xs text-gray-100 font-mono whitespace-pre-wrap">{logs
          .map((entry) => {
            const prefix = [entry.timestamp, entry.stream].filter(Boolean).join(' ');
            return prefix ? `[${prefix}] ${entry.text}` : entry.text;
          })
          .join('\n')}</pre>
      {/if}
    </section>
  {/if}

  <!-- Deploy App Modal (Pinned Catalog) -->
  {#if showDeployModal}
    <div
      role="dialog"
      aria-modal="true"
      aria-labelledby="deploy-container-title"
      class="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4"
    >
      <div class="w-full max-w-lg rounded-lg bg-white p-6 shadow-xl dark:bg-gray-800 space-y-4">
        <h2 id="deploy-container-title" class="text-lg font-semibold text-gray-900 dark:text-white">
          Deploy App from Pinned Catalog
        </h2>

        {#if catalogError}
          <div
            role="alert"
            class="rounded border border-red-300 bg-red-50 p-2.5 text-xs text-red-700 dark:border-red-700 dark:bg-red-900/30 dark:text-red-200"
          >
            {catalogError}
          </div>
        {/if}

        {#if formError}
          <div
            role="alert"
            class="rounded border border-red-300 bg-red-50 p-2.5 text-xs text-red-700 dark:border-red-700 dark:bg-red-900/30 dark:text-red-200"
          >
            {formError}
          </div>
        {/if}

        <form onsubmit={(e) => void handleDeploy(e)} class="space-y-4">
          <div>
            <label
              for="catalog-app-select"
              class="block text-sm font-medium text-gray-700 dark:text-gray-300 mb-1"
            >
              Catalog App (Pinned Image)
            </label>
            {#if catalogLoading}
              <p class="text-xs text-gray-500">Loading catalog...</p>
            {:else if catalog.length === 0}
              <p class="text-xs text-gray-500">No pinned catalog apps available.</p>
            {:else}
              <select
                id="catalog-app-select"
                bind:value={selectedAppId}
                class="w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-600 dark:bg-gray-700 dark:text-white"
              >
                {#each catalog as app (app.id)}
                  <option value={app.id}>
                    {app.name} ({app.image})
                  </option>
                {/each}
              </select>
            {/if}
            {#if selectedCatalogApp?.description}
              <p class="mt-1 text-xs text-gray-500 dark:text-gray-400">
                {selectedCatalogApp.description}
              </p>
            {/if}
          </div>

          <div>
            <label
              for="container-name-input"
              class="block text-sm font-medium text-gray-700 dark:text-gray-300 mb-1"
            >
              {t('Container Name')}
            </label>
            <input
              id="container-name-input"
              type="text"
              bind:value={containerName}
              placeholder="e.g. web-cache"
              class="w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-600 dark:bg-gray-700 dark:text-white"
            />
          </div>

          <div>
            <label
              for="container-image-input"
              class="block text-sm font-medium text-gray-700 dark:text-gray-300 mb-1"
            >
              {t('Image')}
            </label>
            <input
              id="container-image-input"
              type="text"
              bind:value={customImage}
              placeholder={selectedCatalogApp?.image || 'registry/app@sha256:...'}
              class="w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-600 dark:bg-gray-700 dark:text-white"
            />
          </div>

          <div class="grid grid-cols-2 gap-3">
            <div>
              <label
                for="container-port-input"
                class="block text-sm font-medium text-gray-700 dark:text-gray-300 mb-1"
              >
                Host Port (optional)
              </label>
              <input
                id="container-port-input"
                type="number"
                min={1}
                max={65535}
                bind:value={hostPort}
                placeholder="8080"
                class="w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-600 dark:bg-gray-700 dark:text-white"
              />
            </div>
            <div>
              <label
                for="container-target-port-input"
                class="block text-sm font-medium text-gray-700 dark:text-gray-300 mb-1"
              >
                {t('Container Port')}
              </label>
              <input
                id="container-target-port-input"
                type="number"
                min={1}
                max={65535}
                bind:value={containerPort}
                placeholder="8080"
                class="w-full rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-600 dark:bg-gray-700 dark:text-white"
              />
            </div>
          </div>

          <div class="flex justify-end gap-2 pt-2">
            <button
              type="button"
              onclick={() => (showDeployModal = false)}
              class="rounded-lg border border-gray-300 px-4 py-2 text-sm font-medium text-gray-700 hover:bg-gray-50 dark:border-gray-600 dark:text-gray-200 dark:hover:bg-gray-700"
            >
              {t('Cancel')}
            </button>
            <button
              type="submit"
              disabled={
                deployBusy ||
                (!customImage.trim() && (catalogLoading || catalog.length === 0)) ||
                isReadOnly
              }
              class="rounded-lg brand-button px-4 py-2 text-sm font-medium text-white disabled:opacity-50 disabled:cursor-not-allowed"
            >
              {deployBusy ? 'Deploying...' : 'Deploy Container'}
            </button>
          </div>
        </form>
      </div>
    </div>
  {/if}

  <!-- Confirmed Delete Modal -->
  {#if confirmRemoveTarget}
    <div
      role="dialog"
      aria-modal="true"
      aria-labelledby="confirm-remove-title"
      class="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4"
    >
      <div class="w-full max-w-md rounded-lg bg-white p-6 shadow-xl dark:bg-gray-800 space-y-4">
        <h2 id="confirm-remove-title" class="text-lg font-semibold text-gray-900 dark:text-white">
          Confirm Container Removal
        </h2>
        <p class="text-sm text-gray-600 dark:text-gray-300">
          Are you sure you want to remove container{' '}
          <span class="font-semibold text-gray-900 dark:text-white">
            {confirmRemoveTarget.name}
          </span>
          ? This action cannot be undone.
        </p>
        <div class="flex justify-end gap-2">
          <button
            type="button"
            onclick={() => (confirmRemoveTarget = null)}
            class="rounded-lg border border-gray-300 px-4 py-2 text-sm font-medium text-gray-700 hover:bg-gray-50 dark:border-gray-600 dark:text-gray-200 dark:hover:bg-gray-700"
          >
            {t('Cancel')}
          </button>
          <button
            type="button"
            disabled={busyId === confirmRemoveTarget.id || isReadOnly}
            onclick={() => void handleConfirmRemove()}
            class="rounded-lg bg-red-600 px-4 py-2 text-sm font-medium text-white hover:bg-red-700 disabled:opacity-50"
          >
            {busyId === confirmRemoveTarget.id ? 'Removing...' : 'Confirm Remove'}
          </button>
        </div>
      </div>
    </div>
  {/if}

  <ContainerAutoscalingPanel {containers} />
  <ContainerAdvancedExtPanel {containers} />
</div>

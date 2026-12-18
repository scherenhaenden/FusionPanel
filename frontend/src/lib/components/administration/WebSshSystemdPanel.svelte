<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from '$lib/api';
  import { extractErrorMessage } from '$lib/utils/error';
  import type {
    OsUpdateJobRecord,
    OsUpdatePackageRecord,
    SshCommandAuditRecord,
    SystemdServiceRecord,
    WebSshSessionRecord,
  } from '$lib/types/admin_ext';

  let sessions = $state<WebSshSessionRecord[]>([]);
  let selectedSessionId = $state('');
  let targetHost = $state('node-1.internal');
  let targetUser = $state('deploy');
  let command = $state('uptime');
  let output = $state('');
  let audit = $state<SshCommandAuditRecord[]>([]);

  let services = $state<SystemdServiceRecord[]>([]);
  let packages = $state<OsUpdatePackageRecord[]>([]);
  let jobs = $state<OsUpdateJobRecord[]>([]);
  let err = $state<string | null>(null);

  async function load() {
    try {
      const [sessList, svcData, osData] = await Promise.all([
        api.listSshSessions(),
        api.listSystemdServices(),
        api.listOsUpdates(),
      ]);
      sessions = sessList;
      if (!selectedSessionId && sessList.length > 0) {
        selectedSessionId = sessList[0].id;
      }
      services = svcData.services;
      packages = osData.packages;
      jobs = osData.jobs;
    } catch (e) {
      err = extractErrorMessage(e, 'Failed to load host operations.');
    }
  }

  onMount(() => {
    void load();
  });

  async function handleOpenSession(e: SubmitEvent) {
    e.preventDefault();
    err = null;
    try {
      const s = await api.createSshSession({ target_host: targetHost, target_user: targetUser });
      selectedSessionId = s.id;
      await load();
    } catch (e) {
      err = extractErrorMessage(e, 'Failed to open SSH session.');
    }
  }

  async function handleExec(e: SubmitEvent) {
    e.preventDefault();
    if (!selectedSessionId) return;
    err = null;
    try {
      const res = await api.execSshCommand(selectedSessionId, command);
      output = res.output;
      audit = await api.listSshAudit(selectedSessionId);
    } catch (e) {
      err = extractErrorMessage(e, 'Command blocked.');
    }
  }

  async function handleServiceAction(unit: string, action: 'start' | 'stop' | 'restart' | 'reload') {
    err = null;
    try {
      await api.runSystemdAction(unit, action);
      const svcData = await api.listSystemdServices();
      services = svcData.services;
    } catch (e) {
      err = extractErrorMessage(e, 'Service action failed.');
    }
  }

  async function handleOsUpdate(mode: 'dry_run' | 'apply') {
    err = null;
    try {
      const res = await api.runOsUpdates(mode, true);
      packages = res.packages;
      jobs = [res.job, ...jobs];
    } catch (e) {
      err = extractErrorMessage(e, 'OS update run failed.');
    }
  }
</script>

<div class="space-y-6">
  {#if err}
    <div class="text-sm text-red-600 dark:text-red-400">{err}</div>
  {/if}

  <section class="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
    <h2 class="text-lg font-semibold text-gray-900 dark:text-white">Restricted Web SSH Terminal</h2>
    <form onsubmit={handleOpenSession} class="flex flex-wrap gap-2">
      <input
        type="text"
        bind:value={targetHost}
        placeholder="Target Host"
        class="px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      />
      <input
        type="text"
        bind:value={targetUser}
        placeholder="Jailed User"
        class="px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
      />
      <button type="submit" class="px-3 py-1.5 text-sm font-medium rounded brand-button text-white">
        Open SSH Session
      </button>
    </form>

    {#if sessions.length > 0}
      <form onsubmit={handleExec} class="flex gap-2">
        <select
          bind:value={selectedSessionId}
          class="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        >
          {#each sessions as s (s.id)}
            <option value={s.id}>
              {s.target_user}@{s.target_host} ({s.status})
            </option>
          {/each}
        </select>
        <input
          type="text"
          bind:value={command}
          placeholder="uptime"
          class="flex-1 px-3 py-1.5 text-sm font-mono rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
        <button type="submit" class="px-3 py-1.5 text-sm font-medium rounded bg-emerald-600 text-white hover:bg-emerald-700">
          Run Jailed
        </button>
      </form>
    {/if}

    {#if output}
      <pre class="p-2.5 rounded bg-gray-50 dark:bg-gray-900 text-xs font-mono text-gray-800 dark:text-gray-200">{output}</pre>
    {/if}
    {#if audit.length > 0}
      <div class="text-xs text-gray-500 dark:text-gray-400">
        Audited commands: {audit.length}
      </div>
    {/if}
  </section>

  <section class="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
    <h2 class="text-lg font-semibold text-gray-900 dark:text-white">Systemd Services</h2>
    <div class="space-y-2">
      {#each services as svc (svc.unit)}
        <div class="flex flex-wrap items-center justify-between gap-2 p-2.5 rounded border border-gray-200 dark:border-gray-700 text-sm">
          <div>
            <span class="font-mono font-medium text-gray-900 dark:text-white">{svc.unit}</span>
            <span class="text-xs text-gray-500 dark:text-gray-400">
              ({svc.active_state}/{svc.sub_state})
            </span>
          </div>
          <div class="flex gap-1.5">
            {#each ['restart', 'reload', 'stop'] as const as act (act)}
              <button
                type="button"
                onclick={() => void handleServiceAction(svc.unit, act)}
                class="px-2 py-1 text-xs rounded border border-gray-300 dark:border-gray-600 hover:bg-gray-100 dark:hover:bg-gray-700 dark:text-white"
              >
                {act}
              </button>
            {/each}
          </div>
        </div>
      {/each}
    </div>
  </section>

  <section class="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h2 class="text-lg font-semibold text-gray-900 dark:text-white">OS Updates</h2>
      <div class="flex gap-2">
        <button
          type="button"
          onclick={() => void handleOsUpdate('dry_run')}
          class="px-3 py-1.5 text-xs rounded bg-gray-100 hover:bg-gray-200 dark:bg-gray-700 dark:text-white"
        >
          Pre-Check (Dry Run)
        </button>
        <button
          type="button"
          onclick={() => void handleOsUpdate('apply')}
          class="px-3 py-1.5 text-xs rounded bg-blue-600 text-white hover:bg-blue-700"
        >
          Apply Security Updates
        </button>
      </div>
    </div>
    <div class="text-xs text-gray-600 dark:text-gray-300">
      Pending packages: {packages.filter((p) => p.status === 'pending').length} · Jobs run: {jobs.length}
    </div>
  </section>
</div>

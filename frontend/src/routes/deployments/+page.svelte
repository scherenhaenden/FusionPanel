<script lang="ts">
  import { onMount } from 'svelte';
  import { t } from '$lib/localization';
  import { Rocket, RotateCcw, Plus, RefreshCw } from 'lucide-svelte';
  import { api } from '$lib/api';
  import Sprint31CicdPanels from '$lib/components/Sprint31CicdPanels.svelte';
  import type {
    DeploymentProjectRecord,
    DeploymentRevisionRecord,
  } from '$lib/types/deployments';

  const STATE_BADGE: Record<string, string> = {
    ready: 'bg-emerald-950/60 text-emerald-300 border-emerald-800',
    active: 'bg-emerald-950/60 text-emerald-300 border-emerald-800',
    retained: 'bg-sky-950/60 text-sky-300 border-sky-800',
    rolled_back: 'bg-slate-800 text-slate-300 border-slate-700',
    promoting: 'bg-amber-950/60 text-amber-300 border-amber-800',
    rolling_back: 'bg-amber-950/60 text-amber-300 border-amber-800',
    queued: 'bg-amber-950/60 text-amber-300 border-amber-800',
    staging: 'bg-amber-950/60 text-amber-300 border-amber-800',
    failed: 'bg-rose-950/60 text-rose-300 border-rose-800',
    uncertain: 'bg-rose-950/60 text-rose-300 border-rose-800',
    idle: 'bg-slate-800 text-slate-300 border-slate-700',
  };

  function extractErr(err: unknown, fallback: string): string {
    const anyErr = err as { response?: { data?: { error?: { message?: string } } }; message?: string };
    return anyErr?.response?.data?.error?.message || anyErr?.message || fallback;
  }

  function isForbidden(err: unknown): boolean {
    const anyErr = err as { response?: { status?: number } };
    return anyErr?.response?.status === 403;
  }

  let projects = $state<DeploymentProjectRecord[]>([]);
  let selectedId = $state<string | null>(null);
  let selectedProject = $state<DeploymentProjectRecord | null>(null);
  let revisions = $state<DeploymentRevisionRecord[]>([]);
  let loading = $state(true);
  let deniedMessage = $state<string | null>(null);
  let errorMsg = $state<string | null>(null);
  let statusMsg = $state<string | null>(null);

  let showCreate = $state(false);
  let newName = $state('');
  let newDomain = $state('');
  let newPort = $state('8080');
  let newHealthPath = $state('/health');

  let digestInput = $state('');
  let sourceRefInput = $state('');
  let sourceCommitInput = $state('');
  let confirmRollbackRev = $state<DeploymentRevisionRecord | null>(null);

  async function loadProjects() {
    try {
      errorMsg = null;
      const list = await api.getDeploymentProjects();
      const arr = Array.isArray(list) ? list : [];
      projects = arr;
      selectedId = selectedId && arr.some((p) => p.id === selectedId) ? selectedId : (arr[0]?.id ?? null);
    } catch (err) {
      if (isForbidden(err)) {
        deniedMessage = extractErr(err, 'Permission denied: SiteRead/SiteCreate required.');
      } else {
        errorMsg = extractErr(err, 'Failed to load deployment projects.');
      }
    } finally {
      loading = false;
    }
  }

  async function loadDetails(projectId: string) {
    try {
      const res = await api.getDeploymentProject(projectId);
      selectedProject = res.project;
      revisions = Array.isArray(res.revisions) ? res.revisions : [];
    } catch (err) {
      if (isForbidden(err)) {
        deniedMessage = extractErr(err, 'Permission denied.');
      } else {
        errorMsg = extractErr(err, 'Failed to load deployment details.');
      }
    }
  }

  onMount(() => {
    void loadProjects();
  });

  $effect(() => {
    if (selectedId && !deniedMessage) {
      void loadDetails(selectedId);
    }
  });

  let isInProgress = $derived(
    selectedProject?.state === 'promoting' || selectedProject?.state === 'rolling_back',
  );

  $effect(() => {
    if (!isInProgress || !selectedId) return;
    const id = selectedId;
    const timer = window.setInterval(() => {
      void loadDetails(id);
    }, 1000);
    return () => window.clearInterval(timer);
  });

  async function handleCreateProject(e: SubmitEvent) {
    e.preventDefault();
    errorMsg = null;
    statusMsg = null;
    try {
      const created = await api.createDeploymentProject({
        name: newName.trim(),
        domain: newDomain.trim() || undefined,
        container_port: Number(newPort),
        health_path: newHealthPath.trim() || '/',
      });
      projects = [created, ...projects];
      selectedId = created.id;
      showCreate = false;
      newName = '';
      newDomain = '';
      statusMsg = `Created deployment project ${created.name}.`;
    } catch (err) {
      errorMsg = extractErr(err, 'Failed to create deployment project.');
    }
  }

  async function handlePromote(e: SubmitEvent) {
    e.preventDefault();
    if (!selectedId) return;
    errorMsg = null;
    statusMsg = null;
    try {
      const res = await api.promoteDeployment(selectedId, {
        image_digest: digestInput.trim(),
        source_ref: sourceRefInput.trim() || undefined,
        source_commit: sourceCommitInput.trim() || undefined,
      });
      selectedProject = res.project;
      statusMsg = `Queued promotion for revision #${res.revision.revision_number} (job ${res.job_id}).`;
      digestInput = '';
      sourceRefInput = '';
      sourceCommitInput = '';
      await loadDetails(selectedId);
    } catch (err) {
      errorMsg = extractErr(err, 'Failed to promote revision.');
    }
  }

  async function handleRollbackConfirm() {
    if (!selectedId || !confirmRollbackRev) return;
    errorMsg = null;
    statusMsg = null;
    try {
      const res = await api.rollbackDeployment(selectedId, confirmRollbackRev.id);
      selectedProject = res.project;
      statusMsg = `Queued rollback to revision #${res.revision.revision_number} (job ${res.job_id}).`;
      confirmRollbackRev = null;
      await loadDetails(selectedId);
    } catch (err) {
      errorMsg = extractErr(err, 'Failed to queue rollback.');
      confirmRollbackRev = null;
    }
  }
</script>

{#if loading}
  <div class="p-6 text-slate-300">Loading container deployments...</div>
{:else}
  <div class="space-y-6 text-slate-100">
    <div class="flex items-center justify-between">
      <div>
        <h2 class="text-2xl font-bold flex items-center gap-2">
          <Rocket class="w-6 h-6 text-indigo-400" />
          Container Deployments
        </h2>
        <p class="text-sm text-slate-400">
          Promote pinned OCI digests behind managed endpoints and roll back safely.
        </p>
      </div>
      <div class="flex gap-2">
        <button
          type="button"
          onclick={() => void loadProjects()}
          class="px-3 py-2 rounded bg-slate-800 hover:bg-slate-700 text-sm flex items-center gap-1"
        >
          <RefreshCw class="w-4 h-4" />{t('Refresh')}
        </button>
        <button
          type="button"
          onclick={() => (showCreate = !showCreate)}
          class="px-4 py-2 rounded bg-indigo-600 hover:bg-indigo-500 text-sm font-medium flex items-center gap-1"
        >
          <Plus class="w-4 h-4" /> New Project
        </button>
      </div>
    </div>

    {#if deniedMessage}
      <div role="alert" class="p-4 rounded border border-rose-800 bg-rose-950/60 text-rose-200">
        {deniedMessage}
      </div>
    {/if}
    {#if errorMsg}
      <div role="alert" class="p-3 rounded border border-rose-800 bg-rose-950/60 text-rose-200">
        {errorMsg}
      </div>
    {/if}
    {#if statusMsg}
      <div role="status" class="p-3 rounded border border-emerald-800 bg-emerald-950/40 text-emerald-200">
        {statusMsg}
      </div>
    {/if}

    {#if showCreate}
      <form
        onsubmit={handleCreateProject}
        class="p-4 rounded-lg bg-slate-900 border border-slate-800 grid grid-cols-1 md:grid-cols-4 gap-3"
      >
        <div>
          <label for="dep-name" class="block text-xs text-slate-400 mb-1">
            Project Name
          </label>
          <input
            id="dep-name"
            bind:value={newName}
            placeholder="api-service"
            required
            class="w-full px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
          />
        </div>
        <div>
          <label for="dep-domain" class="block text-xs text-slate-400 mb-1">
            Endpoint Domain (optional)
          </label>
          <input
            id="dep-domain"
            bind:value={newDomain}
            placeholder="app.example.local"
            class="w-full px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
          />
        </div>
        <div>
          <label for="dep-port" class="block text-xs text-slate-400 mb-1">{t('Container Port')}</label>
          <input
            id="dep-port"
            type="number"
            bind:value={newPort}
            required
            class="w-full px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
          />
        </div>
        <div>
          <label for="dep-health" class="block text-xs text-slate-400 mb-1">
            Health Path
          </label>
          <div class="flex gap-2">
            <input
              id="dep-health"
              bind:value={newHealthPath}
              class="w-full px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
            />
            <button
              type="submit"
              class="px-4 py-2 rounded bg-indigo-600 hover:bg-indigo-500 text-sm font-medium"
            >
              {t('Create')}
            </button>
          </div>
        </div>
      </form>
    {/if}

    {#if projects.length === 0}
      <div class="p-8 text-center rounded-lg bg-slate-900 border border-slate-800 text-slate-400">
        No deployment projects configured yet.
      </div>
    {:else}
      <div class="grid grid-cols-1 lg:grid-cols-4 gap-6">
        <div class="bg-slate-900 border border-slate-800 rounded-lg p-3 space-y-2">
          <h3 class="text-xs font-semibold text-slate-400 uppercase px-2">Projects</h3>
          <ul class="space-y-1">
            {#each projects as p (p.id)}
              <li>
                <button
                  type="button"
                  onclick={() => (selectedId = p.id)}
                  class={`w-full text-left px-3 py-2 rounded flex items-center justify-between text-sm ${
                    selectedId === p.id
                      ? 'bg-indigo-600/20 text-indigo-200 border border-indigo-700/50'
                      : 'hover:bg-slate-800'
                  }`}
                >
                  <span>{p.name}</span>
                  <span class={`px-2 py-0.5 rounded text-xs border ${STATE_BADGE[p.state] || ''}`}>
                    {p.state}
                  </span>
                </button>
              </li>
            {/each}
          </ul>
        </div>

        {#if selectedProject}
          <div class="lg:col-span-3 space-y-6">
            <div class="bg-slate-900 border border-slate-800 rounded-lg p-5 space-y-3">
              <div class="flex items-center justify-between">
                <div>
                  <h3 class="text-xl font-semibold">{selectedProject.name}</h3>
                  <p class="text-xs text-slate-400">
                    Port: {selectedProject.container_port} · Health: {selectedProject.health_path}
                    {selectedProject.domain ? ` · Domain: ${selectedProject.domain}` : ''}
                  </p>
                </div>
                <span
                  class={`px-2.5 py-1 rounded text-xs border ${STATE_BADGE[selectedProject.state] || ''}`}
                >
                  {selectedProject.state}
                </span>
              </div>
              <div class="text-xs text-slate-300 flex flex-wrap gap-4">
                <span>Active Revision: {selectedProject.active_revision_number ?? '—'}</span>
                <span>Previous Revision: {selectedProject.previous_revision_number ?? '—'}</span>
                <span>Host Port: {selectedProject.active_host_port ?? '—'}</span>
              </div>
              {#if selectedProject.last_error}
                <p class="text-sm text-rose-300 bg-rose-950/40 border border-rose-800 rounded p-2">
                  {selectedProject.last_error}
                </p>
              {/if}

              <form onsubmit={handlePromote} class="pt-3 border-t border-slate-800 grid grid-cols-1 md:grid-cols-4 gap-3">
                <div class="md:col-span-2">
                  <label for="promote-digest" class="block text-xs text-slate-400 mb-1">
                    Pinned OCI Image Digest
                  </label>
                  <input
                    id="promote-digest"
                    bind:value={digestInput}
                    placeholder="ghcr.io/org/app@sha256:..."
                    required
                    class="w-full px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
                  />
                </div>
                <div>
                  <label for="promote-ref" class="block text-xs text-slate-400 mb-1">
                    Source Ref
                  </label>
                  <input
                    id="promote-ref"
                    bind:value={sourceRefInput}
                    placeholder="v1.2.0"
                    class="w-full px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
                  />
                </div>
                <div class="flex items-end gap-2">
                  <div class="flex-1">
                    <label for="promote-commit" class="block text-xs text-slate-400 mb-1">
                      Commit
                    </label>
                    <input
                      id="promote-commit"
                      bind:value={sourceCommitInput}
                      placeholder="abc1234"
                      class="w-full px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
                    />
                  </div>
                  <button
                    type="submit"
                    disabled={isInProgress}
                    class="px-4 py-2 rounded bg-indigo-600 hover:bg-indigo-500 disabled:opacity-50 text-sm font-medium"
                  >
                    Promote
                  </button>
                </div>
              </form>
            </div>

            <div class="bg-slate-900 border border-slate-800 rounded-lg p-5">
              <h4 class="text-sm font-semibold text-slate-300 mb-3">Revision History</h4>
              <table class="w-full text-left text-sm">
                <thead class="text-xs text-slate-400 border-b border-slate-800">
                  <tr>
                    <th class="py-2">Rev</th>
                    <th class="py-2">Image Digest</th>
                    <th class="py-2">{t('Source')}</th>
                    <th class="py-2">{t('State')}</th>
                    <th class="py-2">{t('Actions')}</th>
                  </tr>
                </thead>
                <tbody class="divide-y divide-slate-800">
                  {#if revisions.length === 0}
                    <tr>
                      <td colspan={5} class="py-4 text-center text-slate-400">
                        No revisions promoted yet.
                      </td>
                    </tr>
                  {:else}
                    {#each revisions as rev (rev.id)}
                      <tr>
                        <td class="py-2 font-mono">#{rev.revision_number}</td>
                        <td class="py-2 font-mono text-xs truncate max-w-xs" title={rev.image_digest}>
                          {rev.image_digest}
                        </td>
                        <td class="py-2 text-xs text-slate-300">
                          {rev.source_ref || '—'} {rev.source_commit ? `(${rev.source_commit})` : ''}
                        </td>
                        <td class="py-2">
                          <span class={`px-2 py-0.5 rounded text-xs border ${STATE_BADGE[rev.state] || ''}`}>
                            {rev.state}
                          </span>
                          {#if rev.error_text}
                            <div class="text-xs text-rose-300 mt-1">{rev.error_text}</div>
                          {/if}
                        </td>
                        <td class="py-2">
                          {#if rev.state === 'retained' || rev.state === 'rolled_back'}
                            <button
                              type="button"
                              disabled={isInProgress}
                              onclick={() => (confirmRollbackRev = rev)}
                              class="px-2.5 py-1 rounded bg-slate-800 hover:bg-slate-700 text-xs flex items-center gap-1 disabled:opacity-50"
                            >
                              <RotateCcw class="w-3 h-3" />{t('Rollback')}
                            </button>
                          {/if}
                        </td>
                      </tr>
                    {/each}
                  {/if}
                </tbody>
              </table>
            </div>
          </div>
        {/if}
      </div>
    {/if}

    {#if confirmRollbackRev}
      <div
        role="dialog"
        aria-modal="true"
        class="fixed inset-0 bg-black/70 flex items-center justify-center p-4 z-50"
      >
        <div class="bg-slate-900 border border-slate-700 rounded-lg p-6 max-w-md w-full space-y-4">
          <h4 class="text-lg font-semibold">{t('Confirm Rollback')}</h4>
          <p class="text-sm text-slate-300">
            Roll back <strong>{selectedProject?.name}</strong> to revision{' '}
            <strong>#{confirmRollbackRev.revision_number}</strong>?
          </p>
          <div class="flex justify-end gap-2">
            <button
              type="button"
              onclick={() => (confirmRollbackRev = null)}
              class="px-3 py-1.5 rounded bg-slate-800 hover:bg-slate-700 text-sm"
            >
              {t('Cancel')}
            </button>
            <button
              type="button"
              onclick={() => void handleRollbackConfirm()}
              class="px-4 py-1.5 rounded bg-amber-600 hover:bg-amber-500 text-sm font-medium"
            >
              {t('Confirm Rollback')}
            </button>
          </div>
        </div>
      </div>
    {/if}

    {#if !deniedMessage}
      <Sprint31CicdPanels />
    {/if}
  </div>
{/if}

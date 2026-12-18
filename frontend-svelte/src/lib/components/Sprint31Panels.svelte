<script lang="ts">
  import { onMount } from 'svelte';
  import {
    CheckCircle2,
    Clock,
    GitBranch,
    Hammer,
    KeyRound,
    Layers,
    ShieldCheck,
    Trash2,
    XCircle,
  } from 'lucide-svelte';
  import { api } from '$lib/api';
  import BuildLogStream from './BuildLogStream.svelte';
  import type {
    CicdArtifactRecord,
    CicdBuildLanguage,
    CicdBuildRecord,
    CicdBuildSystem,
    CicdDeployWindowRecord,
    CicdEnvironment,
    CicdGitProvider,
    CicdGitTargetRecord,
    CicdOidcBindingRecord,
    CicdPreviewRecord,
    CicdPromotionRecord,
  } from '$lib/types/cicd_ext';

  function extractErr(err: unknown, fallback: string): string {
    const anyErr = err as { response?: { data?: { error?: { message?: string } } }; message?: string };
    return anyErr?.response?.data?.error?.message || anyErr?.message || fallback;
  }

  let targets = $state<CicdGitTargetRecord[]>([]);
  let streamBuildId = $state<string | null>(null);
  let streamJobId = $state<string | null>(null);
  let builds = $state<CicdBuildRecord[]>([]);
  let previews = $state<CicdPreviewRecord[]>([]);
  let windows = $state<CicdDeployWindowRecord[]>([]);
  let promotions = $state<CicdPromotionRecord[]>([]);
  let bindings = $state<CicdOidcBindingRecord[]>([]);
  let artifacts = $state<CicdArtifactRecord[]>([]);
  let notice = $state<string | null>(null);
  let errorMsg = $state<string | null>(null);

  // Target form
  let targetName = $state('');
  let repoUrl = $state('');
  let branch = $state('main');
  let provider = $state<CicdGitProvider>('github');
  let buildSystem = $state<CicdBuildSystem>('nixpacks');
  let language = $state<CicdBuildLanguage>('nodejs');
  let domain = $state('');
  let webhookSecret = $state('');

  // Build form
  let buildTargetId = $state('');
  let commitSha = $state('');
  let failPhase = $state('');
  let buildNodes = $state<{ node_id: string; name: string }[]>([]);
  let bindingNodeId = $state('');
  let nodesLoading = $state(false);

  // Preview & Promotion form
  let previewBuildId = $state('');
  let prNumber = $state('');
  let promoTargetId = $state('');
  let promoBuildId = $state('');
  let promoEnv = $state<CicdEnvironment>('staging');
  let promoWindowId = $state('');
  let approverInput = $state('');

  // Deploy window form
  let winName = $state('');
  let winEnv = $state<CicdEnvironment>('production');
  let winStart = $state('');
  let winEnd = $state('');

  // OIDC form
  let oidcRepo = $state('');
  let oidcBranch = $state('main');
  let oidcSubject = $state('');
  let artName = $state('');
  let artDigest = $state('');
  let artRunId = $state('');

  async function loadAll() {
    try {
      const [t, b, p, w, pr, ob, oa] = await Promise.all([
        api.listCicdTargets(),
        api.listCicdBuilds(),
        api.listCicdPreviews(),
        api.listCicdWindows(),
        api.listCicdPromotions(),
        api.listCicdOidcBindings(),
        api.listCicdOidcArtifacts(),
      ]);
      targets = t;
      builds = b;
      previews = p;
      windows = w;
      promotions = pr;
      bindings = ob;
      artifacts = oa;
      if (t.length > 0) {
        if (!buildTargetId) buildTargetId = t[0].id;
        if (!promoTargetId) promoTargetId = t[0].id;
      }
      const firstOk = b.find((item) => item.status === 'succeeded');
      if (firstOk) {
        if (!previewBuildId) previewBuildId = firstOk.id;
        if (!promoBuildId) promoBuildId = firstOk.id;
      }
    } catch (err) {
      errorMsg = extractErr(err, 'Failed to load CI/CD data.');
    }
  }

  onMount(() => {
    void loadAll();
  });

  let isHostBuild = $derived(
    targets.find((target) => target.id === buildTargetId)?.build_system === 'podman-dockerfile'
  );

  $effect(() => {
    if (!isHostBuild) return;
    let cancelled = false;
    nodesLoading = true;
    buildNodes = [];
    api
      .listCicdEligibleNodes()
      .then((nodes) => {
        if (!cancelled) buildNodes = nodes;
      })
      .catch((err) => {
        if (!cancelled) errorMsg = extractErr(err, 'Failed to load eligible build nodes.');
      })
      .finally(() => {
        if (!cancelled) nodesLoading = false;
      });
    return () => {
      cancelled = true;
    };
  });

  async function handleCreateTarget(e: SubmitEvent) {
    e.preventDefault();
    errorMsg = null;
    notice = null;
    try {
      const created = await api.createCicdTarget({
        name: targetName.trim(),
        repo_url: repoUrl.trim(),
        branch: branch.trim() || 'main',
        provider,
        build_system: buildSystem,
        language,
        domain: domain.trim(),
        webhook_secret: webhookSecret.trim(),
      });
      targets = [created, ...targets];
      buildTargetId = created.id;
      bindingNodeId = '';
      promoTargetId = created.id;
      targetName = '';
      repoUrl = '';
      domain = '';
      webhookSecret = '';
      notice = `Registered Git target ${created.name}.`;
    } catch (err) {
      errorMsg = extractErr(err, 'Failed to register Git target.');
    }
  }

  async function handleBindNode() {
    if (!buildTargetId || !bindingNodeId) return;
    errorMsg = null;
    notice = null;
    try {
      await api.bindCicdWebhookNode(buildTargetId, bindingNodeId);
      notice = `Build node ${bindingNodeId} bound to target ${buildTargetId}.`;
    } catch (err) {
      errorMsg = extractErr(err, 'Failed to bind build node.');
    }
  }

  async function handleTriggerBuild(e: SubmitEvent) {
    e.preventDefault();
    if (!buildTargetId) return;
    errorMsg = null;
    notice = null;
    if (isHostBuild && !/^(?:[a-f0-9]{40}|[a-f0-9]{64})$/i.test(commitSha.trim())) {
      errorMsg = 'Host builds require a full 40- or 64-character commit SHA.';
      return;
    }
    try {
      const build = await api.triggerCicdBuild(buildTargetId, {
        commit_sha: commitSha.trim(),
        fail_phase: isHostBuild ? undefined : failPhase.trim() || undefined,
      });
      if ('job_id' in build) {
        streamBuildId = null;
        streamJobId = build.job_id;
        commitSha = '';
        notice = `Host build queued as job ${build.job_id}.`;
        return;
      }
      builds = [build, ...builds];
      if (build.status === 'succeeded') {
        previewBuildId = build.id;
        promoBuildId = build.id;
      }
      commitSha = '';
      notice = `Build ${(build.commit_sha ?? (build as { job_id?: string }).job_id ?? 'host').slice(0, 7)} finished with status ${build.status}.`;
    } catch (err) {
      errorMsg = extractErr(err, 'Failed to trigger build.');
    }
  }

  async function handleCreatePreview(e: SubmitEvent) {
    e.preventDefault();
    const b = builds.find((item) => item.id === previewBuildId);
    if (!b) return;
    errorMsg = null;
    notice = null;
    try {
      const created = await api.createCicdPreview({
        target_id: b.target_id,
        build_id: b.id,
        pr_number: prNumber ? Number(prNumber) : undefined,
        ttl_hours: 24,
      });
      previews = [created, ...previews];
      prNumber = '';
      notice = `Created preview ${created.preview_url}.`;
    } catch (err) {
      errorMsg = extractErr(err, 'Failed to create preview environment.');
    }
  }

  async function handleCleanupPreview(previewId: string) {
    errorMsg = null;
    try {
      const updated = await api.cleanupCicdPreview(previewId);
      previews = previews.map((p) => (p.id === updated.id ? updated : p));
    } catch (err) {
      errorMsg = extractErr(err, 'Failed to clean up preview.');
    }
  }

  async function handleCreateWindow(e: SubmitEvent) {
    e.preventDefault();
    errorMsg = null;
    notice = null;
    try {
      const created = await api.createCicdWindow({
        name: winName.trim(),
        environment: winEnv,
        window_start: winStart.trim(),
        window_end: winEnd.trim(),
      });
      windows = [created, ...windows];
      winName = '';
      notice = `Created deploy window ${created.name}.`;
    } catch (err) {
      errorMsg = extractErr(err, 'Failed to create deploy window.');
    }
  }

  async function handleRequestPromotion(e: SubmitEvent) {
    e.preventDefault();
    if (!promoTargetId || !promoBuildId) return;
    errorMsg = null;
    notice = null;
    try {
      const created = await api.requestCicdPromotion({
        target_id: promoTargetId,
        build_id: promoBuildId,
        target_environment: promoEnv,
        window_id: promoWindowId || undefined,
      });
      promotions = [created, ...promotions];
      notice = `Promotion to ${created.target_environment} created (${created.status}).`;
    } catch (err) {
      errorMsg = extractErr(err, 'Failed to request promotion.');
    }
  }

  async function handleApprovePromotion(promotionId: string) {
    errorMsg = null;
    notice = null;
    try {
      const updated = await api.approveCicdPromotion(
        promotionId,
        approverInput.trim() || undefined
      );
      promotions = promotions.map((p) => (p.id === updated.id ? updated : p));
      notice = `Promotion ${updated.id.slice(0, 8)} updated to ${updated.status}.`;
    } catch (err) {
      errorMsg = extractErr(err, 'Failed to approve promotion.');
    }
  }

  async function handleRejectPromotion(promotionId: string) {
    errorMsg = null;
    try {
      const updated = await api.rejectCicdPromotion(promotionId, {
        reason: 'Rejected by operator',
      });
      promotions = promotions.map((p) => (p.id === updated.id ? updated : p));
    } catch (err) {
      errorMsg = extractErr(err, 'Failed to reject promotion.');
    }
  }

  async function handleCreateOidcBinding(e: SubmitEvent) {
    e.preventDefault();
    errorMsg = null;
    notice = null;
    try {
      const created = await api.createCicdOidcBinding({
        repo: oidcRepo.trim(),
        branch: oidcBranch.trim() || 'main',
        oidc_subject: oidcSubject.trim(),
      });
      bindings = [created, ...bindings];
      notice = `Created OIDC binding for ${created.repo}.`;
    } catch (err) {
      errorMsg = extractErr(err, 'Failed to create OIDC binding.');
    }
  }

  async function handleRegisterArtifact(e: SubmitEvent) {
    e.preventDefault();
    errorMsg = null;
    notice = null;
    try {
      const created = await api.registerCicdOidcArtifact({
        repo: oidcRepo.trim(),
        branch: oidcBranch.trim() || 'main',
        oidc_subject: oidcSubject.trim(),
        artifact_name: artName.trim(),
        digest: artDigest.trim(),
        workflow_run_id: artRunId.trim(),
      });
      artifacts = [created, ...artifacts];
      artName = '';
      artDigest = '';
      artRunId = '';
      notice = `Verified artifact ${created.artifact_name}.`;
    } catch (err) {
      errorMsg = extractErr(err, 'Failed to register OIDC artifact.');
    }
  }
</script>

<div class="space-y-6 mt-8 border-t border-slate-800 pt-6">
  <div>
    <h3 class="text-lg font-semibold flex items-center gap-2">
      <GitBranch class="w-5 h-5 text-indigo-400" />
      Git-Native CI/CD, Previews &amp; Two-Person Approvals
    </h3>
    <p class="text-sm text-slate-400">
      Signed webhooks, Nixpacks/Buildpacks multi-language builds, ephemeral previews, deploy windows, and OIDC artifacts.
    </p>
  </div>

  {#if errorMsg}
    <div role="alert" class="p-3 rounded bg-rose-950/60 border border-rose-800 text-rose-200 text-sm">
      {errorMsg}
    </div>
  {/if}
  {#if notice}
    <div class="p-3 rounded bg-emerald-950/50 border border-emerald-800 text-emerald-200 text-sm">
      {notice}
    </div>
  {/if}

  <!-- DEP-01 / DEP-02: Git Targets & Signed Webhooks -->
  <section class="bg-slate-900 border border-slate-800 rounded-lg p-5 space-y-4">
    <h4 class="text-sm font-semibold text-slate-200 flex items-center gap-2">
      <GitBranch class="w-4 h-4 text-sky-400" />
      Git Targets &amp; Signed Webhook Receivers
    </h4>
    <form onsubmit={handleCreateTarget} class="grid grid-cols-1 md:grid-cols-4 gap-3">
      <input
        aria-label="Target Name"
        placeholder="Target name (e.g. web-app)"
        bind:value={targetName}
        required
        class="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
      />
      <input
        aria-label="Repository URL"
        placeholder="https://github.com/org/repo.git"
        bind:value={repoUrl}
        required
        class="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
      />
      <input
        aria-label="Preview Domain"
        placeholder="Domain (e.g. app.local)"
        bind:value={domain}
        required
        class="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
      />
      <input
        aria-label="Webhook Secret"
        type="password"
        placeholder="Webhook secret (min 8 chars)"
        bind:value={webhookSecret}
        required
        class="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
      />
      <input
        aria-label="Branch"
        placeholder="Branch"
        bind:value={branch}
        class="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
      />
      <select
        aria-label="Provider"
        bind:value={provider}
        class="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
      >
        <option value="github">GitHub</option>
        <option value="gitlab">GitLab</option>
        <option value="gitea">Gitea</option>
        <option value="git_push">Git Push</option>
      </select>
      <select
        aria-label="Build System"
        bind:value={buildSystem}
        class="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
      >
        <option value="nixpacks">Nixpacks</option>
        <option value="buildpacks">Buildpacks</option>
        <option value="podman-dockerfile">Podman Dockerfile</option>
      </select>
      <div class="flex gap-2">
        <select
          aria-label="Build Language"
          bind:value={language}
          class="flex-1 px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
        >
          <option value="nodejs">Node.js</option>
          <option value="python">Python</option>
          <option value="rust">Rust</option>
          <option value="go">Go</option>
          <option value="static">Static</option>
        </select>
        <button
          type="submit"
          class="px-3 py-2 rounded bg-indigo-600 hover:bg-indigo-500 text-sm font-medium"
        >
          Add Target
        </button>
      </div>
    </form>

    <div class="space-y-2">
      {#each targets as t (t.id)}
        <div class="flex flex-wrap items-center justify-between gap-2 p-3 rounded bg-slate-950 border border-slate-800 text-xs">
          <div>
            <span class="font-semibold text-slate-200">{t.name}</span>{' '}
            <span class="text-slate-400">({t.provider} · {t.build_system}/{t.language})</span>
            <div class="text-slate-400 font-mono mt-0.5">
              {t.repo_url} · branch:{t.branch} · secret:{t.webhook_secret_redacted}
            </div>
          </div>
          <button
            type="button"
            aria-label={`Delete target ${t.name}`}
            onclick={() => void api.deleteCicdTarget(t.id).then(() => loadAll())}
            class="px-2 py-1 rounded bg-slate-800 hover:bg-slate-700 text-slate-300"
          >
            <Trash2 class="w-3.5 h-3.5" />
          </button>
        </div>
      {/each}
    </div>
  </section>

  <!-- DEP-03 / DEP-11: Multi-Language Builds & Failure Diagnostics -->
  <section class="bg-slate-900 border border-slate-800 rounded-lg p-5 space-y-4">
    <h4 class="text-sm font-semibold text-slate-200 flex items-center gap-2">
      <Hammer class="w-4 h-4 text-amber-400" />
      Builds &amp; Failure Diagnostics
    </h4>
    <form onsubmit={handleTriggerBuild} class="grid grid-cols-1 md:grid-cols-4 gap-3">
      <select
        aria-label="Build Target"
        value={buildTargetId}
        onchange={(e) => {
          buildTargetId = (e.currentTarget as HTMLSelectElement).value;
          bindingNodeId = '';
        }}
        class="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
      >
        <option value="">Select target…</option>
        {#each targets as t (t.id)}
          <option value={t.id}>
            {t.name}
          </option>
        {/each}
      </select>
      <input
        aria-label="Build Commit SHA"
        placeholder={isHostBuild ? 'Full commit SHA' : 'Commit SHA (min 7 chars)'}
        bind:value={commitSha}
        required
        class="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm font-mono"
      />
      <select
        aria-label="Simulate Failure Phase"
        disabled={isHostBuild}
        value={isHostBuild ? '' : failPhase}
        onchange={(e) => {
          failPhase = (e.currentTarget as HTMLSelectElement).value;
        }}
        class="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
      >
        <option value="">Normal Build (Success)</option>
        <option value="detect">Simulate Detect Failure</option>
        <option value="install">Simulate Install Failure</option>
        <option value="compile">Simulate Compile Failure</option>
        <option value="package">Simulate Package Failure</option>
      </select>
      <button
        type="submit"
        disabled={!buildTargetId}
        class="px-3 py-2 rounded bg-indigo-600 hover:bg-indigo-500 disabled:opacity-50 text-sm font-medium"
      >
        Trigger Build
      </button>
    </form>

    {#if isHostBuild}
      <div class="space-y-2">
        <p class="text-sm">Bind an eligible tenant node before running a host build.</p>
        <div class="flex gap-2">
          <select
            aria-label="Build node binding"
            bind:value={bindingNodeId}
            disabled={nodesLoading}
            class="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
          >
            <option value="">{nodesLoading ? 'Loading nodes…' : 'Select eligible node…'}</option>
            {#each buildNodes as node (node.node_id)}
              <option value={node.node_id}>{node.name}</option>
            {/each}
          </select>
          <button
            type="button"
            disabled={!bindingNodeId || nodesLoading}
            onclick={() => void handleBindNode()}
            class="px-3 py-2 rounded bg-indigo-600 disabled:opacity-50 text-sm"
          >
            Save node binding
          </button>
        </div>
        {#if !nodesLoading && buildNodes.length === 0}
          <p class="text-sm">No eligible nodes available for this tenant.</p>
        {/if}
      </div>
    {/if}

    {#if streamJobId}
      <div class="space-y-2">
        <div class="flex items-center justify-between">
          <span class="font-mono text-xs">Build job {streamJobId}</span>
          <button type="button" class="underline" onclick={() => (streamJobId = null)}>
            Close live logs
          </button>
        </div>
        <BuildLogStream jobId={streamJobId} onDone={() => void loadAll()} />
      </div>
    {/if}

    <div class="space-y-2">
      {#each builds as b (b.id ?? (b as { job_id?: string }).job_id)}
        <div class="p-3 rounded bg-slate-950 border border-slate-800 text-xs space-y-1.5">
          <div class="flex items-center justify-between">
            <span class="font-mono text-slate-200">
              {(b.commit_sha ?? (b as { job_id?: string }).job_id ?? 'queued').slice(0, 7)} · {b.build_system ?? 'host'}/{b.language ?? 'build'} · exit={b.exit_code ?? '-'}
            </span>
            <span
              class={`px-2 py-0.5 rounded border ${
                b.status === 'succeeded'
                  ? 'bg-emerald-950/60 text-emerald-300 border-emerald-800'
                  : 'bg-rose-950/60 text-rose-300 border-rose-800'
              }`}
            >
              {b.status}
            </span>
          </div>
          <button
            type="button"
            class="underline"
            onclick={() => (streamBuildId = streamBuildId === b.id ? null : b.id)}
          >
            {streamBuildId === b.id ? 'Close live logs' : 'View live logs'}
          </button>
          {#if streamBuildId === b.id}
            <BuildLogStream id={b.id} />
          {/if}
          {#if b.image_digest}
            <div class="font-mono text-slate-400 truncate">Digest: {b.image_digest}</div>
          {/if}
          {#if b.diagnostics}
            <div class="p-2 rounded bg-rose-950/30 border border-rose-900 text-rose-200 space-y-0.5">
              <div class="font-semibold">
                [{b.diagnostics.error_code}] Phase: {b.diagnostics.phase}
              </div>
              <div>{b.diagnostics.root_cause_hint}</div>
              <div class="text-amber-300">Remediation: {b.diagnostics.remediation}</div>
            </div>
          {/if}
        </div>
      {/each}
    </div>
  </section>

  <!-- DEP-05 / DEP-06 / DEP-08 / DEP-09: Previews, Windows & Two-Person Promotions -->
  <section class="bg-slate-900 border border-slate-800 rounded-lg p-5 space-y-4">
    <h4 class="text-sm font-semibold text-slate-200 flex items-center gap-2">
      <Layers class="w-4 h-4 text-emerald-400" />
      Ephemeral Previews, Deploy Windows &amp; Two-Person Approvals
    </h4>

    <form onsubmit={handleCreatePreview} class="grid grid-cols-1 md:grid-cols-4 gap-3">
      <select
        aria-label="Preview Build"
        bind:value={previewBuildId}
        class="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
      >
        <option value="">Select succeeded build…</option>
        {#each builds.filter((b) => b.status === 'succeeded') as b (b.id)}
          <option value={b.id}>
            {b.commit_sha.slice(0, 7)} ({b.language})
          </option>
        {/each}
      </select>
      <input
        aria-label="PR Number"
        type="number"
        placeholder="PR # (optional)"
        bind:value={prNumber}
        class="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
      />
      <button
        type="submit"
        disabled={!previewBuildId}
        class="px-3 py-2 rounded bg-emerald-600 hover:bg-emerald-500 disabled:opacity-50 text-sm font-medium"
      >
        Create Preview
      </button>
      <button
        type="button"
        onclick={() => void api.cleanupExpiredCicdPreviews().then(() => loadAll())}
        class="px-3 py-2 rounded bg-slate-800 hover:bg-slate-700 text-sm"
      >
        Cleanup Expired
      </button>
    </form>

    {#if previews.length > 0}
      <div class="space-y-2">
        {#each previews as p (p.id)}
          <div class="flex items-center justify-between p-2.5 rounded bg-slate-950 border border-slate-800 text-xs">
            <div>
              <span class="font-mono text-sky-300">{p.preview_url}</span>{' '}
              <span class="text-slate-400">({p.status})</span>
            </div>
            {#if p.status === 'active'}
              <button
                type="button"
                onclick={() => void handleCleanupPreview(p.id)}
                class="px-2 py-1 rounded bg-slate-800 hover:bg-slate-700 text-slate-300"
              >
                Cleanup
              </button>
            {/if}
          </div>
        {/each}
      </div>
    {/if}

    <form onsubmit={handleCreateWindow} class="grid grid-cols-1 md:grid-cols-5 gap-3 pt-2 border-t border-slate-800">
      <input
        aria-label="Window Name"
        placeholder="Window name"
        bind:value={winName}
        required
        class="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
      />
      <select
        aria-label="Window Environment"
        bind:value={winEnv}
        class="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
      >
        <option value="production">production</option>
        <option value="staging">staging</option>
      </select>
      <input
        aria-label="Window Start"
        placeholder="Start RFC3339"
        bind:value={winStart}
        required
        class="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm font-mono"
      />
      <input
        aria-label="Window End"
        placeholder="End RFC3339"
        bind:value={winEnd}
        required
        class="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm font-mono"
      />
      <button
        type="submit"
        class="px-3 py-2 rounded bg-slate-800 hover:bg-slate-700 text-sm font-medium flex items-center justify-center gap-1"
      >
        <Clock class="w-3.5 h-3.5" /> Add Window
      </button>
    </form>

    <form onsubmit={handleRequestPromotion} class="grid grid-cols-1 md:grid-cols-5 gap-3 pt-2 border-t border-slate-800">
      <select
        aria-label="Promotion Target"
        bind:value={promoTargetId}
        class="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
      >
        <option value="">Target…</option>
        {#each targets as t (t.id)}
          <option value={t.id}>
            {t.name}
          </option>
        {/each}
      </select>
      <select
        aria-label="Promotion Build"
        bind:value={promoBuildId}
        class="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
      >
        <option value="">Build…</option>
        {#each builds.filter((b) => b.status === 'succeeded') as b (b.id)}
          <option value={b.id}>
            {b.commit_sha.slice(0, 7)}
          </option>
        {/each}
      </select>
      <select
        aria-label="Promotion Environment"
        bind:value={promoEnv}
        class="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
      >
        <option value="staging">staging</option>
        <option value="production">production</option>
      </select>
      <select
        aria-label="Deploy Window"
        bind:value={promoWindowId}
        class="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
      >
        <option value="">No deploy window</option>
        {#each windows as w (w.id)}
          <option value={w.id}>
            {w.name}
          </option>
        {/each}
      </select>
      <button
        type="submit"
        disabled={!promoTargetId || !promoBuildId}
        class="px-3 py-2 rounded bg-indigo-600 hover:bg-indigo-500 disabled:opacity-50 text-sm font-medium"
      >
        Request Promotion
      </button>
    </form>

    <div class="flex items-center gap-2 text-xs">
      <label for="approver-input" class="text-slate-400">
        Approver Operator ID (optional):
      </label>
      <input
        id="approver-input"
        placeholder="e.g. bob"
        bind:value={approverInput}
        class="px-2 py-1 rounded bg-slate-950 border border-slate-700 text-xs"
      />
    </div>

    <div class="space-y-2">
      {#each promotions as pr (pr.id)}
        <div class="flex flex-wrap items-center justify-between gap-2 p-3 rounded bg-slate-950 border border-slate-800 text-xs">
          <div>
            <span class="font-semibold text-slate-200">{pr.target_environment}</span> ·{' '}
            <span class="text-slate-300">status: {pr.status}</span> ·{' '}
            <span class="text-slate-400">
              requested_by: {pr.requested_by}{pr.approved_by ? ` · approved_by: ${pr.approved_by}` : ''}
            </span>
          </div>
          {#if pr.status === 'pending_approval'}
            <div class="flex gap-2">
              <button
                type="button"
                onclick={() => void handleApprovePromotion(pr.id)}
                class="px-2.5 py-1 rounded bg-emerald-700 hover:bg-emerald-600 text-white flex items-center gap-1"
              >
                <CheckCircle2 class="w-3.5 h-3.5" /> Approve
              </button>
              <button
                type="button"
                onclick={() => void handleRejectPromotion(pr.id)}
                class="px-2.5 py-1 rounded bg-rose-700 hover:bg-rose-600 text-white flex items-center gap-1"
              >
                <XCircle class="w-3.5 h-3.5" /> Reject
              </button>
            </div>
          {/if}
        </div>
      {/each}
    </div>
  </section>

  <!-- DEP-12: GitHub Actions OIDC & Artifact Digests -->
  <section class="bg-slate-900 border border-slate-800 rounded-lg p-5 space-y-4">
    <h4 class="text-sm font-semibold text-slate-200 flex items-center gap-2">
      <KeyRound class="w-4 h-4 text-violet-400" />
      GitHub Actions OIDC Trust Bindings &amp; Artifact Digests
    </h4>
    <form onsubmit={handleCreateOidcBinding} class="grid grid-cols-1 md:grid-cols-4 gap-3">
      <input
        aria-label="OIDC Repo"
        placeholder="owner/repo"
        bind:value={oidcRepo}
        required
        class="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
      />
      <input
        aria-label="OIDC Branch"
        placeholder="Branch"
        bind:value={oidcBranch}
        required
        class="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
      />
      <input
        aria-label="OIDC Subject"
        placeholder="repo:owner/repo:ref:refs/heads/main"
        bind:value={oidcSubject}
        required
        class="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm font-mono"
      />
      <button
        type="submit"
        class="px-3 py-2 rounded bg-violet-600 hover:bg-violet-500 text-sm font-medium"
      >
        Add OIDC Binding
      </button>
    </form>

    <form onsubmit={handleRegisterArtifact} class="grid grid-cols-1 md:grid-cols-4 gap-3">
      <input
        aria-label="Artifact Name"
        placeholder="Artifact name"
        bind:value={artName}
        required
        class="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
      />
      <input
        aria-label="Artifact Digest"
        placeholder="sha256:<64-hex>"
        bind:value={artDigest}
        required
        class="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm font-mono"
      />
      <input
        aria-label="Workflow Run ID"
        placeholder="Workflow Run ID"
        bind:value={artRunId}
        required
        class="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
      />
      <button
        type="submit"
        class="px-3 py-2 rounded bg-indigo-600 hover:bg-indigo-500 text-sm font-medium flex items-center justify-center gap-1"
      >
        <ShieldCheck class="w-4 h-4" /> Register Artifact
      </button>
    </form>

    <div class="space-y-1.5 text-xs">
      {#each bindings as b (b.id)}
        <div class="p-2 rounded bg-slate-950 border border-slate-800 font-mono text-slate-300">
          OIDC Binding: {b.repo}@{b.branch} · sub={b.oidc_subject}
        </div>
      {/each}
      {#each artifacts as a (a.id)}
        <div class="p-2 rounded bg-slate-950 border border-emerald-900/60 text-emerald-300 font-mono">
          Verified Artifact: {a.artifact_name} · {a.digest} · run={a.workflow_run_id}
        </div>
      {/each}
    </div>
  </section>
</div>

import React, { FormEvent, useCallback, useEffect, useState } from 'react';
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
} from 'lucide-react';
import { api } from '../api';
import { BuildLogStream } from './BuildLogStream';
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
} from '../types/cicd_ext';

function extractErr(err: unknown, fallback: string): string {
  const anyErr = err as { response?: { data?: { error?: { message?: string } } }; message?: string };
  return anyErr?.response?.data?.error?.message || anyErr?.message || fallback;
}

export const Sprint31CicdPanels: React.FC = () => {
  const [targets, setTargets] = useState<CicdGitTargetRecord[]>([]);
  const [streamBuildId, setStreamBuildId] = useState<string | null>(null);
  const [streamJobId, setStreamJobId] = useState<string | null>(null);
  const [builds, setBuilds] = useState<CicdBuildRecord[]>([]);
  const [previews, setPreviews] = useState<CicdPreviewRecord[]>([]);
  const [windows, setWindows] = useState<CicdDeployWindowRecord[]>([]);
  const [promotions, setPromotions] = useState<CicdPromotionRecord[]>([]);
  const [bindings, setBindings] = useState<CicdOidcBindingRecord[]>([]);
  const [artifacts, setArtifacts] = useState<CicdArtifactRecord[]>([]);
  const [notice, setNotice] = useState<string | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  // Target form
  const [targetName, setTargetName] = useState('');
  const [repoUrl, setRepoUrl] = useState('');
  const [branch, setBranch] = useState('main');
  const [provider, setProvider] = useState<CicdGitProvider>('github');
  const [buildSystem, setBuildSystem] = useState<CicdBuildSystem>('nixpacks');
  const [language, setLanguage] = useState<CicdBuildLanguage>('nodejs');
  const [domain, setDomain] = useState('');
  const [webhookSecret, setWebhookSecret] = useState('');

  // Build form
  const [buildTargetId, setBuildTargetId] = useState('');
  const [commitSha, setCommitSha] = useState('');
  const [failPhase, setFailPhase] = useState('');
  const [buildNodes, setBuildNodes] = useState<{ node_id: string; name: string }[]>([]);
  const [bindingNodeId, setBindingNodeId] = useState('');
  const [nodesLoading, setNodesLoading] = useState(false);

  // Preview & Promotion form
  const [previewBuildId, setPreviewBuildId] = useState('');
  const [prNumber, setPrNumber] = useState('');
  const [promoTargetId, setPromoTargetId] = useState('');
  const [promoBuildId, setPromoBuildId] = useState('');
  const [promoEnv, setPromoEnv] = useState<CicdEnvironment>('staging');
  const [promoWindowId, setPromoWindowId] = useState('');
  const [approverInput, setApproverInput] = useState('');

  // Deploy window form
  const [winName, setWinName] = useState('');
  const [winEnv, setWinEnv] = useState<CicdEnvironment>('production');
  const [winStart, setWinStart] = useState('');
  const [winEnd, setWinEnd] = useState('');

  // OIDC form
  const [oidcRepo, setOidcRepo] = useState('');
  const [oidcBranch, setOidcBranch] = useState('main');
  const [oidcSubject, setOidcSubject] = useState('');
  const [artName, setArtName] = useState('');
  const [artDigest, setArtDigest] = useState('');
  const [artRunId, setArtRunId] = useState('');

  const loadAll = useCallback(async () => {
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
      setTargets(t);
      setBuilds(b);
      setPreviews(p);
      setWindows(w);
      setPromotions(pr);
      setBindings(ob);
      setArtifacts(oa);
      if (t.length > 0) {
        setBuildTargetId((prev) => prev || t[0].id);
        setPromoTargetId((prev) => prev || t[0].id);
      }
      const firstOk = b.find((item) => item.status === 'succeeded');
      if (firstOk) {
        setPreviewBuildId((prev) => prev || firstOk.id);
        setPromoBuildId((prev) => prev || firstOk.id);
      }
    } catch (err) {
      setErrorMsg(extractErr(err, 'Failed to load CI/CD data.'));
    }
  }, []);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  const handleCreateTarget = async (e: FormEvent) => {
    e.preventDefault();
    setErrorMsg(null);
    setNotice(null);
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
      setTargets((prev) => [created, ...prev]);
      setBuildTargetId(created.id);
      setBindingNodeId('');
      setPromoTargetId(created.id);
      setTargetName('');
      setRepoUrl('');
      setDomain('');
      setWebhookSecret('');
      setNotice(`Registered Git target ${created.name}.`);
    } catch (err) {
      setErrorMsg(extractErr(err, 'Failed to register Git target.'));
    }
  };

  const isHostBuild = targets.find((target) => target.id === buildTargetId)?.build_system === 'podman-dockerfile';

  useEffect(() => {
    if (!isHostBuild) return;
    let cancelled = false;
    setNodesLoading(true);
    setBuildNodes([]);
    api.listCicdEligibleNodes().then((nodes) => {
      if (!cancelled) setBuildNodes(nodes);
    }).catch((err) => {
      if (!cancelled) setErrorMsg(extractErr(err, 'Failed to load eligible build nodes.'));
    }).finally(() => {
      if (!cancelled) setNodesLoading(false);
    });
    return () => { cancelled = true; };
  }, [isHostBuild]);

  const handleBindNode = async () => {
    if (!buildTargetId || !bindingNodeId) return;
    setErrorMsg(null);
    setNotice(null);
    try {
      await api.bindCicdWebhookNode(buildTargetId, bindingNodeId);
      setNotice(`Build node ${bindingNodeId} bound to target ${buildTargetId}.`);
    } catch (err) {
      setErrorMsg(extractErr(err, 'Failed to bind build node.'));
    }
  };

  const handleTriggerBuild = async (e: FormEvent) => {
    e.preventDefault();
    if (!buildTargetId) return;
    setErrorMsg(null);
    setNotice(null);
    if (isHostBuild && !/^(?:[a-f0-9]{40}|[a-f0-9]{64})$/i.test(commitSha.trim())) {
      setErrorMsg('Host builds require a full 40- or 64-character commit SHA.');
      return;
    }
    try {
      const build = await api.triggerCicdBuild(buildTargetId, {
        commit_sha: commitSha.trim(),
        fail_phase: isHostBuild ? undefined : failPhase.trim() || undefined,
      });
      if ('job_id' in build) {
        setStreamBuildId(null);
        setStreamJobId(build.job_id);
        setCommitSha('');
        setNotice(`Host build queued as job ${build.job_id}.`);
        return;
      }
      setBuilds((prev) => [build, ...prev]);
      if (build.status === 'succeeded') {
        setPreviewBuildId(build.id);
        setPromoBuildId(build.id);
      }
      setCommitSha('');
      setNotice(
        `Build ${(build.commit_sha ?? (build as { job_id?: string }).job_id ?? 'host').slice(0, 7)} finished with status ${build.status}.`,
      );
    } catch (err) {
      setErrorMsg(extractErr(err, 'Failed to trigger build.'));
    }
  };

  const handleCreatePreview = async (e: FormEvent) => {
    e.preventDefault();
    const b = builds.find((item) => item.id === previewBuildId);
    if (!b) return;
    setErrorMsg(null);
    setNotice(null);
    try {
      const created = await api.createCicdPreview({
        target_id: b.target_id,
        build_id: b.id,
        pr_number: prNumber ? Number(prNumber) : undefined,
        ttl_hours: 24,
      });
      setPreviews((prev) => [created, ...prev]);
      setPrNumber('');
      setNotice(`Created preview ${created.preview_url}.`);
    } catch (err) {
      setErrorMsg(extractErr(err, 'Failed to create preview environment.'));
    }
  };

  const handleCleanupPreview = async (previewId: string) => {
    setErrorMsg(null);
    try {
      const updated = await api.cleanupCicdPreview(previewId);
      setPreviews((prev) => prev.map((p) => (p.id === updated.id ? updated : p)));
    } catch (err) {
      setErrorMsg(extractErr(err, 'Failed to clean up preview.'));
    }
  };

  const handleCreateWindow = async (e: FormEvent) => {
    e.preventDefault();
    setErrorMsg(null);
    setNotice(null);
    try {
      const created = await api.createCicdWindow({
        name: winName.trim(),
        environment: winEnv,
        window_start: winStart.trim(),
        window_end: winEnd.trim(),
      });
      setWindows((prev) => [created, ...prev]);
      setWinName('');
      setNotice(`Created deploy window ${created.name}.`);
    } catch (err) {
      setErrorMsg(extractErr(err, 'Failed to create deploy window.'));
    }
  };

  const handleRequestPromotion = async (e: FormEvent) => {
    e.preventDefault();
    if (!promoTargetId || !promoBuildId) return;
    setErrorMsg(null);
    setNotice(null);
    try {
      const created = await api.requestCicdPromotion({
        target_id: promoTargetId,
        build_id: promoBuildId,
        target_environment: promoEnv,
        window_id: promoWindowId || undefined,
      });
      setPromotions((prev) => [created, ...prev]);
      setNotice(`Promotion to ${created.target_environment} created (${created.status}).`);
    } catch (err) {
      setErrorMsg(extractErr(err, 'Failed to request promotion.'));
    }
  };

  const handleApprovePromotion = async (promotionId: string) => {
    setErrorMsg(null);
    setNotice(null);
    try {
      const updated = await api.approveCicdPromotion(
        promotionId,
        approverInput.trim() || undefined,
      );
      setPromotions((prev) => prev.map((p) => (p.id === updated.id ? updated : p)));
      setNotice(`Promotion ${updated.id.slice(0, 8)} updated to ${updated.status}.`);
    } catch (err) {
      setErrorMsg(extractErr(err, 'Failed to approve promotion.'));
    }
  };

  const handleRejectPromotion = async (promotionId: string) => {
    setErrorMsg(null);
    try {
      const updated = await api.rejectCicdPromotion(promotionId, {
        reason: 'Rejected by operator',
      });
      setPromotions((prev) => prev.map((p) => (p.id === updated.id ? updated : p)));
    } catch (err) {
      setErrorMsg(extractErr(err, 'Failed to reject promotion.'));
    }
  };

  const handleCreateOidcBinding = async (e: FormEvent) => {
    e.preventDefault();
    setErrorMsg(null);
    setNotice(null);
    try {
      const created = await api.createCicdOidcBinding({
        repo: oidcRepo.trim(),
        branch: oidcBranch.trim() || 'main',
        oidc_subject: oidcSubject.trim(),
      });
      setBindings((prev) => [created, ...prev]);
      setNotice(`Created OIDC binding for ${created.repo}.`);
    } catch (err) {
      setErrorMsg(extractErr(err, 'Failed to create OIDC binding.'));
    }
  };

  const handleRegisterArtifact = async (e: FormEvent) => {
    e.preventDefault();
    setErrorMsg(null);
    setNotice(null);
    try {
      const created = await api.registerCicdOidcArtifact({
        repo: oidcRepo.trim(),
        branch: oidcBranch.trim() || 'main',
        oidc_subject: oidcSubject.trim(),
        artifact_name: artName.trim(),
        digest: artDigest.trim(),
        workflow_run_id: artRunId.trim(),
      });
      setArtifacts((prev) => [created, ...prev]);
      setArtName('');
      setArtDigest('');
      setArtRunId('');
      setNotice(`Verified artifact ${created.artifact_name}.`);
    } catch (err) {
      setErrorMsg(extractErr(err, 'Failed to register OIDC artifact.'));
    }
  };

  return (
    <div className="space-y-6 mt-8 border-t border-slate-800 pt-6">
      <div>
        <h3 className="text-lg font-semibold flex items-center gap-2">
          <GitBranch className="w-5 h-5 text-indigo-400" />
          Git-Native CI/CD, Previews & Two-Person Approvals
        </h3>
        <p className="text-sm text-slate-400">
          Signed webhooks, Nixpacks/Buildpacks multi-language builds, ephemeral previews, deploy windows, and OIDC artifacts.
        </p>
      </div>

      {errorMsg && (
        <div role="alert" className="p-3 rounded bg-rose-950/60 border border-rose-800 text-rose-200 text-sm">
          {errorMsg}
        </div>
      )}
      {notice && (
        <div className="p-3 rounded bg-emerald-950/50 border border-emerald-800 text-emerald-200 text-sm">
          {notice}
        </div>
      )}

      {/* DEP-01 / DEP-02: Git Targets & Signed Webhooks */}
      <section className="bg-slate-900 border border-slate-800 rounded-lg p-5 space-y-4">
        <h4 className="text-sm font-semibold text-slate-200 flex items-center gap-2">
          <GitBranch className="w-4 h-4 text-sky-400" />
          Git Targets & Signed Webhook Receivers
        </h4>
        <form onSubmit={handleCreateTarget} className="grid grid-cols-1 md:grid-cols-4 gap-3">
          <input
            aria-label="Target Name"
            placeholder="Target name (e.g. web-app)"
            value={targetName}
            onChange={(e) => setTargetName(e.target.value)}
            required
            className="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
          />
          <input
            aria-label="Repository URL"
            placeholder="https://github.com/org/repo.git"
            value={repoUrl}
            onChange={(e) => setRepoUrl(e.target.value)}
            required
            className="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
          />
          <input
            aria-label="Preview Domain"
            placeholder="Domain (e.g. app.local)"
            value={domain}
            onChange={(e) => setDomain(e.target.value)}
            required
            className="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
          />
          <input
            aria-label="Webhook Secret"
            type="password"
            placeholder="Webhook secret (min 8 chars)"
            value={webhookSecret}
            onChange={(e) => setWebhookSecret(e.target.value)}
            required
            className="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
          />
          <input
            aria-label="Branch"
            placeholder="Branch"
            value={branch}
            onChange={(e) => setBranch(e.target.value)}
            className="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
          />
          <select
            aria-label="Provider"
            value={provider}
            onChange={(e) => setProvider(e.target.value as CicdGitProvider)}
            className="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
          >
            <option value="github">GitHub</option>
            <option value="gitlab">GitLab</option>
            <option value="gitea">Gitea</option>
            <option value="git_push">Git Push</option>
          </select>
          <select
            aria-label="Build System"
            value={buildSystem}
            onChange={(e) => setBuildSystem(e.target.value as CicdBuildSystem)}
            className="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
          >
            <option value="nixpacks">Nixpacks</option>
            <option value="buildpacks">Buildpacks</option>
            <option value="podman-dockerfile">Podman Dockerfile</option>
          </select>
          <div className="flex gap-2">
            <select
              aria-label="Build Language"
              value={language}
              onChange={(e) => setLanguage(e.target.value as CicdBuildLanguage)}
              className="flex-1 px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
            >
              <option value="nodejs">Node.js</option>
              <option value="python">Python</option>
              <option value="rust">Rust</option>
              <option value="go">Go</option>
              <option value="static">Static</option>
            </select>
            <button
              type="submit"
              className="px-3 py-2 rounded bg-indigo-600 hover:bg-indigo-500 text-sm font-medium"
            >
              Add Target
            </button>
          </div>
        </form>

        <div className="space-y-2">
          {targets.map((t) => (
            <div
              key={t.id}
              className="flex flex-wrap items-center justify-between gap-2 p-3 rounded bg-slate-950 border border-slate-800 text-xs"
            >
              <div>
                <span className="font-semibold text-slate-200">{t.name}</span>{' '}
                <span className="text-slate-400">({t.provider} · {t.build_system}/{t.language})</span>
                <div className="text-slate-400 font-mono mt-0.5">
                  {t.repo_url} · branch:{t.branch} · secret:{t.webhook_secret_redacted}
                </div>
              </div>
              <button
                type="button"
                aria-label={`Delete target ${t.name}`}
                onClick={() => void api.deleteCicdTarget(t.id).then(() => loadAll())}
                className="px-2 py-1 rounded bg-slate-800 hover:bg-slate-700 text-slate-300"
              >
                <Trash2 className="w-3.5 h-3.5" />
              </button>
            </div>
          ))}
        </div>
      </section>

      {/* DEP-03 / DEP-11: Multi-Language Builds & Failure Diagnostics */}
      <section className="bg-slate-900 border border-slate-800 rounded-lg p-5 space-y-4">
        <h4 className="text-sm font-semibold text-slate-200 flex items-center gap-2">
          <Hammer className="w-4 h-4 text-amber-400" />
          Builds & Failure Diagnostics
        </h4>
        <form onSubmit={handleTriggerBuild} className="grid grid-cols-1 md:grid-cols-4 gap-3">
          <select
            aria-label="Build Target"
            value={buildTargetId}
            onChange={(e) => { setBuildTargetId(e.target.value); setBindingNodeId(''); }}
            className="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
          >
            <option value="">Select target…</option>
            {targets.map((t) => (
              <option key={t.id} value={t.id}>
                {t.name}
              </option>
            ))}
          </select>
          <input
            aria-label="Build Commit SHA"
            placeholder={isHostBuild ? 'Full commit SHA' : 'Commit SHA (min 7 chars)'}
            value={commitSha}
            onChange={(e) => setCommitSha(e.target.value)}
            required
            className="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm font-mono"
          />
          <select
            aria-label="Simulate Failure Phase"
            disabled={isHostBuild}
            value={isHostBuild ? '' : failPhase}
            onChange={(e) => setFailPhase(e.target.value)}
            className="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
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
            className="px-3 py-2 rounded bg-indigo-600 hover:bg-indigo-500 disabled:opacity-50 text-sm font-medium"
          >
            Trigger Build
          </button>
        </form>

        {isHostBuild && (
          <div className="space-y-2">
            <p className="text-sm">Bind an eligible tenant node before running a host build.</p>
            <div className="flex gap-2">
              <select
                aria-label="Build node binding"
                value={bindingNodeId}
                disabled={nodesLoading}
                onChange={(e) => setBindingNodeId(e.target.value)}
                className="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
              >
                <option value="">{nodesLoading ? 'Loading nodes…' : 'Select eligible node…'}</option>
                {buildNodes.map((node) => <option key={node.node_id} value={node.node_id}>{node.name}</option>)}
              </select>
              <button type="button" disabled={!bindingNodeId || nodesLoading} onClick={() => { void handleBindNode(); }}
                className="px-3 py-2 rounded bg-indigo-600 disabled:opacity-50 text-sm">Save node binding</button>
            </div>
            {!nodesLoading && buildNodes.length === 0 && <p className="text-sm">No eligible nodes available for this tenant.</p>}
          </div>
        )}

        {streamJobId && (
          <div className="space-y-2">
            <div className="flex items-center justify-between">
              <span className="font-mono text-xs">Build job {streamJobId}</span>
              <button type="button" className="underline" onClick={() => setStreamJobId(null)}>Close live logs</button>
            </div>
            <BuildLogStream jobId={streamJobId} onDone={() => { void loadAll(); }} />
          </div>
        )}
        <div className="space-y-2">
          {builds.map((b) => (
            <div key={b.id ?? (b as { job_id?: string }).job_id} className="p-3 rounded bg-slate-950 border border-slate-800 text-xs space-y-1.5">
              <div className="flex items-center justify-between">
                <span className="font-mono text-slate-200">
                  {(b.commit_sha ?? (b as { job_id?: string }).job_id ?? 'queued').slice(0, 7)} · {b.build_system ?? 'host'}/{b.language ?? 'build'} · exit={b.exit_code ?? '-'}
                </span>
                <span
                  className={`px-2 py-0.5 rounded border ${
                    b.status === 'succeeded'
                      ? 'bg-emerald-950/60 text-emerald-300 border-emerald-800'
                      : 'bg-rose-950/60 text-rose-300 border-rose-800'
                  }`}
                >
                  {b.status}
                </span>
              </div>
              <button type="button" className="underline" onClick={() => setStreamBuildId(streamBuildId === b.id ? null : b.id)}>
                {streamBuildId === b.id ? 'Close live logs' : 'View live logs'}
              </button>
              {streamBuildId === b.id && <BuildLogStream id={b.id} />}
              {b.image_digest && (
                <div className="font-mono text-slate-400 truncate">Digest: {b.image_digest}</div>
              )}
              {b.diagnostics && (
                <div className="p-2 rounded bg-rose-950/30 border border-rose-900 text-rose-200 space-y-0.5">
                  <div className="font-semibold">
                    [{b.diagnostics.error_code}] Phase: {b.diagnostics.phase}
                  </div>
                  <div>{b.diagnostics.root_cause_hint}</div>
                  <div className="text-amber-300">Remediation: {b.diagnostics.remediation}</div>
                </div>
              )}
            </div>
          ))}
        </div>
      </section>

      {/* DEP-05 / DEP-06 / DEP-08 / DEP-09: Previews, Windows & Two-Person Promotions */}
      <section className="bg-slate-900 border border-slate-800 rounded-lg p-5 space-y-4">
        <h4 className="text-sm font-semibold text-slate-200 flex items-center gap-2">
          <Layers className="w-4 h-4 text-emerald-400" />
          Ephemeral Previews, Deploy Windows & Two-Person Approvals
        </h4>

        <form onSubmit={handleCreatePreview} className="grid grid-cols-1 md:grid-cols-4 gap-3">
          <select
            aria-label="Preview Build"
            value={previewBuildId}
            onChange={(e) => setPreviewBuildId(e.target.value)}
            className="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
          >
            <option value="">Select succeeded build…</option>
            {builds
              .filter((b) => b.status === 'succeeded')
              .map((b) => (
                <option key={b.id} value={b.id}>
                  {b.commit_sha.slice(0, 7)} ({b.language})
                </option>
              ))}
          </select>
          <input
            aria-label="PR Number"
            type="number"
            placeholder="PR # (optional)"
            value={prNumber}
            onChange={(e) => setPrNumber(e.target.value)}
            className="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
          />
          <button
            type="submit"
            disabled={!previewBuildId}
            className="px-3 py-2 rounded bg-emerald-600 hover:bg-emerald-500 disabled:opacity-50 text-sm font-medium"
          >
            Create Preview
          </button>
          <button
            type="button"
            onClick={() => void api.cleanupExpiredCicdPreviews().then(() => loadAll())}
            className="px-3 py-2 rounded bg-slate-800 hover:bg-slate-700 text-sm"
          >
            Cleanup Expired
          </button>
        </form>

        {previews.length > 0 && (
          <div className="space-y-2">
            {previews.map((p) => (
              <div
                key={p.id}
                className="flex items-center justify-between p-2.5 rounded bg-slate-950 border border-slate-800 text-xs"
              >
                <div>
                  <span className="font-mono text-sky-300">{p.preview_url}</span>{' '}
                  <span className="text-slate-400">({p.status})</span>
                </div>
                {p.status === 'active' && (
                  <button
                    type="button"
                    onClick={() => void handleCleanupPreview(p.id)}
                    className="px-2 py-1 rounded bg-slate-800 hover:bg-slate-700 text-slate-300"
                  >
                    Cleanup
                  </button>
                )}
              </div>
            ))}
          </div>
        )}

        <form onSubmit={handleCreateWindow} className="grid grid-cols-1 md:grid-cols-5 gap-3 pt-2 border-t border-slate-800">
          <input
            aria-label="Window Name"
            placeholder="Window name"
            value={winName}
            onChange={(e) => setWinName(e.target.value)}
            required
            className="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
          />
          <select
            aria-label="Window Environment"
            value={winEnv}
            onChange={(e) => setWinEnv(e.target.value as CicdEnvironment)}
            className="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
          >
            <option value="production">production</option>
            <option value="staging">staging</option>
          </select>
          <input
            aria-label="Window Start"
            placeholder="Start RFC3339"
            value={winStart}
            onChange={(e) => setWinStart(e.target.value)}
            required
            className="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm font-mono"
          />
          <input
            aria-label="Window End"
            placeholder="End RFC3339"
            value={winEnd}
            onChange={(e) => setWinEnd(e.target.value)}
            required
            className="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm font-mono"
          />
          <button
            type="submit"
            className="px-3 py-2 rounded bg-slate-800 hover:bg-slate-700 text-sm font-medium flex items-center justify-center gap-1"
          >
            <Clock className="w-3.5 h-3.5" /> Add Window
          </button>
        </form>

        <form onSubmit={handleRequestPromotion} className="grid grid-cols-1 md:grid-cols-5 gap-3 pt-2 border-t border-slate-800">
          <select
            aria-label="Promotion Target"
            value={promoTargetId}
            onChange={(e) => setPromoTargetId(e.target.value)}
            className="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
          >
            <option value="">Target…</option>
            {targets.map((t) => (
              <option key={t.id} value={t.id}>
                {t.name}
              </option>
            ))}
          </select>
          <select
            aria-label="Promotion Build"
            value={promoBuildId}
            onChange={(e) => setPromoBuildId(e.target.value)}
            className="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
          >
            <option value="">Build…</option>
            {builds
              .filter((b) => b.status === 'succeeded')
              .map((b) => (
                <option key={b.id} value={b.id}>
                  {b.commit_sha.slice(0, 7)}
                </option>
              ))}
          </select>
          <select
            aria-label="Promotion Environment"
            value={promoEnv}
            onChange={(e) => setPromoEnv(e.target.value as CicdEnvironment)}
            className="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
          >
            <option value="staging">staging</option>
            <option value="production">production</option>
          </select>
          <select
            aria-label="Deploy Window"
            value={promoWindowId}
            onChange={(e) => setPromoWindowId(e.target.value)}
            className="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
          >
            <option value="">No deploy window</option>
            {windows.map((w) => (
              <option key={w.id} value={w.id}>
                {w.name}
              </option>
            ))}
          </select>
          <button
            type="submit"
            disabled={!promoTargetId || !promoBuildId}
            className="px-3 py-2 rounded bg-indigo-600 hover:bg-indigo-500 disabled:opacity-50 text-sm font-medium"
          >
            Request Promotion
          </button>
        </form>

        <div className="flex items-center gap-2 text-xs">
          <label htmlFor="approver-input" className="text-slate-400">
            Approver Operator ID (optional):
          </label>
          <input
            id="approver-input"
            placeholder="e.g. bob"
            value={approverInput}
            onChange={(e) => setApproverInput(e.target.value)}
            className="px-2 py-1 rounded bg-slate-950 border border-slate-700 text-xs"
          />
        </div>

        <div className="space-y-2">
          {promotions.map((pr) => (
            <div
              key={pr.id}
              className="flex flex-wrap items-center justify-between gap-2 p-3 rounded bg-slate-950 border border-slate-800 text-xs"
            >
              <div>
                <span className="font-semibold text-slate-200">{pr.target_environment}</span> ·{' '}
                <span className="text-slate-300">status: {pr.status}</span> ·{' '}
                <span className="text-slate-400">
                  requested_by: {pr.requested_by}
                  {pr.approved_by ? ` · approved_by: ${pr.approved_by}` : ''}
                </span>
              </div>
              {pr.status === 'pending_approval' && (
                <div className="flex gap-2">
                  <button
                    type="button"
                    onClick={() => void handleApprovePromotion(pr.id)}
                    className="px-2.5 py-1 rounded bg-emerald-700 hover:bg-emerald-600 text-white flex items-center gap-1"
                  >
                    <CheckCircle2 className="w-3.5 h-3.5" /> Approve
                  </button>
                  <button
                    type="button"
                    onClick={() => void handleRejectPromotion(pr.id)}
                    className="px-2.5 py-1 rounded bg-rose-700 hover:bg-rose-600 text-white flex items-center gap-1"
                  >
                    <XCircle className="w-3.5 h-3.5" /> Reject
                  </button>
                </div>
              )}
            </div>
          ))}
        </div>
      </section>

      {/* DEP-12: GitHub Actions OIDC & Artifact Digests */}
      <section className="bg-slate-900 border border-slate-800 rounded-lg p-5 space-y-4">
        <h4 className="text-sm font-semibold text-slate-200 flex items-center gap-2">
          <KeyRound className="w-4 h-4 text-violet-400" />
          GitHub Actions OIDC Trust Bindings & Artifact Digests
        </h4>
        <form onSubmit={handleCreateOidcBinding} className="grid grid-cols-1 md:grid-cols-4 gap-3">
          <input
            aria-label="OIDC Repo"
            placeholder="owner/repo"
            value={oidcRepo}
            onChange={(e) => setOidcRepo(e.target.value)}
            required
            className="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
          />
          <input
            aria-label="OIDC Branch"
            placeholder="Branch"
            value={oidcBranch}
            onChange={(e) => setOidcBranch(e.target.value)}
            required
            className="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
          />
          <input
            aria-label="OIDC Subject"
            placeholder="repo:owner/repo:ref:refs/heads/main"
            value={oidcSubject}
            onChange={(e) => setOidcSubject(e.target.value)}
            required
            className="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm font-mono"
          />
          <button
            type="submit"
            className="px-3 py-2 rounded bg-violet-600 hover:bg-violet-500 text-sm font-medium"
          >
            Add OIDC Binding
          </button>
        </form>

        <form onSubmit={handleRegisterArtifact} className="grid grid-cols-1 md:grid-cols-4 gap-3">
          <input
            aria-label="Artifact Name"
            placeholder="Artifact name"
            value={artName}
            onChange={(e) => setArtName(e.target.value)}
            required
            className="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
          />
          <input
            aria-label="Artifact Digest"
            placeholder="sha256:<64-hex>"
            value={artDigest}
            onChange={(e) => setArtDigest(e.target.value)}
            required
            className="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm font-mono"
          />
          <input
            aria-label="Workflow Run ID"
            placeholder="Workflow Run ID"
            value={artRunId}
            onChange={(e) => setArtRunId(e.target.value)}
            required
            className="px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
          />
          <button
            type="submit"
            className="px-3 py-2 rounded bg-indigo-600 hover:bg-indigo-500 text-sm font-medium flex items-center justify-center gap-1"
          >
            <ShieldCheck className="w-4 h-4" /> Register Artifact
          </button>
        </form>

        <div className="space-y-1.5 text-xs">
          {bindings.map((b) => (
            <div key={b.id} className="p-2 rounded bg-slate-950 border border-slate-800 font-mono text-slate-300">
              OIDC Binding: {b.repo}@{b.branch} · sub={b.oidc_subject}
            </div>
          ))}
          {artifacts.map((a) => (
            <div key={a.id} className="p-2 rounded bg-slate-950 border border-emerald-900/60 text-emerald-300 font-mono">
              Verified Artifact: {a.artifact_name} · {a.digest} · run={a.workflow_run_id}
            </div>
          ))}
        </div>
      </section>
    </div>
  );
};

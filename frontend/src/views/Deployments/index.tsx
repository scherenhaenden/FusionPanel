import React, { useCallback, useEffect, useState } from 'react';
import { Rocket, RotateCcw, Plus, RefreshCw } from 'lucide-react';
import { api } from '../../api';
import { Sprint31CicdPanels } from '../../components/Sprint31Panels';
import type {
  DeploymentProjectRecord,
  DeploymentRevisionRecord,
} from '../../types/deployments';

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

export default function DeploymentsView() {
  const [projects, setProjects] = useState<DeploymentProjectRecord[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [selectedProject, setSelectedProject] = useState<DeploymentProjectRecord | null>(null);
  const [revisions, setRevisions] = useState<DeploymentRevisionRecord[]>([]);
  const [loading, setLoading] = useState(true);
  const [deniedMessage, setDeniedMessage] = useState<string | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [statusMsg, setStatusMsg] = useState<string | null>(null);

  // Create project state
  const [showCreate, setShowCreate] = useState(false);
  const [newName, setNewName] = useState('');
  const [newDomain, setNewDomain] = useState('');
  const [newPort, setNewPort] = useState('8080');
  const [newHealthPath, setNewHealthPath] = useState('/health');

  // Promote form state
  const [digestInput, setDigestInput] = useState('');
  const [sourceRefInput, setSourceRefInput] = useState('');
  const [sourceCommitInput, setSourceCommitInput] = useState('');
  const [confirmRollbackRev, setConfirmRollbackRev] = useState<DeploymentRevisionRecord | null>(null);

  const loadProjects = useCallback(async () => {
    try {
      setErrorMsg(null);
      const list = await api.getDeploymentProjects();
      const arr = Array.isArray(list) ? list : [];
      setProjects(arr);
      setSelectedId((prev) => (prev && arr.some((p) => p.id === prev) ? prev : arr[0]?.id ?? null));
    } catch (err) {
      if (isForbidden(err)) {
        setDeniedMessage(extractErr(err, 'Permission denied: SiteRead/SiteCreate required.'));
      } else {
        setErrorMsg(extractErr(err, 'Failed to load deployment projects.'));
      }
    } finally {
      setLoading(false);
    }
  }, []);

  const loadDetails = useCallback(async (projectId: string) => {
    try {
      const res = await api.getDeploymentProject(projectId);
      setSelectedProject(res.project);
      setRevisions(Array.isArray(res.revisions) ? res.revisions : []);
    } catch (err) {
      if (isForbidden(err)) {
        setDeniedMessage(extractErr(err, 'Permission denied.'));
      } else {
        setErrorMsg(extractErr(err, 'Failed to load deployment details.'));
      }
    }
  }, []);

  useEffect(() => {
    void loadProjects();
  }, [loadProjects]);

  useEffect(() => {
    if (selectedId && !deniedMessage) {
      void loadDetails(selectedId);
    }
  }, [selectedId, deniedMessage, loadDetails]);

  const isInProgress =
    selectedProject?.state === 'promoting' || selectedProject?.state === 'rolling_back';

  useEffect(() => {
    if (!isInProgress || !selectedId) return undefined;
    const timer = window.setInterval(() => {
      void loadDetails(selectedId);
    }, 1000);
    return () => window.clearInterval(timer);
  }, [isInProgress, selectedId, loadDetails]);

  const handleCreateProject = async (e: React.FormEvent) => {
    e.preventDefault();
    setErrorMsg(null);
    setStatusMsg(null);
    try {
      const created = await api.createDeploymentProject({
        name: newName.trim(),
        domain: newDomain.trim() || undefined,
        container_port: Number(newPort),
        health_path: newHealthPath.trim() || '/',
      });
      setProjects((prev) => [created, ...prev]);
      setSelectedId(created.id);
      setShowCreate(false);
      setNewName('');
      setNewDomain('');
      setStatusMsg(`Created deployment project ${created.name}.`);
    } catch (err) {
      setErrorMsg(extractErr(err, 'Failed to create deployment project.'));
    }
  };

  const handlePromote = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!selectedId) return;
    setErrorMsg(null);
    setStatusMsg(null);
    try {
      const res = await api.promoteDeployment(selectedId, {
        image_digest: digestInput.trim(),
        source_ref: sourceRefInput.trim() || undefined,
        source_commit: sourceCommitInput.trim() || undefined,
      });
      setSelectedProject(res.project);
      setStatusMsg(`Queued promotion for revision #${res.revision.revision_number} (job ${res.job_id}).`);
      setDigestInput('');
      setSourceRefInput('');
      setSourceCommitInput('');
      await loadDetails(selectedId);
    } catch (err) {
      setErrorMsg(extractErr(err, 'Failed to promote revision.'));
    }
  };

  const handleRollbackConfirm = async () => {
    if (!selectedId || !confirmRollbackRev) return;
    setErrorMsg(null);
    setStatusMsg(null);
    try {
      const res = await api.rollbackDeployment(selectedId, confirmRollbackRev.id);
      setSelectedProject(res.project);
      setStatusMsg(
        `Queued rollback to revision #${res.revision.revision_number} (job ${res.job_id}).`,
      );
      setConfirmRollbackRev(null);
      await loadDetails(selectedId);
    } catch (err) {
      setErrorMsg(extractErr(err, 'Failed to queue rollback.'));
      setConfirmRollbackRev(null);
    }
  };

  if (loading) {
    return <div className="p-6 text-slate-300">Loading container deployments...</div>;
  }

  return (
    <div className="space-y-6 text-slate-100">
      <div className="flex items-center justify-between">
        <div>
          <h2 className="text-2xl font-bold flex items-center gap-2">
            <Rocket className="w-6 h-6 text-indigo-400" />
            Container Deployments
          </h2>
          <p className="text-sm text-slate-400">
            Promote pinned OCI digests behind managed endpoints and roll back safely.
          </p>
        </div>
        <div className="flex gap-2">
          <button
            type="button"
            onClick={() => void loadProjects()}
            className="px-3 py-2 rounded bg-slate-800 hover:bg-slate-700 text-sm flex items-center gap-1"
          >
            <RefreshCw className="w-4 h-4" /> Refresh
          </button>
          <button
            type="button"
            onClick={() => setShowCreate((v) => !v)}
            className="px-4 py-2 rounded bg-indigo-600 hover:bg-indigo-500 text-sm font-medium flex items-center gap-1"
          >
            <Plus className="w-4 h-4" /> New Project
          </button>
        </div>
      </div>

      {deniedMessage && (
        <div role="alert" className="p-4 rounded border border-rose-800 bg-rose-950/60 text-rose-200">
          {deniedMessage}
        </div>
      )}
      {errorMsg && (
        <div role="alert" className="p-3 rounded border border-rose-800 bg-rose-950/60 text-rose-200">
          {errorMsg}
        </div>
      )}
      {statusMsg && (
        <div role="status" className="p-3 rounded border border-emerald-800 bg-emerald-950/40 text-emerald-200">
          {statusMsg}
        </div>
      )}

      {showCreate && (
        <form
          onSubmit={handleCreateProject}
          className="p-4 rounded-lg bg-slate-900 border border-slate-800 grid grid-cols-1 md:grid-cols-4 gap-3"
        >
          <div>
            <label htmlFor="dep-name" className="block text-xs text-slate-400 mb-1">
              Project Name
            </label>
            <input
              id="dep-name"
              value={newName}
              onChange={(e) => setNewName(e.target.value)}
              placeholder="api-service"
              required
              className="w-full px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
            />
          </div>
          <div>
            <label htmlFor="dep-domain" className="block text-xs text-slate-400 mb-1">
              Endpoint Domain (optional)
            </label>
            <input
              id="dep-domain"
              value={newDomain}
              onChange={(e) => setNewDomain(e.target.value)}
              placeholder="app.example.local"
              className="w-full px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
            />
          </div>
          <div>
            <label htmlFor="dep-port" className="block text-xs text-slate-400 mb-1">
              Container Port
            </label>
            <input
              id="dep-port"
              type="number"
              value={newPort}
              onChange={(e) => setNewPort(e.target.value)}
              required
              className="w-full px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
            />
          </div>
          <div>
            <label htmlFor="dep-health" className="block text-xs text-slate-400 mb-1">
              Health Path
            </label>
            <div className="flex gap-2">
              <input
                id="dep-health"
                value={newHealthPath}
                onChange={(e) => setNewHealthPath(e.target.value)}
                className="w-full px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
              />
              <button
                type="submit"
                className="px-4 py-2 rounded bg-indigo-600 hover:bg-indigo-500 text-sm font-medium"
              >
                Create
              </button>
            </div>
          </div>
        </form>
      )}

      {projects.length === 0 ? (
        <div className="p-8 text-center rounded-lg bg-slate-900 border border-slate-800 text-slate-400">
          No deployment projects configured yet.
        </div>
      ) : (
        <div className="grid grid-cols-1 lg:grid-cols-4 gap-6">
          <div className="bg-slate-900 border border-slate-800 rounded-lg p-3 space-y-2">
            <h3 className="text-xs font-semibold text-slate-400 uppercase px-2">Projects</h3>
            <ul className="space-y-1">
              {projects.map((p) => (
                <li key={p.id}>
                  <button
                    type="button"
                    onClick={() => setSelectedId(p.id)}
                    className={`w-full text-left px-3 py-2 rounded flex items-center justify-between text-sm ${
                      selectedId === p.id ? 'bg-indigo-600/20 text-indigo-200 border border-indigo-700/50' : 'hover:bg-slate-800'
                    }`}
                  >
                    <span>{p.name}</span>
                    <span className={`px-2 py-0.5 rounded text-xs border ${STATE_BADGE[p.state] || ''}`}>
                      {p.state}
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          </div>

          {selectedProject && (
            <div className="lg:col-span-3 space-y-6">
              <div className="bg-slate-900 border border-slate-800 rounded-lg p-5 space-y-3">
                <div className="flex items-center justify-between">
                  <div>
                    <h3 className="text-xl font-semibold">{selectedProject.name}</h3>
                    <p className="text-xs text-slate-400">
                      Port: {selectedProject.container_port} · Health: {selectedProject.health_path}
                      {selectedProject.domain ? ` · Domain: ${selectedProject.domain}` : ''}
                    </p>
                  </div>
                  <span
                    className={`px-2.5 py-1 rounded text-xs border ${STATE_BADGE[selectedProject.state] || ''}`}
                  >
                    {selectedProject.state}
                  </span>
                </div>
                <div className="text-xs text-slate-300 flex flex-wrap gap-4">
                  <span>Active Revision: {selectedProject.active_revision_number ?? '—'}</span>
                  <span>Previous Revision: {selectedProject.previous_revision_number ?? '—'}</span>
                  <span>Host Port: {selectedProject.active_host_port ?? '—'}</span>
                </div>
                {selectedProject.last_error && (
                  <p className="text-sm text-rose-300 bg-rose-950/40 border border-rose-800 rounded p-2">
                    {selectedProject.last_error}
                  </p>
                )}

                <form onSubmit={handlePromote} className="pt-3 border-t border-slate-800 grid grid-cols-1 md:grid-cols-4 gap-3">
                  <div className="md:col-span-2">
                    <label htmlFor="promote-digest" className="block text-xs text-slate-400 mb-1">
                      Pinned OCI Image Digest
                    </label>
                    <input
                      id="promote-digest"
                      value={digestInput}
                      onChange={(e) => setDigestInput(e.target.value)}
                      placeholder="ghcr.io/org/app@sha256:..."
                      required
                      className="w-full px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
                    />
                  </div>
                  <div>
                    <label htmlFor="promote-ref" className="block text-xs text-slate-400 mb-1">
                      Source Ref
                    </label>
                    <input
                      id="promote-ref"
                      value={sourceRefInput}
                      onChange={(e) => setSourceRefInput(e.target.value)}
                      placeholder="v1.2.0"
                      className="w-full px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
                    />
                  </div>
                  <div className="flex items-end gap-2">
                    <div className="flex-1">
                      <label htmlFor="promote-commit" className="block text-xs text-slate-400 mb-1">
                        Commit
                      </label>
                      <input
                        id="promote-commit"
                        value={sourceCommitInput}
                        onChange={(e) => setSourceCommitInput(e.target.value)}
                        placeholder="abc1234"
                        className="w-full px-3 py-2 rounded bg-slate-950 border border-slate-700 text-sm"
                      />
                    </div>
                    <button
                      type="submit"
                      disabled={isInProgress}
                      className="px-4 py-2 rounded bg-indigo-600 hover:bg-indigo-500 disabled:opacity-50 text-sm font-medium"
                    >
                      Promote
                    </button>
                  </div>
                </form>
              </div>

              <div className="bg-slate-900 border border-slate-800 rounded-lg p-5">
                <h4 className="text-sm font-semibold text-slate-300 mb-3">Revision History</h4>
                <table className="w-full text-left text-sm">
                  <thead className="text-xs text-slate-400 border-b border-slate-800">
                    <tr>
                      <th className="py-2">Rev</th>
                      <th className="py-2">Image Digest</th>
                      <th className="py-2">Source</th>
                      <th className="py-2">State</th>
                      <th className="py-2">Actions</th>
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-slate-800">
                    {revisions.length === 0 ? (
                      <tr>
                        <td colSpan={5} className="py-4 text-center text-slate-400">
                          No revisions promoted yet.
                        </td>
                      </tr>
                    ) : (
                      revisions.map((rev) => (
                        <tr key={rev.id}>
                          <td className="py-2 font-mono">#{rev.revision_number}</td>
                          <td className="py-2 font-mono text-xs truncate max-w-xs" title={rev.image_digest}>
                            {rev.image_digest}
                          </td>
                          <td className="py-2 text-xs text-slate-300">
                            {rev.source_ref || '—'} {rev.source_commit ? `(${rev.source_commit})` : ''}
                          </td>
                          <td className="py-2">
                            <span
                              className={`px-2 py-0.5 rounded text-xs border ${STATE_BADGE[rev.state] || ''}`}
                            >
                              {rev.state}
                            </span>
                            {rev.error_text && (
                              <div className="text-xs text-rose-300 mt-1">{rev.error_text}</div>
                            )}
                          </td>
                          <td className="py-2">
                            {(rev.state === 'retained' || rev.state === 'rolled_back') && (
                              <button
                                type="button"
                                disabled={isInProgress}
                                onClick={() => setConfirmRollbackRev(rev)}
                                className="px-2.5 py-1 rounded bg-slate-800 hover:bg-slate-700 text-xs flex items-center gap-1 disabled:opacity-50"
                              >
                                <RotateCcw className="w-3 h-3" /> Rollback
                              </button>
                            )}
                          </td>
                        </tr>
                      ))
                    )}
                  </tbody>
                </table>
              </div>
            </div>
          )}
        </div>
      )}

      {confirmRollbackRev && (
        <div
          role="dialog"
          aria-modal="true"
          className="fixed inset-0 bg-black/70 flex items-center justify-center p-4 z-50"
        >
          <div className="bg-slate-900 border border-slate-700 rounded-lg p-6 max-w-md w-full space-y-4">
            <h4 className="text-lg font-semibold">Confirm Rollback</h4>
            <p className="text-sm text-slate-300">
              Roll back <strong>{selectedProject?.name}</strong> to revision{' '}
              <strong>#{confirmRollbackRev.revision_number}</strong>?
            </p>
            <div className="flex justify-end gap-2">
              <button
                type="button"
                onClick={() => setConfirmRollbackRev(null)}
                className="px-3 py-1.5 rounded bg-slate-800 hover:bg-slate-700 text-sm"
              >
                Cancel
              </button>
              <button
                type="button"
                onClick={() => void handleRollbackConfirm()}
                className="px-4 py-1.5 rounded bg-amber-600 hover:bg-amber-500 text-sm font-medium"
              >
                Confirm Rollback
              </button>
            </div>
          </div>
        </div>
      )}
      {!deniedMessage && <Sprint31CicdPanels />}
    </div>
  );
}

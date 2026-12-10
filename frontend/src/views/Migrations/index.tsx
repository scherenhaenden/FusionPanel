import React, { useCallback, useEffect, useState } from 'react';
import { api, MigrationPlanRecord } from '../../api';
import { MultiPanelMigrationPanel } from '../../components/Sprint29Panels';
import { CloudPanelMigrationPanel } from '../../components/Sprint37Panels';

export const MigrationsView: React.FC = () => {
  const [plans, setPlans] = useState<MigrationPlanRecord[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [domain, setDomain] = useState('');
  const [databaseName, setDatabaseName] = useState('');
  const [expectedSha, setExpectedSha] = useState('');
  const [sourceArchivePath, setSourceArchivePath] = useState('/tmp/cloudpanel-export.tar.gz');

  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      setPlans(await api.listMigrationPlans());
    } catch (err: unknown) {
      setError(err instanceof Error ? err.message : 'Failed to load migration plans');
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const handleCreate = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    try {
      await api.createMigrationPlan({
        source_profile: 'cloudpanel_2_x',
        domain: domain.trim(),
        database_name: databaseName.trim(),
        expected_sha256: expectedSha.trim(),
      });
      setDomain('');
      setDatabaseName('');
      setExpectedSha('');
      await load();
    } catch (err: unknown) {
      setError(err instanceof Error ? err.message : 'Failed to create migration plan');
    }
  };

  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-2xl font-bold text-gray-900 dark:text-white">
          Assisted Migration &amp; Cutover
        </h1>
        <p className="text-sm text-gray-600 dark:text-gray-400">
          CloudPanel preflight discovery, explicit operator approval, isolated staging, and controlled cutover/rollback.
        </p>
      </div>

      {error && (
        <div role="alert" className="rounded border border-red-300 bg-red-50 p-3 text-sm text-red-700 dark:border-red-800 dark:bg-red-950 dark:text-red-300">
          {error}
        </div>
      )}

      <form onSubmit={handleCreate} className="grid grid-cols-1 gap-3 rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800 md:grid-cols-4">
        <input aria-label="Migration Domain" placeholder="static.example.test" value={domain} onChange={(e) => setDomain(e.target.value)} required className="rounded border border-gray-300 p-2 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
        <input aria-label="Migration Database" placeholder="appdb" value={databaseName} onChange={(e) => setDatabaseName(e.target.value)} required className="rounded border border-gray-300 p-2 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
        <input aria-label="Expected SHA-256" placeholder="64-hex SHA-256" value={expectedSha} onChange={(e) => setExpectedSha(e.target.value)} required minLength={64} maxLength={64} className="rounded border border-gray-300 p-2 text-xs font-mono dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
        <button type="submit" className="rounded bg-blue-600 px-4 py-2 text-sm font-medium text-white hover:bg-blue-700">
          Create Migration Plan
        </button>
      </form>

      <div className="flex items-center gap-2 text-xs text-gray-600 dark:text-gray-300">
        <label htmlFor="stage-archive-path">Staging Archive Path:</label>
        <input id="stage-archive-path" value={sourceArchivePath} onChange={(e) => setSourceArchivePath(e.target.value)} className="w-80 rounded border border-gray-300 px-2 py-1 font-mono dark:border-gray-600 dark:bg-gray-700 dark:text-white" />
      </div>

      {loading ? (
        <div className="text-sm text-gray-500">Loading migration plans...</div>
      ) : plans.length === 0 ? (
        <div className="rounded-lg border border-gray-200 bg-white p-6 text-center text-sm text-gray-500 dark:border-gray-700 dark:bg-gray-800">
          No migration plans yet.
        </div>
      ) : (
        <div className="space-y-3">
          {plans.map((p) => (
            <div key={p.plan_id} className="rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800">
              <div className="flex flex-wrap items-center justify-between gap-3">
                <div>
                  <div className="flex items-center gap-2">
                    <span className="font-semibold text-gray-900 dark:text-white">{p.domain}</span>
                    <span className="rounded bg-gray-100 px-2 py-0.5 text-xs dark:bg-gray-700 dark:text-gray-200">{p.state}</span>
                    <span className="text-xs text-gray-500">rev #{p.plan_revision}</span>
                    {p.unsupported_count > 0 && (
                      <span className="rounded bg-amber-100 px-2 py-0.5 text-xs text-amber-800 dark:bg-amber-900 dark:text-amber-200">
                        {p.unsupported_count} unsupported
                      </span>
                    )}
                  </div>
                  <div className="mt-1 text-xs text-gray-500 dark:text-gray-400">
                    DB: {p.database_name} &middot; Checkpoint: {p.checkpoint} &middot; Approved: {p.approved ? 'yes' : 'no'}
                  </div>
                </div>
                <div className="flex items-center gap-2">
                  {!p.approved && (
                    <button type="button" onClick={() => void api.approveMigrationPlan(p.plan_id, p.plan_revision).then(load)} className="rounded bg-indigo-600 px-3 py-1 text-xs font-medium text-white hover:bg-indigo-700">
                      Approve Plan
                    </button>
                  )}
                  {p.approved && p.state === 'approved' && (
                    <button type="button" onClick={() => void api.stageMigrationPlan(p.plan_id, p.plan_revision, sourceArchivePath).then(load)} className="rounded bg-blue-600 px-3 py-1 text-xs font-medium text-white hover:bg-blue-700">
                      Stage Target
                    </button>
                  )}
                  {p.state === 'staged' && (
                    <button type="button" onClick={() => void api.cutoverMigrationPlan(p.plan_id, p.plan_revision).then(load)} className="rounded bg-green-600 px-3 py-1 text-xs font-medium text-white hover:bg-green-700">
                      Cutover
                    </button>
                  )}
                  {(p.state === 'staged' || p.state === 'cutting_over' || p.state === 'active') && (
                    <button type="button" onClick={() => void api.rollbackMigrationPlan(p.plan_id, p.plan_revision).then(load)} className="rounded border border-red-300 px-3 py-1 text-xs font-medium text-red-700 hover:bg-red-50 dark:border-red-800 dark:text-red-300">
                      Rollback
                    </button>
                  )}
                </div>
              </div>
            </div>
          ))}
        </div>
      )}

      <MultiPanelMigrationPanel onPlanCreated={() => void load()} />
      <CloudPanelMigrationPanel onPlanCreated={() => void load()} />
    </div>
  );
};

export default MigrationsView;

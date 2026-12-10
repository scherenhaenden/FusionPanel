import React, { useCallback, useEffect, useState } from 'react';
import { api } from '../../api';
import { WordPressFleetOpsPanel } from '../../components/Sprint35Panels';
import type {
  WordPressInstanceRecord,
  WordPressVersionsResponse,
} from '../../types/wordpress';

const STATE_BADGES: Record<string, string> = {
  active: 'bg-green-100 text-green-800 dark:bg-green-900 dark:text-green-200',
  provisioning: 'bg-blue-100 text-blue-800 dark:bg-blue-900 dark:text-blue-200',
  updating: 'bg-amber-100 text-amber-800 dark:bg-amber-900 dark:text-amber-200',
  restoring: 'bg-purple-100 text-purple-800 dark:bg-purple-900 dark:text-purple-200',
  failed: 'bg-red-100 text-red-800 dark:bg-red-900 dark:text-red-200',
  deleted: 'bg-gray-100 text-gray-800 dark:bg-gray-700 dark:text-gray-300',
};

export const WordPressView: React.FC = () => {
  const [instances, setInstances] = useState<WordPressInstanceRecord[]>([]);
  const [versions, setVersions] = useState<WordPressVersionsResponse | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);

  // Guided setup form state (secrets are cleared immediately on submit)
  const [domain, setDomain] = useState('');
  const [title, setTitle] = useState('');
  const [adminUser, setAdminUser] = useState('wpadmin');
  const [adminEmail, setAdminEmail] = useState('');
  const [adminPassword, setAdminPassword] = useState('');
  const [dbName, setDbName] = useState('wordpress_db');
  const [dbUser, setDbUser] = useState('wp_user');
  const [dbPassword, setDbPassword] = useState('');
  const [runtimeVersion, setRuntimeVersion] = useState('6.6.2');

  // Update modal/inline state (secret cleared after submit)
  const [updatingId, setUpdatingId] = useState<string | null>(null);
  const [updateDbPassword, setUpdateDbPassword] = useState('');

  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const [list, ver] = await Promise.all([
        api.listWordPressInstances(),
        api.getWordPressVersions(),
      ]);
      setInstances(list);
      setVersions(ver);
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : 'Failed to load WordPress instances';
      setError(msg);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const handleInstall = async (e: React.FormEvent) => {
    e.preventDefault();
    setSubmitting(true);
    setError(null);
    const submittedAdminPassword = adminPassword;
    const submittedDbPassword = dbPassword;
    // Clear secrets from UI state immediately
    setAdminPassword('');
    setDbPassword('');
    try {
      await api.installWordPress({
        domain: domain.trim(),
        title: title.trim(),
        admin_user: adminUser.trim(),
        admin_email: adminEmail.trim(),
        admin_password: submittedAdminPassword,
        db_name: dbName.trim(),
        db_user: dbUser.trim(),
        db_password: submittedDbPassword,
        runtime_version: runtimeVersion,
      });
      setDomain('');
      setTitle('');
      await load();
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : 'WordPress install failed';
      setError(msg);
    } finally {
      setSubmitting(false);
    }
  };

  const handleUpdate = async (inst: WordPressInstanceRecord) => {
    if (!versions) return;
    setSubmitting(true);
    setError(null);
    const submittedDbPassword = updateDbPassword;
    setUpdateDbPassword('');
    try {
      await api.updateWordPress(inst.instance_id, {
        target_version: versions.supported_upgrade_pair.to,
        db_name: dbName.trim(),
        db_user: dbUser.trim(),
        db_password: submittedDbPassword,
      });
      setUpdatingId(null);
      await load();
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : 'WordPress update failed';
      setError(msg);
    } finally {
      setSubmitting(false);
    }
  };

  const handleDelete = async (instanceId: string) => {
    setSubmitting(true);
    setError(null);
    try {
      await api.deleteWordPress(instanceId);
      await load();
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : 'WordPress delete failed';
      setError(msg);
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold text-gray-900 dark:text-white">
            Managed WordPress
          </h1>
          <p className="text-sm text-gray-600 dark:text-gray-400">
            Guided WordPress provisioning, restore-point updates, and lifecycle management.
          </p>
        </div>
        {versions && (
          <div
            data-testid="wp-compatibility-card"
            className="rounded-lg border border-blue-200 bg-blue-50 px-4 py-2 text-xs text-blue-900 dark:border-blue-800 dark:bg-blue-950 dark:text-blue-200"
          >
            Supported Upgrade Pair:{' '}
            <span className="font-semibold">
              {versions.supported_upgrade_pair.from} &rarr; {versions.supported_upgrade_pair.to}
            </span>
          </div>
        )}
      </div>

      {error && (
        <div
          role="alert"
          className="rounded-lg border border-red-200 bg-red-50 p-3 text-sm text-red-700 dark:border-red-800 dark:bg-red-950 dark:text-red-300"
        >
          {error}
        </div>
      )}

      <form
        onSubmit={handleInstall}
        className="rounded-lg border border-gray-200 bg-white p-4 shadow-sm dark:border-gray-700 dark:bg-gray-800"
      >
        <h2 className="mb-3 text-lg font-semibold text-gray-900 dark:text-white">
          New WordPress Site
        </h2>
        <div className="grid grid-cols-1 gap-3 md:grid-cols-3">
          <input
            aria-label="Domain"
            placeholder="blog.example.com"
            value={domain}
            onChange={(e) => setDomain(e.target.value)}
            required
            className="rounded-lg border border-gray-300 p-2 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
          />
          <input
            aria-label="Site Title"
            placeholder="My WordPress Site"
            value={title}
            onChange={(e) => setTitle(e.target.value)}
            required
            className="rounded-lg border border-gray-300 p-2 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
          />
          <select
            aria-label="Runtime Version"
            value={runtimeVersion}
            onChange={(e) => setRuntimeVersion(e.target.value)}
            className="rounded-lg border border-gray-300 p-2 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
          >
            {(versions?.supported_versions ?? ['6.6.2', '6.7.1']).map((v) => (
              <option key={v} value={v}>
                WordPress {v}
              </option>
            ))}
          </select>
          <input
            aria-label="Admin User"
            placeholder="wpadmin"
            value={adminUser}
            onChange={(e) => setAdminUser(e.target.value)}
            required
            className="rounded-lg border border-gray-300 p-2 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
          />
          <input
            aria-label="Admin Email"
            type="email"
            placeholder="admin@example.com"
            value={adminEmail}
            onChange={(e) => setAdminEmail(e.target.value)}
            required
            className="rounded-lg border border-gray-300 p-2 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
          />
          <input
            aria-label="Admin Password"
            type="password"
            placeholder="Admin password (min 8 chars)"
            value={adminPassword}
            onChange={(e) => setAdminPassword(e.target.value)}
            required
            minLength={8}
            className="rounded-lg border border-gray-300 p-2 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
          />
          <input
            aria-label="Database Name"
            placeholder="wordpress_db"
            value={dbName}
            onChange={(e) => setDbName(e.target.value)}
            required
            className="rounded-lg border border-gray-300 p-2 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
          />
          <input
            aria-label="Database User"
            placeholder="wp_user"
            value={dbUser}
            onChange={(e) => setDbUser(e.target.value)}
            required
            className="rounded-lg border border-gray-300 p-2 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
          />
          <input
            aria-label="Database Password"
            type="password"
            placeholder="DB password (min 8 chars)"
            value={dbPassword}
            onChange={(e) => setDbPassword(e.target.value)}
            required
            minLength={8}
            className="rounded-lg border border-gray-300 p-2 text-sm dark:border-gray-600 dark:bg-gray-700 dark:text-white"
          />
        </div>
        <div className="mt-3 flex justify-end">
          <button
            type="submit"
            disabled={submitting}
            className="rounded-lg bg-blue-600 px-4 py-2 text-sm font-medium text-white hover:bg-blue-700 disabled:opacity-50"
          >
            {submitting ? 'Provisioning...' : 'Install WordPress'}
          </button>
        </div>
      </form>

      {loading ? (
        <div className="rounded-lg border border-gray-200 bg-white p-6 text-center text-sm text-gray-500 dark:border-gray-700 dark:bg-gray-800 dark:text-gray-400">
          Loading WordPress instances...
        </div>
      ) : instances.length === 0 ? (
        <div className="rounded-lg border border-gray-200 bg-white p-6 text-center text-sm text-gray-500 dark:border-gray-700 dark:bg-gray-800 dark:text-gray-400">
          No managed WordPress sites yet. Use the form above to provision your first site.
        </div>
      ) : (
        <div className="space-y-3">
          {instances.map((inst) => {
            const canUpgrade =
              versions &&
              inst.state === 'active' &&
              inst.runtime_version === versions.supported_upgrade_pair.from;
            return (
              <div
                key={inst.instance_id}
                className="rounded-lg border border-gray-200 bg-white p-4 shadow-sm dark:border-gray-700 dark:bg-gray-800"
              >
                <div className="flex flex-wrap items-center justify-between gap-3">
                  <div>
                    <div className="flex items-center gap-2">
                      <span className="font-semibold text-gray-900 dark:text-white">
                        {inst.domain}
                      </span>
                      <span
                        className={`rounded-full px-2.5 py-0.5 text-xs font-medium ${STATE_BADGES[inst.state] ?? STATE_BADGES.deleted}`}
                      >
                        {inst.state}
                      </span>
                      <span className="text-xs text-gray-500 dark:text-gray-400">
                        v{inst.runtime_version}
                      </span>
                    </div>
                    <div className="mt-1 text-xs text-gray-500 dark:text-gray-400">
                      Title: {inst.title} &middot; Admin: {inst.admin_user}
                      {inst.last_restore_point_id && (
                        <> &middot; Restore point: {inst.last_restore_point_id.slice(0, 8)}</>
                      )}
                    </div>
                    {inst.last_error && (
                      <div className="mt-1 text-xs text-red-600 dark:text-red-400">
                        Last error: {inst.last_error}
                      </div>
                    )}
                  </div>
                  <div className="flex items-center gap-2">
                    {inst.wp_admin_url && (
                      <a
                        href={inst.wp_admin_url}
                        target="_blank"
                        rel="noreferrer"
                        className="rounded-lg border border-gray-300 px-3 py-1.5 text-xs font-medium text-gray-700 hover:bg-gray-50 dark:border-gray-600 dark:text-gray-200 dark:hover:bg-gray-700"
                      >
                        wp-admin
                      </a>
                    )}
                    {canUpgrade && (
                      <button
                        type="button"
                        onClick={() => setUpdatingId(inst.instance_id)}
                        className="rounded-lg bg-amber-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-amber-700"
                      >
                        Update to {versions?.supported_upgrade_pair.to}
                      </button>
                    )}
                    <button
                      type="button"
                      onClick={() => void handleDelete(inst.instance_id)}
                      disabled={submitting}
                      className="rounded-lg border border-red-300 px-3 py-1.5 text-xs font-medium text-red-700 hover:bg-red-50 dark:border-red-800 dark:text-red-300 dark:hover:bg-red-950"
                    >
                      Delete
                    </button>
                  </div>
                </div>
                {updatingId === inst.instance_id && (
                  <div className="mt-3 flex flex-wrap items-center gap-2 border-t border-gray-200 pt-3 dark:border-gray-700">
                    <input
                      aria-label="Confirm DB Password for Update"
                      type="password"
                      placeholder="Confirm DB password for restore point"
                      value={updateDbPassword}
                      onChange={(e) => setUpdateDbPassword(e.target.value)}
                      className="rounded-lg border border-gray-300 p-1.5 text-xs dark:border-gray-600 dark:bg-gray-700 dark:text-white"
                    />
                    <button
                      type="button"
                      disabled={submitting || updateDbPassword.length < 8}
                      onClick={() => void handleUpdate(inst)}
                      className="rounded-lg bg-blue-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-blue-700 disabled:opacity-50"
                    >
                      Create Restore Point &amp; Update
                    </button>
                  </div>
                )}
              </div>
            );
          })}
        </div>
      )}

      <WordPressFleetOpsPanel instances={instances} onReload={load} />
    </div>
  );
};

export default WordPressView;

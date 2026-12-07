import React, { useCallback, useEffect, useState } from 'react';
import { api, BackupScheduleRecord, DatabaseRecord, WebsiteRecord } from '../../api';
import {
  BackupConfidenceSummary,
  BackupDestinationKind,
  BackupDestinationRecord,
  ResticSnapshotRecord,
} from '../../types/backups';
import { ArchiveList } from './ArchiveList';
import { BackupModal } from './BackupModal';
import { RestoreWizard } from './RestoreWizard';
import { BackupRecord, CreateBackupRequest, RestoreBackupRequest } from './types';

export const BackupsView: React.FC = () => {
  const [backups, setBackups] = useState<BackupRecord[]>([]);
  const [schedules, setSchedules] = useState<BackupScheduleRecord[]>([]);
  const [sites, setSites] = useState<WebsiteRecord[]>([]);
  const [databases, setDatabases] = useState<DatabaseRecord[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [isBackupModalOpen, setIsBackupModalOpen] = useState(false);
  const [selectedBackupForRestore, setSelectedBackupForRestore] = useState<BackupRecord | null>(null);
  const [schedName, setSchedName] = useState('');
  const [schedCron, setSchedCron] = useState('0 2 * * *');
  const [schedTz, setSchedTz] = useState('UTC');
  const [schedRetention, setSchedRetention] = useState(7);
  const [schedSub, setSchedSub] = useState(false);

  // Sprint 26: Multi-destination Restic & Restore Confidence
  const [destinations, setDestinations] = useState<BackupDestinationRecord[]>([]);
  const [snapshots, setSnapshots] = useState<ResticSnapshotRecord[]>([]);
  const [confidence, setConfidence] = useState<BackupConfidenceSummary | null>(null);
  const [destName, setDestName] = useState('');
  const [destKind, setDestKind] = useState<BackupDestinationKind>('sftp');
  const [destEndpoint, setDestEndpoint] = useState('');
  const [destPath, setDestPath] = useState('');
  const [destResticPass, setDestResticPass] = useState('');
  const [snapDestId, setSnapDestId] = useState('');
  const [snapTag, setSnapTag] = useState('');
  const [snapPreUpdate, setSnapPreUpdate] = useState(false);
  const [restoreDomain, setRestoreDomain] = useState('');
  const [s26Notice, setS26Notice] = useState<string | null>(null);

  const loadData = useCallback(async () => {
    try {
      const [backupList, scheduleList, siteList, dbList, destList, snapList, confSummary] = await Promise.all([
        api.getBackups(),
        api.listBackupSchedules().catch(() => [] as BackupScheduleRecord[]),
        api.getSites().catch(() => [] as WebsiteRecord[]),
        api.getDatabases().catch(() => [] as DatabaseRecord[]),
        api.listBackupDestinations().catch(() => [] as BackupDestinationRecord[]),
        api.listResticSnapshots().catch(() => [] as ResticSnapshotRecord[]),
        api.getBackupConfidence().catch(() => null),
      ]);
      setBackups(Array.isArray(backupList) ? backupList : []);
      setSchedules(Array.isArray(scheduleList) ? scheduleList : []);
      setSites(Array.isArray(siteList) ? siteList : []);
      setDatabases(Array.isArray(dbList) ? dbList : []);
      const safeDests = Array.isArray(destList) ? destList : [];
      setDestinations(safeDests);
      if (!snapDestId && safeDests.length > 0) {
        setSnapDestId(safeDests[0].id);
      }
      setSnapshots(Array.isArray(snapList) ? snapList : []);
      setConfidence(confSummary);
      setError(null);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to load backups.');
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadData();
  }, [loadData]);

  const hasPendingOperation = backups.some(
    (backup) => backup.state === 'creating' || backup.state === 'restoring',
  );

  useEffect(() => {
    if (!hasPendingOperation) return;
    const timer = window.setInterval(() => {
      void api
        .getBackups()
        .then((next) => setBackups(Array.isArray(next) ? next : []))
        .catch(() => undefined);
    }, 2000);
    return () => window.clearInterval(timer);
  }, [hasPendingOperation]);

  const handleCreateBackup = async (request: CreateBackupRequest) => {
    const response = await api.createBackup(request);
    setBackups((prev) => [response.backup, ...prev.filter((item) => item.id !== response.backup.id)]);
    await loadData();
  };

  const handleConfirmRestore = async (backupId: string, request: RestoreBackupRequest) => {
    const response = await api.restoreBackup(backupId, request);
    setBackups((prev) =>
      prev.map((item) => (item.id === response.backup.id ? response.backup : item)),
    );
    await loadData();
  };

  const handleCreateSchedule = async (e: React.FormEvent) => {
    e.preventDefault();
    setSchedSub(true);
    setError(null);
    try {
      await api.createBackupSchedule({
        name: schedName.trim(),
        cron_expr: schedCron.trim(),
        timezone: schedTz.trim() || 'UTC',
        target: databases[0]
          ? { kind: 'database', database_id: databases[0].id }
          : { kind: 'database', database_name: 'default' },
        destination: { kind: 'local', base_dir: '/var/backups/fusionpanel' },
        retention_count: Number(schedRetention) || 7,
        overlap_policy: 'skip',
      });
      setSchedName('');
      await loadData();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to create backup schedule.');
    } finally {
      setSchedSub(false);
    }
  };

  return (
    <div className="space-y-6">
      <div className="flex justify-between items-center">
        <div>
          <h2 className="text-xl font-semibold text-white">Backups & Snapshots</h2>
          <p className="text-sm text-slate-400">
            Create consistent site, database, or bundle snapshots to local or S3 storage and restore on demand.
          </p>
        </div>
        <button
          type="button"
          onClick={() => setIsBackupModalOpen(true)}
          className="px-4 py-2 bg-sky-600 hover:bg-sky-500 text-white text-sm font-medium rounded-md transition-colors"
        >
          Backup Now
        </button>
      </div>

      {error && (
        <div className="p-3 bg-red-950/60 border border-red-800 rounded text-sm text-red-300">
          {error}
        </div>
      )}

      <ArchiveList
        backups={backups}
        sites={sites}
        databases={databases}
        onRestoreClick={(backup) => setSelectedBackupForRestore(backup)}
        loading={loading}
      />

      <section className="rounded-lg border border-slate-800 bg-slate-900/60 p-4 space-y-4">
        <div>
          <h3 className="text-base font-semibold text-white">Scheduled Backups &amp; Retention</h3>
          <p className="text-xs text-slate-400">
            Configure recurring schedules with timezone, bounded retention generations, and overlap protection.
          </p>
        </div>

        <form onSubmit={handleCreateSchedule} className="grid grid-cols-1 gap-2 md:grid-cols-5">
          <input
            aria-label="Schedule Name"
            placeholder="nightly-db"
            value={schedName}
            onChange={(e) => setSchedName(e.target.value)}
            required
            className="rounded border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-xs text-white"
          />
          <input
            aria-label="Cron Expression"
            placeholder="0 2 * * *"
            value={schedCron}
            onChange={(e) => setSchedCron(e.target.value)}
            required
            className="rounded border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-xs font-mono text-white"
          />
          <input
            aria-label="Timezone"
            placeholder="UTC"
            value={schedTz}
            onChange={(e) => setSchedTz(e.target.value)}
            required
            className="rounded border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-xs text-white"
          />
          <input
            aria-label="Retention Generations"
            type="number"
            min={1}
            max={90}
            value={schedRetention}
            onChange={(e) => setSchedRetention(Number(e.target.value))}
            required
            className="rounded border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-xs text-white"
          />
          <button
            type="submit"
            disabled={schedSub}
            className="rounded bg-sky-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-sky-500 disabled:opacity-50"
          >
            {schedSub ? 'Saving...' : 'Create Schedule'}
          </button>
        </form>

        {schedules.length === 0 ? (
          <div className="text-xs text-slate-500">No backup schedules configured yet.</div>
        ) : (
          <div className="space-y-2">
            {schedules.map((sched) => (
              <div
                key={sched.id}
                className="flex flex-wrap items-center justify-between gap-2 rounded border border-slate-800 bg-slate-950/60 p-3 text-xs"
              >
                <div>
                  <span className="font-semibold text-white">{sched.name}</span>{' '}
                  <span className="font-mono text-slate-400">({sched.cron_expr} {sched.timezone})</span>{' '}
                  <span className="rounded bg-slate-800 px-1.5 py-0.5 text-slate-200">
                    keep {sched.retention_count}
                  </span>{' '}
                  <span className="rounded bg-slate-800 px-1.5 py-0.5 text-slate-200">
                    {sched.last_status}
                  </span>
                  <div className="mt-1 text-[11px] text-slate-400">
                    Last: {sched.last_run_at ?? 'never'} &middot; Next: {sched.next_run_at ?? 'n/a'}
                  </div>
                </div>
                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    onClick={() => void api.triggerBackupSchedule(sched.id).then(loadData)}
                    className="rounded bg-emerald-700 px-2.5 py-1 text-white hover:bg-emerald-600"
                  >
                    Trigger Now
                  </button>
                  {sched.last_status === 'running' && (
                    <button
                      type="button"
                      onClick={() => void api.cancelBackupSchedule(sched.id).then(loadData)}
                      className="rounded bg-amber-700 px-2.5 py-1 text-white hover:bg-amber-600"
                    >
                      Cancel
                    </button>
                  )}
                  <button
                    type="button"
                    onClick={() => void api.deleteBackupSchedule(sched.id).then(loadData)}
                    className="rounded border border-red-800 px-2.5 py-1 text-red-300 hover:bg-red-950"
                  >
                    Delete
                  </button>
                </div>
              </div>
            ))}
          </div>
        )}
      </section>

      <BackupModal
        isOpen={isBackupModalOpen}
        sites={sites}
        databases={databases}
        onClose={() => setIsBackupModalOpen(false)}
        onCreate={handleCreateBackup}
      />

      <RestoreWizard
        backup={selectedBackupForRestore}
        sites={sites}
        databases={databases}
        onClose={() => setSelectedBackupForRestore(null)}
        onConfirmRestore={handleConfirmRestore}
      />

      {/* Sprint 26: Multi-Destination Restic Backups & Restore Confidence */}
      <section className="mt-8 space-y-4 rounded-xl border border-gray-800 bg-gray-900/60 p-5">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h2 className="text-lg font-semibold text-white">Multi-Destination Restic & Confidence</h2>
            <p className="text-xs text-gray-400">
              Encrypted Restic targets (SFTP, FTPS, Backblaze B2, GCS, S3) and cross-domain restore verification.
            </p>
          </div>
          {confidence && (
            <div className="rounded-lg border border-emerald-700/60 bg-emerald-950/40 px-3 py-1.5 text-xs text-emerald-300">
              Restore Confidence: <strong>{confidence.confidence_percent.toFixed(0)}%</strong> ({confidence.verified_snapshots}/{confidence.total_snapshots} verified)
            </div>
          )}
        </div>

        {s26Notice && (
          <div className="rounded border border-emerald-800 bg-emerald-950/40 px-3 py-2 text-xs text-emerald-300">
            {s26Notice}
          </div>
        )}

        <form
          onSubmit={async (e) => {
            e.preventDefault();
            setError(null);
            setS26Notice(null);
            try {
              await api.createBackupDestination({
                name: destName.trim(),
                kind: destKind,
                endpoint: destEndpoint.trim(),
                bucket_or_path: destPath.trim(),
                restic_enabled: true,
                restic_password: destResticPass,
              });
              setDestName('');
              setDestEndpoint('');
              setDestPath('');
              setDestResticPass('');
              setS26Notice('Encrypted backup destination added.');
              await loadData();
            } catch (err) {
              setError(err instanceof Error ? err.message : 'Failed to create destination.');
            }
          }}
          className="grid grid-cols-1 gap-2 sm:grid-cols-6"
        >
          <input
            type="text"
            required
            placeholder="Offsite SFTP"
            value={destName}
            onChange={(e) => setDestName(e.target.value)}
            className="rounded border border-gray-700 bg-gray-950 px-2.5 py-1.5 text-xs text-white"
          />
          <select
            value={destKind}
            onChange={(e) => setDestKind(e.target.value as BackupDestinationKind)}
            className="rounded border border-gray-700 bg-gray-950 px-2.5 py-1.5 text-xs text-white"
          >
            <option value="sftp">SFTP</option>
            <option value="ftps">FTPS</option>
            <option value="b2">Backblaze B2</option>
            <option value="gcs">Google Cloud Storage</option>
            <option value="s3">S3 Compatible</option>
            <option value="local">Local</option>
          </select>
          <input
            type="text"
            required
            placeholder="sftp://backup.example.com:22"
            value={destEndpoint}
            onChange={(e) => setDestEndpoint(e.target.value)}
            className="rounded border border-gray-700 bg-gray-950 px-2.5 py-1.5 text-xs text-white"
          />
          <input
            type="text"
            required
            placeholder="/srv/restic"
            value={destPath}
            onChange={(e) => setDestPath(e.target.value)}
            className="rounded border border-gray-700 bg-gray-950 px-2.5 py-1.5 text-xs text-white"
          />
          <input
            type="password"
            required
            minLength={8}
            placeholder="Restic key (8+ chars)"
            value={destResticPass}
            onChange={(e) => setDestResticPass(e.target.value)}
            className="rounded border border-gray-700 bg-gray-950 px-2.5 py-1.5 text-xs text-white"
          />
          <button
            type="submit"
            className="rounded bg-blue-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-blue-500"
          >
            Add Destination
          </button>
        </form>

        {destinations.length > 0 && (
          <div className="space-y-1.5 text-xs">
            {destinations.map((d) => (
              <div key={d.id} className="flex flex-wrap items-center justify-between gap-2 rounded border border-gray-800 bg-gray-950/60 px-3 py-2">
                <div>
                  <span className="font-medium text-white">{d.name}</span>{' '}
                  <span className="uppercase text-gray-400">({d.kind})</span>{' '}
                  <span className="text-gray-400">· {d.endpoint} · {d.last_status}</span>
                </div>
                <div className="flex gap-2">
                  <button
                    type="button"
                    onClick={() =>
                      void api.verifyBackupDestination(d.id).then(() => {
                        setS26Notice(`Verified destination ${d.name}.`);
                        return loadData();
                      })
                    }
                    className="rounded bg-gray-800 px-2 py-1 text-gray-200 hover:bg-gray-700"
                  >
                    Verify Target
                  </button>
                  <button
                    type="button"
                    onClick={() => void api.deleteBackupDestination(d.id).then(loadData)}
                    className="rounded border border-red-800 px-2 py-1 text-red-300 hover:bg-red-950"
                  >
                    Remove
                  </button>
                </div>
              </div>
            ))}
          </div>
        )}

        {destinations.length > 0 && (
          <form
            onSubmit={async (e) => {
              e.preventDefault();
              setError(null);
              setS26Notice(null);
              try {
                await api.createResticSnapshot({
                  destination_id: snapDestId || destinations[0].id,
                  snapshot_tag: snapTag.trim(),
                  pre_update: snapPreUpdate,
                });
                setSnapTag('');
                setS26Notice('Encrypted Restic snapshot created.');
                await loadData();
              } catch (err) {
                setError(err instanceof Error ? err.message : 'Failed to create snapshot.');
              }
            }}
            className="flex flex-wrap items-center gap-2 pt-2 border-t border-gray-800"
          >
            <select
              value={snapDestId || destinations[0]?.id || ''}
              onChange={(e) => setSnapDestId(e.target.value)}
              className="rounded border border-gray-700 bg-gray-950 px-2.5 py-1.5 text-xs text-white"
            >
              {destinations.map((d) => (
                <option key={d.id} value={d.id}>
                  {d.name}
                </option>
              ))}
            </select>
            <input
              type="text"
              required
              placeholder="Snapshot tag (e.g. pre-update-v2)"
              value={snapTag}
              onChange={(e) => setSnapTag(e.target.value)}
              className="rounded border border-gray-700 bg-gray-950 px-2.5 py-1.5 text-xs text-white"
            />
            <label className="inline-flex items-center gap-1.5 text-xs text-gray-300">
              <input
                type="checkbox"
                checked={snapPreUpdate}
                onChange={(e) => setSnapPreUpdate(e.target.checked)}
              />
              Pre-update
            </label>
            <button
              type="submit"
              className="rounded bg-indigo-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-indigo-500"
            >
              Create Snapshot
            </button>
          </form>
        )}

        {snapshots.length > 0 && (
          <div className="space-y-2 text-xs">
            <div className="flex items-center gap-2">
              <input
                type="text"
                placeholder="Cross-domain target (e.g. staging.example.com)"
                value={restoreDomain}
                onChange={(e) => setRestoreDomain(e.target.value)}
                className="w-72 rounded border border-gray-700 bg-gray-950 px-2.5 py-1 text-xs text-white"
              />
            </div>
            {snapshots.map((s) => (
              <div key={s.id} className="flex flex-wrap items-center justify-between gap-2 rounded border border-gray-800 bg-gray-950/60 px-3 py-2">
                <div>
                  <span className="font-medium text-white">{s.snapshot_tag}</span>{' '}
                  <span className="text-gray-400">
                    · {s.encrypted ? 'Restic Encrypted' : 'Plain'} · {s.status} · {s.checksum_sha256.slice(0, 12)}…
                  </span>
                </div>
                <div className="flex gap-2">
                  <button
                    type="button"
                    onClick={() =>
                      void api.verifyResticSnapshot(s.id).then(() => {
                        setS26Notice(`Checksum verified for ${s.snapshot_tag}.`);
                        return loadData();
                      })
                    }
                    className="rounded bg-gray-800 px-2 py-1 text-gray-200 hover:bg-gray-700"
                  >
                    Verify Checksum
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      const target = restoreDomain.trim() || 'staging.example.com';
                      void api.restoreResticSnapshotCrossDomain(s.id, target).then(() => {
                        setS26Notice(`Cross-domain restore verified to ${target} (source untouched).`);
                        return loadData();
                      });
                    }}
                    className="rounded bg-emerald-700 px-2 py-1 text-white hover:bg-emerald-600"
                  >
                    Cross-Domain Restore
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

export default BackupsView;

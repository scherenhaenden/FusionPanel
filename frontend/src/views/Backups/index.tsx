import React, { useCallback, useEffect, useState } from 'react';
import { api, BackupScheduleRecord, DatabaseRecord, WebsiteRecord } from '../../api';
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

  const loadData = useCallback(async () => {
    try {
      const [backupList, scheduleList, siteList, dbList] = await Promise.all([
        api.getBackups(),
        api.listBackupSchedules().catch(() => [] as BackupScheduleRecord[]),
        api.getSites().catch(() => [] as WebsiteRecord[]),
        api.getDatabases().catch(() => [] as DatabaseRecord[]),
      ]);
      setBackups(Array.isArray(backupList) ? backupList : []);
      setSchedules(Array.isArray(scheduleList) ? scheduleList : []);
      setSites(Array.isArray(siteList) ? siteList : []);
      setDatabases(Array.isArray(dbList) ? dbList : []);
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
    </div>
  );
};

export default BackupsView;

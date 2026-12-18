<script lang="ts">
  import { onMount } from 'svelte';
  import { locale, t } from '$lib/localization';
  import {
    api,
    type BackupRecord,
    type BackupScheduleRecord,
    type CreateBackupRequest,
    type DatabaseRecord,
    type RestoreBackupRequest,
    type WebsiteRecord,
  } from '$lib/api';
  import type {
    BackupConfidenceSummary,
    BackupDestinationKind,
    BackupDestinationRecord,
    ResticSnapshotRecord,
  } from '$lib/types/backups';
  import ArchiveList from './ArchiveList.svelte';
  import BackupModal from './BackupModal.svelte';
  import RestoreWizard from './RestoreWizard.svelte';

  let backups = $state<BackupRecord[]>([]);
  let schedules = $state<BackupScheduleRecord[]>([]);
  let sites = $state<WebsiteRecord[]>([]);
  let databases = $state<DatabaseRecord[]>([]);
  let loading = $state(true);
  let error = $state<string | null>(null);
  let isBackupModalOpen = $state(false);
  let selectedBackupForRestore = $state<BackupRecord | null>(null);

  let schedName = $state('');
  let schedCron = $state('0 2 * * *');
  let schedTz = $state('UTC');
  let schedRetention = $state(7);
  let schedSub = $state(false);

  // Sprint 26: Multi-destination Restic & Restore Confidence
  let destinations = $state<BackupDestinationRecord[]>([]);
  let snapshots = $state<ResticSnapshotRecord[]>([]);
  let confidence = $state<BackupConfidenceSummary | null>(null);
  let destName = $state('');
  let destKind = $state<BackupDestinationKind>('sftp');
  let destEndpoint = $state('');
  let destPath = $state('');
  let destResticPass = $state('');
  let snapDestId = $state('');
  let snapTag = $state('');
  let snapPreUpdate = $state(false);
  let restoreDomain = $state('');
  let s26Notice = $state<string | null>(null);

  async function loadData() {
    try {
      const [backupList, scheduleList, siteList, dbList, destList, snapList, confSummary] =
        await Promise.all([
          api.getBackups(),
          api.listBackupSchedules().catch(() => [] as BackupScheduleRecord[]),
          api.getSites().catch(() => [] as WebsiteRecord[]),
          api.getDatabases().catch(() => [] as DatabaseRecord[]),
          api.listBackupDestinations().catch(() => [] as BackupDestinationRecord[]),
          api.listResticSnapshots().catch(() => [] as ResticSnapshotRecord[]),
          api.getBackupConfidence().catch(() => null),
        ]);
      backups = Array.isArray(backupList) ? backupList : [];
      schedules = Array.isArray(scheduleList) ? scheduleList : [];
      sites = Array.isArray(siteList) ? siteList : [];
      databases = Array.isArray(dbList) ? dbList : [];
      const safeDests = Array.isArray(destList) ? destList : [];
      destinations = safeDests;
      if (!snapDestId && safeDests.length > 0) {
        snapDestId = safeDests[0].id;
      }
      snapshots = Array.isArray(snapList) ? snapList : [];
      confidence = confSummary;
      error = null;
    } catch (err) {
      error = err instanceof Error ? err.message : 'Failed to load backups.';
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    void loadData();
  });

  let hasPendingOperation = $derived(
    backups.some((backup) => backup.state === 'creating' || backup.state === 'restoring'),
  );

  $effect(() => {
    if (!hasPendingOperation) return;
    const timer = window.setInterval(() => {
      void api
        .getBackups()
        .then((next) => {
          backups = Array.isArray(next) ? next : [];
        })
        .catch(() => undefined);
    }, 2000);
    return () => window.clearInterval(timer);
  });

  async function handleCreateBackup(request: CreateBackupRequest) {
    const response = await api.createBackup(request);
    backups = [response.backup, ...backups.filter((item) => item.id !== response.backup.id)];
    await loadData();
  }

  async function handleConfirmRestore(backupId: string, request: RestoreBackupRequest) {
    const response = await api.restoreBackup(backupId, request);
    backups = backups.map((item) =>
      item.id === response.backup.id ? { ...item, ...response.backup } : item,
    );
    await loadData();
  }

  async function handleCreateSchedule(e: SubmitEvent) {
    e.preventDefault();
    schedSub = true;
    error = null;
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
      schedName = '';
      await loadData();
    } catch (err) {
      error = err instanceof Error ? err.message : 'Failed to create backup schedule.';
    } finally {
      schedSub = false;
    }
  }

  async function handleCreateDestination(e: SubmitEvent) {
    e.preventDefault();
    error = null;
    s26Notice = null;
    try {
      await api.createBackupDestination({
        name: destName.trim(),
        kind: destKind,
        endpoint: destEndpoint.trim(),
        bucket_or_path: destPath.trim(),
        restic_enabled: true,
        restic_password: destResticPass,
      });
      destName = '';
      destEndpoint = '';
      destPath = '';
      destResticPass = '';
      s26Notice = 'Encrypted backup destination added.';
      await loadData();
    } catch (err) {
      error = err instanceof Error ? err.message : 'Failed to create destination.';
    }
  }

  async function handleCreateSnapshot(e: SubmitEvent) {
    e.preventDefault();
    error = null;
    s26Notice = null;
    try {
      await api.createResticSnapshot({
        destination_id: snapDestId || destinations[0].id,
        snapshot_tag: snapTag.trim(),
        pre_update: snapPreUpdate,
      });
      snapTag = '';
      s26Notice = 'Encrypted Restic snapshot created.';
      await loadData();
    } catch (err) {
      error = err instanceof Error ? err.message : 'Failed to create snapshot.';
    }
  }
</script>

<div class="space-y-6">
  <div class="flex justify-between items-center">
    <div>
      <h2 class="text-xl font-semibold text-white">Backups &amp; Snapshots</h2>
      <p class="text-sm text-slate-400">
        Create consistent site, database, or bundle snapshots to local or S3 storage and restore on demand.
      </p>
    </div>
    <button
      type="button"
      onclick={() => (isBackupModalOpen = true)}
      class="px-4 py-2 bg-sky-600 hover:bg-sky-500 text-white text-sm font-medium rounded-md transition-colors"
    >
      Backup Now
    </button>
  </div>

  {#if error}
    <div class="p-3 bg-red-950/60 border border-red-800 rounded text-sm text-red-300">
      {error}
    </div>
  {/if}

  <ArchiveList
    {backups}
    {sites}
    {databases}
    onRestoreClick={(backup) => (selectedBackupForRestore = backup)}
    {loading}
  />

  <section class="rounded-lg border border-slate-800 bg-slate-900/60 p-4 space-y-4">
    <div>
      <h3 class="text-base font-semibold text-white">Scheduled Backups &amp; Retention</h3>
      <p class="text-xs text-slate-400">
        Configure recurring schedules with timezone, bounded retention generations, and overlap protection.
      </p>
    </div>

    <form onsubmit={handleCreateSchedule} class="grid grid-cols-1 gap-2 md:grid-cols-5">
      <input
        aria-label="Schedule Name"
        placeholder="nightly-db"
        bind:value={schedName}
        required
        class="rounded border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-xs text-white"
      />
      <input
        aria-label="Cron Expression"
        placeholder="0 2 * * *"
        bind:value={schedCron}
        required
        class="rounded border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-xs font-mono text-white"
      />
      <input
        aria-label="Timezone"
        placeholder="UTC"
        bind:value={schedTz}
        required
        class="rounded border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-xs text-white"
      />
      <input
        aria-label="Retention Generations"
        type="number"
        min={1}
        max={90}
        bind:value={schedRetention}
        required
        class="rounded border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-xs text-white"
      />
      <button
        type="submit"
        disabled={schedSub}
        class="rounded bg-sky-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-sky-500 disabled:opacity-50"
      >
        {schedSub ? 'Saving...' : 'Create Schedule'}
      </button>
    </form>

    {#if schedules.length === 0}
      <div class="text-xs text-slate-500">No backup schedules configured yet.</div>
    {:else}
      <div class="space-y-2">
        {#each schedules as sched (sched.id)}
          <div
            class="flex flex-wrap items-center justify-between gap-2 rounded border border-slate-800 bg-slate-950/60 p-3 text-xs"
          >
            <div>
              <span class="font-semibold text-white">{sched.name}</span>{' '}
              <span class="font-mono text-slate-400">({sched.cron_expr} {sched.timezone})</span>{' '}
              <span class="rounded bg-slate-800 px-1.5 py-0.5 text-slate-200">
                keep {sched.retention_count}
              </span>{' '}
              <span class="rounded bg-slate-800 px-1.5 py-0.5 text-slate-200">
                {sched.last_status}
              </span>
              <div class="mt-1 text-[11px] text-slate-400">
                Last: {sched.last_run_at ?? 'never'} &middot; Next: {sched.next_run_at ?? 'n/a'}
              </div>
            </div>
            <div class="flex items-center gap-2">
              <button
                type="button"
                onclick={() => void api.triggerBackupSchedule(sched.id).then(loadData)}
                class="rounded bg-emerald-700 px-2.5 py-1 text-white hover:bg-emerald-600"
              >
                Trigger Now
              </button>
              {#if sched.last_status === 'running'}
                <button
                  type="button"
                  onclick={() => void api.cancelBackupSchedule(sched.id).then(loadData)}
                  class="rounded bg-amber-700 px-2.5 py-1 text-white hover:bg-amber-600"
                >{t('Cancel', $locale)}</button>
              {/if}
              <button
                type="button"
                onclick={() => void api.deleteBackupSchedule(sched.id).then(loadData)}
                class="rounded border border-red-800 px-2.5 py-1 text-red-300 hover:bg-red-950"
              >{t('Delete', $locale)}</button>
            </div>
          </div>
        {/each}
      </div>
    {/if}
  </section>

  <BackupModal
    isOpen={isBackupModalOpen}
    {sites}
    {databases}
    onClose={() => (isBackupModalOpen = false)}
    onCreate={handleCreateBackup}
  />

  <RestoreWizard
    backup={selectedBackupForRestore}
    {sites}
    {databases}
    onClose={() => (selectedBackupForRestore = null)}
    onConfirmRestore={handleConfirmRestore}
  />

  <!-- Sprint 26: Multi-Destination Restic Backups & Restore Confidence -->
  <section class="mt-8 space-y-4 rounded-xl border border-gray-800 bg-gray-900/60 p-5">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div>
        <h2 class="text-lg font-semibold text-white">Multi-Destination Restic &amp; Confidence</h2>
        <p class="text-xs text-gray-400">
          Encrypted Restic targets (SFTP, FTPS, Backblaze B2, GCS, S3) and cross-domain restore verification.
        </p>
      </div>
      {#if confidence}
        <div class="rounded-lg border border-emerald-700/60 bg-emerald-950/40 px-3 py-1.5 text-xs text-emerald-300">
          Restore Confidence: <strong>{confidence.confidence_percent.toFixed(0)}%</strong> ({confidence.verified_snapshots}/{confidence.total_snapshots} verified)
        </div>
      {/if}
    </div>

    {#if s26Notice}
      <div class="rounded border border-emerald-800 bg-emerald-950/40 px-3 py-2 text-xs text-emerald-300">
        {s26Notice}
      </div>
    {/if}

    <form onsubmit={handleCreateDestination} class="grid grid-cols-1 gap-2 sm:grid-cols-6">
      <input
        type="text"
        required
        placeholder="Offsite SFTP"
        bind:value={destName}
        class="rounded border border-gray-700 bg-gray-950 px-2.5 py-1.5 text-xs text-white"
      />
      <select
        bind:value={destKind}
        class="rounded border border-gray-700 bg-gray-950 px-2.5 py-1.5 text-xs text-white"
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
        bind:value={destEndpoint}
        class="rounded border border-gray-700 bg-gray-950 px-2.5 py-1.5 text-xs text-white"
      />
      <input
        type="text"
        required
        placeholder="/srv/restic"
        bind:value={destPath}
        class="rounded border border-gray-700 bg-gray-950 px-2.5 py-1.5 text-xs text-white"
      />
      <input
        type="password"
        required
        minlength={8}
        placeholder="Restic key (8+ chars)"
        bind:value={destResticPass}
        class="rounded border border-gray-700 bg-gray-950 px-2.5 py-1.5 text-xs text-white"
      />
      <button
        type="submit"
        class="rounded brand-button px-3 py-1.5 text-xs font-medium text-white hover:bg-blue-500"
      >
        Add Destination
      </button>
    </form>

    {#if destinations.length > 0}
      <div class="space-y-1.5 text-xs">
        {#each destinations as d (d.id)}
          <div class="flex flex-wrap items-center justify-between gap-2 rounded border border-gray-800 bg-gray-950/60 px-3 py-2">
            <div>
              <span class="font-medium text-white">{d.name}</span>{' '}
              <span class="uppercase text-gray-400">({d.kind})</span>{' '}
              <span class="text-gray-400">· {d.endpoint} · {d.last_status}</span>
            </div>
            <div class="flex gap-2">
              <button
                type="button"
                onclick={() =>
                  void api.verifyBackupDestination(d.id).then(() => {
                    s26Notice = `Verified destination ${d.name}.`;
                    return loadData();
                  })
                }
                class="rounded bg-gray-800 px-2 py-1 text-gray-200 hover:bg-gray-700"
              >
                Verify Target
              </button>
              <button
                type="button"
                onclick={() => void api.deleteBackupDestination(d.id).then(loadData)}
                class="rounded border border-red-800 px-2 py-1 text-red-300 hover:bg-red-950"
              >{t('Remove', $locale)}</button>
            </div>
          </div>
        {/each}
      </div>

      <form onsubmit={handleCreateSnapshot} class="flex flex-wrap items-center gap-2 pt-2 border-t border-gray-800">
        <select
          bind:value={snapDestId}
          class="rounded border border-gray-700 bg-gray-950 px-2.5 py-1.5 text-xs text-white"
        >
          {#each destinations as d (d.id)}
            <option value={d.id}>
              {d.name}
            </option>
          {/each}
        </select>
        <input
          type="text"
          required
          placeholder="Snapshot tag (e.g. pre-update-v2)"
          bind:value={snapTag}
          class="rounded border border-gray-700 bg-gray-950 px-2.5 py-1.5 text-xs text-white"
        />
        <label class="inline-flex items-center gap-1.5 text-xs text-gray-300">
          <input
            type="checkbox"
            bind:checked={snapPreUpdate}
          />
          Pre-update
        </label>
        <button
          type="submit"
          class="rounded bg-indigo-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-indigo-500"
        >
          Create Snapshot
        </button>
      </form>
    {/if}

    {#if snapshots.length > 0}
      <div class="space-y-2 text-xs">
        <div class="flex items-center gap-2">
          <input
            type="text"
            placeholder="Cross-domain target (e.g. staging.example.com)"
            bind:value={restoreDomain}
            class="w-72 rounded border border-gray-700 bg-gray-950 px-2.5 py-1 text-xs text-white"
          />
        </div>
        {#each snapshots as s (s.id)}
          <div class="flex flex-wrap items-center justify-between gap-2 rounded border border-gray-800 bg-gray-950/60 px-3 py-2">
            <div>
              <span class="font-medium text-white">{s.snapshot_tag}</span>{' '}
              <span class="text-gray-400">
                · {s.encrypted ? 'Restic Encrypted' : 'Plain'} · {s.status} · {s.checksum_sha256.slice(0, 12)}…
              </span>
            </div>
            <div class="flex gap-2">
              <button
                type="button"
                onclick={() =>
                  void api.verifyResticSnapshot(s.id).then(() => {
                    s26Notice = `Checksum verified for ${s.snapshot_tag}.`;
                    return loadData();
                  })
                }
                class="rounded bg-gray-800 px-2 py-1 text-gray-200 hover:bg-gray-700"
              >
                Verify Checksum
              </button>
              <button
                type="button"
                onclick={() => {
                  const target = restoreDomain.trim() || 'staging.example.com';
                  void api.restoreResticSnapshotCrossDomain(s.id, target).then(() => {
                    s26Notice = `Cross-domain restore verified to ${target} (source untouched).`;
                    return loadData();
                  });
                }}
                class="rounded bg-emerald-700 px-2 py-1 text-white hover:bg-emerald-600"
              >
                Cross-Domain Restore
              </button>
            </div>
          </div>
        {/each}
      </div>
    {/if}
  </section>
</div>

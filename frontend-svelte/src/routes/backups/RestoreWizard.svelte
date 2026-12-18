<script lang="ts">
  import { locale, t } from '$lib/localization';
  import type {
    BackupRecord,
    DatabaseRecord,
    RestoreBackupRequest,
    WebsiteRecord,
  } from '$lib/api';

  interface Props {
    backup: BackupRecord | null;
    sites: WebsiteRecord[];
    databases: DatabaseRecord[];
    onClose: () => void;
    onConfirmRestore: (backupId: string, request: RestoreBackupRequest) => Promise<void>;
  }

  let { backup, sites, databases, onClose, onConfirmRestore }: Props = $props();

  let confirmText = $state('');
  let endpoint = $state('');
  let bucket = $state('');
  let region = $state('us-east-1');
  let accessKey = $state('');
  let secretKey = $state('');
  let prefix = $state('');
  let targetDatabaseName = $state('');
  let targetDocumentRoot = $state('');
  let isRestoring = $state(false);
  let error = $state<string | null>(null);

  $effect(() => {
    const current = backup;
    confirmText = '';
    secretKey = '';
    targetDatabaseName = '';
    targetDocumentRoot = '';
    error = null;
    if (current?.destination_kind === 's3') {
      if (
        current.destination_summary.startsWith('http://') ||
        current.destination_summary.startsWith('https://')
      ) {
        try {
          const parsed = new URL(current.destination_summary);
          endpoint = parsed.origin;
          const [parsedBucket, ...rest] = parsed.pathname
            .replace(/^\/+/, '')
            .split('/')
            .filter(Boolean);
          if (parsedBucket) bucket = parsedBucket;
          if (rest.length > 0) prefix = rest.join('/');
        } catch {
          // Ignore malformed URL summary and let user enter S3 fields manually
        }
      } else {
        const stripped = current.destination_summary.replace(/^s3:\/\//, '');
        const [parsedBucket, ...rest] = stripped.split('/');
        if (parsedBucket) bucket = parsedBucket;
        if (rest.length > 0) prefix = rest.join('/');
      }
    }
  });

  let isS3 = $derived(backup?.destination_kind === 's3');
  let s3Valid = $derived(
    !isS3 ||
      Boolean(
        endpoint.trim() && bucket.trim() && region.trim() && accessKey.trim() && secretKey.trim(),
      ),
  );

  function formatTarget(
    bkp: BackupRecord,
    siteList: WebsiteRecord[],
    dbList: DatabaseRecord[],
  ): string {
    const { target } = bkp;
    if (target.kind === 'site') {
      const site = siteList.find((s) => s.id === target.site_id);
      return `site ${site ? site.domain : target.site_id}`;
    }
    if (target.kind === 'database') {
      const db = dbList.find((d) => d.id === target.database_id);
      return `database ${db ? db.name : target.database_id}`;
    }
    const site = siteList.find((s) => s.id === target.site_id);
    const db = dbList.find((d) => d.id === target.database_id);
    return `bundle (${site ? site.domain : target.site_id} + ${db ? db.name : target.database_id})`;
  }

  function handleClose() {
    secretKey = '';
    confirmText = '';
    error = null;
    onClose();
  }

  async function handleSubmit(e: SubmitEvent) {
    e.preventDefault();
    if (!backup || confirmText !== 'RESTORE' || !s3Valid) return;

    error = null;
    isRestoring = true;
    try {
      const payload: RestoreBackupRequest = {
        ...(isS3
          ? {
              destination: {
                kind: 's3',
                endpoint: endpoint.trim(),
                bucket: bucket.trim(),
                region: region.trim(),
                access_key: accessKey.trim(),
                secret_key: secretKey,
                ...(prefix.trim() ? { prefix: prefix.trim() } : {}),
              },
            }
          : {}),
        ...(targetDatabaseName.trim()
          ? { target_database_name: targetDatabaseName.trim() }
          : {}),
        ...(targetDocumentRoot.trim()
          ? { target_document_root: targetDocumentRoot.trim() }
          : {}),
      };
      await onConfirmRestore(backup.id, payload);
      secretKey = '';
      confirmText = '';
      onClose();
    } catch (err) {
      error = err instanceof Error ? err.message : 'Failed to start restore.';
    } finally {
      isRestoring = false;
    }
  }
</script>

{#if backup}
  <div
    class="fixed inset-0 z-50 flex items-center justify-center bg-black/70 backdrop-blur-sm p-4"
    role="dialog"
    aria-modal="true"
    aria-labelledby="restore-wizard-title"
  >
    <div class="bg-slate-900 border border-slate-800 rounded-lg max-w-lg w-full p-6 shadow-xl max-h-[90vh] overflow-y-auto">
      <div class="flex justify-between items-center mb-4">
        <h3 id="restore-wizard-title" class="text-lg font-medium text-amber-400">
          Restore Backup Archive
        </h3>
        <button
          type="button"
          onclick={handleClose}
          class="text-slate-400 hover:text-slate-200"
          aria-label="Close modal"
        >
          ✕
        </button>
      </div>

      <form onsubmit={handleSubmit} class="space-y-4">
        <div class="p-3 bg-amber-950/30 border border-amber-900/50 rounded text-sm text-amber-200/90 space-y-1">
          <p>
            <strong>Warning:</strong> Restoring{' '}
            <span class="font-mono text-amber-100">{backup.archive_key}</span> will overwrite
            the live {formatTarget(backup, sites, databases)} after SHA-256 verification.
          </p>
          <p class="text-xs text-slate-300 font-mono">
            Destination: {backup.destination_summary}
          </p>
          {#if backup.manifest_sha256}
            <p class="text-xs text-slate-300 font-mono truncate">
              Manifest SHA-256: {backup.manifest_sha256}
            </p>
          {/if}
        </div>

        {#if isS3}
          <div class="space-y-3 border border-slate-800 rounded p-3 bg-slate-950/50">
            <p class="text-xs text-slate-300">
              Enter S3 credentials to download and verify this archive:
            </p>
            <div>
              <label for="restore-s3-endpoint" class="block text-xs font-medium text-slate-300 mb-1">
                S3 Endpoint
              </label>
              <input
                id="restore-s3-endpoint"
                type="text"
                bind:value={endpoint}
                placeholder="http://minio:9000"
                class="w-full px-3 py-2 bg-slate-950 border border-slate-800 rounded text-slate-200 text-sm font-mono"
              />
            </div>
            <div class="grid grid-cols-2 gap-3">
              <div>
                <label for="restore-s3-bucket" class="block text-xs font-medium text-slate-300 mb-1">
                  Bucket
                </label>
                <input
                  id="restore-s3-bucket"
                  type="text"
                  bind:value={bucket}
                  class="w-full px-3 py-2 bg-slate-950 border border-slate-800 rounded text-slate-200 text-sm font-mono"
                />
              </div>
              <div>
                <label for="restore-s3-region" class="block text-xs font-medium text-slate-300 mb-1">
                  Region
                </label>
                <input
                  id="restore-s3-region"
                  type="text"
                  bind:value={region}
                  class="w-full px-3 py-2 bg-slate-950 border border-slate-800 rounded text-slate-200 text-sm font-mono"
                />
              </div>
            </div>
            <div class="grid grid-cols-2 gap-3">
              <div>
                <label for="restore-s3-access-key" class="block text-xs font-medium text-slate-300 mb-1">
                  Access Key
                </label>
                <input
                  id="restore-s3-access-key"
                  type="text"
                  bind:value={accessKey}
                  class="w-full px-3 py-2 bg-slate-950 border border-slate-800 rounded text-slate-200 text-sm font-mono"
                />
              </div>
              <div>
                <label for="restore-s3-secret-key" class="block text-xs font-medium text-slate-300 mb-1">
                  Secret Key
                </label>
                <input
                  id="restore-s3-secret-key"
                  type="password"
                  bind:value={secretKey}
                  class="w-full px-3 py-2 bg-slate-950 border border-slate-800 rounded text-slate-200 text-sm font-mono"
                />
              </div>
            </div>
            <div>
              <label for="restore-s3-prefix" class="block text-xs font-medium text-slate-300 mb-1">
                Prefix (optional)
              </label>
              <input
                id="restore-s3-prefix"
                type="text"
                bind:value={prefix}
                class="w-full px-3 py-2 bg-slate-950 border border-slate-800 rounded text-slate-200 text-sm font-mono"
              />
            </div>
          </div>
        {/if}

        <div class="space-y-3 rounded border border-slate-800 bg-slate-950/50 p-3">
          <div class="text-xs font-medium text-slate-300">
            Independent Restore Target (optional — leaves original source untouched)
          </div>
          {#if backup.target.kind === 'database' || backup.target.kind === 'bundle'}
            <div>
              <label for="restore-target-db" class="block text-xs text-slate-400 mb-1">
                Independent Database Name
              </label>
              <input
                id="restore-target-db"
                type="text"
                bind:value={targetDatabaseName}
                placeholder="e.g. appdb_restored"
                class="w-full px-3 py-1.5 bg-slate-950 border border-slate-800 rounded text-slate-200 text-xs font-mono"
              />
            </div>
          {/if}
          {#if backup.target.kind === 'site' || backup.target.kind === 'bundle'}
            <div>
              <label for="restore-target-root" class="block text-xs text-slate-400 mb-1">
                Independent Document Root
              </label>
              <input
                id="restore-target-root"
                type="text"
                bind:value={targetDocumentRoot}
                placeholder="e.g. /srv/fusionpanel/sites/restored.local"
                class="w-full px-3 py-1.5 bg-slate-950 border border-slate-800 rounded text-slate-200 text-xs font-mono"
              />
            </div>
          {/if}
        </div>

        <div>
          <label for="restore-confirm-input" class="block text-sm font-medium text-slate-300 mb-2">
            Type <span class="font-mono text-white bg-slate-800 px-1.5 py-0.5 rounded">RESTORE</span> to confirm
          </label>
          <input
            id="restore-confirm-input"
            type="text"
            bind:value={confirmText}
            placeholder="RESTORE"
            class="w-full px-3 py-2 bg-slate-950 border border-slate-800 rounded text-slate-200 text-sm focus:outline-none focus:border-amber-500 font-mono"
          />
        </div>

        {#if error}
          <div class="p-3 bg-red-950/60 border border-red-800 rounded text-xs text-red-300">
            {error}
          </div>
        {/if}

        <div class="flex justify-end gap-3 pt-4 border-t border-slate-800">
          <button
            type="button"
            onclick={handleClose}
            class="px-4 py-2 text-sm text-slate-400 hover:text-slate-200"
          >{t('Cancel', $locale)}</button>
          <button
            type="submit"
            disabled={confirmText !== 'RESTORE' || !s3Valid || isRestoring}
            class="px-4 py-2 bg-amber-600 hover:bg-amber-500 disabled:opacity-50 disabled:cursor-not-allowed text-white text-sm font-medium rounded"
          >
            {isRestoring ? 'Restoring...' : 'Confirm Restore'}
          </button>
        </div>
      </form>
    </div>
  </div>
{/if}

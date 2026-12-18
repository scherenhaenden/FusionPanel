<script lang="ts">
  import { locale, t } from '$lib/localization';
  import type {
    BackupDestinationKind,
    BackupTargetKind,
    BackupTargetRequest,
    CreateBackupRequest,
    DatabaseRecord,
    WebsiteRecord,
  } from '$lib/api';

  interface Props {
    isOpen: boolean;
    sites: WebsiteRecord[];
    databases: DatabaseRecord[];
    onClose: () => void;
    onCreate: (request: CreateBackupRequest) => Promise<void>;
  }

  const DEFAULT_LOCAL_BASE_DIR = '/var/backups/fusionpanel';

  let { isOpen, sites, databases, onClose, onCreate }: Props = $props();

  let targetKind = $state<BackupTargetKind>('site');
  let siteId = $state('');
  let databaseId = $state('');
  let destinationKind = $state<BackupDestinationKind>('local');
  let baseDir = $state(DEFAULT_LOCAL_BASE_DIR);
  let endpoint = $state('');
  let bucket = $state('');
  let region = $state('us-east-1');
  let accessKey = $state('');
  let secretKey = $state('');
  let prefix = $state('');
  let isSubmitting = $state(false);
  let error = $state<string | null>(null);

  $effect(() => {
    if (!isOpen) return;
    if (!siteId && sites.length > 0) {
      siteId = sites[0].id;
    }
    if (!databaseId && databases.length > 0) {
      databaseId = databases[0].id;
    }
  });

  let needsSite = $derived(targetKind === 'site' || targetKind === 'bundle');
  let needsDatabase = $derived(targetKind === 'database' || targetKind === 'bundle');

  function handleClose() {
    secretKey = '';
    error = null;
    onClose();
  }

  function buildTarget(): BackupTargetRequest | null {
    if (targetKind === 'site') {
      return siteId ? { kind: 'site', site_id: siteId } : null;
    }
    if (targetKind === 'database') {
      return databaseId ? { kind: 'database', database_id: databaseId } : null;
    }
    if (siteId && databaseId) {
      return { kind: 'bundle', site_id: siteId, database_id: databaseId };
    }
    return null;
  }

  async function handleSubmit(e: SubmitEvent) {
    e.preventDefault();
    error = null;

    const target = buildTarget();
    if (!target) {
      error = 'Select the required site and/or database target.';
      return;
    }

    if (destinationKind === 'local' && !baseDir.trim()) {
      error = 'Local destination base directory is required.';
      return;
    }

    if (
      destinationKind === 's3' &&
      (!endpoint.trim() || !bucket.trim() || !region.trim() || !accessKey.trim() || !secretKey.trim())
    ) {
      error = 'All required S3 fields (endpoint, bucket, region, access key, secret key) must be filled.';
      return;
    }

    const request: CreateBackupRequest = {
      target,
      destination:
        destinationKind === 'local'
          ? { kind: 'local', base_dir: baseDir.trim() }
          : {
              kind: 's3',
              endpoint: endpoint.trim(),
              bucket: bucket.trim(),
              region: region.trim(),
              access_key: accessKey.trim(),
              secret_key: secretKey,
              ...(prefix.trim() ? { prefix: prefix.trim() } : {}),
            },
    };

    isSubmitting = true;
    try {
      await onCreate(request);
      secretKey = '';
      onClose();
    } catch (err) {
      error = err instanceof Error ? err.message : 'Failed to create backup.';
    } finally {
      isSubmitting = false;
    }
  }
</script>

{#if isOpen}
  <div
    class="fixed inset-0 z-50 flex items-center justify-center bg-black/70 backdrop-blur-sm p-4"
    role="dialog"
    aria-modal="true"
    aria-labelledby="backup-modal-title"
  >
    <div class="fp-modal-surface max-w-lg w-full max-h-[90vh] overflow-y-auto">
      <div class="flex justify-between items-center mb-4">
        <h3 id="backup-modal-title" class="text-lg font-medium text-gray-900 dark:text-zinc-100">
          Create Backup
        </h3>
        <button
          type="button"
          onclick={handleClose}
          class="text-gray-500 hover:text-gray-700 dark:text-zinc-400 dark:hover:text-zinc-200"
          aria-label="Close modal"
        >
          ✕
        </button>
      </div>

      <form onsubmit={handleSubmit} class="space-y-4">
        <div>
          <label for="backup-target-kind" class="block text-sm font-medium text-gray-700 dark:text-zinc-300 mb-1">
            Target Scope
          </label>
          <select
            id="backup-target-kind"
            bind:value={targetKind}
            class="fp-select"
          >
            <option value="site">Site (static document root)</option>
            <option value="database">Database (PostgreSQL / MariaDB dump)</option>
            <option value="bundle">Bundle (Site + Database)</option>
          </select>
        </div>

        {#if needsSite}
          <div>
            <label for="backup-site-select" class="block text-sm font-medium text-gray-700 dark:text-zinc-300 mb-1">
              Website
            </label>
            <select
              id="backup-site-select"
              bind:value={siteId}
              class="fp-select"
            >
              <option value="">Select a site...</option>
              {#each sites as site (site.id)}
                <option value={site.id}>
                  {site.domain} ({site.kind})
                </option>
              {/each}
            </select>
          </div>
        {/if}

        {#if needsDatabase}
          <div>
            <label for="backup-database-select" class="block text-sm font-medium text-gray-700 dark:text-zinc-300 mb-1">
              Database
            </label>
            <select
              id="backup-database-select"
              bind:value={databaseId}
              class="fp-select"
            >
              <option value="">Select a database...</option>
              {#each databases as db (db.id)}
                <option value={db.id}>
                  {db.name} ({db.engine})
                </option>
              {/each}
            </select>
          </div>
        {/if}

        <div>
          <label for="backup-destination-kind" class="block text-sm font-medium text-gray-700 dark:text-zinc-300 mb-1">
            Destination
          </label>
          <select
            id="backup-destination-kind"
            bind:value={destinationKind}
            class="fp-select"
          >
            <option value="local">Local Storage</option>
            <option value="s3">S3-Compatible Object Storage</option>
          </select>
        </div>

        {#if destinationKind === 'local'}
          <div>
            <label for="backup-local-base-dir" class="block text-sm font-medium text-gray-700 dark:text-zinc-300 mb-1">
              Base Directory
            </label>
            <input
              id="backup-local-base-dir"
              type="text"
              bind:value={baseDir}
              placeholder="/var/backups/fusionpanel"
              class="fp-input font-mono"
            />
          </div>
        {:else}
          <div class="space-y-3 border border-gray-200 dark:border-zinc-800 rounded-lg p-3 bg-gray-50 dark:bg-zinc-950/50">
            <div>
              <label for="backup-s3-endpoint" class="block text-xs font-medium text-gray-700 dark:text-zinc-300 mb-1">
                S3 Endpoint
              </label>
              <input
                id="backup-s3-endpoint"
                type="text"
                bind:value={endpoint}
                placeholder="http://minio:9000"
                class="fp-input font-mono"
              />
            </div>
            <div class="grid grid-cols-2 gap-3">
              <div>
                <label for="backup-s3-bucket" class="block text-xs font-medium text-gray-700 dark:text-zinc-300 mb-1">
                  Bucket
                </label>
                <input
                  id="backup-s3-bucket"
                  type="text"
                  bind:value={bucket}
                  placeholder="fusionpanel-backups"
                  class="fp-input font-mono"
                />
              </div>
              <div>
                <label for="backup-s3-region" class="block text-xs font-medium text-gray-700 dark:text-zinc-300 mb-1">
                  Region
                </label>
                <input
                  id="backup-s3-region"
                  type="text"
                  bind:value={region}
                  placeholder="us-east-1"
                  class="fp-input font-mono"
                />
              </div>
            </div>
            <div class="grid grid-cols-2 gap-3">
              <div>
                <label for="backup-s3-access-key" class="block text-xs font-medium text-gray-700 dark:text-zinc-300 mb-1">
                  Access Key
                </label>
                <input
                  id="backup-s3-access-key"
                  type="text"
                  bind:value={accessKey}
                  placeholder="minioadmin"
                  class="fp-input font-mono"
                />
              </div>
              <div>
                <label for="backup-s3-secret-key" class="block text-xs font-medium text-gray-700 dark:text-zinc-300 mb-1">
                  Secret Key
                </label>
                <input
                  id="backup-s3-secret-key"
                  type="password"
                  bind:value={secretKey}
                  placeholder="••••••••"
                  class="fp-input font-mono"
                />
              </div>
            </div>
            <div>
              <label for="backup-s3-prefix" class="block text-xs font-medium text-gray-700 dark:text-zinc-300 mb-1">
                Prefix (optional)
              </label>
              <input
                id="backup-s3-prefix"
                type="text"
                bind:value={prefix}
                placeholder="prod/daily"
                class="fp-input font-mono"
              />
            </div>
          </div>
        {/if}

        {#if error}
          <div class="p-3 bg-red-50 dark:bg-red-950/60 border border-red-300 dark:border-red-800 rounded-lg text-xs text-red-700 dark:text-red-300">
            {error}
          </div>
        {/if}

        <div class="flex justify-end gap-3 pt-4 border-t border-gray-200 dark:border-zinc-800">
          <button
            type="button"
            onclick={handleClose}
            class="fp-btn-secondary"
          >{t('Cancel', $locale)}</button>
          <button
            type="submit"
            disabled={isSubmitting}
            class="fp-btn-primary disabled:opacity-50"
          >
            {isSubmitting ? 'Starting Backup...' : 'Start Backup'}
          </button>
        </div>
      </form>
    </div>
  </div>
{/if}

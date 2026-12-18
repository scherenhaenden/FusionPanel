<script lang="ts">
  import { onMount } from 'svelte';
  import { locale, t } from '$lib/localization';
  import {
    api,
    createIdempotencyKey,
    type ApplyWebsiteTlsRequest,
    type CreateWebsiteRequest,
    type WebsiteRecord,
    type WebsiteTlsRecord,
  } from '$lib/api';
  import type { JobRecord } from '$lib/types';
  import CreateSiteModal from './CreateSiteModal.svelte';
  import SiteDetail from './SiteDetail.svelte';
  import SiteList from './SiteList.svelte';
  import KubernetesSitePanel from '$lib/components/KubernetesSitePanel.svelte';
  import Sprint32Panels from '$lib/components/Sprint32Panels.svelte';

  const POLL_INTERVAL_MS = 2500;

  type PendingOperation = {
    siteId: string;
    domain: string;
    action: 'create' | 'delete';
    job: JobRecord;
  };

  type PendingCreateRequest = {
    payloadSignature: string;
    idempotencyKey: string;
  };

  const messageFromError = (error: unknown, fallback: string): string => {
    const value = error as { response?: { data?: { error?: { message?: string } } }; message?: string };
    return value.response?.data?.error?.message || value.message || fallback;
  };

  const statusFromError = (error: unknown): number | undefined => {
    const value = error as { response?: { status?: number } };
    return value.response?.status;
  };

  const isUncertainMutationError = (error: unknown): boolean => {
    const status = statusFromError(error);
    return status === undefined || status === 408 || status === 425 || status === 429 || status >= 500;
  };

  const upsertSite = (list: WebsiteRecord[], site: WebsiteRecord): WebsiteRecord[] => {
    const exists = list.some((current) => current.id === site.id);
    return exists ? list.map((current) => (current.id === site.id ? site : current)) : [site, ...list];
  };

  let sites = $state<WebsiteRecord[]>([]);
  let isCreateModalOpen = $state(false);
  let isLoading = $state(true);
  let isCreating = $state(false);
  let loadError = $state<string | null>(null);
  let createError = $state<string | null>(null);
  let operationError = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let selectedSiteId = $state<string | null>(null);
  let selectedSiteTls = $state<WebsiteTlsRecord | null>(null);
  let isDetailLoading = $state(false);
  let isTlsLoading = $state(false);
  let isTlsSubmitting = $state(false);
  let detailError = $state<string | null>(null);
  let tlsError = $state<string | null>(null);
  let pendingOperations = $state<PendingOperation[]>([]);
  let deletingSiteIds = $state<string[]>([]);

  let pendingCreateRequest: PendingCreateRequest | null = null;
  const pendingDeleteKeys = new Map<string, string>();
  const pendingTlsApplyKeys = new Map<string, { signature: string; key: string }>();
  const pendingTlsDeleteKeys = new Map<string, string>();

  let selectedSite = $derived(
    selectedSiteId ? sites.find((site) => site.id === selectedSiteId) || null : null
  );
  let pendingSiteIds = $derived(
    Array.from(new Set([...pendingOperations.map((op) => op.siteId), ...deletingSiteIds]))
  );
  let sitesToPoll = $derived(
    sites.filter(
      (site) =>
        site.state === 'provisioning' ||
        site.state === 'deleting' ||
        pendingOperations.some((op) => op.siteId === site.id)
    )
  );
  let pollingSignature = $derived(
    sitesToPoll
      .map((site) => {
        const operation = pendingOperations.find((pending) => pending.siteId === site.id);
        return `${site.id}:${site.state}:${operation?.action || ''}:${operation?.job.id || ''}`;
      })
      .sort()
      .join('|')
  );

  async function loadSites() {
    loadError = null;
    isLoading = true;
    try {
      sites = await api.getSites();
    } catch (error) {
      loadError = messageFromError(error, 'Could not load websites.');
    } finally {
      isLoading = false;
    }
  }

  onMount(() => {
    void loadSites();
  });

  $effect(() => {
    const signature = pollingSignature;
    if (!signature) return;

    let current = true;
    let timer: ReturnType<typeof setTimeout> | undefined;

    const poll = async () => {
      const currentSitesToPoll = sitesToPoll;
      for (const site of currentSitesToPoll) {
        if (!current) return;
        const operation = pendingOperations.find((pending) => pending.siteId === site.id);

        try {
          const refreshedSite = await api.getSite(site.id);
          if (!current) return;

          let refreshedJob = operation?.job;
          if (operation) {
            try {
              refreshedJob = await api.getJob(operation.job.id);
              if (!current) return;
              pendingOperations = pendingOperations.map((pending) =>
                pending.siteId === operation.siteId
                  ? { ...pending, job: refreshedJob as JobRecord }
                  : pending
              );
            } catch (jobError) {
              if (current) {
                operationError = messageFromError(
                  jobError,
                  `Could not refresh job for ${site.domain}.`
                );
              }
            }
          }

          sites = upsertSite(sites, refreshedSite);

          if (
            operation?.action === 'create' &&
            (refreshedSite.state === 'active' || refreshedSite.state === 'failed')
          ) {
            pendingOperations = pendingOperations.filter((pending) => pending.siteId !== site.id);
            if (refreshedSite.state === 'active') {
              operationError = null;
              notice = `${refreshedSite.domain} is active.`;
            } else {
              notice = null;
              operationError =
                refreshedSite.last_error || `${refreshedSite.domain} provisioning failed.`;
            }
          } else if (
            operation?.action === 'delete' &&
            refreshedJob &&
            (refreshedJob.state === 'failed' || refreshedJob.state === 'cancelled') &&
            refreshedSite.state !== 'deleting'
          ) {
            pendingOperations = pendingOperations.filter((pending) => pending.siteId !== site.id);
            notice = null;
            operationError = refreshedJob.error_text || `${refreshedSite.domain} could not be deleted.`;
          }
        } catch (error) {
          if (!current) return;
          if (statusFromError(error) === 404) {
            sites = sites.filter((currentSite) => currentSite.id !== site.id);
            if (operation?.action === 'delete') {
              pendingOperations = pendingOperations.filter((pending) => pending.siteId !== site.id);
              operationError = null;
              notice = `${site.domain} was deleted and is no longer available.`;
            } else if (operation?.action === 'create') {
              pendingOperations = pendingOperations.filter((pending) => pending.siteId !== site.id);
              notice = null;
              operationError = `${site.domain} disappeared while it was being provisioned.`;
            } else {
              notice = `${site.domain} is no longer available; the list has been updated.`;
            }
            if (selectedSiteId === site.id) {
              selectedSiteId = null;
            }
          } else {
            operationError = messageFromError(error, `Could not refresh ${site.domain} state.`);
          }
        }
      }

      if (current) timer = setTimeout(() => void poll(), POLL_INTERVAL_MS);
    };

    timer = setTimeout(() => void poll(), POLL_INTERVAL_MS);
    return () => {
      current = false;
      if (timer) clearTimeout(timer);
    };
  });

  $effect(() => {
    const activeSiteId = selectedSiteId;
    const activeDomain = selectedSite?.domain;
    const tlsState = selectedSiteTls?.state;
    if (!activeSiteId || (tlsState !== 'provisioning' && tlsState !== 'deleting')) {
      return;
    }

    let current = true;
    let timer: ReturnType<typeof setTimeout> | undefined;

    const pollTls = async () => {
      try {
        const refreshed = await api.getSiteTls(activeSiteId);
        if (!current) return;
        selectedSiteTls = refreshed;
        if (refreshed?.state === 'active') {
          tlsError = null;
          notice = `TLS is active for ${activeDomain || activeSiteId}.`;
        } else if (refreshed?.state === 'failed') {
          notice = null;
          tlsError = refreshed.last_error || 'TLS provisioning failed.';
        } else if (!refreshed || refreshed.state === 'disabled') {
          tlsError = null;
          notice = `TLS removed for ${activeDomain || activeSiteId}.`;
        }
      } catch (error) {
        if (current) {
          tlsError = messageFromError(error, 'Could not refresh TLS status.');
        }
      }

      if (current) timer = setTimeout(() => void pollTls(), POLL_INTERVAL_MS);
    };

    timer = setTimeout(() => void pollTls(), POLL_INTERVAL_MS);
    return () => {
      current = false;
      if (timer) clearTimeout(timer);
    };
  });

  async function handleCreateSite(request: CreateWebsiteRequest) {
    const payloadSignature = JSON.stringify(request);
    const idempotencyKey =
      pendingCreateRequest?.payloadSignature === payloadSignature
        ? pendingCreateRequest.idempotencyKey
        : createIdempotencyKey();
    pendingCreateRequest = { payloadSignature, idempotencyKey };

    createError = null;
    operationError = null;
    notice = null;
    isCreating = true;
    try {
      const response = await api.createSite(request, idempotencyKey);
      if (pendingCreateRequest?.idempotencyKey === idempotencyKey) {
        pendingCreateRequest = null;
      }
      sites = upsertSite(sites, response.site);
      isCreateModalOpen = false;

      if (response.site.state === 'provisioning') {
        pendingOperations = [
          ...pendingOperations.filter((operation) => operation.siteId !== response.site.id),
          {
            siteId: response.site.id,
            domain: response.site.domain,
            action: 'create',
            job: response.job,
          },
        ];
        notice = `Provisioning ${response.site.domain}; waiting for the agent to report its persisted state.`;
      } else if (response.site.state === 'active') {
        notice = `${response.site.domain} is active.`;
      } else {
        operationError = response.site.last_error || `${response.site.domain} provisioning failed.`;
      }
    } catch (error) {
      if (
        !isUncertainMutationError(error) &&
        pendingCreateRequest?.idempotencyKey === idempotencyKey
      ) {
        pendingCreateRequest = null;
      }
      createError = messageFromError(error, 'Could not create website.');
    } finally {
      isCreating = false;
    }
  }

  async function handleSelectSite(site: WebsiteRecord) {
    selectedSiteId = site.id;
    detailError = null;
    tlsError = null;
    isDetailLoading = true;
    isTlsLoading = true;
    try {
      const [detail, tlsRecord] = await Promise.all([
        api.getSite(site.id),
        api.getSiteTls(site.id).catch((error) => {
          tlsError = messageFromError(error, `Could not load TLS status for ${site.domain}.`);
          return null;
        }),
      ]);
      sites = upsertSite(sites, detail);
      selectedSiteTls = tlsRecord;
    } catch (error) {
      detailError = messageFromError(error, `Could not load details for ${site.domain}.`);
    } finally {
      isDetailLoading = false;
      isTlsLoading = false;
    }
  }

  async function handleDeleteSite(site: WebsiteRecord) {
    const idempotencyKey = pendingDeleteKeys.get(site.id) || createIdempotencyKey();
    pendingDeleteKeys.set(site.id, idempotencyKey);

    operationError = null;
    notice = null;
    if (!deletingSiteIds.includes(site.id)) {
      deletingSiteIds = [...deletingSiteIds, site.id];
    }
    try {
      const response = await api.deleteSite(site.id, idempotencyKey);
      if (pendingDeleteKeys.get(site.id) === idempotencyKey) {
        pendingDeleteKeys.delete(site.id);
      }
      sites = upsertSite(sites, response.site);
      pendingOperations = [
        ...pendingOperations.filter((operation) => operation.siteId !== site.id),
        { siteId: site.id, domain: site.domain, action: 'delete', job: response.job },
      ];
      if (selectedSiteId === site.id) {
        selectedSiteId = null;
      }
      notice = `Deletion queued for ${site.domain}; waiting for the API to confirm it is gone.`;
    } catch (error) {
      if (!isUncertainMutationError(error) && pendingDeleteKeys.get(site.id) === idempotencyKey) {
        pendingDeleteKeys.delete(site.id);
      }
      operationError = messageFromError(error, `Could not delete ${site.domain}.`);
    } finally {
      deletingSiteIds = deletingSiteIds.filter((id) => id !== site.id);
    }
  }

  async function handleApplyTls(
    site: WebsiteRecord,
    request: ApplyWebsiteTlsRequest
  ): Promise<boolean> {
    const signature =
      request.mode === 'acme_http01'
        ? `acme:${request.acme_directory_url}:${request.contact_email || ''}`
        : request.mode === 'acme_dns01'
          ? `acme_dns01:${request.acme_directory_url}:${request.dns_provider}:${request.contact_email || ''}`
          : `custom:${request.certificate_pem.length}`;
    const existing = pendingTlsApplyKeys.get(site.id);
    const idempotencyKey =
      existing?.signature === signature ? existing.key : createIdempotencyKey();
    pendingTlsApplyKeys.set(site.id, { signature, key: idempotencyKey });

    tlsError = null;
    notice = null;
    isTlsSubmitting = true;
    try {
      const response = await api.applySiteTls(site.id, request, idempotencyKey);
      if (pendingTlsApplyKeys.get(site.id)?.key === idempotencyKey) {
        pendingTlsApplyKeys.delete(site.id);
      }
      selectedSiteTls = response.tls;
      if (response.tls.state === 'active') {
        notice = `TLS is active for ${site.domain}.`;
      } else if (response.tls.state === 'failed') {
        tlsError = response.tls.last_error || `TLS failed for ${site.domain}.`;
      } else {
        notice = `TLS provisioning queued for ${site.domain}.`;
      }
      return true;
    } catch (error) {
      if (
        !isUncertainMutationError(error) &&
        pendingTlsApplyKeys.get(site.id)?.key === idempotencyKey
      ) {
        pendingTlsApplyKeys.delete(site.id);
      }
      tlsError = messageFromError(error, `Could not apply TLS for ${site.domain}.`);
      return false;
    } finally {
      isTlsSubmitting = false;
    }
  }

  async function handleDeleteTls(site: WebsiteRecord): Promise<void> {
    const idempotencyKey = pendingTlsDeleteKeys.get(site.id) || createIdempotencyKey();
    pendingTlsDeleteKeys.set(site.id, idempotencyKey);

    tlsError = null;
    notice = null;
    isTlsSubmitting = true;
    try {
      const response = await api.deleteSiteTls(site.id, idempotencyKey);
      if (pendingTlsDeleteKeys.get(site.id) === idempotencyKey) {
        pendingTlsDeleteKeys.delete(site.id);
      }
      selectedSiteTls = response.tls;
      if (response.tls.state === 'disabled') {
        notice = `TLS removed for ${site.domain}.`;
      } else {
        notice = `TLS removal queued for ${site.domain}.`;
      }
    } catch (error) {
      if (
        !isUncertainMutationError(error) &&
        pendingTlsDeleteKeys.get(site.id) === idempotencyKey
      ) {
        pendingTlsDeleteKeys.delete(site.id);
      }
      tlsError = messageFromError(error, `Could not remove TLS for ${site.domain}.`);
    } finally {
      isTlsSubmitting = false;
    }
  }

  function handleCloseDetails() {
    selectedSiteId = null;
    selectedSiteTls = null;
    detailError = null;
    tlsError = null;
    isDetailLoading = false;
    isTlsLoading = false;
  }
</script>

<main class="space-y-6">
  <header class="flex flex-wrap items-center justify-between gap-3">
    <div>
      <h1 class="text-2xl font-semibold text-gray-900 dark:text-white">
        {t('Websites', $locale)}
      </h1>
      <p class="mt-1 text-sm text-gray-600 dark:text-gray-300">
        Create and manage static sites and reverse proxies.
      </p>
    </div>
    {#if !selectedSiteId}
      <button
        type="button"
        onclick={() => {
          createError = null;
          isCreateModalOpen = true;
        }}
        class="rounded bg-blue-600 px-4 py-2 font-medium text-white hover:bg-blue-700"
      >
        {t('Create website', $locale)}
      </button>
    {/if}
  </header>

  {#if notice}
    <div
      role="status"
      aria-live="polite"
      class="rounded border border-blue-200 bg-blue-50 px-4 py-3 text-blue-800 dark:border-blue-800 dark:bg-blue-950 dark:text-blue-200"
    >
      {notice}
    </div>
  {/if}

  {#if loadError}
    <div
      role="alert"
      class="rounded border border-red-300 bg-red-50 px-4 py-3 text-red-800 dark:border-red-800 dark:bg-red-950 dark:text-red-200"
    >
      <p>{loadError}</p>
      <button type="button" onclick={() => void loadSites()} class="mt-2 underline">
        {t('Retry', $locale)}
      </button>
    </div>
  {/if}

  {#if operationError}
    <div
      role="alert"
      class="rounded border border-red-300 bg-red-50 px-4 py-3 text-red-800 dark:border-red-800 dark:bg-red-950 dark:text-red-200"
    >
      {operationError}
    </div>
  {/if}

  {#if pendingOperations.length > 0}
    <section
      aria-labelledby="pending-website-operations"
      class="rounded border border-gray-200 bg-white px-4 py-3 dark:border-gray-700 dark:bg-gray-800"
    >
      <h2 id="pending-website-operations" class="font-medium text-gray-900 dark:text-white">
        {t('Pending website operations', $locale)}
      </h2>
      <ul class="mt-2 space-y-1 text-sm text-gray-700 dark:text-gray-200">
        {#each pendingOperations as operation (operation.siteId)}
          <li>
            {operation.action === 'create' ? 'Provisioning' : 'Deleting'} {operation.domain}; job
            {operation.job.id} is {operation.job.state}.
          </li>
        {/each}
      </ul>
    </section>
  {/if}

  {#if isLoading && sites.length === 0}
    <p role="status" class="py-8 text-center text-gray-600 dark:text-gray-300">Loading websites…</p>
  {:else if loadError && sites.length === 0}
    <p role="status" class="py-8 text-center text-gray-600 dark:text-gray-300">
      Website list is unavailable until the request succeeds.
    </p>
  {:else if selectedSiteId}
    <section>
      {#if isDetailLoading}
        <p role="status" class="mb-3 text-gray-600 dark:text-gray-300">
          Refreshing website details…
        </p>
      {/if}
      {#if detailError}
        <div
          role="alert"
          class="mb-4 rounded border border-red-300 bg-red-50 px-4 py-3 text-red-800 dark:border-red-800 dark:bg-red-950 dark:text-red-200"
        >
          <p>{detailError}</p>
          {#if selectedSite}
            <button
              type="button"
              onclick={() => void handleSelectSite(selectedSite!)}
              class="mt-2 underline"
            >
              {t('Retry', $locale)}
            </button>
          {/if}
        </div>
      {/if}
      {#if selectedSite}
        <SiteDetail
          site={selectedSite}
          tls={selectedSiteTls}
          {isTlsLoading}
          {isTlsSubmitting}
          {tlsError}
          onApplyTls={handleApplyTls}
          onDeleteTls={handleDeleteTls}
          onClose={handleCloseDetails}
        />
        {#key selectedSite.id}
          <KubernetesSitePanel siteId={selectedSite.id} />
        {/key}
      {/if}
      {#if !selectedSite && !isDetailLoading}
        <p role="status">{t('Website not found.', $locale)}</p>
      {/if}
    </section>
  {:else}
    <SiteList
      {sites}
      {pendingSiteIds}
      onSelectSite={(site) => {
        void handleSelectSite(site);
      }}
      onDeleteSite={(site) => {
        void handleDeleteSite(site);
      }}
    />
  {/if}

  <CreateSiteModal
    isOpen={isCreateModalOpen}
    isSubmitting={isCreating}
    submitError={createError}
    onClose={() => (isCreateModalOpen = false)}
    onSubmit={handleCreateSite}
  />

  <Sprint32Panels panel="limits" {sites} />
</main>

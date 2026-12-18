<script lang="ts">
  import { onMount } from 'svelte';
  import { api, type WebsiteRecord } from '$lib/api';
  import type {
    BandwidthCheckResult,
    BandwidthDriver,
    BandwidthLimitRecord,
    BandwidthRenderedConfig,
    DiskQuotaDriver,
    DiskQuotaRecord,
    DiskQuotaRenderedConfig,
    DiskWriteCheckResult,
    EdgeOptimizationPreviewResult,
    EdgeOptimizationRecord,
    EdgeOptimizationRenderedConfig,
    IsolationAccessVerifyResult,
    IsolationRenderedConfig,
    TenantIsolationRecord,
  } from '$lib/types/limits_ext';

  interface Props {
    panel?: 'limits' | 'isolation' | 'all';
    sites?: WebsiteRecord[];
  }

  let { panel = 'all', sites = [] }: Props = $props();

  // SiteQuotasLimitsEdgePanel state
  let selectedSiteId = $state('');
  let notice = $state<string | null>(null);
  let err = $state<string | null>(null);

  // HOST-13: Disk Quota
  let quota = $state<DiskQuotaRecord | null>(null);
  let quotaRendered = $state<DiskQuotaRenderedConfig | null>(null);
  let softMb = $state(500);
  let hardMb = $state(1000);
  let inodesLimit = $state(50000);
  let quotaDriver = $state<DiskQuotaDriver>('xfs_quota');
  let usedMb = $state(0);
  let simWriteMb = $state(100);
  let writeCheckResult = $state<DiskWriteCheckResult | null>(null);
  let writeCheckError = $state<string | null>(null);

  // HOST-14: Bandwidth Shaping
  let bwLimit = $state<BandwidthLimitRecord | null>(null);
  let bwRendered = $state<BandwidthRenderedConfig | null>(null);
  let rateLimitKbps = $state(2048);
  let burstKb = $state(512);
  let monthlyCapGb = $state(100);
  let bwDriver = $state<BandwidthDriver>('nginx_limit_rate');
  let enforceCap = $state(true);
  let simTransferGb = $state(5);
  let bwCheckResult = $state<BandwidthCheckResult | null>(null);

  // HOST-16: Edge Image Optimization
  let edgePolicy = $state<EdgeOptimizationRecord | null>(null);
  let edgeRendered = $state<EdgeOptimizationRenderedConfig | null>(null);
  let webpEnabled = $state(true);
  let avifEnabled = $state(true);
  let brotliEnabled = $state(true);
  let quality = $state(82);
  let maxWidthPx = $state(1920);
  let acceptHeader = $state('image/avif,image/webp,image/*');
  let acceptEncoding = $state('gzip, deflate, br');
  let edgePreview = $state<EdgeOptimizationPreviewResult | null>(null);

  $effect(() => {
    if (!selectedSiteId && sites.length > 0) {
      selectedSiteId = sites[0].id;
    }
  });

  $effect(() => {
    const siteId = selectedSiteId;
    if (!siteId) return;
    writeCheckResult = null;
    writeCheckError = null;
    bwCheckResult = null;
    edgePreview = null;

    api
      .getSiteDiskQuota(siteId)
      .then((res) => {
        quota = res.quota;
        quotaRendered = res.rendered;
        if (res.quota) {
          softMb = res.quota.soft_mb;
          hardMb = res.quota.hard_mb;
          inodesLimit = res.quota.inodes_limit;
          quotaDriver = (res.quota.driver as DiskQuotaDriver) || 'xfs_quota';
          usedMb = res.quota.used_mb;
        }
      })
      .catch(() => {
        quota = null;
        quotaRendered = null;
      });

    api
      .getSiteBandwidthLimit(siteId)
      .then((res) => {
        bwLimit = res.limit;
        bwRendered = res.rendered;
        if (res.limit) {
          rateLimitKbps = res.limit.rate_limit_kbps;
          burstKb = res.limit.burst_kb;
          monthlyCapGb = res.limit.monthly_cap_gb;
          bwDriver = (res.limit.driver as BandwidthDriver) || 'nginx_limit_rate';
          enforceCap = res.limit.enforce_cap;
        }
      })
      .catch(() => {
        bwLimit = null;
        bwRendered = null;
      });

    api
      .getSiteEdgeOptimization(siteId)
      .then((res) => {
        edgePolicy = res.policy;
        edgeRendered = res.rendered;
        if (res.policy) {
          webpEnabled = res.policy.webp_enabled;
          avifEnabled = res.policy.avif_enabled;
          brotliEnabled = res.policy.brotli_enabled;
          quality = res.policy.quality;
          maxWidthPx = res.policy.max_width_px;
        }
      })
      .catch(() => {
        edgePolicy = null;
        edgeRendered = null;
      });
  });

  async function handleSaveQuota(e: SubmitEvent) {
    e.preventDefault();
    if (!selectedSiteId) return;
    err = null;
    notice = null;
    try {
      const res = await api.upsertSiteDiskQuota(selectedSiteId, {
        soft_mb: Number(softMb),
        hard_mb: Number(hardMb),
        inodes_limit: Number(inodesLimit),
        driver: quotaDriver,
        used_mb: Number(usedMb),
      });
      quota = res.quota;
      quotaRendered = res.rendered;
      notice = 'Saved disk quota policy.';
    } catch (error) {
      err = error instanceof Error ? error.message : 'Failed to save disk quota.';
    }
  }

  async function handleWriteCheck() {
    if (!selectedSiteId) return;
    writeCheckError = null;
    writeCheckResult = null;
    try {
      writeCheckResult = await api.checkSiteDiskWrite(selectedSiteId, {
        write_mb: Number(simWriteMb),
        inodes_delta: 1,
        commit: false,
      });
    } catch (error: unknown) {
      const axiosErr = error as {
        response?: { status?: number; data?: { errno?: string; error?: { message?: string } } };
        message?: string;
      };
      const errno = axiosErr.response?.data?.errno || 'EDQUOT';
      const msg = axiosErr.response?.data?.error?.message || axiosErr.message || 'Quota exceeded';
      writeCheckError = `${errno} (${axiosErr.response?.status ?? 507}): ${msg}`;
    }
  }

  async function handleSaveBandwidth(e: SubmitEvent) {
    e.preventDefault();
    if (!selectedSiteId) return;
    err = null;
    notice = null;
    try {
      const res = await api.upsertSiteBandwidthLimit(selectedSiteId, {
        rate_limit_kbps: Number(rateLimitKbps),
        burst_kb: Number(burstKb),
        monthly_cap_gb: Number(monthlyCapGb),
        driver: bwDriver,
        enforce_cap: enforceCap,
      });
      bwLimit = res.limit;
      bwRendered = res.rendered;
      notice = 'Saved bandwidth shaping policy.';
    } catch (error) {
      err = error instanceof Error ? error.message : 'Failed to save bandwidth limit.';
    }
  }

  async function handleBandwidthCheck() {
    if (!selectedSiteId) return;
    err = null;
    try {
      bwCheckResult = await api.checkSiteBandwidthCap(selectedSiteId, {
        transfer_gb: Number(simTransferGb),
        commit: false,
      });
    } catch (error) {
      err = error instanceof Error ? error.message : 'Failed to check monthly bandwidth cap.';
    }
  }

  async function handleSaveEdge(e: SubmitEvent) {
    e.preventDefault();
    if (!selectedSiteId) return;
    err = null;
    notice = null;
    try {
      const res = await api.upsertSiteEdgeOptimization(selectedSiteId, {
        webp_enabled: webpEnabled,
        avif_enabled: avifEnabled,
        brotli_enabled: brotliEnabled,
        quality: Number(quality),
        max_width_px: Number(maxWidthPx),
      });
      edgePolicy = res.policy;
      edgeRendered = res.rendered;
      notice = 'Saved edge image optimization policy.';
    } catch (error) {
      err = error instanceof Error ? error.message : 'Failed to save edge optimization policy.';
    }
  }

  async function handlePreviewNegotiation() {
    if (!selectedSiteId) return;
    err = null;
    try {
      edgePreview = await api.previewSiteEdgeOptimization(
        selectedSiteId,
        acceptHeader,
        acceptEncoding
      );
    } catch (error) {
      err = error instanceof Error ? error.message : 'Failed to preview content negotiation.';
    }
  }

  // TenantIsolationPanel state
  let isoProfile = $state<TenantIsolationRecord | null>(null);
  let isoRendered = $state<IsolationRenderedConfig | null>(null);
  let unixUser = $state('fp_tenant');
  let unixGroup = $state('fp_tenant');
  let systemdSlice = $state('fp-tenant.slice');
  let apparmorProfile = $state('fp-tenant');
  let chrootJail = $state('/srv/fusionpanel/tenants/default');
  let noNewPrivileges = $state(true);
  let privateTmp = $state(true);
  let targetPath = $state('/srv/fusionpanel/tenants/other/secrets.env');
  let verifyResult = $state<IsolationAccessVerifyResult | null>(null);
  let isoNotice = $state<string | null>(null);
  let isoErr = $state<string | null>(null);

  onMount(() => {
    if (panel === 'isolation' || panel === 'all') {
      api
        .getTenantIsolationProfile()
        .then((res) => {
          isoProfile = res.profile;
          isoRendered = res.rendered;
          if (res.profile) {
            unixUser = res.profile.unix_user;
            unixGroup = res.profile.unix_group;
            systemdSlice = res.profile.systemd_slice;
            apparmorProfile = res.profile.apparmor_profile;
            chrootJail = res.profile.chroot_jail;
            noNewPrivileges = res.profile.no_new_privileges;
            privateTmp = res.profile.private_tmp;
          }
        })
        .catch(() => {
          isoProfile = null;
          isoRendered = null;
        });
    }
  });

  async function handleSaveIsolation(e: SubmitEvent) {
    e.preventDefault();
    isoErr = null;
    isoNotice = null;
    try {
      const res = await api.upsertTenantIsolationProfile({
        unix_user: unixUser,
        unix_group: unixGroup,
        systemd_slice: systemdSlice,
        apparmor_profile: apparmorProfile,
        chroot_jail: chrootJail,
        no_new_privileges: noNewPrivileges,
        private_tmp: privateTmp,
      });
      isoProfile = res.profile;
      isoRendered = res.rendered;
      isoNotice = 'Saved OS/Systemd/AppArmor isolation profile.';
    } catch (error) {
      isoErr = error instanceof Error ? error.message : 'Failed to save isolation profile.';
    }
  }

  async function handleVerifyAccess() {
    isoErr = null;
    try {
      verifyResult = await api.verifyIsolationAccess({ target_path: targetPath });
    } catch (error) {
      isoErr = error instanceof Error ? error.message : 'Failed to verify isolation access.';
    }
  }
</script>

{#if panel === 'limits' || panel === 'all'}
  <section
    aria-labelledby="sprint32-site-limits-heading"
    class="mt-6 rounded border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800"
  >
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h2 id="sprint32-site-limits-heading" class="text-lg font-semibold text-gray-900 dark:text-white">
        OS Disk Quotas, Bandwidth Shaping &amp; Edge Image Optimization
      </h2>
      {#if sites.length > 0}
        <select
          aria-label="Resource Limit Target Website"
          bind:value={selectedSiteId}
          class="rounded border px-2 py-1 text-sm dark:border-gray-600 dark:bg-gray-900"
        >
          {#each sites as site (site.id)}
            <option value={site.id}>
              {site.domain}
            </option>
          {/each}
        </select>
      {/if}
    </div>

    {#if notice}
      <p role="status" class="mt-2 text-sm text-green-700 dark:text-green-300">
        {notice}
      </p>
    {/if}
    {#if err}
      <p role="alert" class="mt-2 text-sm text-red-700 dark:text-red-300">
        {err}
      </p>
    {/if}

    {#if sites.length === 0}
      <p class="mt-2 text-sm text-gray-600 dark:text-zinc-300">
        Create a website to configure quotas, bandwidth limits, and edge optimization.
      </p>
    {:else}
      <div class="mt-4 grid gap-4 md:grid-cols-3">
        <!-- HOST-13: Disk Quota -->
        <div class="rounded border border-gray-200 p-3 dark:border-gray-700">
          <h3 class="font-medium text-gray-900 dark:text-white">Filesystem Disk Quota (HOST-13)</h3>
          <form onsubmit={handleSaveQuota} class="mt-2 space-y-2 text-sm">
            <label class="block">
              Soft Limit (MB)
              <input
                type="number"
                aria-label="Soft Limit (MB)"
                bind:value={softMb}
                class="mt-1 w-full rounded border px-2 py-1 dark:border-gray-600 dark:bg-gray-900"
              />
            </label>
            <label class="block">
              Hard Limit (MB)
              <input
                type="number"
                aria-label="Hard Limit (MB)"
                bind:value={hardMb}
                class="mt-1 w-full rounded border px-2 py-1 dark:border-gray-600 dark:bg-gray-900"
              />
            </label>
            <label class="block">
              Inodes Limit
              <input
                type="number"
                aria-label="Inodes Limit"
                bind:value={inodesLimit}
                class="mt-1 w-full rounded border px-2 py-1 dark:border-gray-600 dark:bg-gray-900"
              />
            </label>
            <label class="block">
              Quota Driver
              <select
                aria-label="Quota Driver"
                bind:value={quotaDriver}
                class="mt-1 w-full rounded border px-2 py-1 dark:border-gray-600 dark:bg-gray-900"
              >
                <option value="xfs_quota">xfs_quota</option>
                <option value="quota">quota</option>
                <option value="loop">loop</option>
              </select>
            </label>
            <button
              type="submit"
              class="rounded brand-button px-3 py-1 text-white"
            >
              Save Disk Quota
            </button>
          </form>

          {#if quota}
            <div class="mt-3 space-y-2 text-xs">
              <div>
                State: <strong>{quota.state}</strong> &middot; Used: {quota.used_mb}/{quota.hard_mb} MB
              </div>
              <div class="flex items-center gap-2">
                <input
                  type="number"
                  aria-label="Simulated Write (MB)"
                  bind:value={simWriteMb}
                  class="w-24 rounded border px-2 py-1 dark:border-gray-600 dark:bg-gray-900"
                />
                <button
                  type="button"
                  onclick={() => void handleWriteCheck()}
                  class="rounded border px-2 py-1 hover:bg-gray-100 dark:hover:bg-gray-700"
                >
                  Run Write Check
                </button>
              </div>
              {#if writeCheckError}
                <p role="alert" class="text-red-600 dark:text-red-300">
                  {writeCheckError}
                </p>
              {/if}
              {#if writeCheckResult}
                <p class="text-green-700 dark:text-green-300">
                  Write allowed ({writeCheckResult.remaining_mb} MB remaining)
                </p>
              {/if}
              {#if quotaRendered}
                <pre class="overflow-x-auto rounded bg-gray-100 p-2 dark:bg-gray-900">{quotaRendered.command_snippet}</pre>
              {/if}
            </div>
          {/if}
        </div>

        <!-- HOST-14: Bandwidth Shaping -->
        <div class="rounded border border-gray-200 p-3 dark:border-gray-700">
          <h3 class="font-medium text-gray-900 dark:text-white">Bandwidth Shaping (HOST-14)</h3>
          <form onsubmit={handleSaveBandwidth} class="mt-2 space-y-2 text-sm">
            <label class="block">
              Rate Limit (kbps)
              <input
                type="number"
                aria-label="Rate Limit (kbps)"
                bind:value={rateLimitKbps}
                class="mt-1 w-full rounded border px-2 py-1 dark:border-gray-600 dark:bg-gray-900"
              />
            </label>
            <label class="block">
              Burst (KB)
              <input
                type="number"
                aria-label="Burst (KB)"
                bind:value={burstKb}
                class="mt-1 w-full rounded border px-2 py-1 dark:border-gray-600 dark:bg-gray-900"
              />
            </label>
            <label class="block">
              Monthly Cap (GB)
              <input
                type="number"
                aria-label="Monthly Cap (GB)"
                bind:value={monthlyCapGb}
                class="mt-1 w-full rounded border px-2 py-1 dark:border-gray-600 dark:bg-gray-900"
              />
            </label>
            <label class="block">
              Bandwidth Driver
              <select
                aria-label="Bandwidth Driver"
                bind:value={bwDriver}
                class="mt-1 w-full rounded border px-2 py-1 dark:border-gray-600 dark:bg-gray-900"
              >
                <option value="nginx_limit_rate">nginx_limit_rate</option>
                <option value="tc_htb">tc_htb</option>
              </select>
            </label>
            <label class="flex items-center gap-2">
              <input type="checkbox" bind:checked={enforceCap} />
              Enforce Monthly Cap
            </label>
            <button
              type="submit"
              class="rounded brand-button px-3 py-1 text-white"
            >
              Save Bandwidth Limit
            </button>
          </form>

          {#if bwLimit}
            <div class="mt-3 space-y-2 text-xs">
              <div>
                State: <strong>{bwLimit.state}</strong> &middot; Used: {bwLimit.used_monthly_gb}/{bwLimit.monthly_cap_gb} GB
              </div>
              <div class="flex items-center gap-2">
                <input
                  type="number"
                  aria-label="Simulated Transfer (GB)"
                  bind:value={simTransferGb}
                  class="w-24 rounded border px-2 py-1 dark:border-gray-600 dark:bg-gray-900"
                />
                <button
                  type="button"
                  onclick={() => void handleBandwidthCheck()}
                  class="rounded border px-2 py-1 hover:bg-gray-100 dark:hover:bg-gray-700"
                >
                  Check Monthly Cap
                </button>
              </div>
              {#if bwCheckResult}
                <p>
                  Action: <strong>{bwCheckResult.action}</strong> &middot; Remaining: {bwCheckResult.remaining_gb} GB
                </p>
              {/if}
              {#if bwRendered}
                <pre class="overflow-x-auto rounded bg-gray-100 p-2 dark:bg-gray-900">{bwRendered.nginx_snippet}</pre>
              {/if}
            </div>
          {/if}
        </div>

        <!-- HOST-16: Edge Image Optimization -->
        <div class="rounded border border-gray-200 p-3 dark:border-gray-700">
          <h3 class="font-medium text-gray-900 dark:text-white">Edge Image Optimization (HOST-16)</h3>
          <form onsubmit={handleSaveEdge} class="mt-2 space-y-2 text-sm">
            <label class="flex items-center gap-2">
              <input type="checkbox" bind:checked={webpEnabled} />
              WebP Enabled
            </label>
            <label class="flex items-center gap-2">
              <input type="checkbox" bind:checked={avifEnabled} />
              AVIF Enabled
            </label>
            <label class="flex items-center gap-2">
              <input type="checkbox" bind:checked={brotliEnabled} />
              Brotli Enabled
            </label>
            <label class="block">
              Image Quality
              <input
                type="number"
                aria-label="Image Quality"
                bind:value={quality}
                class="mt-1 w-full rounded border px-2 py-1 dark:border-gray-600 dark:bg-gray-900"
              />
            </label>
            <label class="block">
              Max Width (px)
              <input
                type="number"
                aria-label="Max Width (px)"
                bind:value={maxWidthPx}
                class="mt-1 w-full rounded border px-2 py-1 dark:border-gray-600 dark:bg-gray-900"
              />
            </label>
            <button
              type="submit"
              class="rounded brand-button px-3 py-1 text-white"
            >
              Save Edge Optimization
            </button>
          </form>

          <div class="mt-3 space-y-2 text-xs">
            <input
              type="text"
              aria-label="Accept Header"
              bind:value={acceptHeader}
              class="w-full rounded border px-2 py-1 dark:border-gray-600 dark:bg-gray-900"
            />
            <input
              type="text"
              aria-label="Accept-Encoding Header"
              bind:value={acceptEncoding}
              class="w-full rounded border px-2 py-1 dark:border-gray-600 dark:bg-gray-900"
            />
            <button
              type="button"
              onclick={() => void handlePreviewNegotiation()}
              class="rounded border px-2 py-1 hover:bg-gray-100 dark:hover:bg-gray-700"
            >
              Preview Negotiation
            </button>
            {#if edgePreview}
              <div class="rounded bg-gray-100 p-2 dark:bg-gray-900">
                Format: <strong>{edgePreview.negotiated_format}</strong> ({edgePreview.content_type}) &middot; Encoding: <strong>{edgePreview.content_encoding}</strong>
              </div>
            {/if}
            {#if edgePolicy && edgeRendered}
              <pre class="overflow-x-auto rounded bg-gray-100 p-2 dark:bg-gray-900">{edgeRendered.nginx_snippet}</pre>
            {/if}
          </div>
        </div>
      </div>
    {/if}
  </section>
{/if}

{#if panel === 'isolation' || panel === 'all'}
  <div style="margin-top: 20px; padding: 16px; border: 1px solid #ddd; border-radius: 6px;">
    <h3 style="margin-top: 0;">Per-User OS, Systemd &amp; AppArmor Isolation (SEC-10)</h3>
    {#if isoNotice}
      <p role="status" style="color: #15803d;">{isoNotice}</p>
    {/if}
    {#if isoErr}
      <p role="alert" style="color: #b91c1c;">{isoErr}</p>
    {/if}
    <form onsubmit={handleSaveIsolation} style="display: flex; flex-wrap: wrap; gap: 8px; margin-bottom: 12px;">
      <input aria-label="Unix User" bind:value={unixUser} placeholder="fp_tenant" required />
      <input aria-label="Unix Group" bind:value={unixGroup} placeholder="fp_tenant" required />
      <input aria-label="Systemd Slice" bind:value={systemdSlice} placeholder="fp-tenant.slice" required />
      <input aria-label="AppArmor Profile" bind:value={apparmorProfile} placeholder="fp-tenant" required />
      <input aria-label="Chroot Jail" bind:value={chrootJail} placeholder="/srv/fusionpanel/tenants/default" required />
      <label style="display: flex; align-items: center; gap: 4px;">
        <input type="checkbox" bind:checked={noNewPrivileges} />
        NoNewPrivileges
      </label>
      <label style="display: flex; align-items: center; gap: 4px;">
        <input type="checkbox" bind:checked={privateTmp} />
        PrivateTmp
      </label>
      <button type="submit">Save Isolation Profile</button>
    </form>

    {#if isoProfile && isoRendered}
      <div style="display: grid; grid-template-columns: 1fr 1fr; gap: 12px; margin-bottom: 12px;">
        <pre style="background: #f5f5f5; padding: 8px; overflow-x: auto; font-size: 0.85em;">{isoRendered.systemd_slice_unit}</pre>
        <pre style="background: #f5f5f5; padding: 8px; overflow-x: auto; font-size: 0.85em;">{isoRendered.apparmor_profile_text}</pre>
      </div>
    {/if}

    <div style="display: flex; gap: 8px; align-items: center;">
      <input
        aria-label="Target Path"
        bind:value={targetPath}
        style="min-width: 320px;"
      />
      <button type="button" onclick={() => void handleVerifyAccess()}>
        Verify Access
      </button>
      {#if verifyResult}
        <span>
          Decision: <strong>{verifyResult.decision}</strong> &mdash; {verifyResult.reason}
        </span>
      {/if}
    </div>
  </div>
{/if}

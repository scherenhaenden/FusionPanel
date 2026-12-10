import React, { FormEvent, useEffect, useState } from 'react';
import { api, WebsiteRecord } from '../api';
import {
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
} from '../types/limits_ext';

export const SiteQuotasLimitsEdgePanel: React.FC<{ sites: WebsiteRecord[] }> = ({ sites }) => {
  const [selectedSiteId, setSelectedSiteId] = useState('');
  const [notice, setNotice] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);

  // HOST-13: Disk Quota
  const [quota, setQuota] = useState<DiskQuotaRecord | null>(null);
  const [quotaRendered, setQuotaRendered] = useState<DiskQuotaRenderedConfig | null>(null);
  const [softMb, setSoftMb] = useState(500);
  const [hardMb, setHardMb] = useState(1000);
  const [inodesLimit, setInodesLimit] = useState(50000);
  const [quotaDriver, setQuotaDriver] = useState<DiskQuotaDriver>('xfs_quota');
  const [usedMb, setUsedMb] = useState(0);
  const [simWriteMb, setSimWriteMb] = useState(100);
  const [writeCheckResult, setWriteCheckResult] = useState<DiskWriteCheckResult | null>(null);
  const [writeCheckError, setWriteCheckError] = useState<string | null>(null);

  // HOST-14: Bandwidth Shaping
  const [bwLimit, setBwLimit] = useState<BandwidthLimitRecord | null>(null);
  const [bwRendered, setBwRendered] = useState<BandwidthRenderedConfig | null>(null);
  const [rateLimitKbps, setRateLimitKbps] = useState(2048);
  const [burstKb, setBurstKb] = useState(512);
  const [monthlyCapGb, setMonthlyCapGb] = useState(100);
  const [bwDriver, setBwDriver] = useState<BandwidthDriver>('nginx_limit_rate');
  const [enforceCap, setEnforceCap] = useState(true);
  const [simTransferGb, setSimTransferGb] = useState(5);
  const [bwCheckResult, setBwCheckResult] = useState<BandwidthCheckResult | null>(null);

  // HOST-16: Edge Image Optimization
  const [edgePolicy, setEdgePolicy] = useState<EdgeOptimizationRecord | null>(null);
  const [edgeRendered, setEdgeRendered] = useState<EdgeOptimizationRenderedConfig | null>(null);
  const [webpEnabled, setWebpEnabled] = useState(true);
  const [avifEnabled, setAvifEnabled] = useState(true);
  const [brotliEnabled, setBrotliEnabled] = useState(true);
  const [quality, setQuality] = useState(82);
  const [maxWidthPx, setMaxWidthPx] = useState(1920);
  const [acceptHeader, setAcceptHeader] = useState('image/avif,image/webp,image/*');
  const [acceptEncoding, setAcceptEncoding] = useState('gzip, deflate, br');
  const [edgePreview, setEdgePreview] = useState<EdgeOptimizationPreviewResult | null>(null);

  useEffect(() => {
    if (!selectedSiteId && sites.length > 0) {
      setSelectedSiteId(sites[0].id);
    }
  }, [sites, selectedSiteId]);

  useEffect(() => {
    if (!selectedSiteId) return;
    setWriteCheckResult(null);
    setWriteCheckError(null);
    setBwCheckResult(null);
    setEdgePreview(null);

    api
      .getSiteDiskQuota(selectedSiteId)
      .then((res) => {
        setQuota(res.quota);
        setQuotaRendered(res.rendered);
        if (res.quota) {
          setSoftMb(res.quota.soft_mb);
          setHardMb(res.quota.hard_mb);
          setInodesLimit(res.quota.inodes_limit);
          setQuotaDriver((res.quota.driver as DiskQuotaDriver) || 'xfs_quota');
          setUsedMb(res.quota.used_mb);
        }
      })
      .catch(() => {
        setQuota(null);
        setQuotaRendered(null);
      });

    api
      .getSiteBandwidthLimit(selectedSiteId)
      .then((res) => {
        setBwLimit(res.limit);
        setBwRendered(res.rendered);
        if (res.limit) {
          setRateLimitKbps(res.limit.rate_limit_kbps);
          setBurstKb(res.limit.burst_kb);
          setMonthlyCapGb(res.limit.monthly_cap_gb);
          setBwDriver((res.limit.driver as BandwidthDriver) || 'nginx_limit_rate');
          setEnforceCap(res.limit.enforce_cap);
        }
      })
      .catch(() => {
        setBwLimit(null);
        setBwRendered(null);
      });

    api
      .getSiteEdgeOptimization(selectedSiteId)
      .then((res) => {
        setEdgePolicy(res.policy);
        setEdgeRendered(res.rendered);
        if (res.policy) {
          setWebpEnabled(res.policy.webp_enabled);
          setAvifEnabled(res.policy.avif_enabled);
          setBrotliEnabled(res.policy.brotli_enabled);
          setQuality(res.policy.quality);
          setMaxWidthPx(res.policy.max_width_px);
        }
      })
      .catch(() => {
        setEdgePolicy(null);
        setEdgeRendered(null);
      });
  }, [selectedSiteId]);

  const handleSaveQuota = async (e: FormEvent) => {
    e.preventDefault();
    if (!selectedSiteId) return;
    setErr(null);
    setNotice(null);
    try {
      const res = await api.upsertSiteDiskQuota(selectedSiteId, {
        soft_mb: softMb,
        hard_mb: hardMb,
        inodes_limit: inodesLimit,
        driver: quotaDriver,
        used_mb: usedMb,
      });
      setQuota(res.quota);
      setQuotaRendered(res.rendered);
      setNotice('Saved disk quota policy.');
    } catch (error) {
      setErr(error instanceof Error ? error.message : 'Failed to save disk quota.');
    }
  };

  const handleWriteCheck = async () => {
    if (!selectedSiteId) return;
    setWriteCheckError(null);
    setWriteCheckResult(null);
    try {
      const res = await api.checkSiteDiskWrite(selectedSiteId, {
        write_mb: simWriteMb,
        inodes_delta: 1,
        commit: false,
      });
      setWriteCheckResult(res);
    } catch (error: unknown) {
      const axiosErr = error as {
        response?: { status?: number; data?: { errno?: string; error?: { message?: string } } };
        message?: string;
      };
      const errno = axiosErr.response?.data?.errno || 'EDQUOT';
      const msg = axiosErr.response?.data?.error?.message || axiosErr.message || 'Quota exceeded';
      setWriteCheckError(`${errno} (${axiosErr.response?.status ?? 507}): ${msg}`);
    }
  };

  const handleSaveBandwidth = async (e: FormEvent) => {
    e.preventDefault();
    if (!selectedSiteId) return;
    setErr(null);
    setNotice(null);
    try {
      const res = await api.upsertSiteBandwidthLimit(selectedSiteId, {
        rate_limit_kbps: rateLimitKbps,
        burst_kb: burstKb,
        monthly_cap_gb: monthlyCapGb,
        driver: bwDriver,
        enforce_cap: enforceCap,
      });
      setBwLimit(res.limit);
      setBwRendered(res.rendered);
      setNotice('Saved bandwidth shaping policy.');
    } catch (error) {
      setErr(error instanceof Error ? error.message : 'Failed to save bandwidth limit.');
    }
  };

  const handleBandwidthCheck = async () => {
    if (!selectedSiteId) return;
    setErr(null);
    try {
      const res = await api.checkSiteBandwidthCap(selectedSiteId, {
        transfer_gb: simTransferGb,
        commit: false,
      });
      setBwCheckResult(res);
    } catch (error) {
      setErr(error instanceof Error ? error.message : 'Failed to check monthly bandwidth cap.');
    }
  };

  const handleSaveEdge = async (e: FormEvent) => {
    e.preventDefault();
    if (!selectedSiteId) return;
    setErr(null);
    setNotice(null);
    try {
      const res = await api.upsertSiteEdgeOptimization(selectedSiteId, {
        webp_enabled: webpEnabled,
        avif_enabled: avifEnabled,
        brotli_enabled: brotliEnabled,
        quality,
        max_width_px: maxWidthPx,
      });
      setEdgePolicy(res.policy);
      setEdgeRendered(res.rendered);
      setNotice('Saved edge image optimization policy.');
    } catch (error) {
      setErr(error instanceof Error ? error.message : 'Failed to save edge optimization policy.');
    }
  };

  const handlePreviewNegotiation = async () => {
    if (!selectedSiteId) return;
    setErr(null);
    try {
      const res = await api.previewSiteEdgeOptimization(
        selectedSiteId,
        acceptHeader,
        acceptEncoding,
      );
      setEdgePreview(res);
    } catch (error) {
      setErr(error instanceof Error ? error.message : 'Failed to preview content negotiation.');
    }
  };

  return (
    <section
      aria-labelledby="sprint32-site-limits-heading"
      className="mt-6 rounded border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 id="sprint32-site-limits-heading" className="text-lg font-semibold text-gray-900 dark:text-white">
          OS Disk Quotas, Bandwidth Shaping & Edge Image Optimization
        </h2>
        {sites.length > 0 && (
          <select
            aria-label="Resource Limit Target Website"
            value={selectedSiteId}
            onChange={(e) => setSelectedSiteId(e.target.value)}
            className="rounded border px-2 py-1 text-sm dark:border-gray-600 dark:bg-gray-900"
          >
            {sites.map((site) => (
              <option key={site.id} value={site.id}>
                {site.domain}
              </option>
            ))}
          </select>
        )}
      </div>

      {notice && (
        <p role="status" className="mt-2 text-sm text-green-700 dark:text-green-300">
          {notice}
        </p>
      )}
      {err && (
        <p role="alert" className="mt-2 text-sm text-red-700 dark:text-red-300">
          {err}
        </p>
      )}

      {sites.length === 0 ? (
        <p className="mt-2 text-sm text-gray-500">Create a website to configure quotas, bandwidth limits, and edge optimization.</p>
      ) : (
        <div className="mt-4 grid gap-4 md:grid-cols-3">
          {/* HOST-13: Disk Quota */}
          <div className="rounded border border-gray-200 p-3 dark:border-gray-700">
            <h3 className="font-medium text-gray-900 dark:text-white">Filesystem Disk Quota (HOST-13)</h3>
            <form onSubmit={handleSaveQuota} className="mt-2 space-y-2 text-sm">
              <label className="block">
                Soft Limit (MB)
                <input
                  type="number"
                  aria-label="Soft Limit (MB)"
                  value={softMb}
                  onChange={(e) => setSoftMb(Number(e.target.value))}
                  className="mt-1 w-full rounded border px-2 py-1 dark:border-gray-600 dark:bg-gray-900"
                />
              </label>
              <label className="block">
                Hard Limit (MB)
                <input
                  type="number"
                  aria-label="Hard Limit (MB)"
                  value={hardMb}
                  onChange={(e) => setHardMb(Number(e.target.value))}
                  className="mt-1 w-full rounded border px-2 py-1 dark:border-gray-600 dark:bg-gray-900"
                />
              </label>
              <label className="block">
                Inodes Limit
                <input
                  type="number"
                  aria-label="Inodes Limit"
                  value={inodesLimit}
                  onChange={(e) => setInodesLimit(Number(e.target.value))}
                  className="mt-1 w-full rounded border px-2 py-1 dark:border-gray-600 dark:bg-gray-900"
                />
              </label>
              <label className="block">
                Quota Driver
                <select
                  aria-label="Quota Driver"
                  value={quotaDriver}
                  onChange={(e) => setQuotaDriver(e.target.value as DiskQuotaDriver)}
                  className="mt-1 w-full rounded border px-2 py-1 dark:border-gray-600 dark:bg-gray-900"
                >
                  <option value="xfs_quota">xfs_quota</option>
                  <option value="quota">quota</option>
                  <option value="loop">loop</option>
                </select>
              </label>
              <button
                type="submit"
                className="rounded bg-blue-600 px-3 py-1 text-white hover:bg-blue-700"
              >
                Save Disk Quota
              </button>
            </form>

            {quota && (
              <div className="mt-3 space-y-2 text-xs">
                <div>
                  State: <strong>{quota.state}</strong> &middot; Used: {quota.used_mb}/{quota.hard_mb} MB
                </div>
                <div className="flex items-center gap-2">
                  <input
                    type="number"
                    aria-label="Simulated Write (MB)"
                    value={simWriteMb}
                    onChange={(e) => setSimWriteMb(Number(e.target.value))}
                    className="w-24 rounded border px-2 py-1 dark:border-gray-600 dark:bg-gray-900"
                  />
                  <button
                    type="button"
                    onClick={() => void handleWriteCheck()}
                    className="rounded border px-2 py-1 hover:bg-gray-100 dark:hover:bg-gray-700"
                  >
                    Run Write Check
                  </button>
                </div>
                {writeCheckError && (
                  <p role="alert" className="text-red-600 dark:text-red-300">
                    {writeCheckError}
                  </p>
                )}
                {writeCheckResult && (
                  <p className="text-green-700 dark:text-green-300">
                    Write allowed ({writeCheckResult.remaining_mb} MB remaining)
                  </p>
                )}
                {quotaRendered && (
                  <pre className="overflow-x-auto rounded bg-gray-100 p-2 dark:bg-gray-900">
                    {quotaRendered.command_snippet}
                  </pre>
                )}
              </div>
            )}
          </div>

          {/* HOST-14: Bandwidth Shaping */}
          <div className="rounded border border-gray-200 p-3 dark:border-gray-700">
            <h3 className="font-medium text-gray-900 dark:text-white">Bandwidth Shaping (HOST-14)</h3>
            <form onSubmit={handleSaveBandwidth} className="mt-2 space-y-2 text-sm">
              <label className="block">
                Rate Limit (kbps)
                <input
                  type="number"
                  aria-label="Rate Limit (kbps)"
                  value={rateLimitKbps}
                  onChange={(e) => setRateLimitKbps(Number(e.target.value))}
                  className="mt-1 w-full rounded border px-2 py-1 dark:border-gray-600 dark:bg-gray-900"
                />
              </label>
              <label className="block">
                Burst (KB)
                <input
                  type="number"
                  aria-label="Burst (KB)"
                  value={burstKb}
                  onChange={(e) => setBurstKb(Number(e.target.value))}
                  className="mt-1 w-full rounded border px-2 py-1 dark:border-gray-600 dark:bg-gray-900"
                />
              </label>
              <label className="block">
                Monthly Cap (GB)
                <input
                  type="number"
                  aria-label="Monthly Cap (GB)"
                  value={monthlyCapGb}
                  onChange={(e) => setMonthlyCapGb(Number(e.target.value))}
                  className="mt-1 w-full rounded border px-2 py-1 dark:border-gray-600 dark:bg-gray-900"
                />
              </label>
              <label className="block">
                Bandwidth Driver
                <select
                  aria-label="Bandwidth Driver"
                  value={bwDriver}
                  onChange={(e) => setBwDriver(e.target.value as BandwidthDriver)}
                  className="mt-1 w-full rounded border px-2 py-1 dark:border-gray-600 dark:bg-gray-900"
                >
                  <option value="nginx_limit_rate">nginx_limit_rate</option>
                  <option value="tc_htb">tc_htb</option>
                </select>
              </label>
              <label className="flex items-center gap-2">
                <input
                  type="checkbox"
                  checked={enforceCap}
                  onChange={(e) => setEnforceCap(e.target.checked)}
                />
                Enforce Monthly Cap
              </label>
              <button
                type="submit"
                className="rounded bg-blue-600 px-3 py-1 text-white hover:bg-blue-700"
              >
                Save Bandwidth Limit
              </button>
            </form>

            {bwLimit && (
              <div className="mt-3 space-y-2 text-xs">
                <div>
                  State: <strong>{bwLimit.state}</strong> &middot; Used: {bwLimit.used_monthly_gb}/{bwLimit.monthly_cap_gb} GB
                </div>
                <div className="flex items-center gap-2">
                  <input
                    type="number"
                    aria-label="Simulated Transfer (GB)"
                    value={simTransferGb}
                    onChange={(e) => setSimTransferGb(Number(e.target.value))}
                    className="w-24 rounded border px-2 py-1 dark:border-gray-600 dark:bg-gray-900"
                  />
                  <button
                    type="button"
                    onClick={() => void handleBandwidthCheck()}
                    className="rounded border px-2 py-1 hover:bg-gray-100 dark:hover:bg-gray-700"
                  >
                    Check Monthly Cap
                  </button>
                </div>
                {bwCheckResult && (
                  <p>
                    Action: <strong>{bwCheckResult.action}</strong> &middot; Remaining: {bwCheckResult.remaining_gb} GB
                  </p>
                )}
                {bwRendered && (
                  <pre className="overflow-x-auto rounded bg-gray-100 p-2 dark:bg-gray-900">
                    {bwRendered.nginx_snippet}
                  </pre>
                )}
              </div>
            )}
          </div>

          {/* HOST-16: Edge Image Optimization */}
          <div className="rounded border border-gray-200 p-3 dark:border-gray-700">
            <h3 className="font-medium text-gray-900 dark:text-white">Edge Image Optimization (HOST-16)</h3>
            <form onSubmit={handleSaveEdge} className="mt-2 space-y-2 text-sm">
              <label className="flex items-center gap-2">
                <input
                  type="checkbox"
                  checked={webpEnabled}
                  onChange={(e) => setWebpEnabled(e.target.checked)}
                />
                WebP Enabled
              </label>
              <label className="flex items-center gap-2">
                <input
                  type="checkbox"
                  checked={avifEnabled}
                  onChange={(e) => setAvifEnabled(e.target.checked)}
                />
                AVIF Enabled
              </label>
              <label className="flex items-center gap-2">
                <input
                  type="checkbox"
                  checked={brotliEnabled}
                  onChange={(e) => setBrotliEnabled(e.target.checked)}
                />
                Brotli Enabled
              </label>
              <label className="block">
                Image Quality
                <input
                  type="number"
                  aria-label="Image Quality"
                  value={quality}
                  onChange={(e) => setQuality(Number(e.target.value))}
                  className="mt-1 w-full rounded border px-2 py-1 dark:border-gray-600 dark:bg-gray-900"
                />
              </label>
              <label className="block">
                Max Width (px)
                <input
                  type="number"
                  aria-label="Max Width (px)"
                  value={maxWidthPx}
                  onChange={(e) => setMaxWidthPx(Number(e.target.value))}
                  className="mt-1 w-full rounded border px-2 py-1 dark:border-gray-600 dark:bg-gray-900"
                />
              </label>
              <button
                type="submit"
                className="rounded bg-blue-600 px-3 py-1 text-white hover:bg-blue-700"
              >
                Save Edge Optimization
              </button>
            </form>

            <div className="mt-3 space-y-2 text-xs">
              <input
                type="text"
                aria-label="Accept Header"
                value={acceptHeader}
                onChange={(e) => setAcceptHeader(e.target.value)}
                className="w-full rounded border px-2 py-1 dark:border-gray-600 dark:bg-gray-900"
              />
              <input
                type="text"
                aria-label="Accept-Encoding Header"
                value={acceptEncoding}
                onChange={(e) => setAcceptEncoding(e.target.value)}
                className="w-full rounded border px-2 py-1 dark:border-gray-600 dark:bg-gray-900"
              />
              <button
                type="button"
                onClick={() => void handlePreviewNegotiation()}
                className="rounded border px-2 py-1 hover:bg-gray-100 dark:hover:bg-gray-700"
              >
                Preview Negotiation
              </button>
              {edgePreview && (
                <div className="rounded bg-gray-100 p-2 dark:bg-gray-900">
                  Format: <strong>{edgePreview.negotiated_format}</strong> ({edgePreview.content_type}) &middot; Encoding:{' '}
                  <strong>{edgePreview.content_encoding}</strong>
                </div>
              )}
              {edgePolicy && edgeRendered && (
                <pre className="overflow-x-auto rounded bg-gray-100 p-2 dark:bg-gray-900">
                  {edgeRendered.nginx_snippet}
                </pre>
              )}
            </div>
          </div>
        </div>
      )}
    </section>
  );
};

export const TenantIsolationPanel: React.FC = () => {
  const [profile, setProfile] = useState<TenantIsolationRecord | null>(null);
  const [rendered, setRendered] = useState<IsolationRenderedConfig | null>(null);
  const [unixUser, setUnixUser] = useState('fp_tenant');
  const [unixGroup, setUnixGroup] = useState('fp_tenant');
  const [systemdSlice, setSystemdSlice] = useState('fp-tenant.slice');
  const [apparmorProfile, setApparmorProfile] = useState('fp-tenant');
  const [chrootJail, setChrootJail] = useState('/srv/fusionpanel/tenants/default');
  const [noNewPrivileges, setNoNewPrivileges] = useState(true);
  const [privateTmp, setPrivateTmp] = useState(true);
  const [targetPath, setTargetPath] = useState('/srv/fusionpanel/tenants/other/secrets.env');
  const [verifyResult, setVerifyResult] = useState<IsolationAccessVerifyResult | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);

  useEffect(() => {
    api
      .getTenantIsolationProfile()
      .then((res) => {
        setProfile(res.profile);
        setRendered(res.rendered);
        if (res.profile) {
          setUnixUser(res.profile.unix_user);
          setUnixGroup(res.profile.unix_group);
          setSystemdSlice(res.profile.systemd_slice);
          setApparmorProfile(res.profile.apparmor_profile);
          setChrootJail(res.profile.chroot_jail);
          setNoNewPrivileges(res.profile.no_new_privileges);
          setPrivateTmp(res.profile.private_tmp);
        }
      })
      .catch(() => {
        setProfile(null);
        setRendered(null);
      });
  }, []);

  const handleSave = async (e: FormEvent) => {
    e.preventDefault();
    setErr(null);
    setNotice(null);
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
      setProfile(res.profile);
      setRendered(res.rendered);
      setNotice('Saved OS/Systemd/AppArmor isolation profile.');
    } catch (error) {
      setErr(error instanceof Error ? error.message : 'Failed to save isolation profile.');
    }
  };

  const handleVerifyAccess = async () => {
    setErr(null);
    try {
      const res = await api.verifyIsolationAccess({ target_path: targetPath });
      setVerifyResult(res);
    } catch (error) {
      setErr(error instanceof Error ? error.message : 'Failed to verify isolation access.');
    }
  };

  return (
    <div style={{ marginTop: '20px', padding: '16px', border: '1px solid #ddd', borderRadius: '6px' }}>
      <h3 style={{ marginTop: 0 }}>Per-User OS, Systemd &amp; AppArmor Isolation (SEC-10)</h3>
      {notice && <p role="status" style={{ color: '#15803d' }}>{notice}</p>}
      {err && <p role="alert" style={{ color: '#b91c1c' }}>{err}</p>}
      <form onSubmit={handleSave} style={{ display: 'flex', flexWrap: 'wrap', gap: '8px', marginBottom: '12px' }}>
        <input aria-label="Unix User" value={unixUser} onChange={(e) => setUnixUser(e.target.value)} placeholder="fp_tenant" required />
        <input aria-label="Unix Group" value={unixGroup} onChange={(e) => setUnixGroup(e.target.value)} placeholder="fp_tenant" required />
        <input aria-label="Systemd Slice" value={systemdSlice} onChange={(e) => setSystemdSlice(e.target.value)} placeholder="fp-tenant.slice" required />
        <input aria-label="AppArmor Profile" value={apparmorProfile} onChange={(e) => setApparmorProfile(e.target.value)} placeholder="fp-tenant" required />
        <input aria-label="Chroot Jail" value={chrootJail} onChange={(e) => setChrootJail(e.target.value)} placeholder="/srv/fusionpanel/tenants/default" required />
        <label style={{ display: 'flex', alignItems: 'center', gap: '4px' }}>
          <input type="checkbox" checked={noNewPrivileges} onChange={(e) => setNoNewPrivileges(e.target.checked)} />
          NoNewPrivileges
        </label>
        <label style={{ display: 'flex', alignItems: 'center', gap: '4px' }}>
          <input type="checkbox" checked={privateTmp} onChange={(e) => setPrivateTmp(e.target.checked)} />
          PrivateTmp
        </label>
        <button type="submit">Save Isolation Profile</button>
      </form>

      {profile && rendered && (
        <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: '12px', marginBottom: '12px' }}>
          <pre style={{ background: '#f5f5f5', padding: '8px', overflowX: 'auto', fontSize: '0.85em' }}>
            {rendered.systemd_slice_unit}
          </pre>
          <pre style={{ background: '#f5f5f5', padding: '8px', overflowX: 'auto', fontSize: '0.85em' }}>
            {rendered.apparmor_profile_text}
          </pre>
        </div>
      )}

      <div style={{ display: 'flex', gap: '8px', alignItems: 'center' }}>
        <input
          aria-label="Target Path"
          value={targetPath}
          onChange={(e) => setTargetPath(e.target.value)}
          style={{ minWidth: '320px' }}
        />
        <button type="button" onClick={() => void handleVerifyAccess()}>
          Verify Access
        </button>
        {verifyResult && (
          <span>
            Decision: <strong>{verifyResult.decision}</strong> &mdash; {verifyResult.reason}
          </span>
        )}
      </div>
    </div>
  );
};

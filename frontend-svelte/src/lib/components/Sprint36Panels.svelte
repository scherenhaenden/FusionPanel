<script lang="ts">
  import { onMount } from 'svelte';
  import { locale, t } from '$lib/localization';
  import { api, type WebsiteRecord } from '$lib/api';
  import type {
    AgplComplianceBundleRecord,
    AuditChainVerifyResult,
    AuditExportConfigView,
    AuditHashChainEntry,
    ProvenancePreflightOutcome,
    ReleaseProvenanceRecord,
    SiteCspPolicyRecord,
    SiteCspRenderedConfig,
    SiteCspReportRecord,
  } from '$lib/types/compliance_ext';

  interface Props {
    sites?: WebsiteRecord[];
    showSecurityCompliance?: boolean;
    showSiteCsp?: boolean;
  }

  let { sites = [], showSecurityCompliance = true, showSiteCsp = true }: Props = $props();

  let err = $state<string | null>(null);
  let notice = $state<string | null>(null);

  // SEC-13: Hash-Chained Audit Log & WORM/Syslog Export
  let entries = $state<AuditHashChainEntry[]>([]);
  let actor = $state('secops@example.test');
  let action = $state('policy.update');
  let resource = $state('tenant:security');
  let verifyResult = $state<AuditChainVerifyResult | null>(null);

  let exportConfig = $state<AuditExportConfigView | null>(null);
  let wormBucket = $state('s3://fp-audit-worm/prod');
  let wormRetentionDays = $state(365);
  let syslogEndpoint = $state('tls://siem.example.test:6514');
  let syslogFormat = $state('rfc5424');
  let syslogAuthToken = $state('');
  let exportEnabled = $state(true);

  // SEC-17: SLSA / Cosign Release Provenance
  let provenances = $state<ReleaseProvenanceRecord[]>([]);
  let provVersion = $state('2.0.0');
  let provSha256 = $state('');
  let provSlsaLevel = $state(3);
  let provSignature = $state('');
  let provBuilderId = $state('https://github.com/slsa-framework/slsa-github-generator');
  let preflightVersion = $state('2.0.0');
  let preflightSha256 = $state('');
  let preflightOutcome = $state<ProvenancePreflightOutcome | null>(null);

  // NODE-15: AGPL-3.0 Source & License Compliance Bundle
  let bundles = $state<AgplComplianceBundleRecord[]>([]);
  let bundleVersion = $state('1.0.0-sprint36');
  let bundleTarballUrl = $state(
    'https://downloads.fusionpanel.local/source/fusionpanel-source.tar.gz',
  );

  // SEC-16: Site CSP
  let selectedSiteId = $state('');
  let cspPolicy = $state<SiteCspPolicyRecord | null>(null);
  let cspRendered = $state<SiteCspRenderedConfig | null>(null);
  let cspReports = $state<SiteCspReportRecord[]>([]);
  let cspErr = $state<string | null>(null);
  let cspNotice = $state<string | null>(null);

  let defaultSrc = $state("'self'");
  let scriptSrc = $state("'self'");
  let styleSrc = $state("'self' 'unsafe-inline'");
  let imgSrc = $state("'self' data:");
  let connectSrc = $state("'self'");
  let reportOnly = $state(false);
  let reportUri = $state('');

  function getErrMsg(e: unknown, fallback: string): string {
    const val = e as { response?: { data?: { error?: { message?: string } } }; message?: string };
    return val?.response?.data?.error?.message || val?.message || fallback;
  }

  async function loadAll() {
    if (!showSecurityCompliance) return;
    try {
      const [chainList, expCfg, provList, bundleList] = await Promise.all([
        api.listAuditHashChain().catch(() => [] as AuditHashChainEntry[]),
        api.getAuditExportConfig().catch(() => null),
        api.listReleaseProvenances().catch(() => [] as ReleaseProvenanceRecord[]),
        api.listAgplBundles().catch(() => [] as AgplComplianceBundleRecord[]),
      ]);
      entries = chainList;
      exportConfig = expCfg;
      if (expCfg) {
        wormBucket = expCfg.worm_bucket;
        wormRetentionDays = expCfg.worm_retention_days;
        syslogEndpoint = expCfg.syslog_endpoint;
        syslogFormat = expCfg.syslog_format;
        exportEnabled = expCfg.enabled;
      }
      provenances = provList;
      bundles = bundleList;
    } catch (e) {
      err = getErrMsg(e, 'Failed to load compliance data');
    }
  }

  onMount(() => {
    void loadAll();
  });

  $effect(() => {
    if (!selectedSiteId && sites.length > 0) {
      selectedSiteId = sites[0].id;
    }
  });

  $effect(() => {
    const siteId = selectedSiteId;
    if (!showSiteCsp || !siteId) return;
    cspErr = null;
    void Promise.all([
      api.getSiteCspPolicy(siteId).catch(() => ({ policy: null, rendered: null })),
      api.listSiteCspReports(siteId).catch(() => [] as SiteCspReportRecord[]),
    ]).then(([cspRes, repList]) => {
      cspPolicy = cspRes.policy;
      cspRendered = cspRes.rendered;
      if (cspRes.policy) {
        defaultSrc = cspRes.policy.default_src;
        scriptSrc = cspRes.policy.script_src;
        styleSrc = cspRes.policy.style_src;
        imgSrc = cspRes.policy.img_src;
        connectSrc = cspRes.policy.connect_src;
        reportOnly = cspRes.policy.report_only;
        reportUri = cspRes.policy.report_uri;
      }
      cspReports = repList;
    });
  });

  async function handleAppendAudit(e: SubmitEvent) {
    e.preventDefault();
    err = null;
    notice = null;
    try {
      const entry = await api.appendAuditHashChain({ actor, action, resource });
      entries = [entry, ...entries];
      notice = `Appended audit entry #${entry.seq}`;
    } catch (e) {
      err = getErrMsg(e, 'Failed to append audit entry');
    }
  }

  async function handleVerifyChain() {
    err = null;
    try {
      verifyResult = await api.verifyAuditHashChain();
    } catch (e) {
      err = getErrMsg(e, 'Failed to verify hash chain');
    }
  }

  async function handleSaveExportConfig(e: SubmitEvent) {
    e.preventDefault();
    err = null;
    notice = null;
    try {
      const cfg = await api.upsertAuditExportConfig({
        worm_bucket: wormBucket,
        worm_retention_days: Number(wormRetentionDays),
        syslog_endpoint: syslogEndpoint,
        syslog_format: syslogFormat,
        syslog_auth_token: syslogAuthToken || undefined,
        enabled: exportEnabled,
      });
      exportConfig = cfg;
      syslogAuthToken = '';
      notice = 'Saved WORM/Syslog export configuration (token redacted).';
    } catch (e) {
      err = getErrMsg(e, 'Failed to save export config');
    }
  }

  async function handleExportChain() {
    err = null;
    notice = null;
    try {
      const batch = await api.exportAuditHashChain();
      notice = `Exported ${batch.exported_count} audit entries to WORM/Syslog.`;
      await loadAll();
    } catch (e) {
      err = getErrMsg(e, 'Failed to export audit entries');
    }
  }

  async function handleRegisterProvenance(e: SubmitEvent) {
    e.preventDefault();
    err = null;
    notice = null;
    try {
      const rec = await api.registerReleaseProvenance({
        version: provVersion,
        artifact_sha256: provSha256,
        slsa_level: Number(provSlsaLevel),
        cosign_signature: provSignature,
        builder_id: provBuilderId,
      });
      provenances = [rec, ...provenances.filter((p) => p.version !== rec.version)];
      notice = `Registered provenance for ${rec.version}`;
    } catch (e) {
      err = getErrMsg(e, 'Failed to register provenance');
    }
  }

  async function handlePreflightCheck(e: SubmitEvent) {
    e.preventDefault();
    err = null;
    try {
      preflightOutcome = await api.preflightReleaseProvenance({
        version: preflightVersion,
        artifact_sha256: preflightSha256,
        min_slsa_level: 2,
      });
    } catch (e) {
      err = getErrMsg(e, 'Preflight check failed');
    }
  }

  async function handleGenerateBundle(e: SubmitEvent) {
    e.preventDefault();
    err = null;
    notice = null;
    try {
      const bundle = await api.generateAgplBundle({
        release_version: bundleVersion,
        source_tarball_url: bundleTarballUrl,
      });
      bundles = [bundle, ...bundles];
      notice = `Generated AGPL-3.0 bundle for ${bundle.release_version}`;
    } catch (e) {
      err = getErrMsg(e, 'Failed to generate AGPL bundle');
    }
  }

  async function handleSaveCsp(e: SubmitEvent) {
    e.preventDefault();
    if (!selectedSiteId) return;
    cspErr = null;
    cspNotice = null;
    try {
      const res = await api.upsertSiteCspPolicy(selectedSiteId, {
        default_src: defaultSrc,
        script_src: scriptSrc,
        style_src: styleSrc,
        img_src: imgSrc,
        connect_src: connectSrc,
        report_only: reportOnly,
        report_uri: reportUri,
      });
      cspPolicy = res.policy;
      cspRendered = res.rendered;
      cspNotice = 'Saved Content Security Policy.';
    } catch (e) {
      cspErr = getErrMsg(e, 'Failed to save CSP policy');
    }
  }
</script>

{#if showSecurityCompliance}
  <div style="margin-top: 24px; display: flex; flex-direction: column; gap: 20px;">
    {#if err}
      <div role="alert" style="padding: 10px; border: 1px solid #f5c2c7; background: #f8d7da; color: #842029; border-radius: 6px;">
        {err}
      </div>
    {/if}
    {#if notice}
      <div role="status" style="padding: 10px; border: 1px solid #badbcc; background: #d1e7dd; color: #0f5132; border-radius: 6px;">
        {notice}
      </div>
    {/if}

    <!-- SEC-13: Hash-Chained Audit Log & WORM/Syslog Export -->
    <section style="padding: 16px; border: 1px solid #ddd; border-radius: 6px;">
      <h3 style="margin-top: 0;">Tamper-Evident Audit Hash Chain &amp; WORM/Syslog Export (SEC-13)</h3>
      <form onsubmit={handleAppendAudit} style="display: flex; flex-wrap: wrap; gap: 8px; margin-bottom: 12px;">
        <input aria-label="Audit Actor" placeholder={t('Actor', $locale)} bind:value={actor} required />
        <input aria-label="Audit Action" placeholder={t('Action', $locale)} bind:value={action} required />
        <input aria-label="Audit Resource" placeholder={t('Resource', $locale)} bind:value={resource} required />
        <button type="submit">Append Audit Entry</button>
        <button type="button" onclick={() => void handleVerifyChain()}>Verify Hash Chain</button>
        <button type="button" onclick={() => void handleExportChain()}>Export Unexported to WORM</button>
      </form>

      {#if verifyResult}
        <div
          data-testid="audit-verify-result"
          style="margin-bottom: 12px; padding: 8px; border-radius: 4px;"
          style:background={verifyResult.valid ? '#d1e7dd' : '#f8d7da'}
        >
          Chain Status: <strong>{verifyResult.valid ? 'VALID' : 'TAMPERED'}</strong> (checked {verifyResult.checked_count} entries{verifyResult.tampered_seq != null ? `, tampered_seq=${verifyResult.tampered_seq}` : ''})
        </div>
      {/if}

      <form onsubmit={handleSaveExportConfig} style="display: flex; flex-wrap: wrap; gap: 8px; margin-bottom: 12px;">
        <input aria-label="WORM Bucket" placeholder="s3://audit-worm/prod" bind:value={wormBucket} />
        <input aria-label="Retention Days" type="number" min={1} bind:value={wormRetentionDays} />
        <input aria-label="Syslog Endpoint" placeholder="tls://siem:6514" bind:value={syslogEndpoint} />
        <select aria-label="Syslog Format" bind:value={syslogFormat}>
          <option value="rfc5424">rfc5424</option>
          <option value="cef">cef</option>
          <option value="json">json</option>
        </select>
        <input aria-label="Syslog Auth Token" type="password" placeholder="Syslog auth token" bind:value={syslogAuthToken} />
        <label style="display: inline-flex; align-items: center; gap: 4px;">
          <input type="checkbox" bind:checked={exportEnabled} />
          {t('Enabled', $locale)}
        </label>
        <button type="submit">Save WORM/Syslog Config</button>
      </form>

      {#if exportConfig}
        <p style="font-size: 0.85em; color: #555;">
          Configured: {exportConfig.worm_bucket} ({exportConfig.worm_retention_days}d) &middot; Syslog: {exportConfig.syslog_endpoint} [{exportConfig.syslog_format}] &middot; Token:
          <code>{exportConfig.syslog_auth_token_configured ? exportConfig.syslog_auth_token_redacted : 'not set'}</code>
        </p>
      {/if}

      {#if entries.length === 0}
        <p style="color: #666; font-size: 0.9em;">No hash-chained audit entries recorded.</p>
      {:else}
        <div style="display: flex; flex-direction: column; gap: 4px;">
          {#each entries.slice(0, 10) as entry (entry.id)}
            <div style="font-size: 0.85em; padding: 6px; border: 1px solid #eee; border-radius: 4px;">
              <strong>#{entry.seq}</strong> {entry.actor} &rarr; <code>{entry.action}</code> ({entry.resource}) &middot;
              <code>{entry.entry_hash.slice(0, 12)}…</code> &middot; {entry.worm_exported ? 'WORM exported' : 'pending export'}
            </div>
          {/each}
        </div>
      {/if}
    </section>

    <!-- SEC-17: SLSA / Cosign Release Provenance -->
    <section style="padding: 16px; border: 1px solid #ddd; border-radius: 6px;">
      <h3 style="margin-top: 0;">SLSA / Cosign Release Provenance (SEC-17)</h3>
      <form onsubmit={handleRegisterProvenance} style="display: flex; flex-wrap: wrap; gap: 8px; margin-bottom: 12px;">
        <input aria-label="Provenance Version" placeholder="2.0.0" bind:value={provVersion} required />
        <input aria-label="Artifact SHA-256" placeholder="64-char SHA-256 hex" bind:value={provSha256} required />
        <input aria-label="SLSA Level" type="number" min={1} max={4} bind:value={provSlsaLevel} required />
        <input aria-label="Cosign Signature" placeholder="Cosign signature" bind:value={provSignature} />
        <input aria-label="Builder ID" placeholder="Builder ID" bind:value={provBuilderId} required />
        <button type="submit">Register Provenance</button>
      </form>

      <form onsubmit={handlePreflightCheck} style="display: flex; flex-wrap: wrap; gap: 8px; margin-bottom: 12px;">
        <input aria-label="Preflight Version" placeholder="Version" bind:value={preflightVersion} required />
        <input aria-label="Preflight SHA-256" placeholder="Artifact SHA-256" bind:value={preflightSha256} required />
        <button type="submit">Run Update Preflight</button>
      </form>

      {#if preflightOutcome}
        <div
          data-testid="provenance-preflight-result"
          style="margin-bottom: 12px; padding: 8px; border-radius: 4px;"
          style:background={preflightOutcome.allowed ? '#d1e7dd' : '#f8d7da'}
        >
          Preflight ({preflightOutcome.version}): <strong>{preflightOutcome.allowed ? 'ALLOWED' : 'REJECTED'}</strong> &mdash; {preflightOutcome.reason}
        </div>
      {/if}

      {#if provenances.length === 0}
        <p style="color: #666; font-size: 0.9em;">No release provenances registered.</p>
      {:else}
        <div style="display: flex; flex-direction: column; gap: 4px;">
          {#each provenances as p (p.id)}
            <div style="font-size: 0.85em; padding: 6px; border: 1px solid #eee; border-radius: 4px;">
              <strong>{p.version}</strong> &middot; SLSA-{p.slsa_level} &middot; {p.verified ? 'Verified' : 'Unverified'} &middot;
              <code>{p.artifact_sha256.slice(0, 12)}…</code>
            </div>
          {/each}
        </div>
      {/if}
    </section>

    <!-- NODE-15: AGPL-3.0 Compliance Bundle -->
    <section style="padding: 16px; border: 1px solid #ddd; border-radius: 6px;">
      <h3 style="margin-top: 0;">AGPL-3.0 Source &amp; License Compliance Bundle (NODE-15)</h3>
      <form onsubmit={handleGenerateBundle} style="display: flex; flex-wrap: wrap; gap: 8px; margin-bottom: 12px;">
        <input aria-label="Bundle Release Version" placeholder="Release version" bind:value={bundleVersion} required />
        <input aria-label="Source Tarball URL" placeholder="Source tarball URL" bind:value={bundleTarballUrl} required />
        <button type="submit">Generate AGPL-3.0 Bundle</button>
      </form>

      {#if bundles.length === 0}
        <p style="color: #666; font-size: 0.9em;">No AGPL-3.0 compliance bundles generated.</p>
      {:else}
        <div style="display: flex; flex-direction: column; gap: 4px;">
          {#each bundles as b (b.id)}
            <div style="font-size: 0.85em; padding: 6px; border: 1px solid #eee; border-radius: 4px;">
              <strong>{b.release_version}</strong> &middot; {b.license_spdx} &middot;
              {b.compliant ? 'Compliant' : 'Non-compliant'} &middot; {b.dependency_notice_count} notices &middot; Offer valid until {b.offer_valid_until} &middot;
              <code>{b.source_tarball_sha256.slice(0, 12)}…</code>
            </div>
          {/each}
        </div>
      {/if}
    </section>
  </div>
{/if}

{#if showSiteCsp && sites.length > 0}
  <section style="margin-top: 24px; padding: 16px; border: 1px solid #ddd; border-radius: 6px;">
    <h3 style="margin-top: 0;">Content Security Policy Builder &amp; Violation Reports (SEC-16)</h3>
    {#if cspErr}
      <div role="alert" style="color: #842029; margin-bottom: 8px;">{cspErr}</div>
    {/if}
    {#if cspNotice}
      <div role="status" style="color: #0f5132; margin-bottom: 8px;">{cspNotice}</div>
    {/if}

    <div style="margin-bottom: 12px;">
      <label>
        Website:
        <select aria-label="CSP Website" bind:value={selectedSiteId}>
          {#each sites as s (s.id)}
            <option value={s.id}>{s.domain}</option>
          {/each}
        </select>
      </label>
    </div>

    <form onsubmit={handleSaveCsp} style="display: grid; grid-template-columns: repeat(auto-fit, minmax(200px, 1fr)); gap: 8px; margin-bottom: 12px;">
      <input aria-label="default-src" placeholder="default-src" bind:value={defaultSrc} required />
      <input aria-label="script-src" placeholder="script-src" bind:value={scriptSrc} required />
      <input aria-label="style-src" placeholder="style-src" bind:value={styleSrc} required />
      <input aria-label="img-src" placeholder="img-src" bind:value={imgSrc} required />
      <input aria-label="connect-src" placeholder="connect-src" bind:value={connectSrc} required />
      <input aria-label="report-uri" placeholder="report-uri (optional)" bind:value={reportUri} />
      <label style="display: inline-flex; align-items: center; gap: 4px;">
        <input type="checkbox" bind:checked={reportOnly} />
        Report-Only
      </label>
      <button type="submit">Save CSP Policy</button>
    </form>

    {#if cspPolicy && cspRendered}
      <div style="margin-bottom: 12px; padding: 8px; background: #f8f9fa; border-radius: 4px; font-size: 0.85em;">
        <div><strong>{cspRendered.header_name}:</strong></div>
        <code>{cspRendered.header_value}</code>
      </div>
    {/if}

    <div>
      <h4 style="margin: 8px 0;">Violation Reports ({cspReports.length})</h4>
      {#if cspReports.length === 0}
        <p style="color: #666; font-size: 0.85em;">No CSP violation reports recorded.</p>
      {:else}
        <div style="display: flex; flex-direction: column; gap: 4px;">
          {#each cspReports as r (r.id)}
            <div style="font-size: 0.85em; padding: 6px; border: 1px solid #eee; border-radius: 4px;">
              <strong>{r.violated_directive}</strong> blocked <code>{r.blocked_uri}</code> on {r.document_uri} ({r.disposition})
            </div>
          {/each}
        </div>
      {/if}
    </div>
  </section>
{/if}

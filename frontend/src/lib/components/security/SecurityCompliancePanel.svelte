<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from '$lib/api';
  import { locale, t } from '$lib/localization';
  import { extractErrorMessage } from '$lib/utils/error';
  import type {
    AgplComplianceBundleRecord,
    AuditChainVerifyResult,
    AuditExportConfigView,
    AuditHashChainEntry,
    ProvenancePreflightOutcome,
    ReleaseProvenanceRecord,
  } from '$lib/types/compliance_ext';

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
  let bundleTarballUrl = $state('https://downloads.fusionpanel.local/source/fusionpanel-source.tar.gz');

  async function loadAll() {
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
      err = extractErrorMessage(e, 'Failed to load compliance data');
    }
  }

  onMount(() => {
    void loadAll();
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
      err = extractErrorMessage(e, 'Failed to append audit entry');
    }
  }

  async function handleVerifyChain() {
    err = null;
    try {
      verifyResult = await api.verifyAuditHashChain();
    } catch (e) {
      err = extractErrorMessage(e, 'Failed to verify hash chain');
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
      err = extractErrorMessage(e, 'Failed to save export config');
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
      err = extractErrorMessage(e, 'Failed to export audit entries');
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
      err = extractErrorMessage(e, 'Failed to register provenance');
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
      err = extractErrorMessage(e, 'Preflight check failed');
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
      err = extractErrorMessage(e, 'Failed to generate AGPL bundle');
    }
  }
</script>

<div class="space-y-6">
  {#if err}
    <div
      role="alert"
      class="rounded-lg border border-red-200 bg-red-50 px-4 py-3 text-sm text-red-700 dark:border-red-900/60 dark:bg-red-950/40 dark:text-red-300"
    >
      {err}
    </div>
  {/if}
  {#if notice}
    <div
      role="status"
      class="rounded-lg border border-emerald-200 bg-emerald-50 px-4 py-3 text-sm text-emerald-700 dark:border-emerald-900/60 dark:bg-emerald-950/40 dark:text-emerald-300"
    >
      {notice}
    </div>
  {/if}

  <section class="fp-card p-6 space-y-5">
    <div>
      <h3 class="text-lg font-semibold text-slate-900 dark:text-zinc-50">
        Tamper-Evident Audit Hash Chain &amp; WORM/Syslog Export (SEC-13)
      </h3>
      <p class="text-sm text-slate-600 dark:text-zinc-400">
        Append cryptographic audit entries, verify chain integrity, and configure WORM/Syslog forwarding.
      </p>
    </div>

    <form onsubmit={handleAppendAudit} class="space-y-3">
      <div class="grid grid-cols-1 gap-3 sm:grid-cols-3">
        <input aria-label="Audit Actor" placeholder={t('Actor', $locale)} bind:value={actor} required class="fp-input" />
        <input aria-label="Audit Action" placeholder={t('Action', $locale)} bind:value={action} required class="fp-input font-mono" />
        <input aria-label="Audit Resource" placeholder={t('Resource', $locale)} bind:value={resource} required class="fp-input font-mono" />
      </div>
      <div class="flex flex-wrap items-center gap-3">
        <button type="submit" class="fp-btn-primary">Append Audit Entry</button>
        <button type="button" onclick={() => void handleVerifyChain()} class="fp-btn-secondary">Verify Hash Chain</button>
        <button type="button" onclick={() => void handleExportChain()} class="fp-btn-secondary">Export Unexported to WORM</button>
      </div>
    </form>

    {#if verifyResult}
      <div
        data-testid="audit-verify-result"
        class="rounded-lg border px-4 py-2.5 text-sm {verifyResult.valid
          ? 'border-emerald-200 bg-emerald-50 text-emerald-800 dark:border-emerald-900/60 dark:bg-emerald-950/40 dark:text-emerald-200'
          : 'border-red-200 bg-red-50 text-red-800 dark:border-red-900/60 dark:bg-red-950/40 dark:text-red-200'}"
      >
        Chain Status: <strong class="font-semibold">{verifyResult.valid ? 'VALID' : 'TAMPERED'}</strong> (checked {verifyResult.checked_count} entries{verifyResult.tampered_seq != null ? `, tampered_seq=${verifyResult.tampered_seq}` : ''})
      </div>
    {/if}

    <form onsubmit={handleSaveExportConfig} class="space-y-3 border-t border-slate-200 pt-4 dark:border-zinc-800">
      <div class="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3">
        <input aria-label="WORM Bucket" placeholder="s3://audit-worm/prod" bind:value={wormBucket} class="fp-input font-mono" />
        <input aria-label="Retention Days" type="number" min={1} bind:value={wormRetentionDays} class="fp-input" />
        <input aria-label="Syslog Endpoint" placeholder="tls://siem:6514" bind:value={syslogEndpoint} class="fp-input font-mono" />
        <select aria-label="Syslog Format" bind:value={syslogFormat} class="fp-select">
          <option value="rfc5424">rfc5424</option>
          <option value="cef">cef</option>
          <option value="json">json</option>
        </select>
        <input
          aria-label="Syslog Auth Token"
          type="password"
          placeholder="Syslog auth token"
          bind:value={syslogAuthToken}
          class="fp-input"
        />
        <label class="inline-flex items-center gap-2 text-sm text-slate-700 dark:text-zinc-300 cursor-pointer">
          <input
            type="checkbox"
            bind:checked={exportEnabled}
            class="h-4 w-4 rounded border-slate-300 text-[var(--brand-primary)] focus:ring-[var(--brand-primary)] dark:border-zinc-700 dark:bg-zinc-900"
          />
          <span>{t('Enabled', $locale)}</span>
        </label>
      </div>
      <div class="flex justify-end">
        <button type="submit" class="fp-btn-secondary">Save WORM/Syslog Config</button>
      </div>
    </form>

    {#if exportConfig}
      <p class="rounded-lg border border-slate-200 bg-slate-50 px-3.5 py-2 text-xs text-slate-600 dark:border-zinc-800 dark:bg-black dark:text-zinc-400">
        Configured: {exportConfig.worm_bucket} ({exportConfig.worm_retention_days}d) &middot; Syslog: {exportConfig.syslog_endpoint} [{exportConfig.syslog_format}] &middot; Token:
        <code class="rounded bg-slate-200 px-1.5 py-0.5 font-mono dark:bg-zinc-900">{exportConfig.syslog_auth_token_configured ? exportConfig.syslog_auth_token_redacted : 'not set'}</code>
      </p>
    {/if}

    {#if entries.length === 0}
      <p class="text-sm text-slate-500 dark:text-zinc-400">No hash-chained audit entries recorded.</p>
    {:else}
      <div class="space-y-2">
        {#each entries.slice(0, 10) as entry (entry.id)}
          <div class="rounded-lg border border-slate-200 bg-slate-50/70 px-3.5 py-2 text-xs text-slate-700 dark:border-zinc-800 dark:bg-black dark:text-zinc-300">
            <strong class="font-semibold text-slate-900 dark:text-zinc-100">#{entry.seq}</strong> {entry.actor} &rarr;
            <code class="rounded bg-slate-200 px-1.5 py-0.5 font-mono dark:bg-zinc-900">{entry.action}</code> ({entry.resource}) &middot;
            <code class="font-mono">{entry.entry_hash.slice(0, 12)}…</code> &middot; {entry.worm_exported ? 'WORM exported' : 'pending export'}
          </div>
        {/each}
      </div>
    {/if}
  </section>

  <div class="grid grid-cols-1 gap-6 lg:grid-cols-2">
    <section class="fp-card p-6 space-y-5">
      <div>
        <h3 class="text-lg font-semibold text-slate-900 dark:text-zinc-50">SLSA / Cosign Release Provenance (SEC-17)</h3>
        <p class="text-sm text-slate-600 dark:text-zinc-400">Register signed artifact attestations and run preflight update checks.</p>
      </div>

      <form onsubmit={handleRegisterProvenance} class="space-y-3">
        <div class="grid grid-cols-1 gap-3 sm:grid-cols-2">
          <input aria-label="Provenance Version" placeholder="2.0.0" bind:value={provVersion} required class="fp-input font-mono" />
          <input aria-label="SLSA Level" type="number" min={1} max={4} bind:value={provSlsaLevel} required class="fp-input" />
          <input aria-label="Artifact SHA-256" placeholder="64-char SHA-256 hex" bind:value={provSha256} required class="fp-input font-mono sm:col-span-2" />
          <input aria-label="Cosign Signature" placeholder="Cosign signature" bind:value={provSignature} class="fp-input font-mono" />
          <input aria-label="Builder ID" placeholder="Builder ID" bind:value={provBuilderId} required class="fp-input font-mono" />
        </div>
        <div class="flex justify-end">
          <button type="submit" class="fp-btn-primary">Register Provenance</button>
        </div>
      </form>

      <form onsubmit={handlePreflightCheck} class="space-y-3 border-t border-slate-200 pt-4 dark:border-zinc-800">
        <div class="grid grid-cols-1 gap-3 sm:grid-cols-2">
          <input aria-label="Preflight Version" placeholder="Version" bind:value={preflightVersion} required class="fp-input font-mono" />
          <input aria-label="Preflight SHA-256" placeholder="Artifact SHA-256" bind:value={preflightSha256} required class="fp-input font-mono" />
        </div>
        <div class="flex justify-end">
          <button type="submit" class="fp-btn-secondary">Run Update Preflight</button>
        </div>
      </form>

      {#if preflightOutcome}
        <div
          data-testid="provenance-preflight-result"
          class="rounded-lg border px-4 py-2.5 text-sm {preflightOutcome.allowed
            ? 'border-emerald-200 bg-emerald-50 text-emerald-800 dark:border-emerald-900/60 dark:bg-emerald-950/40 dark:text-emerald-200'
            : 'border-red-200 bg-red-50 text-red-800 dark:border-red-900/60 dark:bg-red-950/40 dark:text-red-200'}"
        >
          Preflight ({preflightOutcome.version}): <strong class="font-semibold">{preflightOutcome.allowed ? 'ALLOWED' : 'REJECTED'}</strong> &mdash; {preflightOutcome.reason}
        </div>
      {/if}

      {#if provenances.length === 0}
        <p class="text-sm text-slate-500 dark:text-zinc-400">No release provenances registered.</p>
      {:else}
        <div class="space-y-2">
          {#each provenances as p (p.id)}
            <div class="rounded-lg border border-slate-200 bg-slate-50/70 px-3.5 py-2 text-xs text-slate-700 dark:border-zinc-800 dark:bg-black dark:text-zinc-300">
              <strong class="font-semibold text-slate-900 dark:text-zinc-100">{p.version}</strong> &middot; SLSA-{p.slsa_level} &middot; {p.verified ? 'Verified' : 'Unverified'} &middot;
              <code class="font-mono">{p.artifact_sha256.slice(0, 12)}…</code>
            </div>
          {/each}
        </div>
      {/if}
    </section>

    <section class="fp-card p-6 space-y-5">
      <div>
        <h3 class="text-lg font-semibold text-slate-900 dark:text-zinc-50">AGPL-3.0 Source &amp; License Compliance Bundle (NODE-15)</h3>
        <p class="text-sm text-slate-600 dark:text-zinc-400">Generate verifiable AGPL-3.0 source offer and dependency notice manifests.</p>
      </div>

      <form onsubmit={handleGenerateBundle} class="space-y-3">
        <div class="grid grid-cols-1 gap-3">
          <input aria-label="Bundle Release Version" placeholder="Release version" bind:value={bundleVersion} required class="fp-input font-mono" />
          <input aria-label="Source Tarball URL" placeholder="Source tarball URL" bind:value={bundleTarballUrl} required class="fp-input font-mono" />
        </div>
        <div class="flex justify-end">
          <button type="submit" class="fp-btn-primary">Generate AGPL-3.0 Bundle</button>
        </div>
      </form>

      {#if bundles.length === 0}
        <p class="text-sm text-slate-500 dark:text-zinc-400">No AGPL-3.0 compliance bundles generated.</p>
      {:else}
        <div class="space-y-2">
          {#each bundles as b (b.id)}
            <div class="rounded-lg border border-slate-200 bg-slate-50/70 px-3.5 py-2 text-xs text-slate-700 dark:border-zinc-800 dark:bg-black dark:text-zinc-300">
              <strong class="font-semibold text-slate-900 dark:text-zinc-100">{b.release_version}</strong> &middot; {b.license_spdx} &middot;
              {b.compliant ? 'Compliant' : 'Non-compliant'} &middot; {b.dependency_notice_count} notices &middot; Offer valid until {b.offer_valid_until} &middot;
              <code class="font-mono">{b.source_tarball_sha256.slice(0, 12)}…</code>
            </div>
          {/each}
        </div>
      {/if}
    </section>
  </div>
</div>

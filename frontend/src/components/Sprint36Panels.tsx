import { t } from '../localization';
import React, { FormEvent, useEffect, useState } from 'react';
import { api, WebsiteRecord } from '../api';
import {
  AgplComplianceBundleRecord,
  AuditChainVerifyResult,
  AuditExportConfigView,
  AuditHashChainEntry,
  ProvenancePreflightOutcome,
  ReleaseProvenanceRecord,
  SiteCspPolicyRecord,
  SiteCspRenderedConfig,
  SiteCspReportRecord,
} from '../types/compliance_ext';

export const SecurityCompliancePanel: React.FC = () => {
  const [err, setErr] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  // SEC-13: Hash-Chained Audit Log & WORM/Syslog Export
  const [entries, setEntries] = useState<AuditHashChainEntry[]>([]);
  const [actor, setActor] = useState('secops@example.test');
  const [action, setAction] = useState('policy.update');
  const [resource, setResource] = useState('tenant:security');
  const [verifyResult, setVerifyResult] = useState<AuditChainVerifyResult | null>(null);

  const [exportConfig, setExportConfig] = useState<AuditExportConfigView | null>(null);
  const [wormBucket, setWormBucket] = useState('s3://fp-audit-worm/prod');
  const [wormRetentionDays, setWormRetentionDays] = useState(365);
  const [syslogEndpoint, setSyslogEndpoint] = useState('tls://siem.example.test:6514');
  const [syslogFormat, setSyslogFormat] = useState('rfc5424');
  const [syslogAuthToken, setSyslogAuthToken] = useState('');
  const [exportEnabled, setExportEnabled] = useState(true);

  // SEC-17: SLSA / Cosign Release Provenance
  const [provenances, setProvenances] = useState<ReleaseProvenanceRecord[]>([]);
  const [provVersion, setProvVersion] = useState('2.0.0');
  const [provSha256, setProvSha256] = useState('');
  const [provSlsaLevel, setProvSlsaLevel] = useState(3);
  const [provSignature, setProvSignature] = useState('');
  const [provBuilderId, setProvBuilderId] = useState(
    'https://github.com/slsa-framework/slsa-github-generator',
  );
  const [preflightVersion, setPreflightVersion] = useState('2.0.0');
  const [preflightSha256, setPreflightSha256] = useState('');
  const [preflightOutcome, setPreflightOutcome] = useState<ProvenancePreflightOutcome | null>(
    null,
  );

  // NODE-15: AGPL-3.0 Source & License Compliance Bundle
  const [bundles, setBundles] = useState<AgplComplianceBundleRecord[]>([]);
  const [bundleVersion, setBundleVersion] = useState('1.0.0-sprint36');
  const [bundleTarballUrl, setBundleTarballUrl] = useState(
    'https://downloads.fusionpanel.local/source/fusionpanel-source.tar.gz',
  );

  const loadAll = async () => {
    try {
      const [chainList, expCfg, provList, bundleList] = await Promise.all([
        api.listAuditHashChain().catch(() => [] as AuditHashChainEntry[]),
        api.getAuditExportConfig().catch(() => null),
        api.listReleaseProvenances().catch(() => [] as ReleaseProvenanceRecord[]),
        api.listAgplBundles().catch(() => [] as AgplComplianceBundleRecord[]),
      ]);
      setEntries(chainList);
      setExportConfig(expCfg);
      if (expCfg) {
        setWormBucket(expCfg.worm_bucket);
        setWormRetentionDays(expCfg.worm_retention_days);
        setSyslogEndpoint(expCfg.syslog_endpoint);
        setSyslogFormat(expCfg.syslog_format);
        setExportEnabled(expCfg.enabled);
      }
      setProvenances(provList);
      setBundles(bundleList);
    } catch (e: any) {
      setErr(e?.message || 'Failed to load compliance data');
    }
  };

  useEffect(() => {
    void loadAll();
  }, []);

  const handleAppendAudit = async (e: FormEvent) => {
    e.preventDefault();
    setErr(null);
    setNotice(null);
    try {
      const entry = await api.appendAuditHashChain({ actor, action, resource });
      setEntries((prev) => [entry, ...prev]);
      setNotice(`Appended audit entry #${entry.seq}`);
    } catch (e: any) {
      setErr(e?.response?.data?.error?.message || e.message || 'Failed to append audit entry');
    }
  };

  const handleVerifyChain = async () => {
    setErr(null);
    try {
      const res = await api.verifyAuditHashChain();
      setVerifyResult(res);
    } catch (e: any) {
      setErr(e?.response?.data?.error?.message || e.message || 'Failed to verify hash chain');
    }
  };

  const handleSaveExportConfig = async (e: FormEvent) => {
    e.preventDefault();
    setErr(null);
    setNotice(null);
    try {
      const cfg = await api.upsertAuditExportConfig({
        worm_bucket: wormBucket,
        worm_retention_days: Number(wormRetentionDays),
        syslog_endpoint: syslogEndpoint,
        syslog_format: syslogFormat,
        syslog_auth_token: syslogAuthToken || undefined,
        enabled: exportEnabled,
      });
      setExportConfig(cfg);
      setSyslogAuthToken('');
      setNotice('Saved WORM/Syslog export configuration (token redacted).');
    } catch (e: any) {
      setErr(e?.response?.data?.error?.message || e.message || 'Failed to save export config');
    }
  };

  const handleExportChain = async () => {
    setErr(null);
    setNotice(null);
    try {
      const batch = await api.exportAuditHashChain();
      setNotice(`Exported ${batch.exported_count} audit entries to WORM/Syslog.`);
      await loadAll();
    } catch (e: any) {
      setErr(e?.response?.data?.error?.message || e.message || 'Failed to export audit entries');
    }
  };

  const handleRegisterProvenance = async (e: FormEvent) => {
    e.preventDefault();
    setErr(null);
    setNotice(null);
    try {
      const rec = await api.registerReleaseProvenance({
        version: provVersion,
        artifact_sha256: provSha256,
        slsa_level: Number(provSlsaLevel),
        cosign_signature: provSignature,
        builder_id: provBuilderId,
      });
      setProvenances((prev) => [rec, ...prev.filter((p) => p.version !== rec.version)]);
      setNotice(`Registered provenance for ${rec.version}`);
    } catch (e: any) {
      setErr(
        e?.response?.data?.error?.message || e.message || 'Failed to register provenance',
      );
    }
  };

  const handlePreflightCheck = async (e: FormEvent) => {
    e.preventDefault();
    setErr(null);
    try {
      const out = await api.preflightReleaseProvenance({
        version: preflightVersion,
        artifact_sha256: preflightSha256,
        min_slsa_level: 2,
      });
      setPreflightOutcome(out);
    } catch (e: any) {
      setErr(e?.response?.data?.error?.message || e.message || 'Preflight check failed');
    }
  };

  const handleGenerateBundle = async (e: FormEvent) => {
    e.preventDefault();
    setErr(null);
    setNotice(null);
    try {
      const bundle = await api.generateAgplBundle({
        release_version: bundleVersion,
        source_tarball_url: bundleTarballUrl,
      });
      setBundles((prev) => [bundle, ...prev]);
      setNotice(`Generated AGPL-3.0 bundle for ${bundle.release_version}`);
    } catch (e: any) {
      setErr(e?.response?.data?.error?.message || e.message || 'Failed to generate AGPL bundle');
    }
  };

  return (
    <div style={{ marginTop: '24px', display: 'flex', flexDirection: 'column', gap: '20px' }}>
      {err && (
        <div role="alert" style={{ padding: '10px', border: '1px solid #f5c2c7', background: '#f8d7da', color: '#842029', borderRadius: '6px' }}>
          {err}
        </div>
      )}
      {notice && (
        <div role="status" style={{ padding: '10px', border: '1px solid #badbcc', background: '#d1e7dd', color: '#0f5132', borderRadius: '6px' }}>
          {notice}
        </div>
      )}

      {/* SEC-13: Hash-Chained Audit Log & WORM/Syslog Export */}
      <section style={{ padding: '16px', border: '1px solid #ddd', borderRadius: '6px' }}>
        <h3 style={{ marginTop: 0 }}>Tamper-Evident Audit Hash Chain &amp; WORM/Syslog Export (SEC-13)</h3>
        <form onSubmit={handleAppendAudit} style={{ display: 'flex', flexWrap: 'wrap', gap: '8px', marginBottom: '12px' }}>
          <input aria-label="Audit Actor" placeholder={t("Actor")} value={actor} onChange={(e) => setActor(e.target.value)} required />
          <input aria-label="Audit Action" placeholder={t("Action")} value={action} onChange={(e) => setAction(e.target.value)} required />
          <input aria-label="Audit Resource" placeholder={t("Resource")} value={resource} onChange={(e) => setResource(e.target.value)} required />
          <button type="submit">Append Audit Entry</button>
          <button type="button" onClick={handleVerifyChain}>Verify Hash Chain</button>
          <button type="button" onClick={handleExportChain}>Export Unexported to WORM</button>
        </form>

        {verifyResult && (
          <div data-testid="audit-verify-result" style={{ marginBottom: '12px', padding: '8px', background: verifyResult.valid ? '#d1e7dd' : '#f8d7da', borderRadius: '4px' }}>
            Chain Status: <strong>{verifyResult.valid ? 'VALID' : 'TAMPERED'}</strong> (checked {verifyResult.checked_count} entries
            {verifyResult.tampered_seq != null ? `, tampered_seq=${verifyResult.tampered_seq}` : ''})
          </div>
        )}

        <form onSubmit={handleSaveExportConfig} style={{ display: 'flex', flexWrap: 'wrap', gap: '8px', marginBottom: '12px' }}>
          <input aria-label="WORM Bucket" placeholder="s3://audit-worm/prod" value={wormBucket} onChange={(e) => setWormBucket(e.target.value)} />
          <input aria-label="Retention Days" type="number" min={1} value={wormRetentionDays} onChange={(e) => setWormRetentionDays(Number(e.target.value))} />
          <input aria-label="Syslog Endpoint" placeholder="tls://siem:6514" value={syslogEndpoint} onChange={(e) => setSyslogEndpoint(e.target.value)} />
          <select aria-label="Syslog Format" value={syslogFormat} onChange={(e) => setSyslogFormat(e.target.value)}>
            <option value="rfc5424">rfc5424</option>
            <option value="cef">cef</option>
            <option value="json">json</option>
          </select>
          <input aria-label="Syslog Auth Token" type="password" placeholder="Syslog auth token" value={syslogAuthToken} onChange={(e) => setSyslogAuthToken(e.target.value)} />
          <label style={{ display: 'inline-flex', alignItems: 'center', gap: '4px' }}>
            <input type="checkbox" checked={exportEnabled} onChange={(e) => setExportEnabled(e.target.checked)} />{t("Enabled")}</label>
          <button type="submit">Save WORM/Syslog Config</button>
        </form>

        {exportConfig && (
          <p style={{ fontSize: '0.85em', color: '#555' }}>
            Configured: {exportConfig.worm_bucket} ({exportConfig.worm_retention_days}d) &middot; Syslog: {exportConfig.syslog_endpoint} [{exportConfig.syslog_format}] &middot; Token:{' '}
            <code>{exportConfig.syslog_auth_token_configured ? exportConfig.syslog_auth_token_redacted : 'not set'}</code>
          </p>
        )}

        {entries.length === 0 ? (
          <p style={{ color: '#666', fontSize: '0.9em' }}>No hash-chained audit entries recorded.</p>
        ) : (
          <div style={{ display: 'flex', flexDirection: 'column', gap: '4px' }}>
            {entries.slice(0, 10).map((entry) => (
              <div key={entry.id} style={{ fontSize: '0.85em', padding: '6px', border: '1px solid #eee', borderRadius: '4px' }}>
                <strong>#{entry.seq}</strong> {entry.actor} &rarr; <code>{entry.action}</code> ({entry.resource}) &middot;{' '}
                <code>{entry.entry_hash.slice(0, 12)}…</code> &middot; {entry.worm_exported ? 'WORM exported' : 'pending export'}
              </div>
            ))}
          </div>
        )}
      </section>

      {/* SEC-17: SLSA / Cosign Release Provenance */}
      <section style={{ padding: '16px', border: '1px solid #ddd', borderRadius: '6px' }}>
        <h3 style={{ marginTop: 0 }}>SLSA / Cosign Release Provenance (SEC-17)</h3>
        <form onSubmit={handleRegisterProvenance} style={{ display: 'flex', flexWrap: 'wrap', gap: '8px', marginBottom: '12px' }}>
          <input aria-label="Provenance Version" placeholder="2.0.0" value={provVersion} onChange={(e) => setProvVersion(e.target.value)} required />
          <input aria-label="Artifact SHA-256" placeholder="64-char SHA-256 hex" value={provSha256} onChange={(e) => setProvSha256(e.target.value)} required />
          <input aria-label="SLSA Level" type="number" min={1} max={4} value={provSlsaLevel} onChange={(e) => setProvSlsaLevel(Number(e.target.value))} required />
          <input aria-label="Cosign Signature" placeholder="Cosign signature" value={provSignature} onChange={(e) => setProvSignature(e.target.value)} />
          <input aria-label="Builder ID" placeholder="Builder ID" value={provBuilderId} onChange={(e) => setProvBuilderId(e.target.value)} required />
          <button type="submit">Register Provenance</button>
        </form>

        <form onSubmit={handlePreflightCheck} style={{ display: 'flex', flexWrap: 'wrap', gap: '8px', marginBottom: '12px' }}>
          <input aria-label="Preflight Version" placeholder="Version" value={preflightVersion} onChange={(e) => setPreflightVersion(e.target.value)} required />
          <input aria-label="Preflight SHA-256" placeholder="Artifact SHA-256" value={preflightSha256} onChange={(e) => setPreflightSha256(e.target.value)} required />
          <button type="submit">Run Update Preflight</button>
        </form>

        {preflightOutcome && (
          <div data-testid="provenance-preflight-result" style={{ marginBottom: '12px', padding: '8px', background: preflightOutcome.allowed ? '#d1e7dd' : '#f8d7da', borderRadius: '4px' }}>
            Preflight ({preflightOutcome.version}): <strong>{preflightOutcome.allowed ? 'ALLOWED' : 'REJECTED'}</strong> &mdash; {preflightOutcome.reason}
          </div>
        )}

        {provenances.length === 0 ? (
          <p style={{ color: '#666', fontSize: '0.9em' }}>No release provenances registered.</p>
        ) : (
          <div style={{ display: 'flex', flexDirection: 'column', gap: '4px' }}>
            {provenances.map((p) => (
              <div key={p.id} style={{ fontSize: '0.85em', padding: '6px', border: '1px solid #eee', borderRadius: '4px' }}>
                <strong>{p.version}</strong> &middot; SLSA-{p.slsa_level} &middot; {p.verified ? 'Verified' : 'Unverified'} &middot;{' '}
                <code>{p.artifact_sha256.slice(0, 12)}…</code>
              </div>
            ))}
          </div>
        )}
      </section>

      {/* NODE-15: AGPL-3.0 Compliance Bundle */}
      <section style={{ padding: '16px', border: '1px solid #ddd', borderRadius: '6px' }}>
        <h3 style={{ marginTop: 0 }}>AGPL-3.0 Source &amp; License Compliance Bundle (NODE-15)</h3>
        <form onSubmit={handleGenerateBundle} style={{ display: 'flex', flexWrap: 'wrap', gap: '8px', marginBottom: '12px' }}>
          <input aria-label="Bundle Release Version" placeholder="Release version" value={bundleVersion} onChange={(e) => setBundleVersion(e.target.value)} required />
          <input aria-label="Source Tarball URL" placeholder="Source tarball URL" value={bundleTarballUrl} onChange={(e) => setBundleTarballUrl(e.target.value)} required />
          <button type="submit">Generate AGPL-3.0 Bundle</button>
        </form>

        {bundles.length === 0 ? (
          <p style={{ color: '#666', fontSize: '0.9em' }}>No AGPL-3.0 compliance bundles generated.</p>
        ) : (
          <div style={{ display: 'flex', flexDirection: 'column', gap: '4px' }}>
            {bundles.map((b) => (
              <div key={b.id} style={{ fontSize: '0.85em', padding: '6px', border: '1px solid #eee', borderRadius: '4px' }}>
                <strong>{b.release_version}</strong> &middot; {b.license_spdx} &middot;{' '}
                {b.compliant ? 'Compliant' : 'Non-compliant'} &middot; {b.dependency_notice_count} notices &middot; Offer valid until {b.offer_valid_until} &middot;{' '}
                <code>{b.source_tarball_sha256.slice(0, 12)}…</code>
              </div>
            ))}
          </div>
        )}
      </section>
    </div>
  );
};

export const SiteCspPanel: React.FC<{ sites: WebsiteRecord[] }> = ({ sites }) => {
  const [selectedSiteId, setSelectedSiteId] = useState('');
  const [policy, setPolicy] = useState<SiteCspPolicyRecord | null>(null);
  const [rendered, setRendered] = useState<SiteCspRenderedConfig | null>(null);
  const [reports, setReports] = useState<SiteCspReportRecord[]>([]);
  const [err, setErr] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const [defaultSrc, setDefaultSrc] = useState("'self'");
  const [scriptSrc, setScriptSrc] = useState("'self'");
  const [styleSrc, setStyleSrc] = useState("'self' 'unsafe-inline'");
  const [imgSrc, setImgSrc] = useState("'self' data:");
  const [connectSrc, setConnectSrc] = useState("'self'");
  const [reportOnly, setReportOnly] = useState(false);
  const [reportUri, setReportUri] = useState('');

  useEffect(() => {
    if (!selectedSiteId && sites.length > 0) {
      setSelectedSiteId(sites[0].id);
    }
  }, [sites, selectedSiteId]);

  useEffect(() => {
    if (!selectedSiteId) return;
    setErr(null);
    Promise.all([
      api.getSiteCspPolicy(selectedSiteId).catch(() => ({ policy: null, rendered: null })),
      api.listSiteCspReports(selectedSiteId).catch(() => [] as SiteCspReportRecord[]),
    ]).then(([cspRes, repList]) => {
      setPolicy(cspRes.policy);
      setRendered(cspRes.rendered);
      if (cspRes.policy) {
        setDefaultSrc(cspRes.policy.default_src);
        setScriptSrc(cspRes.policy.script_src);
        setStyleSrc(cspRes.policy.style_src);
        setImgSrc(cspRes.policy.img_src);
        setConnectSrc(cspRes.policy.connect_src);
        setReportOnly(cspRes.policy.report_only);
        setReportUri(cspRes.policy.report_uri);
      }
      setReports(repList);
    });
  }, [selectedSiteId]);

  const handleSaveCsp = async (e: FormEvent) => {
    e.preventDefault();
    if (!selectedSiteId) return;
    setErr(null);
    setNotice(null);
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
      setPolicy(res.policy);
      setRendered(res.rendered);
      setNotice('Saved Content Security Policy.');
    } catch (e: any) {
      setErr(e?.response?.data?.error?.message || e.message || 'Failed to save CSP policy');
    }
  };

  if (sites.length === 0) {
    return null;
  }

  return (
    <section style={{ marginTop: '24px', padding: '16px', border: '1px solid #ddd', borderRadius: '6px' }}>
      <h3 style={{ marginTop: 0 }}>Content Security Policy Builder &amp; Violation Reports (SEC-16)</h3>
      {err && <div role="alert" style={{ color: '#842029', marginBottom: '8px' }}>{err}</div>}
      {notice && <div role="status" style={{ color: '#0f5132', marginBottom: '8px' }}>{notice}</div>}

      <div style={{ marginBottom: '12px' }}>
        <label>
          Website:{' '}
          <select aria-label="CSP Website" value={selectedSiteId} onChange={(e) => setSelectedSiteId(e.target.value)}>
            {sites.map((s) => (
              <option key={s.id} value={s.id}>
                {s.domain}
              </option>
            ))}
          </select>
        </label>
      </div>

      <form onSubmit={handleSaveCsp} style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(200px, 1fr))', gap: '8px', marginBottom: '12px' }}>
        <input aria-label="default-src" placeholder="default-src" value={defaultSrc} onChange={(e) => setDefaultSrc(e.target.value)} required />
        <input aria-label="script-src" placeholder="script-src" value={scriptSrc} onChange={(e) => setScriptSrc(e.target.value)} required />
        <input aria-label="style-src" placeholder="style-src" value={styleSrc} onChange={(e) => setStyleSrc(e.target.value)} required />
        <input aria-label="img-src" placeholder="img-src" value={imgSrc} onChange={(e) => setImgSrc(e.target.value)} required />
        <input aria-label="connect-src" placeholder="connect-src" value={connectSrc} onChange={(e) => setConnectSrc(e.target.value)} required />
        <input aria-label="report-uri" placeholder="report-uri (optional)" value={reportUri} onChange={(e) => setReportUri(e.target.value)} />
        <label style={{ display: 'inline-flex', alignItems: 'center', gap: '4px' }}>
          <input type="checkbox" checked={reportOnly} onChange={(e) => setReportOnly(e.target.checked)} />
          Report-Only
        </label>
        <button type="submit">Save CSP Policy</button>
      </form>

      {policy && rendered && (
        <div style={{ marginBottom: '12px', padding: '8px', background: '#f8f9fa', borderRadius: '4px', fontSize: '0.85em' }}>
          <div><strong>{rendered.header_name}:</strong></div>
          <code>{rendered.header_value}</code>
        </div>
      )}

      <div>
        <h4 style={{ margin: '8px 0' }}>Violation Reports ({reports.length})</h4>
        {reports.length === 0 ? (
          <p style={{ color: '#666', fontSize: '0.85em' }}>No CSP violation reports recorded.</p>
        ) : (
          <div style={{ display: 'flex', flexDirection: 'column', gap: '4px' }}>
            {reports.map((r) => (
              <div key={r.id} style={{ fontSize: '0.85em', padding: '6px', border: '1px solid #eee', borderRadius: '4px' }}>
                <strong>{r.violated_directive}</strong> blocked <code>{r.blocked_uri}</code> on {r.document_uri} ({r.disposition})
              </div>
            ))}
          </div>
        )}
      </div>
    </section>
  );
};

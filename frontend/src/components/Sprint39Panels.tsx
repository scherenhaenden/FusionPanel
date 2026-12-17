import { t } from '../localization';
import React, { useEffect, useState } from 'react';
import { api } from '../api';
import {
  DriftCheckReport,
  SdkArtifactMetadata,
  TerraformPlanResult,
  TerraformResourceRecord,
} from '../types/contracts_ext';

const DEFAULT_TF_HCL = `resource "fusionpanel_website" "app" {
  domain = "app.example.test"
  kind = "static"
}

resource "fusionpanel_database" "app_db" {
  name = "app_prod"
  engine = "postgresql"
}`;

export const ContractsSdksTerraformPanel: React.FC = () => {
  const [contractVersion, setContractVersion] = useState<string>('3.1.0');
  const [sdks, setSdks] = useState<SdkArtifactMetadata[]>([]);
  const [driftReport, setDriftReport] = useState<DriftCheckReport | null>(null);
  const [tfState, setTfState] = useState<TerraformResourceRecord[]>([]);
  const [hclContent, setHclContent] = useState<string>(DEFAULT_TF_HCL);
  const [planResult, setPlanResult] = useState<TerraformPlanResult | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [busy, setBusy] = useState<boolean>(false);

  const load = async () => {
    try {
      const [sdksRes, stateRes] = await Promise.all([
        api.getContractsSdks(),
        api.getTerraformState(),
      ]);
      setContractVersion(sdksRes.contract_version);
      setSdks(sdksRes.sdks);
      setTfState(stateRes.resources);
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Failed to load contract & SDK metadata.');
    }
  };

  useEffect(() => {
    void load();
  }, []);

  const handleDriftCheck = async () => {
    setBusy(true);
    setErr(null);
    setNotice(null);
    try {
      const report = await api.runContractDriftCheck();
      setDriftReport(report);
      setNotice(
        report.zero_drift
          ? `Zero drift verified across ${report.checked_routes} routes.`
          : `Drift detected: ${report.missing_in_spec.length} missing, ${report.extra_in_spec.length} extra.`,
      );
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Failed to run OpenAPI drift check.');
    } finally {
      setBusy(false);
    }
  };

  const handlePlan = async () => {
    setBusy(true);
    setErr(null);
    setNotice(null);
    try {
      const plan = await api.planTerraform({ format: 'hcl', content: hclContent });
      setPlanResult(plan);
      setNotice(plan.summary);
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Terraform plan failed.');
    } finally {
      setBusy(false);
    }
  };

  const handleApply = async () => {
    setBusy(true);
    setErr(null);
    setNotice(null);
    try {
      const res = await api.applyTerraform({ format: 'hcl', content: hclContent });
      setTfState(res.resources);
      setNotice(
        `Applied Terraform state (serial #${res.state_serial}): ${res.created} created, ${res.updated} updated.`,
      );
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Terraform apply failed.');
    } finally {
      setBusy(false);
    }
  };

  const handleDestroy = async () => {
    setBusy(true);
    setErr(null);
    setNotice(null);
    try {
      const res = await api.destroyTerraform({ destroy_all: true });
      setTfState([]);
      setNotice(`Destroyed ${res.destroyed_count} Terraform resource(s).`);
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Terraform destroy failed.');
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="space-y-6">
      {err && <div className="text-sm text-red-600 dark:text-red-400">{err}</div>}
      {notice && <div className="text-sm text-emerald-600 dark:text-emerald-400">{notice}</div>}

      <section className="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
        <div className="flex items-center justify-between">
          <div>
            <h2 className="text-lg font-semibold text-gray-900 dark:text-white">
              OpenAPI {contractVersion} Contract & Drift Check
            </h2>
            <p className="text-xs text-gray-500 dark:text-gray-400">
              Canonical OpenAPI 3.1.0 specification at <code>/v1/openapi.json</code>
            </p>
          </div>
          <button
            type="button"
            disabled={busy}
            onClick={() => void handleDriftCheck()}
            className="px-3 py-1.5 text-sm font-medium rounded bg-blue-600 text-white hover:bg-blue-700 disabled:opacity-50"
          >
            Run Drift Check
          </button>
        </div>

        {driftReport && (
          <div className="p-3 rounded bg-gray-50 dark:bg-gray-900 border border-gray-200 dark:border-gray-700 text-xs space-y-1">
            <div className="font-medium text-gray-900 dark:text-white">
              Status: {driftReport.status} ({driftReport.checked_routes} checked /{' '}
              {driftReport.documented_routes} documented)
            </div>
            <div className="font-mono text-gray-500 dark:text-gray-400">
              SHA-256: {driftReport.spec_sha256}
            </div>
          </div>
        )}
      </section>

      <section className="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
        <h2 className="text-lg font-semibold text-gray-900 dark:text-white">
          Typed Client SDKs & Provider Artifacts
        </h2>
        <div className="overflow-x-auto">
          <table className="min-w-full text-xs divide-y divide-gray-200 dark:divide-gray-700">
            <thead>
              <tr className="text-left text-gray-500 dark:text-gray-400">
                <th className="py-2 pr-4">{t("Language")}</th>
                <th className="py-2 pr-4">Package</th>
                <th className="py-2 pr-4">Version</th>
                <th className="py-2 pr-4">Entry Point</th>
                <th className="py-2">SHA-256</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-gray-100 dark:divide-gray-700">
              {sdks.map((sdk) => (
                <tr key={sdk.language}>
                  <td className="py-2 pr-4 font-medium text-gray-900 dark:text-white">
                    {sdk.language}
                  </td>
                  <td className="py-2 pr-4 font-mono text-gray-700 dark:text-gray-300">
                    {sdk.package_name}
                  </td>
                  <td className="py-2 pr-4 text-gray-600 dark:text-gray-300">{sdk.version}</td>
                  <td className="py-2 pr-4 font-mono text-gray-600 dark:text-gray-300">
                    {sdk.entry_point}
                  </td>
                  <td className="py-2 font-mono text-gray-500 dark:text-gray-400">
                    {sdk.sha256.slice(0, 16)}…
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </section>

      <section className="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-4">
        <div className="flex items-center justify-between">
          <h2 className="text-lg font-semibold text-gray-900 dark:text-white">
            Native Terraform Provider (Plan / Apply / Destroy)
          </h2>
          <div className="flex gap-2">
            <button
              type="button"
              disabled={busy}
              onClick={() => void handlePlan()}
              className="px-3 py-1.5 text-sm font-medium rounded border border-gray-300 dark:border-gray-600 text-gray-800 dark:text-gray-200 hover:bg-gray-50 dark:hover:bg-gray-700 disabled:opacity-50"
            >
              Terraform Plan
            </button>
            <button
              type="button"
              disabled={busy}
              onClick={() => void handleApply()}
              className="px-3 py-1.5 text-sm font-medium rounded bg-emerald-600 text-white hover:bg-emerald-700 disabled:opacity-50"
            >
              Terraform Apply
            </button>
            <button
              type="button"
              disabled={busy}
              onClick={() => void handleDestroy()}
              className="px-3 py-1.5 text-sm font-medium rounded bg-red-600 text-white hover:bg-red-700 disabled:opacity-50"
            >
              Terraform Destroy
            </button>
          </div>
        </div>

        <textarea
          aria-label="Terraform HCL"
          rows={7}
          value={hclContent}
          onChange={(e) => setHclContent(e.target.value)}
          className="w-full p-3 font-mono text-xs rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />

        {planResult && (
          <div className="p-3 rounded bg-gray-50 dark:bg-gray-900 border border-gray-200 dark:border-gray-700 text-xs">
            <span className="font-semibold text-gray-900 dark:text-white">
              {planResult.summary}
            </span>
          </div>
        )}

        <div className="space-y-1">
          <h3 className="text-sm font-medium text-gray-700 dark:text-gray-300">
            Active State ({tfState.length} resources)
          </h3>
          {tfState.length === 0 ? (
            <p className="text-xs text-gray-500 dark:text-gray-400">
              No managed Terraform resources in tenant state.
            </p>
          ) : (
            <ul className="space-y-1 text-xs font-mono">
              {tfState.map((r) => (
                <li
                  key={r.id}
                  className="px-2 py-1 rounded bg-gray-50 dark:bg-gray-900 text-gray-800 dark:text-gray-200"
                >
                  {r.address} (serial #{r.state_serial})
                </li>
              ))}
            </ul>
          )}
        </div>
      </section>
    </div>
  );
};

<script lang="ts">
  import { onMount } from 'svelte';
  import { locale, t } from '$lib/localization';
  import { api } from '$lib/api';
  import type {
    DriftCheckReport,
    SdkArtifactMetadata,
    TerraformPlanResult,
    TerraformResourceRecord,
  } from '$lib/types/contracts_ext';

  const DEFAULT_TF_HCL = `resource "fusionpanel_website" "app" {
  domain = "app.example.test"
  kind = "static"
}

resource "fusionpanel_database" "app_db" {
  name = "app_prod"
  engine = "postgresql"
}`;

  let contractVersion = $state<string>('3.1.0');
  let sdks = $state<SdkArtifactMetadata[]>([]);
  let driftReport = $state<DriftCheckReport | null>(null);
  let tfState = $state<TerraformResourceRecord[]>([]);
  let hclContent = $state<string>(DEFAULT_TF_HCL);
  let planResult = $state<TerraformPlanResult | null>(null);
  let notice = $state<string | null>(null);
  let err = $state<string | null>(null);
  let busy = $state<boolean>(false);

  async function load() {
    try {
      const [sdksRes, stateRes] = await Promise.all([
        api.getContractsSdks(),
        api.getTerraformState(),
      ]);
      contractVersion = sdksRes.contract_version;
      sdks = sdksRes.sdks;
      tfState = stateRes.resources;
    } catch (e) {
      err = e instanceof Error ? e.message : 'Failed to load contract & SDK metadata.';
    }
  }

  onMount(() => {
    void load();
  });

  async function handleDriftCheck() {
    busy = true;
    err = null;
    notice = null;
    try {
      const report = await api.runContractDriftCheck();
      driftReport = report;
      notice = report.zero_drift
        ? `Zero drift verified across ${report.checked_routes} routes.`
        : `Drift detected: ${report.missing_in_spec.length} missing, ${report.extra_in_spec.length} extra.`;
    } catch (e) {
      err = e instanceof Error ? e.message : 'Failed to run OpenAPI drift check.';
    } finally {
      busy = false;
    }
  }

  async function handlePlan() {
    busy = true;
    err = null;
    notice = null;
    try {
      const plan = await api.planTerraform({ format: 'hcl', content: hclContent });
      planResult = plan;
      notice = plan.summary;
    } catch (e) {
      err = e instanceof Error ? e.message : 'Terraform plan failed.';
    } finally {
      busy = false;
    }
  }

  async function handleApply() {
    busy = true;
    err = null;
    notice = null;
    try {
      const res = await api.applyTerraform({ format: 'hcl', content: hclContent });
      tfState = res.resources;
      notice = `Applied Terraform state (serial #${res.state_serial}): ${res.created} created, ${res.updated} updated.`;
    } catch (e) {
      err = e instanceof Error ? e.message : 'Terraform apply failed.';
    } finally {
      busy = false;
    }
  }

  async function handleDestroy() {
    busy = true;
    err = null;
    notice = null;
    try {
      const res = await api.destroyTerraform({ destroy_all: true });
      tfState = [];
      notice = `Destroyed ${res.destroyed_count} Terraform resource(s).`;
    } catch (e) {
      err = e instanceof Error ? e.message : 'Terraform destroy failed.';
    } finally {
      busy = false;
    }
  }
</script>

<div class="space-y-6">
  {#if err}
    <div class="text-sm text-red-600 dark:text-red-400">{err}</div>
  {/if}
  {#if notice}
    <div class="text-sm text-emerald-600 dark:text-emerald-400">{notice}</div>
  {/if}

  <section class="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
    <div class="flex items-center justify-between">
      <div>
        <h2 class="text-lg font-semibold text-gray-900 dark:text-white">
          OpenAPI {contractVersion} Contract &amp; Drift Check
        </h2>
        <p class="text-xs text-gray-500 dark:text-gray-400">
          Canonical OpenAPI 3.1.0 specification at <code>/v1/openapi.json</code>
        </p>
      </div>
      <button
        type="button"
        disabled={busy}
        onclick={() => void handleDriftCheck()}
        class="px-3 py-1.5 text-sm font-medium rounded bg-blue-600 text-white hover:bg-blue-700 disabled:opacity-50"
      >
        Run Drift Check
      </button>
    </div>

    {#if driftReport}
      <div class="p-3 rounded bg-gray-50 dark:bg-gray-900 border border-gray-200 dark:border-gray-700 text-xs space-y-1">
        <div class="font-medium text-gray-900 dark:text-white">
          Status: {driftReport.status} ({driftReport.checked_routes} checked /
          {driftReport.documented_routes} documented)
        </div>
        <div class="font-mono text-gray-500 dark:text-gray-400">
          SHA-256: {driftReport.spec_sha256}
        </div>
      </div>
    {/if}
  </section>

  <section class="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
    <h2 class="text-lg font-semibold text-gray-900 dark:text-white">
      Typed Client SDKs &amp; Provider Artifacts
    </h2>
    <div class="overflow-x-auto">
      <table class="min-w-full text-xs divide-y divide-gray-200 dark:divide-gray-700">
        <thead>
          <tr class="text-left text-gray-500 dark:text-gray-400">
            <th class="py-2 pr-4">{t('Language', $locale)}</th>
            <th class="py-2 pr-4">Package</th>
            <th class="py-2 pr-4">Version</th>
            <th class="py-2 pr-4">Entry Point</th>
            <th class="py-2">SHA-256</th>
          </tr>
        </thead>
        <tbody class="divide-y divide-gray-100 dark:divide-gray-700">
          {#each sdks as sdk (sdk.language)}
            <tr>
              <td class="py-2 pr-4 font-medium text-gray-900 dark:text-white">
                {sdk.language}
              </td>
              <td class="py-2 pr-4 font-mono text-gray-700 dark:text-gray-300">
                {sdk.package_name}
              </td>
              <td class="py-2 pr-4 text-gray-600 dark:text-gray-300">{sdk.version}</td>
              <td class="py-2 pr-4 font-mono text-gray-600 dark:text-gray-300">
                {sdk.entry_point}
              </td>
              <td class="py-2 font-mono text-gray-500 dark:text-gray-400">
                {sdk.sha256.slice(0, 16)}…
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  </section>

  <section class="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-4">
    <div class="flex items-center justify-between">
      <h2 class="text-lg font-semibold text-gray-900 dark:text-white">
        Native Terraform Provider (Plan / Apply / Destroy)
      </h2>
      <div class="flex gap-2">
        <button
          type="button"
          disabled={busy}
          onclick={() => void handlePlan()}
          class="px-3 py-1.5 text-sm font-medium rounded border border-gray-300 dark:border-gray-600 text-gray-800 dark:text-gray-200 hover:bg-gray-50 dark:hover:bg-gray-700 disabled:opacity-50"
        >
          Terraform Plan
        </button>
        <button
          type="button"
          disabled={busy}
          onclick={() => void handleApply()}
          class="px-3 py-1.5 text-sm font-medium rounded bg-emerald-600 text-white hover:bg-emerald-700 disabled:opacity-50"
        >
          Terraform Apply
        </button>
        <button
          type="button"
          disabled={busy}
          onclick={() => void handleDestroy()}
          class="px-3 py-1.5 text-sm font-medium rounded bg-red-600 text-white hover:bg-red-700 disabled:opacity-50"
        >
          Terraform Destroy
        </button>
      </div>
    </div>

    <textarea
      aria-label="Terraform HCL"
      rows={7}
      bind:value={hclContent}
      class="w-full p-3 font-mono text-xs rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
    ></textarea>

    {#if planResult}
      <div class="p-3 rounded bg-gray-50 dark:bg-gray-900 border border-gray-200 dark:border-gray-700 text-xs">
        <span class="font-semibold text-gray-900 dark:text-white">
          {planResult.summary}
        </span>
      </div>
    {/if}

    <div class="space-y-1">
      <h3 class="text-sm font-medium text-gray-700 dark:text-gray-300">
        Active State ({tfState.length} resources)
      </h3>
      {#if tfState.length === 0}
        <p class="text-xs text-gray-500 dark:text-gray-400">
          No managed Terraform resources in tenant state.
        </p>
      {:else}
        <ul class="space-y-1 text-xs font-mono">
          {#each tfState as r (r.id)}
            <li class="px-2 py-1 rounded bg-gray-50 dark:bg-gray-900 text-gray-800 dark:text-gray-200">
              {r.address} (serial #{r.state_serial})
            </li>
          {/each}
        </ul>
      {/if}
    </div>
  </section>
</div>

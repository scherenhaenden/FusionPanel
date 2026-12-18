<script lang="ts">
  import { locale, t } from '$lib/localization';
  import PluginExtensions from '$lib/components/PluginExtensions.svelte';
  import SiteTerminal from '$lib/components/SiteTerminal.svelte';
  import type {
    ApplyWebsiteTlsRequest,
    WebsiteRecord,
    WebsiteTlsMode,
    WebsiteTlsRecord,
    WebsiteTlsState,
  } from '$lib/api';

  interface Props {
    site: WebsiteRecord;
    tls?: WebsiteTlsRecord | null;
    isTlsLoading?: boolean;
    isTlsSubmitting?: boolean;
    tlsError?: string | null;
    onApplyTls?: (site: WebsiteRecord, request: ApplyWebsiteTlsRequest) => Promise<boolean>;
    onDeleteTls?: (site: WebsiteRecord) => Promise<void>;
    onClose: () => void;
  }

  let {
    site,
    tls = null,
    isTlsLoading = false,
    isTlsSubmitting = false,
    tlsError = null,
    onApplyTls,
    onDeleteTls,
    onClose,
  }: Props = $props();

  const DEFAULT_ACME_DIRECTORY_URL = 'https://acme-v02.api.letsencrypt.org/directory';

  const stateLabels: Record<WebsiteRecord['state'], string> = {
    provisioning: 'Provisioning',
    active: 'Active',
    failed: 'Failed',
    deleting: 'Deleting',
  };

  const tlsStateLabels: Record<WebsiteTlsState, string> = {
    disabled: 'Disabled',
    provisioning: 'Provisioning',
    active: 'Active',
    failed: 'Failed',
    deleting: 'Deleting',
  };

  const tlsModeLabels: Record<WebsiteTlsMode, string> = {
    acme_http01: 'ACME HTTP-01',
    acme_dns01: 'ACME DNS-01 (Wildcard)',
    custom_pem: 'Custom PEM',
  };

  let terminalOpen = $state(false);
  let mode = $state<WebsiteTlsMode>('acme_http01');
  let acmeDirectoryUrl = $state(DEFAULT_ACME_DIRECTORY_URL);
  let contactEmail = $state('');
  let certificatePem = $state('');
  let privateKeyPem = $state('');
  let validationError = $state<string | null>(null);

  $effect(() => {
    void site.id;
    const tlsMode = tls?.mode;
    const tlsDir = tls?.acme_directory_url;
    const tlsEmail = tls?.contact_email;

    mode = tlsMode || 'acme_http01';
    acmeDirectoryUrl = tlsDir || DEFAULT_ACME_DIRECTORY_URL;
    contactEmail = tlsEmail || '';
    certificatePem = '';
    privateKeyPem = '';
    validationError = null;
  });

  let tlsState = $derived<WebsiteTlsState>(tls?.state || 'disabled');
  let isTlsBusy = $derived(
    isTlsLoading || isTlsSubmitting || tlsState === 'provisioning' || tlsState === 'deleting'
  );
  let canConfigureTls = $derived(site.state === 'active' && !isTlsBusy);

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    if (!onApplyTls || !canConfigureTls) return;

    validationError = null;
    let payload: ApplyWebsiteTlsRequest;

    if (mode === 'acme_http01' || mode === 'acme_dns01') {
      const directory = acmeDirectoryUrl.trim();
      if (!directory || (!directory.startsWith('https://') && !directory.startsWith('http://'))) {
        validationError = 'ACME directory URL must start with http:// or https://.';
        return;
      }
      const trimmedEmail = contactEmail.trim();
      payload =
        mode === 'acme_dns01'
          ? {
              mode: 'acme_dns01',
              acme_directory_url: directory,
              dns_provider: 'local_dns',
              wildcard_san: true,
              ...(trimmedEmail ? { contact_email: trimmedEmail } : {}),
            }
          : {
              mode: 'acme_http01',
              acme_directory_url: directory,
              ...(trimmedEmail ? { contact_email: trimmedEmail } : {}),
            };
    } else {
      const cert = certificatePem.trim();
      const key = privateKeyPem.trim();
      if (!cert.includes('-----BEGIN CERTIFICATE-----') || !key.includes('-----BEGIN')) {
        validationError = 'Provide both a valid PEM certificate and private key.';
        return;
      }
      payload = {
        mode: 'custom_pem',
        certificate_pem: cert,
        private_key_pem: key,
      };
    }

    const ok = await onApplyTls(site, payload);
    if (ok) {
      certificatePem = '';
      privateKeyPem = '';
    }
  }
</script>

<section
  aria-labelledby="site-detail-heading"
  class="rounded-lg border border-gray-200 bg-white p-5 dark:border-gray-700 dark:bg-gray-800"
>
  <div class="mb-5 flex flex-wrap items-center justify-between gap-3">
    <div>
      <h2 id="site-detail-heading" class="text-xl font-semibold text-gray-900 dark:text-white">
        {site.domain}
      </h2>
      <p class="mt-1 text-sm text-gray-600 dark:text-gray-300">Website details</p>
    </div>
    <button
      type="button"
      onclick={onClose}
      class="rounded border border-gray-300 px-3 py-2 text-sm hover:bg-gray-50 dark:border-gray-600 dark:hover:bg-gray-700"
    >
      Back to websites
    </button>
  </div>

  <button
    type="button"
    class="mb-4 rounded border px-3 py-2 text-sm"
    onclick={() => (terminalOpen = !terminalOpen)}
  >
    {terminalOpen ? 'Close SSH terminal' : 'Open SSH terminal'}
  </button>

  {#if terminalOpen}
    {#key site.id}
      <SiteTerminal siteId={site.id} />
    {/key}
  {/if}

  <dl class="grid gap-4 sm:grid-cols-2">
    <div>
      <dt class="text-sm font-medium text-gray-600 dark:text-gray-300">Domain</dt>
      <dd class="mt-1 break-all text-gray-900 dark:text-white">{site.domain}</dd>
    </div>
    <div>
      <dt class="text-sm font-medium text-gray-600 dark:text-gray-300">Type</dt>
      <dd class="mt-1 text-gray-900 dark:text-white">
        {site.kind === 'static' ? 'Static site' : 'Reverse proxy'}
      </dd>
    </div>
    <div>
      <dt class="text-sm font-medium text-gray-600 dark:text-gray-300">{t('State', $locale)}</dt>
      <dd class="mt-1 text-gray-900 dark:text-white">{stateLabels[site.state]}</dd>
    </div>
    <div>
      <dt class="text-sm font-medium text-gray-600 dark:text-gray-300">TLS / SSL</dt>
      <dd class="mt-1 text-gray-900 dark:text-white">
        {isTlsLoading
          ? 'Loading…'
          : `${tlsStateLabels[tlsState]}${tls && tlsState !== 'disabled' ? ` (${tlsModeLabels[tls.mode]})` : ''}`}
      </dd>
    </div>
    <div>
      <dt class="text-sm font-medium text-gray-600 dark:text-gray-300">PHP-FPM</dt>
      <dd class="mt-1 text-gray-900 dark:text-white">Deferred</dd>
    </div>
    {#if site.kind === 'static'}
      <div>
        <dt class="text-sm font-medium text-gray-600 dark:text-gray-300">Document root</dt>
        <dd class="mt-1 break-all text-gray-900 dark:text-white">{site.document_root}</dd>
      </div>
    {:else if site.kind === 'managed_runtime'}
      <div>
        <dt class="text-sm font-medium text-gray-600 dark:text-gray-300">Managed runtime</dt>
        <dd class="mt-1 break-all text-gray-900 dark:text-white">
          {site.runtime} {site.runtime_version} ({site.entrypoint} on :{site.port})
        </dd>
      </div>
    {:else}
      <div>
        <dt class="text-sm font-medium text-gray-600 dark:text-gray-300">Upstream URL</dt>
        <dd class="mt-1 break-all text-gray-900 dark:text-white">{site.upstream_url}</dd>
      </div>
    {/if}
    <div>
      <dt class="text-sm font-medium text-gray-600 dark:text-gray-300">{t('Created', $locale)}</dt>
      <dd class="mt-1 text-gray-900 dark:text-white">{site.created_at}</dd>
    </div>
    <div>
      <dt class="text-sm font-medium text-gray-600 dark:text-gray-300">Last updated</dt>
      <dd class="mt-1 text-gray-900 dark:text-white">{site.updated_at}</dd>
    </div>
  </dl>

  {#if site.last_error}
    <div
      role="alert"
      class="mt-5 rounded border border-red-300 bg-red-50 px-4 py-3 text-red-800 dark:border-red-800 dark:bg-red-950 dark:text-red-200"
    >
      {site.last_error}
    </div>
  {/if}

  <div class="mt-6 border-t border-gray-200 pt-5 dark:border-gray-700">
    <div class="mb-3 flex flex-wrap items-center justify-between gap-2">
      <div>
        <h3 class="text-base font-semibold text-gray-900 dark:text-white">
          TLS / SSL configuration
        </h3>
        <p class="text-sm text-gray-600 dark:text-gray-300">
          Configure HTTPS using ACME HTTP-01 or a custom PEM certificate and private key.
        </p>
      </div>
      {#if tls && tlsState !== 'disabled' && onDeleteTls}
        <button
          type="button"
          onclick={() => void onDeleteTls(site)}
          disabled={isTlsBusy || site.state !== 'active'}
          class="rounded border border-red-300 px-3 py-1.5 text-sm font-medium text-red-700 hover:bg-red-50 disabled:opacity-50 dark:border-red-700 dark:text-red-300 dark:hover:bg-red-950"
        >
          Remove TLS
        </button>
      {/if}
    </div>

    {#if tlsError || tls?.last_error || validationError}
      <div
        role="alert"
        class="mb-4 rounded border border-red-300 bg-red-50 px-4 py-3 text-sm text-red-800 dark:border-red-800 dark:bg-red-950 dark:text-red-200"
      >
        {validationError || tlsError || tls?.last_error}
      </div>
    {/if}

    <form onsubmit={handleSubmit} class="space-y-4">
      <div class="flex flex-wrap gap-4">
        <label class="flex items-center gap-2 text-sm text-gray-800 dark:text-gray-200">
          <input
            type="radio"
            name="tls-mode"
            value="acme_http01"
            checked={mode === 'acme_http01'}
            onchange={() => (mode = 'acme_http01')}
            disabled={!canConfigureTls}
          />
          ACME HTTP-01
        </label>
        <label class="flex items-center gap-2 text-sm text-gray-800 dark:text-gray-200">
          <input
            type="radio"
            name="tls-mode"
            value="acme_dns01"
            checked={mode === 'acme_dns01'}
            onchange={() => (mode = 'acme_dns01')}
            disabled={!canConfigureTls}
          />
          ACME DNS-01 (Wildcard)
        </label>
        <label class="flex items-center gap-2 text-sm text-gray-800 dark:text-gray-200">
          <input
            type="radio"
            name="tls-mode"
            value="custom_pem"
            checked={mode === 'custom_pem'}
            onchange={() => (mode = 'custom_pem')}
            disabled={!canConfigureTls}
          />
          Custom PEM
        </label>
      </div>

      {#if mode === 'acme_http01' || mode === 'acme_dns01'}
        <div class="grid gap-4 sm:grid-cols-2">
          <div>
            <label
              for="tls-acme-directory"
              class="block text-sm font-medium text-gray-700 dark:text-gray-200"
            >
              ACME directory URL
            </label>
            <input
              id="tls-acme-directory"
              type="url"
              bind:value={acmeDirectoryUrl}
              disabled={!canConfigureTls}
              class="mt-1 w-full rounded border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            />
          </div>
          <div>
            <label
              for="tls-contact-email"
              class="block text-sm font-medium text-gray-700 dark:text-gray-200"
            >
              Contact email (optional)
            </label>
            <input
              id="tls-contact-email"
              type="email"
              bind:value={contactEmail}
              disabled={!canConfigureTls}
              placeholder="ops@example.com"
              class="mt-1 w-full rounded border border-gray-300 bg-white px-3 py-2 text-sm text-gray-900 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            />
          </div>
        </div>
      {:else}
        <div class="grid gap-4 sm:grid-cols-2">
          <div>
            <label
              for="tls-certificate-pem"
              class="block text-sm font-medium text-gray-700 dark:text-gray-200"
            >
              Certificate PEM
            </label>
            <textarea
              id="tls-certificate-pem"
              rows={5}
              bind:value={certificatePem}
              disabled={!canConfigureTls}
              placeholder="-----BEGIN CERTIFICATE-----"
              class="mt-1 w-full rounded border border-gray-300 bg-white px-3 py-2 font-mono text-xs text-gray-900 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            ></textarea>
          </div>
          <div>
            <label
              for="tls-private-key-pem"
              class="block text-sm font-medium text-gray-700 dark:text-gray-200"
            >
              Private key PEM
            </label>
            <textarea
              id="tls-private-key-pem"
              rows={5}
              bind:value={privateKeyPem}
              disabled={!canConfigureTls}
              placeholder="-----BEGIN PRIVATE KEY-----"
              class="mt-1 w-full rounded border border-gray-300 bg-white px-3 py-2 font-mono text-xs text-gray-900 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            ></textarea>
          </div>
        </div>
      {/if}

      <div class="flex items-center gap-3">
        <button
          type="submit"
          disabled={!canConfigureTls || !onApplyTls}
          class="rounded brand-button px-4 py-2 text-sm font-medium text-white disabled:opacity-50"
        >
          {isTlsSubmitting
            ? 'Applying TLS…'
            : tlsState === 'active'
              ? 'Update TLS'
              : 'Enable TLS'}
        </button>
        {#if site.state !== 'active'}
          <span class="text-xs text-gray-500 dark:text-gray-400">
            Website must be active before configuring TLS.
          </span>
        {/if}
      </div>
    </form>
  </div>
  <PluginExtensions slot="site_details" siteId={site.id} />
</section>

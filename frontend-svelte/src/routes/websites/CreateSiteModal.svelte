<script lang="ts">
  import { locale, t } from '$lib/localization';
  import type { CreateWebsiteRequest } from '$lib/api';
  import { isValidFQDN, validateDocumentRoot, validateUpstreamUrl } from './utils';

  interface Props {
    isOpen: boolean;
    isSubmitting: boolean;
    submitError: string | null;
    onClose: () => void;
    onSubmit: (data: CreateWebsiteRequest) => Promise<void>;
  }

  let { isOpen, isSubmitting, submitError, onClose, onSubmit }: Props = $props();

  type WebsiteKind = CreateWebsiteRequest['kind'];

  let domain = $state('');
  let kind = $state<WebsiteKind>('static');
  let documentRoot = $state('');
  let upstreamUrl = $state('');
  let runtime = $state<'nodejs' | 'python'>('nodejs');
  let runtimeVersion = $state('22-alpine');
  let entrypoint = $state('server.js');
  let runtimePort = $state('3000');
  let runtimeImage = $state(
    'node:22-alpine@sha256:0000000000000000000000000000000000000000000000000000000000000001'
  );
  let validationError = $state<string | null>(null);

  let dialogEl = $state<HTMLDivElement | undefined>();
  let previousFocus: HTMLElement | null = null;

  $effect(() => {
    const open = isOpen;
    const dialog = dialogEl;
    if (!open) {
      previousFocus?.focus();
      previousFocus = null;
      domain = '';
      kind = 'static';
      documentRoot = '';
      upstreamUrl = '';
      validationError = null;
      return;
    }

    if (!previousFocus && document.activeElement instanceof HTMLElement) {
      previousFocus = document.activeElement;
    }

    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape' && !isSubmitting) {
        event.preventDefault();
        onClose();
      }

      if (event.key !== 'Tab') return;
      const focusable = dialog?.querySelectorAll<HTMLElement>(
        'input:not(:disabled), button:not(:disabled)'
      );
      if (!focusable?.length) {
        event.preventDefault();
        dialog?.focus();
        return;
      }

      const first = focusable[0];
      const last = focusable[focusable.length - 1];
      if (event.shiftKey && document.activeElement === first) {
        event.preventDefault();
        last.focus();
      } else if (!event.shiftKey && document.activeElement === last) {
        event.preventDefault();
        first.focus();
      }
    };

    document.addEventListener('keydown', handleKeyDown);
    dialog?.querySelector<HTMLElement>('input:not(:disabled)')?.focus();
    return () => {
      document.removeEventListener('keydown', handleKeyDown);
    };
  });

  function handleDomainChange(value: string) {
    const previousDomain = domain.trim().toLowerCase();
    const previousDefaultRoot = previousDomain ? `/srv/fusionpanel/sites/${previousDomain}` : '';
    const nextDomain = value.trim().toLowerCase();
    domain = value;
    if (!documentRoot || documentRoot === previousDefaultRoot) {
      documentRoot = nextDomain ? `/srv/fusionpanel/sites/${nextDomain}` : '';
    }
    validationError = null;
  }

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    const canonicalDomain = domain.trim().toLowerCase();
    if (!isValidFQDN(canonicalDomain)) {
      validationError = 'Enter a valid ASCII domain name, such as app.local.';
      return;
    }

    if (kind === 'static') {
      const pathError = validateDocumentRoot(documentRoot, canonicalDomain);
      if (pathError) {
        validationError = pathError;
        return;
      }
      validationError = null;
      await onSubmit({ domain: canonicalDomain, kind: 'static', document_root: documentRoot });
      return;
    }

    if (kind === 'managed_runtime') {
      const parsedPort = Number.parseInt(runtimePort, 10);
      if (!Number.isInteger(parsedPort) || parsedPort < 1024 || parsedPort > 65535) {
        validationError = 'Runtime port must be between 1024 and 65535.';
        return;
      }
      if (!entrypoint.trim() || !runtimeVersion.trim() || !runtimeImage.includes('@sha256:')) {
        validationError = 'Enter a runtime version, entrypoint, and sha256-pinned image.';
        return;
      }
      validationError = null;
      await onSubmit({
        domain: canonicalDomain,
        kind: 'managed_runtime',
        runtime,
        runtime_version: runtimeVersion.trim(),
        entrypoint: entrypoint.trim(),
        port: parsedPort,
        image: runtimeImage.trim(),
      });
      return;
    }

    const upstreamError = validateUpstreamUrl(upstreamUrl);
    if (upstreamError) {
      validationError = upstreamError;
      return;
    }
    validationError = null;
    await onSubmit({ domain: canonicalDomain, kind: 'reverse_proxy', upstream_url: upstreamUrl });
  }
</script>

{#if isOpen}
  <div class="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4">
    <div
      bind:this={dialogEl}
      role="dialog"
      aria-modal="true"
      aria-labelledby="create-site-heading"
      tabindex="-1"
      class="w-full max-w-xl rounded-lg bg-white p-6 shadow-xl dark:bg-gray-800"
    >
      <h2 id="create-site-heading" class="mb-5 text-xl font-semibold text-gray-900 dark:text-white">
        {t('Create website', $locale)}
      </h2>

      {#if validationError || submitError}
        <div
          role="alert"
          class="mb-4 rounded border border-red-300 bg-red-50 px-4 py-3 text-red-800 dark:border-red-800 dark:bg-red-950 dark:text-red-200"
        >
          {validationError || submitError}
        </div>
      {/if}

      <form onsubmit={handleSubmit} novalidate class="space-y-5">
        <div>
          <label
            for="website-domain"
            class="mb-1 block text-sm font-medium text-gray-800 dark:text-gray-100"
          >
            Domain name
          </label>
          <input
            id="website-domain"
            name="domain"
            type="text"
            autocomplete="url"
            value={domain}
            oninput={(event) => handleDomainChange(event.currentTarget.value)}
            aria-describedby="website-domain-help"
            aria-invalid={Boolean(validationError && !isValidFQDN(domain.trim()))}
            disabled={isSubmitting}
            class="w-full rounded border border-gray-300 p-2 text-gray-900 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            required
          />
          <p id="website-domain-help" class="mt-1 text-sm text-gray-600 dark:text-gray-300">
            Use an ASCII hostname such as app.local.
          </p>
        </div>

        <fieldset disabled={isSubmitting} class="space-y-2">
          <legend class="mb-2 text-sm font-medium text-gray-800 dark:text-gray-100">
            Website type
          </legend>
          <label
            for="website-kind-static"
            class="flex items-center gap-2 text-sm text-gray-800 dark:text-gray-100"
          >
            <input
              id="website-kind-static"
              type="radio"
              name="website-kind"
              value="static"
              checked={kind === 'static'}
              onchange={() => {
                kind = 'static';
                validationError = null;
              }}
            />
            Static site
          </label>
          <label
            for="website-kind-proxy"
            class="flex items-center gap-2 text-sm text-gray-800 dark:text-gray-100"
          >
            <input
              id="website-kind-proxy"
              type="radio"
              name="website-kind"
              value="reverse_proxy"
              checked={kind === 'reverse_proxy'}
              onchange={() => {
                kind = 'reverse_proxy';
                validationError = null;
              }}
            />
            Reverse proxy
          </label>
          <label
            for="website-kind-runtime"
            class="flex items-center gap-2 text-sm text-gray-800 dark:text-gray-100"
          >
            <input
              id="website-kind-runtime"
              type="radio"
              name="website-kind"
              value="managed_runtime"
              checked={kind === 'managed_runtime'}
              onchange={() => {
                kind = 'managed_runtime';
                validationError = null;
              }}
            />
            Managed runtime (Node.js / Python)
          </label>
        </fieldset>

        <div class="rounded border border-gray-200 px-3 py-2 dark:border-gray-700">
          <label
            for="website-php-deferred"
            class="flex items-center gap-2 text-sm font-medium text-gray-700 dark:text-gray-200"
          >
            <input
              id="website-php-deferred"
              type="checkbox"
              checked={false}
              disabled
              aria-describedby="website-php-deferred-help"
            />
            PHP-FPM site
            <span
              class="rounded bg-gray-100 px-2 py-0.5 text-xs text-gray-600 dark:bg-gray-700 dark:text-gray-300"
            >
              Deferred
            </span>
          </label>
          <p id="website-php-deferred-help" class="mt-1 text-sm text-gray-600 dark:text-gray-300">
            PHP provisioning is unavailable in this sprint. This form will not submit PHP site
            work.
          </p>
        </div>

        {#if kind === 'static'}
          <div>
            <label
              for="website-document-root"
              class="mb-1 block text-sm font-medium text-gray-800 dark:text-gray-100"
            >
              Document root
            </label>
            <input
              id="website-document-root"
              name="document_root"
              type="text"
              value={documentRoot}
              oninput={(event) => {
                documentRoot = event.currentTarget.value;
                validationError = null;
              }}
              aria-describedby="website-document-root-help"
              disabled={isSubmitting}
              class="w-full rounded border border-gray-300 p-2 text-gray-900 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
              required
            />
            <p id="website-document-root-help" class="mt-1 text-sm text-gray-600 dark:text-gray-300">
              Must stay under /srv/fusionpanel/sites/{domain.trim().toLowerCase() || 'domain'}.
            </p>
          </div>
        {:else if kind === 'managed_runtime'}
          <div class="space-y-3">
            <div class="grid grid-cols-2 gap-3">
              <div>
                <label
                  for="website-runtime-kind"
                  class="mb-1 block text-sm font-medium text-gray-800 dark:text-gray-100"
                >
                  Runtime
                </label>
                <select
                  id="website-runtime-kind"
                  value={runtime}
                  onchange={(event) => {
                    const next = event.currentTarget.value as 'nodejs' | 'python';
                    runtime = next;
                    runtimeVersion = next === 'nodejs' ? '22-alpine' : '3.12-slim';
                    entrypoint = next === 'nodejs' ? 'server.js' : 'app.py';
                    runtimePort = next === 'nodejs' ? '3000' : '8000';
                    runtimeImage =
                      next === 'nodejs'
                        ? 'node:22-alpine@sha256:0000000000000000000000000000000000000000000000000000000000000001'
                        : 'python:3.12-slim@sha256:0000000000000000000000000000000000000000000000000000000000000002';
                  }}
                  disabled={isSubmitting}
                  class="w-full rounded border border-gray-300 p-2 text-gray-900 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
                >
                  <option value="nodejs">Node.js</option>
                  <option value="python">Python</option>
                </select>
              </div>
              <div>
                <label
                  for="website-runtime-version"
                  class="mb-1 block text-sm font-medium text-gray-800 dark:text-gray-100"
                >
                  Version
                </label>
                <input
                  id="website-runtime-version"
                  type="text"
                  bind:value={runtimeVersion}
                  disabled={isSubmitting}
                  class="w-full rounded border border-gray-300 p-2 text-gray-900 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
                />
              </div>
            </div>
            <div class="grid grid-cols-2 gap-3">
              <div>
                <label
                  for="website-runtime-entrypoint"
                  class="mb-1 block text-sm font-medium text-gray-800 dark:text-gray-100"
                >
                  Entrypoint
                </label>
                <input
                  id="website-runtime-entrypoint"
                  type="text"
                  bind:value={entrypoint}
                  disabled={isSubmitting}
                  class="w-full rounded border border-gray-300 p-2 text-gray-900 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
                />
              </div>
              <div>
                <label
                  for="website-runtime-port"
                  class="mb-1 block text-sm font-medium text-gray-800 dark:text-gray-100"
                >
                  {t('Port', $locale)}
                </label>
                <input
                  id="website-runtime-port"
                  type="number"
                  min={1024}
                  max={65535}
                  bind:value={runtimePort}
                  disabled={isSubmitting}
                  class="w-full rounded border border-gray-300 p-2 text-gray-900 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
                />
              </div>
            </div>
            <div>
              <label
                for="website-runtime-image"
                class="mb-1 block text-sm font-medium text-gray-800 dark:text-gray-100"
              >
                Pinned runtime image
              </label>
              <input
                id="website-runtime-image"
                type="text"
                bind:value={runtimeImage}
                disabled={isSubmitting}
                class="w-full rounded border border-gray-300 p-2 font-mono text-xs text-gray-900 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
              />
            </div>
          </div>
        {:else}
          <div>
            <label
              for="website-upstream-url"
              class="mb-1 block text-sm font-medium text-gray-800 dark:text-gray-100"
            >
              Upstream URL
            </label>
            <input
              id="website-upstream-url"
              name="upstream_url"
              type="url"
              value={upstreamUrl}
              oninput={(event) => {
                upstreamUrl = event.currentTarget.value;
                validationError = null;
              }}
              aria-describedby="website-upstream-url-help"
              disabled={isSubmitting}
              class="w-full rounded border border-gray-300 p-2 text-gray-900 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
              placeholder="http://127.0.0.1:8080"
              required
            />
            <p id="website-upstream-url-help" class="mt-1 text-sm text-gray-600 dark:text-gray-300">
              Use an absolute HTTP or HTTPS URL without credentials, query, or fragment.
            </p>
          </div>
        {/if}

        <div class="flex justify-end gap-2">
          <button
            type="button"
            onclick={onClose}
            disabled={isSubmitting}
            class="rounded border border-gray-300 px-4 py-2 text-gray-800 hover:bg-gray-50 disabled:cursor-not-allowed disabled:opacity-50 dark:border-gray-600 dark:text-gray-100 dark:hover:bg-gray-700"
          >
            {t('Cancel', $locale)}
          </button>
          <button
            type="submit"
            disabled={isSubmitting}
            class="rounded brand-button px-4 py-2 font-medium text-white disabled:cursor-not-allowed disabled:opacity-50"
          >
            {isSubmitting ? 'Submitting…' : 'Create website'}
          </button>
        </div>
      </form>
    </div>
  </div>
{/if}

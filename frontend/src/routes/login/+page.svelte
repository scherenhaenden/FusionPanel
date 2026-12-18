<script lang="ts">
  import { goto } from '$app/navigation';
  import { api } from '$lib/api';
  import { SessionManager } from '$lib/auth/session';
  import { brandStore } from '$lib/branding';
  import { locale, t } from '$lib/localization';
  import LanguageSelect from '$lib/localization/LanguageSelect.svelte';

  let username = $state('');
  let password = $state('');
  let error = $state<string | null>(null);
  let isLoading = $state(false);

  async function handleLogin(e: SubmitEvent) {
    e.preventDefault();
    error = null;
    isLoading = true;

    try {
      await api.login({ username, password });
      SessionManager.markAuthenticated();
      await goto('/');
    } catch (err: unknown) {
      const eObj = err as {
        response?: { data?: { error?: { message?: string } | string } };
        message?: string;
      };
      const respErr = eObj?.response?.data?.error;
      const respMessage = typeof respErr === 'string' ? respErr : respErr?.message;
      error = respMessage || eObj?.message || 'Login failed';
    } finally {
      isLoading = false;
    }
  }
</script>

<div class="min-h-screen flex items-center justify-center bg-slate-50 dark:bg-black text-slate-900 dark:text-zinc-100 py-12 px-4 sm:px-6 lg:px-8">
  <div class="max-w-md w-full space-y-6">
    <div class="fp-card space-y-6">
      <div class="space-y-4">
        <div class="flex items-center justify-between">
          <span class="flex items-center gap-2 font-semibold text-slate-900 dark:text-white">
            {#if $brandStore.logo_url}
              <img src={$brandStore.logo_url} alt="" class="h-8 w-8 object-contain" />
            {/if}
            {$brandStore.brand_name}
          </span>
          <LanguageSelect />
        </div>
        <h2 class="text-center text-2xl font-bold tracking-tight text-slate-900 dark:text-white">
          {t('Sign in to your account', $locale)}
        </h2>
      </div>

      <form class="space-y-4" onsubmit={handleLogin}>
        {#if error}
          <div
            role="alert"
            class="rounded-lg border border-red-200 bg-red-50 px-3.5 py-2.5 text-sm text-center text-red-700 dark:border-red-900/60 dark:bg-red-950/50 dark:text-red-300"
          >
            {error}
          </div>
        {/if}

        <div class="space-y-3">
          <div>
            <input
              name="username"
              type="text"
              required
              autocomplete="username"
              class="fp-input"
              placeholder={t('Username', $locale)}
              aria-label={t('Username', $locale)}
              bind:value={username}
            />
          </div>
          <div>
            <input
              name="password"
              type="password"
              required
              autocomplete="current-password"
              class="fp-input"
              placeholder={t('Password', $locale)}
              aria-label={t('Password', $locale)}
              bind:value={password}
            />
          </div>
        </div>

        <div>
          <button
            type="submit"
            disabled={isLoading}
            class="fp-btn-primary w-full"
          >
            {isLoading ? t('Signing in...', $locale) : t('Sign in', $locale)}
          </button>
        </div>
      </form>
    </div>

    <details class="fp-card !p-4 text-sm">
      <summary class="cursor-pointer select-none font-medium text-slate-900 dark:text-zinc-100 flex items-center justify-between gap-2">
        <span>{t('First-Time Operator Onboarding', $locale)}</span>
        <span class="text-xs font-normal text-slate-500 dark:text-zinc-400">CLI</span>
      </summary>
      <div class="mt-3 space-y-2.5 border-t border-slate-200 dark:border-zinc-800 pt-3 text-xs leading-relaxed text-slate-600 dark:text-zinc-400">
        <p>
          <code class="rounded bg-slate-100 px-1.5 py-0.5 font-mono text-slate-800 dark:bg-zinc-900 dark:text-zinc-200">/etc/fusionpanel/initial-credentials.txt</code>
          holds the <strong class="font-semibold text-slate-900 dark:text-zinc-100">API Admin Token</strong>
          (for <code class="rounded bg-slate-100 px-1 py-0.5 font-mono text-slate-800 dark:bg-zinc-900 dark:text-zinc-200">fusionpanel-cli</code> / REST API
          <code class="rounded bg-slate-100 px-1 py-0.5 font-mono text-slate-800 dark:bg-zinc-900 dark:text-zinc-200">Bearer</code>).
        </p>
        <p>
          Web login requires an <strong class="font-semibold text-slate-900 dark:text-zinc-100">operator username &amp; password</strong> created with:
        </p>
        <pre class="overflow-x-auto rounded-md border border-slate-200 bg-slate-100 p-2.5 font-mono text-[11px] text-slate-900 dark:border-zinc-800 dark:bg-black dark:text-zinc-100"><code>fusionpanel-cli bootstrap operator --username admin --password &lt;PASSWORD&gt;</code></pre>
      </div>
    </details>
  </div>
</div>

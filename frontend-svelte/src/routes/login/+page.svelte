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

<div class="min-h-screen flex items-center justify-center bg-gray-50 dark:bg-gray-900 py-12 px-4 sm:px-6 lg:px-8">
  <div class="max-w-md w-full space-y-8">
    <div>
      <div class="flex items-center justify-between">
        <span class="flex items-center gap-2 font-semibold dark:text-white">
          {#if $brandStore.logo_url}
            <img src={$brandStore.logo_url} alt="" class="h-8 w-8 object-contain" />
          {/if}
          {$brandStore.brand_name}
        </span>
        <LanguageSelect />
      </div>
      <h2 class="mt-6 text-center text-3xl font-extrabold text-gray-900 dark:text-white">
        {t('Sign in to your account', $locale)}
      </h2>
    </div>
    <form class="mt-8 space-y-6" onsubmit={handleLogin}>
      {#if error}
        <div role="alert" class="text-red-500 text-sm text-center">{error}</div>
      {/if}

      <div class="rounded-md shadow-sm -space-y-px">
        <div>
          <input
            name="username"
            type="text"
            required
            class="appearance-none rounded-none relative block w-full px-3 py-2 border border-gray-300 placeholder-gray-500 text-gray-900 rounded-t-md focus:outline-none focus:ring-blue-500 focus:border-blue-500 focus:z-10 sm:text-sm"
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
            class="appearance-none rounded-none relative block w-full px-3 py-2 border border-gray-300 placeholder-gray-500 text-gray-900 rounded-b-md focus:outline-none focus:ring-blue-500 focus:border-blue-500 focus:z-10 sm:text-sm"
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
          class="group relative w-full flex justify-center py-2 px-4 border border-transparent text-sm font-medium rounded-md text-white brand-button focus:outline-none focus:ring-2 focus:ring-offset-2 focus:ring-blue-500"
        >
          {isLoading ? t('Signing in...', $locale) : t('Sign in', $locale)}
        </button>
      </div>
    </form>
  </div>
</div>

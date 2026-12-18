<script lang="ts">
  import type { Snippet } from 'svelte';
  import { onMount } from 'svelte';
  import { goto } from '$app/navigation';
  import { page } from '$app/stores';
  import '../app.css';
  import DashboardLayout from '$lib/components/layout/DashboardLayout.svelte';
  import { SessionManager } from '$lib/auth/session';
  import { api } from '$lib/api';

  interface Props {
    children?: Snippet;
  }

  let { children }: Props = $props();

  let pathname = $derived<string>($page.url.pathname);
  let isPublicRoute = $derived(
    pathname === '/login' || pathname.startsWith('/status/')
  );
  let authenticated = $state(SessionManager.isAuthenticated());

  $effect(() => {
    authenticated = SessionManager.isAuthenticated();
    if (!isPublicRoute && !authenticated) {
      void goto('/login', { replaceState: true });
    }
  });

  onMount(() => {
    const handleUnauthorized = () => {
      SessionManager.clear();
      authenticated = false;
      void goto('/login', { replaceState: true });
    };

    window.addEventListener('unauthorized', handleUnauthorized);

    if (SessionManager.isAuthenticated() && !isPublicRoute) {
      api.getMe().catch(() => {
        SessionManager.clear();
        authenticated = false;
        void goto('/login', { replaceState: true });
      });
    }

    return () => {
      window.removeEventListener('unauthorized', handleUnauthorized);
    };
  });
</script>

{#if isPublicRoute}
  {@render children?.()}
{:else if authenticated}
  <DashboardLayout>
    {@render children?.()}
  </DashboardLayout>
{/if}

<script lang="ts">
  import type { Snippet } from 'svelte';
  import { onMount } from 'svelte';
  import { goto } from '$app/navigation';
  import { page } from '$app/stores';
  import {
    Menu,
    Sun,
    Moon,
    LayoutDashboard,
    Globe,
    Database,
    Network,
    Mail,
    Archive,
    FolderOpen,
    Clock,
    Shield,
    LogOut,
    Settings,
    Server,
    ListChecks,
    Box,
    Activity,
    Cloud,
    Cpu,
    Leaf,
    Lock,
    Layers,
    CheckCircle2,
  } from 'lucide-svelte';
  import LanguageSelect from '$lib/localization/LanguageSelect.svelte';
  import { locale, t } from '$lib/localization';
  import { applyBrand, resetBrand, brandStore } from '$lib/branding';
  import { SessionManager } from '$lib/auth/session';
  import { api } from '$lib/api';

  interface Props {
    children?: Snippet;
  }

  let { children }: Props = $props();

  let sidebarOpen = $state(false);
  let darkMode = $state(
    (() => {
      if (typeof window !== 'undefined') {
        const saved = localStorage.getItem('theme');
        if (saved) return saved === 'dark';
        if (typeof window.matchMedia === 'function') {
          return window.matchMedia('(prefers-color-scheme: dark)').matches;
        }
      }
      return false;
    })()
  );

  onMount(() => {
    let current = true;
    api
      .getWhiteLabelProfile()
      .then((profile) => {
        if (current) applyBrand(profile);
      })
      .catch(() => {});
    return () => {
      current = false;
    };
  });

  $effect(() => {
    if (typeof document === 'undefined') return;
    if (darkMode) {
      document.documentElement.classList.add('dark');
      localStorage.setItem('theme', 'dark');
    } else {
      document.documentElement.classList.remove('dark');
      localStorage.setItem('theme', 'light');
    }
  });

  async function handleLogout() {
    try {
      await api.logout();
    } catch {
      // Ignore errors on logout
    }
    SessionManager.clear();
    resetBrand();
    await goto('/login');
  }

  const navItems = [
    { href: '/', label: 'Dashboard', icon: LayoutDashboard },
    { href: '/websites', label: 'Websites', icon: Globe },
    { href: '/databases', label: 'Databases', icon: Database },
    { href: '/dns', label: 'DNS', icon: Network },
    { href: '/mail', label: 'Mail', icon: Mail },
    { href: '/backups', label: 'Backups', icon: Archive },
    { href: '/files', label: 'Files', icon: FolderOpen },
    { href: '/cron', label: 'Cron Jobs', icon: Clock },
    { href: '/security', label: 'Security', icon: Shield },
    { href: '/administration', label: 'Administration', icon: Settings },
    { href: '/nodes', label: 'Nodes', icon: Server },
    { href: '/jobs', label: 'Jobs', icon: ListChecks },
    { href: '/containers', label: 'Containers', icon: Box },
    { href: '/deployments', label: 'Deployments', icon: Box },
    { href: '/wordpress', label: 'WordPress', icon: Globe },
    { href: '/migrations', label: 'Migrations', icon: Box },
    { href: '/observability', label: 'Observability', icon: Activity },
    { href: '/edge-cloud', label: 'Edge & Zero-Trust', icon: Cloud },
    { href: '/managed-paas', label: 'Managed PaaS', icon: Layers },
    { href: '/ai-platform', label: 'AI & GPU', icon: Cpu },
    { href: '/finops-green', label: 'FinOps & Green', icon: Leaf },
    { href: '/portal-federation', label: 'Portal & Mesh', icon: Network },
    { href: '/fleet-security', label: 'Fleet & PQ Security', icon: Lock },
    { href: '/governance-ops', label: 'Governance & IaC', icon: Settings },
    { href: '/release-gates', label: 'Release Gates v3/v4', icon: CheckCircle2 },
  ] as const;

  function isActive(href: string, pathname: string): boolean {
    return href === '/' ? pathname === '/' : pathname === href || pathname.startsWith(href + '/');
  }
</script>

<div class="min-h-screen bg-gray-100 dark:bg-gray-900 transition-colors duration-200">
  <!-- Navbar -->
  <nav
    style="border-top: 3px solid var(--brand-primary)"
    class="fixed top-0 z-50 w-full bg-white border-b border-gray-200 dark:bg-gray-800 dark:border-gray-700 transition-colors duration-200"
  >
    <div class="px-3 py-3 lg:px-5 lg:pl-3">
      <div class="flex items-center justify-between">
        <div class="flex items-center justify-start rtl:justify-end">
          <button
            type="button"
            onclick={() => (sidebarOpen = !sidebarOpen)}
            class="inline-flex items-center p-2 text-sm text-gray-500 rounded-lg sm:hidden hover:bg-gray-100 focus:outline-none focus:ring-2 focus:ring-gray-200 dark:text-gray-400 dark:hover:bg-gray-700 dark:focus:ring-gray-600"
          >
            <span class="sr-only">{t('Open sidebar', $locale)}</span>
            <Menu class="w-6 h-6" />
          </button>
          <a href="/" class="flex ms-2 md:me-24">
            {#if $brandStore.logo_url}
              <img src={$brandStore.logo_url} alt="" class="mr-2 h-8 w-8 object-contain" />
            {/if}
            <span class="self-center text-xl font-semibold sm:text-2xl whitespace-nowrap dark:text-white">
              {$brandStore.brand_name}
            </span>
          </a>
        </div>
        <div class="flex items-center space-x-2">
          <LanguageSelect />
          <button
            type="button"
            onclick={() => (darkMode = !darkMode)}
            aria-label={t('Toggle dark mode', $locale)}
            class="p-2 text-gray-500 rounded-lg hover:bg-gray-100 focus:outline-none focus:ring-2 focus:ring-gray-200 dark:text-gray-400 dark:hover:bg-gray-700 dark:focus:ring-gray-600"
          >
            {#if darkMode}
              <Sun class="w-5 h-5" />
            {:else}
              <Moon class="w-5 h-5" />
            {/if}
          </button>
          <button
            type="button"
            onclick={handleLogout}
            class="p-2 text-gray-500 rounded-lg hover:bg-gray-100 focus:outline-none focus:ring-2 focus:ring-gray-200 dark:text-gray-400 dark:hover:bg-gray-700 dark:focus:ring-gray-600"
            title={t('Logout', $locale)}
            aria-label={t('Logout', $locale)}
          >
            <LogOut class="w-5 h-5" />
          </button>
        </div>
      </div>
    </div>
  </nav>

  <!-- Sidebar -->
  <aside
    class="fixed top-0 left-0 z-40 w-64 h-screen pt-20 transition-transform {sidebarOpen
      ? 'translate-x-0'
      : '-translate-x-full'} bg-white border-r border-gray-200 sm:translate-x-0 dark:bg-gray-800 dark:border-gray-700"
    aria-label="Sidebar"
  >
    <div class="h-full px-3 pb-4 overflow-y-auto bg-white dark:bg-gray-800">
      <ul class="space-y-2 font-medium">
        {#each navItems as item (item.href)}
          {@const active = isActive(item.href, $page.url.pathname)}
          {@const Icon = item.icon}
          <li>
            <a
              href={item.href}
              class="flex items-center p-2 rounded-lg group {active
                ? 'bg-gray-100 dark:bg-gray-700 text-gray-900 dark:text-white'
                : 'text-gray-900 dark:text-white hover:bg-gray-100 dark:hover:bg-gray-700'}"
            >
              <Icon
                class="w-5 h-5 text-gray-500 transition duration-75 dark:text-gray-400 group-hover:text-gray-900 dark:group-hover:text-white"
              />
              <span class="ms-3 flex-1 whitespace-nowrap">{t(item.label, $locale)}</span>
            </a>
          </li>
        {/each}
      </ul>
    </div>
  </aside>

  <!-- Main Content -->
  <div class="p-4 sm:ml-64 pt-20">
    <div class="p-4 border-2 border-gray-200 border-dashed rounded-lg dark:border-gray-700">
      {@render children?.()}
      {#if $brandStore.footer_text}
        <footer class="mt-4 text-sm">{$brandStore.footer_text}</footer>
      {/if}
    </div>
  </div>
</div>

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
    Palette,
    Check,
  } from 'lucide-svelte';
  import LanguageSelect from '$lib/localization/LanguageSelect.svelte';
  import { locale, t } from '$lib/localization';
  import {
    applyBrand,
    resetBrand,
    brandStore,
    ACCENT_PRESETS,
    accentStore,
    setAccentColor,
    resetAccentColor,
  } from '$lib/branding';
  import { SessionManager } from '$lib/auth/session';
  import { api } from '$lib/api';

  interface Props {
    children?: Snippet;
  }

  let { children }: Props = $props();

  let sidebarOpen = $state(false);
  let accentMenuOpen = $state(false);
  let darkMode = $state(
    (() => {
      if (typeof window !== 'undefined') {
        const saved = localStorage.getItem('theme');
        if (saved === 'light') return false;
        if (saved === 'dark') return true;
      }
      return true;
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

<div class="min-h-screen bg-slate-50 text-slate-900 dark:bg-black dark:text-zinc-100 transition-colors duration-200">
  <!-- Navbar -->
  <nav
    style="border-top: 3px solid var(--brand-primary)"
    class="fixed top-0 z-50 w-full bg-white border-b border-slate-200 dark:bg-[#09090b] dark:border-zinc-800 transition-colors duration-200"
  >
    <div class="px-3 py-3 lg:px-5 lg:pl-3">
      <div class="flex items-center justify-between">
        <div class="flex items-center justify-start rtl:justify-end">
          <button
            type="button"
            onclick={() => (sidebarOpen = !sidebarOpen)}
            class="inline-flex items-center p-2 text-sm text-slate-500 rounded-lg sm:hidden hover:bg-slate-100 focus:outline-none focus:ring-2 focus:ring-slate-200 dark:text-zinc-400 dark:hover:bg-zinc-900 dark:focus:ring-zinc-700"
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
          <div class="relative">
            <button
              type="button"
              onclick={() => (accentMenuOpen = !accentMenuOpen)}
              aria-label={t('Customize accent color', $locale)}
              aria-expanded={accentMenuOpen}
              aria-haspopup="dialog"
              title={t('Customize accent color', $locale)}
              class="p-2 text-slate-500 rounded-lg hover:bg-slate-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--brand-primary)] dark:text-zinc-400 dark:hover:bg-zinc-900"
            >
              <Palette class="w-5 h-5" />
            </button>
            {#if accentMenuOpen}
              <div
                role="dialog"
                aria-label={t('Accent Color', $locale)}
                class="absolute right-0 mt-2 w-64 rounded-lg border border-slate-200 bg-white p-4 shadow-xl dark:border-zinc-800 dark:bg-[#09090b] z-50"
              >
                <div class="flex items-center justify-between mb-3">
                  <span class="text-sm font-semibold text-slate-900 dark:text-zinc-100">
                    {t('Accent Color', $locale)}
                  </span>
                  <button
                    type="button"
                    onclick={() => resetAccentColor()}
                    class="text-xs text-slate-500 hover:text-slate-900 dark:text-zinc-400 dark:hover:text-zinc-100 rounded px-1.5 py-0.5 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--brand-primary)]"
                  >
                    {t('Reset', $locale)}
                  </button>
                </div>
                <div class="grid grid-cols-5 gap-2 mb-3">
                  {#each ACCENT_PRESETS as preset (preset.id)}
                    {@const selected = $accentStore.toLowerCase() === preset.hex.toLowerCase()}
                    <button
                      type="button"
                      onclick={() => setAccentColor(preset.hex)}
                      aria-label={preset.label}
                      aria-pressed={selected}
                      title={preset.label}
                      style="background-color: {preset.hex}"
                      class="h-8 w-full rounded-lg flex items-center justify-center border transition-transform hover:scale-105 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-offset-2 focus-visible:ring-[var(--brand-primary)] dark:focus-visible:ring-offset-[#09090b] {selected
                        ? 'border-slate-900 dark:border-white ring-2 ring-offset-1 ring-slate-900 dark:ring-white'
                        : 'border-transparent'}"
                    >
                      {#if selected}
                        <Check
                          class="w-4 h-4"
                          style="color: var(--brand-primary-fg, #ffffff)"
                        />
                      {/if}
                    </button>
                  {/each}
                </div>
                <div class="pt-2 border-t border-slate-200 dark:border-zinc-800 flex items-center justify-between gap-2">
                  <span class="text-xs text-slate-500 dark:text-zinc-400 font-mono">{$accentStore}</span>
                  <span
                    class="inline-flex items-center rounded-lg px-2.5 py-1 text-xs font-medium"
                    style="background-color: var(--brand-primary); color: var(--brand-primary-fg, #ffffff)"
                  >
                    {t('Live Preview', $locale)}
                  </span>
                </div>
              </div>
            {/if}
          </div>
          <button
            type="button"
            onclick={() => (darkMode = !darkMode)}
            aria-label={t('Toggle dark mode', $locale)}
            class="p-2 text-slate-500 rounded-lg hover:bg-slate-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--brand-primary)] dark:text-zinc-400 dark:hover:bg-zinc-900"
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
            class="p-2 text-slate-500 rounded-lg hover:bg-slate-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--brand-primary)] dark:text-zinc-400 dark:hover:bg-zinc-900"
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
      : '-translate-x-full'} bg-white border-r border-slate-200 sm:translate-x-0 dark:bg-[#09090b] dark:border-zinc-800"
    aria-label="Sidebar"
  >
    <div class="h-full px-3 pb-4 overflow-y-auto bg-white dark:bg-[#09090b]">
      <ul class="space-y-2 font-medium">
        {#each navItems as item (item.href)}
          {@const active = isActive(item.href, $page.url.pathname)}
          {@const Icon = item.icon}
          <li>
            <a
              href={item.href}
              class="flex items-center p-2 rounded-lg group {active
                ? 'bg-slate-100 dark:bg-zinc-900 text-slate-900 dark:text-white'
                : 'text-slate-900 dark:text-zinc-100 hover:bg-slate-100 dark:hover:bg-zinc-900'}"
            >
              <Icon
                class="w-5 h-5 text-slate-500 transition duration-75 dark:text-zinc-400 group-hover:text-slate-900 dark:group-hover:text-white"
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
    <div class="p-4 border-2 border-slate-200 border-dashed rounded-lg dark:border-zinc-800">
      {@render children?.()}
      {#if $brandStore.footer_text}
        <footer class="mt-4 text-sm text-slate-600 dark:text-zinc-400">{$brandStore.footer_text}</footer>
      {/if}
    </div>
  </div>
</div>

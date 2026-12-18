<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from '$lib/api';
  import { extractErrorMessage } from '$lib/utils/error';
  import type {
    IsolationAccessVerifyResult,
    IsolationRenderedConfig,
    TenantIsolationRecord,
  } from '$lib/types/limits_ext';

  interface Props {
    onProfileChange?: (profile: TenantIsolationRecord | null) => void;
  }

  let { onProfileChange }: Props = $props();

  let profile = $state<TenantIsolationRecord | null>(null);
  let rendered = $state<IsolationRenderedConfig | null>(null);
  let unixUser = $state('fp_tenant');
  let unixGroup = $state('fp_tenant');
  let systemdSlice = $state('fp-tenant.slice');
  let apparmorProfile = $state('fp-tenant');
  let chrootJail = $state('/srv/fusionpanel/tenants/default');
  let noNewPrivileges = $state(true);
  let privateTmp = $state(true);
  let targetPath = $state('/srv/fusionpanel/tenants/other/secrets.env');
  let verifyResult = $state<IsolationAccessVerifyResult | null>(null);
  let notice = $state<string | null>(null);
  let err = $state<string | null>(null);

  onMount(() => {
    api
      .getTenantIsolationProfile()
      .then((res) => {
        profile = res.profile;
        rendered = res.rendered;
        onProfileChange?.(res.profile);
        if (res.profile) {
          unixUser = res.profile.unix_user;
          unixGroup = res.profile.unix_group;
          systemdSlice = res.profile.systemd_slice;
          apparmorProfile = res.profile.apparmor_profile;
          chrootJail = res.profile.chroot_jail;
          noNewPrivileges = res.profile.no_new_privileges;
          privateTmp = res.profile.private_tmp;
        }
      })
      .catch(() => {
        profile = null;
        rendered = null;
        onProfileChange?.(null);
      });
  });

  async function handleSave(e: SubmitEvent) {
    e.preventDefault();
    err = null;
    notice = null;
    try {
      const res = await api.upsertTenantIsolationProfile({
        unix_user: unixUser,
        unix_group: unixGroup,
        systemd_slice: systemdSlice,
        apparmor_profile: apparmorProfile,
        chroot_jail: chrootJail,
        no_new_privileges: noNewPrivileges,
        private_tmp: privateTmp,
      });
      profile = res.profile;
      rendered = res.rendered;
      onProfileChange?.(res.profile);
      notice = 'Saved OS/Systemd/AppArmor isolation profile.';
    } catch (error) {
      err = extractErrorMessage(error, 'Failed to save isolation profile.');
    }
  }

  async function handleVerifyAccess() {
    err = null;
    try {
      verifyResult = await api.verifyIsolationAccess({ target_path: targetPath });
    } catch (error) {
      err = extractErrorMessage(error, 'Failed to verify isolation access.');
    }
  }
</script>

<section class="fp-card p-6 space-y-5">
  <div class="flex flex-col gap-1 sm:flex-row sm:items-center sm:justify-between">
    <div>
      <h3 class="text-lg font-semibold text-slate-900 dark:text-zinc-50">
        Per-User OS, Systemd &amp; AppArmor Isolation (SEC-10)
      </h3>
      <p class="text-sm text-slate-600 dark:text-zinc-400">
        Configure per-tenant Unix user/group confinement, systemd slice limits, and AppArmor chroot jails.
      </p>
    </div>
    <span
      class="inline-flex w-fit items-center rounded-full px-2.5 py-0.5 text-xs font-medium {profile
        ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-950/60 dark:text-emerald-300'
        : 'bg-slate-100 text-slate-700 dark:bg-zinc-900 dark:text-zinc-300'}"
    >
      {profile ? 'Profile Active' : 'Not Saved'}
    </span>
  </div>

  {#if notice}
    <p
      role="status"
      class="rounded-lg border border-emerald-200 bg-emerald-50 px-3.5 py-2 text-sm text-emerald-700 dark:border-emerald-900/60 dark:bg-emerald-950/40 dark:text-emerald-300"
    >
      {notice}
    </p>
  {/if}
  {#if err}
    <p
      role="alert"
      class="rounded-lg border border-red-200 bg-red-50 px-3.5 py-2 text-sm text-red-700 dark:border-red-900/60 dark:bg-red-950/40 dark:text-red-300"
    >
      {err}
    </p>
  {/if}

  <form onsubmit={handleSave} class="space-y-4">
    <div class="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-3">
      <label class="block space-y-1 text-xs font-medium text-slate-700 dark:text-zinc-300">
        <span>Unix User</span>
        <input aria-label="Unix User" bind:value={unixUser} placeholder="fp_tenant" required class="fp-input font-mono" />
      </label>
      <label class="block space-y-1 text-xs font-medium text-slate-700 dark:text-zinc-300">
        <span>Unix Group</span>
        <input aria-label="Unix Group" bind:value={unixGroup} placeholder="fp_tenant" required class="fp-input font-mono" />
      </label>
      <label class="block space-y-1 text-xs font-medium text-slate-700 dark:text-zinc-300">
        <span>Systemd Slice</span>
        <input aria-label="Systemd Slice" bind:value={systemdSlice} placeholder="fp-tenant.slice" required class="fp-input font-mono" />
      </label>
      <label class="block space-y-1 text-xs font-medium text-slate-700 dark:text-zinc-300">
        <span>AppArmor Profile</span>
        <input aria-label="AppArmor Profile" bind:value={apparmorProfile} placeholder="fp-tenant" required class="fp-input font-mono" />
      </label>
      <label class="block space-y-1 text-xs font-medium text-slate-700 dark:text-zinc-300 sm:col-span-2">
        <span>Chroot Jail</span>
        <input
          aria-label="Chroot Jail"
          bind:value={chrootJail}
          placeholder="/srv/fusionpanel/tenants/default"
          required
          class="fp-input font-mono"
        />
      </label>
    </div>

    <div class="flex flex-wrap items-center justify-between gap-4 border-t border-slate-200 pt-4 dark:border-zinc-800">
      <div class="flex flex-wrap items-center gap-5 text-sm text-slate-700 dark:text-zinc-300">
        <label class="inline-flex items-center gap-2 cursor-pointer">
          <input
            type="checkbox"
            bind:checked={noNewPrivileges}
            class="h-4 w-4 rounded border-slate-300 text-[var(--brand-primary)] focus:ring-[var(--brand-primary)] dark:border-zinc-700 dark:bg-zinc-900"
          />
          <span>NoNewPrivileges</span>
        </label>
        <label class="inline-flex items-center gap-2 cursor-pointer">
          <input
            type="checkbox"
            bind:checked={privateTmp}
            class="h-4 w-4 rounded border-slate-300 text-[var(--brand-primary)] focus:ring-[var(--brand-primary)] dark:border-zinc-700 dark:bg-zinc-900"
          />
          <span>PrivateTmp</span>
        </label>
      </div>
      <button type="submit" class="fp-btn-primary">Save Isolation Profile</button>
    </div>
  </form>

  {#if profile && rendered}
    <div class="grid grid-cols-1 gap-4 lg:grid-cols-2">
      <div class="space-y-1.5">
        <p class="text-xs font-medium uppercase tracking-wider text-slate-500 dark:text-zinc-400">Systemd Slice Unit</p>
        <pre class="overflow-x-auto rounded-lg border border-slate-200 bg-slate-50 p-3 font-mono text-xs text-slate-800 dark:border-zinc-800 dark:bg-black dark:text-zinc-200">{rendered.systemd_slice_unit}</pre>
      </div>
      <div class="space-y-1.5">
        <p class="text-xs font-medium uppercase tracking-wider text-slate-500 dark:text-zinc-400">AppArmor Profile</p>
        <pre class="overflow-x-auto rounded-lg border border-slate-200 bg-slate-50 p-3 font-mono text-xs text-slate-800 dark:border-zinc-800 dark:bg-black dark:text-zinc-200">{rendered.apparmor_profile_text}</pre>
      </div>
    </div>
  {/if}

  <div class="flex flex-col gap-3 border-t border-slate-200 pt-4 dark:border-zinc-800 sm:flex-row sm:items-center">
    <input
      aria-label="Target Path"
      bind:value={targetPath}
      class="fp-input font-mono sm:max-w-md"
    />
    <button type="button" onclick={() => void handleVerifyAccess()} class="fp-btn-secondary shrink-0">
      Verify Access
    </button>
    {#if verifyResult}
      <span class="text-sm text-slate-700 dark:text-zinc-300">
        Decision: <strong class="font-semibold text-slate-900 dark:text-zinc-100">{verifyResult.decision}</strong> &mdash; {verifyResult.reason}
      </span>
    {/if}
  </div>
</section>

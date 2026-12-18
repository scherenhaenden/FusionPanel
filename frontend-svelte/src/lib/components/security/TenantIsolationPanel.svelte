<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from '$lib/api';
  import { extractErrorMessage } from '$lib/utils/error';
  import type {
    IsolationAccessVerifyResult,
    IsolationRenderedConfig,
    TenantIsolationRecord,
  } from '$lib/types/limits_ext';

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

<div style="margin-top: 20px; padding: 16px; border: 1px solid #ddd; border-radius: 6px;">
  <h3 style="margin-top: 0;">Per-User OS, Systemd &amp; AppArmor Isolation (SEC-10)</h3>
  {#if notice}
    <p role="status" style="color: #15803d;">{notice}</p>
  {/if}
  {#if err}
    <p role="alert" style="color: #b91c1c;">{err}</p>
  {/if}
  <form onsubmit={handleSave} style="display: flex; flex-wrap: wrap; gap: 8px; margin-bottom: 12px;">
    <input aria-label="Unix User" bind:value={unixUser} placeholder="fp_tenant" required />
    <input aria-label="Unix Group" bind:value={unixGroup} placeholder="fp_tenant" required />
    <input aria-label="Systemd Slice" bind:value={systemdSlice} placeholder="fp-tenant.slice" required />
    <input aria-label="AppArmor Profile" bind:value={apparmorProfile} placeholder="fp-tenant" required />
    <input aria-label="Chroot Jail" bind:value={chrootJail} placeholder="/srv/fusionpanel/tenants/default" required />
    <label style="display: flex; align-items: center; gap: 4px;">
      <input type="checkbox" bind:checked={noNewPrivileges} />
      NoNewPrivileges
    </label>
    <label style="display: flex; align-items: center; gap: 4px;">
      <input type="checkbox" bind:checked={privateTmp} />
      PrivateTmp
    </label>
    <button type="submit">Save Isolation Profile</button>
  </form>

  {#if profile && rendered}
    <div style="display: grid; grid-template-columns: 1fr 1fr; gap: 12px; margin-bottom: 12px;">
      <pre style="background: #f5f5f5; padding: 8px; overflow-x: auto; font-size: 0.85em;">{rendered.systemd_slice_unit}</pre>
      <pre style="background: #f5f5f5; padding: 8px; overflow-x: auto; font-size: 0.85em;">{rendered.apparmor_profile_text}</pre>
    </div>
  {/if}

  <div style="display: flex; gap: 8px; align-items: center;">
    <input aria-label="Target Path" bind:value={targetPath} style="min-width: 320px;" />
    <button type="button" onclick={() => void handleVerifyAccess()}>
      Verify Access
    </button>
    {#if verifyResult}
      <span>
        Decision: <strong>{verifyResult.decision}</strong> &mdash; {verifyResult.reason}
      </span>
    {/if}
  </div>
</div>

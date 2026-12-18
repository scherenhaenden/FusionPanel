<script lang="ts">
  import { onMount } from 'svelte';
  import { api, type SecretRotationRecord, type SecurityPolicyRevisionRecord } from '$lib/api';
  import type { TenantIsolationRecord } from '$lib/types/limits_ext';
  import { locale, t } from '$lib/localization';
  import { extractErrorMessage } from '$lib/utils/error';
  import TenantIsolationPanel from '$lib/components/security/TenantIsolationPanel.svelte';
  import SecurityCompliancePanel from '$lib/components/security/SecurityCompliancePanel.svelte';

  interface SecurityRule {
    id?: number | string;
    port: string;
    protocol: string;
    sourceCidr: string;
    action: string;
    priority: number;
  }

  let rules = $state<SecurityRule[]>([]);
  let isModalOpen = $state(false);
  let showSshWarning = $state(false);
  let isLoading = $state(true);
  let apiError = $state<string | null>(null);
  let mfaEnabled = $state(false);
  let mfaSecret = $state<string | null>(null);
  let mfaUri = $state<string | null>(null);
  let mfaCode = $state('');
  let mfaStatusMsg = $state<string | null>(null);
  let policyRevisions = $state<SecurityPolicyRevisionRecord[]>([]);
  let rotations = $state<SecretRotationRecord[]>([]);
  let isolationProfile = $state<TenantIsolationRecord | null>(null);
  let rotNodeId = $state('');
  let rotScope = $state('service_token');
  let rotTarget = $state('');
  let rotSecret = $state('');

  let latestPolicy = $derived(policyRevisions[0] ?? null);
  let latestRotation = $derived(rotations[0] ?? null);
  let activeRuleCount = $derived(rules.length);

  // Form state
  let port = $state('');
  let protocol = $state('TCP');
  let sourceCidr = $state('');
  let action = $state('Allow');
  let priority = $state('');
  let error = $state('');

  async function loadRules() {
    isLoading = true;
    apiError = null;
    try {
      const [data, mfa, policies, rots] = await Promise.all([
        api.getSecurityRules(),
        api.getMfaStatus(),
        api.listSecurityPolicies().catch(() => [] as SecurityPolicyRevisionRecord[]),
        api.listSecretRotations().catch(() => [] as SecretRotationRecord[]),
      ]);
      rules = (data as SecurityRule[]) || [];
      mfaEnabled = Boolean(mfa?.enabled);
      policyRevisions = policies || [];
      rotations = rots || [];
    } catch (e) {
      apiError = extractErrorMessage(e, 'Failed to load security rules');
    } finally {
      isLoading = false;
    }
  }

  onMount(() => {
    void loadRules();
  });

  async function handleRotateSecret(e: SubmitEvent) {
    e.preventDefault();
    apiError = null;
    const submittedSecret = rotSecret;
    rotSecret = '';
    try {
      await api.rotateScopedSecret({
        node_id: rotNodeId.trim(),
        secret_scope: rotScope,
        target_name: rotTarget.trim(),
        new_secret: submittedSecret,
      });
      rotTarget = '';
      await loadRules();
    } catch (err) {
      apiError = extractErrorMessage(err, 'Secret rotation failed');
    }
  }

  async function handleEnrollMfa() {
    apiError = null;
    mfaStatusMsg = null;
    try {
      const res = await api.enrollMfa();
      mfaSecret = res.secret;
      mfaUri = res.otpauth_url;
    } catch (e) {
      apiError = extractErrorMessage(e, 'Failed to enroll MFA');
    }
  }

  async function handleVerifyMfa(e: SubmitEvent) {
    e.preventDefault();
    apiError = null;
    try {
      const res = await api.verifyMfa(mfaCode.trim());
      mfaEnabled = res.enabled;
      mfaSecret = null;
      mfaUri = null;
      mfaCode = '';
      mfaStatusMsg = 'Two-factor authentication is now enabled.';
    } catch (e) {
      apiError = extractErrorMessage(e, 'Invalid TOTP code');
    }
  }

  async function handleDisableMfa() {
    apiError = null;
    try {
      await api.disableMfa();
      mfaEnabled = false;
      mfaStatusMsg = 'Two-factor authentication disabled.';
    } catch (e) {
      apiError = extractErrorMessage(e, 'Failed to disable MFA');
    }
  }

  function validatePort(portValue: string): boolean {
    const portRegex = /^(\d+)(?:-(\d+))?$/;
    const match = portValue.match(portRegex);
    if (!match) return false;
    const p1 = parseInt(match[1], 10);
    const p2 = match[2] ? parseInt(match[2], 10) : p1;
    if (p1 < 1 || p1 > 65535 || p2 < 1 || p2 > 65535) return false;
    if (match[2] && p1 >= p2) return false;
    return true;
  }

  function handlePortChange(e: Event) {
    const val = (e.currentTarget as HTMLInputElement).value;
    port = val;
    if (val === '22' || val.startsWith('22-') || val.endsWith('-22') || val.includes('-22-')) {
      showSshWarning = true;
    } else {
      const match = val.match(/^(\d+)(?:-(\d+))?$/);
      if (match) {
        const p1 = parseInt(match[1], 10);
        const p2 = match[2] ? parseInt(match[2], 10) : p1;
        showSshWarning = p1 <= 22 && p2 >= 22;
      } else {
        showSshWarning = false;
      }
    }
  }

  async function handleAddRule(e: SubmitEvent) {
    e.preventDefault();
    if (!validatePort(port)) {
      error = 'Invalid port or port range. Must be 1-65535 or a valid range (e.g., 8000-8080).';
      return;
    }

    error = '';
    apiError = null;
    const newRule = {
      port,
      protocol,
      sourceCidr: sourceCidr || '0.0.0.0/0',
      action,
      priority: parseInt(priority, 10) || 100,
    };

    try {
      const createdRule = await api.addSecurityRule(newRule);
      rules = [...rules, createdRule as SecurityRule];
      isModalOpen = false;
      port = '';
      protocol = 'TCP';
      sourceCidr = '';
      action = 'Allow';
      priority = '';
      showSshWarning = false;
    } catch (e) {
      apiError = extractErrorMessage(e, 'Failed to add security rule');
    }
  }
</script>

<div class="mx-auto max-w-7xl space-y-6 p-6 text-slate-900 dark:text-zinc-100">
  <header class="flex flex-col gap-4 border-b border-slate-200 pb-6 dark:border-zinc-800 sm:flex-row sm:items-center sm:justify-between">
    <div class="space-y-1">
      <p class="text-xs font-semibold uppercase tracking-wider text-slate-500 dark:text-zinc-400">
        Security &amp; Compliance
      </p>
      <h1 class="text-2xl font-bold tracking-tight text-slate-900 dark:text-zinc-50">
        Security &amp; Firewall Rules
      </h1>
      <p class="text-sm text-slate-600 dark:text-zinc-400">
        Manage firewall policy revisions, TOTP MFA hardening, scoped secret rotations, tenant isolation, and compliance audit trails.
      </p>
    </div>
    <div class="flex flex-wrap items-center gap-3">
      <button type="button" onclick={() => void loadRules()} class="fp-btn-secondary">
        Refresh
      </button>
      <button type="button" onclick={() => (isModalOpen = true)} class="fp-btn-primary">
        Add Rule
      </button>
    </div>
  </header>

  {#if apiError}
    <div
      role="alert"
      class="flex items-center justify-between gap-4 rounded-lg border border-red-200 bg-red-50 px-4 py-3 text-sm text-red-700 dark:border-red-900/60 dark:bg-red-950/40 dark:text-red-300"
    >
      <span>{apiError}</span>
      <button type="button" onclick={() => void loadRules()} class="fp-btn-secondary shrink-0 px-3 py-1 text-xs">
        {t('Retry', $locale)}
      </button>
    </div>
  {/if}

  <section aria-label="Security Posture Summary" class="grid grid-cols-1 gap-5 sm:grid-cols-2 xl:grid-cols-4">
    <div class="fp-card p-5">
      <p class="text-xs font-medium uppercase tracking-wider text-slate-500 dark:text-zinc-400">
        Active Policy Revision
      </p>
      <div class="mt-2 flex items-baseline justify-between gap-2">
        <p class="text-xl font-semibold text-slate-900 dark:text-zinc-50">
          {latestPolicy ? `Revision ${latestPolicy.revision_number}` : 'No Revisions'}
        </p>
        {#if latestPolicy}
          <span
            class="inline-flex items-center rounded-full px-2.5 py-0.5 text-xs font-medium {latestPolicy.state === 'confirmed'
              ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-950/60 dark:text-emerald-300'
              : 'bg-amber-100 text-amber-800 dark:bg-amber-950/60 dark:text-amber-300'}"
          >
            {latestPolicy.state}
          </span>
        {/if}
      </div>
      <p class="mt-1 text-xs text-slate-500 dark:text-zinc-400">
        {policyRevisions.length} total {policyRevisions.length === 1 ? 'revision' : 'revisions'} &middot; {activeRuleCount} active {activeRuleCount === 1 ? 'rule' : 'rules'}
      </p>
    </div>

    <div class="fp-card p-5">
      <p class="text-xs font-medium uppercase tracking-wider text-slate-500 dark:text-zinc-400">
        MFA / Hardening Posture
      </p>
      <div class="mt-2 flex items-baseline justify-between gap-2">
        <p class="text-xl font-semibold text-slate-900 dark:text-zinc-50">
          {mfaEnabled ? 'MFA Enforced' : 'MFA Disabled'}
        </p>
        <span
          class="inline-flex items-center rounded-full px-2.5 py-0.5 text-xs font-medium {mfaEnabled
            ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-950/60 dark:text-emerald-300'
            : 'bg-rose-100 text-rose-800 dark:bg-rose-950/60 dark:text-rose-300'}"
        >
          {mfaEnabled ? 'Protected' : 'Action Needed'}
        </span>
      </div>
      <p class="mt-1 text-xs text-slate-500 dark:text-zinc-400">
        TOTP two-factor authentication &amp; SSH lockout guard
      </p>
    </div>

    <div class="fp-card p-5">
      <p class="text-xs font-medium uppercase tracking-wider text-slate-500 dark:text-zinc-400">
        Secret Rotation Status
      </p>
      <div class="mt-2 flex items-baseline justify-between gap-2">
        <p class="text-xl font-semibold text-slate-900 dark:text-zinc-50">
          {rotations.length} {rotations.length === 1 ? 'Rotation' : 'Rotations'}
        </p>
        {#if latestRotation}
          <span class="inline-flex items-center rounded-full bg-blue-100 px-2.5 py-0.5 text-xs font-medium text-blue-800 dark:bg-blue-950/60 dark:text-blue-300">
            {latestRotation.state}
          </span>
        {/if}
      </div>
      <p class="mt-1 text-xs text-slate-500 dark:text-zinc-400">
        {latestRotation ? `Latest: ${latestRotation.secret_scope}:${latestRotation.target_name}` : 'No scoped rotations recorded'}
      </p>
    </div>

    <div class="fp-card p-5">
      <p class="text-xs font-medium uppercase tracking-wider text-slate-500 dark:text-zinc-400">
        Tenant Isolation
      </p>
      <div class="mt-2 flex items-baseline justify-between gap-2">
        <p class="text-xl font-semibold text-slate-900 dark:text-zinc-50">
          {isolationProfile ? isolationProfile.apparmor_profile : 'Unconfigured'}
        </p>
        <span
          class="inline-flex items-center rounded-full px-2.5 py-0.5 text-xs font-medium {isolationProfile
            ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-950/60 dark:text-emerald-300'
            : 'bg-slate-100 text-slate-700 dark:bg-zinc-900 dark:text-zinc-300'}"
        >
          {isolationProfile ? 'Active' : 'Default'}
        </span>
      </div>
      <p class="mt-1 text-xs text-slate-500 dark:text-zinc-400">
        {isolationProfile ? `${isolationProfile.unix_user} · ${isolationProfile.systemd_slice}` : 'OS, Systemd & AppArmor confinement'}
      </p>
    </div>
  </section>

  <section class="fp-card p-6 space-y-4">
    <div class="flex flex-col gap-4 sm:flex-row sm:items-center sm:justify-between">
      <div class="space-y-1">
        <h2 class="text-lg font-semibold text-slate-900 dark:text-zinc-50">Two-Factor Authentication (TOTP MFA)</h2>
        <p class="text-sm text-slate-600 dark:text-zinc-400">
          Status: <strong class="font-semibold text-slate-900 dark:text-zinc-100">{mfaEnabled ? 'Enabled' : 'Disabled'}</strong>
        </p>
      </div>
      {#if !mfaEnabled}
        <button
          type="button"
          onclick={() => void handleEnrollMfa()}
          class="fp-btn-primary"
        >
          Enable MFA
        </button>
      {:else}
        <button
          type="button"
          onclick={() => void handleDisableMfa()}
          class="inline-flex items-center justify-center rounded-lg border border-red-300 bg-white px-4 py-2 text-sm font-medium text-red-600 transition-colors hover:bg-red-50 dark:border-red-900/60 dark:bg-zinc-950 dark:text-red-400 dark:hover:bg-red-950/40"
        >
          Disable MFA
        </button>
      {/if}
    </div>
    {#if mfaStatusMsg}
      <p role="status" class="rounded-lg border border-emerald-200 bg-emerald-50 px-3.5 py-2 text-sm text-emerald-700 dark:border-emerald-900/60 dark:bg-emerald-950/40 dark:text-emerald-300">
        {mfaStatusMsg}
      </p>
    {/if}
    {#if mfaSecret}
      <form onsubmit={handleVerifyMfa} class="space-y-4 border-t border-slate-200 pt-4 dark:border-zinc-800">
        <p class="text-sm text-slate-700 dark:text-zinc-300">
          Add this TOTP secret to your authenticator app:
          <code class="ml-1 rounded bg-slate-100 px-2 py-0.5 font-mono text-xs font-semibold text-slate-900 dark:bg-zinc-900 dark:text-zinc-100">{mfaSecret}</code>
        </p>
        {#if mfaUri}
          <p class="break-all rounded-lg bg-slate-50 p-2.5 font-mono text-xs text-slate-600 dark:bg-black dark:text-zinc-400">{mfaUri}</p>
        {/if}
        <div class="flex flex-wrap items-center gap-3">
          <input
            type="text"
            aria-label="TOTP Code"
            bind:value={mfaCode}
            placeholder="6-digit code"
            maxlength={6}
            required
            class="fp-input max-w-xs font-mono"
          />
          <button
            type="submit"
            class="fp-btn-primary"
          >
            Verify &amp; Enable
          </button>
        </div>
      </form>
    {/if}
  </section>

  {#if showSshWarning}
    <div
      role="alert"
      class="rounded-lg border border-red-300 bg-red-50 px-4 py-3 text-sm text-red-800 dark:border-red-900/70 dark:bg-red-950/50 dark:text-red-200"
    >
      <strong class="font-semibold">Warning! Emergency SSH Lockout Risk:</strong> You are modifying a rule for port 22. Ensure you do not lock yourself out.
    </div>
  {/if}

  {#if isModalOpen}
    <div class="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4 backdrop-blur-sm">
      <div class="fp-modal-surface w-full max-w-md space-y-5">
        <div class="flex items-center justify-between border-b border-slate-200 pb-3 dark:border-zinc-800">
          <h2 class="text-lg font-semibold text-slate-900 dark:text-zinc-50">Add Firewall Rule</h2>
        </div>
        {#if error}
          <p role="alert" class="rounded-lg border border-red-200 bg-red-50 px-3 py-2 text-sm text-red-700 dark:border-red-900/60 dark:bg-red-950/40 dark:text-red-300">
            {error}
          </p>
        {/if}
        <form onsubmit={handleAddRule} class="space-y-4">
          <label class="block space-y-1.5 text-sm font-medium text-slate-700 dark:text-zinc-300">
            <span>Port (e.g., 80, 8000-8080):</span>
            <input type="text" value={port} oninput={handlePortChange} required class="fp-input" placeholder="443" />
          </label>

          <div class="grid grid-cols-1 gap-4 sm:grid-cols-2">
            <label class="block space-y-1.5 text-sm font-medium text-slate-700 dark:text-zinc-300">
              <span>Protocol:</span>
              <select bind:value={protocol} class="fp-select">
                <option value="TCP">TCP</option>
                <option value="UDP">UDP</option>
                <option value="ICMP">ICMP</option>
                <option value="ALL">ALL</option>
              </select>
            </label>

            <label class="block space-y-1.5 text-sm font-medium text-slate-700 dark:text-zinc-300">
              <span>Action:</span>
              <select bind:value={action} class="fp-select">
                <option value="Allow">Allow</option>
                <option value="Deny">Deny</option>
              </select>
            </label>
          </div>

          <div class="grid grid-cols-1 gap-4 sm:grid-cols-2">
            <label class="block space-y-1.5 text-sm font-medium text-slate-700 dark:text-zinc-300">
              <span>Source CIDR:</span>
              <input type="text" bind:value={sourceCidr} placeholder="0.0.0.0/0" class="fp-input font-mono" />
            </label>

            <label class="block space-y-1.5 text-sm font-medium text-slate-700 dark:text-zinc-300">
              <span>Priority:</span>
              <input type="number" bind:value={priority} placeholder="100" class="fp-input" />
            </label>
          </div>

          <div class="flex items-center justify-end gap-3 border-t border-slate-200 pt-4 dark:border-zinc-800">
            <button
              type="button"
              onclick={() => {
                isModalOpen = false;
                showSshWarning = false;
                error = '';
              }}
              class="fp-btn-secondary"
            >
              {t('Cancel', $locale)}
            </button>
            <button type="submit" class="fp-btn-primary">Save Rule</button>
          </div>
        </form>
      </div>
    </div>
  {/if}

  <section class="fp-card p-6 space-y-4">
    <div class="flex items-center justify-between">
      <div>
        <h2 class="text-lg font-semibold text-slate-900 dark:text-zinc-50">Firewall Rules</h2>
        <p class="text-sm text-slate-600 dark:text-zinc-400">Active ingress and egress network filtering rules.</p>
      </div>
      <span class="rounded-full bg-slate-100 px-3 py-1 text-xs font-medium text-slate-700 dark:bg-zinc-900 dark:text-zinc-300">
        {rules.length} {rules.length === 1 ? 'rule' : 'rules'}
      </span>
    </div>

    {#if isLoading}
      <div class="py-8 text-center text-sm text-slate-500 dark:text-zinc-400">{t('Loading...', $locale)}</div>
    {:else}
      <div class="overflow-x-auto rounded-lg border border-slate-200 dark:border-zinc-800">
        <table class="w-full border-collapse text-left text-sm">
          <thead class="bg-slate-50 text-xs font-semibold uppercase tracking-wider text-slate-600 dark:bg-black dark:text-zinc-400">
            <tr class="border-b border-slate-200 dark:border-zinc-800">
              <th class="px-4 py-3">{t('Port', $locale)}</th>
              <th class="px-4 py-3">Protocol</th>
              <th class="px-4 py-3">Source CIDR</th>
              <th class="px-4 py-3">{t('Action', $locale)}</th>
              <th class="px-4 py-3">Priority</th>
            </tr>
          </thead>
          <tbody class="divide-y divide-slate-200 bg-white dark:divide-zinc-800 dark:bg-[#09090b]">
            {#each rules as rule, idx (rule.id ?? idx)}
              <tr class="transition-colors hover:bg-slate-50 dark:hover:bg-zinc-900/60">
                <td class="px-4 py-3 font-mono font-medium text-slate-900 dark:text-zinc-100">{rule.port}</td>
                <td class="px-4 py-3 text-slate-700 dark:text-zinc-300">{rule.protocol}</td>
                <td class="px-4 py-3 font-mono text-slate-700 dark:text-zinc-300">{rule.sourceCidr}</td>
                <td class="px-4 py-3">
                  <span
                    class="inline-flex items-center rounded-full px-2.5 py-0.5 text-xs font-medium {rule.action === 'Allow'
                      ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-950/60 dark:text-emerald-300'
                      : 'bg-rose-100 text-rose-800 dark:bg-rose-950/60 dark:text-rose-300'}"
                  >
                    {rule.action}
                  </span>
                </td>
                <td class="px-4 py-3 font-mono text-slate-700 dark:text-zinc-300">{rule.priority}</td>
              </tr>
            {/each}
            {#if rules.length === 0}
              <tr>
                <td colspan={5} class="px-4 py-8 text-center text-sm text-slate-500 dark:text-zinc-400">
                  No security rules found.
                </td>
              </tr>
            {/if}
          </tbody>
        </table>
      </div>
    {/if}
  </section>

  <div class="grid grid-cols-1 gap-6 lg:grid-cols-2">
    <section class="fp-card p-6 space-y-4">
      <div>
        <h3 class="text-lg font-semibold text-slate-900 dark:text-zinc-50">Firewall Policy Revisions</h3>
        <p class="text-sm text-slate-600 dark:text-zinc-400">Confirm or roll back staged firewall policy changes.</p>
      </div>
      {#if policyRevisions.length === 0}
        <p class="text-sm text-slate-500 dark:text-zinc-400">No policy revisions applied yet.</p>
      {:else}
        <div class="space-y-3">
          {#each policyRevisions as rev (rev.revision_id)}
            <div class="flex flex-col gap-3 rounded-lg border border-slate-200 bg-slate-50/70 p-3.5 dark:border-zinc-800 dark:bg-black sm:flex-row sm:items-center sm:justify-between">
              <div class="space-y-0.5 text-sm">
                <div class="flex items-center gap-2">
                  <strong class="font-semibold text-slate-900 dark:text-zinc-100">Rev #{rev.revision_number}</strong>
                  <span class="rounded-full bg-slate-200 px-2 py-0.5 text-xs font-medium text-slate-700 dark:bg-zinc-900 dark:text-zinc-300">
                    {rev.state}
                  </span>
                </div>
                <p class="text-xs text-slate-500 dark:text-zinc-400">Node {rev.node_id}</p>
              </div>
              <div class="flex flex-wrap gap-2">
                {#if rev.state === 'pending_confirm'}
                  <button
                    type="button"
                    onclick={() => void api.confirmSecurityPolicy(rev.revision_id).then(loadRules)}
                    class="fp-btn-primary px-3 py-1.5 text-xs"
                  >
                    Confirm Policy
                  </button>
                {/if}
                {#if rev.state === 'pending_confirm' || rev.state === 'confirmed'}
                  <button
                    type="button"
                    onclick={() => void api.rollbackSecurityPolicy(rev.revision_id).then(loadRules)}
                    class="fp-btn-secondary px-3 py-1.5 text-xs"
                  >
                    Rollback Policy
                  </button>
                {/if}
              </div>
            </div>
          {/each}
        </div>
      {/if}
    </section>

    <section class="fp-card p-6 space-y-4">
      <div>
        <h3 class="text-lg font-semibold text-slate-900 dark:text-zinc-50">Scoped Secret Rotation</h3>
        <p class="text-sm text-slate-600 dark:text-zinc-400">Rotate node-scoped credentials with automatic recovery points.</p>
      </div>
      <form onsubmit={handleRotateSecret} class="grid grid-cols-1 gap-3 sm:grid-cols-2">
        <input
          aria-label="Node ID"
          placeholder="Node UUID"
          bind:value={rotNodeId}
          required
          class="fp-input"
        />
        <select aria-label="Secret Scope" bind:value={rotScope} class="fp-select">
          <option value="service_token">service_token</option>
          <option value="db_credential">db_credential</option>
          <option value="webhook_secret">webhook_secret</option>
        </select>
        <input
          aria-label="Target Name"
          placeholder="alert-webhook"
          bind:value={rotTarget}
          required
          class="fp-input"
        />
        <input
          aria-label="New Secret"
          type="password"
          placeholder="New secret (min 12 chars)"
          bind:value={rotSecret}
          required
          minlength={12}
          class="fp-input"
        />
        <div class="sm:col-span-2 flex justify-end">
          <button type="submit" class="fp-btn-primary">Rotate Secret</button>
        </div>
      </form>
      {#if rotations.length === 0}
        <p class="text-sm text-slate-500 dark:text-zinc-400">No secret rotations recorded.</p>
      {:else}
        <div class="space-y-2">
          {#each rotations as rot (rot.rotation_id)}
            <div class="rounded-lg border border-slate-200 bg-slate-50/70 px-3.5 py-2.5 text-sm text-slate-700 dark:border-zinc-800 dark:bg-black dark:text-zinc-300">
              <strong class="font-semibold text-slate-900 dark:text-zinc-100">{rot.secret_scope}:{rot.target_name}</strong>
              &middot; {rot.state} &middot; Recovery point:
              <code class="rounded bg-slate-200 px-1.5 py-0.5 font-mono text-xs dark:bg-zinc-900">{rot.recovery_point_id.slice(0, 8)}</code>
            </div>
          {/each}
        </div>
      {/if}
    </section>
  </div>

  <TenantIsolationPanel onProfileChange={(p) => (isolationProfile = p)} />
  <SecurityCompliancePanel />
</div>

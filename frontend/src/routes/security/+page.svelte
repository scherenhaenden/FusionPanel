<script lang="ts">
  import { onMount } from 'svelte';
  import { api, type SecretRotationRecord, type SecurityPolicyRevisionRecord } from '$lib/api';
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
  let rotNodeId = $state('');
  let rotScope = $state('service_token');
  let rotTarget = $state('');
  let rotSecret = $state('');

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

<div style="padding: 20px; font-family: sans-serif;">
  <h1>Security &amp; Firewall Rules</h1>

  {#if apiError}
    <div role="alert" class="error-banner text-red-500 mb-4">
      {apiError}
      <button type="button" onclick={() => void loadRules()} class="underline ml-2">{t('Retry', $locale)}</button>
    </div>
  {/if}

  <div class="mb-6 rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800">
    <div class="flex items-center justify-between">
      <div>
        <h2 class="text-lg font-semibold text-gray-900 dark:text-white">Two-Factor Authentication (TOTP MFA)</h2>
        <p class="text-sm text-gray-500 dark:text-gray-400">
          Status: <strong>{mfaEnabled ? 'Enabled' : 'Disabled'}</strong>
        </p>
      </div>
      {#if !mfaEnabled}
        <button
          type="button"
          onclick={() => void handleEnrollMfa()}
          class="rounded-lg brand-button px-3 py-1.5 text-sm font-medium text-white"
        >
          Enable MFA
        </button>
      {:else}
        <button
          type="button"
          onclick={() => void handleDisableMfa()}
          class="rounded-lg border border-red-300 px-3 py-1.5 text-sm font-medium text-red-600 hover:bg-red-50"
        >
          Disable MFA
        </button>
      {/if}
    </div>
    {#if mfaStatusMsg}
      <p role="status" class="mt-2 text-sm text-emerald-700 dark:text-emerald-300">
        {mfaStatusMsg}
      </p>
    {/if}
    {#if mfaSecret}
      <form onsubmit={handleVerifyMfa} class="mt-4 space-y-3 border-t border-gray-200 pt-4 dark:border-gray-700">
        <p class="text-sm text-gray-700 dark:text-gray-300">
          Add this TOTP secret to your authenticator app: <code class="font-mono font-semibold">{mfaSecret}</code>
        </p>
        {#if mfaUri}
          <p class="break-all text-xs font-mono text-gray-500 dark:text-gray-400">{mfaUri}</p>
        {/if}
        <div class="flex items-center gap-2">
          <input
            type="text"
            aria-label="TOTP Code"
            bind:value={mfaCode}
            placeholder="6-digit code"
            maxlength={6}
            required
            class="rounded border border-gray-300 px-3 py-1.5 font-mono text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          />
          <button
            type="submit"
            class="rounded bg-emerald-600 px-3 py-1.5 text-sm font-medium text-white hover:bg-emerald-700"
          >
            Verify &amp; Enable
          </button>
        </div>
      </form>
    {/if}
  </div>

  {#if showSshWarning}
    <div style="background-color: #ffcccc; color: #cc0000; padding: 10px; margin-bottom: 20px; border-radius: 4px; border: 1px solid #cc0000;">
      <strong>Warning! Emergency SSH Lockout Risk:</strong> You are modifying a rule for port 22. Ensure you do not lock yourself out.
    </div>
  {/if}

  <button type="button" onclick={() => (isModalOpen = true)} style="margin-bottom: 15px; padding: 8px 16px; cursor: pointer;">
    Add Rule
  </button>

  {#if isModalOpen}
    <div style="position: fixed; top: 0; left: 0; right: 0; bottom: 0; background-color: rgba(0,0,0,0.5); display: flex; align-items: center; justify-content: center;">
      <div style="background-color: white; padding: 20px; border-radius: 5px; width: 400px;">
        <h2>Add Firewall Rule</h2>
        {#if error}
          <p style="color: red;">{error}</p>
        {/if}
        <form onsubmit={handleAddRule} style="display: flex; flex-direction: column; gap: 10px;">
          <label>
            Port (e.g., 80, 8000-8080):
            <input type="text" value={port} oninput={handlePortChange} required style="width: 100%; margin-top: 5px;" />
          </label>

          <label>
            Protocol:
            <select bind:value={protocol} style="width: 100%; margin-top: 5px;">
              <option value="TCP">TCP</option>
              <option value="UDP">UDP</option>
              <option value="ICMP">ICMP</option>
              <option value="ALL">ALL</option>
            </select>
          </label>

          <label>
            Source CIDR:
            <input type="text" bind:value={sourceCidr} placeholder="0.0.0.0/0" style="width: 100%; margin-top: 5px;" />
          </label>

          <label>
            Action:
            <select bind:value={action} style="width: 100%; margin-top: 5px;">
              <option value="Allow">Allow</option>
              <option value="Deny">Deny</option>
            </select>
          </label>

          <label>
            Priority:
            <input type="number" bind:value={priority} placeholder="100" style="width: 100%; margin-top: 5px;" />
          </label>

          <div style="display: flex; gap: 10px; margin-top: 10px;">
            <button type="submit" style="flex: 1; padding: 8px;">Save Rule</button>
            <button
              type="button"
              onclick={() => {
                isModalOpen = false;
                showSshWarning = false;
                error = '';
              }}
              style="flex: 1; padding: 8px;"
            >
              {t('Cancel', $locale)}
            </button>
          </div>
        </form>
      </div>
    </div>
  {/if}

  {#if isLoading}
    <div>{t('Loading...', $locale)}</div>
  {:else}
    <table style="width: 100%; border-collapse: collapse; text-align: left;">
      <thead>
        <tr style="border-bottom: 2px solid #ddd;">
          <th style="padding: 10px;">{t('Port', $locale)}</th>
          <th>Protocol</th>
          <th>Source CIDR</th>
          <th>{t('Action', $locale)}</th>
          <th>Priority</th>
        </tr>
      </thead>
      <tbody>
        {#each rules as rule, idx (rule.id ?? idx)}
          <tr style="border-bottom: 1px solid #eee;">
            <td style="padding: 10px;">{rule.port}</td>
            <td>{rule.protocol}</td>
            <td>{rule.sourceCidr}</td>
            <td>{rule.action}</td>
            <td>{rule.priority}</td>
          </tr>
        {/each}
        {#if rules.length === 0}
          <tr>
            <td colspan={5} style="padding: 10px; text-align: center;">No security rules found.</td>
          </tr>
        {/if}
      </tbody>
    </table>
  {/if}

  <div style="margin-top: 28px; padding: 16px; border: 1px solid #ddd; border-radius: 6px;">
    <h3 style="margin-top: 0;">Firewall Policy Revisions</h3>
    {#if policyRevisions.length === 0}
      <p style="color: #666; font-size: 0.9em;">No policy revisions applied yet.</p>
    {:else}
      <div style="display: flex; flex-direction: column; gap: 8px;">
        {#each policyRevisions as rev (rev.revision_id)}
          <div style="display: flex; justify-content: space-between; align-items: center; padding: 8px; border: 1px solid #eee; border-radius: 4px;">
            <div>
              <strong>Rev #{rev.revision_number}</strong> &middot; <span>{rev.state}</span> &middot;
              <span style="font-size: 0.85em; color: #666;">Node {rev.node_id}</span>
            </div>
            <div style="display: flex; gap: 8px;">
              {#if rev.state === 'pending_confirm'}
                <button type="button" onclick={() => void api.confirmSecurityPolicy(rev.revision_id).then(loadRules)}>
                  Confirm Policy
                </button>
              {/if}
              {#if rev.state === 'pending_confirm' || rev.state === 'confirmed'}
                <button type="button" onclick={() => void api.rollbackSecurityPolicy(rev.revision_id).then(loadRules)}>
                  Rollback Policy
                </button>
              {/if}
            </div>
          </div>
        {/each}
      </div>
    {/if}
  </div>

  <div style="margin-top: 20px; padding: 16px; border: 1px solid #ddd; border-radius: 6px;">
    <h3 style="margin-top: 0;">Scoped Secret Rotation</h3>
    <form onsubmit={handleRotateSecret} style="display: flex; flex-wrap: wrap; gap: 8px; margin-bottom: 12px;">
      <input aria-label="Node ID" placeholder="Node UUID" bind:value={rotNodeId} required />
      <select aria-label="Secret Scope" bind:value={rotScope}>
        <option value="service_token">service_token</option>
        <option value="db_credential">db_credential</option>
        <option value="webhook_secret">webhook_secret</option>
      </select>
      <input aria-label="Target Name" placeholder="alert-webhook" bind:value={rotTarget} required />
      <input aria-label="New Secret" type="password" placeholder="New secret (min 12 chars)" bind:value={rotSecret} required minlength={12} />
      <button type="submit">Rotate Secret</button>
    </form>
    {#if rotations.length === 0}
      <p style="color: #666; font-size: 0.9em;">No secret rotations recorded.</p>
    {:else}
      <div style="display: flex; flex-direction: column; gap: 6px;">
        {#each rotations as rot (rot.rotation_id)}
          <div style="font-size: 0.9em; padding: 6px; border: 1px solid #eee;">
            <strong>{rot.secret_scope}:{rot.target_name}</strong> &middot; {rot.state} &middot; Recovery point: <code>{rot.recovery_point_id.slice(0, 8)}</code>
          </div>
        {/each}
      </div>
    {/if}
  </div>

  <TenantIsolationPanel />
  <SecurityCompliancePanel />
</div>

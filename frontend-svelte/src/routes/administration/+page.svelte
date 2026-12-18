<script lang="ts">
  import { onMount } from 'svelte';
  import {
    UserPlus,
    Shield,
    Activity,
    Users,
    KeyRound,
    Trash2,
    Building2,
    Terminal,
    FileCode2,
    Layers,
    CheckCircle2,
  } from 'lucide-svelte';
  import { api, type AdminUserRecord, type ApiTokenRecord, type AuditLogRecord } from '$lib/api';
  import { locale, t } from '$lib/localization';
  import { extractErrorMessage } from '$lib/utils/error';
  import ResellersWhiteLabelPanel from '$lib/components/administration/ResellersWhiteLabelPanel.svelte';
  import WebSshSystemdPanel from '$lib/components/administration/WebSshSystemdPanel.svelte';
  import IacCareReportsPanel from '$lib/components/administration/IacCareReportsPanel.svelte';
  import ContractsSdksTerraformPanel from '$lib/components/administration/ContractsSdksTerraformPanel.svelte';
  import EnterpriseGaQualificationPanel from '$lib/components/administration/EnterpriseGaQualificationPanel.svelte';

  type AdminTab =
    | 'operators'
    | 'tokens'
    | 'audit'
    | 'resellers'
    | 'host_ops'
    | 'iac_reports'
    | 'contracts_sdks'
    | 'enterprise_ga';

  let activeTab = $state<AdminTab>('operators');
  let users = $state<AdminUserRecord[]>([]);
  let tokens = $state<ApiTokenRecord[]>([]);
  let auditLogs = $state<AuditLogRecord[]>([]);
  let loading = $state(true);
  let busy = $state(false);
  let error = $state<string | null>(null);

  let showInviteModal = $state(false);
  let inviteUsername = $state('');
  let inviteEmail = $state('');
  let invitePassword = $state('');
  let inviteRole = $state('viewer');

  let tokenName = $state('');
  let tokenScopes = $state('sites:read');
  let createdTokenSecret = $state<string | null>(null);

  async function loadData() {
    loading = true;
    error = null;
    try {
      const [userList, tokenList, auditList] = await Promise.all([
        api.getAdminUsers(),
        api.getApiTokens(),
        api.getAuditLogs(),
      ]);
      users = userList;
      tokens = tokenList;
      auditLogs = auditList;
    } catch (err) {
      error = extractErrorMessage(err, 'Failed to load administration data');
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    void loadData();
  });

  async function handleInvite(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    error = null;
    try {
      await api.createAdminUser({
        username: inviteUsername.trim(),
        email: inviteEmail.trim(),
        password: invitePassword,
        role: inviteRole,
      });
      showInviteModal = false;
      inviteUsername = '';
      inviteEmail = '';
      invitePassword = '';
      inviteRole = 'viewer';
      await loadData();
    } catch (err) {
      error = extractErrorMessage(err, 'Failed to create operator');
    } finally {
      busy = false;
    }
  }

  async function handleDeleteUser(userId: string) {
    busy = true;
    error = null;
    try {
      await api.deleteAdminUser(userId);
      await loadData();
    } catch (err) {
      error = extractErrorMessage(err, 'Failed to delete operator');
    } finally {
      busy = false;
    }
  }

  async function handleCreateToken(e: SubmitEvent) {
    e.preventDefault();
    if (!tokenName.trim()) return;
    busy = true;
    error = null;
    createdTokenSecret = null;
    try {
      const scopes = tokenScopes
        .split(',')
        .map((s) => s.trim())
        .filter(Boolean);
      const res = await api.createApiToken(tokenName.trim(), scopes.length ? scopes : ['sites:read']);
      createdTokenSecret = res.token;
      tokenName = '';
      await loadData();
    } catch (err) {
      error = extractErrorMessage(err, 'Failed to create API token');
    } finally {
      busy = false;
    }
  }

  async function handleRevokeToken(tokenId: string) {
    busy = true;
    error = null;
    try {
      await api.revokeApiToken(tokenId);
      await loadData();
    } catch (err) {
      error = extractErrorMessage(err, 'Failed to revoke API token');
    } finally {
      busy = false;
    }
  }
</script>

<div class="space-y-6">
  <div class="flex justify-between items-center">
    <h1 class="text-2xl font-bold text-gray-900 dark:text-white flex items-center gap-2">
      <Shield class="w-6 h-6" />{t('Administration', $locale)}
    </h1>
    {#if activeTab === 'operators'}
      <button
        type="button"
        onclick={() => (showInviteModal = true)}
        class="flex items-center gap-2 bg-blue-600 hover:bg-blue-700 text-white px-4 py-2 rounded-lg transition-colors"
      >
        <UserPlus class="w-4 h-4" />{t('Invite Operator', $locale)}
      </button>
    {/if}
  </div>

  {#if error}
    <div
      role="alert"
      class="rounded-lg border border-red-300 bg-red-50 px-4 py-3 text-sm text-red-800 dark:border-red-800 dark:bg-red-900/30 dark:text-red-200"
    >
      {error}
    </div>
  {/if}

  <div class="border-b border-gray-200 dark:border-gray-700">
    <nav class="flex space-x-4">
      <button
        type="button"
        onclick={() => (activeTab = 'operators')}
        class={`py-2 px-4 border-b-2 font-medium text-sm transition-colors ${
          activeTab === 'operators'
            ? 'border-blue-500 text-blue-600 dark:text-blue-400'
            : 'border-transparent text-gray-500 hover:text-gray-700 hover:border-gray-300 dark:text-gray-400 dark:hover:text-gray-300'
        }`}
      >
        <div class="flex items-center gap-2">
          <Users class="w-4 h-4" />{t('Operators', $locale)}
        </div>
      </button>
      <button
        type="button"
        onclick={() => (activeTab = 'tokens')}
        class={`py-2 px-4 border-b-2 font-medium text-sm transition-colors ${
          activeTab === 'tokens'
            ? 'border-blue-500 text-blue-600 dark:text-blue-400'
            : 'border-transparent text-gray-500 hover:text-gray-700 hover:border-gray-300 dark:text-gray-400 dark:hover:text-gray-300'
        }`}
      >
        <div class="flex items-center gap-2">
          <KeyRound class="w-4 h-4" />{t('API Tokens', $locale)}
        </div>
      </button>
      <button
        type="button"
        onclick={() => (activeTab = 'audit')}
        class={`py-2 px-4 border-b-2 font-medium text-sm transition-colors ${
          activeTab === 'audit'
            ? 'border-blue-500 text-blue-600 dark:text-blue-400'
            : 'border-transparent text-gray-500 hover:text-gray-700 hover:border-gray-300 dark:text-gray-400 dark:hover:text-gray-300'
        }`}
      >
        <div class="flex items-center gap-2">
          <Activity class="w-4 h-4" />{t('Audit Logs', $locale)}
        </div>
      </button>
      <button
        type="button"
        onclick={() => (activeTab = 'resellers')}
        class={`py-2 px-4 border-b-2 font-medium text-sm transition-colors ${
          activeTab === 'resellers'
            ? 'border-blue-500 text-blue-600 dark:text-blue-400'
            : 'border-transparent text-gray-500 hover:text-gray-700 hover:border-gray-300 dark:text-gray-400 dark:hover:text-gray-300'
        }`}
      >
        <div class="flex items-center gap-2">
          <Building2 class="w-4 h-4" /> Resellers &amp; Branding
        </div>
      </button>
      <button
        type="button"
        onclick={() => (activeTab = 'host_ops')}
        class={`py-2 px-4 border-b-2 font-medium text-sm transition-colors ${
          activeTab === 'host_ops'
            ? 'border-blue-500 text-blue-600 dark:text-blue-400'
            : 'border-transparent text-gray-500 hover:text-gray-700 hover:border-gray-300 dark:text-gray-400 dark:hover:text-gray-300'
        }`}
      >
        <div class="flex items-center gap-2">
          <Terminal class="w-4 h-4" /> Web SSH &amp; Host Ops
        </div>
      </button>
      <button
        type="button"
        onclick={() => (activeTab = 'iac_reports')}
        class={`py-2 px-4 border-b-2 font-medium text-sm transition-colors ${
          activeTab === 'iac_reports'
            ? 'border-blue-500 text-blue-600 dark:text-blue-400'
            : 'border-transparent text-gray-500 hover:text-gray-700 hover:border-gray-300 dark:text-gray-400 dark:hover:text-gray-300'
        }`}
      >
        <div class="flex items-center gap-2">
          <FileCode2 class="w-4 h-4" /> IaC &amp; Care Reports
        </div>
      </button>
      <button
        type="button"
        onclick={() => (activeTab = 'contracts_sdks')}
        class={`py-2 px-4 border-b-2 font-medium text-sm transition-colors ${
          activeTab === 'contracts_sdks'
            ? 'border-blue-500 text-blue-600 dark:text-blue-400'
            : 'border-transparent text-gray-500 hover:text-gray-700 hover:border-gray-300 dark:text-gray-400 dark:hover:text-gray-300'
        }`}
      >
        <div class="flex items-center gap-2">
          <Layers class="w-4 h-4" /> Contracts, SDKs &amp; Terraform
        </div>
      </button>
      <button
        type="button"
        onclick={() => (activeTab = 'enterprise_ga')}
        class={`py-2 px-4 border-b-2 font-medium text-sm transition-colors ${
          activeTab === 'enterprise_ga'
            ? 'border-blue-500 text-blue-600 dark:text-blue-400'
            : 'border-transparent text-gray-500 hover:text-gray-700 hover:border-gray-300 dark:text-gray-400 dark:hover:text-gray-300'
        }`}
      >
        <div class="flex items-center gap-2">
          <CheckCircle2 class="w-4 h-4" /> Enterprise GA 1.0.0
        </div>
      </button>
    </nav>
  </div>

  {#if loading}
    <p class="text-sm text-gray-500 dark:text-gray-400">Loading administration data...</p>
  {:else if activeTab === 'operators'}
    <div class="bg-white dark:bg-gray-800 shadow rounded-lg overflow-hidden border border-gray-200 dark:border-gray-700">
      <table class="min-w-full divide-y divide-gray-200 dark:divide-gray-700">
        <thead class="bg-gray-50 dark:bg-gray-700">
          <tr>
            <th class="px-6 py-3 text-left text-xs font-medium text-gray-500 dark:text-gray-300 uppercase tracking-wider">{t('Username', $locale)}</th>
            <th class="px-6 py-3 text-left text-xs font-medium text-gray-500 dark:text-gray-300 uppercase tracking-wider">{t('Email', $locale)}</th>
            <th class="px-6 py-3 text-left text-xs font-medium text-gray-500 dark:text-gray-300 uppercase tracking-wider">{t('Roles', $locale)}</th>
            <th class="px-6 py-3 text-left text-xs font-medium text-gray-500 dark:text-gray-300 uppercase tracking-wider">{t('Status', $locale)}</th>
            <th class="px-6 py-3 text-right text-xs font-medium text-gray-500 dark:text-gray-300 uppercase tracking-wider">{t('Actions', $locale)}</th>
          </tr>
        </thead>
        <tbody class="bg-white dark:bg-gray-800 divide-y divide-gray-200 dark:divide-gray-700">
          {#each users as op (op.id)}
            <tr>
              <td class="px-6 py-4 whitespace-nowrap text-sm font-medium text-gray-900 dark:text-white">{op.username}</td>
              <td class="px-6 py-4 whitespace-nowrap text-sm text-gray-600 dark:text-gray-300">{op.email}</td>
              <td class="px-6 py-4 whitespace-nowrap text-sm text-gray-500 dark:text-gray-300">{op.roles.join(', ')}</td>
              <td class="px-6 py-4 whitespace-nowrap">
                <span class="px-2 inline-flex text-xs leading-5 font-semibold rounded-full bg-green-100 text-green-800 dark:bg-green-900 dark:text-green-200">
                  {op.status}
                </span>
              </td>
              <td class="px-6 py-4 whitespace-nowrap text-right">
                <button
                  type="button"
                  disabled={busy}
                  aria-label={`Delete ${op.username}`}
                  onclick={() => void handleDeleteUser(op.id)}
                  class="inline-flex items-center gap-1 rounded border border-red-300 px-2.5 py-1 text-xs text-red-600 hover:bg-red-50 dark:border-red-800 dark:text-red-400"
                >
                  <Trash2 class="w-3.5 h-3.5" />{t('Delete', $locale)}
                </button>
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {:else if activeTab === 'tokens'}
    <div class="space-y-4">
      <form
        onsubmit={handleCreateToken}
        class="bg-white dark:bg-gray-800 shadow rounded-lg p-4 border border-gray-200 dark:border-gray-700 grid grid-cols-1 md:grid-cols-3 gap-4 items-end"
      >
        <div>
          <label for="token-name" class="block text-sm font-medium text-gray-700 dark:text-gray-300 mb-1">{t('Token Name', $locale)}</label>
          <input
            id="token-name"
            type="text"
            required
            bind:value={tokenName}
            placeholder="ci-readonly"
            class="w-full rounded-lg border border-gray-300 px-3 py-2 text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          />
        </div>
        <div>
          <label for="token-scopes" class="block text-sm font-medium text-gray-700 dark:text-gray-300 mb-1">
            Scopes (comma-separated)
          </label>
          <input
            id="token-scopes"
            type="text"
            required
            bind:value={tokenScopes}
            placeholder="sites:read"
            class="w-full rounded-lg border border-gray-300 px-3 py-2 font-mono text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          />
        </div>
        <button
          type="submit"
          disabled={busy}
          class="rounded-lg brand-button px-4 py-2 text-sm font-medium text-white disabled:opacity-50"
        >
          {t('Create API Token', $locale)}
        </button>
      </form>

      {#if createdTokenSecret}
        <div
          role="status"
          class="rounded-lg border border-emerald-300 bg-emerald-50 px-4 py-3 text-sm text-emerald-900 dark:border-emerald-800 dark:bg-emerald-900/30 dark:text-emerald-100"
        >
          Copy your new API token now (shown once):
          <code class="font-mono font-semibold">{createdTokenSecret}</code>
        </div>
      {/if}

      <div class="bg-white dark:bg-gray-800 shadow rounded-lg overflow-hidden border border-gray-200 dark:border-gray-700">
        <table class="min-w-full divide-y divide-gray-200 dark:divide-gray-700">
          <thead class="bg-gray-50 dark:bg-gray-700">
            <tr>
              <th class="px-6 py-3 text-left text-xs font-medium text-gray-500 dark:text-gray-300 uppercase tracking-wider">{t('Name', $locale)}</th>
              <th class="px-6 py-3 text-left text-xs font-medium text-gray-500 dark:text-gray-300 uppercase tracking-wider">{t('Scopes', $locale)}</th>
              <th class="px-6 py-3 text-left text-xs font-medium text-gray-500 dark:text-gray-300 uppercase tracking-wider">{t('Status', $locale)}</th>
              <th class="px-6 py-3 text-right text-xs font-medium text-gray-500 dark:text-gray-300 uppercase tracking-wider">{t('Actions', $locale)}</th>
            </tr>
          </thead>
          <tbody class="bg-white dark:bg-gray-800 divide-y divide-gray-200 dark:divide-gray-700">
            {#each tokens as tok (tok.id)}
              <tr>
                <td class="px-6 py-4 whitespace-nowrap text-sm font-medium text-gray-900 dark:text-white">{tok.name}</td>
                <td class="px-6 py-4 whitespace-nowrap font-mono text-xs text-gray-600 dark:text-gray-300">{tok.scopes.join(', ')}</td>
                <td class="px-6 py-4 whitespace-nowrap text-xs">
                  {#if tok.revoked_at}
                    <span class="text-red-600 dark:text-red-400">revoked</span>
                  {:else}
                    <span class="text-emerald-600 dark:text-emerald-400">active</span>
                  {/if}
                </td>
                <td class="px-6 py-4 whitespace-nowrap text-right">
                  {#if !tok.revoked_at}
                    <button
                      type="button"
                      disabled={busy}
                      onclick={() => void handleRevokeToken(tok.id)}
                      class="rounded border border-red-300 px-2.5 py-1 text-xs text-red-600 hover:bg-red-50 dark:border-red-800 dark:text-red-400"
                    >
                      {t('Revoke', $locale)}
                    </button>
                  {/if}
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    </div>
  {:else if activeTab === 'resellers'}
    <ResellersWhiteLabelPanel />
  {:else if activeTab === 'host_ops'}
    <WebSshSystemdPanel />
  {:else if activeTab === 'iac_reports'}
    <IacCareReportsPanel />
  {:else if activeTab === 'contracts_sdks'}
    <ContractsSdksTerraformPanel />
  {:else if activeTab === 'enterprise_ga'}
    <EnterpriseGaQualificationPanel />
  {:else}
    <div class="bg-white dark:bg-gray-800 shadow rounded-lg overflow-hidden border border-gray-200 dark:border-gray-700">
      <table class="min-w-full divide-y divide-gray-200 dark:divide-gray-700">
        <thead class="bg-gray-50 dark:bg-gray-700">
          <tr>
            <th class="px-6 py-3 text-left text-xs font-medium text-gray-500 dark:text-gray-300 uppercase tracking-wider">{t('Timestamp', $locale)}</th>
            <th class="px-6 py-3 text-left text-xs font-medium text-gray-500 dark:text-gray-300 uppercase tracking-wider">{t('Actor', $locale)}</th>
            <th class="px-6 py-3 text-left text-xs font-medium text-gray-500 dark:text-gray-300 uppercase tracking-wider">{t('Action', $locale)}</th>
            <th class="px-6 py-3 text-left text-xs font-medium text-gray-500 dark:text-gray-300 uppercase tracking-wider">{t('Resource', $locale)}</th>
            <th class="px-6 py-3 text-left text-xs font-medium text-gray-500 dark:text-gray-300 uppercase tracking-wider">{t('Details', $locale)}</th>
          </tr>
        </thead>
        <tbody class="bg-white dark:bg-gray-800 divide-y divide-gray-200 dark:divide-gray-700">
          {#each auditLogs as log (log.id)}
            <tr>
              <td class="px-6 py-4 whitespace-nowrap text-xs text-gray-500 dark:text-gray-400">{log.created_at}</td>
              <td class="px-6 py-4 whitespace-nowrap text-sm text-gray-900 dark:text-white">{log.actor_id}</td>
              <td class="px-6 py-4 whitespace-nowrap text-sm font-medium text-blue-600 dark:text-blue-400">{log.action}</td>
              <td class="px-6 py-4 whitespace-nowrap text-xs font-mono text-gray-500 dark:text-gray-300">{log.resource_type}</td>
              <td class="px-6 py-4 text-sm text-gray-500 dark:text-gray-300">{log.detail || log.outcome}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/if}

  {#if showInviteModal}
    <div class="fixed inset-0 bg-black bg-opacity-50 flex items-center justify-center p-4 z-50">
      <div class="bg-white dark:bg-gray-800 rounded-lg max-w-md w-full p-6 space-y-4">
        <h2 class="text-xl font-bold text-gray-900 dark:text-white">{t('Invite Operator', $locale)}</h2>
        <form onsubmit={handleInvite} class="space-y-4">
          <div>
            <label for="invite-username" class="block text-sm font-medium text-gray-700 dark:text-gray-300 mb-1">{t('Username', $locale)}</label>
            <input
              id="invite-username"
              type="text"
              required
              bind:value={inviteUsername}
              class="w-full px-3 py-2 border border-gray-300 dark:border-gray-600 rounded-md shadow-sm dark:bg-gray-700 dark:text-white"
              placeholder="operator1"
            />
          </div>
          <div>
            <label for="invite-email" class="block text-sm font-medium text-gray-700 dark:text-gray-300 mb-1">{t('Email Address', $locale)}</label>
            <input
              id="invite-email"
              type="email"
              required
              bind:value={inviteEmail}
              class="w-full px-3 py-2 border border-gray-300 dark:border-gray-600 rounded-md shadow-sm dark:bg-gray-700 dark:text-white"
              placeholder="operator@example.com"
            />
          </div>
          <div>
            <label for="invite-password" class="block text-sm font-medium text-gray-700 dark:text-gray-300 mb-1">{t('Password', $locale)}</label>
            <input
              id="invite-password"
              type="password"
              required
              minlength={8}
              bind:value={invitePassword}
              class="w-full px-3 py-2 border border-gray-300 dark:border-gray-600 rounded-md shadow-sm dark:bg-gray-700 dark:text-white"
              placeholder="Minimum 8 characters"
            />
          </div>
          <div>
            <label for="invite-role" class="block text-sm font-medium text-gray-700 dark:text-gray-300 mb-1">{t('Role', $locale)}</label>
            <select
              id="invite-role"
              bind:value={inviteRole}
              class="w-full px-3 py-2 border border-gray-300 dark:border-gray-600 rounded-md shadow-sm dark:bg-gray-700 dark:text-white"
            >
              <option value="viewer">{t('Viewer', $locale)}</option>
              <option value="site_operator">{t('Site Operator', $locale)}</option>
              <option value="tenant_admin">{t('Tenant Admin', $locale)}</option>
              <option value="super_admin">{t('Super Admin', $locale)}</option>
            </select>
          </div>
          <div class="flex justify-end space-x-3 pt-4">
            <button
              type="button"
              onclick={() => (showInviteModal = false)}
              class="px-4 py-2 text-sm font-medium text-gray-700 bg-gray-100 hover:bg-gray-200 dark:bg-gray-700 dark:text-gray-300 dark:hover:bg-gray-600 rounded-md"
            >
              {t('Cancel', $locale)}
            </button>
            <button
              type="submit"
              disabled={busy}
              class="px-4 py-2 text-sm font-medium text-white brand-button rounded-md disabled:opacity-50"
            >
              {t('Send Invite', $locale)}
            </button>
          </div>
        </form>
      </div>
    </div>
  {/if}
</div>

<script lang="ts">
  import { onMount } from 'svelte';
  import {
    api,
    createIdempotencyKey,
    type DnsRecordEntry,
    type DnsZoneRecord,
  } from '$lib/api';
  import { locale, t } from '$lib/localization';
  import MailPolicyLogsPanel from '$lib/components/MailPolicyLogsPanel.svelte';
  import type {
    MailAliasRecord,
    MailDkimRecord,
    MailDomainRecord,
    MailboxRecord,
    MailResourceState,
    NodeRecord,
  } from '$lib/types';

  const STATE_BADGE: Record<MailResourceState, string> = {
    provisioning: 'bg-amber-950/60 text-amber-300 border-amber-800',
    ready: 'bg-emerald-950/60 text-emerald-300 border-emerald-800',
    failed: 'bg-red-950/60 text-red-300 border-red-800',
    deleting: 'bg-slate-800 text-slate-300 border-slate-700',
  };

  const MIB = 1024 * 1024;
  const POLL_INTERVAL_MS = 2000;

  function extractErrorMessage(err: unknown, fallback: string): string {
    const anyErr = err as {
      response?: { data?: { error?: { message?: string } } };
      message?: string;
    };
    return anyErr?.response?.data?.error?.message || anyErr?.message || fallback;
  }

  function isForbiddenError(err: unknown): boolean {
    const anyErr = err as {
      response?: { status?: number; data?: { error?: { code?: string } } };
    };
    return (
      anyErr?.response?.status === 403 ||
      anyErr?.response?.data?.error?.code === 'forbidden'
    );
  }

  function isValidDomainName(value: string): boolean {
    const trimmed = value.trim().toLowerCase();
    if (!trimmed || trimmed.length > 253) return false;
    return /^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?(?:\.[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?)+$/.test(
      trimmed,
    );
  }

  function isValidLocalPart(value: string): boolean {
    const trimmed = value.trim().toLowerCase();
    if (!trimmed || trimmed.length > 64) return false;
    return /^[a-z0-9.!#$%&'*+/=?^_`{|}~-]+$/.test(trimmed) && !trimmed.includes('..');
  }

  function isValidEmailAddress(value: string): boolean {
    const trimmed = value.trim().toLowerCase();
    const parts = trimmed.split('@');
    if (parts.length !== 2) return false;
    return isValidLocalPart(parts[0]) && isValidDomainName(parts[1]);
  }

  function isValidDkimSelector(value: string): boolean {
    const trimmed = value.trim().toLowerCase();
    if (!trimmed || trimmed.length > 63) return false;
    return /^[a-z0-9](?:[a-z0-9._-]{0,61}[a-z0-9])?$/.test(trimmed);
  }

  function hasControlChars(value: string): boolean {
    return /[\0\r\n]/.test(value);
  }

  type ConfirmTarget =
    | { kind: 'domain'; id: string; label: string }
    | { kind: 'mailbox'; id: string; label: string }
    | { kind: 'alias'; id: string; label: string }
    | { kind: 'dkim'; id: string; label: string };

  let domains = $state<MailDomainRecord[]>([]);
  let nodes = $state<NodeRecord[]>([]);
  let dnsZones = $state<DnsZoneRecord[]>([]);
  let selectedDomainId = $state<string | null>(null);
  let selectedDomain = $state<MailDomainRecord | null>(null);
  let mailboxes = $state<MailboxRecord[]>([]);
  let aliases = $state<MailAliasRecord[]>([]);
  let dkim = $state<MailDkimRecord | null>(null);
  let linkedZoneRecords = $state<DnsRecordEntry[]>([]);

  let loading = $state(true);
  let deniedMessage = $state<string | null>(null);
  let loadError = $state<string | null>(null);
  let mutationError = $state<string | null>(null);
  let notice = $state<string | null>(null);

  // Domain create/edit modal state
  let isDomainModalOpen = $state(false);
  let editingDomainId = $state<string | null>(null);
  let domainName = $state('');
  let domainNodeId = $state('');
  let domainDnsZoneId = $state('');
  let domainActive = $state(true);
  let domainValidationError = $state<string | null>(null);

  // Mailbox form state
  let editingMailboxId = $state<string | null>(null);
  let mailboxLocalPart = $state('');
  let mailboxPassword = $state('');
  let mailboxQuotaMb = $state('1024');
  let mailboxActive = $state(true);
  let mailboxValidationError = $state<string | null>(null);

  // Alias form state
  let editingAliasId = $state<string | null>(null);
  let aliasLocalPart = $state('');
  let aliasDestinations = $state('');
  let aliasActive = $state(true);
  let aliasValidationError = $state<string | null>(null);

  // DKIM form state
  let dkimSelector = $state('default');
  let dkimEnabled = $state(true);
  let dkimDnsZoneId = $state('');
  let dkimRotate = $state(false);
  let dkimValidationError = $state<string | null>(null);

  // Confirmation state for removals
  let confirmTarget = $state<ConfirmTarget | null>(null);
  let isSubmitting = $state(false);

  // Idempotency key cache keyed by operation slot so failed submissions preserve their key on retry
  const pendingIdempotencyKeys = new Map<string, { signature: string; key: string }>();

  function getIdempotencyKey(slot: string, signature: string): string {
    const existing = pendingIdempotencyKeys.get(slot);
    if (existing && existing.signature === signature) {
      return existing.key;
    }
    const key = createIdempotencyKey();
    pendingIdempotencyKeys.set(slot, { signature, key });
    return key;
  }

  function clearIdempotencyKey(slot: string) {
    pendingIdempotencyKeys.delete(slot);
  }

  async function loadInitialData() {
    loading = true;
    loadError = null;
    deniedMessage = null;
    try {
      const caps = await api
        .getCapabilities()
        .catch(() => ({ capabilities: [] as string[], unavailable: [] as string[] }));
      if (caps.unavailable?.includes('mail')) {
        deniedMessage = 'Mail management capability is unavailable for this workspace.';
        loading = false;
        return;
      }

      const [domainList, nodeList, zoneList] = await Promise.all([
        api.getMailDomains(),
        api.getNodes().catch(() => [] as NodeRecord[]),
        api.getDnsZones().catch(() => [] as DnsZoneRecord[]),
      ]);

      const normalizedDomains = Array.isArray(domainList) ? domainList : [];
      const normalizedNodes = Array.isArray(nodeList) ? nodeList : [];
      const normalizedZones = Array.isArray(zoneList) ? zoneList : [];

      domains = normalizedDomains;
      nodes = normalizedNodes;
      dnsZones = normalizedZones;
      domainNodeId = domainNodeId || normalizedNodes[0]?.node_id || '';
      if (!selectedDomainId || !normalizedDomains.some((d) => d.id === selectedDomainId)) {
        selectedDomainId = normalizedDomains[0]?.id ?? null;
      }
    } catch (err) {
      if (isForbiddenError(err)) {
        deniedMessage = extractErrorMessage(
          err,
          'Access denied: MailManage permission is required to manage mail domains.',
        );
      } else {
        loadError = extractErrorMessage(err, 'Failed to load mail domains.');
      }
    } finally {
      loading = false;
    }
  }

  async function loadDomainDetails(domainId: string) {
    try {
      const details = await api.getMailDomain(domainId);
      selectedDomain = details.domain;
      mailboxes = Array.isArray(details.mailboxes) ? details.mailboxes : [];
      aliases = Array.isArray(details.aliases) ? details.aliases : [];
      dkim = details.dkim ?? null;
      domains = domains.map((d) => (d.id === details.domain.id ? details.domain : d));

      if (details.dkim) {
        dkimSelector = details.dkim.selector;
        dkimEnabled = details.dkim.enabled;
        dkimDnsZoneId = details.dkim.dns_zone_id ?? details.domain.dns_zone_id ?? '';
      } else {
        dkimSelector = 'default';
        dkimEnabled = true;
        dkimDnsZoneId = details.domain.dns_zone_id ?? '';
      }

      const effectiveZoneId = details.dkim?.dns_zone_id ?? details.domain.dns_zone_id;
      if (effectiveZoneId) {
        try {
          const zoneDetail = await api.getDnsZone(effectiveZoneId);
          linkedZoneRecords = Array.isArray(zoneDetail.records) ? zoneDetail.records : [];
          dnsZones = dnsZones.some((z) => z.id === zoneDetail.zone.id)
            ? dnsZones.map((z) => (z.id === zoneDetail.zone.id ? zoneDetail.zone : z))
            : [...dnsZones, zoneDetail.zone];
        } catch {
          linkedZoneRecords = [];
        }
      } else {
        linkedZoneRecords = [];
      }
    } catch (err) {
      if (isForbiddenError(err)) {
        deniedMessage = extractErrorMessage(
          err,
          'Access denied: MailManage permission is required.',
        );
      } else {
        mutationError = extractErrorMessage(err, 'Failed to load mail domain details.');
      }
    }
  }

  onMount(() => {
    void loadInitialData();
  });

  $effect(() => {
    const domainId = selectedDomainId;
    const denied = deniedMessage;
    if (domainId && !denied) {
      void loadDomainDetails(domainId);
    } else if (!domainId) {
      selectedDomain = null;
      mailboxes = [];
      aliases = [];
      dkim = null;
      linkedZoneRecords = [];
    }
  });

  let hasPendingOperation = $derived.by(() => {
    const domainPending =
      selectedDomain?.state === 'provisioning' || selectedDomain?.state === 'deleting';
    const dkimPending = dkim?.state === 'provisioning' || dkim?.state === 'deleting';
    return Boolean(domainPending || dkimPending);
  });

  $effect(() => {
    if (!hasPendingOperation || !selectedDomainId) return;
    const domainId = selectedDomainId;
    const timer = window.setInterval(() => {
      void loadDomainDetails(domainId);
    }, POLL_INTERVAL_MS);
    return () => window.clearInterval(timer);
  });

  function openCreateDomainModal() {
    editingDomainId = null;
    domainName = '';
    domainNodeId = nodes[0]?.node_id || '';
    domainDnsZoneId = '';
    domainActive = true;
    domainValidationError = null;
    isDomainModalOpen = true;
  }

  function openEditDomainModal(domain: MailDomainRecord) {
    editingDomainId = domain.id;
    domainName = domain.domain;
    domainNodeId = domain.node_id;
    domainDnsZoneId = domain.dns_zone_id ?? '';
    domainActive = domain.active;
    domainValidationError = null;
    isDomainModalOpen = true;
  }

  async function handleDomainSubmit(e: SubmitEvent) {
    e.preventDefault();
    mutationError = null;
    notice = null;

    const normalizedDomain = domainName.trim().toLowerCase();
    if (!editingDomainId && !isValidDomainName(normalizedDomain)) {
      domainValidationError = 'Enter a valid canonical domain name (e.g. example.com).';
      return;
    }
    if (!domainNodeId.trim()) {
      domainValidationError = 'Select a target node.';
      return;
    }
    domainValidationError = null;

    const slot = editingDomainId ? `domain-update:${editingDomainId}` : 'domain-create';
    const payload = editingDomainId
      ? {
          node_id: domainNodeId.trim(),
          dns_zone_id: domainDnsZoneId ? domainDnsZoneId : null,
          active: domainActive,
        }
      : {
          domain: normalizedDomain,
          node_id: domainNodeId.trim(),
          dns_zone_id: domainDnsZoneId ? domainDnsZoneId : null,
          active: domainActive,
        };
    const idempotencyKey = getIdempotencyKey(slot, JSON.stringify(payload));

    isSubmitting = true;
    try {
      const res = editingDomainId
        ? await api.updateMailDomain(editingDomainId, payload, idempotencyKey)
        : await api.createMailDomain(
            payload as { domain: string; node_id: string; dns_zone_id?: string | null; active?: boolean },
            idempotencyKey,
          );
      clearIdempotencyKey(slot);
      isDomainModalOpen = false;
      domains = domains.some((d) => d.id === res.domain.id)
        ? domains.map((d) => (d.id === res.domain.id ? res.domain : d))
        : [res.domain, ...domains];
      selectedDomainId = res.domain.id;
      selectedDomain = res.domain;
      notice = `Queued ${editingDomainId ? 'update' : 'creation'} for ${res.domain.domain} (job ${res.job.id}).`;
      await loadDomainDetails(res.domain.id);
    } catch (err) {
      mutationError = extractErrorMessage(
        err,
        `Failed to ${editingDomainId ? 'update' : 'create'} mail domain.`,
      );
    } finally {
      isSubmitting = false;
    }
  }

  async function handleMailboxSubmit(e: SubmitEvent) {
    e.preventDefault();
    if (!selectedDomain) return;
    mutationError = null;
    notice = null;

    const lp = mailboxLocalPart.trim().toLowerCase();
    if (!editingMailboxId && !isValidLocalPart(lp)) {
      mailboxValidationError = 'Enter a valid mailbox local part (e.g. alice).';
      return;
    }
    if (!editingMailboxId && !mailboxPassword) {
      mailboxValidationError = 'Password is required for new mailboxes.';
      return;
    }
    if (mailboxPassword) {
      if (mailboxPassword.length < 8 || hasControlChars(mailboxPassword)) {
        mailboxValidationError =
          'Password must be at least 8 characters without control characters.';
        return;
      }
    }
    const quotaMbNum = Number(mailboxQuotaMb);
    if (!Number.isFinite(quotaMbNum) || quotaMbNum <= 0) {
      mailboxValidationError = 'Quota must be a positive number of MiB.';
      return;
    }
    mailboxValidationError = null;

    const quotaBytes = Math.round(quotaMbNum * MIB);
    const slot = editingMailboxId
      ? `mailbox-update:${editingMailboxId}`
      : `mailbox-create:${selectedDomain.id}`;
    const signature = JSON.stringify({
      domainId: selectedDomain.id,
      editingMailboxId,
      lp,
      hasPassword: Boolean(mailboxPassword),
      pwLen: mailboxPassword.length,
      quotaBytes,
      mailboxActive,
    });
    const idempotencyKey = getIdempotencyKey(slot, signature);

    isSubmitting = true;
    try {
      const res = editingMailboxId
        ? await api.updateMailbox(
            selectedDomain.id,
            editingMailboxId,
            {
              ...(mailboxPassword ? { password: mailboxPassword } : {}),
              quota_bytes: quotaBytes,
              active: mailboxActive,
            },
            idempotencyKey,
          )
        : await api.createMailbox(
            selectedDomain.id,
            {
              local_part: lp,
              password: mailboxPassword,
              quota_bytes: quotaBytes,
              active: mailboxActive,
            },
            idempotencyKey,
          );
      clearIdempotencyKey(slot);
      // Clear credentials from form state immediately after submission succeeds
      mailboxPassword = '';
      editingMailboxId = null;
      mailboxLocalPart = '';
      mailboxQuotaMb = '1024';
      mailboxActive = true;
      selectedDomain = res.domain;
      notice = `Queued mailbox ${editingMailboxId ? 'update' : 'creation'} (job ${res.job.id}).`;
      await loadDomainDetails(selectedDomain.id);
    } catch (err) {
      mutationError = extractErrorMessage(
        err,
        `Failed to ${editingMailboxId ? 'update' : 'create'} mailbox.`,
      );
    } finally {
      isSubmitting = false;
    }
  }

  async function handleAliasSubmit(e: SubmitEvent) {
    e.preventDefault();
    if (!selectedDomain) return;
    mutationError = null;
    notice = null;

    const lp = aliasLocalPart.trim().toLowerCase();
    if (!editingAliasId && !isValidLocalPart(lp)) {
      aliasValidationError = 'Enter a valid alias local part (e.g. support).';
      return;
    }
    const destList = aliasDestinations
      .split(/[\n,]+/)
      .map((s) => s.trim().toLowerCase())
      .filter(Boolean);
    if (destList.length === 0) {
      aliasValidationError = 'Specify at least one destination address.';
      return;
    }
    if (destList.some((d) => !isValidEmailAddress(d))) {
      aliasValidationError = 'All alias destinations must be valid email addresses.';
      return;
    }
    aliasValidationError = null;

    const slot = editingAliasId
      ? `alias-update:${editingAliasId}`
      : `alias-create:${selectedDomain.id}`;
    const signature = JSON.stringify({
      domainId: selectedDomain.id,
      editingAliasId,
      lp,
      destList,
      aliasActive,
    });
    const idempotencyKey = getIdempotencyKey(slot, signature);

    isSubmitting = true;
    try {
      const res = editingAliasId
        ? await api.updateMailAlias(
            selectedDomain.id,
            editingAliasId,
            { destinations: destList, active: aliasActive },
            idempotencyKey,
          )
        : await api.createMailAlias(
            selectedDomain.id,
            { local_part: lp, destinations: destList, active: aliasActive },
            idempotencyKey,
          );
      clearIdempotencyKey(slot);
      editingAliasId = null;
      aliasLocalPart = '';
      aliasDestinations = '';
      aliasActive = true;
      selectedDomain = res.domain;
      notice = `Queued alias ${editingAliasId ? 'update' : 'creation'} (job ${res.job.id}).`;
      await loadDomainDetails(selectedDomain.id);
    } catch (err) {
      mutationError = extractErrorMessage(
        err,
        `Failed to ${editingAliasId ? 'update' : 'create'} alias.`,
      );
    } finally {
      isSubmitting = false;
    }
  }

  async function handleDkimSubmit(e: SubmitEvent) {
    e.preventDefault();
    if (!selectedDomain) return;
    mutationError = null;
    notice = null;

    const selector = dkimSelector.trim().toLowerCase();
    if (!isValidDkimSelector(selector)) {
      dkimValidationError = 'Enter a valid DKIM selector (e.g. default).';
      return;
    }
    dkimValidationError = null;

    const payload = {
      selector,
      enabled: dkimEnabled,
      dns_zone_id: dkimDnsZoneId ? dkimDnsZoneId : null,
      rotate: dkimRotate,
    };
    const slot = `dkim-upsert:${selectedDomain.id}`;
    const idempotencyKey = getIdempotencyKey(slot, JSON.stringify(payload));

    isSubmitting = true;
    try {
      const res = await api.upsertMailDkim(selectedDomain.id, payload, idempotencyKey);
      clearIdempotencyKey(slot);
      dkimRotate = false;
      dkim = res.dkim;
      selectedDomain = res.domain;
      notice = `Queued DKIM configuration for ${selectedDomain.domain} (job ${res.job.id}).`;
      await loadDomainDetails(selectedDomain.id);
    } catch (err) {
      mutationError = extractErrorMessage(err, 'Failed to save DKIM configuration.');
    } finally {
      isSubmitting = false;
    }
  }

  async function handleConfirmDelete() {
    if (!confirmTarget) return;
    mutationError = null;
    notice = null;

    const slot = `delete:${confirmTarget.kind}:${confirmTarget.id}`;
    const idempotencyKey = getIdempotencyKey(slot, slot);
    isSubmitting = true;
    try {
      if (confirmTarget.kind === 'domain') {
        const res = await api.deleteMailDomain(confirmTarget.id, idempotencyKey);
        clearIdempotencyKey(slot);
        const label = confirmTarget.label;
        confirmTarget = null;
        notice = `Queued deletion for ${label} (job ${res.job.id}).`;
        await loadInitialData();
      } else if (confirmTarget.kind === 'mailbox' && selectedDomain) {
        const res = await api.deleteMailbox(selectedDomain.id, confirmTarget.id, idempotencyKey);
        clearIdempotencyKey(slot);
        const label = confirmTarget.label;
        confirmTarget = null;
        selectedDomain = res.domain;
        notice = `Queued mailbox removal for ${label} (job ${res.job.id}).`;
        await loadDomainDetails(selectedDomain.id);
      } else if (confirmTarget.kind === 'alias' && selectedDomain) {
        const res = await api.deleteMailAlias(selectedDomain.id, confirmTarget.id, idempotencyKey);
        clearIdempotencyKey(slot);
        const label = confirmTarget.label;
        confirmTarget = null;
        selectedDomain = res.domain;
        notice = `Queued alias removal for ${label} (job ${res.job.id}).`;
        await loadDomainDetails(selectedDomain.id);
      } else if (confirmTarget.kind === 'dkim' && selectedDomain) {
        const res = await api.deleteMailDkim(selectedDomain.id, idempotencyKey);
        clearIdempotencyKey(slot);
        confirmTarget = null;
        dkim = res.dkim;
        selectedDomain = res.domain;
        notice = `Queued DKIM disable/removal for ${selectedDomain.domain} (job ${res.job.id}).`;
        await loadDomainDetails(selectedDomain.id);
      }
    } catch (err) {
      mutationError = extractErrorMessage(err, `Failed to delete ${confirmTarget?.label ?? 'item'}.`);
    } finally {
      isSubmitting = false;
    }
  }

  let ownedDkimZone = $derived.by(() => {
    const zoneId = dkim?.dns_zone_id ?? selectedDomain?.dns_zone_id;
    if (!zoneId) return null;
    return dnsZones.find((z) => z.id === zoneId) ?? null;
  });

  let dkimPublicationStatus = $derived.by(() => {
    if (!ownedDkimZone) return null;
    const expectedName = `${dkim?.selector || dkimSelector}._domainkey`;
    const matchingTxt = linkedZoneRecords.find(
      (r) => r.record_type === 'TXT' && r.name.toLowerCase() === expectedName.toLowerCase(),
    );
    if (ownedDkimZone.state === 'failed') {
      return { label: 'DNS zone failed', tone: 'text-red-300 bg-red-950/60 border-red-800' };
    }
    if (matchingTxt && ownedDkimZone.state === 'ready') {
      return {
        label: 'Published in DNS zone',
        tone: 'text-emerald-300 bg-emerald-950/60 border-emerald-800',
      };
    }
    if (matchingTxt) {
      return {
        label: 'DNS sync provisioning',
        tone: 'text-amber-300 bg-amber-950/60 border-amber-800',
      };
    }
    return {
      label: 'Not yet published in DNS zone',
      tone: 'text-slate-300 bg-slate-800 border-slate-700',
    };
  });
</script>

{#if loading}
  <div class="p-8 text-center text-slate-400">Loading mail domains...</div>
{:else if deniedMessage}
  <div
    role="alert"
    class="p-6 bg-red-950/50 border border-red-800 rounded-lg text-red-200 space-y-2"
  >
    <h2 class="text-lg font-semibold text-red-100">Access Denied</h2>
    <p class="text-sm">{deniedMessage}</p>
  </div>
{:else}
  <div class="space-y-6">
    <div class="flex flex-wrap justify-between items-center gap-4">
      <div>
        <h2 class="text-xl font-semibold text-white">Mail Domains &amp; DKIM</h2>
        <p class="text-sm text-slate-400">
          Manage mail domains, mailboxes, local aliases, and DKIM signing configuration.
        </p>
      </div>
      <button
        type="button"
        onclick={openCreateDomainModal}
        class="px-4 py-2 bg-sky-600 hover:bg-sky-500 text-white text-sm font-medium rounded-md"
      >
        Create Mail Domain
      </button>
    </div>

    {#if loadError}
      <div
        role="alert"
        class="p-3 bg-red-950/60 border border-red-800 rounded text-sm text-red-300 flex items-center justify-between gap-3"
      >
        <span>{loadError}</span>
        <button
          type="button"
          onclick={() => void loadInitialData()}
          class="px-3 py-1 bg-red-900/70 hover:bg-red-800 text-red-100 rounded text-xs"
        >
          {t('Retry', $locale)}
        </button>
      </div>
    {/if}

    {#if mutationError}
      <div
        role="alert"
        class="p-3 bg-red-950/60 border border-red-800 rounded text-sm text-red-300"
      >
        {mutationError}
      </div>
    {/if}

    {#if notice}
      <div class="p-3 bg-sky-950/60 border border-sky-800 rounded text-sm text-sky-200">
        {notice}
      </div>
    {/if}

    {#if confirmTarget}
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby="confirm-delete-title"
        class="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4"
      >
        <div class="bg-slate-900 border border-slate-800 rounded-lg max-w-md w-full p-6 space-y-4">
          <h3 id="confirm-delete-title" class="text-lg font-medium text-white">
            Confirm Removal
          </h3>
          <p class="text-sm text-slate-300">
            Are you sure you want to remove <span class="font-mono text-white">{confirmTarget.label}</span>?
          </p>
          <div class="flex justify-end gap-3">
            <button
              type="button"
              onclick={() => (confirmTarget = null)}
              class="px-4 py-2 text-sm text-slate-400 hover:text-slate-200"
            >
              {t('Cancel', $locale)}
            </button>
            <button
              type="button"
              disabled={isSubmitting}
              onclick={() => void handleConfirmDelete()}
              class="px-4 py-2 bg-red-600 hover:bg-red-500 text-white text-sm font-medium rounded disabled:opacity-50"
            >
              Confirm Delete
            </button>
          </div>
        </div>
      </div>
    {/if}

    {#if isDomainModalOpen}
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby="mail-domain-modal-title"
        class="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4"
      >
        <div class="bg-slate-900 border border-slate-800 rounded-lg max-w-md w-full p-6">
          <h3 id="mail-domain-modal-title" class="text-lg font-medium text-white mb-4">
            {editingDomainId ? 'Update Mail Domain' : 'Create Mail Domain'}
          </h3>
          <form onsubmit={handleDomainSubmit} novalidate class="space-y-4">
            {#if domainValidationError}
              <div class="p-2.5 bg-red-950/60 border border-red-800 rounded text-xs text-red-300">
                {domainValidationError}
              </div>
            {/if}
            <div>
              <label for="mail-domain-name" class="block text-sm text-slate-300 mb-1">
                Domain Name
              </label>
              <input
                id="mail-domain-name"
                type="text"
                bind:value={domainName}
                disabled={Boolean(editingDomainId)}
                placeholder="example.com"
                class="w-full px-3 py-2 bg-slate-950 border border-slate-800 rounded text-slate-200 text-sm font-mono disabled:opacity-60"
              />
            </div>
            <div>
              <label for="mail-domain-node" class="block text-sm text-slate-300 mb-1">
                Target Node
              </label>
              {#if nodes.length > 0}
                <select
                  id="mail-domain-node"
                  bind:value={domainNodeId}
                  class="w-full px-3 py-2 bg-slate-950 border border-slate-800 rounded text-slate-200 text-sm"
                >
                  <option value="">Select node...</option>
                  {#each nodes as node (node.node_id)}
                    <option value={node.node_id}>
                      {node.name} ({node.state})
                    </option>
                  {/each}
                </select>
              {:else}
                <input
                  id="mail-domain-node"
                  type="text"
                  bind:value={domainNodeId}
                  placeholder="Node UUID"
                  class="w-full px-3 py-2 bg-slate-950 border border-slate-800 rounded text-slate-200 text-sm font-mono"
                />
              {/if}
            </div>
            <div>
              <label for="mail-domain-dns-zone" class="block text-sm text-slate-300 mb-1">
                Owned DNS Zone (Optional)
              </label>
              <select
                id="mail-domain-dns-zone"
                bind:value={domainDnsZoneId}
                class="w-full px-3 py-2 bg-slate-950 border border-slate-800 rounded text-slate-200 text-sm"
              >
                <option value="">{t('None', $locale)}</option>
                {#each dnsZones as zone (zone.id)}
                  <option value={zone.id}>
                    {zone.domain} ({zone.state})
                  </option>
                {/each}
              </select>
            </div>
            <label class="flex items-center gap-2 text-sm text-slate-300">
              <input type="checkbox" bind:checked={domainActive} />
              <span>{t('Active', $locale)}</span>
            </label>
            <div class="flex justify-end gap-3 pt-2">
              <button
                type="button"
                onclick={() => (isDomainModalOpen = false)}
                class="px-4 py-2 text-sm text-slate-400 hover:text-slate-200"
              >
                {t('Cancel', $locale)}
              </button>
              <button
                type="submit"
                disabled={isSubmitting}
                class="px-4 py-2 bg-sky-600 hover:bg-sky-500 text-white text-sm font-medium rounded disabled:opacity-50"
              >
                Save Domain
              </button>
            </div>
          </form>
        </div>
      </div>
    {/if}

    {#if domains.length === 0}
      <div class="p-10 text-center bg-slate-900 border border-slate-800 rounded-lg text-slate-400">
        No mail domains configured yet.
      </div>
    {:else}
      <div class="grid grid-cols-1 lg:grid-cols-4 gap-6">
        <div class="bg-slate-900 border border-slate-800 rounded-lg p-3 space-y-2">
          <h3 class="text-xs font-semibold text-slate-400 uppercase tracking-wider px-2">
            Mail Domains
          </h3>
          <ul class="space-y-1">
            {#each domains as dom (dom.id)}
              <li>
                <button
                  type="button"
                  onclick={() => (selectedDomainId = dom.id)}
                  class={`w-full text-left px-3 py-2 rounded text-sm flex items-center justify-between gap-2 ${
                    selectedDomainId === dom.id
                      ? 'bg-slate-800 text-white'
                      : 'text-slate-300 hover:bg-slate-800/50'
                  }`}
                >
                  <span class="font-mono truncate">{dom.domain}</span>
                  <span class={`text-[11px] px-1.5 py-0.5 rounded border ${STATE_BADGE[dom.state]}`}>
                    {dom.state}
                  </span>
                </button>
              </li>
            {/each}
          </ul>
        </div>

        {#if selectedDomain}
          <div class="lg:col-span-3 space-y-6">
            <!-- Domain Status & Revisions -->
            <div class="bg-slate-900 border border-slate-800 rounded-lg p-4 space-y-3">
              <div class="flex flex-wrap items-center justify-between gap-4">
                <div>
                  <div class="flex items-center gap-3">
                    <h3 class="text-lg font-mono font-semibold text-white">
                      {selectedDomain.domain}
                    </h3>
                    <span class={`text-xs px-2 py-0.5 rounded border ${STATE_BADGE[selectedDomain.state]}`}>
                      {selectedDomain.state}
                    </span>
                    <span class="text-xs px-2 py-0.5 rounded border border-slate-700 text-slate-300">
                      {selectedDomain.active ? 'active' : 'disabled'}
                    </span>
                  </div>
                  <div class="text-xs text-slate-400 mt-1 flex flex-wrap gap-x-4 gap-y-1">
                    <span>Desired Rev: {selectedDomain.desired_revision}</span>
                    <span>Queued Rev: {selectedDomain.queued_revision ?? '—'}</span>
                    <span>Applied Rev: {selectedDomain.applied_revision ?? '—'}</span>
                    <span>Failed Rev: {selectedDomain.failed_revision ?? '—'}</span>
                    {#if selectedDomain.pending_job_id}
                      <span class="font-mono text-amber-300">
                        Pending Job: {selectedDomain.pending_job_id}
                      </span>
                    {/if}
                  </div>
                  {#if selectedDomain.last_error}
                    <p class="text-xs text-red-400 mt-1">{selectedDomain.last_error}</p>
                  {/if}
                </div>
                <div class="flex items-center gap-2">
                  <button
                    type="button"
                    onclick={() => selectedDomain && openEditDomainModal(selectedDomain)}
                    class="px-3 py-1.5 text-xs bg-slate-800 hover:bg-slate-700 text-slate-200 border border-slate-700 rounded"
                  >
                    Edit Domain
                  </button>
                  <button
                    type="button"
                    onclick={() =>
                      selectedDomain &&
                      (confirmTarget = {
                        kind: 'domain',
                        id: selectedDomain.id,
                        label: selectedDomain.domain,
                      })
                    }
                    class="px-3 py-1.5 text-xs bg-red-950/60 hover:bg-red-900/70 text-red-300 border border-red-800 rounded"
                  >
                    Delete Domain
                  </button>
                </div>
              </div>
            </div>

            <!-- Mailboxes -->
            <div class="bg-slate-900 border border-slate-800 rounded-lg p-4 space-y-4">
              <h4 class="text-sm font-semibold text-white">Mailboxes</h4>
              <table class="w-full text-left border-collapse">
                <thead>
                  <tr class="border-b border-slate-800 text-xs font-medium text-slate-400 uppercase">
                    <th class="py-2 px-3">Address</th>
                    <th class="py-2 px-3">Quota</th>
                    <th class="py-2 px-3">{t('Status', $locale)}</th>
                    <th class="py-2 px-3 text-right">{t('Actions', $locale)}</th>
                  </tr>
                </thead>
                <tbody class="divide-y divide-slate-800/60 text-sm">
                  {#if mailboxes.length === 0}
                    <tr>
                      <td colspan={4} class="py-4 text-center text-slate-500">
                        No mailboxes configured for this domain.
                      </td>
                    </tr>
                  {:else}
                    {#each mailboxes as mb (mb.id)}
                      <tr>
                        <td class="py-2 px-3 font-mono text-xs text-slate-200">
                          {mb.address}
                        </td>
                        <td class="py-2 px-3 font-mono text-xs text-slate-300">
                          {Math.round(mb.quota_bytes / MIB)} MiB
                        </td>
                        <td class="py-2 px-3 text-xs text-slate-300">
                          {mb.active ? 'active' : 'disabled'}
                        </td>
                        <td class="py-2 px-3 text-right space-x-2">
                          <button
                            type="button"
                            onclick={() => {
                              editingMailboxId = mb.id;
                              mailboxLocalPart = mb.local_part;
                              mailboxPassword = '';
                              mailboxQuotaMb = String(Math.round(mb.quota_bytes / MIB));
                              mailboxActive = mb.active;
                              mailboxValidationError = null;
                            }}
                            class="text-xs text-sky-400 hover:text-sky-300"
                          >
                            {t('Edit', $locale)}
                          </button>
                          <button
                            type="button"
                            onclick={() =>
                              (confirmTarget = {
                                kind: 'mailbox',
                                id: mb.id,
                                label: mb.address,
                              })
                            }
                            class="text-xs text-red-400 hover:text-red-300"
                          >
                            {t('Delete', $locale)}
                          </button>
                        </td>
                      </tr>
                    {/each}
                  {/if}
                </tbody>
              </table>

              <form onsubmit={handleMailboxSubmit} novalidate class="grid grid-cols-1 md:grid-cols-4 gap-3 pt-2 border-t border-slate-800">
                {#if mailboxValidationError}
                  <div class="md:col-span-4 p-2 bg-red-950/60 border border-red-800 rounded text-xs text-red-300">
                    {mailboxValidationError}
                  </div>
                {/if}
                <div>
                  <label for="mailbox-local-part" class="block text-xs text-slate-400 mb-1">
                    Mailbox Local Part
                  </label>
                  <input
                    id="mailbox-local-part"
                    type="text"
                    bind:value={mailboxLocalPart}
                    disabled={Boolean(editingMailboxId)}
                    placeholder="alice"
                    class="w-full px-2.5 py-1.5 bg-slate-950 border border-slate-800 rounded text-slate-200 text-sm font-mono disabled:opacity-60"
                  />
                </div>
                <div>
                  <label for="mailbox-password" class="block text-xs text-slate-400 mb-1">
                    {editingMailboxId ? 'New Password (Optional)' : 'Mailbox Password'}
                  </label>
                  <input
                    id="mailbox-password"
                    type="password"
                    bind:value={mailboxPassword}
                    placeholder="Min 8 characters"
                    class="w-full px-2.5 py-1.5 bg-slate-950 border border-slate-800 rounded text-slate-200 text-sm"
                  />
                </div>
                <div>
                  <label for="mailbox-quota" class="block text-xs text-slate-400 mb-1">
                    Quota (MiB)
                  </label>
                  <input
                    id="mailbox-quota"
                    type="number"
                    min={1}
                    bind:value={mailboxQuotaMb}
                    class="w-full px-2.5 py-1.5 bg-slate-950 border border-slate-800 rounded text-slate-200 text-sm font-mono"
                  />
                </div>
                <div class="flex items-end justify-between gap-2">
                  <label class="flex items-center gap-1.5 text-xs text-slate-300 pb-2">
                    <input type="checkbox" bind:checked={mailboxActive} />
                    <span>{t('Active', $locale)}</span>
                  </label>
                  <div class="flex gap-2">
                    {#if editingMailboxId}
                      <button
                        type="button"
                        onclick={() => {
                          editingMailboxId = null;
                          mailboxLocalPart = '';
                          mailboxPassword = '';
                          mailboxQuotaMb = '1024';
                          mailboxActive = true;
                        }}
                        class="px-2.5 py-1.5 text-xs text-slate-400 hover:text-slate-200"
                      >
                        {t('Cancel', $locale)}
                      </button>
                    {/if}
                    <button
                      type="submit"
                      disabled={isSubmitting}
                      class="px-3 py-1.5 bg-sky-600 hover:bg-sky-500 text-white text-xs font-medium rounded disabled:opacity-50"
                    >
                      {editingMailboxId ? 'Update Mailbox' : 'Add Mailbox'}
                    </button>
                  </div>
                </div>
              </form>
            </div>

            <!-- Local Aliases -->
            <div class="bg-slate-900 border border-slate-800 rounded-lg p-4 space-y-4">
              <h4 class="text-sm font-semibold text-white">Local Aliases</h4>
              <table class="w-full text-left border-collapse">
                <thead>
                  <tr class="border-b border-slate-800 text-xs font-medium text-slate-400 uppercase">
                    <th class="py-2 px-3">{t('Source', $locale)}</th>
                    <th class="py-2 px-3">Destinations</th>
                    <th class="py-2 px-3">{t('Status', $locale)}</th>
                    <th class="py-2 px-3 text-right">{t('Actions', $locale)}</th>
                  </tr>
                </thead>
                <tbody class="divide-y divide-slate-800/60 text-sm">
                  {#if aliases.length === 0}
                    <tr>
                      <td colspan={4} class="py-4 text-center text-slate-500">
                        No aliases configured for this domain.
                      </td>
                    </tr>
                  {:else}
                    {#each aliases as al (al.id)}
                      <tr>
                        <td class="py-2 px-3 font-mono text-xs text-slate-200">
                          {al.source}
                        </td>
                        <td class="py-2 px-3 font-mono text-xs text-slate-300">
                          {al.destinations.join(', ')}
                        </td>
                        <td class="py-2 px-3 text-xs text-slate-300">
                          {al.active ? 'active' : 'disabled'}
                        </td>
                        <td class="py-2 px-3 text-right space-x-2">
                          <button
                            type="button"
                            onclick={() => {
                              editingAliasId = al.id;
                              aliasLocalPart = al.source.split('@')[0] || '';
                              aliasDestinations = al.destinations.join(', ');
                              aliasActive = al.active;
                              aliasValidationError = null;
                            }}
                            class="text-xs text-sky-400 hover:text-sky-300"
                          >
                            {t('Edit', $locale)}
                          </button>
                          <button
                            type="button"
                            onclick={() =>
                              (confirmTarget = {
                                kind: 'alias',
                                id: al.id,
                                label: al.source,
                              })
                            }
                            class="text-xs text-red-400 hover:text-red-300"
                          >
                            {t('Delete', $locale)}
                          </button>
                        </td>
                      </tr>
                    {/each}
                  {/if}
                </tbody>
              </table>

              <form onsubmit={handleAliasSubmit} novalidate class="grid grid-cols-1 md:grid-cols-3 gap-3 pt-2 border-t border-slate-800">
                {#if aliasValidationError}
                  <div class="md:col-span-3 p-2 bg-red-950/60 border border-red-800 rounded text-xs text-red-300">
                    {aliasValidationError}
                  </div>
                {/if}
                <div>
                  <label for="alias-local-part" class="block text-xs text-slate-400 mb-1">
                    Alias Local Part
                  </label>
                  <input
                    id="alias-local-part"
                    type="text"
                    bind:value={aliasLocalPart}
                    disabled={Boolean(editingAliasId)}
                    placeholder="support"
                    class="w-full px-2.5 py-1.5 bg-slate-950 border border-slate-800 rounded text-slate-200 text-sm font-mono disabled:opacity-60"
                  />
                </div>
                <div>
                  <label for="alias-destinations" class="block text-xs text-slate-400 mb-1">
                    Destinations (comma-separated)
                  </label>
                  <input
                    id="alias-destinations"
                    type="text"
                    bind:value={aliasDestinations}
                    placeholder="alice@example.com"
                    class="w-full px-2.5 py-1.5 bg-slate-950 border border-slate-800 rounded text-slate-200 text-sm font-mono"
                  />
                </div>
                <div class="flex items-end justify-between gap-2">
                  <label class="flex items-center gap-1.5 text-xs text-slate-300 pb-2">
                    <input type="checkbox" bind:checked={aliasActive} />
                    <span>{t('Active', $locale)}</span>
                  </label>
                  <div class="flex gap-2">
                    {#if editingAliasId}
                      <button
                        type="button"
                        onclick={() => {
                          editingAliasId = null;
                          aliasLocalPart = '';
                          aliasDestinations = '';
                          aliasActive = true;
                        }}
                        class="px-2.5 py-1.5 text-xs text-slate-400 hover:text-slate-200"
                      >
                        {t('Cancel', $locale)}
                      </button>
                    {/if}
                    <button
                      type="submit"
                      disabled={isSubmitting}
                      class="px-3 py-1.5 bg-sky-600 hover:bg-sky-500 text-white text-xs font-medium rounded disabled:opacity-50"
                    >
                      {editingAliasId ? 'Update Alias' : 'Add Alias'}
                    </button>
                  </div>
                </div>
              </form>
            </div>

            <!-- DKIM Configuration & DNS Publication -->
            <div class="bg-slate-900 border border-slate-800 rounded-lg p-4 space-y-4">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="flex items-center gap-2">
                  <h4 class="text-sm font-semibold text-white">DKIM Signing &amp; DNS Publication</h4>
                  {#if dkim}
                    <span class={`text-xs px-2 py-0.5 rounded border ${STATE_BADGE[dkim.state]}`}>
                      {dkim.state}
                    </span>
                  {/if}
                </div>
                {#if dkim}
                  <button
                    type="button"
                    onclick={() =>
                      selectedDomain &&
                      dkim &&
                      (confirmTarget = {
                        kind: 'dkim',
                        id: selectedDomain.id,
                        label: `${dkim.selector}._domainkey.${selectedDomain.domain}`,
                      })
                    }
                    class="px-2.5 py-1 text-xs bg-red-950/60 hover:bg-red-900/70 text-red-300 border border-red-800 rounded"
                  >
                    Remove DKIM
                  </button>
                {/if}
              </div>

              {#if dkim}
                <div class="p-3 bg-slate-950/60 border border-slate-800 rounded space-y-2 text-xs">
                  <div class="flex flex-wrap gap-x-4 gap-y-1 text-slate-400">
                    <span>
                      Selector: <span class="font-mono text-slate-200">{dkim.selector}</span>
                    </span>
                    <span>Queued Rev: {dkim.queued_revision ?? '—'}</span>
                    <span>Applied Rev: {dkim.applied_revision ?? '—'}</span>
                    <span>Failed Rev: {dkim.failed_revision ?? '—'}</span>
                    {#if dkim.pending_job_id}
                      <span class="font-mono text-amber-300">
                        Pending Job: {dkim.pending_job_id}
                      </span>
                    {/if}
                  </div>
                  {#if dkim.last_error}
                    <p class="text-red-400">{dkim.last_error}</p>
                  {/if}
                  <div>
                    <span class="text-slate-400">Public TXT Record:</span>
                    <pre class="mt-1 p-2 bg-slate-900 border border-slate-800 rounded font-mono text-slate-200 break-all whitespace-pre-wrap">{dkim.txt_record || 'Pending agent key generation...'}</pre>
                  </div>
                  {#if ownedDkimZone && dkimPublicationStatus}
                    <div class="flex flex-wrap items-center gap-2 pt-1">
                      <span class="text-slate-400">
                        Owned DNS Zone:{' '}
                        <span class="font-mono text-slate-200">{ownedDkimZone.domain}</span> ({ownedDkimZone.state})
                      </span>
                      <span class={`px-2 py-0.5 rounded border ${dkimPublicationStatus.tone}`}>
                        {dkimPublicationStatus.label}
                      </span>
                    </div>
                  {/if}
                </div>
              {/if}

              <form onsubmit={handleDkimSubmit} novalidate class="grid grid-cols-1 md:grid-cols-4 gap-3">
                {#if dkimValidationError}
                  <div class="md:col-span-4 p-2 bg-red-950/60 border border-red-800 rounded text-xs text-red-300">
                    {dkimValidationError}
                  </div>
                {/if}
                <div>
                  <label for="dkim-selector" class="block text-xs text-slate-400 mb-1">
                    DKIM Selector
                  </label>
                  <input
                    id="dkim-selector"
                    type="text"
                    bind:value={dkimSelector}
                    placeholder="default"
                    class="w-full px-2.5 py-1.5 bg-slate-950 border border-slate-800 rounded text-slate-200 text-sm font-mono"
                  />
                </div>
                <div>
                  <label for="dkim-dns-zone" class="block text-xs text-slate-400 mb-1">
                    Publish to DNS Zone
                  </label>
                  <select
                    id="dkim-dns-zone"
                    bind:value={dkimDnsZoneId}
                    class="w-full px-2.5 py-1.5 bg-slate-950 border border-slate-800 rounded text-slate-200 text-sm"
                  >
                    <option value="">{t('None', $locale)}</option>
                    {#each dnsZones as zone (zone.id)}
                      <option value={zone.id}>
                        {zone.domain} ({zone.state})
                      </option>
                    {/each}
                  </select>
                </div>
                <div class="flex items-end gap-4 pb-1.5">
                  <label class="flex items-center gap-1.5 text-xs text-slate-300">
                    <input type="checkbox" bind:checked={dkimEnabled} />
                    <span>{t('Enabled', $locale)}</span>
                  </label>
                  <label class="flex items-center gap-1.5 text-xs text-slate-300">
                    <input type="checkbox" bind:checked={dkimRotate} />
                    <span>Rotate Key</span>
                  </label>
                </div>
                <div class="flex items-end justify-end">
                  <button
                    type="submit"
                    disabled={isSubmitting}
                    class="px-3 py-1.5 bg-sky-600 hover:bg-sky-500 text-white text-xs font-medium rounded disabled:opacity-50"
                  >
                    Save DKIM
                  </button>
                </div>
              </form>
            </div>
          </div>
        {/if}
      </div>
    {/if}

    <MailPolicyLogsPanel {domains} />
  </div>
{/if}

import { describe, it, expect, beforeEach, vi } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/svelte';
import { v3v4Api } from '$lib/api';
import PortalFederationPage from '../src/routes/portal-federation/+page.svelte';

function mockInitialLists() {
  vi.spyOn(v3v4Api, 'listPortalMarketplace').mockResolvedValue({
    items: [
      {
        id: 'app-1',
        tenant_id: 't-1',
        slug: 'prometheus-stack',
        title: 'Prometheus Stack',
        category: 'observability',
        version: '2.1.0',
        manifest_url: 'https://apps.fp.local/prom/manifest.json',
        published: true,
        created_at: '2026-12-18T00:00:00Z',
        updated_at: '2026-12-18T00:00:00Z',
      },
    ],
  });

  vi.spyOn(v3v4Api, 'listFederationDelegations').mockResolvedValue({
    delegations: [
      {
        id: 'del-1',
        parent_org_id: 'org-root',
        child_org_id: 'org-eu',
        role: 'admin',
        active: true,
        created_at: '2026-12-18T00:00:00Z',
        revoked_at: null,
      },
    ],
  });

  vi.spyOn(v3v4Api, 'listCells').mockResolvedValue({
    cells: [
      {
        id: 'cell-1',
        tenant_id: 't-1',
        cell_name: 'cell-us-east-01',
        region: 'us-east-1',
        endpoint_url: 'https://cell-01.fp.internal',
        max_node_capacity: 1000,
        active_nodes: 420,
        blast_radius_pct: 10,
        healthy: true,
        created_at: '2026-12-18T00:00:00Z',
        updated_at: '2026-12-18T00:00:00Z',
      },
    ],
  });

  vi.spyOn(v3v4Api, 'listSuperCells').mockResolvedValue({
    super_cells: [
      {
        id: 'sc-1',
        tenant_id: 't-1',
        name: 'na-supercell-01',
        continent: 'north-america',
        region_cells: 10,
        node_capacity: 50000,
        site_capacity: 500000,
        gossip_fanout: 6,
        created_at: '2026-12-18T00:00:00Z',
        updated_at: '2026-12-18T00:00:00Z',
      },
    ],
  });

  vi.spyOn(v3v4Api, 'listConsensusRegions').mockResolvedValue({
    regions: [
      {
        id: 'reg-1',
        tenant_id: 't-1',
        region_code: 'us-east-1',
        endpoint_url: 'https://raft-us-east.fp.internal',
        raft_term: 4,
        is_leader: true,
        fenced: false,
        fence_reason: null,
        last_heartbeat_at: '2026-12-18T00:00:00Z',
        created_at: '2026-12-18T00:00:00Z',
        updated_at: '2026-12-18T00:00:00Z',
      },
    ],
  });
}

describe('Sprint 107: Portal, Federation & Planet-Scale Mesh Console (/portal-federation)', () => {
  beforeEach(() => {
    vi.restoreAllMocks();
  });

  it('renders header, KPIs, and loads initial data across all 5 modules', async () => {
    mockInitialLists();
    render(PortalFederationPage);

    expect(screen.getByText(/Developer Portal, Federation & Planet-Scale Mesh/i)).toBeInTheDocument();

    await waitFor(() => {
      expect(screen.getByText('Prometheus Stack')).toBeInTheDocument();
    });

    expect(v3v4Api.listPortalMarketplace).toHaveBeenCalledTimes(1);
    expect(v3v4Api.listFederationDelegations).toHaveBeenCalledTimes(1);
    expect(v3v4Api.listCells).toHaveBeenCalledTimes(1);
    expect(v3v4Api.listSuperCells).toHaveBeenCalledTimes(1);
    expect(v3v4Api.listConsensusRegions).toHaveBeenCalledTimes(1);
  });

  it('shows an error alert banner when initial loading fails', async () => {
    vi.spyOn(v3v4Api, 'listPortalMarketplace').mockRejectedValue(new Error('Portal API offline'));
    vi.spyOn(v3v4Api, 'listFederationDelegations').mockResolvedValue({ delegations: [] });
    vi.spyOn(v3v4Api, 'listCells').mockResolvedValue({ cells: [] });
    vi.spyOn(v3v4Api, 'listSuperCells').mockResolvedValue({ super_cells: [] });
    vi.spyOn(v3v4Api, 'listConsensusRegions').mockResolvedValue({ regions: [] });

    render(PortalFederationPage);

    await waitFor(() => {
      expect(screen.getByRole('alert')).toHaveTextContent('Portal API offline');
    });
  });

  it('S64 Developer Portal & PWA: publishes marketplace app, saves PWA manifest, and registers push subscription', async () => {
    mockInitialLists();

    const publishSpy = vi.spyOn(v3v4Api, 'publishPortalItem').mockResolvedValue({
      item: {
        id: 'app-2',
        tenant_id: 't-1',
        slug: 'loki-logs',
        title: 'Loki Logs',
        category: 'observability',
        version: '1.2.0',
        manifest_url: 'https://apps.fp.local/loki/manifest.json',
        published: true,
        created_at: '2026-12-18T01:00:00Z',
        updated_at: '2026-12-18T01:00:00Z',
      },
    });

    const pwaSpy = vi.spyOn(v3v4Api, 'upsertPwaManifest').mockResolvedValue({
      manifest: {
        id: 'pwa-1',
        tenant_id: 't-1',
        domain: 'panel.fp.local',
        app_name: 'FusionPanel Console',
        short_name: 'FusionPanel',
        theme_color: '#0f172a',
        background_color: '#020617',
        offline_cache_enabled: true,
        service_worker_scope: '/',
        updated_at: '2026-12-18T01:00:00Z',
      },
    });

    const pushSpy = vi.spyOn(v3v4Api, 'registerPushSubscription').mockResolvedValue({
      subscription: {
        id: 'sub-1',
        tenant_id: 't-1',
        user_id: 'user-1',
        endpoint: 'https://push.fp.local/sub/1',
        p256dh_key: 'BOrKey',
        auth_secret: 'AuthSec',
        active: true,
        created_at: '2026-12-18T01:00:00Z',
      },
    });

    render(PortalFederationPage);
    await waitFor(() => expect(screen.getByText('Prometheus Stack')).toBeInTheDocument());

    await fireEvent.input(screen.getByLabelText('App Slug'), { target: { value: 'loki-logs' } });
    await fireEvent.input(screen.getByLabelText('App Title'), { target: { value: 'Loki Logs' } });
    await fireEvent.input(screen.getByLabelText('Version'), { target: { value: '1.2.0' } });
    await fireEvent.input(screen.getByLabelText('Manifest URL'), {
      target: { value: 'https://apps.fp.local/loki/manifest.json' },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Publish App' }));

    await waitFor(() => expect(publishSpy).toHaveBeenCalledTimes(1));
    expect(screen.getByText('Loki Logs')).toBeInTheDocument();

    await fireEvent.input(screen.getByLabelText('PWA Domain'), { target: { value: 'panel.fp.local' } });
    await fireEvent.input(screen.getByLabelText('App Name'), { target: { value: 'FusionPanel Console' } });
    await fireEvent.input(screen.getByLabelText('Short Name'), { target: { value: 'FusionPanel' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Save PWA Manifest' }));

    await waitFor(() => expect(pwaSpy).toHaveBeenCalledTimes(1));
    expect(screen.getByText('panel.fp.local')).toBeInTheDocument();

    await fireEvent.input(screen.getByLabelText('User ID (optional)'), { target: { value: 'user-1' } });
    await fireEvent.input(screen.getByLabelText('Push Endpoint'), {
      target: { value: 'https://push.fp.local/sub/1' },
    });
    await fireEvent.input(screen.getByLabelText('P-256DH Key'), { target: { value: 'BOrKey' } });
    await fireEvent.input(screen.getByLabelText('Auth Secret'), { target: { value: 'AuthSec' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Register Push Subscription' }));

    await waitFor(() => expect(pushSpy).toHaveBeenCalledTimes(1));
    expect(screen.getByText('https://push.fp.local/sub/1')).toBeInTheDocument();
  });

  it('S65 Multi-Org Federation: grants/revokes delegation, creates link, and issues invoice', async () => {
    mockInitialLists();

    const grantSpy = vi.spyOn(v3v4Api, 'grantFederationDelegation').mockResolvedValue({
      delegation: {
        id: 'del-2',
        parent_org_id: 'org-root',
        child_org_id: 'org-apac',
        role: 'operator',
        active: true,
        created_at: '2026-12-18T01:00:00Z',
        revoked_at: null,
      },
    });
    const revokeSpy = vi.spyOn(v3v4Api, 'revokeFederationDelegation').mockResolvedValue({
      delegation: {
        id: 'del-1',
        parent_org_id: 'org-root',
        child_org_id: 'org-eu',
        role: 'admin',
        active: false,
        created_at: '2026-12-18T00:00:00Z',
        revoked_at: '2026-12-18T01:05:00Z',
      },
    });
    const linkSpy = vi.spyOn(v3v4Api, 'createCrossOrgLink').mockResolvedValue({
      link: {
        id: 'lnk-1',
        owner_org_id: 'org-root',
        target_org_id: 'org-partner',
        resource_kind: 'website',
        resource_id: 'site-99',
        access_mode: 'read_only',
        active: true,
        created_at: '2026-12-18T01:00:00Z',
      },
    });
    const invSpy = vi.spyOn(v3v4Api, 'issueConsolidatedInvoice').mockResolvedValue({
      invoice: {
        id: 'inv-1',
        parent_org_id: 'org-root',
        billing_period: '2026-12',
        child_org_ids: ['org-eu', 'org-apac'],
        total_amount_cents: 250000,
        currency: 'USD',
        status: 'issued',
        issued_at: '2026-12-18T01:00:00Z',
      },
    });

    render(PortalFederationPage);
    await waitFor(() => expect(screen.getByText('Prometheus Stack')).toBeInTheDocument());

    await fireEvent.click(screen.getByRole('tab', { name: /Multi-Org Federation/i }));
    expect(screen.getByText('org-eu')).toBeInTheDocument();

    await fireEvent.input(screen.getByLabelText('Child Org ID'), { target: { value: 'org-apac' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Grant Delegation' }));
    await waitFor(() => expect(grantSpy).toHaveBeenCalledWith({ child_org_id: 'org-apac', role: 'operator' }));
    expect(screen.getByText('org-apac')).toBeInTheDocument();

    const revokeButtons = screen.getAllByRole('button', { name: 'Revoke' });
    await fireEvent.click(revokeButtons[revokeButtons.length - 1]);
    await waitFor(() => expect(revokeSpy).toHaveBeenCalledWith('del-1'));
    expect(screen.getByText('revoked')).toBeInTheDocument();

    await fireEvent.input(screen.getByLabelText('Target Org ID'), { target: { value: 'org-partner' } });
    await fireEvent.input(screen.getByLabelText('Resource ID'), { target: { value: 'site-99' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Create Cross-Org Link' }));
    await waitFor(() => expect(linkSpy).toHaveBeenCalledTimes(1));
    expect(screen.getByText(/website:site-99/i)).toBeInTheDocument();

    await fireEvent.input(screen.getByLabelText('Child Org IDs (comma-separated)'), {
      target: { value: 'org-eu, org-apac' },
    });
    await fireEvent.input(screen.getByLabelText('Total Amount (cents)'), { target: { value: '250000' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Issue Consolidated Invoice' }));
    await waitFor(() =>
      expect(invSpy).toHaveBeenCalledWith({
        billing_period: '2026-12',
        child_org_ids: ['org-eu', 'org-apac'],
        total_amount_cents: 250000,
        currency: 'USD',
      })
    );
    expect(screen.getByText(/250000 USD/i)).toBeInTheDocument();
  });

  it('S66 Cellular 10k-Node: registers cell, upserts directory entry, and runs 10k simulation', async () => {
    mockInitialLists();

    const cellSpy = vi.spyOn(v3v4Api, 'registerCell').mockResolvedValue({
      cell: {
        id: 'cell-2',
        tenant_id: 't-1',
        cell_name: 'cell-eu-01',
        region: 'eu-central-1',
        endpoint_url: 'https://cell-eu-01.fp.internal',
        max_node_capacity: 1000,
        active_nodes: 0,
        blast_radius_pct: 10,
        healthy: true,
        created_at: '2026-12-18T01:00:00Z',
        updated_at: '2026-12-18T01:00:00Z',
      },
    });
    const dirSpy = vi.spyOn(v3v4Api, 'upsertCellDirectoryEntry').mockResolvedValue({
      entry: {
        id: 'dir-1',
        tenant_id: 't-1',
        resource_key: 'tenant:acme/site-1',
        preferred_region: 'us-east-1',
        assigned_cell_id: 'cell-1',
        assigned_region: 'us-east-1',
        sync_epoch: 7,
        updated_at: '2026-12-18T01:00:00Z',
      },
    });
    const simSpy = vi.spyOn(v3v4Api, 'simulateCells10k').mockResolvedValue({
      simulation: {
        id: 'sim-1',
        tenant_id: 't-1',
        total_nodes: 10000,
        cell_count: 10,
        max_nodes_per_cell: 1000,
        max_blast_radius_pct: 10,
        all_cells_within_capacity: true,
        all_cells_within_blast_radius: true,
        p99_routing_latency_ms: 4.2,
        simulated_at: '2026-12-18T01:00:00Z',
      },
    });

    render(PortalFederationPage);
    await waitFor(() => expect(screen.getByText('Prometheus Stack')).toBeInTheDocument());

    await fireEvent.click(screen.getByRole('tab', { name: /Cellular 10k-Node/i }));
    expect(screen.getByText('cell-us-east-01')).toBeInTheDocument();

    await fireEvent.input(screen.getByLabelText('Cell Name'), { target: { value: 'cell-eu-01' } });
    await fireEvent.input(screen.getByLabelText('Cell Region'), { target: { value: 'eu-central-1' } });
    await fireEvent.input(screen.getByLabelText('Cell Endpoint URL'), {
      target: { value: 'https://cell-eu-01.fp.internal' },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Register Cell' }));
    await waitFor(() => expect(cellSpy).toHaveBeenCalledTimes(1));
    expect(screen.getByText('cell-eu-01')).toBeInTheDocument();

    await fireEvent.input(screen.getByLabelText('Resource Key'), { target: { value: 'tenant:acme/site-1' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Upsert Directory Entry' }));
    await waitFor(() => expect(dirSpy).toHaveBeenCalledTimes(1));
    expect(screen.getByText('tenant:acme/site-1')).toBeInTheDocument();

    await fireEvent.click(screen.getByRole('button', { name: 'Run 10k Simulation' }));
    await waitFor(() => expect(simSpy).toHaveBeenCalledTimes(1));
    expect(screen.getByText(/10000 nodes across 10 cells/i)).toBeInTheDocument();
  });

  it('S86 50k-Node Super-Cells: registers super-cell and runs 50k gossip benchmark', async () => {
    mockInitialLists();

    const scSpy = vi.spyOn(v3v4Api, 'registerSuperCell').mockResolvedValue({
      super_cell: {
        id: 'sc-2',
        tenant_id: 't-1',
        name: 'eu-supercell-01',
        continent: 'europe',
        region_cells: 12,
        node_capacity: 50000,
        site_capacity: 500000,
        gossip_fanout: 6,
        created_at: '2026-12-18T01:00:00Z',
        updated_at: '2026-12-18T01:00:00Z',
      },
    });
    const benchSpy = vi.spyOn(v3v4Api, 'runBenchmark50k').mockResolvedValue({
      benchmark: {
        id: 'b-1',
        tenant_id: 't-1',
        super_cell_count: 2,
        nodes_simulated: 50000,
        sites_simulated: 500000,
        gossip_rounds: 12,
        convergence_ms: 420,
        p99_sync_latency_ms: 85,
        converged: true,
        passed: true,
        recorded_at: '2026-12-18T01:00:00Z',
      },
    });

    render(PortalFederationPage);
    await waitFor(() => expect(screen.getByText('Prometheus Stack')).toBeInTheDocument());

    await fireEvent.click(screen.getByRole('tab', { name: /50k-Node Super-Cells/i }));
    expect(screen.getByText('na-supercell-01')).toBeInTheDocument();

    await fireEvent.input(screen.getByLabelText('Super-Cell Name'), { target: { value: 'eu-supercell-01' } });
    await fireEvent.input(screen.getByLabelText('Continent'), { target: { value: 'europe' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Register Super-Cell' }));
    await waitFor(() => expect(scSpy).toHaveBeenCalledTimes(1));
    expect(screen.getByText('eu-supercell-01')).toBeInTheDocument();

    await fireEvent.click(screen.getByRole('button', { name: 'Run 50k Benchmark' }));
    await waitFor(() => expect(benchSpy).toHaveBeenCalledTimes(1));
    expect(screen.getByText(/PASSED/i)).toBeInTheDocument();
  });

  it('S88 Active-Active Consensus: registers region peer, commits write, and fences region', async () => {
    mockInitialLists();

    const regSpy = vi.spyOn(v3v4Api, 'registerConsensusRegion').mockResolvedValue({
      region: {
        id: 'reg-2',
        tenant_id: 't-1',
        region_code: 'eu-central-1',
        endpoint_url: 'https://raft-eu.fp.internal',
        raft_term: 4,
        is_leader: false,
        fenced: false,
        fence_reason: null,
        last_heartbeat_at: '2026-12-18T01:00:00Z',
        created_at: '2026-12-18T01:00:00Z',
        updated_at: '2026-12-18T01:00:00Z',
      },
    });
    const writeSpy = vi.spyOn(v3v4Api, 'commitConsensusWrite').mockResolvedValue({
      write: {
        id: 'w-1',
        tenant_id: 't-1',
        region_id: 'reg-1',
        resource_key: 'dns:zone-1',
        payload_hash: 'sha256:abcd',
        raft_term: 4,
        quorum_acks: 3,
        quorum_required: 2,
        fenced_rejected: false,
        committed_at: '2026-12-18T01:00:00Z',
      },
    });
    const fenceSpy = vi.spyOn(v3v4Api, 'fenceConsensusRegion').mockResolvedValue({
      region: {
        id: 'reg-1',
        tenant_id: 't-1',
        region_code: 'us-east-1',
        endpoint_url: 'https://raft-us-east.fp.internal',
        raft_term: 4,
        is_leader: true,
        fenced: true,
        fence_reason: 'Split-brain isolation',
        last_heartbeat_at: '2026-12-18T00:00:00Z',
        created_at: '2026-12-18T00:00:00Z',
        updated_at: '2026-12-18T01:05:00Z',
      },
    });

    render(PortalFederationPage);
    await waitFor(() => expect(screen.getByText('Prometheus Stack')).toBeInTheDocument());

    await fireEvent.click(screen.getByRole('tab', { name: /Active-Active Consensus/i }));
    expect(screen.getByText('us-east-1')).toBeInTheDocument();

    await fireEvent.input(screen.getByLabelText('Region Code'), { target: { value: 'eu-central-1' } });
    await fireEvent.input(screen.getByLabelText('Peer Endpoint URL'), {
      target: { value: 'https://raft-eu.fp.internal' },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Register Region' }));
    await waitFor(() => expect(regSpy).toHaveBeenCalledTimes(1));
    expect(screen.getByText('eu-central-1')).toBeInTheDocument();

    await fireEvent.input(screen.getByLabelText('Write Resource Key'), { target: { value: 'dns:zone-1' } });
    await fireEvent.input(screen.getByLabelText('Payload Hash'), { target: { value: 'sha256:abcd' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Commit Write' }));
    await waitFor(() => expect(writeSpy).toHaveBeenCalledTimes(1));
    expect(screen.getByText(/dns:zone-1 \(sha256:abcd\)/i)).toBeInTheDocument();

    const fenceButtons = screen.getAllByRole('button', { name: 'Fence Region' });
    await fireEvent.click(fenceButtons[fenceButtons.length - 1]);
    await waitFor(() => expect(fenceSpy).toHaveBeenCalledWith('reg-1', { reason: 'Split-brain isolation' }));
    expect(screen.getByText(/fenced \(Split-brain isolation\)/i)).toBeInTheDocument();
  });
});

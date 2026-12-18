import { describe, it, expect, beforeEach, vi } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/svelte';
import { v3v4Api } from '$lib/api';
import FinOpsGreenPage from '../src/routes/finops-green/+page.svelte';

describe('Sprint 106: /finops-green Console (S62-S63, S79-S80, S85)', () => {
  beforeEach(() => {
    vi.restoreAllMocks();
  });

  function mockInitialLoads() {
    vi.spyOn(v3v4Api, 'listFinOpsCosts').mockResolvedValue({
      costs: [
        {
          id: 'cost-1',
          tenant_id: 't-1',
          project_name: 'core-inference',
          resource_kind: 'gpu_instance',
          resource_id: 'i-101',
          provider: 'aws',
          cost_cents: 45000,
          currency: 'USD',
          period_start: '2026-12-01T00:00:00Z',
          period_end: '2026-12-15T00:00:00Z',
          recorded_at: '2026-12-15T00:00:00Z',
        },
      ],
      total_cents: 45000,
    });
    vi.spyOn(v3v4Api, 'listRightsizing').mockResolvedValue({
      advice: [
        {
          id: 'rs-1',
          tenant_id: 't-1',
          workload_name: 'worker-pool',
          current_instance_type: 'g5.4xlarge',
          recommended_instance_type: 'g5.2xlarge',
          cpu_utilization_pct: 18,
          memory_utilization_pct: 25,
          current_monthly_cents: 100000,
          projected_monthly_cents: 55000,
          estimated_monthly_savings_cents: 45000,
          recommendation_kind: 'downsize',
          generated_at: '2026-12-15T00:00:00Z',
        },
      ],
      total_monthly_savings_cents: 45000,
    });
    vi.spyOn(v3v4Api, 'listAnomalies').mockResolvedValue({
      anomalies: [
        {
          id: 'anom-1',
          tenant_id: 't-1',
          target_id: 'node-01',
          metric_name: 'gpu_temp_c',
          baseline_mean: 60,
          baseline_stddev: 4,
          observed_value: 84,
          z_score: 6.0,
          is_anomalous: true,
          severity: 'critical',
          recorded_at: '2026-12-15T00:00:00Z',
        },
      ],
    });
    vi.spyOn(v3v4Api, 'listCarbonTelemetry').mockResolvedValue({
      telemetry: [
        {
          id: 'carb-1',
          tenant_id: 't-1',
          region: 'eu-north-1',
          gco2_per_kwh: 38,
          renewable_pct: 94,
          green_window_available_at: null,
          recorded_at: '2026-12-15T00:00:00Z',
        },
      ],
    });
    vi.spyOn(v3v4Api, 'listCapacityListings').mockResolvedValue({
      listings: [
        {
          id: 'list-1',
          tenant_id: 't-1',
          node_id: 'gpu-node-01',
          gpu_model: 'NVIDIA H100',
          total_units: 8,
          available_units: 6,
          price_cents_per_unit_hour: 290,
          region: 'us-west-2',
          status: 'active',
          created_at: '2026-12-15T00:00:00Z',
          updated_at: '2026-12-15T00:00:00Z',
        },
      ],
    });
    vi.spyOn(v3v4Api, 'listBillingInvoices').mockResolvedValue({
      invoices: [
        {
          id: 'inv-1',
          tenant_id: 't-1',
          commitment_id: null,
          metric_kind: 'inference_tokens',
          quantity: 50000,
          unit_price_cents: 1,
          gross_cents: 50000,
          applied_discount_pct: 0,
          discount_cents: 0,
          net_cents: 50000,
          commitment_drawn_cents: 0,
          payable_cents: 50000,
          rated_at: '2026-12-15T00:00:00Z',
        },
      ],
    });
  }

  it('renders KPIs, loads all 5 module datasets, and displays initial FinOps records', async () => {
    mockInitialLoads();
    render(FinOpsGreenPage);

    expect(screen.getByText('FinOps & Green Console')).toBeInTheDocument();

    await waitFor(() => {
      expect(screen.getByText('core-inference')).toBeInTheDocument();
    });

    expect(screen.getByText('worker-pool')).toBeInTheDocument();
    expect(screen.getAllByText('$450.00').length).toBeGreaterThanOrEqual(2);
    expect(screen.getByText('$500.00')).toBeInTheDocument();
  });

  it('displays an error alert when initial data loading fails', async () => {
    vi.spyOn(v3v4Api, 'listFinOpsCosts').mockRejectedValue(new Error('FinOps backend unreachable'));
    vi.spyOn(v3v4Api, 'listRightsizing').mockResolvedValue({ advice: [], total_monthly_savings_cents: 0 });
    vi.spyOn(v3v4Api, 'listAnomalies').mockResolvedValue({ anomalies: [] });
    vi.spyOn(v3v4Api, 'listCarbonTelemetry').mockResolvedValue({ telemetry: [] });
    vi.spyOn(v3v4Api, 'listCapacityListings').mockResolvedValue({ listings: [] });
    vi.spyOn(v3v4Api, 'listBillingInvoices').mockResolvedValue({ invoices: [] });

    render(FinOpsGreenPage);

    await waitFor(() => {
      expect(screen.getByRole('alert')).toHaveTextContent('FinOps backend unreachable');
    });
  });

  it('supports FinOps (S62) mutations: record cost, register spot placement, and generate rightsizing', async () => {
    mockInitialLoads();

    const recordCostSpy = vi.spyOn(v3v4Api, 'recordFinOpsCost').mockResolvedValue({
      entry: {
        id: 'cost-2',
        tenant_id: 't-1',
        project_name: 'vision-eval',
        resource_kind: 'gpu_instance',
        resource_id: 'i-202',
        provider: 'gcp',
        cost_cents: 12500,
        currency: 'USD',
        period_start: '2026-12-01T00:00:00Z',
        period_end: '2026-12-31T23:59:59Z',
        recorded_at: '2026-12-18T00:00:00Z',
      },
    });
    const spotSpy = vi.spyOn(v3v4Api, 'registerSpotPlacement').mockResolvedValue({
      placement: {
        id: 'spot-1',
        tenant_id: 't-1',
        workload_name: 'batch-render',
        primary_provider: 'aws',
        primary_region: 'us-east-1',
        on_demand_cents_per_hour: 320,
        spot_provider: 'gcp',
        spot_region: 'us-central1',
        spot_cents_per_hour: 110,
        arbitrage_savings_pct: 65.6,
        arbitrage_triggered: true,
        min_savings_pct: 25,
        created_at: '2026-12-18T00:00:00Z',
      },
    });
    const rsSpy = vi.spyOn(v3v4Api, 'generateRightsizing').mockResolvedValue({
      advice: {
        id: 'rs-2',
        tenant_id: 't-1',
        workload_name: 'api-gw',
        current_instance_type: 'g5.4xlarge',
        recommended_instance_type: 'g5.2xlarge',
        cpu_utilization_pct: 22,
        memory_utilization_pct: 35,
        current_monthly_cents: 120000,
        projected_monthly_cents: 60000,
        estimated_monthly_savings_cents: 60000,
        recommendation_kind: 'downsize',
        generated_at: '2026-12-18T00:00:00Z',
      },
    });

    render(FinOpsGreenPage);
    await waitFor(() => expect(screen.getByText('core-inference')).toBeInTheDocument());

    await fireEvent.input(screen.getByLabelText('Project Name'), { target: { value: 'vision-eval' } });
    await fireEvent.input(screen.getByLabelText('Resource ID'), { target: { value: 'i-202' } });
    await fireEvent.input(screen.getByLabelText('Provider'), { target: { value: 'gcp' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Record Cost' }));

    await waitFor(() => expect(recordCostSpy).toHaveBeenCalledTimes(1));
    expect(screen.getByText('vision-eval')).toBeInTheDocument();

    await fireEvent.input(screen.getByLabelText('Spot Workload'), { target: { value: 'batch-render' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Register Spot' }));

    await waitFor(() => expect(spotSpy).toHaveBeenCalledTimes(1));
    expect(screen.getByText('batch-render')).toBeInTheDocument();

    await fireEvent.input(screen.getByLabelText('Rightsizing Workload'), { target: { value: 'api-gw' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Generate Advice' }));

    await waitFor(() => expect(rsSpy).toHaveBeenCalledTimes(1));
    expect(screen.getByText('api-gw')).toBeInTheDocument();
  });

  it('supports AIOps (S63) mutations: anomaly detection, capacity forecast, and self-heal', async () => {
    mockInitialLoads();

    const anomalySpy = vi.spyOn(v3v4Api, 'recordAnomaly').mockResolvedValue({
      anomaly: {
        id: 'anom-2',
        tenant_id: 't-1',
        target_id: 'node-gpu-09',
        metric_name: 'gpu_temp_c',
        baseline_mean: 62,
        baseline_stddev: 4,
        observed_value: 86,
        z_score: 6.0,
        is_anomalous: true,
        severity: 'critical',
        recorded_at: '2026-12-18T00:00:00Z',
      },
    });
    const forecastSpy = vi.spyOn(v3v4Api, 'forecastCapacity').mockResolvedValue({
      forecast: {
        id: 'fc-1',
        tenant_id: 't-1',
        target_id: 'cluster-east',
        resource_kind: 'vram',
        current_utilization_pct: 74,
        growth_rate_pct_per_hour: 2.5,
        threshold_pct: 95,
        hours_to_exhaustion: 8.4,
        exhaustion_imminent: true,
        forecasted_at: '2026-12-18T00:00:00Z',
      },
    });
    const healSpy = vi.spyOn(v3v4Api, 'executeSelfHeal').mockResolvedValue({
      execution: {
        id: 'heal-1',
        tenant_id: 't-1',
        target_id: 'node-gpu-09',
        playbook: 'restart_unhealthy_worker',
        cooldown_seconds: 300,
        executed: true,
        guardrail_reason: null,
        executed_at: '2026-12-18T00:00:00Z',
      },
    });

    render(FinOpsGreenPage);
    await waitFor(() => expect(screen.getByText('core-inference')).toBeInTheDocument());

    await fireEvent.click(screen.getByRole('tab', { name: 'AIOps (S63)' }));
    expect(screen.getByText('node-01')).toBeInTheDocument();

    await fireEvent.input(screen.getByLabelText('Target ID'), { target: { value: 'node-gpu-09' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Detect' }));
    await waitFor(() => expect(anomalySpy).toHaveBeenCalledTimes(1));
    expect(screen.getByText('node-gpu-09')).toBeInTheDocument();

    await fireEvent.input(screen.getByLabelText('Forecast Target'), { target: { value: 'cluster-east' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Forecast Capacity' }));
    await waitFor(() => expect(forecastSpy).toHaveBeenCalledTimes(1));
    expect(screen.getByText('8.4h left')).toBeInTheDocument();

    await fireEvent.input(screen.getByLabelText('Heal Target ID'), { target: { value: 'node-gpu-09' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Execute Self-Heal' }));
    await waitFor(() => expect(healSpy).toHaveBeenCalledTimes(1));
    expect(screen.getByText('Executed')).toBeInTheDocument();
  });

  it('supports Carbon-Aware (S79), Capacity Market (S80), and Billing v2 (S85) mutations', async () => {
    mockInitialLoads();

    const carbonSpy = vi.spyOn(v3v4Api, 'recordCarbonTelemetry').mockResolvedValue({
      telemetry: {
        id: 'carb-2',
        tenant_id: 't-1',
        region: 'ca-central-1',
        gco2_per_kwh: 22,
        renewable_pct: 97,
        green_window_available_at: null,
        recorded_at: '2026-12-18T00:00:00Z',
      },
    });
    const scheduleSpy = vi.spyOn(v3v4Api, 'scheduleCarbonWorkload').mockResolvedValue({
      decision: {
        id: 'dec-1',
        tenant_id: 't-1',
        workload_name: 'nightly-embeddings',
        selected_region: 'ca-central-1',
        gco2_per_kwh: 22,
        renewable_pct: 97,
        deferred: false,
        scheduled_for: '2026-12-18T00:00:00Z',
        decided_at: '2026-12-18T00:00:00Z',
      },
    });
    const publishSpy = vi.spyOn(v3v4Api, 'publishCapacityListing').mockResolvedValue({
      listing: {
        id: 'list-2',
        tenant_id: 't-1',
        node_id: 'gpu-node-09',
        gpu_model: 'NVIDIA H200',
        total_units: 8,
        available_units: 8,
        price_cents_per_unit_hour: 350,
        region: 'us-east-2',
        status: 'active',
        created_at: '2026-12-18T00:00:00Z',
        updated_at: '2026-12-18T00:00:00Z',
      },
    });
    const bidSpy = vi.spyOn(v3v4Api, 'submitCapacityBid').mockResolvedValue({
      bid: {
        id: 'bid-1',
        listing_id: 'list-2',
        tenant_id: 't-1',
        requested_units: 2,
        max_price_cents_per_unit_hour: 360,
        matched_price_cents_per_unit_hour: 350,
        total_cost_cents_per_hour: 700,
        status: 'matched',
        created_at: '2026-12-18T00:00:00Z',
      },
      listing: {
        id: 'list-2',
        tenant_id: 't-1',
        node_id: 'gpu-node-09',
        gpu_model: 'NVIDIA H200',
        total_units: 8,
        available_units: 6,
        price_cents_per_unit_hour: 350,
        region: 'us-east-2',
        status: 'active',
        created_at: '2026-12-18T00:00:00Z',
        updated_at: '2026-12-18T00:00:00Z',
      },
    });
    const commitSpy = vi.spyOn(v3v4Api, 'createBillingCommitment').mockResolvedValue({
      commitment: {
        id: 'commit-1',
        tenant_id: 't-1',
        plan_name: 'enterprise-annual',
        committed_cents: 500000,
        remaining_cents: 500000,
        tier_discount_pct: 15,
        created_at: '2026-12-18T00:00:00Z',
        updated_at: '2026-12-18T00:00:00Z',
      },
    });
    const rateSpy = vi.spyOn(v3v4Api, 'rateUsage').mockResolvedValue({
      invoice: {
        id: 'inv-2',
        tenant_id: 't-1',
        commitment_id: 'commit-1',
        metric_kind: 'egress_gb',
        quantity: 1000,
        unit_price_cents: 2,
        gross_cents: 2000,
        applied_discount_pct: 15,
        discount_cents: 300,
        net_cents: 1700,
        commitment_drawn_cents: 1700,
        payable_cents: 0,
        rated_at: '2026-12-18T00:00:00Z',
      },
    });

    render(FinOpsGreenPage);
    await waitFor(() => expect(screen.getByText('core-inference')).toBeInTheDocument());

    // Carbon-Aware (S79)
    await fireEvent.click(screen.getByRole('tab', { name: 'Carbon-Aware (S79)' }));
    await fireEvent.input(screen.getByLabelText('Region'), { target: { value: 'ca-central-1' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Record Telemetry' }));
    await waitFor(() => expect(carbonSpy).toHaveBeenCalledTimes(1));
    expect(screen.getByText('ca-central-1')).toBeInTheDocument();

    await fireEvent.input(screen.getByLabelText('Carbon Workload'), { target: { value: 'nightly-embeddings' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Schedule Green Workload' }));
    await waitFor(() => expect(scheduleSpy).toHaveBeenCalledTimes(1));
    expect(screen.getByText('nightly-embeddings')).toBeInTheDocument();

    // Capacity Market (S80)
    await fireEvent.click(screen.getByRole('tab', { name: 'Capacity Market (S80)' }));
    await fireEvent.input(screen.getByLabelText('Node ID'), { target: { value: 'gpu-node-09' } });
    await fireEvent.input(screen.getByLabelText('GPU Model'), { target: { value: 'NVIDIA H200' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Publish Listing' }));
    await waitFor(() => expect(publishSpy).toHaveBeenCalledTimes(1));
    expect(screen.getByText('list-2')).toBeInTheDocument();

    await fireEvent.click(screen.getByRole('button', { name: 'Submit Bid' }));
    await waitFor(() => expect(bidSpy).toHaveBeenCalledWith('list-2', expect.any(Object)));
    expect(screen.getByText('bid-1')).toBeInTheDocument();

    // Billing v2 (S85)
    await fireEvent.click(screen.getByRole('tab', { name: 'Billing v2 (S85)' }));
    await fireEvent.input(screen.getByLabelText('Plan Name'), { target: { value: 'enterprise-annual' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Create Commitment' }));
    await waitFor(() => expect(commitSpy).toHaveBeenCalledTimes(1));
    expect(screen.getByText('enterprise-annual')).toBeInTheDocument();

    await fireEvent.change(screen.getByLabelText('Metric Kind'), { target: { value: 'egress_gb' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Rate Usage' }));
    await waitFor(() => expect(rateSpy).toHaveBeenCalledTimes(1));
    expect(screen.getByText('inv-2')).toBeInTheDocument();
  });
});

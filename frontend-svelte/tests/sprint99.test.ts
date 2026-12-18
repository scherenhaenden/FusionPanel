import { describe, it, expect, beforeEach, vi } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/svelte';
import { api, type ContainerRecord, type WebsiteRecord } from '$lib/api';
import type { WordPressInstanceRecord } from '$lib/types/wordpress';

import Sprint34Panels from '$lib/components/Sprint34Panels.svelte';
import Sprint35Panels from '$lib/components/Sprint35Panels.svelte';
import Sprint36Panels from '$lib/components/Sprint36Panels.svelte';
import Sprint37Panels from '$lib/components/Sprint37Panels.svelte';
import Sprint38Panels from '$lib/components/Sprint38Panels.svelte';
import Sprint39Panels from '$lib/components/Sprint39Panels.svelte';
import Sprint40Panels from '$lib/components/Sprint40Panels.svelte';

describe('Sprint 99: Sprint34-40 Svelte Panels Parity', () => {
  beforeEach(() => {
    vi.restoreAllMocks();
  });

  it('Sprint34Panels: manages Compose stack lifecycle, GPU passthrough/VRAM, and idle sleep/wake', async () => {
    const sampleContainers: ContainerRecord[] = [
      {
        id: 'ctr-1',
        name: 'ml-worker',
        image: 'ghcr.io/fusionpanel/ml@sha256:' + 'a'.repeat(64),
        state: 'running',
        created_at: '2026-12-10T00:00:00Z',
        updated_at: '2026-12-10T00:00:00Z',
      },
    ];

    const stack = {
      id: 'stack-1',
      tenant_id: 't-1',
      name: 'app-stack',
      compose_yaml: 'services:\n  web:\n    image: nginx:1.27\n',
      isolated_network: 'fp-net-app-stack',
      named_volumes: ['web_data', 'pg_data'],
      services: [
        { name: 'web', image: 'nginx:1.27', ports: ['8080:80'] },
        { name: 'db', image: 'postgres:16', ports: [] },
      ],
      allow_host_network: false,
      state: 'created' as const,
      created_at: '2026-12-10T00:00:00Z',
      updated_at: '2026-12-10T00:00:00Z',
    };

    const gpu = {
      id: 'gpu-1',
      device_index: 0,
      vendor: 'nvidia',
      model: 'NVIDIA L4',
      vram_mb: 24576,
      vram_used_mb: 0,
      driver_version: '550.54.14',
      healthy: true,
      created_at: '2026-12-10T00:00:00Z',
      updated_at: '2026-12-10T00:00:00Z',
    };

    const policy = {
      container_id: 'ctr-1',
      tenant_id: 't-1',
      idle_timeout_secs: 300,
      wake_timeout_ms: 500,
      enabled: true,
      sleep_state: 'running' as const,
      last_activity_at: '2026-12-10T00:00:00Z',
      wake_count: 0,
      updated_at: '2026-12-10T00:00:00Z',
    };

    vi.spyOn(api, 'listComposeStacks').mockResolvedValue([stack]);
    const createStackSpy = vi.spyOn(api, 'createComposeStack').mockResolvedValue(stack);
    const deployStackSpy = vi.spyOn(api, 'deployComposeStack').mockResolvedValue({ ...stack, state: 'running' });
    vi.spyOn(api, 'stopComposeStack').mockResolvedValue({ ...stack, state: 'stopped' });
    vi.spyOn(api, 'deleteComposeStack').mockResolvedValue(undefined);

    vi.spyOn(api, 'listHostGpus').mockResolvedValue({
      gpus: [gpu],
      summary: { gpu_count: 1, total_vram_mb: 24576, used_vram_mb: 8192, free_vram_mb: 16384 },
    });
    vi.spyOn(api, 'registerHostGpu').mockResolvedValue(gpu);
    vi.spyOn(api, 'listGpuAllocations').mockResolvedValue([
      {
        id: 'alloc-1',
        tenant_id: 't-1',
        target_id: 'ctr-1',
        target_kind: 'container',
        gpu_indices: [0],
        vram_limit_mb: 8192,
        created_at: '2026-12-10T00:00:00Z',
        updated_at: '2026-12-10T00:00:00Z',
      },
    ]);
    const attachGpuSpy = vi.spyOn(api, 'attachContainerGpuPassthrough').mockResolvedValue({
      id: 'alloc-1',
      tenant_id: 't-1',
      target_id: 'ctr-1',
      target_kind: 'container',
      gpu_indices: [0],
      vram_limit_mb: 8192,
      created_at: '2026-12-10T00:00:00Z',
      updated_at: '2026-12-10T00:00:00Z',
    });

    vi.spyOn(api, 'listSleepPolicies').mockResolvedValue([policy]);
    vi.spyOn(api, 'upsertContainerSleepPolicy').mockResolvedValue(policy);
    const checkSleepSpy = vi.spyOn(api, 'checkContainerSleep').mockResolvedValue({
      container_id: 'ctr-1',
      state: 'sleeping',
      slept: true,
      idle_timeout_secs: 300,
      checked_at: '2026-12-10T00:05:00Z',
    });
    const wakeSpy = vi.spyOn(api, 'wakeContainer').mockResolvedValue({
      container_id: 'ctr-1',
      previous_state: 'sleeping',
      state: 'running',
      woke_in_ms: 42,
      wake_count: 1,
      woken_at: '2026-12-10T00:06:00Z',
    });

    render(Sprint34Panels, { props: { containers: sampleContainers } });

    await waitFor(() => {
      expect(screen.getByText('fp-net-app-stack')).toBeInTheDocument();
      expect(screen.getByText(/8192 \/ 24576 MB VRAM used/)).toBeInTheDocument();
      expect(screen.getByText(/Timeout: 300s/)).toBeInTheDocument();
    });

    await fireEvent.click(screen.getByRole('button', { name: 'Create Compose Stack' }));
    await waitFor(() => {
      expect(createStackSpy).toHaveBeenCalledTimes(1);
    });

    await fireEvent.click(screen.getByRole('button', { name: 'Deploy' }));
    await waitFor(() => {
      expect(deployStackSpy).toHaveBeenCalledWith('stack-1');
    });

    await fireEvent.click(screen.getByRole('button', { name: 'Attach GPU' }));
    await waitFor(() => {
      expect(attachGpuSpy).toHaveBeenCalledWith('ctr-1', {
        gpu_indices: [0],
        vram_limit_mb: 8192,
      });
    });

    await fireEvent.click(screen.getByRole('button', { name: 'Check Idle' }));
    await waitFor(() => {
      expect(checkSleepSpy).toHaveBeenCalledWith('ctr-1', 300);
    });

    await fireEvent.click(screen.getByRole('button', { name: 'Wake' }));
    await waitFor(() => {
      expect(wakeSpy).toHaveBeenCalledWith('ctr-1');
      expect(screen.getByText(/Woke container in 42 ms/)).toBeInTheDocument();
    });
  });

  it('Sprint35Panels: renders fleet summary and executes auto-update isolation, staging push, URL rewrite, CVE scan, checksum repair, Redis, and hardening', async () => {
    const sampleInstance: WordPressInstanceRecord = {
      instance_id: 'wp-1',
      tenant_id: 'ten-1',
      node_id: 'node-1',
      site_id: 'site-1',
      database_id: 'db-1',
      domain: 'shop.example.test',
      title: 'Shop Site',
      admin_user: 'wpadmin',
      admin_email: 'admin@example.test',
      runtime_version: '6.6.2',
      container_image: 'php:8.2-fpm-alpine',
      container_name: 'wp-wp-1',
      host_port: 18080,
      state: 'active',
      last_restore_point_id: null,
      wp_admin_url: 'https://shop.example.test/wp-admin/',
      last_error: null,
      created_at: '2026-12-10T00:00:00Z',
      updated_at: '2026-12-10T00:00:00Z',
      operation_request_id: 'req-1',
      job_id: 'job-1',
    };

    vi.spyOn(api, 'getWordPressFleet').mockResolvedValue({
      total_sites: 1,
      active_sites: 1,
      failed_sites: 0,
      outdated_extensions_count: 1,
      isolated_extensions_count: 0,
      vulnerable_sites_count: 1,
      redis_enabled_count: 0,
      hardened_sites_count: 0,
      staging_clones_count: 1,
      sites: [
        {
          instance_id: 'wp-1',
          domain: 'shop.example.test',
          runtime_version: '6.6.2',
          state: 'active',
          plugin_count: 1,
          outdated_count: 1,
          isolated_count: 0,
          cve_risk_level: 'medium',
          cve_count: 1,
          redis_enabled: false,
          hardened: false,
          staging_count: 1,
        },
      ],
    });

    vi.spyOn(api, 'listWordPressExtensions').mockResolvedValue([
      {
        id: 'ext-1',
        tenant_id: 'ten-1',
        instance_id: 'wp-1',
        kind: 'plugin',
        slug: 'broken-addon',
        name: 'Broken Addon',
        version: '1.0.0',
        latest_version: '1.2.0',
        active: true,
        auto_update: true,
        isolated_on_failure: false,
        last_error: null,
        updated_at: '2026-12-10T00:00:00Z',
      },
    ]);

    vi.spyOn(api, 'listWordPressStagingClones').mockResolvedValue([
      {
        id: 'clone-1',
        tenant_id: 'ten-1',
        source_instance_id: 'wp-1',
        staging_domain: 'staging.shop.example.test',
        status: 'ready',
        last_push_files: false,
        last_push_db: false,
        last_push_plugins: false,
        last_pushed_at: null,
        created_at: '2026-12-10T00:00:00Z',
      },
    ]);

    vi.spyOn(api, 'listWordPressCveScans').mockResolvedValue([]);
    vi.spyOn(api, 'getWordPressConfig').mockResolvedValue({
      instance_id: 'wp-1',
      tenant_id: 'ten-1',
      redis_enabled: false,
      redis_hit_rate_pct: 0,
      redis_memory_mb: 0,
      disable_xmlrpc: false,
      disallow_file_edit: false,
      force_ssl_admin: false,
      table_prefix_randomized: false,
      table_prefix: 'wp_',
      updated_at: '2026-12-10T00:00:00Z',
    });

    vi.spyOn(api, 'runWordPressAutoUpdate').mockResolvedValue({
      run: {
        id: 'run-1',
        tenant_id: 'ten-1',
        instance_id: 'wp-1',
        status: 'rolled_back_isolated',
        updated_slugs: [],
        isolated_slugs: ['broken-addon'],
        rolled_back: true,
        health_check_status: 500,
        detail: "Fatal error detected; plugin 'broken-addon' isolated and rolled back",
        created_at: '2026-12-10T00:01:00Z',
      },
      extensions: [
        {
          id: 'ext-1',
          tenant_id: 'ten-1',
          instance_id: 'wp-1',
          kind: 'plugin',
          slug: 'broken-addon',
          name: 'Broken Addon',
          version: '1.0.0',
          latest_version: '1.2.0',
          active: false,
          auto_update: true,
          isolated_on_failure: true,
          last_error: 'HTTP 500',
          updated_at: '2026-12-10T00:01:00Z',
        },
      ],
    });

    const pushStagingSpy = vi.spyOn(api, 'pushWordPressStagingToProd').mockResolvedValue({
      id: 'clone-1',
      tenant_id: 'ten-1',
      source_instance_id: 'wp-1',
      staging_domain: 'staging.shop.example.test',
      status: 'pushed',
      last_push_files: true,
      last_push_db: false,
      last_push_plugins: true,
      last_pushed_at: '2026-12-10T00:02:00Z',
      created_at: '2026-12-10T00:00:00Z',
    });

    vi.spyOn(api, 'urlRewriteWordPressRestore').mockResolvedValue({
      rewrite: {
        id: 'rw-1',
        tenant_id: 'ten-1',
        instance_id: 'wp-1',
        old_url: 'https://shop.example.test',
        new_url: 'https://newshop.example.test',
        replaced_count: 45,
        tables_scanned: ['wp_options', 'wp_posts'],
        created_at: '2026-12-10T00:03:00Z',
      },
      instance: sampleInstance,
    });

    const cveScanSpy = vi.spyOn(api, 'runWordPressCveScan').mockResolvedValue({
      id: 'cve-1',
      tenant_id: 'ten-1',
      instance_id: 'wp-1',
      risk_level: 'high',
      findings: [
        {
          component: 'plugin',
          slug: 'broken-addon',
          installed_version: '1.0.0',
          cve_id: 'CVE-2024-1234',
          severity: 'high',
          fixed_in: '1.2.0',
          title: 'Broken Addon advisory',
        },
      ],
      scanned_at: '2026-12-10T00:04:00Z',
    });

    vi.spyOn(api, 'verifyAndRepairWordPressChecksums').mockResolvedValue({
      id: 'chk-1',
      tenant_id: 'ten-1',
      instance_id: 'wp-1',
      wp_version: '6.6.2',
      verified: true,
      mismatched_files: ['wp-includes/version.php', 'wp-login.php'],
      repaired_files: ['wp-includes/version.php', 'wp-login.php'],
      status: 'repaired',
      checked_at: '2026-12-10T00:05:00Z',
    });

    vi.spyOn(api, 'toggleWordPressRedisCache').mockResolvedValue({
      instance_id: 'wp-1',
      tenant_id: 'ten-1',
      redis_enabled: true,
      redis_hit_rate_pct: 94.2,
      redis_memory_mb: 32.5,
      disable_xmlrpc: false,
      disallow_file_edit: false,
      force_ssl_admin: false,
      table_prefix_randomized: false,
      table_prefix: 'wp_',
      updated_at: '2026-12-10T00:06:00Z',
    });

    vi.spyOn(api, 'applyWordPressHardening').mockResolvedValue({
      instance_id: 'wp-1',
      tenant_id: 'ten-1',
      redis_enabled: true,
      redis_hit_rate_pct: 94.2,
      redis_memory_mb: 32.5,
      disable_xmlrpc: true,
      disallow_file_edit: true,
      force_ssl_admin: true,
      table_prefix_randomized: true,
      table_prefix: 'fp_123456_',
      updated_at: '2026-12-10T00:07:00Z',
    });

    render(Sprint35Panels, { props: { instances: [sampleInstance] } });

    await waitFor(() => {
      expect(screen.getByTestId('wp-fleet-summary')).toBeInTheDocument();
      expect(screen.getByText('staging.shop.example.test')).toBeInTheDocument();
    });

    await fireEvent.input(screen.getByLabelText('Inject Fatal Plugin Slug'), {
      target: { value: 'broken-addon' },
    });
    await fireEvent.click(screen.getByRole('button', { name: /Run Safe Auto-Update/i }));
    await waitFor(() => {
      expect(screen.getByText('ISOLATED')).toBeInTheDocument();
    });

    await fireEvent.click(screen.getByRole('button', { name: /Selective Push to Prod/i }));
    await waitFor(() => {
      expect(pushStagingSpy).toHaveBeenCalledWith('wp-1', 'clone-1', {
        push_files: true,
        push_db: false,
        push_plugins: true,
      });
    });

    await fireEvent.input(screen.getByLabelText('New URL'), {
      target: { value: 'https://newshop.example.test' },
    });
    await fireEvent.click(screen.getByRole('button', { name: /Rewrite URLs & Restore/i }));
    await waitFor(() => {
      expect(screen.getByText(/Replaced 45 URLs/i)).toBeInTheDocument();
    });

    await fireEvent.click(screen.getByRole('button', { name: /Run WPScan CVE Check/i }));
    await waitFor(() => {
      expect(cveScanSpy).toHaveBeenCalledWith('wp-1');
    });

    await fireEvent.click(screen.getByRole('button', { name: /Verify & Repair Core Checksums/i }));
    await waitFor(() => {
      expect(screen.getByText(/Status: repaired/i)).toBeInTheDocument();
    });

    await fireEvent.click(screen.getByRole('button', { name: /Enable Redis Cache/i }));
    await waitFor(() => {
      expect(screen.getAllByText(/94.2% hit rate/i).length).toBeGreaterThan(0);
    });

    await fireEvent.click(screen.getByRole('button', { name: /Apply Hardening/i }));
    await waitFor(() => {
      expect(screen.getAllByText(/fp_123456_/i).length).toBeGreaterThan(0);
    });
  });

  it('Sprint36Panels: appends audit entry, verifies chain, saves redacted WORM/Syslog config, runs SLSA preflight & generates AGPL bundle', async () => {
    const sha = 'a'.repeat(64);
    vi.spyOn(api, 'listAuditHashChain').mockResolvedValue([]);
    vi.spyOn(api, 'getAuditExportConfig').mockResolvedValue(null);
    vi.spyOn(api, 'listReleaseProvenances').mockResolvedValue([]);
    vi.spyOn(api, 'listAgplBundles').mockResolvedValue([]);

    const appendSpy = vi.spyOn(api, 'appendAuditHashChain').mockResolvedValue({
      seq: 1,
      id: 'aud-1',
      tenant_id: 't-1',
      prev_hash: '0'.repeat(64),
      entry_hash: sha,
      actor: 'secops@example.test',
      action: 'policy.update',
      resource: 'tenant:security',
      detail: null,
      worm_exported: false,
      created_at: '2026-12-10T00:00:00Z',
    });

    vi.spyOn(api, 'verifyAuditHashChain').mockResolvedValue({
      valid: true,
      checked_count: 1,
      head_hash: sha,
      tampered_seq: null,
      reason: null,
    });

    vi.spyOn(api, 'upsertAuditExportConfig').mockResolvedValue({
      tenant_id: 't-1',
      worm_bucket: 's3://fp-audit-worm/prod',
      worm_retention_days: 365,
      syslog_endpoint: 'tls://siem.example.test:6514',
      syslog_format: 'rfc5424',
      syslog_auth_token_configured: true,
      syslog_auth_token_redacted: '***redacted***',
      enabled: true,
      updated_at: '2026-12-10T00:00:00Z',
    });

    const regProvSpy = vi.spyOn(api, 'registerReleaseProvenance').mockResolvedValue({
      id: 'prov-1',
      tenant_id: 't-1',
      version: '2.0.0',
      artifact_sha256: sha,
      slsa_level: 3,
      cosign_signature: 'MEUCIQDx9sig==',
      builder_id: 'https://github.com/slsa-framework/slsa-github-generator',
      verified: true,
      created_at: '2026-12-10T00:00:00Z',
    });

    vi.spyOn(api, 'preflightReleaseProvenance').mockResolvedValue({
      allowed: true,
      status_code: 200,
      reason: 'verified',
      version: '2.0.0',
      provenance: null,
    });

    vi.spyOn(api, 'generateAgplBundle').mockResolvedValue({
      id: 'agpl-1',
      tenant_id: 't-1',
      release_version: '1.0.0-sprint36',
      license_spdx: 'AGPL-3.0-only',
      source_tarball_url: 'https://downloads.fusionpanel.local/source/fusionpanel-source.tar.gz',
      source_tarball_sha256: sha,
      dependency_notice_count: 3,
      dependencies: [],
      offer_valid_until: '2029-12-10',
      compliant: true,
      manifest_sha256: sha,
      created_at: '2026-12-10T00:00:00Z',
    });

    render(Sprint36Panels, { props: { showSiteCsp: false } });

    await fireEvent.click(screen.getByRole('button', { name: /Append Audit Entry/i }));
    await waitFor(() => {
      expect(appendSpy).toHaveBeenCalled();
    });

    await fireEvent.click(screen.getByRole('button', { name: /Verify Hash Chain/i }));
    await waitFor(() => {
      expect(screen.getByTestId('audit-verify-result')).toHaveTextContent('VALID');
    });

    await fireEvent.input(screen.getByLabelText('Syslog Auth Token'), {
      target: { value: 'secret-token-value' },
    });
    await fireEvent.click(screen.getByRole('button', { name: /Save WORM\/Syslog Config/i }));
    await waitFor(() => {
      expect(screen.getByText('***redacted***')).toBeInTheDocument();
    });

    await fireEvent.input(screen.getByLabelText('Artifact SHA-256'), {
      target: { value: sha },
    });
    await fireEvent.click(screen.getByRole('button', { name: /Register Provenance/i }));
    await waitFor(() => {
      expect(regProvSpy).toHaveBeenCalled();
    });

    await fireEvent.input(screen.getByLabelText('Preflight SHA-256'), {
      target: { value: sha },
    });
    await fireEvent.click(screen.getByRole('button', { name: /Run Update Preflight/i }));
    await waitFor(() => {
      expect(screen.getByTestId('provenance-preflight-result')).toHaveTextContent('ALLOWED');
    });

    await fireEvent.click(screen.getByRole('button', { name: /Generate AGPL-3\.0 Bundle/i }));
    await waitFor(() => {
      expect(screen.getByText(/AGPL-3\.0-only/)).toBeInTheDocument();
    });
  });

  it('Sprint36Panels: configures per-site CSP policy and renders header + violation reports', async () => {
    vi.spyOn(api, 'getSiteCspPolicy').mockResolvedValue({ policy: null, rendered: null });
    vi.spyOn(api, 'listSiteCspReports').mockResolvedValue([
      {
        id: 'rep-1',
        tenant_id: 't-1',
        site_id: 'site-1',
        document_uri: 'https://app.example.test/',
        violated_directive: 'script-src',
        effective_directive: 'script-src',
        blocked_uri: 'https://evil.example.test/x.js',
        source_file: '',
        line_number: null,
        disposition: 'report',
        created_at: '2026-12-10T00:00:00Z',
      },
    ]);
    vi.spyOn(api, 'upsertSiteCspPolicy').mockResolvedValue({
      policy: {
        id: 'csp-1',
        tenant_id: 't-1',
        site_id: 'site-1',
        default_src: "'self'",
        script_src: "'self'",
        style_src: "'self' 'unsafe-inline'",
        img_src: "'self' data:",
        connect_src: "'self'",
        report_only: true,
        report_uri: '/v1/websites/site-1/csp/report',
        created_at: '2026-12-10T00:00:00Z',
        updated_at: '2026-12-10T00:00:00Z',
      },
      rendered: {
        site_id: 'site-1',
        header_name: 'Content-Security-Policy-Report-Only',
        header_value: "default-src 'self'; script-src 'self'",
        nginx_snippet: 'add_header Content-Security-Policy-Report-Only ...',
      },
    });

    render(Sprint36Panels, {
      props: {
        showSecurityCompliance: false,
        sites: [
          {
            id: 'site-1',
            tenant_id: 't-1',
            domain: 'app.example.test',
            kind: 'static',
            state: 'active',
            created_at: '2026-12-10T00:00:00Z',
            updated_at: '2026-12-10T00:00:00Z',
          } as unknown as WebsiteRecord,
        ],
      },
    });

    await waitFor(() => {
      expect(screen.getByText(/https:\/\/evil\.example\.test\/x\.js/)).toBeInTheDocument();
    });

    await fireEvent.click(screen.getByRole('button', { name: /Save CSP Policy/i }));
    await waitFor(() => {
      expect(screen.getByText(/Content-Security-Policy-Report-Only:/)).toBeInTheDocument();
    });
  });

  it('Sprint37Panels: runs read-only discovery, deterministic dry-run diff, import, and automated rollback on failed health probe', async () => {
    const sampleDiscovery = {
      source_type: 'sqlite_path' as const,
      source_label: 'db.sq3',
      read_only: true,
      sites: [
        {
          domain: 'shop.cloudpanel.test',
          vhost_type: 'php',
          root_directory: '/home/clp/htdocs/shop.cloudpanel.test/public',
          php_version: '8.3',
          node_port: null,
          system_user: 'shopuser',
        },
      ],
      databases: [
        {
          name: 'shop_prod',
          username: 'shop_user',
          host: 'localhost',
          engine: 'mysql',
          has_password: true,
        },
      ],
      certificates: [
        {
          domain: 'shop.cloudpanel.test',
          issuer: 'letsencrypt',
          expires_at: '2027-03-01T00:00:00Z',
          has_private_key: true,
        },
      ],
      cron_jobs: [
        {
          site_domain: 'shop.cloudpanel.test',
          user: 'shopuser',
          schedule: '*/5 * * * *',
          command: '/usr/bin/php artisan schedule:run',
          enabled: true,
        },
      ],
      warnings: [],
      redacted_secrets_count: 2,
    };

    const sampleDiff = {
      sites_to_create: [
        {
          domain: 'shop.cloudpanel.test',
          vhost_type: 'php',
          root_directory: '/home/clp/htdocs/shop.cloudpanel.test/public',
          php_version: '8.3',
          node_port: null,
          action: 'create',
        },
      ],
      databases_to_create: [
        {
          name: 'shop_prod',
          engine: 'mysql',
          username: 'shop_user',
          action: 'create',
        },
      ],
      crons_to_create: [
        {
          site_domain: 'shop.cloudpanel.test',
          user: 'shopuser',
          schedule: '*/5 * * * *',
          command: '/usr/bin/php artisan schedule:run',
          action: 'create_enabled',
        },
      ],
      tls_certs_count: 1,
      conflicts: [],
      estimated_downtime_secs: 10,
      diff_hash: 'deadbeef00112233445566778899aabbccddeeff00112233445566778899aabb',
    };

    const sampleImport = {
      import_id: 'imp-1',
      plan_id: 'plan-37',
      tenant_id: 't-1',
      source_type: 'sqlite_path' as const,
      source_label: 'db.sq3',
      sites: sampleDiscovery.sites,
      databases: sampleDiscovery.databases,
      certificates: sampleDiscovery.certificates,
      cron_jobs: sampleDiscovery.cron_jobs,
      conflicts: [],
      warnings: [],
      redacted_secrets_count: 2,
      last_diff_hash: sampleDiff.diff_hash,
      state: 'imported' as const,
      created_at: '2026-12-10T00:00:00Z',
      updated_at: '2026-12-10T00:00:00Z',
    };

    vi.spyOn(api, 'listCloudPanelImports')
      .mockResolvedValueOnce([])
      .mockResolvedValue([sampleImport]);
    vi.spyOn(api, 'discoverCloudPanelSource').mockResolvedValue(sampleDiscovery);
    vi.spyOn(api, 'dryRunCloudPanelSource').mockResolvedValue({
      discovery: sampleDiscovery,
      diff: sampleDiff,
    });
    vi.spyOn(api, 'importCloudPanelSource').mockResolvedValue({
      plan: { plan_id: 'plan-37' },
      import: sampleImport,
      diff: sampleDiff,
    });
    vi.spyOn(api, 'cutoverCloudPanelImport').mockResolvedValue({
      import: { ...sampleImport, state: 'rolled_back' },
      cutover: {
        cutover_id: 'cut-1',
        import_id: 'imp-1',
        plan_id: 'plan-37',
        tenant_id: 't-1',
        pre_sync_ok: true,
        health_ok: false,
        health_probe_url: 'https://target.internal/healthz',
        health_status_code: 502,
        dns_ttl_secs: 60,
        rolled_back: true,
        rollback_reason: 'Post-cutover health probe returned HTTP 502',
        final_state: 'rolled_back',
        steps: [
          { step: 'pre_cutover_sync', ok: true, detail: 'Synced' },
          { step: 'dns_proxy_cutover', ok: true, detail: 'Switched' },
          { step: 'post_cutover_health_probe', ok: false, detail: 'HTTP 502' },
          { step: 'automated_rollback', ok: true, detail: 'Reverted' },
        ],
        created_at: '2026-12-10T00:00:00Z',
      },
    });

    render(Sprint37Panels);

    await fireEvent.click(screen.getByRole('button', { name: 'Discover (Read-Only)' }));
    await waitFor(() => {
      expect(screen.getByText(/Read-Only: yes/)).toBeInTheDocument();
    });

    await fireEvent.click(screen.getByRole('button', { name: 'Dry-Run Diff' }));
    await waitFor(() => {
      expect(screen.getByText(/diff_hash: deadbeef00112233/)).toBeInTheDocument();
    });

    await fireEvent.click(screen.getByRole('button', { name: 'Import CloudPanel Plan' }));
    await waitFor(() => {
      expect(screen.getByText(/Imported CloudPanel plan imp-1/)).toBeInTheDocument();
    });

    await fireEvent.click(screen.getByRole('button', { name: 'Test Probe Rollback' }));
    await waitFor(() => {
      expect(
        screen.getByText(/Rollback Reason: Post-cutover health probe returned HTTP 502/),
      ).toBeInTheDocument();
    });
  });

  it('Sprint38Panels: streams & ingests network traffic, saves Prometheus federation config, and propagates OTel traceparent', async () => {
    vi.spyOn(api, 'streamNetworkTraffic').mockResolvedValue({
      samples: [
        {
          seq: 1,
          sample_id: 's-1',
          scope_kind: 'interface',
          scope_name: 'eth0',
          node_id: null,
          rx_bytes: 102400,
          tx_bytes: 51200,
          rx_kbps: 125.5,
          tx_kbps: 64.2,
          active_conns: 14,
          ts_unix: 1700000001,
          recorded_at: '2026-12-10T00:00:01Z',
        },
      ],
      next_seq: 1,
      latest_by_scope: [
        {
          seq: 1,
          sample_id: 's-1',
          scope_kind: 'interface',
          scope_name: 'eth0',
          node_id: null,
          rx_bytes: 102400,
          tx_bytes: 51200,
          rx_kbps: 125.5,
          tx_kbps: 64.2,
          active_conns: 14,
          ts_unix: 1700000001,
          recorded_at: '2026-12-10T00:00:01Z',
        },
      ],
      total_rx_kbps: 125.5,
      total_tx_kbps: 64.2,
      total_active_conns: 14,
    });

    const ingestSpy = vi.spyOn(api, 'ingestNetworkTraffic').mockResolvedValue({
      seq: 2,
      sample_id: 's-2',
      scope_kind: 'interface',
      scope_name: 'eth0',
      node_id: null,
      rx_bytes: 128000,
      tx_bytes: 65740,
      rx_kbps: 125.5,
      tx_kbps: 64.2,
      active_conns: 14,
      ts_unix: 1700000002,
      recorded_at: '2026-12-10T00:00:02Z',
    });

    vi.spyOn(api, 'getPrometheusFederationConfig').mockResolvedValue({
      enabled: false,
      scrape_token_configured: false,
      scrape_token_redacted: null,
      cluster: 'default',
      region: 'local',
      env: 'production',
      extra_labels: {},
      updated_at: '',
    });

    const promUpdateSpy = vi.spyOn(api, 'updatePrometheusFederationConfig').mockResolvedValue({
      enabled: true,
      scrape_token_configured: true,
      scrape_token_redacted: '***redacted***',
      cluster: 'eu-west-1',
      region: 'fra',
      env: 'prod',
      extra_labels: {},
      updated_at: '2026-12-10T00:00:00Z',
    });

    vi.spyOn(api, 'getOtelConfig').mockResolvedValue({
      endpoint_url: 'https://otel-collector.example.test:4318',
      protocol: 'http/protobuf',
      sample_rate: 1.0,
      enabled: false,
      service_name: 'fusionpanel-control-plane',
      headers_redacted: {},
      header_count: 0,
      updated_at: '',
    });

    const otelUpdateSpy = vi.spyOn(api, 'updateOtelConfig').mockResolvedValue({
      endpoint_url: 'https://otel-collector.example.test:4318',
      protocol: 'http/protobuf',
      sample_rate: 1.0,
      enabled: true,
      service_name: 'fusionpanel-control-plane',
      headers_redacted: { Authorization: '***redacted***' },
      header_count: 1,
      updated_at: '2026-12-10T00:00:00Z',
    });

    vi.spyOn(api, 'listOtelSpans').mockResolvedValue([]);
    const propagateSpy = vi.spyOn(api, 'propagateOtelJob').mockResolvedValue({
      job_id: 'job-1',
      incoming_traceparent: '00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01',
      propagated_traceparent: '00-4bf92f3577b34da6a3ce929d0e0e4736-1111222233334444-01',
      api_span: {
        id: 'sp-1',
        trace_id: '4bf92f3577b34da6a3ce929d0e0e4736',
        span_id: 'aaaabbbbccccdddd',
        parent_span_id: '00f067aa0ba902b7',
        traceparent: '00-4bf92f3577b34da6a3ce929d0e0e4736-aaaabbbbccccdddd-01',
        operation_name: 'api.dispatch.nginx.reload',
        service_name: 'fusionpanel-control-plane',
        kind: 'server',
        status_code: 'OK',
        duration_ms: 4,
        job_id: 'job-1',
        attributes: {},
        started_at: '2026-12-10T00:00:00Z',
      },
      agent_span: {
        id: 'sp-2',
        trace_id: '4bf92f3577b34da6a3ce929d0e0e4736',
        span_id: '1111222233334444',
        parent_span_id: 'aaaabbbbccccdddd',
        traceparent: '00-4bf92f3577b34da6a3ce929d0e0e4736-1111222233334444-01',
        operation_name: 'agent.exec.nginx.reload',
        service_name: 'fusionpanel-agent',
        kind: 'consumer',
        status_code: 'OK',
        duration_ms: 12,
        job_id: 'job-1',
        attributes: {},
        started_at: '2026-12-10T00:00:00Z',
      },
    });

    render(Sprint38Panels);

    await waitFor(() => {
      expect(screen.getByText('eth0')).toBeInTheDocument();
    });

    await fireEvent.click(screen.getByRole('button', { name: /Ingest Sample/i }));
    await waitFor(() => {
      expect(ingestSpy).toHaveBeenCalled();
    });

    await fireEvent.input(screen.getByLabelText('Prometheus Cluster'), { target: { value: 'eu-west-1' } });
    await fireEvent.input(screen.getByLabelText('Prometheus Scrape Token'), {
      target: { value: 'my-secret-token' },
    });
    await fireEvent.click(screen.getByRole('button', { name: /Save Federation Config/i }));
    await waitFor(() => {
      expect(promUpdateSpy).toHaveBeenCalledWith(
        expect.objectContaining({
          cluster: 'eu-west-1',
          scrape_token: 'my-secret-token',
        }),
      );
    });

    await fireEvent.click(screen.getByRole('button', { name: /Save OTLP Config/i }));
    await waitFor(() => {
      expect(otelUpdateSpy).toHaveBeenCalled();
    });

    await fireEvent.click(screen.getByRole('button', { name: /Propagate Trace to Job/i }));
    await waitFor(() => {
      expect(propagateSpy).toHaveBeenCalled();
    });
  });

  it('Sprint39Panels: displays SDK artifacts, verifies zero OpenAPI route drift, and runs Terraform lifecycle', async () => {
    vi.spyOn(api, 'getContractsSdks').mockResolvedValue({
      contract_version: '3.1.0',
      sdks: [
        {
          language: 'typescript',
          package_name: '@fusionpanel/sdk',
          version: '1.0.0',
          entry_point: 'sdks/typescript/src/index.ts',
          sha256: 'a'.repeat(64),
          bytes: 2048,
          endpoints_covered: 49,
        },
        {
          language: 'python',
          package_name: 'fusionpanel-sdk',
          version: '1.0.0',
          entry_point: 'sdks/python/fusionpanel_sdk/__init__.py',
          sha256: 'b'.repeat(64),
          bytes: 1800,
          endpoints_covered: 49,
        },
      ],
      terraform_schema: {
        format_version: '1.0',
        provider: { name: 'fusionpanel', source: 'fusionpanel/controlplane', version: '1.0.0' },
      },
    });
    vi.spyOn(api, 'getTerraformState').mockResolvedValue({
      resources: [],
      supported_resources: ['fusionpanel_website', 'fusionpanel_database'],
    });
    vi.spyOn(api, 'runContractDriftCheck').mockResolvedValue({
      id: 'dc-1',
      zero_drift: true,
      status: 'clean',
      contract_version: '3.1.0',
      checked_routes: 49,
      documented_routes: 49,
      missing_in_spec: [],
      extra_in_spec: [],
      spec_sha256: 'c'.repeat(64),
      checked_at: '2026-12-10T09:30:00Z',
    });
    vi.spyOn(api, 'planTerraform').mockResolvedValue({
      plan_id: 'plan-1',
      valid: true,
      format: 'hcl',
      to_add: 2,
      to_change: 0,
      to_destroy: 0,
      no_change: 0,
      summary: 'Plan: 2 to add, 0 to change, 0 to destroy (0 unchanged).',
      changes: [],
      diagnostics: [],
    });
    vi.spyOn(api, 'applyTerraform').mockResolvedValue({
      status: 'applied',
      applied_count: 2,
      created: 2,
      updated: 0,
      state_serial: 2,
      resources: [
        {
          id: 'r-1',
          tenant_id: 't-1',
          address: 'fusionpanel_website.app',
          resource_type: 'fusionpanel_website',
          resource_name: 'app',
          attributes: { domain: 'app.example.test' },
          state_serial: 2,
          status: 'active',
          created_at: '2026-12-10T09:30:00Z',
          updated_at: '2026-12-10T09:30:00Z',
        },
      ],
    });
    vi.spyOn(api, 'destroyTerraform').mockResolvedValue({
      status: 'destroyed',
      destroyed_count: 1,
      destroyed_addresses: ['fusionpanel_website.app'],
      state_serial: 3,
    });

    render(Sprint39Panels);

    await waitFor(() => {
      expect(screen.getByText('@fusionpanel/sdk')).toBeInTheDocument();
      expect(screen.getByText('fusionpanel-sdk')).toBeInTheDocument();
      expect(screen.getByText(/Active State \(0 resources\)/i)).toBeInTheDocument();
    });

    await fireEvent.click(screen.getByRole('button', { name: /Run Drift Check/i }));
    await waitFor(() => {
      expect(screen.getByText(/Zero drift verified across 49 routes/i)).toBeInTheDocument();
      expect(screen.getByText(/Status: clean/i)).toBeInTheDocument();
    });

    await fireEvent.click(screen.getByRole('button', { name: /Terraform Plan/i }));
    await waitFor(() => {
      expect(screen.getAllByText(/Plan: 2 to add, 0 to change, 0 to destroy/i).length).toBeGreaterThan(0);
    });

    await fireEvent.click(screen.getByRole('button', { name: /Terraform Apply/i }));
    await waitFor(() => {
      expect(screen.getByText(/fusionpanel_website\.app \(serial #2\)/i)).toBeInTheDocument();
    });

    await fireEvent.click(screen.getByRole('button', { name: /Terraform Destroy/i }));
    await waitFor(() => {
      expect(screen.getByText(/Destroyed 1 Terraform resource/i)).toBeInTheDocument();
      expect(screen.getByText(/Active State \(0 resources\)/i)).toBeInTheDocument();
    });
  });

  it('Sprint40Panels: runs soak benchmark, multi-region DR drill, security sweep, and signs off 1.0.0 GA', async () => {
    const baseAudit = {
      total_features: 162,
      closed_features: 162,
      closure_pct: 100,
      all_gates_100_pct: true,
      domains: [
        {
          domain: 'HOST',
          feature_count: 17,
          closed_count: 17,
          avg_c_gate: 25,
          avg_i_gate: 25,
          avg_e_gate: 25,
          avg_x_gate: 25,
          score_pct: 100,
        },
        {
          domain: 'ADM',
          feature_count: 15,
          closed_count: 15,
          avg_c_gate: 25,
          avg_i_gate: 25,
          avg_e_gate: 25,
          avg_x_gate: 25,
          score_pct: 100,
        },
      ],
      evaluated_at: '2026-12-10T10:00:00Z',
    };

    const soakRecord = {
      id: 'soak-1',
      tenant_count: 16,
      ops_total: 800,
      websites_ops: 200,
      databases_ops: 200,
      containers_ops: 200,
      telemetry_ops: 200,
      p95_ms: 4.2,
      p99_ms: 7.8,
      error_rate_pct: 0,
      slo_passed: true,
      executed_by: 'admin',
      executed_at: '2026-12-10T10:01:00Z',
    };

    const drRecord = {
      id: 'dr-1',
      source_region: 'eu-central-1',
      target_region: 'eu-west-1',
      backup_manifest_sha256: 'a'.repeat(64),
      restored_nodes: 3,
      promoted_leader_id: 'ha-leader-eu-west-1-01',
      zero_data_loss: true,
      post_dr_healthy: true,
      rto_seconds: 1.4,
      rpo_seconds: 0,
      passed: true,
      steps: [],
      executed_by: 'admin',
      executed_at: '2026-12-10T10:02:00Z',
    };

    const secRecord = {
      id: 'sec-1',
      checks: [
        {
          name: 'rbac_fail_closed',
          category: 'authorization',
          passed: true,
          detail: 'Viewer denied admin actions',
        },
      ],
      passed_count: 7,
      total_count: 7,
      all_passed: true,
      executed_by: 'admin',
      executed_at: '2026-12-10T10:03:00Z',
    };

    const signoffRecord = {
      id: 'ga-1',
      release_version: '1.0.0',
      soak_benchmark_id: 'soak-1',
      dr_drill_id: 'dr-1',
      security_sweep_id: 'sec-1',
      catalog_total_features: 162,
      catalog_closed_features: 162,
      catalog_closure_pct: 100,
      signed_off_by: 'admin',
      notes: 'Enterprise GA 1.0.0 qualification verified',
      signed_off_at: '2026-12-10T10:04:00Z',
    };

    vi.spyOn(api, 'getGaStatus')
      .mockResolvedValueOnce({
        target_release_version: '1.0.0',
        latest_soak_benchmark: null,
        latest_dr_drill: null,
        latest_security_sweep: null,
        readiness_audit: baseAudit,
        latest_signoff: null,
        ready_for_signoff: false,
        blocking_reasons: ['Soak/scale benchmark has not been run'],
      })
      .mockResolvedValueOnce({
        target_release_version: '1.0.0',
        latest_soak_benchmark: soakRecord,
        latest_dr_drill: null,
        latest_security_sweep: null,
        readiness_audit: baseAudit,
        latest_signoff: null,
        ready_for_signoff: false,
        blocking_reasons: ['Multi-region DR drill has not been run'],
      })
      .mockResolvedValueOnce({
        target_release_version: '1.0.0',
        latest_soak_benchmark: soakRecord,
        latest_dr_drill: drRecord,
        latest_security_sweep: null,
        readiness_audit: baseAudit,
        latest_signoff: null,
        ready_for_signoff: false,
        blocking_reasons: ['Security regression sweep has not been run'],
      })
      .mockResolvedValueOnce({
        target_release_version: '1.0.0',
        latest_soak_benchmark: soakRecord,
        latest_dr_drill: drRecord,
        latest_security_sweep: secRecord,
        readiness_audit: baseAudit,
        latest_signoff: null,
        ready_for_signoff: true,
        blocking_reasons: [],
      })
      .mockResolvedValueOnce({
        target_release_version: '1.0.0',
        latest_soak_benchmark: soakRecord,
        latest_dr_drill: drRecord,
        latest_security_sweep: secRecord,
        readiness_audit: baseAudit,
        latest_signoff: signoffRecord,
        ready_for_signoff: true,
        blocking_reasons: [],
      });

    vi.spyOn(api, 'runGaSoakBenchmark').mockResolvedValue(soakRecord);
    vi.spyOn(api, 'runGaDrDrill').mockResolvedValue(drRecord);
    vi.spyOn(api, 'runGaSecuritySweep').mockResolvedValue(secRecord);
    vi.spyOn(api, 'recordGaSignoff').mockResolvedValue(signoffRecord);

    render(Sprint40Panels);

    await waitFor(() => {
      expect(screen.getByText('162/162 (100%)')).toBeInTheDocument();
      expect(screen.getByRole('button', { name: /Sign Off 1\.0\.0 GA/i })).toBeDisabled();
    });

    await fireEvent.click(screen.getByRole('button', { name: /Run Soak Benchmark/i }));
    await waitFor(() => {
      expect(screen.getByText(/Soak benchmark completed: 800 ops/i)).toBeInTheDocument();
    });

    await fireEvent.click(screen.getByRole('button', { name: /Run DR Drill/i }));
    await waitFor(() => {
      expect(screen.getByText('ha-leader-eu-west-1-01')).toBeInTheDocument();
    });

    await fireEvent.click(screen.getByRole('button', { name: /Run Security Sweep/i }));
    await waitFor(() => {
      expect(screen.getByText(/7\/7 passed/i)).toBeInTheDocument();
      expect(screen.getByRole('button', { name: /Sign Off 1\.0\.0 GA/i })).toBeEnabled();
    });

    await fireEvent.click(screen.getByRole('button', { name: /Sign Off 1\.0\.0 GA/i }));
    await waitFor(() => {
      expect(screen.getByText(/Enterprise GA 1\.0\.0 signed off/i)).toBeInTheDocument();
      expect(screen.getByText('GA 1.0.0 Signed Off')).toBeInTheDocument();
    });
  });
});

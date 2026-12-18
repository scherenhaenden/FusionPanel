export interface CloudPanelSiteSpec {
  domain: string;
  vhost_type: string;
  root_directory: string;
  php_version: string | null;
  node_port: number | null;
  system_user: string;
}

export interface CloudPanelDatabaseSpec {
  name: string;
  username: string;
  host: string;
  engine: string;
  has_password: boolean;
}

export interface CloudPanelTlsCertSpec {
  domain: string;
  issuer: string;
  expires_at: string | null;
  has_private_key: boolean;
}

export interface CloudPanelCronJobSpec {
  site_domain: string | null;
  user: string;
  schedule: string;
  command: string;
  enabled: boolean;
}

export interface CloudPanelDiscoveryResult {
  source_type: 'sqlite_path' | 'json_fixture' | string;
  source_label: string;
  read_only: boolean;
  sites: CloudPanelSiteSpec[];
  databases: CloudPanelDatabaseSpec[];
  certificates: CloudPanelTlsCertSpec[];
  cron_jobs: CloudPanelCronJobSpec[];
  warnings: string[];
  redacted_secrets_count: number;
}

export interface CloudPanelDiffSite {
  domain: string;
  vhost_type: string;
  root_directory: string;
  php_version: string | null;
  node_port: number | null;
  action: string;
}

export interface CloudPanelDiffDatabase {
  name: string;
  engine: string;
  username: string;
  action: string;
}

export interface CloudPanelDiffCron {
  site_domain: string | null;
  user: string;
  schedule: string;
  command: string;
  action: string;
}

export interface CloudPanelDryRunDiff {
  sites_to_create: CloudPanelDiffSite[];
  databases_to_create: CloudPanelDiffDatabase[];
  crons_to_create: CloudPanelDiffCron[];
  tls_certs_count: number;
  conflicts: string[];
  estimated_downtime_secs: number;
  diff_hash: string;
}

export interface CloudPanelImportRecord {
  import_id: string;
  plan_id: string;
  tenant_id: string;
  source_type: string;
  source_label: string;
  sites: CloudPanelSiteSpec[];
  databases: CloudPanelDatabaseSpec[];
  certificates: CloudPanelTlsCertSpec[];
  cron_jobs: CloudPanelCronJobSpec[];
  conflicts: string[];
  warnings: string[];
  redacted_secrets_count: number;
  last_diff_hash: string | null;
  state: 'imported' | 'dry_run_ready' | 'cutover_completed' | 'rolled_back' | string;
  created_at: string;
  updated_at: string;
}

export interface CutoverStepResult {
  step: string;
  ok: boolean;
  detail: string;
}

export interface CloudPanelCutoverRecord {
  cutover_id: string;
  import_id: string;
  plan_id: string;
  tenant_id: string;
  pre_sync_ok: boolean;
  health_ok: boolean;
  health_probe_url: string | null;
  health_status_code: number | null;
  dns_ttl_secs: number;
  rolled_back: boolean;
  rollback_reason: string | null;
  final_state: 'cutover_completed' | 'rolled_back' | string;
  steps: CutoverStepResult[];
  created_at: string;
}

export interface CloudPanelSourcePayload {
  sqlite_path?: string;
  export_json?: string;
  fail_on_conflict?: boolean;
  node_id?: string;
}

export interface CloudPanelCutoverPayload {
  pre_sync_ok?: boolean;
  health_ok: boolean;
  health_probe_url?: string;
  health_status_code?: number;
  dns_ttl_secs?: number;
  rollback_reason?: string;
}

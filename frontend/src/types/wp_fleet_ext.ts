export type WpExtensionKind = 'plugin' | 'theme';

export interface WpExtensionRecord {
  id: string;
  tenant_id: string;
  instance_id: string;
  kind: WpExtensionKind;
  slug: string;
  name: string;
  version: string;
  latest_version: string;
  active: boolean;
  auto_update: boolean;
  isolated_on_failure: boolean;
  last_error: string | null;
  updated_at: string;
}

export interface WpAutoUpdateRunRecord {
  id: string;
  tenant_id: string;
  instance_id: string;
  status: string;
  updated_slugs: string[];
  isolated_slugs: string[];
  rolled_back: boolean;
  health_check_status: number;
  detail: string;
  created_at: string;
}

export interface WpStagingCloneRecord {
  id: string;
  tenant_id: string;
  source_instance_id: string;
  staging_domain: string;
  status: string;
  last_push_files: boolean;
  last_push_db: boolean;
  last_push_plugins: boolean;
  last_pushed_at: string | null;
  created_at: string;
}

export interface WpUrlRewriteRecord {
  id: string;
  tenant_id: string;
  instance_id: string;
  old_url: string;
  new_url: string;
  replaced_count: number;
  tables_scanned: string[];
  created_at: string;
}

export interface WpCveFinding {
  component: string;
  slug: string;
  installed_version: string;
  cve_id: string;
  severity: string;
  fixed_in: string;
  title: string;
}

export interface WpCveScanRecord {
  id: string;
  tenant_id: string;
  instance_id: string;
  risk_level: string;
  findings: WpCveFinding[];
  scanned_at: string;
}

export interface WpChecksumRepairRecord {
  id: string;
  tenant_id: string;
  instance_id: string;
  wp_version: string;
  verified: boolean;
  mismatched_files: string[];
  repaired_files: string[];
  status: string;
  checked_at: string;
}

export interface WpInstanceConfigRecord {
  instance_id: string;
  tenant_id: string;
  redis_enabled: boolean;
  redis_hit_rate_pct: number;
  redis_memory_mb: number;
  disable_xmlrpc: boolean;
  disallow_file_edit: boolean;
  force_ssl_admin: boolean;
  table_prefix_randomized: boolean;
  table_prefix: string;
  updated_at: string;
}

export interface WpFleetSiteSummary {
  instance_id: string;
  domain: string;
  runtime_version: string;
  state: string;
  plugin_count: number;
  outdated_count: number;
  isolated_count: number;
  cve_risk_level: string;
  cve_count: number;
  redis_enabled: boolean;
  hardened: boolean;
  staging_count: number;
}

export interface WpFleetSummary {
  total_sites: number;
  active_sites: number;
  failed_sites: number;
  outdated_extensions_count: number;
  isolated_extensions_count: number;
  vulnerable_sites_count: number;
  redis_enabled_count: number;
  hardened_sites_count: number;
  staging_clones_count: number;
  sites: WpFleetSiteSummary[];
}

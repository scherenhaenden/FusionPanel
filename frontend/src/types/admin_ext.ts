export interface ResellerRecord {
  id: string;
  tenant_id: string;
  parent_reseller_id: string | null;
  name: string;
  tier: number;
  contact_email: string;
  max_sites: number;
  max_databases: number;
  disk_gb: number;
  bandwidth_gb: number;
  used_sites: number;
  used_databases: number;
  used_disk_gb: number;
  used_bandwidth_gb: number;
  status: string;
  created_at: string;
  updated_at: string;
}

export interface CreateResellerRequest {
  parent_reseller_id?: string | null;
  name: string;
  contact_email: string;
  max_sites: number;
  max_databases: number;
  disk_gb: number;
  bandwidth_gb: number;
}

export interface ResellerQuotaCheckResponse {
  allowed: boolean;
  reasons: string[];
  remaining: {
    sites: number;
    databases: number;
    disk_gb: number;
    bandwidth_gb: number;
  };
}

export interface WhiteLabelProfile {
  id: string;
  tenant_id: string;
  reseller_id: string | null;
  brand_name: string;
  logo_url: string | null;
  primary_color: string;
  custom_domain: string | null;
  support_email: string | null;
  footer_text: string | null;
  updated_at: string;
}

export interface UpdateWhiteLabelRequest {
  reseller_id?: string | null;
  brand_name: string;
  logo_url?: string | null;
  primary_color: string;
  custom_domain?: string | null;
  support_email?: string | null;
  footer_text?: string | null;
}

export interface WebSshSessionRecord {
  id: string;
  tenant_id: string;
  target_host: string;
  target_user: string;
  jail_root: string;
  status: string;
  created_by: string;
  created_at: string;
  closed_at: string | null;
}

export interface SshCommandAuditRecord {
  id: string;
  tenant_id: string;
  session_id: string;
  command: string;
  allowed: boolean;
  exit_code: number;
  output: string;
  executed_at: string;
}

export interface SystemdServiceRecord {
  unit: string;
  tenant_id: string;
  description: string;
  active_state: string;
  sub_state: string;
  enabled: boolean;
  last_action: string | null;
  updated_at: string;
}

export interface SystemdActionAuditRecord {
  id: string;
  tenant_id: string;
  unit: string;
  action: string;
  actor: string;
  status: string;
  executed_at: string;
}

export interface OsUpdatePackageRecord {
  id: string;
  tenant_id: string;
  package_name: string;
  current_version: string;
  candidate_version: string;
  is_security: boolean;
  status: string;
  updated_at: string;
}

export interface OsUpdateJobRecord {
  id: string;
  tenant_id: string;
  mode: string;
  security_only: boolean;
  packages_targeted: number;
  status: string;
  summary: string;
  created_at: string;
}

export interface IacExportResponse {
  format: 'hcl' | 'json';
  hcl: string;
  json_manifest: Record<string, unknown>;
  resource_counts: {
    websites: number;
    databases: number;
    dns_zones: number;
    resellers: number;
  };
}

export interface IacPlanResponse {
  valid: boolean;
  dry_run: boolean;
  format: string;
  to_add: number;
  to_change: number;
  to_destroy: number;
  summary: string;
  diagnostics: string[];
}

export interface CarePlanRecord {
  id: string;
  tenant_id: string;
  name: string;
  tier: string;
  sla_uptime_pct: number;
  backup_frequency: string;
  security_scan_cadence: string;
  monthly_hours: number;
  client_name: string;
  reseller_id: string | null;
  status: string;
  created_at: string;
}

export interface CreateCarePlanRequest {
  name: string;
  tier: 'essential' | 'growth' | 'enterprise';
  sla_uptime_pct: number;
  backup_frequency: string;
  security_scan_cadence: string;
  monthly_hours: number;
  client_name: string;
  reseller_id?: string | null;
}

export interface MonthlyClientReportRecord {
  id: string;
  tenant_id: string;
  care_plan_id: string | null;
  client_name: string;
  period_month: string;
  uptime_pct: number;
  backups_completed: number;
  security_scans_run: number;
  incidents_resolved: number;
  sites_count: number;
  databases_count: number;
  dns_zones_count: number;
  summary: string;
  created_at: string;
}

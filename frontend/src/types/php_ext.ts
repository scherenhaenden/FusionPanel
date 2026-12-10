export interface PhpVersionInfo {
  version: string;
  status: string;
  enabled_extensions: string[];
  available_extensions: string[];
}

export interface PhpFpmPoolSpec {
  php_version: string;
  pm_mode: 'dynamic' | 'static' | 'ondemand';
  pm_max_children: number;
  pm_start_servers: number;
  pm_min_spare_servers: number;
  pm_max_spare_servers: number;
  memory_limit_mb: number;
  max_execution_time_secs: number;
  upload_max_filesize_mb: number;
  ini_overrides?: Record<string, string>;
}

export interface PhpFpmPoolRecord extends PhpFpmPoolSpec {
  id: string;
  tenant_id: string;
  site_id: string;
  socket_path: string;
  pool_user: string;
  pool_group: string;
  ini_overrides: Record<string, string>;
  state: string;
  created_at: string;
  updated_at: string;
}

export interface PhpFpmRenderedConfig {
  site_id: string;
  php_version: string;
  socket_path: string;
  fpm_pool_conf: string;
  nginx_fastcgi_snippet: string;
}

export interface PhpPoolResponse {
  pool: PhpFpmPoolRecord | null;
  rendered: PhpFpmRenderedConfig | null;
}

export interface FpmSlowLogEntry {
  id: string;
  timestamp: string;
  duration_ms: number;
  script_filename: string;
  trace: string[];
}

export interface FpmProfilerSnapshot {
  site_id: string;
  php_version: string;
  pool_name: string;
  pm_mode: string;
  active_processes: number;
  idle_processes: number;
  total_processes: number;
  max_children: number;
  max_children_reached: number;
  slow_requests: number;
  memory_per_worker_mb: number;
  slow_log_entries: FpmSlowLogEntry[];
}

export interface PhpMyAdminSessionRecord {
  id: string;
  tenant_id: string;
  database_id: string;
  database_name: string;
  allowed_cidr: string;
  ttl_minutes: number;
  token_hint: string;
  launch_token_redacted: boolean;
  status: 'active' | 'consumed' | 'expired' | 'revoked' | string;
  expires_at: string;
  created_at: string;
  revoked_at: string | null;
  consumed_at: string | null;
}

export interface PhpMyAdminAuditEntry {
  id: string;
  tenant_id: string;
  session_id: string;
  database_id: string;
  action: string;
  source_ip: string | null;
  detail: string;
  created_at: string;
}

export interface CreatePhpMyAdminSessionResponse {
  session: PhpMyAdminSessionRecord;
  launch_token: string;
}

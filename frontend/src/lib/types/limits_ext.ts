export type DiskQuotaDriver = 'xfs_quota' | 'quota' | 'loop';
export type BandwidthDriver = 'nginx_limit_rate' | 'tc_htb';

export interface DiskQuotaSpec {
  soft_mb: number;
  hard_mb: number;
  inodes_limit: number;
  driver: DiskQuotaDriver;
  grace_period_days?: number;
  mount_point?: string;
  used_mb?: number;
  used_inodes?: number;
}

export interface DiskQuotaRecord {
  id: string;
  tenant_id: string;
  site_id: string;
  soft_mb: number;
  hard_mb: number;
  inodes_limit: number;
  used_mb: number;
  used_inodes: number;
  driver: DiskQuotaDriver | string;
  grace_period_days: number;
  mount_point: string;
  state: 'active' | 'soft_exceeded' | 'hard_exceeded' | string;
  created_at: string;
  updated_at: string;
}

export interface DiskQuotaRenderedConfig {
  site_id: string;
  driver: string;
  command_snippet: string;
}

export interface DiskQuotaResponse {
  quota: DiskQuotaRecord | null;
  rendered: DiskQuotaRenderedConfig | null;
}

export interface DiskWriteCheckResult {
  allowed: boolean;
  errno: string | null;
  soft_exceeded: boolean;
  hard_exceeded: boolean;
  projected_mb: number;
  remaining_mb: number;
  quota: DiskQuotaRecord;
}

export interface BandwidthLimitSpec {
  rate_limit_kbps: number;
  burst_kb: number;
  monthly_cap_gb: number;
  driver: BandwidthDriver;
  enforce_cap?: boolean;
  used_monthly_gb?: number;
}

export interface BandwidthLimitRecord {
  id: string;
  tenant_id: string;
  site_id: string;
  rate_limit_kbps: number;
  burst_kb: number;
  monthly_cap_gb: number;
  used_monthly_gb: number;
  driver: BandwidthDriver | string;
  enforce_cap: boolean;
  state: 'active' | 'throttled' | 'cap_exceeded' | string;
  created_at: string;
  updated_at: string;
}

export interface BandwidthRenderedConfig {
  site_id: string;
  driver: string;
  nginx_snippet: string;
  tc_htb_script: string;
}

export interface BandwidthLimitResponse {
  limit: BandwidthLimitRecord | null;
  rendered: BandwidthRenderedConfig | null;
}

export interface BandwidthCheckResult {
  allowed: boolean;
  cap_exceeded: boolean;
  action: 'allow' | 'throttle' | 'block' | string;
  projected_gb: number;
  remaining_gb: number;
  limit: BandwidthLimitRecord;
  rendered: BandwidthRenderedConfig;
}

export interface EdgeOptimizationSpec {
  webp_enabled: boolean;
  avif_enabled: boolean;
  brotli_enabled: boolean;
  quality: number;
  max_width_px: number;
}

export interface EdgeOptimizationRecord extends EdgeOptimizationSpec {
  id: string;
  tenant_id: string;
  site_id: string;
  state: string;
  created_at: string;
  updated_at: string;
}

export interface EdgeOptimizationRenderedConfig {
  site_id: string;
  nginx_snippet: string;
}

export interface EdgeOptimizationResponse {
  policy: EdgeOptimizationRecord | null;
  rendered: EdgeOptimizationRenderedConfig | null;
}

export interface EdgeOptimizationPreviewResult {
  site_id: string;
  negotiated_format: 'avif' | 'webp' | 'original' | string;
  content_type: string;
  content_encoding: 'br' | 'identity' | string;
  vary: string;
  quality: number;
  max_width_px: number;
  estimated_savings_pct: number;
  accept_header: string;
  accept_encoding_header: string;
}

export interface TenantIsolationSpec {
  unix_user: string;
  unix_group: string;
  systemd_slice: string;
  apparmor_profile: string;
  chroot_jail: string;
  no_new_privileges?: boolean;
  private_tmp?: boolean;
  cpu_quota_pct?: number;
  memory_max_mb?: number;
  tasks_max?: number;
}

export interface TenantIsolationRecord extends Required<TenantIsolationSpec> {
  id: string;
  tenant_id: string;
  state: string;
  created_at: string;
  updated_at: string;
}

export interface IsolationRenderedConfig {
  tenant_id: string;
  systemd_slice_unit: string;
  apparmor_profile_text: string;
}

export interface TenantIsolationResponse {
  profile: TenantIsolationRecord | null;
  rendered: IsolationRenderedConfig | null;
}

export interface IsolationAccessVerifyResult {
  allowed: boolean;
  decision: 'allow' | 'deny' | string;
  reason: string;
  unix_user: string;
  apparmor_profile: string;
  chroot_jail: string;
  target_path: string;
}

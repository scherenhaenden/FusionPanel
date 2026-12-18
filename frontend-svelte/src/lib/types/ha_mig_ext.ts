export type SourcePanelKind = 'hestiacp' | 'cpanel' | 'plesk';
export type MigrationTransportMode = 'ssh_pull' | 'exporter_bundle' | 'same_server';

export interface ImportedDomainSpec {
  domain: string;
  docroot: string;
}

export interface ImportedDnsRecord {
  record_type: string;
  name: string;
  value: string;
  ttl: number;
}

export interface RedactedTransportConfig {
  mode: MigrationTransportMode | string;
  source_host: string | null;
  source_port: number | null;
  ssh_username: string | null;
  has_ssh_key: boolean;
  has_ssh_password: boolean;
  exporter_url: string | null;
  has_exporter_token: boolean;
  local_source_path: string | null;
}

export interface MigrationMailDnsMapping {
  dkim_selector: string | null;
  dkim_public_key: string | null;
  preserve_passwords: boolean;
  mapped_mailboxes: string[];
  mapped_dns_records: ImportedDnsRecord[];
}

export interface MigrationManifestRecord {
  plan_id: string;
  tenant_id: string;
  source_panel: SourcePanelKind | string;
  domains: ImportedDomainSpec[];
  databases: string[];
  mail_accounts: string[];
  dns_records: ImportedDnsRecord[];
  conflicts: string[];
  warnings: string[];
  transport: RedactedTransportConfig;
  mail_dns_mapping: MigrationMailDnsMapping;
  cutover_state: string;
  ttl_lowered: boolean;
  previous_ttl_secs: number | null;
  target_ttl_secs: number | null;
  presync_count: number;
  last_presync_at: string | null;
  maintenance_window_start: string | null;
  maintenance_window_end: string | null;
  restore_point_id: string | null;
  cutover_completed_at: string | null;
  rolled_back_at: string | null;
  created_at: string;
  updated_at: string;
}

export interface PreflightCheckItem {
  name: string;
  ok: boolean;
  detail: string;
}

export interface DryRunDiffItem {
  kind: string;
  target: string;
  action: string;
  detail: string;
}

export interface MigrationPreflightResponse {
  ok: boolean;
  mode: string;
  checks: PreflightCheckItem[];
  dry_run_diff: DryRunDiffItem[];
  manifest: MigrationManifestRecord;
}

export interface HaPeerRecord {
  peer_id: string;
  name: string;
  endpoint: string;
  role: 'leader' | 'follower' | string;
  priority: number;
  healthy: boolean;
  fenced: boolean;
  last_heartbeat: string;
  created_at: string;
  updated_at: string;
}

export interface HaFailoverEventRecord {
  event_id: string;
  previous_leader_id: string | null;
  new_leader_id: string;
  rehearsal: boolean;
  fenced_previous: boolean;
  quorum_healthy_count: number;
  quorum_total_count: number;
  reason: string;
  created_at: string;
}

export interface HaQuorumSummary {
  total_peers: number;
  healthy_peers: number;
  quorum_needed: number;
  quorum_met: boolean;
  leader_peer_id: string | null;
}

export interface HaClusterStateResponse {
  peers: HaPeerRecord[];
  events: HaFailoverEventRecord[];
  quorum: HaQuorumSummary;
}

export interface ContainerAutoscalePolicy {
  container_id: string;
  tenant_id: string;
  min_replicas: number;
  max_replicas: number;
  current_replicas: number;
  target_cpu_pct: number;
  target_mem_pct: number;
  cooldown_secs: number;
  enabled: boolean;
  last_scaled_at: string | null;
  updated_at: string;
}

export interface ContainerAutoscaleEvent {
  event_id: string;
  container_id: string;
  tenant_id: string;
  previous_replicas: number;
  desired_replicas: number;
  cpu_pct: number;
  mem_pct: number;
  action: string;
  reason: string;
  created_at: string;
}

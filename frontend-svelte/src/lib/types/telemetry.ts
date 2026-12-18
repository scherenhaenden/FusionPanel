export interface MetricHistoryPoint {
  bucket_start: number;
  cpu_usage_percent: number;
  memory_used_kb: number;
  memory_available_kb: number;
  disk_io_ops: number;
  samples: number;
}

export type ResourceScopeKind = 'site' | 'container';

export interface ResourceSampleRecord {
  scope_kind: ResourceScopeKind | string;
  scope_id: string;
  cpu_millicores: number;
  memory_bytes: number;
  net_rx_bytes: number;
  net_tx_bytes: number;
  recorded_at: string;
}

export type NetworkCheckKind = 'tcp' | 'ping';

export interface NetworkCheckRecord {
  id: string;
  tenant_id: string;
  name: string;
  kind: NetworkCheckKind | string;
  host: string;
  port: number | null;
  interval_seconds: number;
  timeout_millis: number;
  failure_threshold: number;
  enabled: boolean;
  status: 'unknown' | 'up' | 'down' | string;
  consecutive_failures: number;
  last_checked_at: string | null;
  last_latency_ms: number | null;
  last_error_code: string | null;
  recovery_container_id: string | null;
  recovery_cooldown_secs: number;
  last_recovery_at: string | null;
  show_on_status_page: boolean;
  created_at: string;
}

export interface CreateNetworkCheckRequest {
  name: string;
  kind: NetworkCheckKind;
  host: string;
  port?: number;
  interval_seconds?: number;
  timeout_millis?: number;
  failure_threshold?: number;
  recovery_container_id?: string;
  recovery_cooldown_secs?: number;
  show_on_status_page?: boolean;
}

export interface RunNetworkCheckResponse {
  check: NetworkCheckRecord | null;
  success: boolean;
  latency_ms: number | null;
  recovery_triggered: boolean;
}

export interface TelemetryIncidentRecord {
  id: string;
  tenant_id: string;
  check_id: string;
  check_name: string;
  state: 'open' | 'resolved' | string;
  started_at: string;
  resolved_at: string | null;
  last_error_code: string | null;
}

export type ConnectorKind = 'slack' | 'pagerduty' | 'webhook';

export interface NotificationConnectorRecord {
  id: string;
  tenant_id: string;
  kind: ConnectorKind | string;
  name: string;
  url: string;
  has_secret: boolean;
  enabled: boolean;
  created_at: string;
}

export interface CreateConnectorRequest {
  kind: ConnectorKind;
  name: string;
  url: string;
  secret?: string;
}

export interface ConnectorDeliveryRecord {
  connector_id: string;
  incident_id: string;
  event: string;
  status: string;
  http_status: number | null;
  error_code: string | null;
  created_at: string;
}

export interface DiagnosticsBundleResponse {
  generated_at: string;
  tenant_id: string;
  summary: {
    websites_count: number;
    containers_count: number;
    checks_count: number;
    open_incidents: number;
  };
  checks: NetworkCheckRecord[];
  recent_incidents: TelemetryIncidentRecord[];
}

export interface StatusPageConfigRecord {
  tenant_id: string;
  slug: string;
  title: string;
  enabled: boolean;
  updated_at: string;
}

export interface UpdateStatusPageRequest {
  slug: string;
  title: string;
  enabled: boolean;
}

export interface PublicStatusComponent {
  name: string;
  status: string;
  last_checked_at: string | null;
}

export interface PublicStatusIncident {
  component: string;
  state: string;
  started_at: string;
  resolved_at: string | null;
}

export interface PublicStatusPageResponse {
  title: string;
  overall: 'operational' | 'major_outage' | 'unknown' | string;
  components: PublicStatusComponent[];
  incidents: PublicStatusIncident[];
}

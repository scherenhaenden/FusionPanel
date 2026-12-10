export type NetworkTrafficScopeKind = 'interface' | 'vhost';

export interface NetworkTrafficSample {
  seq: number;
  sample_id: string;
  scope_kind: NetworkTrafficScopeKind;
  scope_name: string;
  node_id: string | null;
  rx_bytes: number;
  tx_bytes: number;
  rx_kbps: number;
  tx_kbps: number;
  active_conns: number;
  ts_unix: number;
  recorded_at: string;
}

export interface NetworkTrafficStreamResponse {
  samples: NetworkTrafficSample[];
  next_seq: number;
  latest_by_scope: NetworkTrafficSample[];
  total_rx_kbps: number;
  total_tx_kbps: number;
  total_active_conns: number;
}

export interface PrometheusFederationConfig {
  enabled: boolean;
  scrape_token_configured: boolean;
  scrape_token_redacted: string | null;
  cluster: string;
  region: string;
  env: string;
  extra_labels: Record<string, string>;
  updated_at: string;
}

export type OtelProtocol = 'http/protobuf' | 'grpc' | 'http/json';

export interface OtelExportConfig {
  endpoint_url: string;
  protocol: OtelProtocol;
  sample_rate: number;
  enabled: boolean;
  service_name: string;
  headers_redacted: Record<string, string>;
  header_count: number;
  updated_at: string;
}

export interface OtelSpanRecord {
  id: string;
  trace_id: string;
  span_id: string;
  parent_span_id: string | null;
  traceparent: string;
  operation_name: string;
  service_name: string;
  kind: string;
  status_code: string;
  duration_ms: number;
  job_id: string | null;
  attributes: Record<string, string>;
  started_at: string;
}

export interface PropagateOtelJobResponse {
  job_id: string;
  incoming_traceparent: string | null;
  propagated_traceparent: string;
  api_span: OtelSpanRecord;
  agent_span: OtelSpanRecord;
}

export interface AuditHashChainEntry {
  seq: number;
  id: string;
  tenant_id: string;
  prev_hash: string;
  entry_hash: string;
  actor: string;
  action: string;
  resource: string;
  detail?: string | null;
  worm_exported: boolean;
  created_at: string;
}

export interface AuditChainVerifyResult {
  valid: boolean;
  checked_count: number;
  head_hash?: string | null;
  tampered_seq?: number | null;
  reason?: string | null;
}

export interface AuditExportConfigView {
  tenant_id: string;
  worm_bucket: string;
  worm_retention_days: number;
  syslog_endpoint: string;
  syslog_format: 'rfc5424' | 'cef' | 'json' | string;
  syslog_auth_token_configured: boolean;
  syslog_auth_token_redacted: string;
  enabled: boolean;
  updated_at: string;
}

export interface AuditExportBatchResult {
  exported_count: number;
  worm_bucket: string;
  syslog_endpoint: string;
  syslog_auth_token_redacted: string;
  entries: AuditHashChainEntry[];
}

export interface SiteCspPolicyRecord {
  id: string;
  tenant_id: string;
  site_id: string;
  default_src: string;
  script_src: string;
  style_src: string;
  img_src: string;
  connect_src: string;
  report_only: boolean;
  report_uri: string;
  created_at: string;
  updated_at: string;
}

export interface SiteCspRenderedConfig {
  site_id: string;
  header_name: string;
  header_value: string;
  nginx_snippet: string;
}

export interface SiteCspPolicyResponse {
  policy: SiteCspPolicyRecord | null;
  rendered: SiteCspRenderedConfig | null;
}

export interface SiteCspReportRecord {
  id: string;
  tenant_id: string;
  site_id: string;
  document_uri: string;
  violated_directive: string;
  effective_directive: string;
  blocked_uri: string;
  source_file: string;
  line_number?: number | null;
  disposition: string;
  created_at: string;
}

export interface ReleaseProvenanceRecord {
  id: string;
  tenant_id: string;
  version: string;
  artifact_sha256: string;
  slsa_level: number;
  cosign_signature: string;
  builder_id: string;
  verified: boolean;
  created_at: string;
}

export interface ProvenancePreflightOutcome {
  allowed: boolean;
  status_code: number;
  reason: string;
  version: string;
  provenance?: ReleaseProvenanceRecord | null;
}

export interface AgplDependencyNotice {
  name: string;
  version: string;
  license: string;
}

export interface AgplComplianceBundleRecord {
  id: string;
  tenant_id: string;
  release_version: string;
  license_spdx: string;
  source_tarball_url: string;
  source_tarball_sha256: string;
  dependency_notice_count: number;
  dependencies: AgplDependencyNotice[];
  offer_valid_until: string;
  compliant: boolean;
  manifest_sha256: string;
  created_at: string;
}

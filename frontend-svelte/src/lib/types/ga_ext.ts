export interface GaSoakBenchmarkRecord {
  id: string;
  tenant_count: number;
  ops_total: number;
  websites_ops: number;
  databases_ops: number;
  containers_ops: number;
  telemetry_ops: number;
  p95_ms: number;
  p99_ms: number;
  error_rate_pct: number;
  slo_passed: boolean;
  executed_by: string;
  executed_at: string;
}

export interface DrDrillStep {
  step: string;
  status: string;
  detail: string;
}

export interface GaDrDrillRecord {
  id: string;
  source_region: string;
  target_region: string;
  backup_manifest_sha256: string;
  restored_nodes: number;
  promoted_leader_id: string;
  zero_data_loss: boolean;
  post_dr_healthy: boolean;
  rto_seconds: number;
  rpo_seconds: number;
  passed: boolean;
  steps: DrDrillStep[];
  executed_by: string;
  executed_at: string;
}

export interface SecuritySweepCheck {
  name: string;
  category: string;
  passed: boolean;
  detail: string;
}

export interface GaSecuritySweepRecord {
  id: string;
  checks: SecuritySweepCheck[];
  passed_count: number;
  total_count: number;
  all_passed: boolean;
  executed_by: string;
  executed_at: string;
}

export interface GaDomainClosureSummary {
  domain: string;
  feature_count: number;
  closed_count: number;
  avg_c_gate: number;
  avg_i_gate: number;
  avg_e_gate: number;
  avg_x_gate: number;
  score_pct: number;
}

export interface GaReadinessAuditRecord {
  total_features: number;
  closed_features: number;
  closure_pct: number;
  all_gates_100_pct: boolean;
  domains: GaDomainClosureSummary[];
  evaluated_at: string;
}

export interface GaSignoffRecord {
  id: string;
  release_version: string;
  soak_benchmark_id: string;
  dr_drill_id: string;
  security_sweep_id: string;
  catalog_total_features: number;
  catalog_closed_features: number;
  catalog_closure_pct: number;
  signed_off_by: string;
  notes: string;
  signed_off_at: string;
}

export interface GaStatusSummary {
  target_release_version: string;
  latest_soak_benchmark: GaSoakBenchmarkRecord | null;
  latest_dr_drill: GaDrDrillRecord | null;
  latest_security_sweep: GaSecuritySweepRecord | null;
  readiness_audit: GaReadinessAuditRecord;
  latest_signoff: GaSignoffRecord | null;
  ready_for_signoff: boolean;
  blocking_reasons: string[];
}

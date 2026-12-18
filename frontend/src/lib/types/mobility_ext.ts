export interface NodeCapacityProfile {
  node_id: string;
  cpu_cores: number;
  cpu_used_pct: number;
  ram_total_mb: number;
  ram_used_mb: number;
  disk_total_gb: number;
  disk_used_gb: number;
  site_count: number;
  region: string;
  updated_at: string;
}

export interface PlacementWeights {
  cpu_weight: number;
  ram_weight: number;
  disk_weight: number;
  site_count_weight: number;
}

export interface PlacementScoreBreakdown {
  cpu_free_pct: number;
  ram_free_pct: number;
  disk_free_pct: number;
  site_density_score: number;
  weighted_score: number;
  explanation: string;
}

export interface PlacementCandidate {
  node_id: string;
  node_name: string;
  eligible: boolean;
  revoked: boolean;
  scope: string;
  profile: NodeCapacityProfile;
  score: number;
  rank: number;
  recommended: boolean;
  breakdown: PlacementScoreBreakdown;
}

export interface PlacementRecommendResponse {
  recommended_node_id: string | null;
  weights: PlacementWeights;
  candidates: PlacementCandidate[];
}

export interface WorkloadPlacementRecord {
  placement_id: string;
  tenant_id: string;
  site_id: string;
  domain: string;
  database_id: string | null;
  database_name: string | null;
  database_engine: string | null;
  node_id: string;
  unix_user: string;
  env_binding_redacted: string;
  tls_issued: boolean;
  created_at: string;
  updated_at: string;
}

export interface TransferStageStep {
  step: string;
  status: 'completed' | 'failed' | 'rolled_back' | string;
  detail: string;
  checksum: string | null;
}

export interface WorkloadTransferRecord {
  transfer_id: string;
  tenant_id: string;
  site_id: string;
  domain: string;
  database_id: string | null;
  database_name: string | null;
  source_node_id: string;
  target_node_id: string;
  mode: 'move' | 'copy' | string;
  state: string;
  staged_steps: TransferStageStep[];
  source_checksum: string;
  target_checksum: string;
  checksum_verified: boolean;
  atomic_cutover_completed: boolean;
  target_site_id: string | null;
  target_database_id: string | null;
  transaction_id: string | null;
  created_at: string;
  completed_at: string | null;
}

export interface TxStepRecord {
  step_name: string;
  resource_ref: string;
  status: string;
  detail: string;
}

export interface CompensationTraceEntry {
  order: number;
  step_name: string;
  compensation_action: string;
  resource_ref: string;
  status: string;
  detail: string;
}

export interface ProvisioningTransactionRecord {
  transaction_id: string;
  tenant_id: string;
  operation_kind: string;
  node_id: string;
  domain: string;
  status: 'committed' | 'rolled_back' | 'failed' | string;
  executed_steps: TxStepRecord[];
  compensation_trace: CompensationTraceEntry[];
  failed_step: string | null;
  failure_reason: string | null;
  created_at: string;
  updated_at: string;
}

export interface AtomicProvisionResponse {
  rolled_back: boolean;
  site?: { id: string; domain: string; state: string } | null;
  database?: { id: string; name: string; engine: string; state: string } | null;
  database_user?: { id: string; username: string; state: string } | null;
  placement?: WorkloadPlacementRecord | null;
  env_binding?: string | null;
  transaction: ProvisioningTransactionRecord;
  error?: { code: string; message: string };
}

export interface WorkloadTransferResponse {
  rolled_back: boolean;
  transfer: WorkloadTransferRecord;
  transaction: ProvisioningTransactionRecord;
  error?: { code: string; message: string };
}

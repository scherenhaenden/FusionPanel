export type DeploymentProjectState =
  | 'idle'
  | 'promoting'
  | 'rolling_back'
  | 'ready'
  | 'failed'
  | 'uncertain';

export type DeploymentRevisionState =
  | 'queued'
  | 'staging'
  | 'active'
  | 'retained'
  | 'failed'
  | 'rolled_back'
  | 'uncertain';

export interface DeploymentProjectRecord {
  id: string;
  tenant_id: string;
  node_id: string;
  name: string;
  site_id?: string | null;
  domain?: string | null;
  container_port: number;
  health_path: string;
  active_revision_id?: string | null;
  active_revision_number?: number | null;
  active_host_port?: number | null;
  previous_revision_id?: string | null;
  previous_revision_number?: number | null;
  state: DeploymentProjectState;
  pending_job_id?: string | null;
  last_error?: string | null;
  created_at: string;
  updated_at: string;
}

export interface DeploymentRevisionRecord {
  id: string;
  project_id: string;
  tenant_id: string;
  revision_number: number;
  image_digest: string;
  source_ref?: string | null;
  source_commit?: string | null;
  env: Record<string, string>;
  cpu_millicores: number;
  memory_bytes: number;
  host_port?: number | null;
  container_name: string;
  state: DeploymentRevisionState;
  job_id?: string | null;
  error_text?: string | null;
  created_at: string;
  promoted_at?: string | null;
}

export interface CreateDeploymentProjectRequest {
  name: string;
  node_id?: string;
  site_id?: string;
  domain?: string;
  container_port: number;
  health_path?: string;
}

export interface PromoteDeploymentRequest {
  image_digest: string;
  source_ref?: string;
  source_commit?: string;
  env?: Record<string, string>;
}

export interface DeploymentOperationResponse {
  project: DeploymentProjectRecord;
  revision: DeploymentRevisionRecord;
  job_id: string;
  replayed: boolean;
}

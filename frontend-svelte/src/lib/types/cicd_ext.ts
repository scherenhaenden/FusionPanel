export type CicdBuildSystem = 'nixpacks' | 'buildpacks' | 'podman-dockerfile';
export type CicdBuildLanguage = 'nodejs' | 'python' | 'rust' | 'go' | 'static';
export type CicdGitProvider = 'github' | 'gitlab' | 'gitea' | 'git_push';
export type CicdEnvironment = 'staging' | 'production';

export interface BuildFailureDiagnostic {
  phase: string;
  error_code: string;
  failing_command: string;
  root_cause_hint: string;
  remediation: string;
}

export interface CicdGitTargetRecord {
  id: string;
  tenant_id: string;
  project_id?: string | null;
  name: string;
  repo_url: string;
  branch: string;
  provider: CicdGitProvider;
  build_system: CicdBuildSystem;
  language: CicdBuildLanguage;
  domain: string;
  webhook_secret_redacted: string;
  auto_deploy: boolean;
  created_at: string;
  updated_at: string;
}

export interface CreateCicdGitTargetRequest {
  project_id?: string;
  name: string;
  repo_url: string;
  branch: string;
  provider: CicdGitProvider;
  build_system: CicdBuildSystem;
  language: CicdBuildLanguage;
  domain: string;
  webhook_secret: string;
  auto_deploy?: boolean;
}

export interface CicdBuildRecord {
  id: string;
  tenant_id: string;
  target_id: string;
  commit_sha: string;
  branch: string;
  build_system: CicdBuildSystem;
  language: CicdBuildLanguage;
  trigger_source: string;
  status: 'succeeded' | 'failed';
  exit_code: number;
  image_digest?: string | null;
  build_logs: string;
  diagnostics?: BuildFailureDiagnostic | null;
  duration_ms: number;
  created_at: string;
}

export interface CicdPreviewRecord {
  id: string;
  tenant_id: string;
  target_id: string;
  build_id: string;
  commit_sha: string;
  short_sha: string;
  pr_number?: number | null;
  preview_url: string;
  status: 'active' | 'expired' | 'cleaned_up' | 'promoted';
  ttl_hours: number;
  expires_at: string;
  created_at: string;
  updated_at: string;
}

export interface CicdDeployWindowRecord {
  id: string;
  tenant_id: string;
  target_id?: string | null;
  name: string;
  environment: CicdEnvironment;
  window_start: string;
  window_end: string;
  enabled: boolean;
  created_at: string;
}

export interface CicdPromotionRecord {
  id: string;
  tenant_id: string;
  target_id: string;
  build_id: string;
  preview_id?: string | null;
  target_environment: CicdEnvironment;
  requested_by: string;
  approved_by?: string | null;
  status: 'pending_approval' | 'approved' | 'deployed' | 'rejected' | 'scheduled';
  window_id?: string | null;
  scheduled_for?: string | null;
  rejection_reason?: string | null;
  created_at: string;
  updated_at: string;
}

export interface CicdOidcBindingRecord {
  id: string;
  tenant_id: string;
  target_id?: string | null;
  repo: string;
  branch: string;
  oidc_subject: string;
  issuer: string;
  enabled: boolean;
  created_at: string;
}

export interface CicdArtifactRecord {
  id: string;
  tenant_id: string;
  binding_id: string;
  target_id?: string | null;
  repo: string;
  branch: string;
  oidc_subject: string;
  artifact_name: string;
  digest: string;
  workflow_run_id: string;
  verified: boolean;
  created_at: string;
}

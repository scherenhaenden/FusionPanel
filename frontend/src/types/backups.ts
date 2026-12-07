export type BackupDestinationKind = 'sftp' | 'ftps' | 'b2' | 'gcs' | 's3' | 'local';

export interface BackupDestinationRecord {
  id: string;
  tenant_id: string;
  name: string;
  kind: BackupDestinationKind | string;
  endpoint: string;
  bucket_or_path: string;
  username: string | null;
  has_secret: boolean;
  restic_enabled: boolean;
  restic_repo: string | null;
  has_restic_password: boolean;
  enabled: boolean;
  last_verified_at: string | null;
  last_status: string;
  created_at: string;
}

export interface CreateBackupDestinationRequest {
  name: string;
  kind: BackupDestinationKind;
  endpoint: string;
  bucket_or_path: string;
  username?: string;
  secret?: string;
  restic_enabled?: boolean;
  restic_repo?: string;
  restic_password?: string;
}

export interface ResticSnapshotRecord {
  id: string;
  tenant_id: string;
  destination_id: string;
  site_id: string | null;
  snapshot_tag: string;
  pre_update: boolean;
  encrypted: boolean;
  checksum_sha256: string;
  size_bytes: number;
  status: 'verified' | 'pending' | 'failed' | string;
  created_at: string;
}

export interface CreateResticSnapshotRequest {
  destination_id: string;
  site_id?: string;
  snapshot_tag: string;
  pre_update?: boolean;
  size_bytes?: number;
}

export interface RestoreVerificationRecord {
  id: string;
  tenant_id: string;
  snapshot_id: string;
  target_domain: string;
  checksum_ok: boolean;
  restore_ok: boolean;
  notes: string;
  verified_at: string;
}

export interface BackupConfidenceSummary {
  total_snapshots: number;
  verified_snapshots: number;
  failed_snapshots: number;
  restore_verifications: number;
  confidence_percent: number;
  last_verified_at: string | null;
  recent_verifications: RestoreVerificationRecord[];
}

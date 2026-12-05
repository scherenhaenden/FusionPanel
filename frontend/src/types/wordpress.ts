export type WordPressState =
  | 'provisioning'
  | 'active'
  | 'updating'
  | 'restoring'
  | 'failed'
  | 'deleted';

export interface WordPressInstanceRecord {
  instance_id: string;
  tenant_id: string;
  node_id: string;
  site_id: string;
  database_id: string;
  domain: string;
  title: string;
  admin_user: string;
  admin_email: string;
  runtime_version: string;
  container_image: string;
  container_name: string;
  host_port: number;
  state: WordPressState;
  last_restore_point_id: string | null;
  wp_admin_url: string | null;
  last_error: string | null;
  created_at: string;
  updated_at: string;
  operation_request_id: string;
  job_id: string | null;
}

export interface WordPressVersionsResponse {
  supported_versions: string[];
  supported_upgrade_pair: {
    from: string;
    to: string;
  };
}

export interface InstallWordPressRequest {
  node_id?: string;
  site_id?: string;
  database_id?: string;
  domain: string;
  title: string;
  admin_user: string;
  admin_email: string;
  admin_password: string;
  db_host?: string;
  db_port?: number;
  db_name: string;
  db_user: string;
  db_password: string;
  runtime_version?: string;
  container_image?: string;
  host_port?: number;
}

export interface UpdateWordPressRequest {
  target_version: string;
  target_image?: string;
  db_host?: string;
  db_port?: number;
  db_name: string;
  db_user: string;
  db_password: string;
}

export interface WordPressOperationResponse {
  instance: WordPressInstanceRecord;
  job_id: string;
  restore_point_id?: string | null;
  replayed: boolean;
}

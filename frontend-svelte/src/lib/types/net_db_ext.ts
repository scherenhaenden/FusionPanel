export interface DbColumnInfo {
  name: string;
  data_type: string;
  nullable: boolean;
}

export interface DbTableSchema {
  table_name: string;
  row_estimate: number;
  columns: DbColumnInfo[];
}

export interface DatabaseSchemaResponse {
  database_id: string;
  database_name: string;
  engine: string;
  read_only: boolean;
  tables: DbTableSchema[];
}

export interface ReadonlyQueryResponse {
  database_id: string;
  read_only: boolean;
  rows: Array<Record<string, unknown>>;
}

export interface DnssecKeyRecord {
  id: string;
  tenant_id: string;
  zone_id: string;
  algorithm: string;
  key_tag: number;
  ds_record: string;
  dnskey_record: string;
  state: string;
  created_at: string;
  rotated_at: string | null;
}

export interface DnsTemplateRecordSpec {
  record_type: string;
  name: string;
  value: string;
  ttl: number;
}

export interface DnsZoneTemplate {
  id: string;
  tenant_id: string;
  name: string;
  description: string;
  records: DnsTemplateRecordSpec[];
  created_at: string;
}

export interface MailSecurityPolicy {
  tenant_id: string;
  domain_id: string;
  rspamd_enabled: boolean;
  spam_reject_score: number;
  greylist_enabled: boolean;
  relay_host: string | null;
  relay_port: number | null;
  relay_username: string | null;
  has_relay_password: boolean;
  webmail_url: string | null;
  updated_at: string;
}

export interface UpdateMailPolicyRequest {
  rspamd_enabled: boolean;
  spam_reject_score: number;
  greylist_enabled: boolean;
  relay_host?: string;
  relay_port?: number;
  relay_username?: string;
  relay_password?: string;
  webmail_url?: string;
}

export interface MailDeliveryLog {
  id: string;
  tenant_id: string;
  domain_id: string;
  sender: string;
  recipient: string;
  status: string;
  spam_score: number;
  message: string;
  created_at: string;
}

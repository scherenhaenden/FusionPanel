export interface DriftCheckReport {
  id: string;
  zero_drift: boolean;
  status: string;
  contract_version: string;
  checked_routes: number;
  documented_routes: number;
  missing_in_spec: string[];
  extra_in_spec: string[];
  spec_sha256: string;
  checked_at: string;
}

export interface SdkArtifactMetadata {
  language: string;
  package_name: string;
  version: string;
  entry_point: string;
  sha256: string;
  bytes: number;
  endpoints_covered: number;
}

export interface SdksMetadataResponse {
  contract_version: string;
  sdks: SdkArtifactMetadata[];
  terraform_schema: {
    format_version?: string;
    provider?: {
      name: string;
      source: string;
      version: string;
    };
    resource_schemas?: Record<string, unknown>;
  };
}

export interface TerraformResourceRecord {
  id: string;
  tenant_id: string;
  address: string;
  resource_type: string;
  resource_name: string;
  attributes: Record<string, unknown>;
  state_serial: number;
  status: string;
  created_at: string;
  updated_at: string;
}

export interface TerraformStateResponse {
  resources: TerraformResourceRecord[];
  supported_resources: string[];
}

export interface TerraformPlannedChange {
  address: string;
  resource_type: string;
  action: string;
}

export interface TerraformPlanResult {
  plan_id: string;
  valid: boolean;
  format: string;
  to_add: number;
  to_change: number;
  to_destroy: number;
  no_change: number;
  summary: string;
  changes: TerraformPlannedChange[];
  diagnostics: string[];
}

export interface TerraformApplyResult {
  status: string;
  applied_count: number;
  created: number;
  updated: number;
  state_serial: number;
  resources: TerraformResourceRecord[];
}

export interface TerraformDestroyResult {
  status: string;
  destroyed_count: number;
  destroyed_addresses: string[];
  state_serial: number;
}

/**
 * FusionPanel TypeScript SDK (v1.0.0)
 * Generated deterministically from OpenAPI 3.1.0 contract.
 */

export interface FusionPanelClientConfig {
  baseUrl: string;
  token?: string;
}

export interface NodeRecord {
  node_id: string;
  name: string;
  scope: string;
  last_heartbeat: string;
  eligible: boolean;
}

export interface WebsiteRecord {
  id: string;
  domain: string;
  kind: string;
  state: string;
}

export interface DatabaseRecord {
  id: string;
  name: string;
  engine: 'postgresql' | 'mariadb';
  state: string;
}

export interface DnsZoneRecord {
  id: string;
  domain: string;
  default_ttl: number;
}

export interface ContainerRecord {
  id: string;
  name: string;
  image: string;
  state: string;
}

export interface DriftCheckResponse {
  zero_drift: boolean;
  status: string;
  contract_version: string;
  checked_routes: number;
  documented_routes: number;
  missing_in_spec: string[];
  extra_in_spec: string[];
  spec_sha256: string;
}

export interface TerraformPlanResponse {
  valid: boolean;
  to_add: number;
  to_change: number;
  to_destroy: number;
  no_change: number;
  summary: string;
}

export class FusionPanelClient {
  private readonly baseUrl: string;
  private readonly token?: string;

  constructor(config: FusionPanelClientConfig) {
    this.baseUrl = config.baseUrl.replace(/\/+$/, '');
    this.token = config.token;
  }

  private async request<T>(method: string, path: string, body?: unknown): Promise<T> {
    const headers: Record<string, string> = {
      'Content-Type': 'application/json',
    };
    if (this.token) {
      headers['Authorization'] = `Bearer ${this.token}`;
    }
    const response = await fetch(`${this.baseUrl}${path}`, {
      method,
      headers,
      body: body !== undefined ? JSON.stringify(body) : undefined,
    });
    if (!response.ok) {
      throw new Error(`FusionPanel API error: ${response.status} ${response.statusText}`);
    }
    return (await response.json()) as T;
  }

  getOpenApiSpec(): Promise<Record<string, unknown>> {
    return this.request('GET', '/v1/openapi.json');
  }

  runDriftCheck(): Promise<DriftCheckResponse> {
    return this.request('POST', '/v1/contracts/drift-check', {});
  }

  listNodes(): Promise<{ nodes: NodeRecord[] }> {
    return this.request('GET', '/v1/nodes');
  }

  listWebsites(): Promise<{ websites: WebsiteRecord[] }> {
    return this.request('GET', '/v1/websites');
  }

  listDatabases(): Promise<{ databases: DatabaseRecord[] }> {
    return this.request('GET', '/v1/databases');
  }

  listDnsZones(): Promise<{ zones: DnsZoneRecord[] }> {
    return this.request('GET', '/v1/dns/zones');
  }

  listContainers(): Promise<{ containers: ContainerRecord[] }> {
    return this.request('GET', '/v1/containers');
  }

  planTerraform(payload: { format: 'hcl' | 'json'; content: string }): Promise<TerraformPlanResponse> {
    return this.request('POST', '/v1/contracts/terraform/plan', payload);
  }
}

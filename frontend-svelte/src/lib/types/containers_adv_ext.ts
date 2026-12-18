export interface ComposeServiceSpec {
  name: string;
  image?: string | null;
  ports: string[];
}

export interface ComposeStackRecord {
  id: string;
  tenant_id: string;
  node_id?: string | null;
  name: string;
  compose_yaml: string;
  isolated_network: string;
  named_volumes: string[];
  services: ComposeServiceSpec[];
  allow_host_network: boolean;
  state: 'created' | 'running' | 'stopped' | 'failed' | string;
  last_error?: string | null;
  created_at: string;
  updated_at: string;
}

export interface CreateComposeStackRequest {
  name: string;
  compose_yaml: string;
  node_id?: string;
  allow_host_network?: boolean;
}

export interface HostGpuRecord {
  id: string;
  node_id?: string | null;
  device_index: number;
  vendor: string;
  model: string;
  vram_mb: number;
  vram_used_mb: number;
  driver_version: string;
  healthy: boolean;
  created_at: string;
  updated_at: string;
}

export interface HostGpuSummary {
  gpu_count: number;
  total_vram_mb: number;
  used_vram_mb: number;
  free_vram_mb: number;
}

export interface HostGpuInventoryResponse {
  gpus: HostGpuRecord[];
  summary: HostGpuSummary;
}

export interface RegisterHostGpuRequest {
  device_index: number;
  vendor: string;
  model: string;
  vram_mb: number;
  vram_used_mb?: number;
  driver_version: string;
  healthy?: boolean;
  node_id?: string;
}

export interface GpuPassthroughRecord {
  id: string;
  tenant_id: string;
  target_id: string;
  target_kind: 'container' | 'compose_stack' | string;
  gpu_indices: number[];
  vram_limit_mb: number;
  created_at: string;
  updated_at: string;
}

export interface AttachGpuPassthroughRequest {
  gpu_indices: number[];
  vram_limit_mb: number;
}

export interface ContainerSleepPolicyRecord {
  container_id: string;
  tenant_id: string;
  idle_timeout_secs: number;
  wake_timeout_ms: number;
  enabled: boolean;
  sleep_state: 'running' | 'sleeping' | string;
  last_activity_at: string;
  last_slept_at?: string | null;
  last_woken_at?: string | null;
  last_woke_in_ms?: number | null;
  wake_count: number;
  updated_at: string;
}

export interface UpsertContainerSleepPolicyRequest {
  idle_timeout_secs: number;
  wake_timeout_ms?: number;
  enabled: boolean;
}

export interface SleepCheckOutcome {
  container_id: string;
  state: string;
  slept: boolean;
  idle_timeout_secs: number;
  checked_at: string;
}

export interface ContainerWakeOutcome {
  container_id: string;
  previous_state: string;
  state: string;
  woke_in_ms: number;
  wake_count: number;
  woken_at: string;
}

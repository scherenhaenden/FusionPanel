import { apiClient } from './client';

export interface KubernetesCluster {
  cluster_id: string;
  name: string;
  namespace: string;
  tls_available: boolean;
}

export interface KubernetesObject {
  kind: string;
  status: { readyReplicas?: number; availableReplicas?: number } | null;
  spec: { replicas?: number } | null;
}

export interface KubernetesSiteStatus {
  site_id: string;
  objects: KubernetesObject[];
}

export interface KubernetesDeployment {
  image: string;
  port: number;
  replicas: number;
  tls: boolean;
}

const endpoint = (cluster: string, site: string) =>
  '/v1/kubernetes/clusters/' + encodeURIComponent(cluster) + '/sites/' + encodeURIComponent(site);

export const kubernetesApi = {
  async clusters(): Promise<KubernetesCluster[]> {
    const response = await apiClient.get<{ clusters: KubernetesCluster[] }>('/v1/kubernetes/clusters');
    return response.data.clusters;
  },
  async status(cluster: string, site: string): Promise<KubernetesSiteStatus> {
    return (await apiClient.get<KubernetesSiteStatus>(endpoint(cluster, site))).data;
  },
  async deploy(cluster: string, site: string, request: KubernetesDeployment): Promise<void> {
    await apiClient.put(endpoint(cluster, site), request, { timeout: 180_000 });
  },
  async scale(cluster: string, site: string, replicas: number): Promise<void> {
    await apiClient.post(endpoint(cluster, site) + '/scale', { replicas }, { timeout: 90_000 });
  },
  async remove(cluster: string, site: string): Promise<void> {
    await apiClient.delete(endpoint(cluster, site), { timeout: 120_000 });
  },
};

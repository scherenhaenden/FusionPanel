import { apiClient } from './client';

export type PluginSlot = 'dashboard' | 'site_details';

export interface PluginExtension {
  plugin_id: string;
  plugin_name: string;
  slot: PluginSlot;
  label: string;
}

export async function getPluginExtensions(slot: PluginSlot, siteId?: string): Promise<PluginExtension[]> {
  const response = await apiClient.get<{ extensions: PluginExtension[] }>('/v1/plugin-extensions', {
    params: { slot, ...(siteId ? { site_id: siteId } : {}) },
  });
  return Array.isArray(response.data.extensions) ? response.data.extensions : [];
}

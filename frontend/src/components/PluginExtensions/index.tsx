import React, { useEffect, useState } from 'react';
import { getPluginExtensions, PluginExtension, PluginSlot } from '../../api/pluginExtensions';

interface Props {
  slot: PluginSlot;
  siteId?: string;
}

interface Loaded {
  scope: string;
  extensions: PluginExtension[];
}

// Labels are rendered as React text nodes. The manifest cannot supply markup,
// scripts, links, event handlers or components.
export function PluginExtensions({ slot, siteId }: Props) {
  const scope = `${slot}:${siteId || ''}`;
  const [loaded, setLoaded] = useState<Loaded | null>(null);

  useEffect(() => {
    let current = true;
    if (slot === 'site_details' && !siteId) return undefined;
    void getPluginExtensions(slot, siteId).then((extensions) => {
      if (current) setLoaded({
        scope,
        extensions: extensions.filter((entry) => (
          entry && entry.slot === slot && typeof entry.plugin_id === 'string'
          && typeof entry.plugin_name === 'string' && entry.plugin_name.length <= 80
          && typeof entry.label === 'string' && entry.label.length <= 80
        )).slice(0, 100),
      });
    }).catch(() => {
      if (current) setLoaded({ scope, extensions: [] });
    });
    return () => { current = false; };
  }, [scope, slot, siteId]);

  const extensions = loaded?.scope === scope ? loaded.extensions : [];
  if (!extensions.length) return null;

  return (
    <section aria-label="Plugin extensions" className="space-y-2 rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800">
      <h2 className="font-semibold text-gray-900 dark:text-white">Plugin extensions</h2>
      <ul className="space-y-1">
        {extensions.map((entry, index) => (
          <li key={`${entry.plugin_id}:${index}`} className="text-sm text-gray-700 dark:text-gray-300">
            <span>{entry.label}</span>
            <span className="ms-2 text-gray-500 dark:text-gray-400">({entry.plugin_name})</span>
          </li>
        ))}
      </ul>
    </section>
  );
}

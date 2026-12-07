import React, { useEffect, useState } from 'react';
import { useParams } from 'react-router-dom';
import { api } from '../../api';
import { PublicStatusPageResponse } from '../../types/telemetry';

const overallBanner = (overall: string): { label: string; classes: string } => {
  if (overall === 'operational') {
    return {
      label: 'All Systems Operational',
      classes: 'bg-green-100 text-green-900 border-green-300 dark:bg-green-900/40 dark:text-green-200 dark:border-green-700',
    };
  }
  if (overall === 'major_outage') {
    return {
      label: 'Service Disruption Detected',
      classes: 'bg-red-100 text-red-900 border-red-300 dark:bg-red-900/40 dark:text-red-200 dark:border-red-700',
    };
  }
  return {
    label: 'Status Unknown',
    classes: 'bg-yellow-100 text-yellow-900 border-yellow-300 dark:bg-yellow-900/40 dark:text-yellow-200 dark:border-yellow-700',
  };
};

export const StatusPageView: React.FC = () => {
  const { slug = '' } = useParams<{ slug: string }>();
  const [data, setData] = useState<PublicStatusPageResponse | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!slug) {
      setLoading(false);
      setError('Status page not found.');
      return;
    }
    setLoading(true);
    setError(null);
    api
      .getPublicStatusPage(slug)
      .then(setData)
      .catch(() => setError('Status page not found or disabled.'))
      .finally(() => setLoading(false));
  }, [slug]);

  if (loading) {
    return (
      <div className="min-h-screen bg-gray-50 dark:bg-gray-900 flex items-center justify-center p-6">
        <p className="text-gray-600 dark:text-gray-300">Loading status page...</p>
      </div>
    );
  }

  if (error || !data) {
    return (
      <div className="min-h-screen bg-gray-50 dark:bg-gray-900 flex items-center justify-center p-6">
        <div className="max-w-md w-full p-6 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 text-center">
          <h1 className="text-xl font-semibold text-gray-900 dark:text-white mb-2">Status Unavailable</h1>
          <p className="text-sm text-gray-500 dark:text-gray-400">{error || 'Status page not found.'}</p>
        </div>
      </div>
    );
  }

  const banner = overallBanner(data.overall);

  return (
    <div className="min-h-screen bg-gray-50 dark:bg-gray-900 py-10 px-4">
      <div className="max-w-3xl mx-auto space-y-6">
        <header>
          <h1 className="text-3xl font-bold text-gray-900 dark:text-white">{data.title}</h1>
        </header>

        <div className={`p-4 rounded-lg border font-medium ${banner.classes}`}>{banner.label}</div>

        <section className="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
          <h2 className="text-lg font-semibold text-gray-900 dark:text-white">Components</h2>
          {data.components.length === 0 ? (
            <p className="text-sm text-gray-500 dark:text-gray-400">No public components listed.</p>
          ) : (
            <ul className="divide-y dark:divide-gray-700">
              {data.components.map((comp) => (
                <li key={comp.name} className="py-2.5 flex items-center justify-between text-sm">
                  <span className="font-medium text-gray-900 dark:text-white">{comp.name}</span>
                  <span
                    className={`px-2 py-0.5 rounded text-xs font-medium ${
                      comp.status === 'up'
                        ? 'bg-green-100 text-green-800 dark:bg-green-900/40 dark:text-green-300'
                        : comp.status === 'down'
                          ? 'bg-red-100 text-red-800 dark:bg-red-900/40 dark:text-red-300'
                          : 'bg-yellow-100 text-yellow-800 dark:bg-yellow-900/40 dark:text-yellow-300'
                    }`}
                  >
                    {comp.status}
                  </span>
                </li>
              ))}
            </ul>
          )}
        </section>

        <section className="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
          <h2 className="text-lg font-semibold text-gray-900 dark:text-white">Recent Incidents</h2>
          {data.incidents.length === 0 ? (
            <p className="text-sm text-gray-500 dark:text-gray-400">No recent incidents.</p>
          ) : (
            <ul className="space-y-2 text-sm">
              {data.incidents.map((inc, idx) => (
                <li key={`${inc.component}-${inc.started_at}-${idx}`} className="p-3 rounded border dark:border-gray-700">
                  <div className="flex items-center justify-between">
                    <span className="font-medium text-gray-900 dark:text-white">{inc.component}</span>
                    <span className="text-xs uppercase text-gray-500 dark:text-gray-400">{inc.state}</span>
                  </div>
                  <div className="text-xs text-gray-500 dark:text-gray-400 mt-1">
                    Started: {new Date(inc.started_at).toLocaleString()}
                    {inc.resolved_at ? ` · Resolved: ${new Date(inc.resolved_at).toLocaleString()}` : ''}
                  </div>
                </li>
              ))}
            </ul>
          )}
        </section>
      </div>
    </div>
  );
};

export default StatusPageView;

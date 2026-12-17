import React, { useEffect, useState } from 'react';
import { KubernetesCluster, KubernetesSiteStatus, kubernetesApi } from '../api/kubernetes';

const message = (error: unknown) => {
  const value = error as { response?: { data?: { error?: { message?: string } } }; message?: string };
  return value.response?.data?.error?.message || value.message || 'Kubernetes request failed.';
};

const fieldClass = 'rounded border border-gray-300 bg-white px-3 py-2 text-gray-900 dark:border-gray-600 dark:bg-gray-900 dark:text-white';
const buttonClass = 'rounded border border-gray-300 px-3 py-2 text-sm disabled:cursor-not-allowed disabled:opacity-50 dark:border-gray-600';

export const KubernetesSitePanel: React.FC<{ siteId: string }> = ({ siteId }) => {
  const [clusters, setClusters] = useState<KubernetesCluster[]>([]);
  const [clusterId, setClusterId] = useState('');
  const [status, setStatus] = useState<KubernetesSiteStatus | null>(null);
  const [image, setImage] = useState('');
  const [port, setPort] = useState('8080');
  const [replicas, setReplicas] = useState('1');
  const [tls, setTls] = useState(false);
  const [busy, setBusy] = useState(true);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const cluster = clusters.find(item => item.cluster_id === clusterId);

  useEffect(() => {
    let current = true;
    kubernetesApi.clusters().then(items => {
      if (!current) return;
      setClusters(items);
      setClusterId(items[0]?.cluster_id || '');
    }).catch(err => { if (current) setError(message(err)); })
      .finally(() => { if (current) setBusy(false); });
    return () => { current = false; };
  }, []);

  useEffect(() => {
    let current = true;
    setStatus(null);
    setConfirmDelete(false);
    setTls(false);
    setNotice(null);
    if (!clusterId) return () => { current = false; };
    setBusy(true);
    kubernetesApi.status(clusterId, siteId).then(result => {
      if (current) setStatus(result);
    }).catch(err => { if (current) setError(message(err)); })
      .finally(() => { if (current) setBusy(false); });
    return () => { current = false; };
  }, [clusterId, siteId]);

  const refresh = async () => {
    if (!clusterId || busy) return;
    setBusy(true);
    setError(null);
    try { setStatus(await kubernetesApi.status(clusterId, siteId)); }
    catch (err) { setError(message(err)); }
    finally { setBusy(false); }
  };

  const mutate = async (action: 'deploy' | 'scale' | 'remove') => {
    if (!clusterId || busy) return;
    const count = Number(replicas), portNumber = Number(port);
    if (action !== 'remove' && (!/^\d+$/.test(replicas) || count > 10)) {
      setError('Replicas must be an integer from 0 to 10.');
      return;
    }
    if (action === 'deploy' && (!/^\d+$/.test(port) || portNumber < 1024 || portNumber > 65535 ||
      !/^[a-z0-9._/:\-]+@sha256:[a-f0-9]{64}$/.test(image.trim()))) {
      setError('Enter an approved image with a SHA-256 digest and a valid port.');
      return;
    }
    setBusy(true);
    setError(null);
    setNotice(null);
    setConfirmDelete(false);
    try {
      if (action === 'deploy') await kubernetesApi.deploy(clusterId, siteId, {
        image: image.trim(), port: portNumber, replicas: count, tls: !!cluster?.tls_available && tls,
      });
      else if (action === 'scale') await kubernetesApi.scale(clusterId, siteId, count);
      else await kubernetesApi.remove(clusterId, siteId);
      setNotice(action === 'remove' ? 'Deletion requested.' : action === 'scale' ? 'Scale requested.' : 'Deployment applied.');
      setStatus(await kubernetesApi.status(clusterId, siteId));
    } catch (err) {
      setError(message(err) + ' Refresh status before retrying.');
      setStatus(null);
    } finally { setBusy(false); }
  };

  const deployment = status?.objects.find(item => item.kind === 'deployment');
  return (
    <section aria-labelledby="kubernetes-site-heading" className="mt-5 space-y-4 rounded-lg border border-gray-200 bg-white p-5 dark:border-gray-700 dark:bg-gray-800">
      <h2 id="kubernetes-site-heading" className="text-xl font-semibold">Kubernetes deployment</h2>
      <p className="text-sm">Select a cluster provisioned by your operator. Images must be approved for that cluster.</p>
      {error && <p role="alert" className="text-red-700 dark:text-red-300">{error}</p>}
      {notice && <p role="status">{notice}</p>}
      {!busy && !clusters.length && !error && <p>No Kubernetes clusters are configured for this tenant.</p>}
      {!!clusters.length && <>
        <label className="flex flex-col gap-1">Kubernetes cluster
          <select className={fieldClass} value={clusterId} disabled={busy} onChange={event => {
            setError(null); setClusterId(event.target.value);
          }}>
            {clusters.map(item => <option key={item.cluster_id} value={item.cluster_id}>{item.name} ({item.namespace})</option>)}
          </select>
        </label>
        <div aria-label="Kubernetes resource status">
          {status ? deployment
            ? <p>Requested replicas: <strong>{deployment.spec?.replicas ?? 'unknown'}</strong> · Ready replicas: <strong>{deployment.status?.readyReplicas ?? 0}</strong></p>
            : <p>No deployment found.</p>
            : <p>{busy ? 'Loading Kubernetes status…' : 'Status unavailable.'}</p>}
          <button type="button" className={buttonClass} disabled={busy} onClick={() => void refresh()}>Refresh Kubernetes status</button>
        </div>
        <label className="flex flex-col gap-1">Container image
          <input className={fieldClass} value={image} disabled={busy} onChange={event => setImage(event.target.value)} placeholder="registry.example/app@sha256:…" />
        </label>
        <label className="flex flex-col gap-1">Container port
          <input className={fieldClass} type="number" min="1024" max="65535" value={port} disabled={busy} onChange={event => setPort(event.target.value)} />
        </label>
        <label className="flex flex-col gap-1">Replicas
          <input className={fieldClass} type="number" min="0" max="10" value={replicas} disabled={busy} onChange={event => setReplicas(event.target.value)} />
        </label>
        <label className="flex gap-2"><input type="checkbox" checked={tls} disabled={busy || !cluster?.tls_available} onChange={event => setTls(event.target.checked)} /> Enable TLS</label>
        <div className="flex flex-wrap gap-2">
          <button type="button" className={buttonClass} disabled={busy} onClick={() => void mutate('deploy')}>Deploy to Kubernetes</button>
          <button type="button" className={buttonClass} disabled={busy || !deployment} onClick={() => void mutate('scale')}>Scale deployment</button>
          {!confirmDelete
            ? <button type="button" className={buttonClass} disabled={busy || !status?.objects.length} onClick={() => setConfirmDelete(true)}>Delete deployment</button>
            : <><button type="button" className={buttonClass} disabled={busy} onClick={() => void mutate('remove')}>Confirm Kubernetes deletion</button>
                <button type="button" className={buttonClass} onClick={() => setConfirmDelete(false)}>Cancel deletion</button></>}
        </div>
        <p className="text-sm">Deployment may wait for rollout and TLS readiness. Scaling reports the requested replica count.</p>
      </>}
    </section>
  );
};

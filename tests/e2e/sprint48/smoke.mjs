import { execFileSync } from 'node:child_process';
import { randomBytes, randomUUID } from 'node:crypto';
import { isIP } from 'node:net';

if (process.env.GITHUB_ACTIONS !== 'true' || process.env.RUNNER_ENVIRONMENT !== 'github-hosted')
  throw new Error('Requires a disposable GitHub-hosted runner');
const container = process.env.FP_S48_APP;
if (!/^fp-s48-\d+-\d+-app$/.test(container || '')) throw new Error('Invalid fixture container');
function docker(args, input) {
  try {
    return execFileSync('docker', args, {
      encoding: 'utf8', input, timeout: 60000, maxBuffer: 1024 * 1024, stdio: ['pipe', 'pipe', 'pipe'],
    }).trim();
  } catch (error) {
    // Never print command arguments, which may contain ephemeral credentials.
    const detail = String(error.stderr || '').replaceAll(password, '[redacted]').replaceAll(token, '[redacted]').slice(-2000);
    throw new Error(`Docker fixture operation failed: ${detail || 'no diagnostic output'}`);
  }
}
const inside = (...args) => docker(['exec', container, ...args]);
const password = randomBytes(24).toString('hex');
const token = randomBytes(32).toString('hex');
const bootstrap = JSON.parse(inside('/opt/fp-s48/cli', '--json', 'bootstrap', 'operator',
  '--database-url', '/opt/fp-s48/panel.sqlite', '--username', 's48-admin', '--password', password));
docker(['exec', '-d', '-e', `FUSIONPANEL_ADMIN_TOKEN=${token}`,
  '-e', 'FUSIONPANEL_DATABASE_URL=/opt/fp-s48/panel.sqlite',
  '-e', 'FUSIONPANEL_LISTEN=0.0.0.0:8080',
  '-e', 'FUSIONPANEL_K8S_INVENTORY=/opt/fp-s48/inventory.json',
  container, 'sh', '-ec', 'exec /opt/fp-s48/api > /opt/fp-s48/api.log 2>&1']);
const address = docker(['inspect', '-f', '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}', container]);
if (isIP(address) !== 4) throw new Error('Invalid internal address');
const url = `http://${address}:8080`;
let ready = false;
for (let i = 0; i < 60; i++) {
  try { ready = (await fetch(url + '/v1/health', { signal: AbortSignal.timeout(1000) })).ok; } catch {}
  if (ready) break;
  await new Promise(resolve => setTimeout(resolve, 500));
}
if (!ready) {
  const detail = inside('sh', '-ec', 'tail -c 2000 /opt/fp-s48/api.log || true')
    .replaceAll(password, '[redacted]').replaceAll(token, '[redacted]');
  throw new Error(`FusionPanel API did not become ready: ${detail}`);
}
async function api(method, endpoint, body, expected = 200, extra = {}) {
  const response = await fetch(url + endpoint, {
    method, signal: AbortSignal.timeout(60000),
    headers: { authorization: `Bearer ${token}`, 'x-fusionpanel-tenant-id': bootstrap.tenant_id,
      'content-type': 'application/json', ...extra },
    ...(body === undefined ? {} : { body: JSON.stringify(body) }),
  });
  if (response.status !== expected) throw new Error(`${method} ${endpoint}: expected ${expected}, got ${response.status}`);
  return response.json();
}
const site = (await api('POST', '/v1/websites', {
  kind: 'static', domain: 's48.example.test', document_root: '/srv/fusionpanel/sites/s48.example.test',
}, 202, { 'idempotency-key': randomUUID() })).site;
const cluster = randomUUID();
const image = `registry.example/app@sha256:${'a'.repeat(64)}`;
const inventory = JSON.stringify([{
  cluster_id: cluster, tenant_id: bootstrap.tenant_id, name: 'smoke', kubeconfig: '/opt/fp-s48/kubeconfig',
  context: 's48', namespace: 'tenant-s48', ingress_class: 'nginx', cluster_issuer: null, allowed_images: [image],
}]);
docker(['exec', '-i', container, 'sh', '-ec', 'umask 077; cat > /opt/fp-s48/inventory.json'], inventory);
// Normalize and inspect metadata only; never print the kubeconfig or its token.
console.log(inside('sh', '-ec', 'chown root:root /opt/fp-s48/kubeconfig /opt/fp-s48/inventory.json; chmod 600 /opt/fp-s48/kubeconfig /opt/fp-s48/inventory.json; stat -c "%u %a %n" / /opt /opt/fp-s48 /opt/fp-s48/kubeconfig /opt/fp-s48/inventory.json'));
const stored = JSON.parse(inside('cat', '/opt/fp-s48/inventory.json'));
if (stored[0]?.cluster_id !== cluster) throw new Error('Inventory write failed');
const endpoint = `/v1/kubernetes/clusters/${cluster}/sites/${site.id}`;
const clusters = await api('GET', '/v1/kubernetes/clusters');
if (clusters.clusters.length !== 1) throw new Error('Expected one authorized cluster');
const spec = { image, port: 8080, replicas: 0, tls: false };
await api('PUT', endpoint, spec);
await api('PUT', endpoint, spec); // Exercise resource-version guarded updates.
let status = await api('GET', endpoint);
if (status.objects.length !== 3) throw new Error('Expected deployment, service and ingress');
await api('POST', endpoint + '/scale', { replicas: 1 });
status = await api('GET', endpoint);
const deployment = status.objects.find(o => o.kind === 'deployment');
if (deployment?.spec?.replicas !== 1) throw new Error('Scale did not persist');
await api('POST', endpoint + '/scale', { replicas: 0 });
// An object with a foreign ownership label must never be overwritten.
const kube = (...args) => inside('/usr/bin/kubectl', '--kubeconfig=/opt/fp-s48/kubeconfig',
  '--namespace=tenant-s48', '--request-timeout=10s', ...args);
const objectName = `fp-${site.id}`;
kube('label', 'deployment', objectName, 'fusionpanel.io/tenant=foreign', '--overwrite');
try {
  const response = await fetch(url + endpoint, {
    method: 'PUT', signal: AbortSignal.timeout(60000),
    headers: { authorization: `Bearer ${token}`, 'x-fusionpanel-tenant-id': bootstrap.tenant_id,
      'content-type': 'application/json' }, body: JSON.stringify(spec),
  });
  if (response.ok) throw new Error('Foreign deployment was accepted');
  const current = JSON.parse(kube('get', 'deployment', objectName, '-o', 'json'));
  if (current.metadata.labels['fusionpanel.io/tenant'] !== 'foreign')
    throw new Error('Foreign deployment was modified');
} finally {
  kube('label', 'deployment', objectName, `fusionpanel.io/tenant=${bootstrap.tenant_id}`, '--overwrite');
}
await api('DELETE', endpoint);
status = await api('GET', endpoint);
if (status.objects.length !== 0) throw new Error('Resources remain after deletion');
console.log('Real Kubernetes API reconciliation smoke passed; no pod controller or worker nodes were started.');

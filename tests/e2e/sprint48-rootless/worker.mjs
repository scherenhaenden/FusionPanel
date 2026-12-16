import { execFileSync, spawn } from 'node:child_process';
import { randomBytes, randomUUID } from 'node:crypto';
import { writeFileSync } from 'node:fs';
import { createServer } from 'node:net';
import path from 'node:path';

if (process.env.GITHUB_ACTIONS !== 'true' || process.env.RUNNER_ENVIRONMENT !== 'github-hosted'
    || process.getuid() === 0 || !process.env.FP_S48_WORKER_DIR || !process.env.FP_S48_WORKER_IMAGE)
  throw new Error('Requires the hosted rootless worker fixture');
const dir = process.env.FP_S48_WORKER_DIR;
if (path.dirname(dir) !== process.env.HOME || !path.basename(dir).startsWith('.fp-s48-'))
  throw new Error('Invalid fixture directory');
const file = name => path.join(dir, name);
const binaryDir = path.resolve(process.env.FP_S48_BIN_DIR || 'target/debug');
const admin = randomBytes(32).toString('hex');
const env = { ...process.env, FUSIONPANEL_S48_FIXTURE_DIR: dir };
const run = (binary, args) => execFileSync(binary, args, {
  encoding: 'utf8', env, timeout: 70000, maxBuffer: 1024 * 1024, stdio: ['ignore', 'pipe', 'pipe'],
}).trim();
const ctl = (...args) => run(file('kubectl'), ['--kubeconfig=' + file('kubeconfig'),
  '--request-timeout=10s', '--namespace=tenant-s48', ...args]);
const waitFor = async (test, label, timeout = 120000) => {
  const end = Date.now() + timeout;
  while (Date.now() < end) {
    if (await test()) return;
    await new Promise(resolve => setTimeout(resolve, 2000));
  }
  throw new Error(label + ' timed out');
};
const port = await new Promise((resolve, reject) => {
  const server = createServer();
  server.once('error', reject);
  server.listen(0, '127.0.0.1', () => {
    const p = server.address().port;
    server.close(err => err ? reject(err) : resolve(p));
  });
});
const url = 'http://127.0.0.1:' + port;
let app;
try {
  ctl('create', 'namespace', 'tenant-s48');
  const password = randomBytes(24).toString('hex');
  const bootstrap = JSON.parse(run(path.join(binaryDir, 'fusionpanel-cli'), ['--json', 'bootstrap', 'operator',
    '--database-url', file('panel.sqlite'), '--username', 's48-admin', '--password', password]));
  const cluster = randomUUID(), image = process.env.FP_S48_WORKER_IMAGE;
  writeFileSync(file('inventory.json'), JSON.stringify([{
    cluster_id: cluster, tenant_id: bootstrap.tenant_id, name: 'fixture', kubeconfig: file('kubeconfig'),
    context: 'default', namespace: 'tenant-s48', ingress_class: 'nginx', cluster_issuer: null, allowed_images: [image],
  }]));
  app = spawn(path.join(binaryDir, 'fusionpanel-api'), [], {
    env: { ...env, FUSIONPANEL_ADMIN_TOKEN: admin, FUSIONPANEL_DATABASE_URL: file('panel.sqlite'),
      FUSIONPANEL_LISTEN: '127.0.0.1:' + port, FUSIONPANEL_COOKIE_SECURE: 'false',
      FUSIONPANEL_K8S_INVENTORY: file('inventory.json') },
    stdio: ['ignore', 'ignore', 'pipe'],
  });
  app.stderr.on('data', chunk => {
    for (const line of String(chunk).split('\n')) if (line.startsWith('S48_FIXTURE:')) console.error(line);
  });
  await waitFor(async () => {
    if (app.exitCode !== null) throw new Error('FusionPanel exited');
    try { return (await fetch(url + '/v1/health', { signal: AbortSignal.timeout(1000) })).ok; }
    catch { return false; }
  }, 'FusionPanel readiness');
  const request = async (method, endpoint, body, extra = {}) => {
    const response = await fetch(url + endpoint, { method, signal: AbortSignal.timeout(100000),
      headers: { authorization: 'Bearer ' + admin, 'x-fusionpanel-tenant-id': bootstrap.tenant_id,
        'content-type': 'application/json', ...extra },
      ...(body === undefined ? {} : { body: JSON.stringify(body) }) });
    if (!response.ok) throw new Error(method + ' ' + endpoint + ': HTTP ' + response.status);
    return response.json();
  };
  const site = (await request('POST', '/v1/websites', {
    kind: 'static', domain: 's48.example.test', document_root: '/srv/fusionpanel/sites/s48.example.test',
  }, { 'idempotency-key': randomUUID() })).site;
  const endpoint = '/v1/kubernetes/clusters/' + cluster + '/sites/' + site.id;
  const name = 'fp-' + site.id, selector = 'fusionpanel.io/site=' + site.id;
  await request('PUT', endpoint, { image, port: 8080, replicas: 1, tls: false });
  const pods = () => JSON.parse(ctl('get', 'pods', '-l', selector, '-o', 'json')).items;
  const running = count => {
    const items = pods();
    return items.length === count && items.every(p => p.status.phase === 'Running'
      && p.status.containerStatuses?.every(c => c.ready));
  };
  await waitFor(() => running(1), 'First pod readiness');
  const html = ctl('exec', 'deployment/' + name, '--', 'wget', '-qO-', 'http://127.0.0.1:8080/');
  if (!html.toLowerCase().includes('<html')) throw new Error('Workload HTTP response missing');
  const logs = await request('GET', endpoint + '/logs');
  if (!logs.logs.includes('GET / HTTP/')) throw new Error('Expected real Nginx access log');
  await waitFor(async () => {
    try {
      const result = await request('GET', endpoint + '/metrics');
      return result.metrics?.items?.some(p => p.metadata?.name === pods()[0]?.metadata?.name
        && p.containers?.some(c => c.usage?.cpu && c.usage?.memory));
    } catch { return false; }
  }, 'Pod metrics', 180000);
  await request('POST', endpoint + '/scale', { replicas: 2 });
  await waitFor(() => running(2), 'Second pod readiness');
  await request('POST', endpoint + '/scale', { replicas: 0 });
  await waitFor(() => pods().length === 0, 'Pod termination');
  await request('DELETE', endpoint);
  const status = await request('GET', endpoint);
  if (status.objects.length !== 0) throw new Error('Resources remain after deletion');
  console.log('PASS: real K3s pods, HTTP, FusionPanel logs and metrics, scale and deletion');
} finally {
  if (app && app.exitCode === null) {
    app.kill('SIGTERM');
    await new Promise(resolve => {
      const timer = setTimeout(() => { app.kill('SIGKILL'); resolve(); }, 5000);
      app.once('exit', () => { clearTimeout(timer); resolve(); });
    });
  }
}

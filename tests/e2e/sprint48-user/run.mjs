import { execFileSync, spawn } from 'node:child_process';
import { randomBytes, randomUUID, X509Certificate } from 'node:crypto';
import { chmodSync, copyFileSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:net';
import { networkInterfaces } from 'node:os';
import path from 'node:path';

if (process.env.GITHUB_ACTIONS !== 'true' || process.env.RUNNER_ENVIRONMENT !== 'github-hosted'
    || process.getuid() === 0 || !process.env.FP_S48_TOOLS || !process.env.HOME)
  throw new Error('Requires an unprivileged hosted runner with verified tools');
process.umask(0o077);
const dir = mkdtempSync(path.join(process.env.HOME, '.fp-s48-'));
const tools = process.env.FP_S48_TOOLS;
const children = [];
const token = randomBytes(32).toString('hex'), admin = randomBytes(32).toString('hex');
const env = { ...process.env, FUSIONPANEL_S48_FIXTURE_DIR: dir };
const run = (binary, args) => execFileSync(binary, args, {
  encoding: 'utf8', env, timeout: 30000, maxBuffer: 1024 * 1024, stdio: ['ignore', 'pipe', 'pipe'],
}).trim();
const start = (binary, args, extra = {}) => {
  const child = spawn(binary, args, { env, stdio: 'ignore', ...extra });
  children.push(child);
  return child;
};
const ports = new Set();
const freePort = async () => {
  for (;;) {
    const port = await new Promise((resolve, reject) => {
      const server = createServer();
      server.once('error', reject);
      server.listen(0, '127.0.0.1', () => {
        const p = server.address().port;
        server.close(err => err ? reject(err) : resolve(p));
      });
    });
    if (!ports.has(port)) { ports.add(port); return port; }
  }
};
const waitFor = async (test, label, timeout = 60000) => {
  const end = Date.now() + timeout;
  while (Date.now() < end) {
    if (await test()) return;
    await new Promise(resolve => setTimeout(resolve, 300));
  }
  throw new Error(label + ' timed out');
};
try {
  const clientPort = await freePort(), peerPort = await freePort(), kubePort = await freePort(), apiPort = await freePort();
  const clientUrl = 'http://127.0.0.1:' + clientPort, peerUrl = 'http://127.0.0.1:' + peerPort;
  const kubeUrl = 'https://127.0.0.1:' + kubePort, url = 'http://127.0.0.1:' + apiPort;
  const file = name => path.join(dir, name);
  copyFileSync(path.join(tools, 'kubectl'), file('kubectl'));
  chmodSync(file('kubectl'), 0o700);
  run('openssl', ['req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '1', '-subj', '/CN=FP S48 CA',
    '-keyout', file('ca.key'), '-out', file('ca.crt')]);
  run('openssl', ['req', '-new', '-newkey', 'rsa:2048', '-nodes', '-subj', '/CN=localhost',
    '-keyout', file('server.key'), '-out', file('server.csr')]);
  writeFileSync(file('server.ext'), 'subjectAltName=IP:127.0.0.1\nextendedKeyUsage=serverAuth\n');
  run('openssl', ['x509', '-req', '-in', file('server.csr'), '-CA', file('ca.crt'), '-CAkey', file('ca.key'),
    '-CAcreateserial', '-days', '1', '-extfile', file('server.ext'), '-out', file('server.crt')]);
  writeFileSync(file('tokens.csv'), token + ',fp-s48,fp-s48,"system:masters"\n');
  const etcd = start(path.join(tools, 'etcd'), ['--name=default', '--data-dir=' + file('etcd-data'),
    '--listen-client-urls=' + clientUrl, '--advertise-client-urls=' + clientUrl,
    '--listen-peer-urls=' + peerUrl, '--initial-advertise-peer-urls=' + peerUrl,
    '--initial-cluster=default=' + peerUrl]);
  await waitFor(async () => {
    if (etcd.exitCode !== null) throw new Error('etcd exited');
    try { return (await fetch(clientUrl + '/health', { signal: AbortSignal.timeout(1000) })).ok; }
    catch { return false; }
  }, 'etcd readiness');
  const addresses = Object.values(networkInterfaces()).flat().filter(a => a && a.family === 'IPv4' && !a.internal);
  if (!addresses.length) throw new Error('No local IPv4 advertise address');
  const kube = start(path.join(tools, 'kube-apiserver'), [
    '--etcd-servers=' + clientUrl, '--bind-address=127.0.0.1', '--advertise-address=' + addresses[0].address,
    '--secure-port=' + kubePort, '--tls-cert-file=' + file('server.crt'), '--tls-private-key-file=' + file('server.key'),
    '--client-ca-file=' + file('ca.crt'), '--token-auth-file=' + file('tokens.csv'), '--anonymous-auth=false',
    '--authorization-mode=RBAC', '--service-cluster-ip-range=10.96.0.0/12',
    '--service-account-issuer=https://kubernetes.default.svc',
    '--service-account-signing-key-file=' + file('server.key'), '--service-account-key-file=' + file('server.key'),
    '--endpoint-reconciler-type=none', '--profiling=false',
  ]);
  const kubeconfig = { apiVersion: 'v1', kind: 'Config',
    clusters: [{ name: 'fixture', cluster: { server: kubeUrl,
      'certificate-authority-data': (await import('node:fs/promises')).readFile ?
        (await (await import('node:fs/promises')).readFile(file('ca.crt'))).toString('base64') : '' } }],
    users: [{ name: 'fixture', user: { token } }],
    contexts: [{ name: 'fixture', context: { cluster: 'fixture', user: 'fixture', namespace: 'tenant-s48' } }],
    'current-context': 'fixture' };
  writeFileSync(file('kubeconfig'), JSON.stringify(kubeconfig));
  const ctl = (...args) => run(file('kubectl'), ['--kubeconfig=' + file('kubeconfig'), '--request-timeout=3s', ...args]);
  await waitFor(() => {
    if (kube.exitCode !== null) throw new Error('Kubernetes API server exited');
    try { return ctl('get', '--raw=/readyz') === 'ok'; } catch { return false; }
  }, 'Kubernetes API readiness', 90000);
  ctl('create', 'namespace', 'tenant-s48');
  if (process.env.FP_S48_TLS === '1') {
    if (!process.env.FP_S48_CERT_MANAGER || !process.env.FP_S48_CERT_CRDS)
      throw new Error('Real cert-manager binary and CRDs required');
    ctl('create', '-f', process.env.FP_S48_CERT_CRDS);
    ctl('wait', '--for=condition=Established', '--timeout=20s', '-f', process.env.FP_S48_CERT_CRDS);
    const metricsPort = await freePort(), healthPort = await freePort(), profilerPort = await freePort();
    const controller = start(process.env.FP_S48_CERT_MANAGER, [
      '--kubeconfig=' + file('kubeconfig'), '--leader-elect=false',
      '--cluster-resource-namespace=tenant-s48', '--metrics-listen-address=127.0.0.1:' + metricsPort,
      '--internal-healthz-listen-address=127.0.0.1:' + healthPort, '--profiler-address=127.0.0.1:' + profilerPort,
    ], { env: { PATH: '/usr/bin:/bin', HOME: dir } });
    writeFileSync(file('issuer.json'), JSON.stringify({ apiVersion: 'cert-manager.io/v1',
      kind: 'ClusterIssuer', metadata: { name: 's48-selfsigned' }, spec: { selfSigned: {} } }));
    ctl('create', '-f', file('issuer.json'));
    await waitFor(() => {
      if (controller.exitCode !== null) throw new Error('cert-manager controller exited');
      try {
        const issuer = JSON.parse(ctl('get', 'clusterissuer', 's48-selfsigned', '-o', 'json'));
        return issuer.status?.conditions?.some(c => c.type === 'Ready' && c.status === 'True');
      } catch { return false; }
    }, 'cert-manager issuer readiness', 60000);
  }
  const binDir = process.env.FP_S48_BIN_DIR || 'target/debug';
  const password = randomBytes(24).toString('hex');
  const bootstrap = JSON.parse(run(path.join(binDir, 'fusionpanel-cli'), ['--json', 'bootstrap', 'operator',
    '--database-url', file('panel.sqlite'), '--username', 's48-admin', '--password', password]));
  writeFileSync(file('inventory.json'), '[]');
  const app = start(path.join(binDir, 'fusionpanel-api'), [], { env: { ...env, FUSIONPANEL_ADMIN_TOKEN: admin,
    FUSIONPANEL_DATABASE_URL: file('panel.sqlite'), FUSIONPANEL_LISTEN: '127.0.0.1:' + apiPort,
    FUSIONPANEL_COOKIE_SECURE: 'false',
    ...(process.env.FP_S48_BROWSER === '1' ? { FUSIONPANEL_FRONTEND_DIR: path.resolve('frontend/dist') } : {}),
    FUSIONPANEL_K8S_INVENTORY: file('inventory.json') }, stdio: ['ignore', 'ignore', 'pipe'] });
  app.stderr.on('data', chunk => {
    for (const line of String(chunk).split('\n')) if (line.startsWith('S48_FIXTURE:')) console.error(line);
  });
  await waitFor(async () => {
    if (app.exitCode !== null) throw new Error('FusionPanel API exited');
    try { return (await fetch(url + '/v1/health', { signal: AbortSignal.timeout(1000) })).ok; }
    catch { return false; }
  }, 'FusionPanel readiness');
  const api = async (method, endpoint, body, expected = 200, extra = {}) => {
    const response = await fetch(url + endpoint, { method, signal: AbortSignal.timeout(100000),
      headers: { authorization: 'Bearer ' + admin, 'x-fusionpanel-tenant-id': bootstrap.tenant_id,
        'content-type': 'application/json', ...extra },
      ...(body === undefined ? {} : { body: JSON.stringify(body) }) });
    if (response.status !== expected) throw new Error(method + ' ' + endpoint + ': ' + response.status);
    return response.json();
  };
  const site = (await api('POST', '/v1/websites', {
    kind: 'static', domain: 's48.example.test', document_root: '/srv/fusionpanel/sites/s48.example.test',
  }, 202, { 'idempotency-key': randomUUID() })).site;
  const cluster = randomUUID(), image = 'registry.example/app@sha256:' + 'a'.repeat(64);
  writeFileSync(file('inventory.json'), JSON.stringify([{
    cluster_id: cluster, tenant_id: bootstrap.tenant_id, name: 'fixture', kubeconfig: file('kubeconfig'),
    context: 'fixture', namespace: 'tenant-s48', ingress_class: 'nginx',
    cluster_issuer: process.env.FP_S48_TLS === '1' ? 's48-selfsigned' : null, allowed_images: [image],
  }]));
  const endpoint = '/v1/kubernetes/clusters/' + cluster + '/sites/' + site.id;
  if (process.env.FP_S48_TLS === '1') {
    const spec = { image, port: 8080, replicas: 0, tls: true };
    await api('PUT', endpoint, spec);
    await api('PUT', endpoint, spec);
    const name = 'fp-' + site.id, secretName = name + '-tls';
    const ingress = JSON.parse(ctl('get', 'ingress', name, '-o', 'json'));
    const cert = JSON.parse(ctl('get', 'certificate', secretName, '-o', 'json'));
    const secret = JSON.parse(ctl('get', 'secret', secretName, '-o', 'json'));
    if (ingress.metadata.annotations?.['cert-manager.io/cluster-issuer'] !== 's48-selfsigned' ||
        ingress.spec.tls?.[0]?.secretName !== secretName ||
        cert.spec.issuerRef?.name !== 's48-selfsigned' || cert.spec.secretName !== secretName ||
        !cert.status?.conditions?.some(c => c.type === 'Ready' && c.status === 'True') ||
        secret.type !== 'kubernetes.io/tls' || !secret.data?.['tls.key'])
      throw new Error('TLS reconciliation did not produce the expected resources');
    const certificate = new X509Certificate(Buffer.from(secret.data['tls.crt'], 'base64'));
    if (!certificate.checkHost('s48.example.test')) throw new Error('Issued certificate has wrong hostname');
    // No kubelet or metrics-server is present. The product must report the missing API.
    let metricsApiAvailable = false;
    try { ctl('get', '--raw', '/apis/metrics.k8s.io/v1beta1'); metricsApiAvailable = true; } catch {}
    if (metricsApiAvailable) throw new Error('Unexpected metrics API in isolated fixture');
    const unavailable = await api('GET', endpoint + '/metrics', undefined, 500);
    if (unavailable.error?.code !== 'unavailable') throw new Error('Expected explicit metrics unavailable error');
    await api('DELETE', endpoint);
    const status = await api('GET', endpoint);
    if (status.objects.length !== 0) throw new Error('Resources remain after deletion');
    console.log('Real cert-manager issued the site TLS secret and reconciled repeated deploy. Pod metrics unavailable without kubelet and metrics-server.');
  } else if (process.env.FP_S48_BROWSER === '1') {
    const browser = start('node', [
      'tests/e2e/browser/node_modules/@playwright/test/cli.js', 'test',
      '--config=tests/e2e/browser/playwright.config.js',
      's48-kubernetes.spec.js', '--project=chromium', '--workers=1', '--retries=0', '--reporter=line',
    ], { stdio: 'inherit', env: { ...process.env, FUSIONPANEL_FRONTEND_URL: url,
      FUSIONPANEL_E2E_USERNAME: 's48-admin', FUSIONPANEL_E2E_PASSWORD: password,
      FP_S48_SITE: site.id, FP_S48_CLUSTER: cluster, FP_S48_IMAGE: image } });
    await new Promise((resolve, reject) => {
      browser.once('error', reject);
      browser.once('exit', code => code === 0 ? resolve() : reject(new Error('Browser acceptance failed: ' + code)));
    });
    const finalStatus = await api('GET', endpoint);
    if (finalStatus.objects.length !== 0) throw new Error('Resources remain after UI deletion');
    console.log('Real browser and Kubernetes API deployment, scale and deletion passed. Pod logs require a kubelet.');
  } else {
    const spec = { image, port: 8080, replicas: 0, tls: false };
    await api('PUT', endpoint, spec);
    await api('PUT', endpoint, spec);
    let status = await api('GET', endpoint);
    if (status.objects.length !== 3) throw new Error('Expected three Kubernetes resources');
    await api('POST', endpoint + '/scale', { replicas: 1 });
    status = await api('GET', endpoint);
    if (status.objects.find(o => o.kind === 'deployment')?.spec?.replicas !== 1)
      throw new Error('Scale did not persist');
    // No kubelet or controller is running. The API must report missing logs.
    await api('GET', endpoint + '/logs', undefined, 500);
    await api('POST', endpoint + '/scale', { replicas: 0 });
    await api('DELETE', endpoint);
    status = await api('GET', endpoint);
    if (status.objects.length !== 0) throw new Error('Resources remain after deletion');
    console.log('Real Kubernetes API deploy, scale, missing-log error and delete passed. Pod logs require a kubelet.');
  }
} finally {
  for (const child of children.reverse()) if (child.exitCode === null) child.kill();
  await new Promise(resolve => setTimeout(resolve, 500));
  for (const child of children) if (child.exitCode === null) child.kill('SIGKILL');
  rmSync(dir, { recursive: true, force: true });
}

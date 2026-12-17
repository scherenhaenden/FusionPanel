import { execFileSync, spawn } from 'node:child_process';
import { randomBytes, randomUUID } from 'node:crypto';
import { existsSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:net';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

if (process.env.GITHUB_ACTIONS !== 'true' || process.env.RUNNER_ENVIRONMENT !== 'github-hosted' ||
    !process.env.RUNNER_TEMP || process.getuid() === 0)
  throw new Error('Requires an unprivileged disposable GitHub-hosted runner');
const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, '../../..');
const dir = mkdtempSync(path.join(process.env.RUNNER_TEMP, 'fp-s45-matrix-'));
const database = path.join(dir, 'panel.sqlite');
const env = { ...process.env, FP_S45_DATABASE: database, FP_S45_DIR: dir };
const children = [];
const secret = () => randomBytes(32).toString('hex');
const user = 's45-admin', password = secret(), admin = secret();
const run = (cmd, args) => execFileSync(cmd, args, {
  env, encoding: 'utf8', timeout: 15000, maxBuffer: 1024 * 1024,
}).trim();
const start = (cmd, args, options = {}) => {
  const child = spawn(cmd, args, { env, stdio: 'ignore', ...options });
  children.push(child);
  return child;
};
const delay = () => new Promise(resolve => setTimeout(resolve, 200));
const waitFor = async (predicate, label, timeout = 30000) => {
  const end = Date.now() + timeout;
  while (Date.now() < end) {
    const value = await predicate();
    if (value) return value;
    await delay();
  }
  throw new Error(label + ' timed out');
};
const freePort = () => new Promise((resolve, reject) => {
  const server = createServer();
  server.once('error', reject);
  server.listen(0, '127.0.0.1', () => {
    const port = server.address().port;
    server.close(error => error ? reject(error) : resolve(port));
  });
});
const exit = child => new Promise((resolve, reject) => {
  child.once('error', reject);
  child.once('exit', code => resolve(code ?? 1));
});
try {
  const port = await freePort(), url = 'http://127.0.0.1:' + port;
  const bootstrap = JSON.parse(run(path.join(root, 'target/debug/fusionpanel-cli'), [
    '--json', 'bootstrap', 'operator', '--database-url', database, '--username', user, '--password', password,
  ]));
  // Bind the synthetic operator to its own disposable tenant.
  run('python3', ['-c', `
import json, os, sqlite3, sys, uuid
user, tenant = (str(uuid.UUID(value)) for value in sys.argv[1:])
with sqlite3.connect(os.environ["FP_S45_DATABASE"], timeout=5) as db:
    row = db.execute("SELECT role_json FROM role_bindings WHERE user_id = ? AND scope_json = ?",
                     (user, '{"type":"global"}')).fetchone()
    if row is None:
        raise SystemExit("Missing bootstrap global binding")
    db.execute("INSERT INTO role_bindings (user_id, role_json, scope_json) VALUES (?, ?, ?)",
               (user, row[0], json.dumps({"type":"tenant","tenant_id":tenant}, separators=(",",":"))))
`, bootstrap.user_id, bootstrap.tenant_id]);
  const apiProcess = start(path.join(root, 'target/debug/fusionpanel-api'), [], { env: {
    ...env, FUSIONPANEL_ADMIN_TOKEN: admin, FUSIONPANEL_DATABASE_URL: database,
    FUSIONPANEL_FRONTEND_DIR: path.join(root, 'frontend/dist'),
    FUSIONPANEL_LISTEN: '127.0.0.1:' + port, FUSIONPANEL_COOKIE_SECURE: 'false',
    FUSIONPANEL_STREAM_ORIGIN: url, FUSIONPANEL_WEBHOOK_ENCRYPTION_KEY: secret(),
  } });
  await waitFor(async () => {
    if (apiProcess.exitCode !== null) throw new Error('API exited');
    try { return (await fetch(url + '/v1/health', { signal: AbortSignal.timeout(1000) })).ok; }
    catch { return false; }
  }, 'API health');
  const api = async (method, endpoint, body, extra = {}) => {
    const response = await fetch(url + endpoint, {
      method, signal: AbortSignal.timeout(10000),
      headers: { authorization: 'Bearer ' + admin, 'x-fusionpanel-tenant-id': bootstrap.tenant_id,
        'content-type': 'application/json', ...extra },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    if (!response.ok) throw new Error(method + ' ' + endpoint + ': ' + response.status);
    return response.status === 204 ? null : response.json();
  };
  const worker = await api('POST', '/v1/nodes/register', { name: 's45-browser-worker' });
  const buildNode = await api('POST', '/v1/nodes/register', { name: 's45-queue-only' });
  for (const node of [worker, buildNode])
    await api('POST', '/v1/nodes/' + node.node_id + '/tenant', { tenant_id: bootstrap.tenant_id });
  const agent = start(path.join(root, 'target/debug/fusionpanel-agent'), [], { env: {
    ...env, FUSIONPANEL_AGENT_MODE: 'http', FUSIONPANEL_API_URL: url,
    FUSIONPANEL_NODE_ID: worker.node_id, FUSIONPANEL_NODE_TOKEN: worker.token,
  } });
  const target = (await api('POST', '/v1/cicd/targets', {
    name: 'S45 browser target', repo_url: 'https://example.invalid/fixture.git', branch: 'main',
    provider: 'github', build_system: 'podman-dockerfile', language: 'static',
    domain: 'build.example.test', webhook_secret: secret(), auto_deploy: false,
  })).target;
  await api('POST', '/v1/cicd/targets/' + target.id + '/webhook-binding', { node_id: buildNode.node_id });
  const browser = start(path.join(root, 'tests/e2e/browser/node_modules/.bin/playwright'), [
    'test', '--config', path.join(here, 'playwright.config.mjs'),
  ], { stdio: 'inherit', env: { ...env, FP_S45_URL: url, FP_S45_USER: user, FP_S45_PASSWORD: password,
    FP_S45_PROJECT: target.id, FP_S45_NODE: worker.node_id, FP_S45_BUILD_NODE: buildNode.node_id } });
  const browserExit = exit(browser);
  await waitFor(() => {
    if (browser.exitCode !== null || agent.exitCode !== null) throw new Error('Browser or agent exited early');
    return existsSync(path.join(dir, 'node-done'));
  }, 'Browser node journey', 150000);
  const agentExit = exit(agent);
  agent.kill('SIGINT');
  await Promise.race([agentExit, new Promise((_, reject) => setTimeout(() => reject(new Error('Agent shutdown timed out')), 10000))]);
  // Create the quota target only after stopping the worker. No host provisioning
  // is claimed or performed in this metadata-only lane.
  const site = (await api('POST', '/v1/websites', {
    kind: 'static', domain: 's45.example.test', document_root: '/srv/fusionpanel/sites/s45.example.test',
  }, { 'idempotency-key': randomUUID() })).site;
  writeFileSync(path.join(dir, 'site.json'), JSON.stringify({ id: site.id }), { mode: 0o600, flag: 'wx' });
  if (await browserExit !== 0) throw new Error('Browser acceptance failed');
} finally {
  for (const child of children.reverse()) if (child.exitCode === null && child.signalCode === null) child.kill();
  await delay();
  for (const child of children) if (child.exitCode === null && child.signalCode === null) child.kill('SIGKILL');
  rmSync(dir, { recursive: true, force: true });
}

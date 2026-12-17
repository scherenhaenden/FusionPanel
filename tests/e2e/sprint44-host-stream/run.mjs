import { execFileSync, spawn } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:net';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

if (process.env.GITHUB_ACTIONS !== 'true' || process.env.RUNNER_ENVIRONMENT !== 'github-hosted' ||
    !process.env.RUNNER_TEMP || process.getuid() === 0)
  throw new Error('Requires a disposable unprivileged GitHub-hosted runner');
const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, '../../..');
const dir = mkdtempSync(path.join(process.env.RUNNER_TEMP, 'fp-s44-host-'));
const children = [];
const secret = () => randomBytes(32).toString('hex');
const user = 's44-admin', password = secret(), admin = secret();
const database = path.join(dir, 'panel.sqlite');
const env = { ...process.env, FP_S44_DIR: dir, FP_S44_DATABASE: database };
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
  run('python3', [path.join(root, 'tests/e2e/sprint44-user/scope.py'), bootstrap.user_id, bootstrap.tenant_id]);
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
  const api = async (method, endpoint, body, bearer = admin) => {
    const response = await fetch(url + endpoint, {
      method, signal: AbortSignal.timeout(10000),
      headers: { authorization: 'Bearer ' + bearer, 'x-fusionpanel-tenant-id': bootstrap.tenant_id,
        'content-type': 'application/json' },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    if (!response.ok) throw new Error(method + ' ' + endpoint + ': ' + response.status);
    return response.status === 204 ? null : response.json();
  };
  const node = await api('POST', '/v1/nodes/register', { name: 's44-stream-fixture' });
  await api('POST', '/v1/nodes/' + node.node_id + '/tenant', { tenant_id: bootstrap.tenant_id });
  const target = (await api('POST', '/v1/cicd/targets', {
    name: 'S44 host stream fixture', repo_url: 'https://example.invalid/fixture.git', branch: 'main',
    provider: 'github', build_system: 'podman-dockerfile', language: 'static',
    domain: 'build.example.test', webhook_secret: secret(), auto_deploy: false,
  })).target;
  await api('POST', '/v1/cicd/targets/' + target.id + '/webhook-binding', { node_id: node.node_id });
  const browser = start(path.join(root, 'tests/e2e/browser/node_modules/.bin/playwright'), [
    'test', '--config', path.join(here, 'playwright.config.mjs'),
  ], { stdio: 'inherit', env: { ...env, FP_S44_API: url, FP_S44_USER: user,
    FP_S44_PASSWORD: password, FP_S44_PROJECT: target.id } });
  const browserExit = exit(browser);
  const queued = await waitFor(async () => {
    if (browser.exitCode !== null) throw new Error('Browser exited before job was queued');
    const jobs = (await api('GET', '/v1/jobs')).jobs;
    return jobs.find(j => j.state === 'queued' && j.payload?.operation === 'build.host' &&
      j.payload?.payload?.project_id === target.id);
  }, 'Browser enqueue', 45000);
  const claim = (await api('POST', '/v1/jobs/claim', { node_id: node.node_id }, node.token)).job;
  if (!claim || claim.id !== queued.id || claim.worker_id !== node.node_id)
    throw new Error('Unexpected claimed job');
  const claimFile = path.join(dir, 'claim.json');
  writeFileSync(claimFile, JSON.stringify(claim), { mode: 0o600, flag: 'wx' });
  const adapter = start('cargo', ['test', '--locked', '--manifest-path', 'crates/agent/Cargo.toml',
    '--lib', 'build_logs::hosted_browser::stream_claimed_compiler', '--', '--ignored', '--exact',
    '--test-threads=1'], { cwd: root, stdio: 'inherit', env: { ...env, FP_S44_API: url,
      FP_S44_NODE: node.node_id, FP_S44_NODE_TOKEN: node.token, FP_S44_TENANT: bootstrap.tenant_id,
      FP_S44_PROJECT: target.id, FP_S44_CLAIM_FILE: claimFile,
      FP_S44_COMPILER_SCRIPT: path.join(here, 'compiler.py') } });
  const adapterCode = await exit(adapter);
  if (adapterCode !== 0) throw new Error('Compiler log adapter failed');
  await api('POST', '/v1/jobs/' + claim.id + '/complete', {
    node_id: node.node_id, claim_epoch: claim.claim_epoch, state: 'failed',
    error_text: 'Fixture compiler failed as expected',
  }, node.token);
  if (await browserExit !== 0) throw new Error('Browser acceptance failed');
  const completed = await api('GET', '/v1/jobs/' + claim.id);
  const logs = (await api('GET', '/v1/jobs/' + claim.id + '/logs')).logs;
  if (completed.job?.state !== 'failed' || !logs.some(l => l.stream === 'stdout' && l.text.includes('FP_STREAM_UPDATE')) ||
      !logs.some(l => l.stream === 'stderr' && l.text.includes('error:')))
    throw new Error('Missing persisted failed job or compiler logs');
} finally {
  for (const child of children.reverse()) if (child.exitCode === null) child.kill();
  await new Promise(resolve => setTimeout(resolve, 300));
  for (const child of children) if (child.exitCode === null) child.kill('SIGKILL');
  rmSync(dir, { recursive: true, force: true });
}

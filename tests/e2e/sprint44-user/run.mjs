import { execFileSync, spawn } from 'node:child_process';
import { randomBytes, randomUUID } from 'node:crypto';
import { mkdtempSync, writeFileSync, rmSync, existsSync } from 'node:fs';
import { createServer } from 'node:net';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

if (process.env.GITHUB_ACTIONS !== 'true' || process.env.RUNNER_ENVIRONMENT !== 'github-hosted')
  throw new Error('Requires a disposable GitHub-hosted runner');
if (!process.env.HOME || !process.env.USER || process.getuid() === 0)
  throw new Error('Requires an unprivileged user');
const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, '../../..');
const dir = mkdtempSync(path.join(process.env.HOME, '.fp-s44-'));
const children = [];
const random = () => randomBytes(24).toString('hex');
const user = 's44-admin', password = random(), token = random();
const database = path.join(dir, 'panel.sqlite');
const env = { ...process.env, FP_S44_DIR: dir, FP_S44_DATABASE: database };
const run = (command, args, extra = {}) => execFileSync(command, args, {
  encoding: 'utf8', timeout: 15000, maxBuffer: 1024 * 1024, env, ...extra,
}).trim();
const start = (command, args, extra = {}) => {
  const child = spawn(command, args, { env, stdio: 'ignore', ...extra });
  children.push(child);
  return child;
};
const freePort = () => new Promise((resolve, reject) => {
  const server = createServer();
  server.once('error', reject);
  server.listen(0, '127.0.0.1', () => {
    const port = server.address().port;
    server.close(error => error ? reject(error) : resolve(port));
  });
});
const waitFor = async (predicate, label, timeout = 30000) => {
  const end = Date.now() + timeout;
  while (Date.now() < end) {
    if (await predicate()) return;
    await new Promise(resolve => setTimeout(resolve, 200));
  }
  throw new Error(label + ' timed out');
};
const cleanup = async () => {
  for (const child of children.reverse()) if (child.exitCode === null) child.kill();
  await new Promise(resolve => setTimeout(resolve, 300));
  for (const child of children) if (child.exitCode === null) child.kill('SIGKILL');
  rmSync(dir, { recursive: true, force: true });
};
try {
  const sshPort = await freePort(), apiPort = await freePort();
  const url = 'http://127.0.0.1:' + apiPort;
  const hostKey = path.join(dir, 'host_key'), identity = path.join(dir, 'client_key');
  run('ssh-keygen', ['-q', '-t', 'ed25519', '-N', '', '-f', hostKey]);
  run('ssh-keygen', ['-q', '-t', 'ed25519', '-N', '', '-f', identity]);
  const { readFileSync } = await import('node:fs');
  writeFileSync(path.join(dir, 'authorized_keys'), readFileSync(identity + '.pub'), { mode: 0o600 });
  writeFileSync(path.join(dir, 'known_hosts'), '[127.0.0.1]:' + sshPort + ' ' + readFileSync(hostKey + '.pub'), { mode: 0o600 });
  writeFileSync(path.join(dir, 'sshd_config'), [
    'Port ' + sshPort, 'ListenAddress 127.0.0.1', 'HostKey ' + hostKey,
    'PidFile ' + path.join(dir, 'sshd.pid'), 'AuthorizedKeysFile ' + path.join(dir, 'authorized_keys'),
    'PasswordAuthentication no', 'KbdInteractiveAuthentication no', 'UsePAM no',
    'PermitRootLogin no', 'AllowUsers ' + process.env.USER, 'StrictModes yes', '',
  ].join('\n'), { mode: 0o600 });
  const sshd = start('/usr/sbin/sshd', ['-D', '-e', '-f', path.join(dir, 'sshd_config')]);
  await waitFor(async () => {
    if (sshd.exitCode !== null) throw new Error('Unprivileged sshd exited');
    try {
      run('/usr/bin/ssh', ['-F', '/dev/null', '-o', 'BatchMode=yes', '-o', 'StrictHostKeyChecking=yes',
        '-o', 'UserKnownHostsFile=' + path.join(dir, 'known_hosts'), '-i', identity,
        '-p', String(sshPort), process.env.USER + '@127.0.0.1', 'true']);
      return true;
    } catch { return false; }
  }, 'SSH authentication');
  const bootstrap = JSON.parse(run(path.join(root, 'target/debug/fusionpanel-cli'), [
    '--json', 'bootstrap', 'operator', '--database-url', database, '--username', user, '--password', password,
  ]));
  run('python3', [path.join(here, 'scope.py'), bootstrap.user_id, bootstrap.tenant_id]);
  const inventory = path.join(dir, 'inventory.json');
  writeFileSync(inventory, '[]', { mode: 0o600 });
  const apiProcess = start(path.join(root, 'target/debug/fusionpanel-api'), [], { env: {
    ...env, FUSIONPANEL_ADMIN_TOKEN: token, FUSIONPANEL_DATABASE_URL: database,
    FUSIONPANEL_FRONTEND_DIR: path.join(root, 'frontend/dist'),
    FUSIONPANEL_LISTEN: '127.0.0.1:' + apiPort, FUSIONPANEL_COOKIE_SECURE: 'false',
    FUSIONPANEL_STREAM_ORIGIN: url, FUSIONPANEL_SSH_INVENTORY: inventory,
    FUSIONPANEL_S44_FIXTURE_DIR: dir, FUSIONPANEL_WEBHOOK_ENCRYPTION_KEY: randomBytes(32).toString('hex'),
  } });
  await waitFor(async () => {
    if (apiProcess.exitCode !== null) throw new Error('API exited');
    try { return (await fetch(url + '/v1/health', { signal: AbortSignal.timeout(1000) })).ok; }
    catch { return false; }
  }, 'API health');
  const api = async (method, endpoint, body, extra = {}) => {
    const response = await fetch(url + endpoint, {
      method, signal: AbortSignal.timeout(10000),
      headers: { authorization: 'Bearer ' + token, 'x-fusionpanel-tenant-id': bootstrap.tenant_id,
        'content-type': 'application/json', ...extra }, body: JSON.stringify(body),
    });
    if (!response.ok) throw new Error(method + ' ' + endpoint + ': ' + response.status);
    return response.json();
  };
  await api('PUT', '/v1/admin/whitelabel', {
    brand_name: 'Sprint 44 Brand', primary_color: '#0ea5e9', custom_domain: '127.0.0.1',
  });
  const site = (await api('POST', '/v1/websites', {
    kind: 'static', domain: 's44.example.test', document_root: '/srv/fusionpanel/sites/s44.example.test',
  }, { 'idempotency-key': randomUUID() })).site;
  writeFileSync(inventory, JSON.stringify([{
    tenant_id: bootstrap.tenant_id, site_id: site.id, host: '127.0.0.1', user: process.env.USER,
    port: sshPort, identity_file: identity, known_hosts: path.join(dir, 'known_hosts'),
  }]));
  const target = (await api('POST', '/v1/cicd/targets', {
    name: 'S44 fixture', repo_url: 'https://example.invalid/fixture.git', branch: 'main',
    provider: 'github', build_system: 'nixpacks', language: 'static',
    domain: 'build.example.test', webhook_secret: random(), auto_deploy: false,
  })).target;
  const build = (await api('POST', '/v1/cicd/targets/' + target.id + '/builds', {
    commit_sha: '0123456789abcdef',
  })).build;
  const compiler = start('python3', [path.join(here, 'build.py'), build.id]);
  await waitFor(() => {
    if (compiler.exitCode !== null) throw new Error('Compiler fixture exited before browser');
    return existsSync(path.join(dir, 'ready'));
  }, 'Compiler fixture');
  const browser = start(path.join(root, 'tests/e2e/browser/node_modules/.bin/playwright'), [
    'test', '--config', path.join(here, 'playwright.config.mjs'),
  ], { stdio: 'inherit', env: { ...env, FP_S44_URL: url, FP_S44_USER: user, FP_S44_PASSWORD: password } });
  const code = await new Promise((resolve, reject) => {
    browser.once('error', reject);
    browser.once('exit', status => resolve(status ?? 1));
  });
  if (code !== 0) throw new Error('Playwright failed: ' + code);
  const compilerCode = compiler.exitCode ?? await new Promise(resolve => compiler.once('exit', resolve));
  if (compilerCode !== 0) throw new Error('Compiler fixture failed');
} finally {
  await cleanup();
}

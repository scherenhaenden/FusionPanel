import { execFileSync, spawn } from 'node:child_process';
import { randomBytes, randomUUID } from 'node:crypto';
import { mkdtempSync, rmSync } from 'node:fs';
import { createServer } from 'node:net';
import path from 'node:path';

if (process.env.GITHUB_ACTIONS !== 'true' || process.env.RUNNER_ENVIRONMENT !== 'github-hosted' ||
    process.getuid() === 0 || !process.env.RUNNER_TEMP)
  throw new Error('Requires an unprivileged GitHub-hosted runner');

process.umask(0o077);
const dir = mkdtempSync(path.join(process.env.RUNNER_TEMP, 'fp-bootstrap-tenant-'));
const db = path.join(dir, 'panel.sqlite');
const bin = process.env.FP_BIN_DIR || 'target/debug';
let api;
try {
  const bootstrap = username => {
    const password = randomBytes(24).toString('hex');
    const result = execFileSync(path.join(bin, 'fusionpanel-cli'), [
      '--json', 'bootstrap', 'operator', '--database-url', db, '--username', username, '--password', password,
    ], { encoding: 'utf8', timeout: 30000 });
    return { ...JSON.parse(result), password };
  };
  const first = bootstrap('operator-one'), second = bootstrap('operator-two');
  if (first.tenant_id === second.tenant_id) throw new Error('Bootstrap tenants must differ');
  const port = await new Promise((resolve, reject) => {
    const server = createServer();
    server.once('error', reject);
    server.listen(0, '127.0.0.1', () => {
      const value = server.address().port;
      server.close(error => error ? reject(error) : resolve(value));
    });
  });
  const url = 'http://127.0.0.1:' + port;
  api = spawn(path.join(bin, 'fusionpanel-api'), [], { stdio: 'ignore', env: {
    ...process.env, FUSIONPANEL_DATABASE_URL: db, FUSIONPANEL_LISTEN: '127.0.0.1:' + port,
    FUSIONPANEL_ADMIN_TOKEN: randomBytes(32).toString('hex'), FUSIONPANEL_COOKIE_SECURE: 'false',
  } });
  let ready = false;
  for (let i = 0; i < 120; i++) {
    if (api.exitCode !== null) throw new Error('API exited before readiness');
    try { ready = (await fetch(url + '/v1/health', { signal: AbortSignal.timeout(1000) })).ok; } catch {}
    if (ready) break;
    await new Promise(resolve => setTimeout(resolve, 500));
  }
  if (!ready) throw new Error('API readiness timed out');
  const login = async operator => {
    const response = await fetch(url + '/v1/auth/login', { method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ username: operator.username, password: operator.password }) });
    if (response.status !== 200) throw new Error('Login failed: ' + response.status);
    const cookie = response.headers.get('set-cookie')?.split(';')[0];
    if (!cookie?.startsWith('SESSION_ID=')) throw new Error('Missing session cookie');
    const me = await fetch(url + '/v1/auth/me', { headers: { cookie } });
    if (me.status !== 200 || (await me.json()).tenant_id !== operator.tenant_id)
      throw new Error('Login selected the wrong tenant');
    return cookie;
  };
  const cookieA = await login(first), cookieB = await login(second);
  const created = await fetch(url + '/v1/websites', { method: 'POST', headers: {
    cookie: cookieA, 'content-type': 'application/json', 'idempotency-key': randomUUID(),
  }, body: JSON.stringify({ kind: 'static', domain: 'tenant-one.example.test',
    document_root: '/srv/fusionpanel/sites/tenant-one.example.test' }) });
  if (created.status !== 202) throw new Error('Website creation failed: ' + created.status);
  const site = (await created.json()).site.id;
  const own = await fetch(url + '/v1/websites/' + site, { headers: { cookie: cookieA } });
  const foreign = await fetch(url + '/v1/websites/' + site, { headers: { cookie: cookieB } });
  const list = await fetch(url + '/v1/websites', { headers: { cookie: cookieB } });
  if (own.status !== 200 || ![403, 404].includes(foreign.status) ||
      list.status !== 200 || (await list.json()).websites.length !== 0)
    throw new Error('Tenant isolation failed: own=' + own.status + ', foreign=' + foreign.status + ', list=' + list.status);
  console.log('Bootstrap login selects each tenant and cross-tenant website access is denied.');
} finally {
  if (api && api.exitCode === null) {
    const exited = new Promise(resolve => api.once('exit', resolve));
    api.kill();
    await Promise.race([exited, new Promise(resolve => setTimeout(resolve, 3000))]);
    if (api.exitCode === null) api.kill('SIGKILL');
  }
  rmSync(dir, { recursive: true, force: true });
}

import { execFileSync, spawn } from 'node:child_process';
import { randomBytes, randomUUID } from 'node:crypto';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

if (process.env.GITHUB_ACTIONS !== 'true' || process.env.RUNNER_ENVIRONMENT !== 'github-hosted') {
  throw new Error('This fixture requires a disposable GitHub-hosted runner');
}
const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, '../../..');
const name = `fp-s44-${randomUUID()}`;
const image = process.env.FP_S44_IMAGE;
if (!image || !/^fp-s44-fixture:[a-z0-9-]+$/.test(image)) throw new Error('Invalid fixture image');
const docker = (args, options = {}) => {
  try {
    return execFileSync('docker', args, {
      encoding: 'utf8', timeout: 60000, maxBuffer: 1024 * 1024, stdio: ['pipe', 'pipe', 'pipe'], ...options,
    }).trim();
  } catch {
    // Docker arguments can contain disposable credentials. Never include them in errors.
    throw new Error('Docker fixture operation failed');
  }
};
const inside = (...args) => docker(['exec', name, ...args]);
const random = () => randomBytes(24).toString('hex');
const user = 's44-admin', password = random(), token = random();
let created = false;
let child;
const cleanup = () => {
  if (created) {
    // Remove only the container bearing this invocation's ownership label.
    try {
      if (docker(['inspect', '-f', '{{ index .Config.Labels "fp.s44.owner" }}', name]) === name)
        docker(['rm', '-f', '-v', name]);
    } catch { console.error('Could not remove the named fixture container'); }
  }
};
for (const signal of ['SIGINT', 'SIGTERM']) process.on(signal, () => {
  child?.kill();
  cleanup();
  process.exit(1);
});

try {
  docker(['run', '-d', '--name', name, '--label', `fp.s44.owner=${name}`,
    '--memory=2g', '--cpus=2', '--pids-limit=256', '--security-opt=no-new-privileges',
    '-p', '127.0.0.1::8080', image]);
  created = true;
  docker(['cp', path.join(root, 'target/debug/fusionpanel-api'), `${name}:/opt/fp-s44/api`]);
  docker(['cp', path.join(root, 'target/debug/fusionpanel-cli'), `${name}:/opt/fp-s44/cli`]);
  docker(['cp', path.join(root, 'target/debug/fusionpanel-agent'), `${name}:/usr/local/bin/fusionpanel-agent`]);
  inside('mkdir', '-p', '/opt/fp-s44/frontend');
  docker(['cp', path.join(root, 'frontend/dist') + '/.', `${name}:/opt/fp-s44/frontend`]);
  docker(['cp', path.join(here, 'sshd_config'), `${name}:/opt/fp-s44/sshd_config`]);
  docker(['cp', path.join(here, 'append.py'), `${name}:/opt/fp-s44/append.py`]);
  docker(['cp', path.join(here, 'scope.py'), `${name}:/opt/fp-s44/scope.py`]);
  inside('sh', '-ec', `
    ssh-keygen -q -t ed25519 -N '' -f /opt/fp-s44/host_key
    ssh-keygen -q -t ed25519 -N '' -f /opt/fp-s44/client_key
    install -d -m 700 -o fpterminal -g fpterminal /home/fpterminal/.ssh
    install -m 600 -o fpterminal -g fpterminal /opt/fp-s44/client_key.pub /home/fpterminal/.ssh/authorized_keys
    printf '[127.0.0.1]:2222 %s\\n' "$(cat /opt/fp-s44/host_key.pub)" > /opt/fp-s44/known_hosts
    chmod 600 /opt/fp-s44/known_hosts
  `);
  docker(['exec', '-d', name, '/usr/sbin/sshd', '-D', '-e', '-f', '/opt/fp-s44/sshd_config']);
  const bootstrap = JSON.parse(inside('/opt/fp-s44/cli', '--json', 'bootstrap', 'operator',
    '--database-url', '/opt/fp-s44/panel.sqlite', '--username', user, '--password', password));
  // Bootstrap creates a global role. The login endpoint selects a tenant from a
  // tenant-scoped binding, so add that binding to this isolated fixture database.
  inside('python3', '/opt/fp-s44/scope.py', bootstrap.user_id, bootstrap.tenant_id);
  const port = docker(['port', name, '8080/tcp']).split(':').at(-1);
  if (!/^\d+$/.test(port)) throw new Error('Invalid mapped port');
  const url = `http://127.0.0.1:${port}`;
  docker(['exec', '-d',
    '-e', `FUSIONPANEL_ADMIN_TOKEN=${token}`,
    '-e', 'FUSIONPANEL_DATABASE_URL=/opt/fp-s44/panel.sqlite',
    '-e', 'FUSIONPANEL_FRONTEND_DIR=/opt/fp-s44/frontend',
    '-e', 'FUSIONPANEL_LISTEN=0.0.0.0:8080',
    '-e', 'FUSIONPANEL_COOKIE_SECURE=false',
    '-e', `FUSIONPANEL_STREAM_ORIGIN=${url}`,
    '-e', 'FUSIONPANEL_SSH_INVENTORY=/opt/fp-s44/inventory.json',
    '-e', `FUSIONPANEL_WEBHOOK_ENCRYPTION_KEY=${randomBytes(32).toString('hex')}`,
    name, '/opt/fp-s44/api']);
  const deadline = Date.now() + 30000;
  let healthy = false;
  while (Date.now() < deadline) {
    try { healthy = (await fetch(`${url}/v1/health`, { signal: AbortSignal.timeout(1000) })).ok; } catch {}
    if (healthy) break;
    await new Promise(resolve => setTimeout(resolve, 300));
  }
  if (!healthy) throw new Error('API did not become healthy');
  const api = async (method, endpoint, body, extra = {}) => {
    const response = await fetch(url + endpoint, {
      method, signal: AbortSignal.timeout(10000),
      headers: { authorization: `Bearer ${token}`, 'x-fusionpanel-tenant-id': bootstrap.tenant_id,
        'content-type': 'application/json', ...extra },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    if (!response.ok) throw new Error(`${method} ${endpoint} returned ${response.status}`);
    return response.json();
  };
  // Run the real HTTP worker as the disposable unprivileged fixture user.
  // Its system.info output is persisted by the API and read through job SSE.
  docker(['exec', '-d', '--user', 'fpterminal',
    '-e', 'FUSIONPANEL_AGENT_MODE=http',
    '-e', 'FUSIONPANEL_API_URL=http://127.0.0.1:8080',
    '-e', `FUSIONPANEL_ADMIN_TOKEN=${token}`,
    '-e', 'FUSIONPANEL_NODE_NAME=s44-fixture-agent',
    name, 'sh', '-ec', 'echo $$ > /tmp/fp-s44-agent.pid; exec /usr/local/bin/fusionpanel-agent']);
  const agentJob = (await api('POST', '/v1/jobs', {
    operation: 'system.info', payload: {},
  }, { 'idempotency-key': randomUUID() })).job;
  let completed = false;
  const jobDeadline = Date.now() + 45000;
  while (Date.now() < jobDeadline) {
    const current = (await api('GET', `/v1/jobs/${agentJob.id}`)).job;
    if (current.state === 'failed' || current.state === 'cancelled')
      throw new Error(`Agent fixture job ended in ${current.state}`);
    if (current.state === 'succeeded') { completed = true; break; }
    await new Promise(resolve => setTimeout(resolve, 300));
  }
  if (!completed) throw new Error('Agent fixture job did not finish');
  inside('sh', '-ec', 'kill "$(cat /tmp/fp-s44-agent.pid)"');
  await api('PUT', '/v1/admin/whitelabel', {
    brand_name: 'Sprint 44 Brand', primary_color: '#0ea5e9', custom_domain: '127.0.0.1',
  });
  const site = (await api('POST', '/v1/websites', {
    kind: 'static', domain: 's44.example.test', document_root: '/srv/fusionpanel/sites/s44.example.test',
  }, { 'idempotency-key': randomUUID() })).site;
  const inventory = JSON.stringify([{
    tenant_id: bootstrap.tenant_id, site_id: site.id, host: '127.0.0.1', user: 'fpterminal',
    port: 2222, identity_file: '/opt/fp-s44/client_key', known_hosts: '/opt/fp-s44/known_hosts',
  }]);
  docker(['exec', '-i', name, 'sh', '-ec',
    'umask 077; cat > /opt/fp-s44/inventory.json'], { input: inventory });
  const target = (await api('POST', '/v1/cicd/targets', {
    name: 'S44 fixture', repo_url: 'https://example.invalid/fixture.git', branch: 'main',
    provider: 'github', build_system: 'nixpacks', language: 'static',
    domain: 'build.example.test', webhook_secret: random(), auto_deploy: false,
  })).target;
  const build = (await api('POST', `/v1/cicd/targets/${target.id}/builds`, {
    commit_sha: '0123456789abcdef',
  })).build;
  const cli = path.join(root, 'tests/e2e/browser/node_modules/.bin/playwright');
  child = spawn(cli, ['test', '--config', path.join(here, 'playwright.config.mjs')], {
    stdio: 'inherit',
    env: { ...process.env, FP_S44_URL: url, FP_S44_USER: user, FP_S44_PASSWORD: password,
      FP_S44_CONTAINER: name, FP_S44_BUILD: build.id, FP_S44_JOB: agentJob.id },
  });
  const code = await new Promise((resolve, reject) => {
    child.once('error', reject);
    child.once('exit', status => resolve(status ?? 1));
  });
  if (code !== 0) throw new Error(`Playwright failed with exit code ${code}`);
} finally {
  cleanup();
}

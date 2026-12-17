import { execFileSync, spawn } from 'node:child_process';
import { createHmac, randomBytes } from 'node:crypto';
import { createServer } from 'node:net';
import fs from 'node:fs';
import path from 'node:path';
import assert from 'node:assert/strict';

if (process.env.GITHUB_ACTIONS !== 'true' || process.env.RUNNER_ENVIRONMENT !== 'github-hosted')
  throw new Error('Requires a disposable GitHub-hosted runner');
for (const name of ['FP_API_BINARY', 'FP_CLI_BINARY', 'FP_S43_SCRATCH', 'FP_S43_GIT_URL',
  'FP_S43_REVISION', 'FP_S43_CA', 'FP_S43_PORT'])
  if (!process.env[name]) throw new Error('Missing fixture input ' + name);

const scratch = process.env.FP_S43_SCRATCH;
const db = path.join(scratch, 'control.sqlite');
const claimFile = path.join(scratch, 'claim.json');
const resultFile = path.join(scratch, 'result.json');
const token = randomBytes(32).toString('hex');
const secret = randomBytes(32).toString('hex');
let server, log;
try {
  const boot = JSON.parse(execFileSync(process.env.FP_CLI_BINARY, ['--json', 'bootstrap', 'operator',
    '--database-url', db, '--username', 'fixture-admin'], { encoding: 'utf8' }));
  const probe = createServer();
  await new Promise((resolve, reject) => probe.once('error', reject).listen(0, '127.0.0.1', resolve));
  const port = probe.address().port;
  await new Promise(resolve => probe.close(resolve));
  log = fs.openSync(path.join(scratch, 'api.log'), 'w', 0o600);
  server = spawn(process.env.FP_API_BINARY, [], { env: { ...process.env,
    FUSIONPANEL_DATABASE_URL: db, FUSIONPANEL_LISTEN: '127.0.0.1:' + port,
    FUSIONPANEL_ADMIN_TOKEN: token, FUSIONPANEL_WEBHOOK_ENCRYPTION_KEY: randomBytes(32).toString('hex')
  }, stdio: ['ignore', log, log] });
  const base = 'http://127.0.0.1:' + port;
  let ready = false;
  for (let i = 0; i < 60; i++) {
    if (server.exitCode !== null) throw new Error('API exited');
    try { if ((await fetch(base + '/v1/health')).ok) { ready = true; break; } } catch {}
    await new Promise(resolve => setTimeout(resolve, 500));
  }
  assert.ok(ready, 'API readiness');
  const admin = { Authorization: 'Bearer ' + token, 'X-FusionPanel-Tenant-ID': boot.tenant_id,
    'Content-Type': 'application/json' };
  const send = (url, body, headers = admin, method = 'POST') => fetch(base + url, {
    method, headers, body: body === undefined ? undefined : JSON.stringify(body)
  });
  const targetResponse = await send('/v1/cicd/targets', {
    name: 'live podman fixture', repo_url: process.env.FP_S43_GIT_URL, branch: 'main',
    provider: 'github', build_system: 'podman-dockerfile', language: 'static',
    domain: 'preview.example.test', webhook_secret: secret, auto_deploy: true
  });
  assert.equal(targetResponse.status, 201);
  const target = (await targetResponse.json()).target;
  const registration = await send('/v1/nodes/register', { name: 'fixture-node' });
  assert.equal(registration.status, 201);
  const node = await registration.json();
  assert.equal((await send('/v1/nodes/' + node.node_id + '/tenant', { tenant_id: boot.tenant_id })).status, 200);
  assert.equal((await send('/v1/cicd/targets/' + target.id + '/webhook-binding', { node_id: node.node_id })).status, 200);
  const body = JSON.stringify({ after: process.env.FP_S43_REVISION, ref: 'refs/heads/main',
    pr_number: 42, create_preview: true });
  const signature = 'sha256=' + createHmac('sha256', secret).update(body).digest('hex');
  const webhook = sig => fetch(base + '/v1/cicd/webhooks/' + target.id, {
    method: 'POST', body, headers: { 'Content-Type': 'application/json', 'X-Hub-Signature-256': sig,
      traceparent: '00-12345678901234567890123456789012-1234567890123456-01' }
  });
  assert.equal((await webhook('sha256=' + '0'.repeat(64))).status, 401);
  const accepted = await webhook(signature);
  assert.equal(accepted.status, 202);
  const intent = await accepted.json();
  const replay = await webhook(signature);
  assert.equal(replay.status, 200);
  assert.equal((await replay.json()).job_id, intent.job_id);
  const nodeHeaders = { Authorization: 'Bearer ' + node.token, 'Content-Type': 'application/json' };

  async function claim(expectedId) {
    const response = await send('/v1/jobs/claim', { node_id: node.node_id }, nodeHeaders);
    assert.equal(response.status, 200);
    const job = (await response.json()).job;
    assert.equal(job.id, expectedId);
    return job;
  }
  async function execute(job) {
    fs.writeFileSync(claimFile, JSON.stringify(job), { mode: 0o600 });
    if (fs.existsSync(resultFile)) fs.unlinkSync(resultFile);
    const child = spawn('cargo', ['test', '--locked', '--manifest-path', 'crates/agent/Cargo.toml', '--lib',
      'build_runtime::hosted_webhook_tests::execute_claimed_preview', '--', '--ignored', '--exact',
      '--test-threads=1'], { stdio: 'inherit', env: { ...process.env,
      FP_S43_CLAIM_FILE: claimFile, FP_S43_RESULT_FILE: resultFile, FP_S43_TENANT: boot.tenant_id,
      FP_S43_NODE: node.node_id, FP_S43_PROJECT: target.id } });
    const exited = new Promise((resolve, reject) => {
      child.once('error', reject);
      child.once('exit', code => resolve(code));
    });
    const deadline = Date.now() + 480000;
    try {
      while (true) {
        let timer;
        const status = await Promise.race([exited, new Promise(resolve => {
          timer = setTimeout(() => resolve('renew'), 30000);
        })]);
        clearTimeout(timer);
        if (status !== 'renew') { assert.equal(status, 0); break; }
        assert.ok(Date.now() < deadline, 'fixture execution timed out');
        const renewal = await send('/v1/jobs/' + job.id + '/logs', {
          node_id: node.node_id, stream: 'system', text: 'Hosted fixture lease renewal'
        }, nodeHeaders);
        assert.equal(renewal.status, 201);
      }
    } finally {
      if (child.exitCode === null) child.kill('SIGTERM');
    }
    return JSON.parse(fs.readFileSync(resultFile, 'utf8'));
  }
  async function complete(job, result) {
    const response = await send('/v1/jobs/' + job.id + '/complete', {
      node_id: node.node_id, claim_epoch: job.claim_epoch, state: 'succeeded', result
    }, nodeHeaders);
    assert.equal(response.status, 204);
  }
  const job = await claim(intent.job_id);
  const built = await execute(job);
  assert.match(built.image_id, /^sha256:[0-9a-f]{64}$/);
  assert.equal(built.preview_running, true);
  const preview = await fetch('http://127.0.0.1:' + process.env.FP_S43_PORT + '/');
  assert.equal(preview.status, 200);
  assert.equal(await preview.text(), 'podman-preview');
  await complete(job, built);
  const list = await (await fetch(base + '/v1/cicd/previews', { headers: admin })).json();
  assert.equal(list.previews.find(p => p.id === intent.request_id)?.status, 'active');
  const cleanup = await send('/v1/cicd/previews/' + intent.request_id, undefined, admin, 'DELETE');
  assert.equal(cleanup.status, 200);
  const cleanupJob = await claim((await cleanup.json()).job_id);
  const removed = await execute(cleanupJob);
  assert.equal(removed.preview_removed, true);
  await complete(cleanupJob, removed);
  const after = await (await fetch(base + '/v1/cicd/previews', { headers: admin })).json();
  assert.equal(after.previews.find(p => p.id === intent.request_id)?.status, 'cleaned_up');
  console.log('PASS signed webhook, claimed payload, real Git/Podman HTTP preview and cleanup');
} finally {
  if (server && server.exitCode === null) {
    server.kill('SIGTERM');
    await new Promise(resolve => {
      const timer = setTimeout(() => { server.kill('SIGKILL'); resolve(); }, 5000);
      server.once('exit', () => { clearTimeout(timer); resolve(); });
    });
  }
  if (log !== undefined) fs.closeSync(log);
}

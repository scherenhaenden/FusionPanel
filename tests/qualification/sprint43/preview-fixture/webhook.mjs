import { execFileSync, spawn } from 'node:child_process';
import { createHmac, randomBytes } from 'node:crypto';
import { createServer } from 'node:net';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import assert from 'node:assert/strict';

if (process.env.GITHUB_ACTIONS !== 'true' || process.env.RUNNER_ENVIRONMENT !== 'github-hosted')
  throw new Error('Requires a disposable GitHub-hosted runner');
const api = process.env.FP_API_BINARY;
const cli = process.env.FP_CLI_BINARY;
if (!api || !cli) throw new Error('Missing compiled binaries');
const scratch = fs.mkdtempSync(path.join(process.env.RUNNER_TEMP || os.tmpdir(), 'fp-s43-webhook-'));
const db = path.join(scratch, 'control.db');
const token = randomBytes(32).toString('hex');
const secret = randomBytes(32).toString('hex');
let child;
let log;
try {
  const boot = JSON.parse(execFileSync(cli, ['--json', 'bootstrap', 'operator', '--database-url', db,
    '--username', 'fixture-admin', '--password', randomBytes(24).toString('hex')], { encoding: 'utf8' }));
  const probe = createServer();
  await new Promise((resolve, reject) => probe.once('error', reject).listen(0, '127.0.0.1', resolve));
  const port = probe.address().port;
  await new Promise(resolve => probe.close(resolve));
  log = fs.openSync(path.join(scratch, 'api.log'), 'w', 0o600);
  child = spawn(api, [], { env: { ...process.env, FUSIONPANEL_DATABASE_URL: db,
    FUSIONPANEL_LISTEN: '127.0.0.1:' + port, FUSIONPANEL_ADMIN_TOKEN: token,
    FUSIONPANEL_WEBHOOK_ENCRYPTION_KEY: randomBytes(32).toString('hex') }, stdio: ['ignore', log, log] });
  const base = 'http://127.0.0.1:' + port;
  let ready = false;
  for (let i = 0; i < 60; i++) {
    if (child.exitCode !== null) throw new Error('API exited before readiness');
    try { if ((await fetch(base + '/v1/health')).ok) { ready = true; break; } } catch {}
    await new Promise(resolve => setTimeout(resolve, 500));
  }
  assert.ok(ready, 'API readiness');
  const admin = { Authorization: 'Bearer ' + token, 'X-FusionPanel-Tenant-ID': boot.tenant_id,
    'Content-Type': 'application/json' };
  const create = await fetch(base + '/v1/cicd/targets', { method: 'POST', headers: admin,
    body: JSON.stringify({ name: 'fixture', repo_url: 'https://example.invalid/fixture.git',
      branch: 'main', provider: 'github', build_system: 'nixpacks', language: 'static',
      domain: 'preview.example.test', webhook_secret: secret, auto_deploy: false }) });
  assert.equal(create.status, 201);
  const target = (await create.json()).target;
  assert.equal(target.webhook_secret, undefined);
  const body = JSON.stringify({ after: '0123456789abcdef0123456789abcdef01234567',
    ref: 'refs/heads/main', pr_number: 42, create_preview: true });
  const url = base + '/v1/cicd/webhooks/' + target.id;
  const post = signature => fetch(url, { method: 'POST', body,
    headers: { 'Content-Type': 'application/json', 'X-Hub-Signature-256': signature } });
  assert.equal((await post('sha256=' + '0'.repeat(64))).status, 401);
  const signed = await post('sha256=' + createHmac('sha256', secret).update(body).digest('hex'));
  assert.equal(signed.status, 202);
  const result = await signed.json();
  assert.equal(result.build.trigger_source, 'webhook');
  assert.equal(result.build.status, 'succeeded');
  assert.equal(result.preview.build_id, result.build.id);
  assert.equal(result.preview.pr_number, 42);
  const list = await fetch(base + '/v1/cicd/previews', { headers: admin });
  assert.equal(list.status, 200);
  assert.ok((await list.json()).previews.some(p => p.id === result.preview.id));
  const clean = await fetch(base + '/v1/cicd/previews/' + result.preview.id, { method: 'DELETE', headers: admin });
  assert.equal(clean.status, 200);
  assert.equal((await clean.json()).preview.status, 'cleaned_up');
  console.log('Real API webhook signature, preview metadata and cleanup verified. Build execution remains simulated.');
} finally {
  if (child && child.exitCode === null) {
    child.kill('SIGTERM');
    await new Promise(resolve => {
      const timer = setTimeout(() => { child.kill('SIGKILL'); }, 5000);
      child.once('exit', () => { clearTimeout(timer); resolve(); });
    });
  }
  if (log !== undefined) fs.closeSync(log);
  fs.rmSync(scratch, { recursive: true, force: true });
}

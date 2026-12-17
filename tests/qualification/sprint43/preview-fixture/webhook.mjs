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
    '--username', 'fixture-admin'], { encoding: 'utf8' }));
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
  const send = (url, body, headers = admin) => fetch(base + url, {
    method: 'POST', headers, body: JSON.stringify(body),
  });
  const create = await send('/v1/cicd/targets', { name: 'fixture', repo_url: 'https://example.invalid/fixture.git',
    branch: 'main', provider: 'github', build_system: 'nixpacks', language: 'static',
    domain: 'preview.example.test', webhook_secret: secret, auto_deploy: true });
  assert.equal(create.status, 201);
  const target = (await create.json()).target;
  const body = JSON.stringify({ after: '0123456789abcdef0123456789abcdef01234567',
    ref: 'refs/heads/main', pr_number: 42, create_preview: true });
  const url = base + '/v1/cicd/webhooks/' + target.id;
  const traceparent = '00-12345678901234567890123456789012-1234567890123456-01';
  const post = (signature, trace = traceparent) => fetch(url, { method: 'POST', body,
    headers: { 'Content-Type': 'application/json', 'X-Hub-Signature-256': signature, traceparent: trace } });
  const signature = 'sha256=' + createHmac('sha256', secret).update(body).digest('hex');
  assert.equal((await post('sha256=' + '0'.repeat(64))).status, 401);
  assert.equal((await post(signature)).status, 409);
  const registration = await send('/v1/nodes/register', { name: 'fixture-node' });
  assert.equal(registration.status, 201);
  const node = await registration.json();
  assert.equal((await send('/v1/nodes/' + node.node_id + '/tenant', { tenant_id: boot.tenant_id })).status, 200);
  assert.equal((await send('/v1/cicd/targets/' + target.id + '/webhook-binding', { node_id: node.node_id })).status, 200);
  assert.equal((await post(signature, 'invalid')).status, 400);
  const signed = await post(signature);
  assert.equal(signed.status, 202);
  const result = await signed.json();
  assert.equal(result.execution_mode, 'host');
  const duplicate = await post(signature, '00-abcdefabcdefabcdefabcdefabcdefab-abcdefabcdefabcd-01');
  assert.equal(duplicate.status, 200);
  assert.equal((await duplicate.json()).job_id, result.job_id);
  const status = await fetch(base + '/v1/cicd/targets/' + target.id + '/executions/' + result.job_id, { headers: admin });
  assert.equal((await status.json()).state, 'queued');
  const nodeHeaders = { Authorization: 'Bearer ' + node.token, 'Content-Type': 'application/json' };
  const claim = await send('/v1/jobs/claim', { node_id: node.node_id }, nodeHeaders);
  const job = (await claim.json()).job;
  assert.equal(job.id, result.job_id);
  assert.equal(job.payload.payload.action.kind, 'build_preview');
  assert.equal(job.payload.payload.traceparent, traceparent);
  assert.equal(job.payload.payload.action.preview_id, result.request_id);
  // A node reports failure, so no preview may be created. This is a control-plane
  // boundary test and does not qualify the external builder or a running preview.
  const failed = await send('/v1/jobs/' + job.id + '/complete', {
    node_id: node.node_id, state: 'failed', claim_epoch: job.claim_epoch, error_text: 'Fixture: builder unavailable',
  }, nodeHeaders);
  assert.equal(failed.status, 204);
  const list = await fetch(base + '/v1/cicd/previews', { headers: admin });
  assert.equal(list.status, 200);
  assert.equal((await list.json()).previews.length, 0);
  const builds = await fetch(base + '/v1/cicd/builds', { headers: admin });
  assert.equal((await builds.json()).builds[0].status, 'failed');
  const manualTargetResponse = await send('/v1/cicd/targets', {
    name: 'manual podman fixture', repo_url: 'https://example.invalid/fixture.git',
    branch: 'main', provider: 'github', build_system: 'podman-dockerfile', language: 'static',
    domain: 'manual.example.test', webhook_secret: secret, auto_deploy: false,
  });
  assert.equal(manualTargetResponse.status, 201);
  const manualTarget = (await manualTargetResponse.json()).target;
  const manualPath = '/v1/cicd/targets/' + manualTarget.id + '/builds';
  const revision = 'abcdef0123456789abcdef0123456789abcdef01';
  assert.equal((await send(manualPath, { commit_sha: revision })).status, 409);
  assert.equal((await send('/v1/cicd/targets/' + manualTarget.id + '/webhook-binding',
    { node_id: node.node_id })).status, 200);
  assert.equal((await send(manualPath, { commit_sha: 'abc1234' })).status, 400);
  assert.equal((await send(manualPath, { commit_sha: revision, build_system: 'nixpacks' })).status, 400);
  const manual = await send(manualPath, { commit_sha: revision });
  assert.equal(manual.status, 202);
  const accepted = await manual.json();
  assert.equal(accepted.execution_mode, 'host');
  const repeated = await send(manualPath, { commit_sha: revision });
  assert.equal(repeated.status, 200);
  assert.equal((await repeated.json()).job_id, accepted.job_id);
  const manualClaim = await send('/v1/jobs/claim', { node_id: node.node_id }, nodeHeaders);
  const manualJob = (await manualClaim.json()).job;
  assert.equal(manualJob.id, accepted.job_id);
  assert.equal(manualJob.payload.payload.action.kind, 'build');
  assert.equal(manualJob.payload.payload.build_system, 'podman-dockerfile');
  assert.equal((await send('/v1/jobs/' + manualJob.id + '/complete', {
    node_id: node.node_id, state: 'failed', claim_epoch: manualJob.claim_epoch,
    error_text: 'Fixture: builder unavailable',
  }, nodeHeaders)).status, 204);
  const manualBuilds = await (await fetch(base + '/v1/cicd/builds?target_id=' + manualTarget.id,
    { headers: admin })).json();
  assert.equal(manualBuilds.builds[0].trigger_source, 'manual_push');
  assert.equal(manualBuilds.builds[0].status, 'failed');
  console.log('Signed webhook and manual host routing, deduplication and failed-build persistence verified.');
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

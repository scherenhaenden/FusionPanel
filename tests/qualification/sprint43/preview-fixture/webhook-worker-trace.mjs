import { execFileSync, spawn } from 'node:child_process';
import { createHmac, randomBytes } from 'node:crypto';
import { createServer } from 'node:http';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import assert from 'node:assert/strict';

if (process.env.GITHUB_ACTIONS !== 'true' || process.env.RUNNER_ENVIRONMENT !== 'github-hosted')
  throw new Error('Requires a disposable GitHub-hosted runner');
for (const name of ['FP_API_BINARY', 'FP_CLI_BINARY', 'FP_AGENT_BINARY'])
  if (!process.env[name]) throw new Error('Missing fixture input ' + name);

const scratch = fs.mkdtempSync(path.join(process.env.RUNNER_TEMP || os.tmpdir(), 'fp-s43-worker-'));
const db = path.join(scratch, 'control.sqlite');
const token = randomBytes(32).toString('hex');
const secret = randomBytes(32).toString('hex');
const children = [], logs = [], spans = [];
const collector = createServer((req, res) => {
  if (req.method !== 'POST' || req.url !== '/v1/traces') { res.writeHead(404).end(); return; }
  let size = 0, chunks = [];
  req.on('data', chunk => {
    size += chunk.length;
    if (size > 65536) req.destroy();
    else chunks.push(chunk);
  });
  req.on('end', () => {
    try {
      spans.push({ traceparent: req.headers.traceparent, body: JSON.parse(Buffer.concat(chunks).toString()) });
      res.writeHead(200, { 'Content-Type': 'application/json' }).end('{}');
    } catch { res.writeHead(400).end(); }
  });
});
const listen = server => new Promise((resolve, reject) =>
  server.once('error', reject).listen(0, '127.0.0.1', resolve));
const pause = ms => new Promise(resolve => setTimeout(resolve, ms));
function start(binary, env, name) {
  const fd = fs.openSync(path.join(scratch, name + '.log'), 'w', 0o600);
  logs.push(fd);
  const child = spawn(binary, [], { env, stdio: ['ignore', fd, fd] });
  children.push(child);
  return child;
}
async function stop(child) {
  if (child.exitCode !== null || child.signalCode !== null) return;
  child.kill('SIGTERM');
  await new Promise(resolve => {
    const timer = setTimeout(() => child.kill('SIGKILL'), 5000);
    child.once('exit', () => { clearTimeout(timer); resolve(); });
  });
}
try {
  await listen(collector);
  const endpoint = 'http://127.0.0.1:' + collector.address().port;
  const boot = JSON.parse(execFileSync(process.env.FP_CLI_BINARY, ['--json', 'bootstrap', 'operator',
    '--database-url', db, '--username', 'fixture-admin'], { encoding: 'utf8' }));
  const probe = createServer();
  await listen(probe);
  const port = probe.address().port;
  await new Promise(resolve => probe.close(resolve));
  const base = 'http://127.0.0.1:' + port;
  const api = start(process.env.FP_API_BINARY, { ...process.env, FUSIONPANEL_DATABASE_URL: db,
    FUSIONPANEL_LISTEN: '127.0.0.1:' + port, FUSIONPANEL_ADMIN_TOKEN: token,
    FUSIONPANEL_WEBHOOK_ENCRYPTION_KEY: randomBytes(32).toString('hex') }, 'api');
  let ready = false;
  for (let i = 0; i < 60; i++) {
    if (api.exitCode !== null) throw new Error('API exited');
    try { if ((await fetch(base + '/v1/health')).ok) { ready = true; break; } } catch {}
    await pause(500);
  }
  assert.ok(ready, 'API readiness');
  const admin = { Authorization: 'Bearer ' + token, 'X-FusionPanel-Tenant-ID': boot.tenant_id,
    'Content-Type': 'application/json' };
  const send = (url, body) => fetch(base + url, { method: 'POST', headers: admin, body: JSON.stringify(body) });
  const created = await send('/v1/cicd/targets', {
    name: 'worker trace fixture', repo_url: 'https://example.invalid/fixture.git',
    branch: 'main', provider: 'github', build_system: 'podman-dockerfile', language: 'static',
    domain: 'preview.example.test', webhook_secret: secret, auto_deploy: true
  });
  assert.equal(created.status, 201);
  const target = (await created.json()).target;
  const registration = await send('/v1/nodes/register', { name: 'trace-worker' });
  assert.equal(registration.status, 201);
  const node = await registration.json();
  assert.equal((await send('/v1/nodes/' + node.node_id + '/tenant', { tenant_id: boot.tenant_id })).status, 200);
  assert.equal((await send('/v1/cicd/targets/' + target.id + '/webhook-binding', { node_id: node.node_id })).status, 200);

  // Deliberately unavailable inventory makes the production worker fail closed.
  const agentEnv = { ...process.env, FUSIONPANEL_AGENT_MODE: 'http', FUSIONPANEL_API_URL: base,
    FUSIONPANEL_NODE_ID: node.node_id, FUSIONPANEL_NODE_TOKEN: node.token,
    FUSIONPANEL_BUILD_INVENTORY: path.join(scratch, 'missing-inventory.json'),
    FUSIONPANEL_OTLP_ENDPOINT: endpoint };
  delete agentEnv.FUSIONPANEL_ADMIN_TOKEN;
  const agent = start(process.env.FP_AGENT_BINARY, agentEnv, 'agent');
  const traceId = '12345678901234567890123456789012', parentId = '1234567890123456';
  const traceparent = '00-' + traceId + '-' + parentId + '-01';
  const body = JSON.stringify({ after: '0123456789abcdef0123456789abcdef01234567',
    ref: 'refs/heads/main', pr_number: 42, create_preview: true });
  const signature = 'sha256=' + createHmac('sha256', secret).update(body).digest('hex');
  const webhook = sig => fetch(base + '/v1/cicd/webhooks/' + target.id, { method: 'POST', body,
    headers: { 'Content-Type': 'application/json', 'X-Hub-Signature-256': sig, traceparent } });
  assert.equal((await webhook('sha256=' + '0'.repeat(64))).status, 401);
  const accepted = await webhook(signature);
  assert.equal(accepted.status, 202);
  const intent = await accepted.json();
  const replay = await webhook(signature);
  assert.equal(replay.status, 200);
  assert.equal((await replay.json()).job_id, intent.job_id);
  let job;
  for (let i = 0; i < 120; i++) {
    if (agent.exitCode !== null) throw new Error('Agent exited');
    const response = await fetch(base + '/v1/jobs/' + intent.job_id, { headers: admin });
    assert.equal(response.status, 200);
    job = (await response.json()).job;
    if (['succeeded', 'failed', 'cancelled'].includes(job.state)) break;
    await pause(500);
  }
  assert.equal(job.state, 'failed');
  assert.equal(job.worker_id, node.node_id);
  assert.match(job.error_text, /inventory/i);
  assert.equal(spans.length, 1, 'one real OTLP export for the idempotent job');
  const span = spans[0].body.resourceSpans[0].scopeSpans[0].spans[0];
  assert.equal(span.name, 'build.host');
  assert.equal(span.traceId, traceId);
  assert.equal(span.parentSpanId, parentId);
  assert.equal(span.status.code, 2);
  assert.equal(spans[0].traceparent, '00-' + traceId + '-' + span.spanId + '-01');
  const previews = await (await fetch(base + '/v1/cicd/previews', { headers: admin })).json();
  assert.equal(previews.previews.length, 0);
  console.log('PASS real signed webhook → worker rejection → linked OTLP error; no preview created');
} finally {
  for (const child of children.reverse()) await stop(child);
  collector.closeAllConnections();
  await new Promise(resolve => collector.close(resolve));
  for (const fd of logs) fs.closeSync(fd);
  fs.rmSync(scratch, { recursive: true, force: true });
}

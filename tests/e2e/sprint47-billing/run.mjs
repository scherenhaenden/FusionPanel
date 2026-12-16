import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { createHmac, randomBytes, randomUUID } from 'node:crypto';
import { mkdtempSync, rmSync } from 'node:fs';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import path from 'node:path';

if (process.env.GITHUB_ACTIONS !== 'true' || process.env.RUNNER_ENVIRONMENT !== 'github-hosted'
    || process.getuid() === 0)
  throw new Error('Requires an unprivileged GitHub-hosted runner');

process.umask(0o077);
const dir = mkdtempSync(path.join(tmpdir(), 'fp-s47-billing-'));
const database = path.join(dir, 'panel.sqlite');
const secret = randomBytes(32).toString('hex'), token = randomBytes(32).toString('hex');
const children = [];
const port = await new Promise((resolve, reject) => {
  const server = createServer();
  server.once('error', reject);
  server.listen(0, '127.0.0.1', () => {
    const p = server.address().port;
    server.close(err => err ? reject(err) : resolve(p));
  });
});
const url = 'http://127.0.0.1:' + port;
const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));
const waitFor = async (check, label, timeout = 20000) => {
  const deadline = Date.now() + timeout;
  while (Date.now() < deadline) {
    if (await check()) return;
    await sleep(200);
  }
  throw new Error(label + ' timed out');
};
let app;
async function start() {
  app = spawn('target/debug/fusionpanel-api', [], {
    env: { ...process.env, FUSIONPANEL_DATABASE_URL: database, FUSIONPANEL_LISTEN: '127.0.0.1:' + port,
      FUSIONPANEL_ADMIN_TOKEN: token, FUSIONPANEL_STRIPE_WEBHOOK_SECRET: secret,
      FUSIONPANEL_WEBHOOK_ENCRYPTION_KEY: randomBytes(32).toString('hex') },
    stdio: 'ignore',
  });
  children.push(app);
  await waitFor(async () => {
    if (app.exitCode !== null) throw new Error('API exited');
    try { return (await fetch(url + '/v1/health', { signal: AbortSignal.timeout(1000) })).ok; }
    catch { return false; }
  }, 'API readiness');
}
async function stop() {
  if (app.exitCode !== null) return;
  const exited = new Promise(resolve => app.once('exit', resolve));
  app.kill();
  await Promise.race([exited, sleep(3000)]);
  if (app.exitCode === null) { app.kill('SIGKILL'); await exited; }
}
try {
  const bootstrap = JSON.parse(execFileSync('target/debug/fusionpanel-cli', [
    '--json', 'bootstrap', 'operator', '--database-url', database, '--username', 'billing-admin',
    '--password', randomBytes(24).toString('hex'),
  ], { encoding: 'utf8', timeout: 30000 }));
  const tenant = bootstrap.tenant_id;
  async function api(method, endpoint, body, expected = 200, tenantId = tenant) {
    const response = await fetch(url + endpoint, { method, signal: AbortSignal.timeout(10000),
      headers: { authorization: 'Bearer ' + token, 'x-fusionpanel-tenant-id': tenantId,
        'content-type': 'application/json' },
      ...(body === undefined ? {} : { body: JSON.stringify(body) }) });
    assert.equal(response.status, expected, method + ' ' + endpoint);
    return response.json();
  }
  async function webhook(event, valid = true, expected = 200) {
    const body = JSON.stringify(event), timestamp = Math.floor(Date.now() / 1000);
    const signature = valid ? createHmac('sha256', secret).update(timestamp + '.' + body).digest('hex') : '00'.repeat(32);
    const response = await fetch(url + '/v1/billing/webhooks/stripe', {
      method: 'POST', signal: AbortSignal.timeout(10000),
      headers: { 'stripe-signature': 't=' + timestamp + ',v1=' + signature, 'content-type': 'application/json' }, body,
    });
    assert.equal(response.status, expected, 'signed webhook');
    return response.json();
  }
  await start();
  const reseller = (await api('POST', '/v1/admin/resellers', { name: 'Billing fixture',
    contact_email: 'billing@example.test', max_sites: 10, max_databases: 10, disk_gb: 10, bandwidth_gb: 10 }, 201)).reseller.id;
  const plan = randomUUID(), base = '/v1/billing/resellers/' + reseller;
  await api('PUT', '/v1/billing/plans/' + plan, { id: plan, name: 'Fixture', currency: 'EUR',
    grace_seconds: 4, rates: { sites: 125 } });
  await api('PUT', base + '/subscription', { plan_id: plan });
  const now = Math.floor(Date.now() / 1000);
  const event = { source_key: 'usage-1', meter: 'sites', quantity: 2, occurred: now - 120 };
  assert.equal((await api('POST', base + '/usage', event)).created, true);
  assert.equal((await api('POST', base + '/usage', event)).created, false);
  const period = { start: now - 180, end: now - 60 };
  const invoice = (await api('POST', base + '/invoices', period)).invoice;
  assert.equal(invoice.total, 250);
  assert.equal((await api('POST', base + '/invoices', period)).invoice.id, invoice.id);
  const invoiceUrl = '/v1/billing/invoices/' + invoice.id;
  await api('GET', invoiceUrl, undefined, 404, randomUUID());
  const makeEvent = (id, type, amount = 250) => ({ id, type, data: { object: {
    amount_due: amount, currency: 'eur', metadata: { fusionpanel_invoice_id: invoice.id },
  } } });
  const failure = makeEvent('evt-failure', 'invoice.payment_failed');
  await webhook(failure, false, 401);
  assert.equal((await webhook(failure)).applied, true);
  assert.equal((await webhook(failure)).applied, false);
  await webhook(makeEvent('evt-failure', 'invoice.payment_failed', 251), true, 409);
  assert.equal((await api('GET', base + '/subscription')).subscription.status, 'grace');
  // Wait for the real grace deadline, then restart to trigger the actual scheduler.
  const failed = (await api('GET', invoiceUrl)).invoice;
  assert.ok(failed.grace_until);
  await sleep(Math.max(0, failed.grace_until * 1000 - Date.now()) + 1100);
  await stop();
  await start();
  await waitFor(async () => (await api('GET', base + '/subscription')).subscription.status === 'suspended',
    'billing suspension');
  const resellerStatus = async () => (await api('GET', '/v1/admin/resellers')).resellers.find(r => r.id === reseller)?.status;
  assert.equal(await resellerStatus(), 'suspended');
  // Administrative updates cannot bypass an outstanding billing suspension.
  await api('PUT', '/v1/admin/resellers/' + reseller, { name: 'Billing fixture',
    contact_email: 'billing@example.test', max_sites: 10, max_databases: 10,
    disk_gb: 10, bandwidth_gb: 10, status: 'active' }, 409);
  await api('DELETE', '/v1/admin/resellers/' + reseller, undefined, 409);

  // A replay after process restart is still deduplicated by the persistent ledger.
  assert.equal((await webhook(failure)).applied, false);
  const paid = makeEvent('evt-paid', 'invoice.paid');
  assert.equal((await webhook(paid)).applied, true);
  assert.equal((await webhook(paid)).applied, false);
  assert.equal((await api('GET', base + '/subscription')).subscription.status, 'active');
  assert.equal(await resellerStatus(), 'active');
  assert.equal((await api('GET', invoiceUrl)).invoice.status, 'paid');
  await webhook(makeEvent('evt-late', 'invoice.payment_failed'));
  await stop();
  await start();
  assert.equal((await api('GET', invoiceUrl)).invoice.status, 'paid');
  assert.equal((await api('GET', base + '/subscription')).subscription.status, 'active');
  const actions = (await api('GET', base + '/audit')).audit.map(entry => entry.action);
  for (const action of ['usage.recorded', 'invoice.created', 'payment.failed', 'subscription.grace',
    'subscription.suspended', 'payment.paid', 'subscription.reactivated', 'payment.ignored'])
    assert.ok(actions.includes(action), 'Missing audit action ' + action);
  console.log('Persistent HTTP billing cycle, signed webhook replay, grace, suspension and recovery passed.');
} finally {
  if (app && app.exitCode === null) await stop();
  rmSync(dir, { recursive: true, force: true });
}

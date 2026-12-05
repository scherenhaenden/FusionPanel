import { test, expect } from '../browser/node_modules/@playwright/test/index.mjs';

const apiUrl = process.env.FUSIONPANEL_API_URL;
const adminUser = process.env.FUSIONPANEL_ADMIN_USER || 'nodeadmin';
const adminPassword = process.env.FUSIONPANEL_ADMIN_PASSWORD || 'S17NodePass!';
const nodeAId = process.env.FUSIONPANEL_NODE_A_ID;
const nodeAToken = process.env.FUSIONPANEL_NODE_A_TOKEN;
const nodeBId = process.env.FUSIONPANEL_NODE_B_ID;
const nodeBToken = process.env.FUSIONPANEL_NODE_B_TOKEN;

test('Sprint 17 Two-Node Failure Recovery E2E: drain, stale epoch fence, reconcile/retry, revoke', async ({ page, request }) => {
  test.setTimeout(120_000);
  await page.goto('/login');
  await page.getByPlaceholder('Username').fill(adminUser);
  await page.getByPlaceholder('Password').fill(adminPassword);
  await page.getByRole('button', { name: /sign in/i }).click();
  await expect(page).toHaveURL(/\/$/);

  await page.getByRole('link', { name: 'Nodes' }).click();
  await expect(page).toHaveURL(/\/nodes$/);
  await expect(page.getByText('node-alpha')).toBeVisible();
  await expect(page.getByText('node-beta')).toBeVisible();

  // Drain node-alpha via UI
  const alphaRow = page.locator('tr', { hasText: 'node-alpha' });
  await alphaRow.getByRole('button', { name: 'Drain' }).click();
  await expect(alphaRow.getByText('drained')).toBeVisible();

  // Enqueue a job via Jobs UI
  await page.getByRole('link', { name: 'Jobs', exact: true }).click();
  await expect(page).toHaveURL(/\/jobs$/);
  await page.getByRole('button', { name: /Run System Info Job/i }).click();
  await expect(page.getByRole('table').getByText('queued').first()).toBeVisible();

  // Drained node-alpha cannot claim; eligible node-beta claims with claim_epoch=1
  const claimAlpha = await request.post(`${apiUrl}/v1/jobs/claim`, {
    headers: { Authorization: `Bearer ${nodeAToken}` },
    data: { node_id: nodeAId },
  });
  expect((await claimAlpha.json()).job).toBeNull();

  const claimBeta = await request.post(`${apiUrl}/v1/jobs/claim`, {
    headers: { Authorization: `Bearer ${nodeBToken}` },
    data: { node_id: nodeBId },
  });
  const claimed = (await claimBeta.json()).job;
  expect(claimed).toBeTruthy();
  expect(claimed.claim_epoch).toBe(1);

  // Simulate node-beta disconnect -> reconcile & retry from Jobs UI
  await page.reload();
  await expect(page.getByRole('table').getByText('running').first()).toBeVisible();
  await page.getByRole('button', { name: /Reconcile & Retry/i }).click();
  await expect(page.getByRole('table').getByText('queued').first()).toBeVisible();

  // Re-enable node-alpha, claim on node-alpha (claim_epoch=2), verify stale epoch=1 from node-beta is fenced out (409)
  const claimAlpha2 = await page.request.post(`${apiUrl}/v1/nodes/${nodeAId}/eligibility`, {
    data: { eligible: true },
  });
  expect(claimAlpha2.status()).toBe(200);

  const claimAlphaOk = await request.post(`${apiUrl}/v1/jobs/claim`, {
    headers: { Authorization: `Bearer ${nodeAToken}` },
    data: { node_id: nodeAId },
  });
  const claimed2 = (await claimAlphaOk.json()).job;
  expect(claimed2.claim_epoch).toBe(2);

  const staleComplete = await request.post(`${apiUrl}/v1/jobs/${claimed.id}/complete`, {
    headers: { Authorization: `Bearer ${nodeBToken}` },
    data: { node_id: nodeBId, state: 'succeeded', claim_epoch: 1 },
  });
  expect(staleComplete.status()).toBe(409);

  // Complete on node-alpha with epoch=2
  const okComplete = await request.post(`${apiUrl}/v1/jobs/${claimed.id}/complete`, {
    headers: { Authorization: `Bearer ${nodeAToken}` },
    data: { node_id: nodeAId, state: 'succeeded', claim_epoch: 2 },
  });
  expect(okComplete.status()).toBe(204);

  // Revoke node-beta from Nodes UI and verify reconnect heartbeat is refused (401)
  await page.getByRole('link', { name: 'Nodes' }).click();
  const betaRow = page.locator('tr', { hasText: 'node-beta' });
  await betaRow.getByRole('button', { name: 'Revoke' }).click();
  await expect(betaRow.getByText('revoked')).toBeVisible();

  const refusedHb = await request.post(`${apiUrl}/v1/nodes/${nodeBId}/heartbeat`, {
    headers: { Authorization: `Bearer ${nodeBToken}` },
  });
  expect(refusedHb.status()).toBe(401);
});

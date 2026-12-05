import { test, expect } from '../browser/node_modules/@playwright/test/index.mjs';

const apiUrl = process.env.FUSIONPANEL_API_URL;
const adminUser = process.env.FUSIONPANEL_ADMIN_USER || 'secadmin';
const adminPassword = process.env.FUSIONPANEL_ADMIN_PASSWORD || 'S18SecPass!';
const nodeId = process.env.FUSIONPANEL_SEC_NODE_ID;

test('Sprint 18 Security E2E: policy revisions, confirm/rollback, lockout guard, secret rotation & redaction', async ({ page }) => {
  test.setTimeout(120_000);
  await page.goto('/login');
  await page.getByPlaceholder('Username').fill(adminUser);
  await page.getByPlaceholder('Password').fill(adminPassword);
  await page.getByRole('button', { name: /sign in/i }).click();
  await expect(page).toHaveURL(/\/$/);

  await page.getByRole('link', { name: 'Security' }).click();
  await expect(page).toHaveURL(/\/security$/);

  // Management port 22 deny must be rejected (400)
  const lockoutRes = await page.request.post(`${apiUrl}/v1/security/policies/apply`, {
    data: {
      node_id: nodeId,
      expected_revision: 0,
      rules: [{ port: 22, protocol: 'tcp', source_cidr: '0.0.0.0/0', action: 'deny' }],
      confirm_timeout_secs: 30,
    },
  });
  expect(lockoutRes.status()).toBe(400);

  // Apply rev 1 and confirm from UI
  const rev1Res = await page.request.post(`${apiUrl}/v1/security/policies/apply`, {
    data: {
      node_id: nodeId,
      expected_revision: 0,
      rules: [{ port: 443, protocol: 'tcp', source_cidr: '0.0.0.0/0', action: 'allow' }],
      confirm_timeout_secs: 30,
    },
  });
  expect(rev1Res.status()).toBe(202);

  await page.reload();
  await expect(page.getByText('Rev #1')).toBeVisible();
  await page.getByRole('button', { name: /Confirm Policy/i }).click();
  await expect(page.getByText('confirmed')).toBeVisible();

  // Apply rev 2 and roll back from UI
  const rev2Res = await page.request.post(`${apiUrl}/v1/security/policies/apply`, {
    data: {
      node_id: nodeId,
      expected_revision: 1,
      rules: [{ port: 8443, protocol: 'tcp', source_cidr: '10.0.0.0/8', action: 'allow' }],
      confirm_timeout_secs: 30,
    },
  });
  expect(rev2Res.status()).toBe(202);

  await page.reload();
  await expect(page.getByText('Rev #2')).toBeVisible();
  await page.getByRole('button', { name: /Rollback Policy/i }).first().click();
  await expect(page.getByText('rolled_back')).toBeVisible();

  // Rotate scoped secret via UI and verify canary secret is never leaked in API/audit/jobs
  const canary = 'CanarySecretValue18!';
  await page.getByLabel('Node ID').fill(nodeId);
  await page.getByLabel('Target Name').fill('alert-webhook');
  await page.getByLabel('New Secret').fill(canary);
  await page.getByRole('button', { name: /Rotate Secret/i }).click();

  await expect(page.getByText('service_token:alert-webhook')).toBeVisible();
  await expect(page.getByLabel('New Secret')).toHaveValue('');

  const [auditRes, jobsRes, rotsRes] = await Promise.all([
    page.request.get(`${apiUrl}/v1/audit`),
    page.request.get(`${apiUrl}/v1/jobs`),
    page.request.get(`${apiUrl}/v1/security/rotations`),
  ]);
  for (const res of [auditRes, jobsRes, rotsRes]) {
    expect(res.status()).toBe(200);
    const bodyText = await res.text();
    expect(bodyText).not.toContain(canary);
  }
});

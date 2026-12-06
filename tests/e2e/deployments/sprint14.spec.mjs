import https from 'node:https';
import { createRequire } from 'node:module';

const require = createRequire(new URL('../browser/package.json', import.meta.url));
const { expect, test } = require('@playwright/test');

const frontendUrl = process.env.FUSIONPANEL_FRONTEND_URL;
const tlsProxyPort = Number(process.env.FUSIONPANEL_S14_TLS_PORT);
const username = process.env.FUSIONPANEL_E2E_USERNAME || 'e2e-admin';
const password = process.env.FUSIONPANEL_E2E_PASSWORD;
const digestA = process.env.FUSIONPANEL_S14_DIGEST_A;
const digestB = process.env.FUSIONPANEL_S14_DIGEST_B;
const digestC = process.env.FUSIONPANEL_S14_DIGEST_C;

function fetchTlsEndpoint() {
  return new Promise((resolve, reject) => {
    const req = https.get(
      {
        host: '127.0.0.1',
        port: tlsProxyPort,
        path: '/',
        rejectUnauthorized: false,
      },
      (res) => {
        let data = '';
        res.on('data', (c) => (data += c));
        res.on('end', () => resolve({ status: res.statusCode, body: data.trim() }));
      },
    );
    req.on('error', reject);
  });
}

test('Sprint 14 deployments E2E: promote A -> B via TLS, reject unhealthy C, rollback to A, RBAC', async ({
  page,
}) => {
  test.setTimeout(240_000);
  expect(password).toBeTruthy();
  expect(digestA).toContain('@sha256:');
  expect(digestB).toContain('@sha256:');
  expect(digestC).toContain('@sha256:');

  // 1. Login as SuperAdmin
  await page.goto('/login');
  await page.getByPlaceholder('Username').fill(username);
  await page.getByPlaceholder('Password').fill(password);
  await page.getByRole('button', { name: /sign in/i }).click();
  await expect(page).toHaveURL(/\/$/);

  // 2. Navigate to Deployments and create project
  await page.getByRole('link', { name: 'Deployments', exact: true }).click();
  await expect(page.getByRole('heading', { name: 'Container Deployments' })).toBeVisible();

  await page.getByRole('button', { name: 'New Project' }).click();
  await page.locator('#dep-name').fill('demo-app');
  await page.locator('#dep-domain').fill('app.sprint14.local');
  await page.locator('#dep-port').fill('80');
  await page.locator('#dep-health').fill('/health');
  await page.getByRole('button', { name: 'Create', exact: true }).click();
  await expect(page.getByRole('heading', { name: 'demo-app' })).toBeVisible({ timeout: 15_000 });

  // 3. Promote Revision A and observe through TLS endpoint
  await page.locator('#promote-digest').fill(digestA);
  await page.locator('#promote-ref').fill('v1.0.0');
  await page.locator('#promote-commit').fill('aaa1111');
  await page.getByRole('button', { name: 'Promote' }).click();

  await expect(page.locator('tbody')).toContainText('#1', { timeout: 30_000 });
  await expect(page.locator('tbody')).toContainText('active', { timeout: 60_000 });
  await expect.poll(async () => (await fetchTlsEndpoint()).body, { timeout: 15_000 }).toBe(
    'revision-a-ok',
  );

  // 4. Promote Revision B and observe through TLS endpoint
  await page.locator('#promote-digest').fill(digestB);
  await page.locator('#promote-ref').fill('v2.0.0');
  await page.locator('#promote-commit').fill('bbb2222');
  await page.getByRole('button', { name: 'Promote' }).click();

  await expect(page.locator('tbody')).toContainText('#2', { timeout: 30_000 });
  await expect
    .poll(async () => (await fetchTlsEndpoint()).body, { timeout: 60_000 })
    .toBe('revision-b-ok');
  await expect(page.locator('tbody')).toContainText('retained', { timeout: 15_000 });

  // 5. Attempt unhealthy Revision C -> fails and Revision B stays live!
  await page.locator('#promote-digest').fill(digestC);
  await page.locator('#promote-ref').fill('v3.0.0-bad');
  await page.getByRole('button', { name: 'Promote' }).click();

  await expect(page.locator('tbody')).toContainText('#3', { timeout: 30_000 });
  await expect(page.locator('tbody')).toContainText('failed', { timeout: 60_000 });
  expect((await fetchTlsEndpoint()).body).toBe('revision-b-ok');

  // 6. Explicit rollback to Revision A (#1)
  const rev1Row = page.locator('tbody tr', { hasText: '#1' });
  await rev1Row.getByRole('button', { name: 'Rollback' }).click();
  await expect(page.getByRole('dialog')).toBeVisible();
  await page.getByRole('button', { name: 'Confirm Rollback' }).click();

  await expect
    .poll(async () => (await fetchTlsEndpoint()).body, { timeout: 60_000 })
    .toBe('revision-a-ok');

  // 7. Unauthenticated API request rejected
  const unauthRes = await fetch(`${frontendUrl}/v1/deployments`);
  expect(unauthRes.status).toBe(401);
});

import { test, expect } from '../browser/node_modules/@playwright/test/index.mjs';

const apiUrl = process.env.FUSIONPANEL_API_URL;
const adminUser = process.env.FUSIONPANEL_ADMIN_USER || 'wpadmin';
const adminPassword = process.env.FUSIONPANEL_ADMIN_PASSWORD || 'WpSprint15Pass!';
const nodeToken = process.env.FUSIONPANEL_NODE_TOKEN;
const nodeId = process.env.FUSIONPANEL_NODE_ID;

test('Sprint 15 WordPress E2E: UI install, secret redaction, backup/restore, failed update rollback', async ({ page, request }) => {
  test.setTimeout(120_000);
  await page.goto('/login');
  await page.getByPlaceholder('Username').fill(adminUser);
  await page.getByPlaceholder('Password').fill(adminPassword);
  await page.getByRole('button', { name: /sign in/i }).click();
  await expect(page).toHaveURL(/\/$/);

  await page.getByRole('link', { name: 'WordPress' }).click();
  await expect(page).toHaveURL(/\/wordpress$/);
  await expect(page.getByTestId('wp-compatibility-card')).toContainText('6.6.2 → 6.7.1');

  await page.getByLabel('Domain').fill('wp-e2e.sprint15.local');
  await page.getByLabel('Site Title').fill('Sprint 15 WordPress');
  await page.getByLabel('Admin Email').fill('wpadmin@sprint15.local');
  await page.getByLabel('Admin Password').fill('WpSiteSecret123!');
  await page.getByLabel('Database Name').fill('wpdb1');
  await page.getByLabel('Database User').fill('wpuser1');
  await page.getByLabel('Database Password').fill('WpDbSecret123!');
  await page.getByRole('button', { name: /Install WordPress/i }).click();

  await expect(page.getByText('wp-e2e.sprint15.local')).toBeVisible();
  await expect(page.getByLabel('Admin Password')).toHaveValue('');
  await expect(page.getByLabel('Database Password')).toHaveValue('');

  // Claim & complete the wordpress.install job as the node worker
  const claimRes = await request.post(`${apiUrl}/v1/jobs/claim`, {
    headers: { Authorization: `Bearer ${nodeToken}` },
    data: { node_id: nodeId },
  });
  expect(claimRes.status()).toBe(200);
  const claimed = await claimRes.json();
  expect(claimed.job).toBeTruthy();
  const installJobId = claimed.job.id;

  const listRes = await page.request.get(`${apiUrl}/v1/wordpress`);
  expect(listRes.status()).toBe(200);
  const listJson = await listRes.json();
  const wpInstance = listJson.instances.find((i) => i.domain === 'wp-e2e.sprint15.local');
  expect(wpInstance).toBeTruthy();
  expect(JSON.stringify(listJson)).not.toContain('WpSiteSecret123!');
  expect(JSON.stringify(listJson)).not.toContain('WpDbSecret123!');

  const completeInstall = await request.post(`${apiUrl}/v1/jobs/${installJobId}/complete`, {
    headers: { Authorization: `Bearer ${nodeToken}` },
    data: {
      node_id: nodeId,
      state: 'succeeded',
      result: {
        instance_id: wpInstance.instance_id,
        runtime_version: '6.6.2',
        container_name: wpInstance.container_name,
        host_port: wpInstance.host_port,
        wp_admin_url: 'https://wp-e2e.sprint15.local/wp-admin/',
        rolled_back: false,
      },
    },
  });
  expect(completeInstall.status()).toBe(204);

  await page.reload();
  await expect(page.getByText('active')).toBeVisible();
  await expect(page.getByRole('link', { name: 'wp-admin' })).toBeVisible();

  // Trigger supported upgrade 6.6.2 -> 6.7.1, then simulate failure + rollback
  await page.getByRole('button', { name: /Update to 6\.7\.1/i }).click();
  await page.getByLabel('Confirm DB Password for Update').fill('WpDbSecret123!');
  await page.getByRole('button', { name: /Create Restore Point & Update/i }).click();
  await expect(page.getByText('updating')).toBeVisible();

  const updClaim = await request.post(`${apiUrl}/v1/jobs/claim`, {
    headers: { Authorization: `Bearer ${nodeToken}` },
    data: { node_id: nodeId },
  });
  const updJob = await updClaim.json();
  expect(updJob.job).toBeTruthy();

  const failUpd = await request.post(`${apiUrl}/v1/jobs/${updJob.job.id}/complete`, {
    headers: { Authorization: `Bearer ${nodeToken}` },
    data: {
      node_id: nodeId,
      state: 'failed',
      error_text: 'health check failed; rolled back to 6.6.2',
      result: {
        instance_id: wpInstance.instance_id,
        runtime_version: '6.6.2',
        container_name: wpInstance.container_name,
        host_port: wpInstance.host_port,
        restore_point_id: wpInstance.instance_id,
        wp_admin_url: 'https://wp-e2e.sprint15.local/wp-admin/',
        rolled_back: true,
      },
    },
  });
  expect(failUpd.status()).toBe(204);

  await page.reload();
  await expect(page.getByText('active')).toBeVisible();
  await expect(page.getByText('v6.6.2')).toBeVisible();
});

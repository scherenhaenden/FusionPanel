import { test, expect } from '../browser/node_modules/@playwright/test/index.mjs';

const apiUrl = process.env.FUSIONPANEL_API_URL;
const adminUser = process.env.FUSIONPANEL_ADMIN_USER || 'backupadmin';
const adminPassword = process.env.FUSIONPANEL_ADMIN_PASSWORD || 'S16BackupPass!';

test('Sprint 16 Data Recovery E2E: schedules, slot idempotency, overlap skip, cancel', async ({ page }) => {
  test.setTimeout(120_000);
  await page.goto('/login');
  await page.getByPlaceholder('Username').fill(adminUser);
  await page.getByPlaceholder('Password').fill(adminPassword);
  await page.getByRole('button', { name: /sign in/i }).click();
  await expect(page).toHaveURL(/\/$/);

  await page.getByRole('link', { name: 'Backups' }).click();
  await expect(page).toHaveURL(/\/backups$/);

  await page.getByLabel('Schedule Name').fill('nightly-pg-s16');
  await page.getByLabel('Cron Expression').fill('0 2 * * *');
  await page.getByLabel('Timezone').fill('UTC');
  await page.getByLabel('Retention Generations').fill('3');
  await page.getByRole('button', { name: /Create Schedule/i }).click();

  await expect(page.getByText('nightly-pg-s16')).toBeVisible();
  await expect(page.getByText('keep 3')).toBeVisible();

  await page.getByRole('button', { name: /Trigger Now/i }).click();
  await expect(page.getByText('running')).toBeVisible();

  // Verify duplicate slot & overlap skip via authenticated API context
  const listRes = await page.request.get(`${apiUrl}/v1/backups/schedules`);
  expect(listRes.status()).toBe(200);
  const { schedules } = await listRes.json();
  const sched = schedules.find((s) => s.name === 'nightly-pg-s16');
  expect(sched).toBeTruthy();

  const dupTrig = await page.request.post(`${apiUrl}/v1/backups/schedules/${sched.id}/trigger`, {
    data: { slot_key: '2026-12-06T02:05Z' },
  });
  expect(dupTrig.status()).toBe(200);
  const dupJson = await dupTrig.json();
  expect(dupJson.skipped_overlap).toBe(true);

  await page.getByRole('button', { name: /Cancel/i }).click();
  await expect(page.getByText('cancelled')).toBeVisible();
});

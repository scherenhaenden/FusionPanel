import { test, expect } from '../browser/node_modules/@playwright/test/index.mjs';
import { writeFileSync } from 'node:fs';
import path from 'node:path';

test('interactive SSH, persisted branding and real compiler output over build SSE', async ({ page }) => {
  const { FP_S44_USER: user, FP_S44_PASSWORD: password, FP_S44_DIR: dir } = process.env;
  if (!user || !password || !dir || process.env.RUNNER_ENVIRONMENT !== 'github-hosted')
    throw new Error('Missing hosted fixture');
  const login = async () => {
    await page.getByLabel('Username').fill(user);
    await page.getByLabel('Password').fill(password);
    await page.getByRole('button', { name: /sign in/i }).click();
    await expect(page.getByRole('navigation').first()).toContainText('Sprint 44 Brand');
  };
  await page.goto('/login');
  await login();
  await expect(page).toHaveTitle('Sprint 44 Brand');
  await page.getByRole('button', { name: 'Logout' }).click();
  await expect(page.getByText('Sprint 44 Brand')).toBeVisible();
  await login();
  await page.reload();
  await expect(page.getByRole('navigation').first()).toContainText('Sprint 44 Brand');
  await page.getByRole('link', { name: 'Websites' }).click();
  await page.getByRole('button', { name: 'View details for s44.example.test' }).click();
  await page.getByRole('button', { name: 'Open SSH terminal' }).click();
  await expect(page.getByText('Connected', { exact: true })).toBeVisible();
  await page.locator('.xterm').click();
  await page.keyboard.type("printf 'FP_%s\\n' 'SSH_OK'");
  await page.keyboard.press('Enter');
  await expect(page.locator('.xterm-rows')).toContainText('FP_SSH_OK', { timeout: 20000 });
  await page.getByRole('button', { name: 'Close SSH terminal' }).click();
  await page.getByRole('link', { name: 'Deployments' }).click();
  await page.getByRole('button', { name: 'View live logs' }).click();
  await expect(page.getByText('Connected', { exact: true })).toBeVisible();
  writeFileSync(path.join(dir, 'start'), '', { flag: 'wx', mode: 0o600 });
  await expect(page.locator('pre').filter({ hasText: 'FP_STREAM_UPDATE' })).toBeVisible({ timeout: 20000 });
});

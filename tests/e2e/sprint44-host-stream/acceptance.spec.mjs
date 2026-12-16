import { test, expect } from '../browser/node_modules/@playwright/test/index.mjs';
import { writeFileSync } from 'node:fs';
import path from 'node:path';

test('a claimed host job streams compiler output before failure', async ({ page }) => {
  const { FP_S44_USER: user, FP_S44_PASSWORD: password, FP_S44_DIR: dir,
    FP_S44_PROJECT: target } = process.env;
  if (!user || !password || !dir || !target || process.env.RUNNER_ENVIRONMENT !== 'github-hosted')
    throw new Error('Missing hosted fixture');
  await page.goto('/login');
  await page.getByLabel('Username').fill(user);
  await page.getByLabel('Password').fill(password);
  await page.getByRole('button', { name: /sign in/i }).click();
  await page.getByRole('link', { name: 'Deployments' }).click();
  await page.getByLabel('Build Target').selectOption(target);
  await page.getByLabel('Build Commit SHA').fill('0123456789abcdef0123456789abcdef01234567');
  await page.getByRole('button', { name: 'Trigger Build' }).click();
  const logs = page.locator('pre').filter({ hasText: 'FP_STREAM_UPDATE' });
  await expect(logs).toBeVisible({ timeout: 30000 });
  await expect(page.getByRole('status')).toHaveText('running');
  writeFileSync(path.join(dir, 'release'), '', { flag: 'wx', mode: 0o600 });
  await expect(page.locator('pre').filter({ hasText: 'error:' })).toBeVisible({ timeout: 30000 });
  await expect(page.getByRole('status')).toHaveText('failed', { timeout: 30000 });
});

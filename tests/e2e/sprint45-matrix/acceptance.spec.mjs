import { test, expect } from '../browser/node_modules/@playwright/test/index.mjs';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';

test('S21 catalog and runtime choices, S31 bound build queue and S32 persisted quota policy', async ({ page }) => {
  const { FP_S45_USER: user, FP_S45_PASSWORD: password, FP_S45_DIR: dir,
    FP_S45_PROJECT: target, FP_S45_NODE: node, FP_S45_BUILD_NODE: buildNode } = process.env;
  if (!user || !password || !dir || !target || !node || !buildNode ||
      process.env.RUNNER_ENVIRONMENT !== 'github-hosted')
    throw new Error('Missing hosted fixture');
  await page.goto('/login');
  await page.getByPlaceholder('Username').fill(user);
  await page.getByPlaceholder('Password').fill(password);
  await page.getByRole('button', { name: /sign in/i }).click();
  // Catalog and runtime choices are observed through the real UI. No image is
  // pulled and no site is provisioned in this lane.
  await page.getByRole('link', { name: 'Containers', exact: true }).click();
  await page.getByRole('button', { name: 'Deploy App' }).click();
  const catalog = page.getByLabel('Catalog App (Pinned Image)');
  await expect(catalog.locator('option')).not.toHaveCount(0);
  const catalogResponse = await page.request.get('/v1/containers/catalog');
  expect(catalogResponse.ok()).toBeTruthy();
  const apps = (await catalogResponse.json()).apps;
  expect(apps.length).toBeGreaterThan(0);
  await catalog.selectOption(apps[0].id);
  await page.getByRole('dialog').getByRole('button', { name: 'Cancel' }).click();
  await page.getByRole('link', { name: 'Websites', exact: true }).click();
  await page.getByRole('button', { name: 'Create website' }).click();
  await page.getByLabel('Managed runtime (Node.js / Python)').check();
  await page.getByLabel('Runtime', { exact: true }).selectOption('python');
  await expect(page.getByLabel('Runtime', { exact: true })).toHaveValue('python');
  await page.getByRole('dialog').getByRole('button', { name: 'Cancel' }).click();
  await page.getByRole('link', { name: 'Nodes', exact: true }).click();
  await expect(page.getByRole('row').filter({ hasText: node })).toContainText('online', { timeout: 30000 });
  await page.getByRole('link', { name: 'Jobs', exact: true }).click();
  const created = page.waitForResponse(r => r.url().endsWith('/v1/jobs') && r.request().method() === 'POST');
  await page.getByRole('button', { name: 'Run System Info Job' }).click();
  const response = await created;
  expect(response.ok()).toBeTruthy();
  const job = (await response.json()).job;
  const details = page.getByRole('region', { name: 'Job details' });
  await expect(details).toContainText('succeeded', { timeout: 30000 });
  await expect(details).toContainText(node);
  await expect(details.getByText('Execution logs')).toBeVisible();
  const logResponse = await page.request.get('/v1/jobs/' + job.id + '/logs');
  expect(logResponse.ok()).toBeTruthy();
  expect((await logResponse.json()).logs.length).toBeGreaterThan(0);
  writeFileSync(path.join(dir, 'node-done'), '', { flag: 'wx', mode: 0o600 });

  await page.getByRole('link', { name: 'Deployments' }).click();
  await page.getByLabel('Build Target').selectOption(target);
  await page.getByLabel('Build Commit SHA').fill('0123456789abcdef0123456789abcdef01234567');
  const queued = page.waitForResponse(r => r.url().endsWith('/v1/cicd/targets/' + target + '/builds') &&
    r.request().method() === 'POST');
  await page.getByRole('button', { name: 'Trigger Build' }).click();
  const queuedResponse = await queued;
  expect(queuedResponse.ok()).toBeTruthy();
  const build = await queuedResponse.json();
  expect(build.execution_mode).toBe('host');
  const buildJob = await page.request.get('/v1/jobs/' + build.job_id);
  expect(buildJob.ok()).toBeTruthy();
  const queuedJob = (await buildJob.json()).job;
  expect(queuedJob.state).toBe('queued');
  expect(queuedJob.payload.payload.node_id).toBe(buildNode);
  await expect(page.getByText('0123456 · podman-dockerfile/static')).toBeVisible();

  await expect.poll(() => existsSync(path.join(dir, 'site.json')), { timeout: 30000 }).toBeTruthy();
  const site = JSON.parse(readFileSync(path.join(dir, 'site.json'), 'utf8')).id;
  await page.getByRole('link', { name: 'Websites', exact: true }).click();
  await page.getByLabel('Resource Limit Target Website').selectOption(site);
  await page.getByLabel('Soft Limit (MB)').fill('123');
  await page.getByLabel('Hard Limit (MB)').fill('456');
  const saved = page.waitForResponse(r => r.url().endsWith('/v1/websites/' + site + '/disk-quota') &&
    r.request().method() === 'PUT');
  await page.getByRole('button', { name: 'Save Disk Quota' }).click();
  const savedResponse = await saved;
  expect(savedResponse.ok()).toBeTruthy();
  expect((await savedResponse.json()).application_state).toBe('metadata_only');
  await expect(page.getByText('Saved disk quota policy.')).toBeVisible();
  await page.reload();
  await page.getByLabel('Resource Limit Target Website').selectOption(site);
  await expect(page.getByLabel('Soft Limit (MB)')).toHaveValue('123');
  await expect(page.getByLabel('Hard Limit (MB)')).toHaveValue('456');
  const persisted = await page.request.get('/v1/websites/' + site + '/disk-quota');
  expect(persisted.ok()).toBeTruthy();
  expect((await persisted.json()).quota).toMatchObject({ soft_mb: 123, hard_mb: 456 });
});

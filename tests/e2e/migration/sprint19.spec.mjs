import fs from 'node:fs';
import crypto from 'node:crypto';
import { test, expect } from '../browser/node_modules/@playwright/test/index.mjs';

const apiUrl = process.env.FUSIONPANEL_API_URL;
const adminUser = process.env.FUSIONPANEL_ADMIN_USER || 'migadmin';
const adminPassword = process.env.FUSIONPANEL_ADMIN_PASSWORD || 'S19MigPass!';
const nodeId = process.env.FUSIONPANEL_MIG_NODE_ID;
const nodeToken = process.env.FUSIONPANEL_MIG_NODE_TOKEN;
const exportArchive = process.env.FUSIONPANEL_EXPORT_ARCHIVE;
const exportSha256 = process.env.FUSIONPANEL_EXPORT_SHA256;

test('Sprint 19 Migration E2E: preflight plan, approval gate, stage, cutover, rollback & source preservation', async ({ page, request }) => {
  test.setTimeout(120_000);
  await page.goto('/login');
  await page.getByPlaceholder('Username').fill(adminUser);
  await page.getByPlaceholder('Password').fill(adminPassword);
  await page.getByRole('button', { name: /sign in/i }).click();
  await expect(page).toHaveURL(/\/$/);

  await page.getByRole('link', { name: 'Migrations' }).click();
  await expect(page).toHaveURL(/\/migrations$/);

  await page.getByLabel('Migration Domain').fill('static.s19.test');
  await page.getByLabel('Migration Database').fill('appdb_s19');
  await page.getByLabel('Expected SHA-256').fill(exportSha256);
  await page.getByRole('button', { name: /Create Migration Plan/i }).click();

  await expect(page.getByText('static.s19.test')).toBeVisible();
  await expect(page.getByText(/Approved: no/)).toBeVisible();

  const plansRes = await page.request.get(`${apiUrl}/v1/migrations`);
  expect(plansRes.status()).toBe(200);
  const plansJson = await plansRes.json();
  const plan = plansJson.plans.find((p) => p.domain === 'static.s19.test');
  expect(plan).toBeTruthy();

  // Unapproved plan must be rejected on stage
  const unapprovedStage = await page.request.post(`${apiUrl}/v1/migrations/${plan.plan_id}/stage`, {
    data: { expected_revision: plan.plan_revision, source_archive_path: exportArchive },
  });
  expect(unapprovedStage.status()).toBe(409);

  // Approve plan via UI
  await page.getByRole('button', { name: /Approve Plan/i }).click();
  await expect(page.getByText(/Approved: yes/)).toBeVisible();

  // Stage target via UI
  await page.locator('#stage-archive-path').fill(exportArchive);
  await page.getByRole('button', { name: /Stage Target/i }).click();
  await expect(page.getByText('staging', { exact: true })).toBeVisible();

  const claimStage = await request.post(`${apiUrl}/v1/jobs/claim`, {
    headers: { Authorization: `Bearer ${nodeToken}` },
    data: { node_id: nodeId },
  });
  expect(claimStage.status()).toBe(200);
  const stageJob = (await claimStage.json()).job;
  expect(stageJob).toBeTruthy();

  const completeStage = await request.post(`${apiUrl}/v1/jobs/${stageJob.id}/complete`, {
    headers: { Authorization: `Bearer ${nodeToken}` },
    data: {
      node_id: nodeId,
      state: 'succeeded',
      result: {
        plan_id: plan.plan_id,
        checkpoint: 'independent_target_staged',
        verified_sha256: exportSha256,
        cutover_active: false,
        rolled_back: false,
      },
    },
  });
  expect(completeStage.status()).toBe(204);

  await page.reload();
  await expect(page.getByText('independent_target_staged')).toBeVisible();

  // Cutover via UI
  await page.getByRole('button', { name: /^Cutover$/i }).click();
  await expect(page.getByText('cutting_over', { exact: true })).toBeVisible();
  const claimCutover = await request.post(`${apiUrl}/v1/jobs/claim`, {
    headers: { Authorization: `Bearer ${nodeToken}` },
    data: { node_id: nodeId },
  });
  expect(claimCutover.status()).toBe(200);
  const cutoverJob = (await claimCutover.json()).job;
  expect(cutoverJob).toBeTruthy();

  const completeCutover = await request.post(`${apiUrl}/v1/jobs/${cutoverJob.id}/complete`, {
    headers: { Authorization: `Bearer ${nodeToken}` },
    data: {
      node_id: nodeId,
      state: 'succeeded',
      result: {
        plan_id: plan.plan_id,
        checkpoint: 'cutover_active',
        verified_sha256: exportSha256,
        cutover_active: true,
        rolled_back: false,
      },
    },
  });
  expect(completeCutover.status()).toBe(204);

  await page.reload();
  await expect(page.getByText('cutover_active')).toBeVisible();

  // Rollback via UI and verify source archive remains untouched
  await page.getByRole('button', { name: /^Rollback$/i }).click();
  await expect(page.getByText('rolled_back', { exact: true })).toBeVisible();
  const claimRollback = await request.post(`${apiUrl}/v1/jobs/claim`, {
    headers: { Authorization: `Bearer ${nodeToken}` },
    data: { node_id: nodeId },
  });
  expect(claimRollback.status()).toBe(200);
  const rollbackJob = (await claimRollback.json()).job;
  expect(rollbackJob).toBeTruthy();

  const completeRollback = await request.post(`${apiUrl}/v1/jobs/${rollbackJob.id}/complete`, {
    headers: { Authorization: `Bearer ${nodeToken}` },
    data: {
      node_id: nodeId,
      state: 'succeeded',
      result: {
        plan_id: plan.plan_id,
        checkpoint: 'rolled_back_to_source',
        verified_sha256: null,
        cutover_active: false,
        rolled_back: true,
      },
    },
  });
  expect(completeRollback.status()).toBe(204);

  await page.reload();
  await expect(page.getByText('rolled_back_to_source')).toBeVisible();

  expect(fs.existsSync(exportArchive)).toBe(true);
  const actualHash = crypto.createHash('sha256').update(fs.readFileSync(exportArchive)).digest('hex');
  expect(actualHash).toBe(exportSha256);
});

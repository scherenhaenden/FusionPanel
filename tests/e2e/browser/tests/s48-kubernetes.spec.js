import { expect, test } from '@playwright/test';

test('operator manages a real Kubernetes site through the UI', async ({ page }) => {
  test.setTimeout(180_000);
  const { FUSIONPANEL_E2E_USERNAME: username, FUSIONPANEL_E2E_PASSWORD: password,
    FP_S48_SITE: site, FP_S48_CLUSTER: cluster, FP_S48_IMAGE: image } = process.env;
  if (!username || !password || !site || !cluster || !image || process.env.RUNNER_ENVIRONMENT !== 'github-hosted')
    throw new Error('Requires the disposable hosted Sprint 48 fixture');

  await page.goto('/login');
  await page.getByPlaceholder('Username').fill(username);
  await page.getByPlaceholder('Password').fill(password);
  await page.getByRole('button', { name: 'Sign in' }).click();
  await expect(page).toHaveURL('/');
  await page.getByRole('link', { name: 'Websites', exact: true }).click();
  await page.getByRole('button', { name: 'View details for s48.example.test' }).click();
  const panel = page.getByRole('region', { name: 'Kubernetes deployment' });
  await expect(panel).toBeVisible();
  await expect(panel.getByLabel('Kubernetes cluster')).toHaveValue(cluster);
  await expect(panel.getByText('No deployment found.')).toBeVisible({ timeout: 60_000 });
  await panel.getByLabel('Container image').fill(image);
  await panel.getByLabel('Replicas', { exact: true }).fill('0');
  await panel.getByRole('button', { name: 'Deploy to Kubernetes' }).click();
  await expect(panel.getByText(/Requested replicas:/)).toContainText('0', { timeout: 60_000 });

  await panel.getByLabel('Replicas', { exact: true }).fill('1');
  await panel.getByRole('button', { name: 'Scale deployment' }).click();
  await expect(panel.getByText(/Requested replicas:/)).toContainText('1', { timeout: 60_000 });
  await panel.getByLabel('Replicas', { exact: true }).fill('0');
  await panel.getByRole('button', { name: 'Scale deployment' }).click();
  await expect(panel.getByText(/Requested replicas:/)).toContainText('0', { timeout: 60_000 });

  await panel.getByRole('button', { name: 'Delete deployment' }).click();
  await panel.getByRole('button', { name: 'Confirm Kubernetes deletion' }).click();
  await expect(panel.getByText('No deployment found.')).toBeVisible({ timeout: 60_000 });
  await expect(panel.getByRole('alert')).toHaveCount(0);
});

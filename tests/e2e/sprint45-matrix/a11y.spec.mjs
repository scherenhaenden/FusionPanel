import { test, expect } from '../browser/node_modules/@playwright/test/index.mjs';
import AxeBuilder from '../browser/node_modules/@axe-core/playwright/dist/index.mjs';

const THEMES = ['light', 'dark'];

async function setTheme(page, theme) {
  await page.evaluate((nextTheme) => {
    localStorage.setItem('theme', nextTheme);
    document.documentElement.classList.toggle('dark', nextTheme === 'dark');
  }, theme);
}

async function expectNoWcagViolations(page, label) {
  const results = await new AxeBuilder({ page })
    .withTags(['wcag2a', 'wcag2aa'])
    .analyze();

  const violations = results.violations.map((v) => ({
    id: v.id,
    impact: v.impact,
    description: v.description,
    nodes: v.nodes.map((n) => ({
      target: n.target,
      failureSummary: n.failureSummary,
    })),
  }));

  expect(
    violations,
    `WCAG 2A/2AA violations on ${label}:\n${JSON.stringify(violations, null, 2)}`
  ).toEqual([]);
}

test('WCAG 2A/2AA contrast and accessibility across light and dark themes', async ({ page }) => {
  const { FP_S45_USER: user, FP_S45_PASSWORD: password } = process.env;
  if (!user || !password) {
    throw new Error('Missing FP_S45_USER or FP_S45_PASSWORD');
  }

  // 1. /login (initial + error state) in both themes
  for (const theme of THEMES) {
    await page.goto('/login');
    await setTheme(page, theme);
    await expect(page.getByRole('button', { name: /sign in/i })).toBeVisible();
    await expectNoWcagViolations(page, `/login (${theme})`);

    await page.getByPlaceholder('Username').fill('invalid-a11y-user');
    await page.getByPlaceholder('Password').fill('invalid-a11y-password');
    await page.getByRole('button', { name: /sign in/i }).click();
    await expect(page.getByRole('alert')).toBeVisible();
    await expectNoWcagViolations(page, `/login error state (${theme})`);
  }

  // Sign in with real credentials for authenticated routes
  await page.goto('/login');
  await page.getByPlaceholder('Username').fill(user);
  await page.getByPlaceholder('Password').fill(password);
  await page.getByRole('button', { name: /sign in/i }).click();
  await expect(page).not.toHaveURL(/\/login/);

  // 2. Authenticated routes in both themes
  for (const theme of THEMES) {
    // /databases + Create Database modal (inputs, focus, disabled & enabled buttons)
    await page.goto('/databases');
    await setTheme(page, theme);
    await page.reload();
    const createDbButton = page.getByRole('button', { name: 'Create Database' });
    await expect(createDbButton).toBeVisible();
    await expectNoWcagViolations(page, `/databases (${theme})`);

    await createDbButton.click();
    await expect(page.getByRole('heading', { name: 'Create New Database' })).toBeVisible();
    const dbNameInput = page.locator('#dbNameInput');
    const createSubmit = page.getByRole('button', { name: 'Create', exact: true });
    await dbNameInput.focus();
    await expect(createSubmit).toBeDisabled();
    await expectNoWcagViolations(page, `/databases Create Database modal disabled (${theme})`);

    await dbNameInput.fill('a11y_test_db');
    await expect(createSubmit).toBeEnabled();
    await createSubmit.focus();
    await expectNoWcagViolations(page, `/databases Create Database modal enabled (${theme})`);

    await page.getByRole('button', { name: 'Cancel', exact: true }).click();
    await expect(page.getByRole('heading', { name: 'Create New Database' })).toBeHidden();

    // /security (form controls and cards)
    await page.goto('/security');
    await setTheme(page, theme);
    await page.reload();
    await expect(page.getByRole('heading', { name: /Security & Firewall Rules/i })).toBeVisible();
    await expectNoWcagViolations(page, `/security (${theme})`);

    // /websites + Create website modal
    await page.goto('/websites');
    await setTheme(page, theme);
    await page.reload();
    const createSiteButton = page.getByRole('button', { name: 'Create website' });
    await expect(createSiteButton).toBeVisible();
    await expectNoWcagViolations(page, `/websites (${theme})`);

    await createSiteButton.click();
    const siteDialog = page.getByRole('dialog');
    await expect(siteDialog).toBeVisible();
    await expectNoWcagViolations(page, `/websites Create website modal (${theme})`);

    await siteDialog.getByRole('button', { name: 'Cancel' }).click();
    await expect(siteDialog).toBeHidden();
  }
});

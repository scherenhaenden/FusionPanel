import { test, expect } from '../browser/node_modules/@playwright/test/index.mjs';
import { execFileSync } from 'node:child_process';

test('real SSH PTY, persisted build stream and branding after re-login', async ({ page }) => {
  if (process.env.GITHUB_ACTIONS !== 'true' || process.env.RUNNER_ENVIRONMENT !== 'github-hosted')
    throw new Error('This fixture requires a disposable GitHub-hosted runner');
  const { FP_S44_USER: user, FP_S44_PASSWORD: password, FP_S44_CONTAINER: container, FP_S44_BUILD: build, FP_S44_JOB: job } = process.env;
  if (!user || !password || !container || !build || !job || !process.env.FP_S44_URL) throw new Error('Missing fixture');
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
  await expect(page.getByLabel('Username')).toBeVisible();
  await expect(page.getByText('Sprint 44 Brand')).toBeVisible();
  await login();
  await page.reload();
  await expect(page.getByRole('navigation').first()).toContainText('Sprint 44 Brand');
  await page.getByRole('link', { name: 'Websites' }).click();
  await page.getByRole('button', { name: 'View details for s44.example.test' }).click();
  await page.getByRole('button', { name: 'Open SSH terminal' }).click();
  await expect(page.getByText('Connected', { exact: true })).toBeVisible();
  await page.locator('.xterm').click();
  // The echoed command cannot itself contain the expected output.
  await page.keyboard.type("printf 'FP_%s\\n' 'SSH_OK'");
  await page.keyboard.press('Enter');
  await expect(page.locator('.xterm-rows')).toContainText('FP_SSH_OK', { timeout: 20000 });
  await page.getByRole('button', { name: 'Close SSH terminal' }).click();
  // Read output produced by the real unprivileged agent via the API's
  // authenticated job SSE endpoint in the browser.
  const agentLog = await page.evaluate((id) => new Promise((resolve, reject) => {
    const stream = new EventSource(`/v1/realtime/jobs/${encodeURIComponent(id)}`);
    const timer = setTimeout(() => { stream.close(); reject(new Error('Job SSE timed out')); }, 20000);
    stream.addEventListener('job-log', (event) => {
      try {
        const data = JSON.parse(event.data);
        if (data.job_id !== id) return;
        const entry = data.logs.find((log) => log.text.includes('"operation":"system.info"'));
        if (!entry) return;
        const output = JSON.parse(entry.text);
        clearTimeout(timer);
        stream.close();
        resolve(output);
      } catch (error) { clearTimeout(timer); stream.close(); reject(error); }
    });
  }), job);
  expect(agentLog.operation).toBe('system.info');
  expect(typeof agentLog.cpu_usage_percent).toBe('number');
  expect(agentLog.memory_available_kb).toBeGreaterThan(0);
  await page.getByRole('link', { name: 'Deployments' }).click();
  await page.getByRole('button', { name: 'View live logs' }).click();
  await expect(page.getByText('Connected', { exact: true })).toBeVisible();
  // Exercise an actual second SSE event from the persisted store.
  execFileSync('docker', ['exec', container, 'python3', '/opt/fp-s44/append.py', build], { timeout: 15000, stdio: 'pipe' });
  await expect(page.locator('pre').filter({ hasText: 'FP_STREAM_UPDATE' })).toBeVisible({ timeout: 20000 });
});

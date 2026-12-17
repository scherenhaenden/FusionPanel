import { defineConfig } from '../browser/node_modules/@playwright/test/index.mjs';
export default defineConfig({
  testDir: '.', testMatch: 'acceptance.spec.mjs', workers: 1, retries: 0, timeout: 120000,
  use: { baseURL: process.env.FP_S45_URL, browserName: 'chromium', headless: true,
    trace: 'off', screenshot: 'off', video: 'off' },
  reporter: 'list',
});

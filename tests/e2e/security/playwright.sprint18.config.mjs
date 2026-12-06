import { defineConfig } from '../browser/node_modules/@playwright/test/index.mjs';

export default defineConfig({
  testDir: '.',
  testMatch: /sprint18\.spec\.mjs/,
  timeout: 120_000,
  retries: 0,
  use: {
    baseURL: process.env.FUSIONPANEL_FRONTEND_URL,
    headless: true,
    ignoreHTTPSErrors: true,
  },
});

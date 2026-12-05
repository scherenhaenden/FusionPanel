import { defineConfig } from '../browser/node_modules/@playwright/test/index.mjs';

export default defineConfig({
  testDir: '.',
  testMatch: /sprint15\.spec\.mjs/,
  timeout: 180_000,
  retries: 0,
  use: {
    baseURL: process.env.FUSIONPANEL_FRONTEND_URL,
    headless: true,
    ignoreHTTPSErrors: true,
  },
});

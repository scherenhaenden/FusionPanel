import { defineConfig } from '../browser/node_modules/@playwright/test/index.mjs';

export default defineConfig({
  testDir: '.',
  testMatch: /sprint14\.spec\.mjs/,
  timeout: 240_000,
  retries: 0,
  use: {
    baseURL: process.env.FUSIONPANEL_FRONTEND_URL,
    headless: true,
    ignoreHTTPSErrors: true,
  },
});

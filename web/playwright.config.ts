import { defineConfig } from '@playwright/test'

const SERVER_START_LIMIT_MS = 180_000
const LONGEST_TEST_MS = 300_000
const LONGEST_WAIT_MS = 60_000

export default defineConfig({
  testDir: './checks',
  fullyParallel: true,
  workers: '100%',
  timeout: LONGEST_TEST_MS,
  expect: { timeout: LONGEST_WAIT_MS, toPass: { timeout: LONGEST_WAIT_MS } },
  use: {
    baseURL: 'http://localhost:4173',
    browserName: 'chromium',
    screenshot: 'only-on-failure',
    trace: { mode: 'retain-on-failure', snapshots: false, screenshots: false },
  },
  webServer: [
    {
      command: 'npm run preview -- --host localhost --port 4173 --strictPort',
      url: 'http://localhost:4173',
      reuseExistingServer: false,
      timeout: SERVER_START_LIMIT_MS,
    },
    {
      command:
        'npm run build:desktop && npm run preview -- --config vite.desktop.config.ts --host localhost --port 4174 --strictPort',
      url: 'http://localhost:4174/desktop-local.html',
      reuseExistingServer: false,
      timeout: SERVER_START_LIMIT_MS,
    },
    {
      command:
        'npm run build:components && npm run preview -- --config vite.components.config.ts --host localhost --port 4175 --strictPort',
      url: 'http://localhost:4175',
      reuseExistingServer: false,
      timeout: SERVER_START_LIMIT_MS,
    },
  ],
})

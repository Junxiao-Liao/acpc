import { defineConfig } from '@playwright/test'

export default defineConfig({
  testDir: './checks',
  workers: 1,
  use: {
    baseURL: 'http://localhost:4173',
    browserName: 'chromium',
  },
  webServer: [
    {
      command: 'npm run preview -- --host localhost --port 4173 --strictPort',
      url: 'http://localhost:4173',
      reuseExistingServer: false,
    },
    {
      command:
        'npm run build:desktop && npm run preview -- --config vite.desktop.config.ts --host localhost --port 4174 --strictPort',
      url: 'http://localhost:4174/desktop-local.html',
      reuseExistingServer: false,
    },
  ],
})

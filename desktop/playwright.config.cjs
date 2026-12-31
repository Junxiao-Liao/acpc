module.exports = {
  testDir: 'checks',
  globalSetup: './checks/hidden_display.ts',
  testMatch: /.*\.spec\.ts/,
  workers: 1,
  timeout: 60_000,
  use: {
    screenshot: 'only-on-failure',
    trace: { mode: 'retain-on-failure', snapshots: false, screenshots: false },
  },
}

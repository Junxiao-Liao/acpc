const LONGEST_TEST_MS = 300_000
const LONGEST_WAIT_MS = 60_000

module.exports = {
  testDir: 'checks',
  globalSetup: './checks/hidden_display.ts',
  testMatch: /.*\.spec\.ts/,
  workers: 1,
  timeout: LONGEST_TEST_MS,
  expect: { timeout: LONGEST_WAIT_MS, toPass: { timeout: LONGEST_WAIT_MS } },
  use: {
    screenshot: 'only-on-failure',
    trace: { mode: 'retain-on-failure', snapshots: false, screenshots: false },
  },
}

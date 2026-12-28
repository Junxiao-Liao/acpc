module.exports = {
  testDir: 'checks',
  testMatch: /.*\.spec\.ts/,
  workers: 1,
  timeout: 60_000,
  use: { screenshot: 'only-on-failure', trace: 'retain-on-failure' },
}

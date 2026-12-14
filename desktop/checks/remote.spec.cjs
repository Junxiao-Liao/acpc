const fs = require('node:fs')
const os = require('node:os')
const path = require('node:path')
const { test, expect, _electron } = require('@playwright/test')
const { openFixture, EMAIL, ALT_EMAIL, CODE } = require('./https_fixture.cjs')
const PROJECT_ID = '6cf13a75-b566-4af7-9e79-4ab6147fc6ca'

test.setTimeout(60_000)

test('packaged desktop opens hosted acpc over HTTPS only', async () => {
  const fixture = await openFixture()
  const userData = fs.mkdtempSync(path.join(os.tmpdir(), 'acpc-desktop-remote-'))
  const executable = path.join(__dirname, '..', 'dist', 'acpc-linux-' + process.arch, 'acpc')
  let electronApp
  try {
    electronApp = await _electron.launch({ executablePath: executable, chromiumSandbox: true, args: [`--user-data-dir=${userData}`] })
    const launcher = await electronApp.firstWindow()
    const input = launcher.getByLabel('Hosted server')
    const connect = launcher.getByRole('button', { name: 'Connect' })

    await input.fill('http://127.0.0.1:9')
    await connect.click()
    await expect(launcher.getByRole('status')).toContainText('Enter an HTTPS')

    await input.fill(fixture.origin)
    await connect.click()
    await expect(launcher.getByRole('status')).toContainText('Check its address and HTTPS certificate')
    await expect.poll(() => electronApp.windows().length).toBe(1)

    await electronApp.evaluate(({ app }, { origin, fingerprint }) => {
      const { X509Certificate } = process.getBuiltinModule('node:crypto')
      app.on('certificate-error', (event, _contents, url, _error, certificate, callback) => {
        if (new URL(url).origin === origin && new X509Certificate(certificate.data).fingerprint256 === fingerprint) {
          event.preventDefault()
          callback(true)
        } else {
          callback(false)
        }
      })
    }, { origin: fixture.origin, fingerprint: fixture.fingerprint })

    const opened = electronApp.waitForEvent('window')
    await connect.click()
    const remote = await opened
    await remote.waitForLoadState('domcontentloaded')

    await expect(remote.getByLabel('Email address')).toBeVisible()
    const isolation = await remote.evaluate(() => ({
      require: typeof window.require === 'undefined',
      process: typeof window.process === 'undefined',
      acpcLauncher: typeof window.acpcLauncher === 'undefined',
      acpcLocal: typeof window.acpcLocal === 'undefined',
      secure: window.isSecureContext,
    }))
    expect(isolation).toEqual({ require: true, process: true, acpcLauncher: true, acpcLocal: true, secure: true })

    const preferences = await electronApp.evaluate(({ BrowserWindow }, origin) => {
      const remoteWindow = BrowserWindow.getAllWindows().find((window) => window.webContents.getURL().startsWith(origin))
      if (!remoteWindow) return null
      const preferences = remoteWindow.webContents.getLastWebPreferences()
      return {
        sandbox: preferences.sandbox,
        contextIsolation: preferences.contextIsolation,
        nodeIntegration: preferences.nodeIntegration,
        preload: preferences.preload ?? null,
      }
    }, fixture.origin)
    expect(preferences).toEqual({ sandbox: true, contextIsolation: true, nodeIntegration: false, preload: null })

    await electronApp.evaluate(({ BrowserWindow }, origin) => {
      const remoteWindow = BrowserWindow.getAllWindows().find((window) => window.webContents.getURL().startsWith(origin))
      remoteWindow.webContents.once('will-redirect', (event) => {
        if (event.isMainFrame) globalThis.__redirectGuarded = event.url
      })
    }, fixture.origin)
    const redirectsBefore = fixture.counters.redirectRequests
    await remote.evaluate((blockedUrl) => {
      window.open(blockedUrl)
      window.location.href = '/cross-origin-redirect'
    }, fixture.blockedUrl)
    await expect.poll(() => fixture.counters.redirectRequests).toBeGreaterThan(redirectsBefore)
    await expect.poll(() => electronApp.evaluate(() => globalThis.__redirectGuarded)).toBe(fixture.blockedUrl + '/not-allowed')
    await expect.poll(() => remote.url()).toBe(fixture.origin + '/')
    expect(electronApp.windows()).toHaveLength(2)
    expect(fixture.counters.blockedConnections).toBe(0)

    await remote.getByLabel('Email address').fill(EMAIL)
    await remote.getByRole('button', { name: 'Send code' }).click()
    await remote.getByLabel('Verification code').fill(CODE)
    await remote.getByRole('button', { name: 'Verify code' }).click()
    await expect(remote.getByRole('heading', { name: 'Desktop fixture project' })).toBeVisible()

    const cacheNames = async () => electronApp.evaluate(({ app }) => {
      const fs = process.getBuiltinModule('node:fs')
      const path = process.getBuiltinModule('node:path')
      const directory = app.getPath('userData')
      return fs.readdirSync(directory).filter((name) => name.startsWith('cloud-cache'))
    })
    await expect.poll(cacheNames, { timeout: 10_000 }).toHaveLength(1)
    const names = await cacheNames()
    expect(names[0]).toMatch(/^cloud-cache-[0-9a-f]{64}\.json$/)
    const cached = await electronApp.evaluate(({ app }, name) => {
      const fs = process.getBuiltinModule('node:fs')
      const path = process.getBuiltinModule('node:path')
      return JSON.parse(fs.readFileSync(path.join(app.getPath('userData'), name), 'utf8'))
    }, names[0])
    expect(fixture.counters.cacheTransients).toBe(1)
    expect(cached.origin).toBe(fixture.origin)
    expect(cached.email).toBe(EMAIL)
    expect(cached.projects).toEqual([{ id: PROJECT_ID, title: 'Desktop fixture project', created_at_ms: 1 }])
    expect(cached.chats).toEqual([])

    const firstCacheName = names[0]
    await remote.getByRole('button', { name: 'Sign out', exact: true }).click()
    await expect.poll(() => fixture.counters.logoutStarted).toBe(true)
    await expect.poll(cacheNames, { timeout: 2_000 }).toHaveLength(0)
    await expect(remote.getByLabel('Email address')).toBeVisible()

    await remote.getByLabel('Email address').fill(ALT_EMAIL)
    await remote.getByRole('button', { name: 'Send code' }).click()
    await remote.getByLabel('Verification code').fill(CODE)
    await remote.getByRole('button', { name: 'Verify code' }).click()
    await expect(remote.getByRole('heading', { name: 'Second fixture project' })).toBeVisible()
    await expect.poll(cacheNames, { timeout: 10_000 }).toHaveLength(1)
    const secondNames = await cacheNames()
    expect(secondNames[0]).not.toBe(firstCacheName)
    const secondCached = await electronApp.evaluate(({ app }, name) => {
      const fs = process.getBuiltinModule('node:fs')
      const path = process.getBuiltinModule('node:path')
      return JSON.parse(fs.readFileSync(path.join(app.getPath('userData'), name), 'utf8'))
    }, secondNames[0])
    expect(secondCached.email).toBe(ALT_EMAIL)
    expect(secondCached.projects).toEqual([{ id: '7cf13a75-b566-4af7-9e79-4ab6147fc6cb', title: 'Second fixture project', created_at_ms: 2 }])

    await remote.close()
    await expect.poll(() => electronApp.evaluate(({ BrowserWindow }) => {
      const windows = BrowserWindow.getAllWindows()
      return windows.length === 1 && windows[0].isVisible()
    })).toBe(true)
  } finally {
    if (electronApp) await electronApp.close().catch(() => {})
    await fixture.close()
    fs.rmSync(userData, { recursive: true, force: true })
  }
})

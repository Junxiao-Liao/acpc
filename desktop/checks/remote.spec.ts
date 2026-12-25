import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'

import { _electron, expect, test } from '@playwright/test'
import type { ElectronApp } from './desktop_helpers'
import { packagedExecutable } from './desktop_helpers'
import { ALT_EMAIL, CODE, EMAIL, openFixture } from './https_fixture'

const PROJECT_ID = '6cf13a75-b566-4af7-9e79-4ab6147fc6ca'

test.setTimeout(60_000)

test('packaged desktop opens hosted acpc over HTTPS only', async () => {
  const fixture = await openFixture()
  const userData = fs.mkdtempSync(path.join(os.tmpdir(), 'acpc-desktop-remote-'))
  const executable = packagedExecutable()
  let electronApp: ElectronApp | undefined
  try {
    const app = await _electron.launch({
      executablePath: executable,
      chromiumSandbox: true,
      args: [`--user-data-dir=${userData}`],
    })
    electronApp = app
    const launcher = await app.firstWindow()
    await launcher.getByRole('button', { name: 'Connect to a server' }).click()
    const dialog = launcher.getByRole('dialog', { name: 'Connect to a server' })
    const input = dialog.getByLabel('Server address')
    const connect = dialog.getByRole('button', { name: 'Connect' })

    await input.fill('http://127.0.0.1:9')
    await connect.click()
    await expect(dialog.getByText('Enter an https address without a path.')).toBeVisible()

    await input.fill(fixture.origin)
    await connect.click()
    await expect(
      dialog.getByText('The server did not open. Check its address and certificate.'),
    ).toBeVisible()
    await expect.poll(() => app.windows().length).toBe(1)

    await app.evaluate(
      ({ app: electronAppMain }, { origin, fingerprint }) => {
        const { X509Certificate } = process.getBuiltinModule('node:crypto')
        electronAppMain.on(
          'certificate-error',
          (event, _contents, url, _error, certificate, callback) => {
            if (
              new URL(url).origin === origin &&
              new X509Certificate(certificate.data).fingerprint256 === fingerprint
            ) {
              event.preventDefault()
              callback(true)
            } else {
              callback(false)
            }
          },
        )
      },
      { origin: fixture.origin, fingerprint: fixture.fingerprint },
    )

    const opened = app.waitForEvent('window')
    await connect.click()
    const remote = await opened
    await remote.waitForLoadState('domcontentloaded')

    await expect(remote.getByLabel('Email address')).toBeVisible()
    const isolation = await remote.evaluate(() => {
      const target = window as unknown as Record<string, unknown>
      return {
        require: typeof target.require === 'undefined',
        process: typeof target.process === 'undefined',
        acpcLauncher: typeof target.acpcLauncher === 'undefined',
        acpcLocal: typeof target.acpcLocal === 'undefined',
        secure: window.isSecureContext,
      }
    })
    expect(isolation).toEqual({
      require: true,
      process: true,
      acpcLauncher: true,
      acpcLocal: true,
      secure: true,
    })

    type WebContentsWithPreferences = {
      getLastWebPreferences: () => {
        sandbox?: boolean
        contextIsolation?: boolean
        nodeIntegration?: boolean
        preload?: string
      }
    }
    const preferences = await app.evaluate(({ BrowserWindow }, origin) => {
      const remoteWindow = BrowserWindow.getAllWindows().find((window) =>
        window.webContents.getURL().startsWith(origin),
      )
      if (remoteWindow === undefined) return null
      const webPreferences = (
        remoteWindow.webContents as unknown as WebContentsWithPreferences
      ).getLastWebPreferences()
      return {
        sandbox: webPreferences.sandbox,
        contextIsolation: webPreferences.contextIsolation,
        nodeIntegration: webPreferences.nodeIntegration,
        preload: webPreferences.preload ?? null,
      }
    }, fixture.origin)
    expect(preferences).toEqual({
      sandbox: true,
      contextIsolation: true,
      nodeIntegration: false,
      preload: null,
    })

    await app.evaluate(({ BrowserWindow }, origin) => {
      const remoteWindow = BrowserWindow.getAllWindows().find((window) =>
        window.webContents.getURL().startsWith(origin),
      )
      if (remoteWindow === undefined) return
      remoteWindow.webContents.once('will-redirect', (event) => {
        if (event.isMainFrame) {
          ;(globalThis as typeof globalThis & { __redirectGuarded?: unknown }).__redirectGuarded =
            event.url
        }
      })
    }, fixture.origin)
    await app.evaluate(({ dialog, shell }) => {
      const seen = globalThis as typeof globalThis & { __asked?: string[]; __opened?: string[] }
      seen.__asked = []
      seen.__opened = []
      const agreeing = [1, 0]
      Object.assign(dialog, {
        showMessageBox: async (_window: unknown, { detail }: { detail: string }) => {
          seen.__asked?.push(detail)
          return { response: agreeing.shift() ?? 1, checkboxChecked: false }
        },
      })
      Object.assign(shell, {
        openExternal: async (address: string) => {
          seen.__opened?.push(address)
        },
      })
    })
    const outsideLinks = () =>
      app.evaluate(() => {
        const seen = globalThis as typeof globalThis & { __asked?: string[]; __opened?: string[] }
        return { asked: seen.__asked, opened: seen.__opened }
      })
    await remote.evaluate(() => {
      window.open('file:///etc/hosts')
      window.open('https://example.test/refused')
    })
    await expect.poll(outsideLinks).toEqual({ asked: ['https://example.test/refused'], opened: [] })
    await remote.evaluate(() => {
      window.open('https://example.test/agreed')
    })
    await expect.poll(outsideLinks).toEqual({
      asked: ['https://example.test/refused', 'https://example.test/agreed'],
      opened: ['https://example.test/agreed'],
    })
    const redirectsBefore = fixture.counters.redirectRequests
    await remote.evaluate((blockedUrl) => {
      window.open(blockedUrl)
      window.location.href = '/cross-origin-redirect'
    }, fixture.blockedUrl)
    await expect.poll(() => fixture.counters.redirectRequests).toBeGreaterThan(redirectsBefore)
    await expect
      .poll(() =>
        app.evaluate(
          () =>
            (globalThis as typeof globalThis & { __redirectGuarded?: unknown }).__redirectGuarded,
        ),
      )
      .toBe(`${fixture.blockedUrl}/not-allowed`)
    await expect.poll(() => remote.url()).toBe(`${fixture.origin}/`)
    expect(app.windows()).toHaveLength(2)
    expect(fixture.counters.blockedConnections).toBe(0)

    await remote.getByLabel('Email address').fill(EMAIL)
    await remote.getByRole('button', { name: 'Send code' }).click()
    await remote.getByLabel('Verification code').fill(CODE)
    await remote.getByRole('link', { name: 'Projects', exact: true }).click()
    await expect(remote.getByRole('link', { name: /Desktop fixture project/ })).toBeVisible()
    await remote.bringToFront()
    expect(
      await remote.evaluate(() =>
        navigator.clipboard.writeText('copied').then(
          () => 'copied',
          () => 'refused',
        ),
      ),
    ).toBe('copied')

    const cacheNames = async () =>
      app.evaluate(({ app: electronAppMain }) => {
        const fileSystem = process.getBuiltinModule('node:fs')
        const directory = electronAppMain.getPath('userData')
        return fileSystem.readdirSync(directory).filter((name) => name.startsWith('cloud-cache'))
      })
    await expect.poll(cacheNames, { timeout: 10_000 }).toHaveLength(1)
    const names = await cacheNames()
    expect(names[0]).toMatch(/^cloud-cache-[0-9a-f]{64}\.json$/)
    const cached = await app.evaluate(({ app: electronAppMain }, name) => {
      const fileSystem = process.getBuiltinModule('node:fs')
      const path = process.getBuiltinModule('node:path')
      return JSON.parse(
        fileSystem.readFileSync(path.join(electronAppMain.getPath('userData'), name), 'utf8'),
      )
    }, names[0])
    expect(fixture.counters.cacheTransients).toBe(1)
    expect(cached.origin).toBe(fixture.origin)
    expect(cached.email).toBe(EMAIL)
    expect(cached.projects).toEqual([
      { id: PROJECT_ID, title: 'Desktop fixture project', created_at_ms: 1 },
    ])
    expect(cached.chats).toEqual([])

    const firstCacheName = names[0]
    await remote.getByRole('button', { name: /^Account/ }).click()
    await remote.getByRole('menuitem', { name: 'Sign out' }).click()
    await expect.poll(() => fixture.counters.logoutStarted).toBe(true)
    await expect.poll(cacheNames, { timeout: 2_000 }).toHaveLength(0)
    await expect(remote.getByLabel('Email address')).toBeVisible()

    await remote.getByLabel('Email address').fill(ALT_EMAIL)
    await remote.getByRole('button', { name: 'Send code' }).click()
    await remote.getByLabel('Verification code').fill(CODE)
    await remote.getByRole('link', { name: 'Projects', exact: true }).click()
    await expect(remote.getByRole('link', { name: /Second fixture project/ })).toBeVisible()
    await expect.poll(cacheNames, { timeout: 10_000 }).toHaveLength(1)
    const secondNames = await cacheNames()
    expect(secondNames[0]).not.toBe(firstCacheName)
    const secondCached = await app.evaluate(({ app: electronAppMain }, name) => {
      const fileSystem = process.getBuiltinModule('node:fs')
      const path = process.getBuiltinModule('node:path')
      return JSON.parse(
        fileSystem.readFileSync(path.join(electronAppMain.getPath('userData'), name), 'utf8'),
      )
    }, secondNames[0])
    expect(secondCached.email).toBe(ALT_EMAIL)
    expect(secondCached.projects).toEqual([
      {
        id: '7cf13a75-b566-4af7-9e79-4ab6147fc6cb',
        title: 'Second fixture project',
        created_at_ms: 2,
      },
    ])

    await remote.close()
    await expect
      .poll(() =>
        app.evaluate(({ BrowserWindow }) => {
          const windows = BrowserWindow.getAllWindows()
          return windows.length === 1 && windows[0].isVisible()
        }),
      )
      .toBe(true)
    await expect(dialog).toHaveCount(0)
    const reopened = app.waitForEvent('window')
    await launcher.getByRole('button', { name: new URL(fixture.origin).host, exact: true }).click()
    await expect((await reopened).getByLabel('Email address')).toBeVisible()
  } finally {
    if (electronApp !== undefined) await electronApp.close().catch(() => {})
    await fixture.close()
    fs.rmSync(userData, { recursive: true, force: true })
  }
})

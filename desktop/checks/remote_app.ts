import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'

import { _electron, type Page } from '@playwright/test'
import { type ElectronApp, packagedExecutable } from './desktop_helpers'
import { openFixture } from './https_fixture'

export type Fixture = Awaited<ReturnType<typeof openFixture>>

export type RemoteApp = {
  app: ElectronApp
  launcher: Page
  fixture: Fixture
  startAgain: () => Promise<Omit<RemoteApp, 'fixture' | 'startAgain'>>
}

export async function connectTo(launcher: Page, address: string): Promise<void> {
  await launcher.getByRole('button', { name: 'Connect to a server' }).click()
  const dialog = launcher.getByRole('dialog', { name: 'Connect to a server' })
  await dialog.getByLabel('Server address').fill(address)
  await dialog.getByRole('button', { name: 'Connect' }).click()
}

export async function trustFixture(
  app: ElectronApp,
  { origin, fingerprint }: Pick<Fixture, 'origin' | 'fingerprint'>,
): Promise<void> {
  await app.evaluate(
    ({ app: electronApp }, trusted) => {
      const { X509Certificate } = process.getBuiltinModule('node:crypto')
      electronApp.on(
        'certificate-error',
        (event, _contents, url, _error, certificate, callback) => {
          const isTrusted =
            new URL(url).origin === trusted.origin &&
            new X509Certificate(certificate.data).fingerprint256 === trusted.fingerprint
          if (isTrusted) event.preventDefault()
          callback(isTrusted)
        },
      )
    },
    { origin, fingerprint },
  )
}

export async function withRemoteApp(use: (opened: RemoteApp) => Promise<void>): Promise<void> {
  const fixture = await openFixture()
  const userData = fs.mkdtempSync(path.join(os.tmpdir(), 'acpc-desktop-remote-'))
  const running: ElectronApp[] = []
  const start = async () => {
    const app = await _electron.launch({
      executablePath: packagedExecutable(),
      chromiumSandbox: true,
      args: [`--user-data-dir=${userData}`],
    })
    running.push(app)
    return { app, launcher: await app.firstWindow() }
  }
  const stop = async () => {
    await running
      .pop()
      ?.close()
      .catch(() => {})
  }
  try {
    await use({
      ...(await start()),
      fixture,
      startAgain: async () => {
        await stop()
        return start()
      },
    })
  } finally {
    await stop()
    await fixture.close()
    fs.rmSync(userData, { recursive: true, force: true })
  }
}

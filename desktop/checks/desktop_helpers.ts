import path from 'node:path'

import { _electron } from '@playwright/test'
import type { Page } from '@playwright/test'

import { resolveUnpackedExecutable } from '../src/host_binary_resolver'

export type ElectronApp = Awaited<ReturnType<typeof _electron.launch>>

export type DialogChoice = {
  key: 'data' | 'workspace'
  value: string
}

export function packagedExecutable(): string {
  return resolveUnpackedExecutable(path.resolve(__dirname, '..', 'dist'))
}

export function debugBinary(name: 'acpc' | 'fake_acp'): string {
  const suffix = process.platform === 'win32' ? '.exe' : ''
  return path.resolve(__dirname, '..', '..', 'target', 'debug', `${name}${suffix}`)
}

export async function openLocalWindow(electronApp: ElectronApp, launcher: Page): Promise<Page> {
  for (let attempt = 0; attempt < 20; attempt += 1) {
    const waiting = electronApp.waitForEvent('window', { timeout: 2_500 }).catch(() => null)
    await launcher.getByRole('button', { name: 'Open local workspace' }).click()
    const window = await waiting
    if (window !== null) return window
    const status = (await launcher.locator('#local-status').textContent()) ?? ''
    if (status !== '' && !status.includes('already open or opening')) {
      throw new Error(`local mode failed to open: ${status}`)
    }
  }
  throw new Error('local window did not open')
}

type DialogOwner = {
  dialog: {
    showOpenDialog: unknown
  }
}

export async function mockDirectoryChooser(electronApp: ElectronApp, choices: readonly DialogChoice[]): Promise<void> {
  await electronApp.evaluate((owner: DialogOwner, queuedChoices: readonly DialogChoice[]) => {
    const queue = [...queuedChoices]
    owner.dialog.showOpenDialog = async (_owner: unknown, options: { properties?: readonly unknown[] }) => {
      const next = queue.shift()
      if (next === undefined) throw new Error('unexpected chooser')
      const properties = options.properties ?? []
      if (!properties.includes('openDirectory')) throw new Error('folder chooser is not a directory picker')
      return { canceled: false, filePaths: [next.value] }
    }
  }, choices)
}

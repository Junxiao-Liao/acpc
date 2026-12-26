import path from 'node:path'

import type { _electron } from '@playwright/test'

import { resolveUnpackedExecutable } from '../src/host_binary_resolver'

export type ElectronApp = Awaited<ReturnType<typeof _electron.launch>>

export function packagedExecutable(): string {
  return resolveUnpackedExecutable(path.resolve(__dirname, '..', 'dist'))
}

export function debugBinary(name: 'acpc' | 'fake_acp'): string {
  const suffix = process.platform === 'win32' ? '.exe' : ''
  return path.resolve(__dirname, '..', '..', 'target', 'debug', `${name}${suffix}`)
}

export async function quit(electronApp: ElectronApp | undefined): Promise<void> {
  if (electronApp === undefined) return
  const quitOutsideTheDebugger = () =>
    electronApp.evaluate(({ app }) => {
      setImmediate(() => app.quit())
    })
  await Promise.all([electronApp.waitForEvent('close'), quitOutsideTheDebugger()]).catch(() =>
    electronApp.close(),
  )
}

type DialogOwner = {
  dialog: {
    showOpenDialog: unknown
  }
}

export async function mockDirectoryChooser(
  electronApp: ElectronApp,
  folders: readonly string[],
): Promise<void> {
  await electronApp.evaluate((owner: DialogOwner, queued: readonly string[]) => {
    const queue = [...queued]
    owner.dialog.showOpenDialog = async (
      _owner: unknown,
      options: { properties?: readonly unknown[] },
    ) => {
      const next = queue.shift()
      if (next === undefined) throw new Error('unexpected chooser')
      const properties = options.properties ?? []
      if (!properties.includes('openDirectory'))
        throw new Error('folder chooser is not a directory picker')
      return { canceled: false, filePaths: [next] }
    }
  }, folders)
}

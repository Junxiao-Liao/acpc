import { execFileSync } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'

import { _electron, expect, type Page } from '@playwright/test'
import {
  debugBinary,
  type ElectronApp,
  mockDirectoryChooser,
  openLocalWindow,
  packagedExecutable,
} from './desktop_helpers'

export type LocalApp = {
  app: ElectronApp
  launcher: Page
  local: Page
  root: string
}

async function chooseFolders(app: ElectronApp, launcher: Page, data: string, workspace: string) {
  await mockDirectoryChooser(app, [
    { key: 'data', value: data },
    { key: 'workspace', value: workspace },
  ])
  await launcher.getByRole('button', { name: 'Custom data folder (optional)' }).click()
  await expect(launcher.locator('#local-path-data-value')).toHaveText(data)
  await launcher.getByRole('button', { name: 'Workspace folder' }).click()
  await expect(launcher.locator('#local-path-workspace-value')).toHaveText(workspace)
}

export async function withLocalApp(
  scenarioFor: (workspace: string) => unknown,
  use: (opened: LocalApp) => Promise<void>,
  {
    prepare,
    env = {},
  }: {
    prepare?: (workspace: string) => void
    env?: Record<string, string>
  } = {},
): Promise<void> {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'acpc-desktop-local-'))
  const workspace = path.join(root, 'workspace')
  const data = path.join(root, 'data')
  fs.mkdirSync(workspace)
  fs.mkdirSync(data)
  prepare?.(workspace)
  execFileSync(debugBinary('acpc'), [
    '--data-dir',
    data,
    'harness',
    'add',
    'fixture',
    debugBinary('fake_acp'),
    '--env',
    `ACPC_FAKE_SCENARIO=${JSON.stringify(scenarioFor(workspace))}`,
    '--default',
  ])
  let app: ElectronApp | undefined
  try {
    app = await _electron.launch({
      executablePath: packagedExecutable(),
      chromiumSandbox: true,
      args: [`--user-data-dir=${path.join(root, 'electron-data')}`],
      env: { ...process.env, ...env } as Record<string, string>,
    })
    const launcher = await app.firstWindow()
    await chooseFolders(app, launcher, data, workspace)
    const local = await openLocalWindow(app, launcher)
    await expect(local).toHaveURL('acpc-local://app/desktop-local.html')
    await local.waitForLoadState('domcontentloaded')
    await expect(local.getByRole('button', { name: /^Model: fixture/ })).toBeVisible()
    await use({ app, launcher, local, root })
  } finally {
    await app?.close().catch(() => {})
    fs.rmSync(root, { recursive: true, force: true })
  }
}

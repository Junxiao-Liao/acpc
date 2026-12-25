import { execFileSync } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'

import { _electron, expect, type Page, test } from '@playwright/test'
import type { ElectronApp } from './desktop_helpers'
import {
  debugBinary,
  mockDirectoryChooser,
  openLocalWindow,
  packagedExecutable,
} from './desktop_helpers'

test.setTimeout(90_000)

function alive(pid: number): boolean {
  try {
    process.kill(pid, 0)
    return true
  } catch {
    return false
  }
}

const transcriptOf = (page: Page) => page.getByRole('list', { name: 'Transcript' })

const sidebarOf = (page: Page) => page.getByRole('navigation', { name: 'Conversations' })

async function openTitleMenu(page: Page) {
  await page.getByRole('heading', { level: 1 }).getByRole('button').click()
}

async function chooseFromTitleMenu(page: Page, name: string) {
  await openTitleMenu(page)
  await page.getByRole('menuitem', { name, exact: true }).click()
}

test('packaged desktop drives local sessions through the sidecar host', async () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'acpc-desktop-local-'))
  const workspace = path.join(root, 'workspace')
  const otherWorkspace = path.join(root, 'other')
  const data = path.join(root, 'data')
  fs.mkdirSync(workspace)
  fs.mkdirSync(otherWorkspace)
  fs.mkdirSync(data)
  const acpcBin = debugBinary('acpc')
  const fakeAcp = debugBinary('fake_acp')
  const scenario = {
    version: 'v1',
    agent_name: 'sidecar-fixture',
    session_id: 'sidecar-session',
    capabilities: { load: true },
    pid_file: path.join(workspace, 'fixture-pid'),
    attach: {
      expect_session_id: 'sidecar-session',
      forbid_replay_from: true,
      steps: [{ type: 'finish' }],
    },
    prompts: [
      {
        steps: [
          { type: 'text', text: 'fixture running' },
          { type: 'wait_cancel' },
          { type: 'finish', stop_reason: 'cancelled' },
        ],
      },
    ],
  }
  execFileSync(acpcBin, [
    '--data-dir',
    data,
    'harness',
    'add',
    'fixture',
    fakeAcp,
    '--env',
    `ACPC_FAKE_SCENARIO=${JSON.stringify(scenario)}`,
    '--default',
  ])
  const executable = packagedExecutable()
  let electronApp: ElectronApp | undefined
  try {
    const app = await _electron.launch({
      executablePath: executable,
      chromiumSandbox: true,
      args: [`--user-data-dir=${path.join(root, 'electron-data')}`],
    })
    electronApp = app
    const launcher = await app.firstWindow()
    await mockDirectoryChooser(app, [
      { key: 'data', value: data },
      { key: 'workspace', value: workspace },
    ])

    await launcher.getByRole('button', { name: 'Custom data folder (optional)' }).click()
    await expect(launcher.locator('#local-path-data-value')).toHaveText(data)
    await launcher.getByRole('button', { name: 'Workspace folder' }).click()
    await expect(launcher.locator('#local-path-workspace-value')).toHaveText(workspace)

    let local = await openLocalWindow(app, launcher)
    await expect(local).toHaveURL('acpc-local://app/desktop-local.html')
    await local.waitForLoadState('domcontentloaded')
    await expect(local.getByRole('button', { name: /^Model: fixture/ })).toBeVisible()
    await expect(local.getByText('What should we do in workspace?')).toBeVisible()
    await expect(local.getByLabel('Message')).toBeEnabled()
    await local.getByLabel('Message').fill('held prompt')
    await local.getByRole('button', { name: 'Send' }).click()
    await expect(transcriptOf(local)).toContainText('fixture running', { timeout: 15_000 })
    await expect(local).toHaveURL(/desktop-local\.html#\/session\/[0-9a-f-]{36}$/)
    await chooseFromTitleMenu(local, 'Details')
    await expect(local.getByLabel('Conversation details')).toBeVisible()
    await local.getByLabel('Conversation details').getByRole('button', { name: 'Close' }).click()
    await expect(local.getByLabel('Conversation details')).toHaveCount(0)

    const isolation = await local.evaluate(() => {
      const target = window as unknown as Record<string, unknown>
      const exposed = target.acpcLocal
      const exposedObject =
        typeof exposed === 'object' && exposed !== null
          ? (exposed as Record<string, unknown>)
          : null
      return {
        require: typeof target.require === 'undefined',
        process: typeof target.process === 'undefined',
        acpcLauncher: typeof target.acpcLauncher === 'undefined',
        keys: exposedObject !== null ? Object.keys(exposedObject).sort() : null,
        functions:
          exposedObject !== null &&
          Object.values(exposedObject).every((value) => typeof value === 'function'),
      }
    })
    expect(isolation.require).toBe(true)
    expect(isolation.process).toBe(true)
    expect(isolation.acpcLauncher).toBe(true)
    expect(isolation.keys).toEqual([
      'attention',
      'bridgeConnect',
      'bridgeDisconnect',
      'bridgeStatus',
      'cancelTurn',
      'controls',
      'create',
      'decisions',
      'deleteHarness',
      'deleteProfile',
      'events',
      'form',
      'harnesses',
      'history',
      'notify',
      'openOtherFolder',
      'pollLogin',
      'probeHarness',
      'profiles',
      'prompt',
      'registryCatalog',
      'release',
      'resolveForm',
      'resolvePermission',
      'resume',
      'saveHarness',
      'saveProfile',
      'saveSettings',
      'saveTierSetup',
      'searchFiles',
      'searchModels',
      'sessions',
      'setEffort',
      'setMode',
      'setModel',
      'settings',
      'skills',
      'startLogin',
      'subscribeSession',
      'switchHarness',
      'syncRegistry',
      'tierSetup',
      'workspaceFolder',
    ])
    expect(isolation.functions).toBe(true)

    const pid = Number(fs.readFileSync(path.join(workspace, 'fixture-pid'), 'utf8').trim())
    expect(alive(pid)).toBe(true)
    await local.close()
    await expect.poll(() => alive(pid), { timeout: 20_000 }).toBe(false)
    await expect
      .poll(() =>
        app.evaluate(({ BrowserWindow }) => {
          const windows = BrowserWindow.getAllWindows()
          return windows.length === 1 && windows[0].isVisible()
        }),
      )
      .toBe(true)

    local = await openLocalWindow(app, launcher)
    await expect(local).toHaveURL('acpc-local://app/desktop-local.html')
    await local.waitForLoadState('domcontentloaded')
    await sidebarOf(local).getByRole('link', { name: 'held prompt' }).click()
    await expect(transcriptOf(local)).toContainText('held prompt', { timeout: 15_000 })
    await expect(transcriptOf(local)).toContainText('fixture running')
    await expect(local.getByLabel('Message')).toBeEnabled({ timeout: 10_000 })
    await local.getByLabel('Message').fill('second check')
    await local.getByRole('button', { name: 'Send' }).click()
    await expect(transcriptOf(local)).toContainText('second check', { timeout: 15_000 })

    const stoppedPid = Number(fs.readFileSync(path.join(workspace, 'fixture-pid'), 'utf8').trim())
    await chooseFromTitleMenu(local, 'Stop session')
    await expect.poll(() => alive(stoppedPid), { timeout: 20_000 }).toBe(false)
    await openTitleMenu(local)
    await expect(local.getByRole('menuitem', { name: 'Continue session' })).toBeVisible()
    await local.reload()
    await local.waitForLoadState('domcontentloaded')
    await expect(transcriptOf(local)).toContainText('held prompt', { timeout: 15_000 })
    await expect(transcriptOf(local)).toContainText('second check')

    await mockDirectoryChooser(app, [{ key: 'workspace', value: otherWorkspace }])
    await local.getByRole('link', { name: 'New session' }).click()
    const reopened = app.waitForEvent('window', { timeout: 30_000 })
    await local.getByRole('button', { name: 'Folder workspace' }).click()
    await local.getByRole('menuitem', { name: 'Open another folder' }).click()
    const other = await reopened
    await expect(other.getByText('What should we do in other?')).toBeVisible({ timeout: 15_000 })
    await expect(sidebarOf(other).getByRole('link', { name: 'held prompt' })).toBeVisible()
    expect(local.isClosed()).toBe(true)
  } finally {
    if (electronApp !== undefined) await electronApp.close().catch(() => {})
    fs.rmSync(root, { recursive: true, force: true })
  }
})

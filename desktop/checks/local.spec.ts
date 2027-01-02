import fs from 'node:fs'
import path from 'node:path'

import { expect, type Page, test } from '@playwright/test'
import { mockDirectoryChooser, nextWindow } from './desktop_helpers'
import { withLocalApp } from './local_app'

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
  const scenario = (workspace: string) => ({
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
  })
  await withLocalApp(scenario, async ({ app, launcher, local: opened, root }) => {
    const workspace = path.join(root, 'workspace')
    const otherWorkspace = path.join(root, 'other')
    fs.mkdirSync(otherWorkspace)
    let local = opened
    await expect(local.getByText('What should we do in workspace?')).toBeVisible()
    await expect(local.getByLabel('Message')).toBeEnabled()
    await local.getByLabel('Message').fill('held prompt')
    await local.getByRole('button', { name: 'Send' }).click()
    await expect(transcriptOf(local)).toContainText('fixture running')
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
      'boards',
      'bridgeConnect',
      'bridgeDisconnect',
      'bridgeStatus',
      'cancelLogin',
      'cancelTurn',
      'controls',
      'create',
      'decisions',
      'deleteHarness',
      'events',
      'form',
      'harnesses',
      'hasOwnMenu',
      'history',
      'notify',
      'openMenu',
      'openOtherFolder',
      'openSessionFolder',
      'pollLogin',
      'postToBoard',
      'probeHarness',
      'prompt',
      'readBoard',
      'registryCatalog',
      'release',
      'remoteAccount',
      'renameHarness',
      'resolveForm',
      'resolvePermission',
      'resume',
      'saveHarness',
      'saveSettings',
      'saveTierSetup',
      'searchFiles',
      'searchModels',
      'sessions',
      'setEffort',
      'setMode',
      'setModel',
      'settings',
      'showTheme',
      'signInRemote',
      'signInRemoteByToken',
      'signOutRemote',
      'skills',
      'startLogin',
      'subscribeSession',
      'switchHarness',
      'syncRegistry',
      'tierSetup',
      'watchBridge',
      'watchCommands',
      'workspaceFolder',
    ])
    expect(isolation.functions).toBe(true)

    const startedAfter = async (earlier?: number): Promise<number> => {
      let started = 0
      await expect(() => {
        started = Number(fs.readFileSync(path.join(workspace, 'fixture-pid'), 'utf8').trim())
        expect(started).toBeGreaterThan(0)
        expect(started).not.toBe(earlier)
      }).toPass()
      return started
    }
    const pid = await startedAfter()
    expect(alive(pid)).toBe(true)
    await local.getByLabel('Message').fill('not sent yet')
    await local.close()
    await expect.poll(() => alive(pid)).toBe(false)
    await expect
      .poll(() =>
        app.evaluate(({ BrowserWindow }) => {
          const windows = BrowserWindow.getAllWindows()
          return windows.length === 1 && windows[0].isVisible()
        }),
      )
      .toBe(true)

    const again = nextWindow(app)
    await launcher.getByRole('button', { name: 'workspace', exact: true }).click()
    local = await again
    await expect(local).toHaveURL('acpc-local://app/desktop-local.html')
    await local.waitForLoadState('domcontentloaded')
    await sidebarOf(local).getByRole('link', { name: 'held prompt' }).click()
    await expect(transcriptOf(local)).toContainText('held prompt')
    await expect(transcriptOf(local)).toContainText('fixture running')
    await expect(local.getByLabel('Message')).toBeEnabled()
    await expect(local.getByLabel('Message')).toHaveValue('not sent yet')
    await local.getByLabel('Message').fill('second check')
    await local.getByRole('button', { name: 'Send' }).click()
    await expect(transcriptOf(local)).toContainText('second check')

    const stoppedPid = await startedAfter(pid)
    await expect(transcriptOf(local).getByText('fixture running')).toHaveCount(2)
    expect(alive(stoppedPid)).toBe(true)
    await chooseFromTitleMenu(local, 'Stop session')
    await expect.poll(() => alive(stoppedPid)).toBe(false)
    await openTitleMenu(local)
    await expect(local.getByRole('menuitem', { name: 'Continue session' })).toBeVisible()
    await local.reload()
    await local.waitForLoadState('domcontentloaded')
    await expect(transcriptOf(local)).toContainText('held prompt')
    await expect(transcriptOf(local)).toContainText('second check')

    await mockDirectoryChooser(app, [otherWorkspace])
    await local.getByRole('link', { name: 'New session' }).click()
    const reopened = nextWindow(app)
    await local.getByRole('button', { name: 'Folder workspace' }).click()
    await local.getByRole('menuitem', { name: 'Open another folder' }).click()
    const other = await reopened
    await expect(other.getByText('What should we do in other?')).toBeVisible()
    await expect(sidebarOf(other).getByRole('link', { name: 'held prompt' })).toBeVisible()
    await expect(transcriptOf(local)).toHaveCount(0)
    await sidebarOf(local).getByRole('link', { name: 'held prompt' }).click()
    await expect(transcriptOf(local)).toContainText('second check')
  })
})

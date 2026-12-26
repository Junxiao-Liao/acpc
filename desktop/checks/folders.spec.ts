import fs from 'node:fs'
import path from 'node:path'

import { expect, type Page, test } from '@playwright/test'
import { type ElectronApp, mockDirectoryChooser } from './desktop_helpers'
import { ECHO, startSession, transcript } from './echo_session'
import { withLocalApp } from './local_app'

test.setTimeout(90_000)

const visibleWindows = (app: ElectronApp) =>
  app.evaluate(
    ({ BrowserWindow }) =>
      BrowserWindow.getAllWindows().filter((window) => window.isVisible()).length,
  )

async function openAnotherFolder(page: Page, folder: string) {
  await page.getByRole('link', { name: 'New session' }).click()
  await page.getByRole('button', { name: `Folder ${folder}` }).click()
  await page.getByRole('menuitem', { name: 'Open another folder' }).click()
}

test('several folders stay open and work beside each other', async () => {
  await withLocalApp(
    () => ECHO,
    async ({ app, local, root }) => {
      const workspace = path.join(root, 'workspace')
      const other = path.join(root, 'other')
      fs.mkdirSync(other)
      await startSession(local)

      await mockDirectoryChooser(app, [other, workspace, other])
      const opened = app.waitForEvent('window', { timeout: 30_000 })
      await local.getByRole('link', { name: 'New session' }).click()
      await local.getByLabel('Message').fill('only for workspace')
      await openAnotherFolder(local, 'workspace')
      const second = await opened
      await expect(second.getByText('What should we do in other?')).toBeVisible({ timeout: 15_000 })
      await expect(second.getByLabel('Message')).toHaveValue('')
      await startSession(second)
      expect(await visibleWindows(app)).toBe(2)

      await openAnotherFolder(second, 'other')
      await openAnotherFolder(second, 'other')
      await expect(second.getByText('What should we do in other?')).toBeVisible()
      expect(await visibleWindows(app)).toBe(2)

      await second.close()
      await expect.poll(() => visibleWindows(app)).toBe(1)
      await local.getByRole('link', { name: 'warm up' }).first().click()
      await local.getByLabel('Message').fill('still here')
      await local.getByRole('button', { name: 'Send' }).click()
      await expect(transcript(local)).toContainText('echo: still here', { timeout: 15_000 })
    },
  )
})

test('a session of another folder continues in the window of its folder', async () => {
  await withLocalApp(
    () => ECHO,
    async ({ app, local, root }) => {
      const other = path.join(root, 'other')
      fs.mkdirSync(other)
      await startSession(local)
      const address = local.url()
      await local.getByRole('link', { name: 'New session' }).click()

      await mockDirectoryChooser(app, [other])
      const opened = app.waitForEvent('window', { timeout: 30_000 })
      await openAnotherFolder(local, 'workspace')
      const second = await opened
      const continueFromSecond = async () => {
        await second.getByRole('heading', { level: 1 }).getByRole('button').click()
        await second.getByRole('menuitem', { name: 'Continue session' }).click()
      }
      await second.getByRole('link', { name: 'warm up' }).click()
      await expect(transcript(second)).toContainText('echo: warm up', { timeout: 15_000 })
      await continueFromSecond()
      await expect(local).toHaveURL(address)
      await expect(transcript(local)).toContainText('echo: warm up', { timeout: 15_000 })

      await local.close()
      const reopened = app.waitForEvent('window', { timeout: 30_000 })
      await continueFromSecond()
      const again = await reopened
      await expect(again).toHaveURL(address, { timeout: 15_000 })
      await expect(transcript(again)).toContainText('echo: warm up', { timeout: 15_000 })
      await expect(second.getByText('Could not continue')).toHaveCount(0)

      await again.close()
      const workspace = path.join(root, 'workspace')
      fs.renameSync(workspace, path.join(root, 'moved'))
      await continueFromSecond()
      await expect(transcript(second)).toContainText(
        `Continues in ${other} from the saved history. It was in ${workspace} before`,
        { timeout: 15_000 },
      )
    },
  )
})

test('a folder that does not open says why', async () => {
  await withLocalApp(
    () => ECHO,
    async ({ app, launcher, local, root }) => {
      const broken = path.join(root, 'broken')
      fs.mkdirSync(path.join(broken, 'acpc.db'), { recursive: true })
      await local.close()
      await mockDirectoryChooser(app, [broken])
      await launcher.getByRole('button', { name: 'Data in data' }).click()
      await launcher.getByRole('menuitem', { name: 'Choose a data folder' }).click()
      await expect(launcher.getByRole('button', { name: 'Data in broken' })).toBeVisible()
      await launcher.getByRole('button', { name: 'workspace', exact: true }).click()
      const problem = launcher.getByRole('listitem').getByRole('alert')
      await expect(problem).toContainText('This folder did not open.')
      await expect(problem).toContainText('failed to create local acpc database')
      expect(await visibleWindows(app)).toBe(1)
      fs.renameSync(path.join(root, 'workspace'), path.join(root, 'moved'))
      await launcher.getByRole('button', { name: 'workspace', exact: true }).click()
      await expect(problem).toHaveText('This folder was not found.')
    },
  )
})

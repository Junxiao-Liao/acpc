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
      await openAnotherFolder(local, 'workspace')
      const second = await opened
      await expect(second.getByText('What should we do in other?')).toBeVisible({ timeout: 15_000 })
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

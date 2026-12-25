import fs from 'node:fs'
import path from 'node:path'

import { expect, test } from '@playwright/test'
import { ECHO, startSession, transcript } from './echo_session'
import { withLocalApp } from './local_app'

test.setTimeout(90_000)

test('the local page may copy text and save its own files, and nothing else', async () => {
  await withLocalApp(
    () => ECHO,
    async ({ app, local, root }) => {
      await startSession(local)
      await transcript(local).getByRole('button', { name: 'Copy' }).last().click()
      await expect(transcript(local).getByRole('button', { name: 'Copied' })).toBeVisible()
      expect(await app.evaluate(({ clipboard }) => clipboard.readText())).toBe('echo: warm up')

      const saved = path.join(root, 'report.md')
      await app.evaluate(({ BrowserWindow }, target) => {
        const window = BrowserWindow.getAllWindows().find(({ webContents }) =>
          webContents.getURL().startsWith('acpc-local:'),
        )
        window?.webContents.session.on('will-download', (_event, item) => item.setSavePath(target))
      }, saved)
      await local.evaluate(() => {
        const link = document.createElement('a')
        link.href = URL.createObjectURL(new Blob(['# Report\n'], { type: 'text/markdown' }))
        link.download = 'report.md'
        link.click()
      })
      await expect
        .poll(() => fs.existsSync(saved) && fs.readFileSync(saved, 'utf8'))
        .toBe('# Report\n')
      await expect(
        local.evaluate(() =>
          navigator.clipboard.readText().then(
            () => 'read',
            () => 'refused',
          ),
        ),
      ).resolves.toBe('refused')
    },
  )
})

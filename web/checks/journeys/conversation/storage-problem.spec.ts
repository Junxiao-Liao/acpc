import { expect } from '@playwright/test'
import { openDesktopPage } from '../../gallery/desktopPage'
import { SESSION_IDS } from '../../gallery/samples/desktop'
import { watchLocalHost } from '../../support/localHost'
import { test } from '../../support/test'

test('a session says while it cannot be saved', async ({ page }) => {
  const id = SESSION_IDS.running
  await openDesktopPage(page, {}, '#/sessions')
  const host = await watchLocalHost(page)
  await page.evaluate((hash) => {
    location.hash = hash
  }, `#/session/${id}`)
  await expect(page.getByRole('textbox', { name: 'Message' })).toBeVisible()
  const problem = (error: string | null) => [
    { logical_session_id: id, seq: 0, kind: 'storage_problem', error },
  ]
  const notice = page.getByText('Cannot save the conversation: database or disk is full')
  await host.send(problem('database or disk is full'))
  await expect(notice).toBeVisible()
  await host.send(problem(null))
  await expect(notice).toHaveCount(0)
})

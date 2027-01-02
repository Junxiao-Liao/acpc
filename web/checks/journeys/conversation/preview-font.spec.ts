import { expect, type Page } from '@playwright/test'
import { openDesktopPage } from '../../gallery/desktopPage'
import { runningConversation } from '../../gallery/samples/conversations'
import { SESSION_IDS } from '../../gallery/samples/desktop'
import { answered, eventLog, finished } from '../../gallery/samples/eventLog'
import { openTemporaryChat } from '../../support/actions'
import { answer, mockTemporaryChat, sessionEvent } from '../../support/api'
import { watchLocalHost } from '../../support/localHost'
import { test } from '../../support/test'

const CHAT = '5f0f7f0e-52cb-4a0c-8f5e-0c4f3e2f7b61'
const NOTE = '```markdown\n# Hand-over\n\nThe nightly import runs again.\n```'

async function openInBrowser(page: Page) {
  const log = [
    { kind: 'prompt_submitted', text: 'Write the note.' },
    answer(NOTE),
    { kind: 'prompt_finished' },
  ].map((event, index) => sessionEvent(CHAT, index + 1, event))
  await mockTemporaryChat(page, CHAT, () => log)
  await openTemporaryChat(page)
}

async function openInDesktopApp(page: Page) {
  const id = SESSION_IDS.running
  await openDesktopPage(page, {}, '#/sessions')
  const host = await watchLocalHost(page)
  await page.evaluate((hash) => {
    location.hash = hash
  }, `#/session/${id}`)
  await expect(page.getByRole('list', { name: 'Transcript' })).toBeVisible()
  const known = runningConversation(id).length
  await host.send(
    eventLog(id, [answered('note', NOTE), finished('turn-1')]).map((event) => ({
      ...event,
      seq: event.seq + known,
    })),
  )
}

const fontsOfPreview = async (page: Page) => {
  const preview = await page.locator('iframe').elementHandle()
  const frame = await preview?.contentFrame()
  return frame?.evaluate(() =>
    [...document.fonts].map(({ family, status }) => `${family.replaceAll('"', '')} ${status}`),
  )
}

for (const [place, open] of Object.entries({
  'the browser': openInBrowser,
  'the desktop app': openInDesktopApp,
}))
  test(`a previewed file has the font of the app in ${place}`, async ({ page }) => {
    await open(page)
    await page.getByRole('button', { name: 'Preview Markdown', exact: true }).click()
    await expect(
      page.frameLocator('iframe').getByRole('heading', { name: 'Hand-over' }),
    ).toBeVisible()
    await expect.poll(() => fontsOfPreview(page)).toEqual(['Inter Variable loaded'])
  })

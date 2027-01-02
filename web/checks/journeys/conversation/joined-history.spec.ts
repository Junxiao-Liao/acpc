import { expect, type Page } from '@playwright/test'
import { openDesktopPage } from '../../gallery/desktopPage'
import { SESSION_IDS } from '../../gallery/samples/desktop'
import { agentUpdate, asked, eventLog, finished } from '../../gallery/samples/eventLog'
import { watchLocalHost } from '../../support/localHost'
import { test } from '../../support/test'

const NOT_SHOWN = 'Part of this conversation could not be shown'

const transcript = (page: Page) => page.getByRole('list', { name: 'Transcript' })

const answer = (messageId: string, text: string) =>
  agentUpdate({ sessionUpdate: 'agent_message', messageId, content: [{ type: 'text', text }] })

async function openPage(page: Page, lost: object[]) {
  const id = SESSION_IDS.repair
  await openDesktopPage(page, {}, '#/sessions')
  const host = await watchLocalHost(page)
  const [question, reply, end] = eventLog(id, [
    asked('turn-1', 'What was found?'),
    answer('answer-1', 'Two things.'),
    finished('turn-1'),
  ])
  await host.replyWith('history', {
    version: 1,
    logical_session_id: id,
    head: 900,
    floor: 1,
    before: null,
    state: [],
    events: [question, ...lost, { ...reply, seq: 500 }, { ...end, seq: 700 }],
    joined: true,
  })
  await page.evaluate((hash) => {
    location.hash = hash
  }, `#/session/${id}`)
  await expect(transcript(page).getByText('Two things.')).toBeVisible()
  return { host, id }
}

test('numbers left out by joined updates are not shown as a loss', async ({ page }) => {
  const { host, id } = await openPage(page, [])
  await expect(page.getByText(NOT_SHOWN)).toHaveCount(0)
  const later = eventLog(id, [asked('turn-2', 'And then?'), answer('answer-2', 'Nothing more.')])
  await host.send(later.map((event) => ({ ...event, seq: event.seq + 900 })))
  await expect(transcript(page).getByText('Nothing more.')).toBeVisible()
  await expect(page.getByText(NOT_SHOWN)).toHaveCount(0)
})

test('an event that cannot be read is still named', async ({ page }) => {
  await openPage(page, [{ damaged: true }])
  await expect(page.getByText(NOT_SHOWN)).toBeVisible()
})

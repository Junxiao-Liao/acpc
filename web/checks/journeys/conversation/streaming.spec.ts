import { expect } from '@playwright/test'
import { openDesktopPage } from '../../gallery/desktopPage'
import { runningConversation } from '../../gallery/samples/conversations'
import { SESSION_IDS } from '../../gallery/samples/desktop'
import { answered, eventLog } from '../../gallery/samples/eventLog'
import { watchLocalHost } from '../../support/localHost'
import { test } from '../../support/test'

const REPLY = [
  'The **nightly import** drops _renamed_ stations, see `stations.rs`.\n\n',
  '- [x] **Compare** both lists\n- [ ] Read [the notes](https://example.org/notes_(old))\n\n',
  '| Day | Rows |\n|---|--:|\n| **Monday** | `1240` |\n\n',
  'Then 2 * 3 rows of snake_case_names stay as they are.',
].join('')

const RAW_MARKS = /\*\*|`|\]\(|\[[ x]?\]|\[the|\|| _|--/

test('an answer never shows unfinished marks while it is written', async ({ page }) => {
  await openDesktopPage(page, {}, '#/sessions')
  const host = await watchLocalHost(page)
  const id = SESSION_IDS.running
  await page.evaluate((hash) => {
    location.hash = hash
  }, `#/session/${id}`)
  const transcript = page.getByRole('list', { name: 'Transcript' })
  await expect(transcript).toBeVisible()
  const known = runningConversation(id).length
  const events = eventLog(
    id,
    [...REPLY].map((letter) => answered('message-grows', letter)),
  ).map((event) => ({ ...event, seq: event.seq + known }))
  const reply = transcript.locator('.markdown-body').last()
  for (let start = 0; start < events.length; start += 3) {
    await host.send(events.slice(start, start + 3))
    if (start === 0) await expect(reply).toHaveText(/^The/)
    await page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => resolve(null))))
    expect(await reply.innerText()).not.toMatch(RAW_MARKS)
  }
  await expect(reply.getByRole('strong')).toHaveText(['nightly import', 'Compare', 'Monday'])
  await expect(reply.getByRole('link', { name: 'the notes' })).toHaveAttribute(
    'href',
    'https://example.org/notes_(old)',
  )
  await expect(reply).toContainText('Then 2 * 3 rows of snake_case_names stay as they are.')
})

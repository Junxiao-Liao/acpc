import { expect, type Page } from '@playwright/test'
import { openDesktopPage } from '../../gallery/desktopPage'
import { openHostedPage } from '../../gallery/hostedPage'
import { WORK_IDS } from '../../gallery/samples/catalog'
import {
  longCodeConversation,
  runningConversation,
  thinkingConversation,
} from '../../gallery/samples/conversations'
import { SESSION_IDS } from '../../gallery/samples/desktop'
import {
  answered,
  answeredWithoutId,
  asked,
  eventLog,
  finished,
  permissionRequested,
  type SampleEvent,
  type SampleStep,
  tool,
  worksAgain,
} from '../../gallery/samples/eventLog'
import { sendByEnter, untilKeysAnswer } from '../../support/actions'
import { watchLocalHost } from '../../support/localHost'
import { test } from '../../support/test'

const DECISION = 'dddddddd-0000-4000-8000-000000000001'

const transcript = (page: Page) => page.getByRole('list', { name: 'Transcript' })
const message = (page: Page) => page.getByLabel('Message', { exact: true })
const waiting = (page: Page) => page.getByRole('list', { name: 'Waiting messages' })
const approval = (page: Page) => page.getByRole('region', { name: 'Waiting for your answer' })

const distanceToEnd = (page: Page) =>
  transcript(page).evaluate((list) => {
    let area = list.parentElement
    while (area !== null && getComputedStyle(area).overflowY !== 'auto') area = area.parentElement
    return area === null ? -1 : area.scrollHeight - area.scrollTop - area.clientHeight
  })

async function openSession(page: Page, id: string) {
  await openDesktopPage(page, {}, '#/sessions')
  const host = await watchLocalHost(page)
  await showSession(page, id)
  return host
}

async function showSession(page: Page, id: string) {
  await page.evaluate((hash) => {
    location.hash = hash
  }, `#/session/${id}`)
  await expect(message(page)).toBeVisible()
}

const after = (known: SampleEvent[], id: string, steps: SampleStep[]) =>
  eventLog(id, steps).map((event) => ({ ...event, seq: event.seq + known.length }))

test('a waiting message can be edited or removed until it was taken', async ({ page }) => {
  const id = SESSION_IDS.running
  const host = await openSession(page, id)
  await host.replyWith('cancelTurn', { requested: true })
  await expect(waiting(page).getByRole('listitem')).toHaveCount(2)
  await message(page).fill('Then stop.')
  await waiting(page).getByRole('button', { name: 'Edit this message' }).first().click()
  await expect(message(page)).toHaveValue(
    'Also list the days that have to run again.\n\nThen stop.',
  )
  await expect(message(page)).toBeFocused()
  expect(await host.callsOf('cancelTurn')).toEqual([[id, 'turn-2']])
  await host.send(
    after(runningConversation(id), id, [{ kind: 'queued_prompt_discarded', turn_id: 'turn-2' }]),
  )
  await expect(waiting(page).getByRole('listitem')).toHaveCount(1)

  await host.replyWith('cancelTurn', { requested: false })
  await waiting(page).getByRole('button', { name: 'Remove this message' }).click()
  await expect(waiting(page).getByText('Already taken')).toBeVisible()
})

test('the conversation follows a running reply until the reader scrolls up', async ({ page }) => {
  const id = SESSION_IDS.longCode
  const host = await openSession(page, id)
  await expect.poll(() => distanceToEnd(page)).toBeLessThan(2)
  const growing = Array.from({ length: 40 }, (_, index) =>
    answered('message-9', `Paragraph ${index} of a reply that is still being written.\n\n`),
  )
  const reply = [
    asked('turn-9', 'Tell me more.'),
    ...growing,
    answered('message-9', `${'More text. '.repeat(400)}\n\n`),
  ]
  const events = after(longCodeConversation(id), id, reply)
  await host.send(events.slice(0, -1))
  await expect(transcript(page)).toContainText('Paragraph 39')
  await expect.poll(() => distanceToEnd(page)).toBeLessThan(2)

  await transcript(page).hover()
  await page.mouse.wheel(0, -900)
  const jump = page.getByRole('button', { name: 'Jump to latest' })
  await expect(jump).toBeVisible()
  const before = await distanceToEnd(page)
  await host.send(events.slice(-1))
  await expect.poll(() => distanceToEnd(page)).toBeGreaterThan(before)
  await jump.press('Enter')
  await expect.poll(() => distanceToEnd(page)).toBeLessThan(2)
  await expect(jump).toHaveCount(0)
  await expect(message(page)).toBeFocused()
})

test('a small scroll upwards is enough to stay in place while a reply grows', async ({ page }) => {
  const id = SESSION_IDS.longCode
  const host = await openSession(page, id)
  const events = after(
    longCodeConversation(id),
    id,
    Array.from({ length: 4 }, () => answered('message-9', `${'More text. '.repeat(400)}\n\n`)),
  )
  await host.send(events.slice(0, 1))
  await expect.poll(() => distanceToEnd(page)).toBeLessThan(2)
  await transcript(page).hover()
  for (let step = 0; step < 5; step += 1) await page.mouse.wheel(0, -4)
  await expect.poll(() => distanceToEnd(page)).toBeGreaterThan(18)
  await host.send(events.slice(1, 3))
  await expect.poll(() => distanceToEnd(page)).toBeGreaterThan(200)
  await page.mouse.wheel(0, 100_000)
  await expect.poll(() => distanceToEnd(page)).toBeLessThan(2)
  await host.send(events.slice(3))
  await expect.poll(() => distanceToEnd(page)).toBeLessThan(2)
})

test('text after a question or a report of a worker is a message of its own', async ({ page }) => {
  const id = SESSION_IDS.running
  const host = await openSession(page, id)
  await host.send(
    after(runningConversation(id), id, [
      answeredWithoutId('I have to remove '),
      answeredWithoutId('files.'),
      permissionRequested(DECISION, 'Remove the build folder: rm -rf target'),
      answeredWithoutId('The folder is gone.'),
      worksAgain,
      answeredWithoutId('The worker is done as well.'),
    ]),
  )
  for (const said of [
    'I have to remove files.',
    'The folder is gone.',
    'The worker is done as well.',
  ])
    await expect(transcript(page).getByText(said, { exact: true })).toBeVisible()
})

test('a reply without any text says so', async ({ page }) => {
  const id = SESSION_IDS.running
  const host = await openSession(page, id)
  await host.send(
    after(runningConversation(id), id, [
      finished('turn-1'),
      asked('turn-9', 'Are you there?'),
      finished('turn-9'),
    ]),
  )
  await expect(transcript(page).getByText('No answer', { exact: true })).toHaveCount(1)
})

test('an approval never takes the keyboard and is answered with the arrow keys', async ({
  page,
}) => {
  const id = SESSION_IDS.running
  const host = await openSession(page, id)
  await host.replyWith('resolvePermission', { status: 'resolved' })
  await message(page).fill('I am typing ')
  const requested = permissionRequested(DECISION, 'Remove the build folder: rm -rf target')
  await host.replyWith('decisions', [{ type: 'permission', card: requested.card }])
  await host.send(after(runningConversation(id), id, [requested]))
  await expect(approval(page)).toBeVisible()
  await expect(message(page)).toBeFocused()
  await page.keyboard.type('on')
  await page.keyboard.press('Shift+Enter')
  await expect(message(page)).toHaveValue('I am typing on\n')
  expect(await host.callsOf('resolvePermission')).toEqual([])

  await approval(page).getByRole('button', { name: 'Allow once' }).focus()
  await page.keyboard.press('ArrowRight')
  await page.keyboard.press('ArrowRight')
  await expect(approval(page).getByRole('button', { name: 'Deny' })).toBeFocused()
  await untilKeysAnswer(approval(page))
  await page.keyboard.press('Enter')
  await expect.poll(() => host.callsOf('resolvePermission')).toEqual([[id, DECISION, 'deny']])
})

test('steps, changes and long code open in place', async ({ page }) => {
  await openSession(page, SESSION_IDS.repair)
  const steps = transcript(page).getByRole('button', { name: 'Ran 2 commands, edited 1 file' })
  await expect(steps).toHaveAttribute('aria-expanded', 'false')
  await steps.click()
  const edit = transcript(page).getByRole('button', { name: /^Edited/ })
  await edit.click()
  await expect(transcript(page).getByText('trim()').first()).toBeVisible()
  await edit.click()
  await steps.click()
  await expect(edit).toHaveCount(0)

  await showSession(page, SESSION_IDS.longCode)
  const code = transcript(page).locator('pre').first()
  await expect(code).toBeVisible()
  const folded = (await code.boundingBox())?.height ?? 0
  await transcript(page)
    .getByRole('button', { name: /^Show (all|\d+)/ })
    .first()
    .click()
  await expect.poll(async () => (await code.boundingBox())?.height ?? 0).toBeGreaterThan(folded)
})

test('an open step stays open when a second step forms a group', async ({ page }) => {
  const id = SESSION_IDS.thinking
  const host = await openSession(page, id)
  const thought = transcript(page).getByRole('button', { name: 'Thinking' })
  await thought.click()
  const body = transcript(page).getByText('The count drops only on days with a renamed station.')
  await expect(thought).toHaveAttribute('aria-expanded', 'true')
  await expect(thought).toBeFocused()
  await expect(body).toBeVisible()

  await host.send(
    after(thinkingConversation(id), id, [
      tool({
        id: 'read-live',
        title: 'Read import/stations.rs',
        kind: 'read',
        path: 'import/stations.rs',
        status: 'in_progress',
        input: { path: 'import/stations.rs' },
      }),
    ]),
  )
  const group = transcript(page).getByRole('button', { name: 'Reading import/stations.rs' })
  await expect(group).toHaveAttribute('aria-expanded', 'false')
  const finishedThought = transcript(page).getByRole('button', { name: /^Thought/ })
  await expect(finishedThought).toHaveAttribute('aria-expanded', 'true')
  await expect(finishedThought).toBeFocused()
  await expect(body).toBeVisible()

  await finishedThought.click()
  await expect(finishedThought).toHaveCount(0)
  await expect(body).toHaveCount(0)

  await group.click()
  await expect(group).toHaveAttribute('aria-expanded', 'true')
  await finishedThought.click()
  await expect(body).toBeVisible()
  await group.click()
  await expect(group).toHaveAttribute('aria-expanded', 'false')
  await expect(finishedThought).toHaveCount(0)
  await expect(body).toHaveCount(0)
})

test('a failed reply says why and can be asked for again', async ({ page }) => {
  const host = await openSession(page, SESSION_IDS.failed)
  await host.replyWith('prompt', { turn_id: 'turn-9' })
  await expect(transcript(page).getByText('The harness ended before it answered')).toBeVisible()
  await transcript(page).getByRole('button', { name: 'Try again' }).click()
  await expect
    .poll(() => host.callsOf('prompt'))
    .toEqual([[SESSION_IDS.failed, 'Compare the two timetables and list what differs.']])
})

test('a message over the limit stays in the box and says why', async ({ page }) => {
  const host = await openSession(page, SESSION_IDS.repair)
  await host.replyWith('prompt', { turn_id: 'turn-9' })
  await message(page).fill('x'.repeat(4 * 1024 * 1024 + 1))
  await expect(page.getByText('This message is too long to send at once.')).toBeVisible()
  await message(page).press('Enter')
  expect(await host.callsOf('prompt')).toEqual([])
  await message(page).fill('short again')
  await expect(page.getByText('This message is too long to send at once.')).toHaveCount(0)
  await sendByEnter(message(page))
  await expect.poll(() => host.callsOf('prompt')).toEqual([[SESSION_IDS.repair, 'short again']])
})

test('a draft stays while the computer of a session is offline', async ({ page }) => {
  await openHostedPage(page, {}, `/#/session/${WORK_IDS.offline}`)
  await expect(page.getByText('Offline, reconnecting')).toBeVisible()
  await message(page).fill('Keep this until it is back')
  await message(page).press('Enter')
  await expect(message(page)).toHaveValue('Keep this until it is back')
  await expect(page.getByRole('button', { name: 'Send' })).toBeDisabled()
})

test('a new session is named after its first message at once', async ({ page }) => {
  const id = 'ffffffff-0000-4000-8000-000000000001'
  await openDesktopPage(page)
  const host = await watchLocalHost(page)
  await host.replyWith('create', { id }, 201)
  await host.replyWith('prompt', { turn_id: 'turn-1' }, 202)
  await host.replyWith('sessions', [
    { id, cwd: '/home/reader/import', created_at_ms: 0, active: true, harness: 'codex' },
  ])
  await message(page).fill('Sort the stations\nby their code')
  await sendByEnter(message(page))
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('Sort the stations')
  await expect(
    page
      .getByRole('navigation', { name: 'Conversations' })
      .getByRole('link', { name: 'Sort the stations' }),
  ).toBeVisible()
})

for (const width of [1440, 390])
  test(`the result of a step ends where the messages end at ${width}`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 })
    await openDesktopPage(page, {}, `#/session/${SESSION_IDS.approval}`)
    const row = transcript(page).getByRole('button', { name: /waiting$/ })
    await expect(async () => {
      const rowBox = await row.boundingBox()
      const textBox = await transcript(page).boundingBox()
      if (rowBox === null || textBox === null) throw new Error('The row is not on the page')
      expect(rowBox.x - textBox.x).toBeCloseTo(-8, 0)
      expect(rowBox.x + rowBox.width - textBox.x - textBox.width).toBeCloseTo(8, 0)
    }).toPass()
  })

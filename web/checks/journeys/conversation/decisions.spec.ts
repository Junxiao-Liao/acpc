import { expect, type Locator, type Page } from '@playwright/test'
import { openDesktopPage } from '../../gallery/desktopPage'
import { QUESTION_ID } from '../../gallery/samples/catalog'
import { severalApprovals } from '../../gallery/samples/decisions'
import { RESEARCH_SESSION, SESSION_IDS } from '../../gallery/samples/desktop'
import { eventLog, permissionResolved } from '../../gallery/samples/eventLog'
import { untilKeysAnswer } from '../../support/actions'
import { watchLocalHost } from '../../support/localHost'
import { expectNoSidewaysScroll } from '../../support/pageChecks'
import { test } from '../../support/test'

const waiting = (page: Page) => page.getByRole('region', { name: 'Waiting for your answer' })

test('a request for a tool names the tool and keeps its raw name in the card', async ({ page }) => {
  await openDesktopPage(page, {}, `#/session/${SESSION_IDS.several}`)
  const card = waiting(page)
  await expect(card.getByRole('heading')).toHaveText('Edit src/stations.rs?')
  await card.getByRole('button', { name: 'Next request' }).click()
  await expect(card.getByRole('heading')).toHaveText('Use Send message from chat?')
  await expect(card.getByText('mcp__chat__send_message')).toBeVisible()
})

test('a page is asked for in one short question with its whole address below', async ({ page }) => {
  await openDesktopPage(page, { research: 'asking' }, `#/session/${RESEARCH_SESSION}`)
  const card = waiting(page)
  await expect(card.getByRole('heading')).toHaveText('Open this page?')
  await expect(card.getByRole('region', { name: 'Address' })).toHaveText(/^https:\/\/\S+$/)
  await expect(card.getByText('research', { exact: true })).toHaveCount(0)
})

test('the keyboard is in the message box once every request is answered', async ({ page }) => {
  const id = SESSION_IDS.several
  await openDesktopPage(page, {}, '#/sessions')
  const host = await watchLocalHost(page)
  await host.replyWith('resolvePermission', { status: 'resolved' })
  await page.evaluate((hash) => {
    location.hash = hash
  }, `#/session/${id}`)
  const card = waiting(page)
  await card.getByRole('button', { name: 'Allow once' }).focus()
  const answers = eventLog(
    id,
    ['edit-approval', 'send-approval', 'push-approval'].map((request) =>
      permissionResolved(request, 'approve'),
    ),
  )
  const known = severalApprovals(id).length
  for (const [index, answer] of answers.entries()) {
    await untilKeysAnswer(card)
    await card.getByRole('button', { name: 'Allow once' }).press('Enter')
    await host.send([{ ...answer, seq: answer.seq + known }])
    if (index === 0) await expect(card.getByText('1 of 2')).toBeVisible()
    if (index === 1) await expect(card.getByText(' of ')).toHaveCount(0)
  }
  await expect(card).toHaveCount(0)
  await expect(page.getByLabel('Message', { exact: true })).toBeFocused()
  await expect(page.getByText('Allowed: Edit src/stations.rs', { exact: true })).toBeVisible()
})

for (const size of [
  { width: 375, height: 553 },
  { width: 320, height: 568 },
])
  test(`a question keeps its buttons and its count in view at ${size.width}x${size.height}`, async ({
    page,
  }) => {
    await page.setViewportSize(size)
    await openDesktopPage(page, {}, `#/session/${SESSION_IDS.question}`)
    const card = waiting(page)
    const next = card.getByRole('button', { name: 'Next', exact: true })
    for (const control of [
      next,
      card.getByRole('button', { name: 'Decline' }),
      card.getByText('1 of 3'),
    ])
      await expect(control).toBeInViewport({ ratio: 1 })
    const last = card.getByRole('radio', { name: 'As a file' })
    await last.scrollIntoViewIfNeeded()
    await last.click()
    await expect(last).toBeInViewport({ ratio: 1 })
    await expectNoSidewaysScroll(page)
    await next.click()
    await expect(card.getByText('2 of 3')).toBeInViewport({ ratio: 1 })
  })

const choose = {
  'the arrow keys': async (card: Locator) => {
    await card.getByRole('radio', { name: 'By mail' }).focus()
    await card.page().keyboard.press('ArrowDown')
  },
  'a click': (card: Locator) => card.getByRole('radio', { name: 'As a page' }).click(),
}

for (const [way, answer] of Object.entries(choose))
  test(`Enter confirms an answer chosen with ${way}`, async ({ page }) => {
    await openDesktopPage(page, {}, `#/session/${SESSION_IDS.question}`)
    const card = waiting(page)
    await expect(card.getByText('1 of 3')).toBeVisible()
    await untilKeysAnswer(card)
    await answer(card)
    await expect(card.getByRole('radio', { name: 'As a page' })).toBeChecked()
    await page.keyboard.press('Enter')
    await expect(card.getByText('2 of 3')).toBeVisible()
  })

const ownText = (card: Locator) => card.getByRole('textbox', { name: 'Something else' })

async function openQuestion(page: Page, answered: string, form?: unknown) {
  await openDesktopPage(page, {}, '#/sessions')
  const host = await watchLocalHost(page)
  await host.replyWith('resolveForm', { status: answered })
  if (form !== undefined) await host.replyWith('form', form)
  await page.evaluate((id) => {
    location.hash = `#/session/${id}`
  }, SESSION_IDS.question)
  return host
}

async function answersOf(page: Page) {
  const host = await openQuestion(page, 'resolved')
  await expect(waiting(page).getByText('1 of 3')).toBeVisible()
  await untilKeysAnswer(waiting(page))
  return () => host.callsOf('resolveForm').then((calls) => calls.at(0)?.at(-1))
}

test('an own answer replaces the offered one and keeps its note', async ({ page }) => {
  const sent = await answersOf(page)
  const card = waiting(page)
  await card.getByRole('radio', { name: 'As a file' }).focus()
  await page.keyboard.press('ArrowUp')
  await page.keyboard.press('ArrowDown')
  await page.keyboard.press('ArrowDown')
  await expect(ownText(card)).toBeFocused()
  await page.keyboard.press('Enter')
  await expect(card.getByText('Answer this question first.')).toBeVisible()
  await page.keyboard.type('In the team chat')
  await expect(card.getByRole('radio', { name: 'As a file' })).not.toBeChecked()
  await card.getByRole('button', { name: 'Add a note' }).click()
  const note = card.getByRole('textbox', { name: 'Note' })
  const oneLine = (await note.boundingBox())?.height ?? 0
  await page.keyboard.type('Only when rows are missing')
  await page.keyboard.press('Shift+Enter')
  await expect.poll(async () => (await note.boundingBox())?.height).toBeGreaterThan(oneLine)
  await page.keyboard.press('Backspace')
  await page.keyboard.press('Enter')
  await expect(card.getByText('2 of 3')).toBeVisible()
  await card.getByRole('button', { name: 'Back', exact: true }).click()
  await expect(ownText(card)).toHaveValue('In the team chat')
  await card.getByRole('button', { name: 'Next', exact: true }).click()
  await card.getByRole('button', { name: 'Next', exact: true }).click()
  await card.getByRole('button', { name: 'Send answer' }).click()
  await expect.poll(sent).toEqual({
    action: 'accept',
    content: { channel_other: 'In the team chat', channel_note: 'Only when rows are missing' },
  })
})

test('an offered answer chosen after typing is the one that is sent', async ({ page }) => {
  const sent = await answersOf(page)
  const card = waiting(page)
  await ownText(card).click()
  await page.keyboard.type('In the team chat')
  await page.keyboard.press('Home')
  await page.keyboard.press('ArrowUp')
  await expect(card.getByRole('radio', { name: 'As a file' })).toBeFocused()
  await expect(card.getByRole('radio', { name: 'As a file' })).toBeChecked()
  await page.keyboard.press('Enter')
  await card.getByRole('checkbox', { name: 'Monday to Friday' }).click()
  await ownText(card).click()
  await page.keyboard.type('Public holidays')
  await page.keyboard.press('Enter')
  await expect(card.getByRole('textbox', { name: 'Anything else?' })).toBeFocused()
  await page.keyboard.press('Enter')
  await expect.poll(sent).toMatchObject({
    action: 'accept',
    content: { channel: 'file', days: ['week'], days_other: 'Public holidays' },
  })
})

test('the next stops after an answer lead to the button that goes on', async ({ page }) => {
  await openDesktopPage(page, {}, `#/session/${SESSION_IDS.question}`)
  const card = waiting(page)
  await card.getByRole('radio', { name: 'As a page' }).click()
  await page.keyboard.press('Tab')
  await expect(ownText(card)).toBeFocused()
  await page.keyboard.press('Tab')
  await page.keyboard.press('Tab')
  await expect(card.getByRole('button', { name: 'Next', exact: true })).toBeFocused()
  await page.keyboard.press('Enter')
  await expect(card.getByText('2 of 3')).toBeVisible()
})

test('an answer the host refuses stays in the question and can be corrected', async ({ page }) => {
  const host = await openQuestion(page, 'invalid', {
    card: { decision_id: QUESTION_ID, message: 'How many copies?' },
    fields: [
      { name: 'copies', kind: 'integer', required: true, title: 'Copies, 1 to 5', choices: [] },
    ],
  })
  const card = waiting(page)
  const copies = card.getByLabel('Copies, 1 to 5')
  await copies.fill('9')
  await untilKeysAnswer(card)
  await page.keyboard.press('Enter')
  await expect(card.getByText('Check your answers and try again.')).toBeVisible()
  await expect(copies).toHaveValue('9')
  await host.replyWith('resolveForm', { status: 'resolved' })
  await copies.fill('5')
  await page.keyboard.press('Enter')
  await expect(card.getByText('Sent, waiting for confirmation')).toBeVisible()
  expect((await host.callsOf('resolveForm')).map((call) => call.at(-1))).toEqual([
    { action: 'accept', content: { copies: 9 } },
    { action: 'accept', content: { copies: 5 } },
  ])
})

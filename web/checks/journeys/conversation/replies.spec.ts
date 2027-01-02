import { expect, type Page } from '@playwright/test'
import { openDesktopPage } from '../../gallery/desktopPage'
import { runningConversation } from '../../gallery/samples/conversations'
import { RESEARCH_SESSION, SESSION_IDS } from '../../gallery/samples/desktop'
import { asked, eventLog, finished } from '../../gallery/samples/eventLog'
import { REPORT_TITLE } from '../../gallery/samples/report'
import { reportAddress } from '../../gallery/samples/research'
import { replyTo, sendByEnter } from '../../support/actions'
import { watchLocalHost } from '../../support/localHost'
import { test } from '../../support/test'

const PHONE = { width: 390, height: 844 }

const transcript = (page: Page) => page.getByRole('list', { name: 'Transcript' })
const message = (page: Page) => page.getByLabel('Message', { exact: true })
const excerpts = (page: Page) => page.getByRole('list', { name: 'Selected text' })
const reply = (page: Page) => page.getByRole('button', { name: 'Reply', exact: true })

async function openRepair(page: Page) {
  await openDesktopPage(page, {}, '#/sessions')
  const host = await watchLocalHost(page)
  await host.replyWith('prompt', { status: 'accepted' })
  await page.evaluate((hash) => {
    location.hash = hash
  }, `#/session/${SESSION_IDS.repair}`)
  await expect(message(page)).toBeVisible()
  return host
}

test('several passages of an answer are answered in one message', async ({ page }) => {
  await openRepair(page)
  await replyTo(page, transcript(page), 'trims once')
  await expect(message(page)).toBeFocused()
  await expect(reply(page)).toHaveCount(0)
  await page.keyboard.type('Is that also true for old files?')

  await replyTo(page, transcript(page), 'both sides see the same text')
  await expect(excerpts(page).getByRole('listitem')).toHaveCount(2)
  await expect(excerpts(page).getByLabel('Your reply to it')).toHaveValue(
    'Is that also true for old files?',
  )
  await expect(message(page)).toHaveValue('')
  await page.keyboard.type('Add a check for this.')

  await page.reload()
  await expect(excerpts(page).getByRole('listitem')).toHaveCount(2)
  await expect(message(page)).toHaveValue('Add a check for this.')
})

test('the message holds each passage as a quote with its answer below', async ({ page }) => {
  const host = await openRepair(page)
  await message(page).fill('Which files?')
  await replyTo(page, transcript(page), 'trims once')
  await expect(message(page)).toHaveValue('Which files?')
  await replyTo(page, transcript(page), 'both sides see the same text')
  await excerpts(page).getByLabel('Your reply to it').fill('Which files exactly?')
  await message(page).fill('Good.')
  await sendByEnter(message(page))
  await expect
    .poll(async () => (await host.callsOf('prompt')).map((call) => call.slice(0, 2)))
    .toEqual([
      [
        SESSION_IDS.repair,
        '> trims once\n\nWhich files exactly?\n\n> both sides see the same text\n\nGood.',
      ],
    ])
})

test('a passage can be removed and its words stay', async ({ page }) => {
  await openRepair(page)
  await replyTo(page, transcript(page), 'trims once')
  await page.keyboard.type('Why?')
  await replyTo(page, transcript(page), 'both sides see the same text')
  await excerpts(page).getByRole('button', { name: 'Remove this text' }).last().click()
  await expect(excerpts(page).getByRole('listitem')).toHaveCount(1)
  await expect(message(page)).toHaveValue('Why?')
  await excerpts(page).getByRole('button', { name: 'Remove this text' }).click()
  await expect(excerpts(page)).toHaveCount(0)
  await expect(message(page)).toHaveValue('Why?')
})

test('a passage of a change names its file', async ({ page }) => {
  await openRepair(page)
  await page.getByRole('button', { name: /^Changes/ }).click()
  const panel = page.getByRole('complementary', { name: 'Changes' })
  await replyTo(page, panel, 'let code = code.trim();')
  await expect(excerpts(page).getByRole('listitem')).toContainText(
    /^import\/stations\.rs:\s+let code = code\.trim\(\);$/,
  )
  await expect(panel).toBeVisible()
  await expect(message(page)).toBeFocused()
})

test('a passage of a report is answered in the conversation', async ({ page }) => {
  await openDesktopPage(page, { research: 'finished' }, reportAddress(RESEARCH_SESSION))
  const report = page.getByRole('dialog', { name: REPORT_TITLE })
  const words = (await report.locator('.report-body p').first().innerText()).slice(0, 24)
  await replyTo(page, report.locator('.report-body'), words)
  await expect(report).toHaveCount(0)
  await expect(excerpts(page).getByRole('listitem')).toContainText(words.trim())
  await expect(message(page)).toBeFocused()
})

test('on a phone the panel makes room for the answer', async ({ page }) => {
  await page.setViewportSize(PHONE)
  await openRepair(page)
  await page.getByRole('button', { name: /^Changes/ }).click()
  const panel = page.getByRole('dialog', { name: 'Changes' })
  await replyTo(page, panel, 'let code = code.trim();')
  await expect(panel).toHaveCount(0)
  await expect(excerpts(page).getByRole('listitem')).toHaveCount(1)
  await expect(message(page)).toBeFocused()
})

test('a sent message shows its quotes as quotes', async ({ page }) => {
  const id = SESSION_IDS.running
  await openDesktopPage(page, {}, '#/sessions')
  const host = await watchLocalHost(page)
  await page.evaluate((hash) => {
    location.hash = hash
  }, `#/session/${id}`)
  await expect(message(page)).toBeVisible()
  const known = runningConversation(id)
  await host.send(
    eventLog(id, [finished('turn-1'), asked('turn-9', '> trims once\n\nWhy?')]).map((event) => ({
      ...event,
      seq: event.seq + known.length,
    })),
  )
  const said = transcript(page).getByRole('listitem').last()
  await expect(said.getByRole('blockquote')).toHaveText('trims once')
  await expect(said.getByText('Why?', { exact: true })).toBeVisible()
})

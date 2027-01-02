import { readFile } from 'node:fs/promises'

import { expect, type Locator, type Page } from '@playwright/test'
import { openDesktopPage } from '../../gallery/desktopPage'
import { openHostedPage } from '../../gallery/hostedPage'
import { WORK_IDS } from '../../gallery/samples/catalog'
import { runningConversation, thinkingConversation } from '../../gallery/samples/conversations'
import { RESEARCH_SESSION, SESSION_IDS } from '../../gallery/samples/desktop'
import {
  eventLog,
  permissionRequested,
  permissionResolved,
  queued,
} from '../../gallery/samples/eventLog'
import { REPORT, REPORT_TITLE, UNCHECKED_CITATIONS } from '../../gallery/samples/report'
import {
  ADDED_TEXT,
  RESEARCH_QUESTION,
  type ResearchEnding,
  reportAddress,
  WEB_DECISION,
} from '../../gallery/samples/research'
import { sendByEnter } from '../../support/actions'
import { watchLocalHost } from '../../support/localHost'
import { test } from '../../support/test'

const TOPIC = 'How do cities measure cycling?'
const ACCEPTED = { status: 'accepted' }

const message = (page: Page) => page.getByLabel('Message', { exact: true })
const openReport = (page: Page) =>
  page.getByRole('button', { name: `Open report: ${REPORT_TITLE}` })
const report = (page: Page) => page.getByRole('dialog', { name: REPORT_TITLE })

const isScrolledTo = (heading: Locator) =>
  heading.evaluate(async (element) => {
    const area = element.closest('.report-text')
    if (area === null) throw new Error('the heading is not in the report')
    const room =
      Number.parseFloat(getComputedStyle(element).scrollMarginTop) +
      (Number.parseFloat(getComputedStyle(area).scrollPaddingTop) || 0)
    const wanted = () =>
      area.scrollTop + element.getBoundingClientRect().top - area.getBoundingClientRect().top - room
    const end = area.scrollHeight - area.clientHeight
    if (Math.abs(Math.min(end, wanted()) - area.scrollTop) > 2) return false
    await new Promise((drawn) => requestAnimationFrame(() => requestAnimationFrame(drawn)))
    return true
  })

async function showSession(page: Page, id: string) {
  await page.evaluate((hash) => {
    location.hash = hash
  }, `#/session/${id}`)
  await expect(message(page)).toBeVisible()
}

async function openResearch(page: Page, research: ResearchEnding) {
  await openDesktopPage(page, { research }, '#/sessions')
  const host = await watchLocalHost(page)
  await host.replyWith('prompt', ACCEPTED, 202)
  await showSession(page, RESEARCH_SESSION)
  await expect(page.getByRole('region', { name: /^Deep research:/ })).toBeVisible()
  return host
}

test('research starts from the menu with the chosen depth and is over with the message', async ({
  page,
}) => {
  await openDesktopPage(page, {}, `#/session/${SESSION_IDS.repair}`)
  const host = await watchLocalHost(page)
  await host.replyWith('prompt', ACCEPTED, 202)
  await page.getByRole('button', { name: 'Add', exact: true }).click()
  await page.getByRole('menuitem', { name: 'Deep research' }).click()
  await expect(message(page)).toHaveAttribute('placeholder', 'What should be researched?')
  await page.getByRole('button', { name: 'Depth: Standard' }).click()
  await page.getByRole('menuitemradio', { name: /^Deep/ }).click()
  await message(page).fill(TOPIC)
  await sendByEnter(message(page))
  await expect
    .poll(() => host.callsOf('prompt'))
    .toEqual([[SESSION_IDS.repair, TOPIC, { depth: 'deep' }]])
  await expect(page.getByRole('button', { name: /^Depth/ })).toHaveCount(0)
  await expect(message(page)).toHaveAttribute('placeholder', 'Reply')
})

test('the typed command starts research and the pill takes it back', async ({ page }) => {
  await openDesktopPage(page, {}, `#/session/${SESSION_IDS.repair}`)
  const host = await watchLocalHost(page)
  await host.replyWith('prompt', ACCEPTED, 202)
  await message(page).pressSequentially('/deep-research --deep ')
  await expect(page.getByRole('button', { name: 'Depth: Deep' })).toBeVisible()
  await expect(message(page)).toHaveValue('')
  await page.getByRole('button', { name: /Remove Deep research/ }).click()
  await page.getByRole('button', { name: 'Add', exact: true }).click()
  await page.getByRole('menuitem', { name: 'Deep research' }).click()
  await expect(message(page)).toBeFocused()
  await page.getByRole('button', { name: /Remove Deep research/ }).click()
  await expect(page.getByRole('button', { name: /^Depth/ })).toHaveCount(0)
  await expect(message(page)).toBeFocused()
  await message(page).fill('Only a question')
  await sendByEnter(message(page))
  await expect
    .poll(async () => (await host.callsOf('prompt')).at(0)?.slice(0, 2))
    .toEqual([SESSION_IDS.repair, 'Only a question'])
  expect((await host.callsOf('prompt'))[0][2] ?? null).toBeNull()
})

test('a run that reached its limit can be continued with what it found', async ({ page }) => {
  const host = await openResearch(page, 'timeLimit')
  await page.getByRole('button', { name: 'Continue', exact: true }).click()
  await expect
    .poll(() => host.callsOf('prompt'))
    .toEqual([
      [
        RESEARCH_SESSION,
        'Continue the research',
        { depth: 'standard', continues: 'turn-research' },
      ],
    ])
})

test('text added to a run stands above its card, which can still be continued', async ({
  page,
}) => {
  const host = await openResearch(page, 'stoppedAfterText')
  const card = page.getByRole('region', { name: `Deep research: ${RESEARCH_QUESTION}` })
  await expect(card).toHaveCount(1)
  await expect(async () => {
    const added = await page.getByText(ADDED_TEXT).boundingBox()
    expect(added?.y).toBeLessThan((await card.boundingBox())?.y ?? 0)
  }).toPass()
  await card.getByRole('button', { name: 'Continue', exact: true }).click()
  await expect
    .poll(async () => (await host.callsOf('prompt')).at(0)?.[2])
    .toEqual({ depth: 'standard', continues: 'turn-research' })
})

test('a stopped run says so above the report it already had', async ({ page }) => {
  await openResearch(page, 'stoppedWithReport')
  const card = page.getByRole('region', { name: `Deep research: ${RESEARCH_QUESTION}` })
  await expect(card.getByRole('button', { name: /^Research stopped/ })).toBeVisible()
  await expect(card.getByRole('button', { name: /^Open report/ })).toBeVisible()
})

test('the message field offers to add to a run until its citations are checked', async ({
  page,
}) => {
  await openDesktopPage(page, { research: 'running' }, `#/session/${RESEARCH_SESSION}`)
  await expect(message(page)).toHaveAttribute('placeholder', 'Add something to this research')
  await page.goto('about:blank')
  await openDesktopPage(page, { research: 'checking' }, `#/session/${RESEARCH_SESSION}`)
  await expect(page.getByRole('heading', { name: 'Checking the citations' })).toBeVisible()
  await expect(message(page)).toHaveAttribute('placeholder', 'Reply')
})

test('a run without web access says so and starts again with the same question', async ({
  page,
}) => {
  const host = await openResearch(page, 'noWebAccess')
  const card = page.getByRole('region', { name: /^Deep research:/ })
  await expect(card.getByText('No web access')).toBeVisible()
  await expect(card.getByText(/permission denied/)).toBeVisible()
  await card.getByRole('button', { name: 'Try again' }).click()
  await expect
    .poll(async () => (await host.callsOf('prompt')).at(0)?.[2])
    .toEqual({
      depth: 'standard',
    })
})

test('a mark leads to its source and the source leads back to its mark', async ({ page }) => {
  await openDesktopPage(page, { research: 'finished' }, reportAddress(RESEARCH_SESSION))
  const sources = report(page).getByRole('complementary', { name: 'Sources' })
  const mark = report(page).getByRole('button', { name: /^Source 5/ })
  await expect(mark).toHaveAccessibleName(/The passage does not say this/)
  await mark.click()
  await expect(sources.locator('#report-source-5')).toBeFocused()
  await sources.getByRole('button', { name: 'Show source 5 in the text' }).click()
  await expect(mark).toBeFocused()
  const unchecked = report(page).locator('[data-state="not_checked"]').first()
  await expect(unchecked).toHaveAccessibleName(/Not checked/)
})

test('a report that nobody checked says so once and marks every citation', async ({ page }) => {
  await openResearch(page, 'unchecked')
  await expect(page.getByText('No citation was checked')).toHaveCount(1)
  await openReport(page).click()
  await expect(report(page).getByText('No citation was checked')).toHaveCount(1)
  await expect(report(page).getByText('Citations compared')).toHaveCount(0)
  const marks = report(page).getByRole('button', { name: /^Source \d/ })
  await expect(marks).toHaveCount(UNCHECKED_CITATIONS.length)
  await expect(report(page).locator('button[data-state="not_checked"]')).toHaveCount(
    UNCHECKED_CITATIONS.length,
  )
})

test('the report opens from its card, downloads as written, prints and closes to the card', async ({
  page,
}) => {
  await openResearch(page, 'finished')
  await expect(page.getByText('Researched 7 sources')).toBeVisible()
  await expect(page.getByText('1 citation not supported')).toBeVisible()
  const card = openReport(page)
  await card.click()
  await expect(report(page)).toBeVisible()
  await expect(page).toHaveTitle(new RegExp(REPORT_TITLE))
  const started = page.waitForEvent('download')
  await report(page).getByRole('button', { name: 'Download as Markdown' }).click()
  const download = await started
  expect(download.suggestedFilename()).toBe(
    'streets-closed-in-front-of-schools-what-cities-measured.md',
  )
  expect(await readFile(await download.path(), 'utf8')).toBe(REPORT)

  await page.evaluate(() => {
    window.print = () => document.body.setAttribute('data-printed', 'true')
  })
  await report(page).getByRole('button', { name: 'Print' }).click()
  await expect(page.locator('body')).toHaveAttribute('data-printed', 'true')

  await page.keyboard.press('Escape')
  await expect(report(page)).toHaveCount(0)
  await expect(card).toBeFocused()
})

test('the contents mark the chosen section until the reader scrolls on', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 })
  await openDesktopPage(page, { research: 'finished' }, reportAddress(RESEARCH_SESSION))
  const contents = report(page).getByRole('navigation', { name: 'Contents' })
  const marked = contents.locator('[aria-current="true"]')
  for (const section of ['Running a school street', 'Parents and shops', 'Traffic']) {
    await contents.getByRole('button', { name: section }).click()
    await expect(marked).toHaveText(section)
    const heading = report(page).getByRole('heading', { name: section, exact: true })
    await expect.poll(() => isScrolledTo(heading)).toBe(true)
    await expect(marked).toHaveText(section)
  }
  await report(page).getByRole('heading', { level: 1 }).hover()
  await page.mouse.wheel(0, 20_000)
  await expect(marked).toHaveText(await contents.getByRole('button').last().innerText())
})

test('on a phone the report keeps its title and puts the rest into one menu', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 })
  await openDesktopPage(page, { research: 'finished' }, reportAddress(RESEARCH_SESSION))
  const buttons = report(page).locator('header').first().getByRole('button')
  await expect(buttons).toHaveCount(3)
  await report(page).getByRole('button', { name: 'More' }).click()
  await expect(page.getByRole('menuitem')).toHaveText([
    'Sources',
    'Copy',
    'Download as Markdown',
    'Print',
  ])
  await page.getByRole('menuitem', { name: 'Sources' }).click()
  await expect(page.getByRole('dialog', { name: 'Sources' })).toBeVisible()
})

test('the printed report carries its sources and none of the tools', async ({ page }) => {
  await openDesktopPage(page, { research: 'finished' }, reportAddress(RESEARCH_SESSION))
  await expect(report(page)).toBeVisible()
  await page.emulateMedia({ media: 'print' })
  await expect(report(page).getByRole('button', { name: 'Print' })).toBeHidden()
  await expect(
    report(page).getByText('https://health-office.example/air/school-entrances'),
  ).toBeVisible()
  await expect(page.getByLabel('Message')).toBeHidden()
})

test('a shared session is asked for research only when its computer can do it', async ({
  page,
}) => {
  const bodies: unknown[] = []
  await openHostedPage(page, {}, `/#/session/${WORK_IDS.changed}`)
  await page.route(`**/api/works/${WORK_IDS.changed}/prompts`, (route) => {
    bodies.push(route.request().postDataJSON())
    return route.fulfill({ status: 202, json: ACCEPTED })
  })
  await message(page).pressSequentially('/deep-research ')
  await expect(page.getByRole('button', { name: /Remove Deep research/ })).toBeVisible()
  await expect(message(page)).toHaveValue('')
  await message(page).fill(TOPIC)
  await sendByEnter(message(page))
  await expect.poll(() => bodies).toEqual([{ text: TOPIC, research: { depth: 'standard' } }])

  await showSession(page, WORK_IDS.workers)
  await expect(page.getByRole('heading', { level: 1, name: 'Split the parser work' })).toBeVisible()
  await page.getByRole('button', { name: 'Add', exact: true }).click()
  await expect(page.getByRole('menuitem').first()).toBeVisible()
  await expect(page.getByRole('menuitem', { name: 'Deep research' })).toHaveCount(0)
})

test('one answer allows web reading for the run, and the transcript says so', async ({ page }) => {
  await openDesktopPage(page, {}, '#/sessions')
  const host = await watchLocalHost(page)
  await host.replyWith('resolvePermission', { status: 'resolved' })
  await showSession(page, SESSION_IDS.thinking)
  const known = thinkingConversation(SESSION_IDS.thinking).length
  const requested = permissionRequested(WEB_DECISION, 'Fetch https://example.org/', {
    web_for_research: true,
  })
  await host.replyWith('decisions', [{ type: 'permission', card: requested.card }])
  const [asked, allowed] = eventLog(SESSION_IDS.thinking, [
    requested,
    permissionResolved(WEB_DECISION, 'always_this_session'),
  ]).map((event) => ({ ...event, seq: event.seq + known }))
  await host.send([asked])
  await page.getByRole('button', { name: 'Allow web reading for this research' }).click()
  await expect
    .poll(() => host.callsOf('resolvePermission'))
    .toEqual([[SESSION_IDS.thinking, WEB_DECISION, 'always_this_session']])
  await host.send([allowed])
  await expect(page.getByText('Allowed web reading for this research')).toBeVisible()
})

test('a waiting research question is still research after it was taken back', async ({ page }) => {
  await openDesktopPage(page, {}, '#/sessions')
  const host = await watchLocalHost(page)
  await host.replyWith('cancelTurn', { requested: true })
  await showSession(page, SESSION_IDS.running)
  const known = runningConversation(SESSION_IDS.running).length
  const [waiting] = eventLog(SESSION_IDS.running, [
    { ...queued('turn-9', TOPIC), research: { depth: 'deep' } },
  ])
  await host.send([{ ...waiting, seq: waiting.seq + known }])
  const row = page
    .getByRole('list', { name: 'Waiting messages' })
    .getByRole('listitem')
    .filter({ hasText: TOPIC })
  await row.getByRole('button', { name: 'Edit this message' }).click()
  await expect(message(page)).toHaveValue(TOPIC)
  await expect(page.getByRole('button', { name: 'Depth: Deep' })).toBeVisible()
})

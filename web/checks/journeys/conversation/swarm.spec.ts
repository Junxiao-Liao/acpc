import { expect, type Page } from '@playwright/test'
import { openDesktopPage } from '../../gallery/desktopPage'
import { openHostedPage } from '../../gallery/hostedPage'
import { CHAT_IDS, WORK_IDS } from '../../gallery/samples/catalog'
import { runningConversation } from '../../gallery/samples/conversations'
import { SESSION_IDS, SWARM_SESSION } from '../../gallery/samples/desktop'
import { eventLog, queued } from '../../gallery/samples/eventLog'
import { SWARM_POSTS, swarmConversation } from '../../gallery/samples/swarm'
import { openBoard } from '../../gallery/swarmStates'
import { sendByEnter } from '../../support/actions'
import { watchLocalHost } from '../../support/localHost'
import { test } from '../../support/test'
import { openWorkerRows } from '../../support/workers'

const TASK = 'Find the cause'
const ACCEPTED = { status: 'accepted' }

const message = (page: Page) => page.getByLabel('Message', { exact: true })
const pill = (page: Page) => page.getByRole('button', { name: 'Remove Swarm' })
const field = (page: Page) => page.getByRole('textbox', { name: 'Write to the board' })
const posts = (page: Page) => page.getByRole('list', { name: 'Posts' }).locator(':scope > li')
const board = (page: Page) => page.getByRole('complementary', { name: 'Swarm' })

async function showAddress(page: Page, address: string) {
  await page.evaluate((hash) => {
    location.hash = hash
  }, address)
  await expect(message(page)).toBeVisible()
}

async function openSwarm(page: Page) {
  await openDesktopPage(page, { swarm: true }, '#/sessions')
  const host = await watchLocalHost(page)
  await showAddress(page, `#/session/${SWARM_SESSION}`)
  return host
}

const boardEvent = (seq: number, update: Record<string, unknown>) => ({
  logical_session_id: SWARM_SESSION,
  seq: swarmConversation(SWARM_SESSION).length + seq,
  kind: 'orchestration_update',
  session_id: SWARM_SESSION,
  update: { sessionUpdate: 'board_update', board: 'swarm', ...update },
})

test('a swarm starts from the menu or the typed command, one task at a time', async ({ page }) => {
  await openDesktopPage(page, {}, `#/session/${SESSION_IDS.repair}`)
  const host = await watchLocalHost(page)
  await host.replyWith('prompt', ACCEPTED, 202)
  await page.getByRole('button', { name: 'Add', exact: true }).click()
  await page.getByRole('menuitem', { name: 'Swarm' }).click()
  await expect(message(page)).toHaveAttribute('placeholder', 'What should the workers do together?')
  await message(page).pressSequentially('/deep-research ')
  await expect(page.getByRole('button', { name: /^Depth/ })).toBeVisible()
  await expect(pill(page)).toHaveCount(0)
  await message(page).pressSequentially('/swarm ')
  await expect(pill(page)).toBeVisible()
  await expect(page.getByRole('button', { name: /^Depth/ })).toHaveCount(0)
  await message(page).fill(TASK)
  await sendByEnter(message(page))
  await expect
    .poll(async () => (await host.callsOf('prompt')).at(0)?.slice(0, 2))
    .toEqual([SESSION_IDS.repair, `/swarm ${TASK}`])
  await expect(pill(page)).toHaveCount(0)
})

test('a refused swarm keeps the task and the choice', async ({ page }) => {
  await openDesktopPage(page, {}, `#/session/${SESSION_IDS.repair}`)
  const host = await watchLocalHost(page)
  await host.replyWith('prompt', null, 409)
  await message(page).pressSequentially(`/swarm ${TASK}`)
  await sendByEnter(message(page))
  await expect.poll(async () => (await host.callsOf('prompt')).length).toBe(1)
  await expect(message(page)).toHaveValue(TASK)
  await expect(pill(page)).toBeVisible()
})

test('a swarm is offered only where workers can run', async ({ page }) => {
  await openDesktopPage(page, { solo: true }, `#/session/${SESSION_IDS.repair}`)
  await page.getByRole('button', { name: 'Add', exact: true }).click()
  await expect(page.getByRole('menuitem', { name: 'Deep research' })).toBeVisible()
  await expect(page.getByRole('menuitem', { name: 'Swarm' })).toHaveCount(0)
  await openHostedPage(page, {}, `/#/session/${WORK_IDS.swarm}`)
  for (const [address, offered] of [
    [`#/session/${WORK_IDS.swarm}`, 1],
    [`#/session/${WORK_IDS.changed}`, 0],
    [`#/chat/${CHAT_IDS.repair}`, 0],
  ] as const) {
    await showAddress(page, address)
    await page.getByRole('button', { name: 'Add', exact: true }).click()
    await expect(page.getByRole('menuitem').first()).toBeVisible()
    await expect(page.getByRole('menuitem', { name: 'Swarm' })).toHaveCount(offered)
    await page.keyboard.press('Escape')
  }
})

test('a waiting swarm is still a swarm after it was taken back', async ({ page }) => {
  await openDesktopPage(page, {}, '#/sessions')
  const host = await watchLocalHost(page)
  await host.replyWith('cancelTurn', { requested: true })
  await showAddress(page, `#/session/${SESSION_IDS.running}`)
  const known = runningConversation(SESSION_IDS.running).length
  const [waiting] = eventLog(SESSION_IDS.running, [queued('turn-9', `/swarm ${TASK}`)])
  await host.send([{ ...waiting, seq: waiting.seq + known }])
  await page
    .getByRole('list', { name: 'Waiting messages' })
    .getByRole('listitem')
    .filter({ hasText: TASK })
    .getByRole('button', { name: 'Edit this message' })
    .click()
  await expect(message(page)).toHaveValue(TASK)
  await expect(pill(page)).toBeVisible()
})

test('the line of the swarm opens its board, which follows new posts', async ({ page }) => {
  const host = await openSwarm(page)
  await openBoard(page)
  await expect(posts(page)).toHaveCount(SWARM_POSTS.length)
  await expect(
    board(page).getByText('4 workers · 8 posts · 68.2k in context · $0.36'),
  ).toBeVisible()
  await expect(posts(page).nth(5)).toContainText(/database\s*to\s*Lead, parser/)
  const number = SWARM_POSTS.length + 1
  const post = { number, from: 'worker-parser', text: 'The trim has moved.' }
  await host.send([boardEvent(1, { part: 'post', posted_at_ms: Date.now(), ...post })])
  await expect(posts(page).last()).toContainText('The trim has moved.')
  await expect(posts(page).last()).toBeInViewport()
  await expect(posts(page)).toHaveCount(number)
  await posts(page).last().getByRole('button', { name: 'parser' }).click()
  const member = page.getByRole('complementary', { name: /parser/ })
  await member.getByRole('button', { name: 'Swarm' }).click()
  await expect(posts(page)).toHaveCount(number)
})

test('the user posts to everyone or to one worker and keeps a refused text', async ({ page }) => {
  const host = await openSwarm(page)
  await host.replyWith('postToBoard', { number: 9 }, 201)
  await openBoard(page)
  const send = board(page).getByRole('button', { name: 'Send' })
  await expect(send).toBeDisabled()
  await field(page).fill('Leave the table')
  await sendByEnter(field(page))
  await expect(field(page)).toHaveValue('')
  await host.replyWith('postToBoard', { number: 10, finished: ['worker-old-imports'] }, 201)
  await board(page).getByRole('button', { name: 'To everyone' }).click()
  await page.getByRole('menuitemradio', { name: /old-imports/ }).click()
  await field(page).fill('Look at November')
  await send.click()
  await expect(board(page).getByRole('status')).toHaveText(
    'old-imports not working now · the post stays on the board',
  )
  await expect
    .poll(() => host.callsOf('postToBoard'))
    .toEqual([
      [SWARM_SESSION, 'swarm', 'Leave the table', []],
      [SWARM_SESSION, 'swarm', 'Look at November', ['worker-old-imports']],
    ])
  await host.replyWith('postToBoard', null, 409)
  await field(page).fill('Refused text')
  await sendByEnter(field(page))
  await expect(board(page).getByRole('status')).toContainText('did not accept')
  await expect(field(page)).toHaveValue('Refused text')
  await field(page).fill('x'.repeat(2049))
  await expect(send).toBeDisabled()
  await expect(board(page).getByRole('status')).toHaveText('2.1 KB of 2 KB')
})

test('a host without boards still shows the posts, without a field', async ({ page }) => {
  await openDesktopPage(page, { swarm: true }, '#/sessions')
  await page.evaluate(() => {
    const missing = () => Promise.resolve({ status: 404, data: null })
    const { acpcLocal } = window as unknown as { acpcLocal: Record<string, unknown> }
    Object.assign(acpcLocal, { boards: missing, readBoard: missing })
  })
  await showAddress(page, `#/session/${SWARM_SESSION}`)
  await openBoard(page)
  await expect(posts(page)).toHaveCount(SWARM_POSTS.length)
  await expect(field(page)).toHaveCount(0)
})

test('a page of another computer posts through the server', async ({ page }) => {
  const bodies: unknown[] = []
  await openHostedPage(page, {}, `/#/session/${WORK_IDS.swarm}`)
  await page.route(`**/api/works/${WORK_IDS.swarm}/boards/swarm/posts`, (route) => {
    bodies.push(route.request().postDataJSON())
    return route.fulfill({ status: 409, contentType: 'text/plain', body: 'the session is closed' })
  })
  await openBoard(page)
  await field(page).fill('Hello')
  await sendByEnter(field(page))
  await expect(board(page).getByRole('status')).toHaveText(
    'The post could not be sent: the session is closed',
  )
  expect(bodies).toEqual([{ text: 'Hello', to: [] }])
})

test('the workers in the details are the members below their board', async ({ page }) => {
  await openSwarm(page)
  const rows = await openWorkerRows(page)
  await expect(rows).toHaveCount(4)
  const details = page.getByRole('region', { name: 'Workers of this conversation' })
  await expect(details.getByRole('button').first()).toHaveText('Swarm')
})

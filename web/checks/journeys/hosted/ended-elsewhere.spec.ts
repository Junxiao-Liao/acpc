import { expect, type Page } from '@playwright/test'
import { answer, eventStream, eventsAfter, mockApi, sessionEvent } from '../../support/api'
import { test } from '../../support/test'

const ID = '44444444-4444-4444-8444-444444444444'
const RECONNECT_MS = 200

const SESSION = {
  id: ID,
  title: 'Repair the import',
  harness: 'codex',
  computer: 'reading-laptop',
  cwd: '/home/reader/import',
  origin: 'local',
  active: true,
  created_at_ms: 1,
}

const KINDS = [
  {
    name: 'a session that its terminal closed',
    list: '/api/works',
    entry: SESSION,
    address: `/#/session/${ID}`,
    told: 'This session has ended',
    next: 'All sessions',
  },
  {
    name: 'a temporary chat that ended elsewhere',
    list: '/api/secret-chats',
    entry: { id: ID, title: 'How often does it run?' },
    address: `/#/temporary/${ID}`,
    told: 'This temporary chat has ended',
    next: 'New chat',
  },
]

async function openConversation(page: Page, { list, entry, address }: (typeof KINDS)[number]) {
  const events = [
    sessionEvent(ID, 1, { kind: 'prompt_submitted', text: 'Is it done?', turn_id: 'turn-1' }),
    sessionEvent(ID, 2, { ...answer('Two trains an hour.'), turn_id: 'turn-1' }),
    sessionEvent(ID, 3, { kind: 'prompt_finished', turn_id: 'turn-1' }),
  ]
  let running = true
  await mockApi(page, (url, route) => {
    if (url.pathname === list) return route.fulfill({ json: running ? [entry] : [] })
    if (!running && url.pathname.startsWith(`${list}/${ID}/`))
      return route.fulfill({ status: 404, body: 'not found' })
    if (url.pathname === `${list}/${ID}/events`)
      return route.fulfill({ json: eventsAfter(url, events) })
    if (url.pathname === `${list}/${ID}/stream`) return route.fulfill(eventStream([], RECONNECT_MS))
    return undefined
  })
  await page.goto(address)
  return () => {
    running = false
  }
}

for (const kind of KINDS)
  test(`${kind.name} is replaced at once by the page that says so`, async ({ page }) => {
    const end = await openConversation(page, kind)
    const shown = page.getByRole('main')
    await expect(shown.getByText('Two trains an hour.')).toBeVisible()
    end()
    await expect(shown.getByText(kind.told, { exact: true })).toBeVisible()
    await expect(shown.getByRole('link', { name: kind.next })).toBeVisible()
    await expect(page.getByLabel('Message', { exact: true })).toHaveCount(0)
    await expect(shown.getByText('Online')).toHaveCount(0)
    await expect(page.getByRole('link', { name: kind.entry.title })).toHaveCount(0)
    const atOnce = await shown.innerText()
    await page.reload()
    await expect(shown.getByText(kind.told, { exact: true })).toBeVisible()
    await expect.poll(() => shown.innerText()).toBe(atOnce)
  })

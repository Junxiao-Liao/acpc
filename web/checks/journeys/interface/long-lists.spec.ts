import { expect, type Page, type Route } from '@playwright/test'
import { mockApi } from '../../support/api'
import { test } from '../../support/test'

type Item = { id: string; title: string; created_at_ms: number }

const itemsOf = (kind: string, count: number, startedAt: number): Item[] =>
  Array.from({ length: count }, (_, index) => ({
    id: `70000000-0000-4000-8000-${String(startedAt - index).padStart(12, '0')}`,
    title: `${kind} ${count - index}`,
    created_at_ms: startedAt - index,
  }))

function pageOf(items: readonly Item[], url: URL): Item[] {
  const before = url.searchParams.get('before')?.split(':')[0]
  const older = items.filter((item) => before === undefined || item.created_at_ms < Number(before))
  return older.slice(0, Number(url.searchParams.get('limit')))
}

async function openCatalog(page: Page, chats: Item[], projects: Item[] = []) {
  const waiting = [] as Array<() => void>
  let unheard = 0
  const announce = () => {
    const tell = waiting.shift()
    if (tell === undefined) unheard += 1
    else tell()
  }
  const catalog = { chats, asked: [] as string[], failNext: 0, announce }
  const answerChange = async (route: Route) => {
    if (unheard > 0) unheard -= 1
    else await new Promise<void>((resolve) => waiting.push(resolve))
    const body = 'retry: 50\nevent: catalog_changed\ndata: {}\n\n'
    return route.fulfill({ contentType: 'text/event-stream', body })
  }
  await mockApi(page, (url, route) => {
    if (url.pathname === '/api/cloud/catalog/changes') return answerChange(route)
    if (url.pathname === '/api/cloud/projects')
      return route.fulfill({
        json: pageOf(projects, url).map((item) => ({ ...item, instructions: '' })),
      })
    if (url.pathname !== '/api/cloud/chats') return undefined
    const before = url.searchParams.get('before')
    if (before !== null) catalog.asked.push(before.split(':')[0])
    if (before !== null && catalog.failNext > 0) {
      catalog.failNext -= 1
      return route.fulfill({ status: 503, body: 'busy' })
    }
    return route.fulfill({
      json: pageOf(catalog.chats, url).map((item) => ({ ...item, project_id: null })),
    })
  })
  await page.goto('/')
  return catalog
}

const sidebar = (page: Page) => page.getByRole('navigation', { name: 'Conversations' })

const titles = async (page: Page) =>
  (await sidebar(page).getByRole('link').allTextContents()).filter((title) => title !== '')

const older = (page: Page) => sidebar(page).getByRole('button', { name: 'Older conversations' })

test('a change keeps the loaded part of the list and leaves no hole', async ({ page }) => {
  const catalog = await openCatalog(page, itemsOf('Chat', 120, 1000))
  await expect(older(page)).toBeVisible()
  await older(page).click()
  await expect.poll(async () => (await titles(page)).length).toBe(100)
  catalog.chats = [...itemsOf('New', 1, 1001), ...catalog.chats]
  catalog.announce()
  await expect(sidebar(page).getByRole('link', { name: 'New 1' })).toBeVisible()
  await older(page).click()
  await expect.poll(async () => (await titles(page)).length).toBe(121)
  expect(catalog.asked).toEqual(['951', '901'])
  await expect(older(page)).toHaveCount(0)

  catalog.chats = [...itemsOf('Later', 70, 1100), ...catalog.chats]
  catalog.announce()
  await expect(sidebar(page).getByRole('link', { name: 'Later 70' })).toBeVisible()
  await expect.poll(async () => (await titles(page)).length).toBe(150)
  await older(page).click()
  await expect
    .poll(() => titles(page))
    .toEqual(catalog.chats.map(({ title }) => expect.stringContaining(title)))
})

test('the search finds the oldest chat and project and shows every result', async ({ page }) => {
  const chats = itemsOf('Chat', 1260, 5000)
  chats[1255].title = 'Budget of the harbour'
  const projects = itemsOf('Project', 60, 3000)
  projects[58].title = 'Budget of the airport'
  const catalog = await openCatalog(page, chats, projects)
  catalog.failNext = 1
  await expect(older(page)).toBeVisible()
  await page.keyboard.press('Control+k')
  const search = page.getByRole('dialog', { name: 'Search' })
  await expect(search.getByRole('option').first()).toBeVisible()
  expect(catalog.asked).toEqual([])
  await page.keyboard.type('budget of')
  await expect(search.getByRole('option')).toHaveText([
    /Budget of the harbour/,
    /Budget of the airport/,
  ])
  await expect.poll(() => catalog.asked.length).toBe(26)
  await search.getByRole('combobox').fill('nowhere')
  await expect(search.getByText('Nothing found')).toBeVisible()

  await search.getByRole('combobox').fill('chat')
  const results = search.getByRole('option')
  await expect.poll(() => results.count()).toBeGreaterThan(100)
  const drawn = await results.count()
  expect(drawn).toBeLessThan(500)
  const last = search.getByRole('option', { name: /^Chat 1$/ })
  await expect(async () => {
    await results.last().scrollIntoViewIfNeeded()
    await expect(last).toBeVisible({ timeout: 100 })
  }).toPass()
})

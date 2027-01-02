import { expect, type Page } from '@playwright/test'
import { openDesktopPage } from '../../gallery/desktopPage'
import { WORK_IDS } from '../../gallery/samples/catalog'
import { SESSION_IDS } from '../../gallery/samples/desktop'
import { mockApi } from '../../support/api'
import { test } from '../../support/test'

const LISTS = ['/api/cloud/chats', '/api/cloud/projects', '/api/works']

type WatchedWindow = { mostProblems: number }

const watchProblems = (page: Page) =>
  page.addInitScript(() => {
    const watched = window as unknown as WatchedWindow
    watched.mostProblems = 0
    const count = () => {
      const texts = document.createTreeWalker(document.documentElement, NodeFilter.SHOW_TEXT)
      let problems = 0
      while (texts.nextNode() !== null)
        if (texts.currentNode.textContent?.includes('Could not')) problems += 1
      watched.mostProblems = Math.max(watched.mostProblems, problems)
    }
    new MutationObserver(count).observe(document, {
      childList: true,
      characterData: true,
      subtree: true,
    })
  })

const mostProblemsAtOnce = (page: Page) =>
  page.evaluate(() => (window as unknown as WatchedWindow).mostProblems)

test('an outage is told once and in one place', async ({ page }) => {
  let failing = true
  const refused: string[] = []
  await mockApi(page, (url, route) => {
    if (!failing || !LISTS.includes(url.pathname)) return undefined
    refused.push(url.pathname)
    return route.fulfill({ status: 503, body: 'unavailable' })
  })
  await watchProblems(page)
  await page.goto('/')
  const problem = page.getByText('Could not load your chats.')
  await expect(problem).toHaveCount(1)
  const askedAgain = async (act: () => Promise<void>, lists: readonly string[]) => {
    const before = refused.length
    await act()
    await expect.poll(() => refused.slice(before)).toEqual(expect.arrayContaining([...lists]))
  }
  await askedAgain(
    () => page.getByRole('button', { name: 'Try again' }).click(),
    ['/api/cloud/chats', '/api/cloud/projects'],
  )
  await askedAgain(
    () => page.evaluate(() => void document.dispatchEvent(new Event('visibilitychange'))),
    ['/api/works'],
  )
  await expect(page.getByText(/Could not/)).toHaveCount(1)
  failing = false
  await page.getByRole('button', { name: 'Try again' }).click()
  await expect(problem).toHaveCount(0)
  expect(await mostProblemsAtOnce(page)).toBe(1)
})

for (const { address, told } of [
  { address: '#/projects', told: 'Could not load your projects' },
  { address: '#/sessions', told: 'Could not load your sessions' },
  { address: `#/session/${WORK_IDS.running}`, told: 'Could not load your sessions' },
])
  test(`an outage is told only on the page at ${address.slice(0, 12)}`, async ({ page }) => {
    await mockApi(page, (url, route) =>
      LISTS.includes(url.pathname)
        ? route.fulfill({ status: 503, body: 'unavailable' })
        : undefined,
    )
    await page.goto(`/${address}`)
    await expect(page.getByRole('main').getByText(told, { exact: true })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Try again' })).toHaveCount(1)
  })

for (const address of ['#/', '#/sessions', `#/session/${SESSION_IDS.repair}`])
  test(`a host that does not answer is told only on the page at ${address.slice(0, 10)}`, async ({
    page,
  }) => {
    await openDesktopPage(page, { hostFails: true }, address)
    await expect(page.getByRole('main').getByText('acpc does not answer')).toBeVisible()
    await expect(page.getByRole('button', { name: 'Try again' })).toHaveCount(1)
  })

import { expect, test } from '@playwright/test'

import { openDesktopPage } from '../../gallery/desktopPage'
import { WORK_IDS } from '../../gallery/samples/catalog'
import { SESSION_IDS } from '../../gallery/samples/desktop'
import { mockApi } from '../../support/api'

const LISTS = ['/api/cloud/chats', '/api/cloud/projects', '/api/works']

test('an outage is told once and in one place', async ({ page }) => {
  let failing = true
  await mockApi(page, (url, route) =>
    failing && LISTS.includes(url.pathname)
      ? route.fulfill({ status: 503, body: 'unavailable' })
      : undefined,
  )
  await page.goto('/')
  const problem = page.getByText('Could not load your chats.')
  await expect(problem).toHaveCount(1)
  await page.getByRole('button', { name: 'Try again' }).click()
  await page.evaluate(() => document.dispatchEvent(new Event('visibilitychange')))
  await page.waitForTimeout(600)
  await expect(page.getByText(/Could not/)).toHaveCount(1)
  failing = false
  await page.getByRole('button', { name: 'Try again' }).click()
  await expect(problem).toHaveCount(0)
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

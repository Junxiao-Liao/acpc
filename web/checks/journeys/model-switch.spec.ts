import { expect, test } from '@playwright/test'

import { mockApi } from '../support/api'

const CHAT_ID = '99999999-9999-4999-8999-999999999999'

test('a saved chat changes its model after a confirmation and keeps the old one on failure', async ({
  page,
}) => {
  const targets = [
    { harness: 'alpha', models: ['alpha-fast', 'alpha-deep'], default_model: 'alpha-fast' },
    { harness: 'beta', models: ['beta-deep'], default_model: 'beta-deep' },
  ]
  const switches: unknown[] = []
  let effective = { harness: 'beta', model: 'beta-deep', source: 'project' }
  await mockApi(page, (url, route, request) => {
    if (url.pathname === '/api/cloud/chats')
      return route.fulfill({
        json: [{ id: CHAT_ID, title: 'Targeted chat', project_id: null, created_at_ms: 1 }],
      })
    if (url.pathname === `/api/cloud/chats/${CHAT_ID}/targets`)
      return route.fulfill({ json: { targets, ...effective } })
    if (url.pathname === `/api/cloud/chats/${CHAT_ID}/events`) return route.fulfill({ json: [] })
    if (url.pathname !== `/api/cloud/chats/${CHAT_ID}/switch`) return undefined
    switches.push(request.postDataJSON())
    if (switches.length === 1) return route.fulfill({ status: 409, body: 'target unavailable' })
    effective = { harness: 'alpha', model: 'alpha-deep', source: 'chat' }
    return route.fulfill({ json: [] })
  })

  await page.goto('/')
  await page.getByRole('link', { name: 'Targeted chat' }).click()
  const menu = page.getByRole('dialog', { name: 'Choose model and effort' })
  const chooseAlphaDeep = async () => {
    await page.getByLabel('Search models').fill('alph deep')
    await menu.getByRole('option', { name: 'Alpha Deep' }).click()
    await expect(menu).toContainText('Switch to Alpha Deep?')
    await menu.getByRole('button', { name: 'Switch' }).click()
  }
  const current = page.getByRole('button', { name: 'Model: Beta Deep' })
  await current.click()
  await expect(menu.getByRole('option')).toHaveCount(3)
  await chooseAlphaDeep()
  await expect.poll(() => switches.length).toBe(1)
  await expect(page.getByText(/not available|Could not|still/)).toBeVisible()
  await expect(current).toBeVisible()

  await chooseAlphaDeep()
  await expect(page.getByRole('button', { name: 'Model: Alpha Deep' })).toBeVisible()
  await expect(page.getByText(/not available|Could not|still/)).toHaveCount(0)
  expect(switches).toEqual([
    { harness: 'alpha', model: 'alpha-deep' },
    { harness: 'alpha', model: 'alpha-deep' },
  ])
})

test('a very long list of models grows while it is scrolled', async ({ page }) => {
  const models = Array.from({ length: 1500 }, (_, index) => `model-${index}`)
  const targets = [{ harness: 'alpha', models, default_model: 'model-0' }]
  await mockApi(page, (url, route) => {
    if (url.pathname === '/api/cloud/chats')
      return route.fulfill({
        json: [{ id: CHAT_ID, title: 'Many models', project_id: null, created_at_ms: 1 }],
      })
    if (url.pathname === `/api/cloud/chats/${CHAT_ID}/targets`)
      return route.fulfill({
        json: { targets, harness: 'alpha', model: 'model-700', source: 'chat' },
      })
    if (url.pathname === `/api/cloud/chats/${CHAT_ID}/events`) return route.fulfill({ json: [] })
    return undefined
  })

  await page.goto('/')
  await page.getByRole('link', { name: 'Many models' }).click()
  await page.getByRole('button', { name: 'Model: Model 700' }).click()
  const options = page.getByRole('dialog').getByRole('option')
  const chosen = options.filter({ hasText: /^Model 700$/ })
  await expect(chosen).toBeInViewport()
  expect(await options.count()).toBeLessThan(models.length)
  const last = options.filter({ hasText: /^Model 1499$/ })
  await expect(async () => {
    await options.last().scrollIntoViewIfNeeded()
    await expect(last).toBeInViewport({ timeout: 100 })
  }).toPass()
  await page.getByLabel('Search models').fill('1499')
  await expect(options).toHaveCount(1)
})

import { expect } from '@playwright/test'
import { chooseFromTitleMenu, openTemporaryChat } from '../../support/actions'
import { mockApi, mockTemporaryChat } from '../../support/api'
import { test } from '../../support/test'

const CHAT_ID = '77777777-7777-4777-8777-777777777777'
const MINUTE = 60_000

test('an error stays until it is closed or the action works', async ({ page }) => {
  let failing = true
  let refused = 0
  await page.clock.install()
  await mockApi(page, (url, route, request) => {
    if (url.pathname === '/api/cloud/chats')
      return route.fulfill({
        json: [{ id: CHAT_ID, title: 'Old notes', project_id: null, created_at_ms: 1 }],
      })
    if (url.pathname === `/api/cloud/chats/${CHAT_ID}/events`) return route.fulfill({ json: [] })
    if (url.pathname !== `/api/cloud/chats/${CHAT_ID}` || request.method() !== 'DELETE')
      return undefined
    if (!failing) return route.fulfill({ status: 204 })
    refused += 1
    return route.fulfill({ status: 500 })
  })
  await page.goto('/')
  const remove = async () => {
    await page.getByRole('link', { name: 'Old notes' }).click()
    await chooseFromTitleMenu(page, 'Delete chat')
    await page.getByRole('dialog').getByRole('button', { name: 'Delete chat' }).click()
  }
  const problem = page.getByText('Could not delete')
  await remove()
  await expect(problem).toBeVisible()
  await page.clock.runFor(MINUTE)
  await expect(problem).toBeVisible()
  await remove()
  await expect.poll(() => refused).toBe(2)
  await expect(page.getByRole('link', { name: 'Old notes' })).toBeVisible()
  await expect(problem).toHaveCount(1)
  failing = false
  await remove()
  await expect(problem).toHaveCount(0)
})

test('the error of a list goes away once the rest of the list is loaded', async ({ page }) => {
  const chats = Array.from({ length: 51 }, (_, index) => ({
    id: `77777777-7777-4777-8777-7777777777${String(index).padStart(2, '0')}`,
    title: `Notes ${index}`,
    project_id: null,
    created_at_ms: 100 - index,
  }))
  let failing = true
  await mockApi(page, (url, route) => {
    if (url.pathname !== '/api/cloud/chats') return undefined
    if (!url.searchParams.has('before')) return route.fulfill({ json: chats.slice(0, 50) })
    return failing ? route.fulfill({ status: 500 }) : route.fulfill({ json: chats.slice(50) })
  })
  await page.goto('/')
  const older = page.getByRole('button', { name: 'Older conversations' })
  const problem = page.getByText('Could not load more chats.')
  await older.click()
  await expect(problem).toBeVisible()
  failing = false
  await older.click()
  await expect(page.getByRole('link', { name: 'Notes 50' })).toBeVisible()
  await expect(problem).toHaveCount(0)
})

test('the whole reason of the host is shown', async ({ page }) => {
  const trace = Array.from({ length: 40 }, (_, line) => `line ${line} of the output`)
  await mockTemporaryChat(page, CHAT_ID, () => [])
  await page.route(`**/api/secret-chats/${CHAT_ID}/prompts`, (route) =>
    route.fulfill({
      status: 409,
      contentType: 'text/plain; charset=utf-8',
      body: `prompt not accepted: ${trace.join('\n')}`,
    }),
  )
  await openTemporaryChat(page)
  await page.getByLabel('Message').fill('A question')
  await page.getByRole('button', { name: 'Send' }).click()
  const reason = page.getByText('prompt not accepted: line 0')
  await expect(reason).toBeVisible()
  await expect(reason).toContainText('line 39 of the output')
  await expect(page.getByLabel('Message')).toHaveValue('A question')
  await expect(async () => {
    const height = (await reason.boundingBox())?.height ?? 0
    expect(height).toBeGreaterThan(100)
    expect(height).toBeLessThan(320)
  }).toPass()
})

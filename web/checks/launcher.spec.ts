import { expect, type Page } from '@playwright/test'
import { openLauncherPage } from './gallery/launcherPage'
import { test } from './support/test'

const calls = (page: Page) =>
  page.evaluate(() => (window as unknown as { launcherCalls: unknown[][] }).launcherCalls)

test('the launcher opens folders and servers, new and recent', async ({ page }) => {
  await openLauncherPage(page)
  await page.getByRole('button', { name: 'Open folder' }).click()
  await page.getByRole('button', { name: 'orders', exact: true }).click()
  await page.getByRole('button', { name: 'acpc.example.com', exact: true }).click()
  await page.getByRole('button', { name: 'Connect to a server' }).click()
  await page.getByLabel('Web address').fill('other.example.com')
  await page.getByLabel('Web address').press('Enter')
  await expect(page.getByRole('dialog')).toHaveCount(0)
  expect(await calls(page)).toEqual([
    ['openFolder', undefined],
    ['openFolder', '/home/reader/work/orders'],
    ['connect', 'https://acpc.example.com'],
    ['connect', 'other.example.com'],
  ])
})

test('the launcher forgets an entry and keeps its data where it is told', async ({ page }) => {
  await openLauncherPage(page)
  const recent = page.getByRole('region', { name: 'Recent' })
  await expect(recent.getByRole('listitem')).toHaveCount(4)
  await expect(recent.getByText('~/import')).toBeVisible()
  await expect(recent.getByText('/srv/www/import')).toBeVisible()
  await expect(recent.getByText('work/orders')).toHaveCount(0)
  await expect(recent.getByTitle('/home/reader/work/orders')).toHaveText('orders')
  await recent.getByRole('listitem').filter({ hasText: 'orders' }).hover()
  await page.getByRole('button', { name: 'Remove orders from this list' }).click()
  await expect(recent.getByRole('listitem')).toHaveCount(3)

  await page.getByRole('button', { name: 'Data shared with the terminal' }).click()
  await page.getByRole('menuitem', { name: 'Choose a data folder' }).click()
  await page.getByRole('button', { name: 'Data in acpc' }).click()
  await page.getByRole('menuitem', { name: 'Data shared with the terminal' }).click()
  await expect(page.getByRole('button', { name: 'Data shared with the terminal' })).toBeVisible()
})

test('the launcher opens several folders at the same time', async ({ page }) => {
  await openLauncherPage(page, { waits: true })
  const rows = page.getByRole('region', { name: 'Recent' }).getByRole('listitem')
  const spinning = rows.filter({ has: page.locator('.animate-spin') })
  await rows.nth(0).getByRole('button').first().click()
  await rows.nth(1).getByRole('button').first().click()
  await expect(spinning).toHaveCount(2)
  await page.evaluate(() => (window as unknown as { answerFirst: () => void }).answerFirst())
  await expect(spinning).toHaveCount(1)
  expect(await calls(page)).toEqual([
    ['openFolder', '/home/reader/work/orders'],
    ['openFolder', '/home/reader/import'],
  ])
})

test('the launcher says why something did not open', async ({ page }) => {
  await openLauncherPage(page, { fails: true })
  await page.getByRole('button', { name: 'orders', exact: true }).click()
  const orders = page.getByRole('listitem').filter({ hasText: 'orders' })
  await expect(orders.getByRole('alert')).toContainText('This folder did not open.')
  await expect(orders.getByRole('alert')).toContainText('database is newer than this version')
  await expect(page.getByRole('alert')).toHaveCount(1)
  await page.getByRole('button', { name: 'Open folder' }).click()
  await expect(page.getByRole('alert')).toHaveCount(2)
  await page.getByRole('button', { name: 'Connect to a server' }).click()
  const dialog = page.getByRole('dialog', { name: 'Connect to a server' })
  await dialog.getByLabel('Web address').fill('http://other.example.com')
  await dialog.getByRole('button', { name: 'Connect' }).click()
  await expect(dialog.getByText('Enter a web address such as acpc.example.com.')).toBeVisible()
  await expect(dialog).toBeVisible()
})

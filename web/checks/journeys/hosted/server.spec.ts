import { expect } from '@playwright/test'
import { openHostedPage } from '../../gallery/hostedPage'
import { test } from '../../support/test'

test('the admin sees what uses the disk and changes the limits', async ({ page }) => {
  await openHostedPage(page, { admin: true }, '/#/settings/server')
  await expect(page.getByRole('meter', { name: 'Disk' })).toHaveAttribute(
    'aria-valuetext',
    '16.9 GB of 38.1 GB',
  )
  const sent = page.waitForRequest((request) => request.method() === 'PUT')
  await page.getByRole('button', { name: 'Change limits' }).click()
  await page.getByLabel('Each chat (MB)').fill('3')
  await page.getByRole('button', { name: 'Save' }).click()
  await expect(page.getByRole('dialog').getByText(/10/)).toBeVisible()
  await page.getByLabel('Each chat (MB)').fill('800')
  await page.getByRole('button', { name: 'Save' }).click()
  expect((await sent).postDataJSON()).toEqual({
    chat_mb: 800,
    person_mb: 2000,
    everybody_mb: 19_500,
  })
  await expect(page.getByRole('dialog')).toHaveCount(0)
})

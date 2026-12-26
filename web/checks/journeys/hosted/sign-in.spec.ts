import { expect, type Page, test } from '@playwright/test'

import { openHostedPage } from '../../gallery/hostedPage'

async function askForCode(page: Page) {
  await page.getByLabel(/email/i).fill('reader@example.test')
  await page.keyboard.press('Enter')
}

const answer = (page: Page, path: string, status: number, wait: number) =>
  page.route(`**/api/auth/otp/${path}`, (route) =>
    route.fulfill({
      status,
      headers: { 'Retry-After': String(wait) },
      json: { status: 'accepted', resend_after_seconds: wait },
    }),
  )

test('the page counts down the wait that the host names', async ({ page }) => {
  await openHostedPage(page, { signedIn: false })
  await answer(page, 'request', 202, 42)
  await askForCode(page)
  await expect(page.getByRole('button', { name: 'Send again in 42s' })).toBeDisabled()
  await page.getByRole('button', { name: 'Other address' }).click()
  await answer(page, 'request', 202, 700)
  await askForCode(page)
  await expect(page.getByRole('button', { name: 'Send again in 12 min' })).toBeDisabled()
})

test('too many tries say when to try again', async ({ page }) => {
  await openHostedPage(page, { signedIn: false })
  await answer(page, 'request', 429, 40)
  await askForCode(page)
  await expect(page.getByRole('alert')).toHaveText('Try again in 40 s')
  await answer(page, 'request', 202, 60)
  await askForCode(page)
  await answer(page, 'verify', 429, 7)
  await page.getByLabel(/code/i).first().fill('123456')
  await expect(page.getByRole('alert')).toHaveText('Try again in 7 s')
})

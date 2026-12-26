import { expect, type Page, test } from '@playwright/test'

import { openDesktopPage } from '../gallery/desktopPage'
import { openHostedPage } from '../gallery/hostedPage'
import { WORK_IDS } from '../gallery/samples/catalog'
import { SESSION_IDS } from '../gallery/samples/desktop'
import { chooseFromAccountMenu } from '../support/actions'
import { watchLocalHost } from '../support/localHost'

const DRAFT = 'Keep this until I am back'
const message = (page: Page) => page.getByLabel('Message', { exact: true })

async function signIn(page: Page, email: string) {
  await page.route('**/api/auth/session', (route) => route.fulfill({ json: { email } }))
  await page.route('**/api/auth/otp/verify', (route) => route.fulfill({ json: { email } }))
  await page.getByLabel(/email/i).fill(email)
  await page.keyboard.press('Enter')
  await page.getByLabel(/code/i).first().fill('123456')
}

async function sendAfterTheSignInEnded(page: Page) {
  await openHostedPage(page, {}, `/#/session/${WORK_IDS.running}`)
  await page.route('**/prompts', (route) => route.fulfill({ status: 401 }))
  await message(page).fill(DRAFT)
  await message(page).press('Enter')
  await expect(page.getByLabel(/email/i)).toBeVisible()
}

test('a message is still there after a new sign-in', async ({ page }) => {
  await sendAfterTheSignInEnded(page)
  await signIn(page, 'reader@example.test')
  await expect(message(page)).toHaveValue(DRAFT)
})

test('somebody else who signs in does not see the message', async ({ page }) => {
  await sendAfterTheSignInEnded(page)
  await signIn(page, 'other@example.test')
  await expect(message(page)).toHaveValue('')
  expect(await page.evaluate(() => sessionStorage.length)).toBe(0)
})

test('a message that was not sent survives a reload until its writer signs out', async ({
  page,
}) => {
  await openHostedPage(page, {}, `/#/session/${WORK_IDS.running}`)
  await message(page).fill(DRAFT)
  await page.reload()
  await expect(message(page)).toHaveValue(DRAFT)
  await chooseFromAccountMenu(page, 'Sign out')
  await expect(page.getByLabel(/email/i)).toBeVisible()
  expect(await page.evaluate(() => sessionStorage.length)).toBe(0)
})

test('a message to a temporary chat is never stored', async ({ page }) => {
  await openHostedPage(page)
  await page.getByRole('button', { name: 'Temporary' }).click()
  await message(page).fill(DRAFT)
  expect(await page.evaluate(() => sessionStorage.length)).toBe(0)
})

test('a message in the desktop app survives a reload', async ({ page }) => {
  await openDesktopPage(page, {}, `#/session/${SESSION_IDS.repair}`)
  await message(page).fill(DRAFT)
  await page.reload()
  await expect(message(page)).toHaveValue(DRAFT)
})

test('messages that waited when acpc ended come back into the message field', async ({ page }) => {
  const id = SESSION_IDS.failed
  await openDesktopPage(page, {}, '#/sessions')
  const host = await watchLocalHost(page)
  await page.evaluate((hash) => {
    location.hash = hash
  }, `#/session/${id}`)
  await host.replyWith('resume', { id, unsent_messages: ['First.', 'Second.'] }, 201)
  await host.replyWith('prompt', { turn_id: id }, 202)
  await message(page).fill(DRAFT)
  await message(page).press('Enter')
  await expect(message(page)).toHaveValue('First.\n\nSecond.')
  expect(await host.callsOf('prompt')).toEqual([[id, DRAFT, undefined]])
})

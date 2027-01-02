import { expect, type Page } from '@playwright/test'
import { openDesktopPage } from '../../gallery/desktopPage'
import { openHostedPage } from '../../gallery/hostedPage'
import { CHAT_IDS, WORK_IDS } from '../../gallery/samples/catalog'
import { SESSION_IDS } from '../../gallery/samples/desktop'
import { chooseFromAccountMenu, chooseFromTitleMenu, sendByEnter } from '../../support/actions'
import { watchLocalHost } from '../../support/localHost'
import { test } from '../../support/test'

const DRAFT = 'Keep this until I am back'
const message = (page: Page) => page.getByLabel('Message', { exact: true })

const storedDrafts = (page: Page) =>
  page.evaluate(() => Object.keys(localStorage).filter((name) => name.startsWith('acpc-draft')))

async function signIn(page: Page, name: string) {
  await page.route('**/api/auth/session', (route) => route.fulfill({ json: { name } }))
  await page.route('**/api/auth/sign-in', (route) => route.fulfill({ json: { name } }))
  await page.getByLabel('Name', { exact: true }).fill(name)
  await page.getByRole('textbox', { name: 'Password' }).fill('a long password')
  await page.keyboard.press('Enter')
}

async function sendAfterTheSignInEnded(page: Page) {
  await openHostedPage(page, {}, `/#/session/${WORK_IDS.running}`)
  await page.route('**/prompts', (route) => route.fulfill({ status: 401 }))
  await message(page).fill(DRAFT)
  await sendByEnter(message(page))
  await expect(page.getByLabel('Name', { exact: true })).toBeVisible()
}

test('a message is still there after a new sign-in', async ({ page }) => {
  await sendAfterTheSignInEnded(page)
  await signIn(page, 'reader')
  await expect(message(page)).toHaveValue(DRAFT)
})

test('somebody else who signs in does not see the message', async ({ page }) => {
  await sendAfterTheSignInEnded(page)
  await signIn(page, 'other')
  await expect(message(page)).toHaveValue('')
  expect(await storedDrafts(page)).toEqual([])
})

test('a message that was not sent survives a reload until its writer signs out', async ({
  page,
}) => {
  await openHostedPage(page, {}, `/#/session/${WORK_IDS.running}`)
  await message(page).fill(DRAFT)
  await page.reload()
  await expect(message(page)).toHaveValue(DRAFT)
  await chooseFromAccountMenu(page, 'Sign out')
  await expect(page.getByLabel('Name', { exact: true })).toBeVisible()
  expect(await storedDrafts(page)).toEqual([])
})

test('two pages keep their messages apart', async ({ page, context }) => {
  const other = await context.newPage()
  await openHostedPage(page, {}, `/#/session/${WORK_IDS.running}`)
  await openHostedPage(other)
  await message(page).fill(DRAFT)
  await message(other).fill('Something else')
  await page.reload()
  await expect(message(page)).toHaveValue(DRAFT)
  await other.reload()
  await expect(message(other)).toHaveValue('Something else')
})

test('the message of a deleted chat is deleted too', async ({ page }) => {
  await openHostedPage(page, {}, `/#/chat/${CHAT_IDS.repair}`)
  await message(page).fill(DRAFT)
  await expect.poll(() => storedDrafts(page)).toHaveLength(1)
  await page.route('**/api/cloud/chats/*', (route) =>
    route.request().method() === 'DELETE' ? route.fulfill({ status: 204 }) : route.fallback(),
  )
  await chooseFromTitleMenu(page, 'Delete chat')
  await page
    .getByRole('dialog')
    .getByRole('button', { name: /^Delete/ })
    .click()
  await expect.poll(() => storedDrafts(page)).toEqual([])
})

test('a message to a temporary chat is never stored', async ({ page }) => {
  await openHostedPage(page)
  await page.getByRole('button', { name: 'Temporary' }).click()
  await expect(page).toHaveURL(/#\/temporary\//)
  await message(page).fill(DRAFT)
  expect(await storedDrafts(page)).toEqual([])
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
  await sendByEnter(message(page))
  await expect(message(page)).toHaveValue('First.\n\nSecond.')
  expect(await host.callsOf('prompt')).toEqual([[id, DRAFT, undefined]])
})

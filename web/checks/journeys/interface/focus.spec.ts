import { expect, type Page } from '@playwright/test'
import { openDesktopPage } from '../../gallery/desktopPage'
import { openHostedPage } from '../../gallery/hostedPage'
import { SESSION_IDS, SESSIONS } from '../../gallery/samples/desktop'
import { untilKeysAnswer, watchFocusedFields } from '../../support/actions'
import { test } from '../../support/test'

const CHAT = 'Compare the two timetables'
const titleOf = (id: string) => String(SESSIONS.find((session) => session.id === id)?.title)

const message = (page: Page) => page.getByLabel('Message', { exact: true })
const listed = (page: Page, name: string) =>
  page.getByRole('navigation', { name: 'Conversations' }).getByRole('link', { name })
const title = (page: Page) => page.getByRole('heading', { level: 1 })

const click = (page: Page, name: string) => listed(page, name).click()
const pressEnter = (page: Page, name: string) => listed(page, name).press('Enter')
async function searchFor(page: Page, name: string) {
  await page.keyboard.press('Control+k')
  await page.keyboard.type(name)
  await expect(page.getByRole('option', { name })).toBeVisible()
  await page.keyboard.press('Enter')
}

for (const [way, open] of Object.entries({ click, Enter: pressEnter, search: searchFor }))
  for (const { app, start, name } of [
    { app: 'web', start: (page: Page) => openHostedPage(page), name: CHAT },
    {
      app: 'desktop',
      start: (page: Page) => openDesktopPage(page),
      name: titleOf(SESSION_IDS.repair),
    },
  ])
    test(`a conversation opened by ${way} is ready for typing (${app})`, async ({ page }) => {
      await start(page)
      await expect(listed(page, name)).toBeVisible()
      await open(page, name)
      await expect(title(page)).toContainText(name)
      await expect(message(page)).toBeFocused()
      await page.keyboard.type('And now')
      await expect(message(page)).toHaveValue('And now')
      await listed(page, name).focus()
      await open(page, name)
      await expect(message(page)).toBeFocused()
    })

test('a conversation that waits for an answer leaves the keyboard where it was', async ({
  page,
}) => {
  await openDesktopPage(page)
  const row = listed(page, titleOf(SESSION_IDS.several))
  await expect(message(page)).toBeFocused()
  const focusedFields = await watchFocusedFields(page)
  await row.click()
  const card = page.getByRole('region', { name: 'Waiting for your answer' })
  await untilKeysAnswer(card)
  await expect(row).toBeFocused()
  await card.getByRole('button', { name: 'Next request' }).click()
  await expect(card.getByText('2 of 3')).toBeVisible()
  await expect(message(page)).not.toBeFocused()
  expect(await focusedFields()).toEqual([])
})

test('collapsing and opening the sidebar keeps the keyboard on its button', async ({ page }) => {
  await openDesktopPage(page)
  const button = (name: string) => page.getByRole('button', { name, exact: true })
  await button('Close sidebar').press('Enter')
  await expect(button('Open sidebar')).toBeFocused()
  await page.keyboard.press('Enter')
  await expect(button('Close sidebar')).toBeFocused()
})

test.describe('on a phone', () => {
  test.use({ hasTouch: true, isMobile: true, viewport: { width: 390, height: 844 } })

  test('a conversation opens without its keyboard', async ({ page }) => {
    await openHostedPage(page)
    const focusedFields = await watchFocusedFields(page)
    await page.getByRole('button', { name: 'Open navigation' }).tap()
    await listed(page, CHAT).tap()
    await expect(title(page)).toContainText(CHAT)
    await expect(message(page)).toBeEnabled()
    await page.getByRole('button', { name: 'Add', exact: true }).tap()
    await expect(page.getByRole('menuitem').first()).toBeVisible()
    await expect(message(page)).not.toBeFocused()
    expect(await focusedFields()).toEqual([])
  })
})

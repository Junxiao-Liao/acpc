import { expect, type Locator } from '@playwright/test'
import { openHostedPage } from '../../gallery/hostedPage'
import { CHAT_IDS } from '../../gallery/samples/catalog'
import { test } from '../../support/test'

test('a suggestion fills the message and leaves the cursor at its end', async ({ page }) => {
  await openHostedPage(page)
  await page.getByRole('button', { name: 'Plan a change' }).click()
  const message = page.getByLabel('Message')
  await expect(message).toBeFocused()
  await page.keyboard.type('add a check')
  await expect(message).toHaveValue('Help me plan this change: add a check')
})

test('a chat that is gone says so and offers a new one', async ({ page }) => {
  await openHostedPage(page, {}, '/#/chat/99999999-0000-4000-8000-000000000098')
  await expect(
    page.getByRole('heading', { name: 'This chat does not exist any more' }),
  ).toBeVisible()
  await expect(page.getByLabel('Message')).toHaveCount(0)
  await expect(page.getByRole('heading', { level: 1 })).toHaveCount(0)
  await page.getByRole('link', { name: 'New chat' }).last().click()
  await expect(page.getByLabel('Message')).toBeFocused()
  await page.goto(`/#/chat/${CHAT_IDS.empty}`)
  await expect(page.getByLabel('Message')).toBeVisible()
})

test('the account menu lines up with its button', async ({ page }) => {
  await openHostedPage(page)
  const button = page.getByRole('button', { name: /^Account/ })
  await button.click()
  const place = (target: Locator) =>
    target.evaluate((element) => {
      const { left, width } = element.getBoundingClientRect()
      return { left: Math.round(left), width: Math.round(width) }
    })
  await expect.poll(async () => place(page.getByRole('menu'))).toEqual(await place(button))
})

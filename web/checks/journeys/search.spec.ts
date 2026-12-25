import { expect, type Page, test } from '@playwright/test'

import { openHostedPage } from '../gallery/hostedPage'

async function holdScript(page: Page, name: RegExp) {
  let release: () => void = () => {}
  const released = new Promise<void>((resolve) => {
    release = resolve
  })
  await page.route(name, async (route) => {
    await released
    await route.continue()
  })
  return () => release()
}

test('the search takes the first letters, even while it is still loading', async ({ page }) => {
  const release = await holdScript(page, /SearchDialog/)
  await openHostedPage(page)
  const message = page.getByLabel('Message')
  await expect(message).toBeFocused()
  await page.keyboard.press('Control+k')
  await page.keyboard.type('timet')
  await expect(message).toHaveValue('')
  release()
  const search = page.getByRole('dialog', { name: 'Search' }).getByRole('combobox')
  await expect(search).toBeFocused()
  await expect(search).toHaveValue('timet')
  await page.keyboard.type('ables')
  await expect(search).toHaveValue('timetables')
  await expect(page.getByRole('option', { name: /Compare the two timetables/ })).toBeVisible()
  await page.keyboard.press('Escape')
  await expect(search).toHaveCount(0)
  await expect(message).toBeFocused()
})

test('the model menu takes the typed letters on its first opening', async ({ page }) => {
  const release = await holdScript(page, /ModelMenuContent/)
  await openHostedPage(page)
  await page.getByRole('button', { name: /^Model/ }).click()
  release()
  const search = page.getByLabel('Search models')
  await expect(search).toBeFocused()
  await page.keyboard.type('sonnet')
  await expect(page.getByRole('option')).toHaveText(['Claude Sonnet 5'])
})

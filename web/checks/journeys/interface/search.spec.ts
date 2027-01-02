import { expect, type Page } from '@playwright/test'
import { openDesktopPage } from '../../gallery/desktopPage'
import { openHostedPage } from '../../gallery/hostedPage'
import { SESSION_IDS } from '../../gallery/samples/desktop'
import { test } from '../../support/test'

const models = (page: Page) => page.getByRole('dialog', { name: 'Choose model and effort' })
const modelSearch = (page: Page) => page.getByLabel('Search models')
const modelButton = (page: Page) => page.getByRole('button', { name: /^Model/ })
const highlighted = (page: Page) => models(page).locator('[role="option"][data-highlighted]')

test('the search takes every letter typed right after it was opened', async ({ page }) => {
  await openHostedPage(page)
  const message = page.getByLabel('Message')
  await expect(message).toBeFocused()
  await page.keyboard.press('Control+k')
  await page.keyboard.type('timetables')
  const search = page.getByRole('dialog', { name: 'Search' }).getByRole('combobox')
  await expect(search).toHaveValue('timetables')
  await expect(message).toHaveValue('')
  await expect(page.getByRole('option', { name: /Compare the two timetables/ })).toBeVisible()
  await page.keyboard.press('Escape')
  await expect(search).toHaveCount(0)
  await expect(message).toBeFocused()
})

test.describe('on a tablet with a keyboard', () => {
  test.use({ viewport: { width: 1024, height: 768 }, hasTouch: true, isMobile: true })

  test('the search and the model menu take every letter', async ({ page }) => {
    await openHostedPage(page)
    await expect(modelButton(page)).toBeVisible()
    await expect(page.getByLabel('Message')).not.toBeFocused()
    await page.keyboard.press('Control+k')
    await page.keyboard.type('timetables')
    const search = page.getByRole('dialog', { name: 'Search' }).getByRole('combobox')
    await expect(search).toHaveValue('timetables')
    await page.keyboard.press('Escape')
    await expect(search).toHaveCount(0)
    await modelButton(page).press('Enter')
    await page.keyboard.type('sonnet')
    await expect(modelSearch(page)).toHaveValue('sonnet')
  })
})

for (const { name, open } of [
  { name: 'a new chat', open: (page: Page) => openHostedPage(page) },
  { name: 'a new session', open: (page: Page) => openDesktopPage(page) },
  {
    name: 'a session',
    open: (page: Page) => openDesktopPage(page, {}, `#/session/${SESSION_IDS.workers}`),
  },
])
  test(`the model menu of ${name} takes the letters typed on its first opening`, async ({
    page,
  }) => {
    await open(page)
    await modelButton(page).focus()
    await page.keyboard.press('Enter')
    await page.keyboard.type('sonnet')
    await expect(modelSearch(page)).toBeFocused()
    await expect(modelSearch(page)).toHaveValue('sonnet')
    await expect(models(page).getByRole('option').first()).toHaveText(/Sonnet/)
    await expect(highlighted(page)).toHaveText(/Sonnet/)
  })

test('the model menu opens on the model in use, and Enter keeps it', async ({ page }) => {
  await openHostedPage(page)
  await modelButton(page).press('Enter')
  await page.keyboard.type('haiku')
  await expect(highlighted(page)).toHaveText(/Haiku/)
  await page.keyboard.press('Enter')
  await expect(modelButton(page)).toHaveText(/Haiku/)
  await expect(modelButton(page)).toBeFocused()

  await page.keyboard.press('Enter')
  await expect(highlighted(page)).toHaveText(/Haiku/)
  await expect(highlighted(page)).toBeInViewport({ ratio: 1 })
  await expect(highlighted(page)).toHaveAttribute('aria-selected', 'true')
  await page.keyboard.press('Enter')
  await expect(models(page)).toHaveCount(0)
  await expect(modelButton(page)).toHaveText(/Haiku/)
})

const settledPlace = async (page: Page) => {
  await models(page).evaluate((menu) =>
    Promise.all(menu.getAnimations().map(({ finished }) => finished)),
  )
  const place = await models(page).boundingBox()
  if (place === null) throw new Error('The model menu is not open')
  return place
}

test('the model menu above its button stays in its place while the reader searches', async ({
  page,
}) => {
  await openDesktopPage(page, {}, `#/session/${SESSION_IDS.workers}`)
  await modelButton(page).press('Enter')
  await expect(models(page).getByRole('option').first()).toBeVisible()
  const place = await settledPlace(page)
  await page.keyboard.type('sonnet')
  await expect(models(page).getByRole('option').first()).toHaveText(/Sonnet/)
  expect(await models(page).boundingBox()).toEqual(place)
  await page.keyboard.type(' nothing')
  await expect(models(page).getByText('No matching models')).toBeVisible()
  expect(await models(page).boundingBox()).toEqual(place)
})

test('the model menu below its button keeps its top and shrinks to what is found', async ({
  page,
}) => {
  await openDesktopPage(page)
  await modelButton(page).press('Enter')
  await expect(models(page).getByRole('option').first()).toBeVisible()
  const { x, y, width, height } = await settledPlace(page)
  await page.keyboard.type('sonnet')
  await expect(models(page).getByRole('option').first()).toHaveText(/Sonnet/)
  await expect.poll(async () => (await settledPlace(page)).height).toBeLessThan(height)
  expect(await settledPlace(page)).toMatchObject({ x, y, width })
})

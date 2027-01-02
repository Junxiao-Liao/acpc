import { expect, type Page } from '@playwright/test'
import { openDesktopPage } from '../../gallery/desktopPage'
import { SESSION_IDS } from '../../gallery/samples/desktop'
import { mockApi } from '../../support/api'
import { test } from '../../support/test'

const RAW_IDS = /\b(codex|claude|gemini) \/ |gpt-\d|claude-(opus|sonnet|haiku)|mcp__/

const showPage = (page: Page, address: string) =>
  page.evaluate((hash) => {
    location.hash = hash
  }, address)

const firstLine = (text: string) => text.split('\n')[0]

const expectNoRawIds = async (page: Page) => {
  await expect(page.locator('body')).not.toContainText(RAW_IDS)
}

test('harnesses and models are shown by name', async ({ page }) => {
  await openDesktopPage(page, {}, `#/session/${SESSION_IDS.workers}`)
  await expect(page.getByRole('button', { name: 'Model: Claude Opus 5 High' })).toBeVisible()
  await expectNoRawIds(page)
  for (const address of ['#/sessions', '#/settings/tiers', '#/settings/models']) {
    await showPage(page, address)
    await expect(page.getByRole('main')).toContainText('Codex')
    await expectNoRawIds(page)
  }
})

test('a model id is shown only where two models share a name, and is always searchable', async ({
  page,
}) => {
  await mockApi(page, (url, route) => {
    if (url.pathname !== '/api/cloud/targets') return undefined
    const models = ['north/large-3', 'south/large-3', 'small-3']
    return route.fulfill({
      json: {
        targets: [{ harness: 'codex', models, default_model: 'small-3' }],
        harness: 'codex',
        model: 'small-3',
      },
    })
  })
  await page.goto('/')
  await page.getByRole('button', { name: 'Model: Small 3 · Codex' }).click()
  const options = page.getByRole('option')
  await expect(options).toHaveText(['Large 3north/large-3', 'Large 3south/large-3', 'Small 3'])
  await page.getByLabel('Search models').fill('south')
  await expect(options).toHaveCount(1)
})

test('the effort choices are never cut', async ({ page }) => {
  await openDesktopPage(page, {}, `#/session/${SESSION_IDS.repair}`)
  for (const width of [1440, 320]) {
    await page.setViewportSize({ width, height: 700 })
    await page.getByRole('button', { name: /^Model/ }).click()
    const efforts = page.getByRole('radiogroup', { name: 'Effort' })
    await expect(efforts.getByRole('radio', { name: 'Extra high' })).toBeInViewport({ ratio: 1 })
    const isCut = () =>
      efforts.evaluate((group) =>
        [...group.querySelectorAll('*')].some(
          (element) => element.scrollWidth > element.clientWidth + 1 && element.clientWidth > 1,
        ),
      )
    await expect.poll(isCut).toBe(false)
    await page.keyboard.press('Escape')
  }
})

test('the approval modes have the same names in a session and in the settings', async ({
  page,
}) => {
  const names = [/^Manual/, /^Allow edits/, /^Auto/, /^Bypass/]
  await openDesktopPage(page, {}, `#/session/${SESSION_IDS.repair}`)
  await page.getByRole('button', { name: 'Approval mode: Manual' }).click()
  const inSession = page.getByRole('menuitemradio')
  await expect(inSession).toHaveText(names)
  const sessionTexts = await inSession.allInnerTexts()
  await page.keyboard.press('Escape')
  await showPage(page, '#/settings/general')
  await page.getByRole('combobox', { name: 'Approvals' }).click()
  const inSettings = page.getByRole('option')
  await expect(inSettings).toHaveText(names)
  expect((await inSettings.allInnerTexts()).map(firstLine)).toEqual(sessionTexts.map(firstLine))
})

test('a folder is short in lists and whole on request', async ({ page }) => {
  await openDesktopPage(page, {}, '#/sessions')
  await expect(page.getByRole('link', { name: /Repair the import/ }).last()).toContainText('import')
  await expect(page.locator('body')).not.toContainText('/home/reader')
  await expect(page.getByTitle('/home/reader/work/staff-pages').first()).toBeVisible()
  await showPage(page, `#/session/${SESSION_IDS.repair}`)
  await expect(page.getByRole('main').getByTitle('/home/reader/import')).toHaveText('import')
  await page.getByRole('button', { name: 'Details', exact: true }).click()
  await expect(page.getByLabel('Conversation details')).toContainText('/home/reader/import')
})

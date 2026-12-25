import { expect, type Page, test } from '@playwright/test'

import { openDesktopPage } from '../gallery/desktopPage'
import { openHostedPage } from '../gallery/hostedPage'
import { PROJECTS } from '../gallery/samples/catalog'
import { SESSION_IDS } from '../gallery/samples/desktop'

const highlighted = (page: Page) => page.locator('[role="menuitemradio"][data-highlighted]')

test('a menu of choices opens on the chosen one with the keyboard', async ({ page }) => {
  await openHostedPage(page)
  const project = page.getByRole('button', { name: /^Project/ })
  await project.click()
  await page.getByRole('menuitemradio', { name: PROJECTS[1].title }).click()
  await expect(project).toContainText(PROJECTS[1].title)
  await project.press('Enter')
  await expect(highlighted(page)).toHaveText(PROJECTS[1].title)
  await page.keyboard.press('Enter')
  await expect(project).toContainText(PROJECTS[1].title)
})

test('the approval menu opens on the mode in use', async ({ page }) => {
  await openDesktopPage(page, {}, `#/session/${SESSION_IDS.running}`)
  const mode = page.getByRole('button', { name: /^Approval/ })
  await expect(mode).toBeEnabled()
  await mode.press('Enter')
  await expect(highlighted(page)).toHaveAttribute('aria-checked', 'true')
})

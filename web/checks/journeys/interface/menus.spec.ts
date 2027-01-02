import { expect, type Page } from '@playwright/test'
import { openDesktopPage } from '../../gallery/desktopPage'
import { openHostedPage } from '../../gallery/hostedPage'
import { PROJECTS } from '../../gallery/samples/catalog'
import { SESSION_IDS } from '../../gallery/samples/desktop'
import { test } from '../../support/test'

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

test('the choices of a menu inside a menu open on the chosen one', async ({ page }) => {
  await openHostedPage(page)
  const account = page.getByRole('button', { name: /^Account/ })
  const openAppearance = async () => {
    await account.press('Enter')
    await page.getByRole('menuitem', { name: 'Appearance' }).press('ArrowRight')
  }
  await openAppearance()
  await expect(highlighted(page)).toHaveText('System')
  await page.getByRole('menuitemradio', { name: 'Dark' }).press('Enter')
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark')
  await openAppearance()
  await expect(highlighted(page)).toHaveText('Dark')
})

test('the approval menu opens on the mode in use', async ({ page }) => {
  await openDesktopPage(page, {}, `#/session/${SESSION_IDS.running}`)
  const mode = page.getByRole('button', { name: /^Approval/ })
  await expect(mode).toBeEnabled()
  await mode.press('Enter')
  await expect(highlighted(page)).toHaveAttribute('aria-checked', 'true')
})

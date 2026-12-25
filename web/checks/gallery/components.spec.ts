import path from 'node:path'

import { expect, type Page, test } from '@playwright/test'

import { expectAccessible, expectNoSidewaysScroll } from '../support/pageChecks'

const PICTURES = process.env.ACPC_GALLERY_DIR
const COLOR_SCHEMES = ['light', 'dark'] as const

const button = (page: Page, name: string) => page.getByRole('button', { name, exact: true })

const STATES: Array<{ name: string; open: (page: Page) => Promise<void> }> = [
  { name: 'all', open: async () => {} },
  {
    name: 'menu',
    open: async (page) => {
      await button(page, 'Open menu').click()
      await page.getByRole('menuitem', { name: 'Appearance' }).click()
      await expect(page.getByRole('menuitemradio', { name: 'Dark' })).toBeVisible()
    },
  },
  {
    name: 'dialog',
    open: async (page) => {
      await button(page, 'Open dialog').click()
      await expect(page.getByRole('dialog', { name: 'New project' })).toBeVisible()
    },
  },
  {
    name: 'confirm',
    open: async (page) => {
      await button(page, 'Delete chat').click()
      await expect(page.getByRole('dialog', { name: 'Delete this chat?' })).toBeVisible()
    },
  },
  {
    name: 'drawer',
    open: async (page) => {
      await button(page, 'Open drawer').click()
      await expect(page.getByRole('dialog', { name: 'Navigation' })).toBeInViewport()
    },
  },
  {
    name: 'popover',
    open: async (page) => {
      await button(page, 'Open popover').click()
      await expect(page.getByRole('dialog', { name: 'Usage' })).toBeVisible()
    },
  },
  {
    name: 'select',
    open: async (page) => {
      await page.getByRole('combobox', { name: 'Model', exact: true }).click()
      await expect(page.getByRole('option', { name: 'Claude Opus 5' })).toBeVisible()
    },
  },
  {
    name: 'combobox',
    open: async (page) => {
      await page.getByRole('combobox', { name: 'Search a model' }).click()
      await page.getByRole('combobox', { name: 'Search models' }).fill('opus')
      await expect(page.getByRole('option')).toHaveCount(1)
    },
  },
  {
    name: 'message',
    open: async (page) => {
      await button(page, 'Show message').click()
      await expect(page.getByText('Saved', { exact: true }).first()).toBeVisible()
    },
  },
]

test.use({ baseURL: 'http://localhost:4175' })

for (const width of [1440, 390]) {
  for (const state of STATES) {
    test(`components ${state.name} at ${width}`, async ({ page }) => {
      const errors: string[] = []
      page.on('pageerror', (error) => errors.push(error.message))
      page.on('console', (message) => {
        if (message.type() === 'error') errors.push(message.text())
      })
      await page.setViewportSize({ width, height: state.name === 'all' ? 1500 : 900 })
      await page.emulateMedia({ reducedMotion: 'reduce' })
      await page.goto('/')
      await state.open(page)
      for (const colorScheme of COLOR_SCHEMES) {
        await page.emulateMedia({ colorScheme, reducedMotion: 'reduce' })
        await page.waitForTimeout(50)
        await expectAccessible(page)
        if (PICTURES !== undefined)
          await page.screenshot({
            path: path.join(PICTURES, `components-${state.name}-${width}-${colorScheme}.png`),
          })
      }
      await expectNoSidewaysScroll(page)
      expect(errors).toEqual([])
    })
  }
}

test('a dialog gives the focus back to its button', async ({ page }) => {
  await page.goto('/')
  await button(page, 'Open dialog').click()
  await expect(page.getByRole('dialog', { name: 'New project' })).toBeVisible()
  await page.keyboard.press('Escape')
  await expect(page.getByRole('dialog', { name: 'New project' })).toHaveCount(0)
  await expect(button(page, 'Open dialog')).toBeFocused()
})

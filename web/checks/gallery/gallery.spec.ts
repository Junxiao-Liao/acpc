import path from 'node:path'

import { expect, test } from '@playwright/test'

import { GALLERY_STATES } from './states'

const PICTURES = process.env.ACPC_GALLERY_DIR
const SIZES = [
  { width: 1440, height: 900 },
  { width: 1024, height: 768 },
  { width: 390, height: 844 },
]
const COLOR_SCHEMES = ['light', 'dark'] as const

test.use({ timezoneId: 'UTC', locale: 'en-GB' })

for (const size of SIZES) {
  for (const state of GALLERY_STATES) {
    test(`${state.name} at ${size.width}`, async ({ page }) => {
      const errors: string[] = []
      page.on('pageerror', (error) => errors.push(error.message))
      await page.setViewportSize(size)
      await state.open(page)
      for (const colorScheme of COLOR_SCHEMES) {
        await page.emulateMedia({ colorScheme, reducedMotion: 'reduce' })
        if (PICTURES !== undefined)
          await page.screenshot({
            path: path.join(PICTURES, `${state.name}-${size.width}-${colorScheme}.png`),
          })
      }
      expect(errors).toEqual([])
    })
  }
}

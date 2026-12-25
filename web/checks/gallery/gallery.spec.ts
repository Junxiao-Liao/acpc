import path from 'node:path'

import { expect, test } from '@playwright/test'

import { expectAccessible, expectNoSidewaysScroll } from '../support/pageChecks'
import { GALLERY_STATES } from './states'

const PICTURES = process.env.ACPC_GALLERY_DIR
const SIZES = [
  { width: 1440, height: 900 },
  { width: 1024, height: 768 },
  { width: 390, height: 844 },
]
const PHONE_WIDTH = 390
const COLOR_CHANGE_MS = 150
const COLOR_SCHEMES = ['light', 'dark'] as const

for (const size of SIZES) {
  test.describe(`${size.width} wide`, () => {
    const phone = size.width === PHONE_WIDTH
    test.use({
      viewport: size,
      hasTouch: phone,
      isMobile: phone,
      timezoneId: 'UTC',
      locale: 'en-GB',
    })
    for (const state of GALLERY_STATES) {
      test(`${state.name} at ${size.width}`, async ({ page }) => {
        const errors: string[] = []
        page.on('pageerror', (error) => errors.push(error.message))
        await page.emulateMedia({ reducedMotion: 'reduce' })
        await state.open(page)
        await expectNoSidewaysScroll(page)
        for (const colorScheme of COLOR_SCHEMES) {
          await page.emulateMedia({ colorScheme, reducedMotion: 'reduce' })
          await page.waitForTimeout(COLOR_CHANGE_MS)
          if (PICTURES !== undefined)
            await page.screenshot({
              path: path.join(PICTURES, `${state.name}-${size.width}-${colorScheme}.png`),
            })
          await expectAccessible(page)
        }
        expect(errors).toEqual([])
      })
    }
  })
}

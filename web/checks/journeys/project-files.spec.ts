import { expect, test } from '@playwright/test'

import { openHostedPage } from '../gallery/hostedPage'
import { PROJECTS } from '../gallery/samples/catalog'

test('a file opens with its name and a way back before its preview is there', async ({ page }) => {
  let release: () => void = () => {}
  const released = new Promise<void>((resolve) => {
    release = resolve
  })
  await page.route(/ArtifactContent/, async (route) => {
    await released
    await route.continue()
  })
  await openHostedPage(page, {}, `/#/project/${PROJECTS[0].id}`)
  await page.getByRole('button', { name: 'station-codes.csv', exact: true }).click()
  const panel = page.getByRole('complementary', { name: /station-codes\.csv/ })
  await expect(panel.getByRole('heading', { name: 'station-codes.csv' })).toBeVisible()
  await expect(panel.getByRole('button', { name: 'Close' })).toBeVisible()
  await expect(panel.getByRole('status')).toBeVisible()
  release()
  const table = panel.frameLocator('iframe').getByRole('table')
  await expect(table.getByRole('columnheader')).toHaveCount(3)
  await expect(panel.getByRole('status')).toHaveCount(0)
})

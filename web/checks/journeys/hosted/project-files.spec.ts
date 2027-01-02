import { expect } from '@playwright/test'
import { openHostedPage } from '../../gallery/hostedPage'
import { PROJECTS } from '../../gallery/samples/catalog'
import { test } from '../../support/test'

test('a file opens with its name and a way back before its preview is there', async ({ page }) => {
  let release: () => void = () => {}
  const released = new Promise<void>((resolve) => {
    release = resolve
  })
  await page.route(/ArtifactContent/, async (route) => {
    await released
    await route.fallback()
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

test('a project takes a file as a whole or says how large it is', async ({ page }) => {
  await openHostedPage(page, {}, `/#/project/${PROJECTS[0].id}`)
  const added: Array<{ name: string; content: string }> = []
  let refusal: string | null = null
  await page.route(`**/api/cloud/projects/${PROJECTS[0].id}/files`, (route) => {
    if (route.request().method() !== 'POST') return route.fallback()
    if (refusal !== null)
      return route.fulfill({
        status: 400,
        contentType: 'text/plain; charset=utf-8',
        body: refusal,
      })
    added.push(route.request().postDataJSON())
    return route.fulfill({ status: 201, json: {} })
  })
  const dialog = page.getByRole('dialog', { name: 'Add file' })
  const add = dialog.getByRole('button', { name: 'Add file' })
  const choose = (name: string, content: string) =>
    dialog.locator('input[type=file]').setInputFiles({
      name,
      mimeType: 'text/plain',
      buffer: Buffer.from(content),
    })
  await page.getByRole('button', { name: 'Add file' }).click()
  await choose('all-stops.txt', 'x'.repeat(3.4 * 1024 * 1024))
  await expect(dialog.getByText('Larger than 1 MB: 3.4 MB')).toBeVisible()
  await expect(add).toBeDisabled()

  const whole = 'Übergänge am Hafen\n'.repeat(40_000)
  const name = `Angebot (final) - Müller & Co, ${'sehr '.repeat(30)}lang.pdf.txt`
  await choose(name, whole)
  await expect(dialog.getByText('Larger than 1 MB')).toHaveCount(0)
  await add.click()
  await expect(dialog).toHaveCount(0)
  await expect
    .poll(() => added.map((file) => [file.name, file.content === whole]))
    .toEqual([[name, true]])

  refusal = 'this is not a text'
  await page.getByRole('button', { name: 'Add file' }).click()
  await choose('picture.png', 'not really')
  await add.click()
  await expect(page.getByText('Could not add the file: this is not a text')).toBeVisible()
  await expect(dialog).toBeVisible()
})

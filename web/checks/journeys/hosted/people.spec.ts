import { expect, test } from '@playwright/test'

import { openHostedPage } from '../../gallery/hostedPage'

test('the admin adds and removes a person', async ({ page }) => {
  await openHostedPage(page, { admin: true }, '/#/settings/people')
  const people = [{ email: 'reader@example.test', admin: true }]
  await page.route('**/api/admin/people', (route) => {
    if (route.request().method() !== 'POST') return route.fallback()
    people.push({ email: route.request().postDataJSON().email, admin: false })
    return route.fulfill({ json: people })
  })
  await page.route('**/api/admin/people/*', (route) => {
    expect(route.request().method()).toBe('DELETE')
    expect(new URL(route.request().url()).pathname).toContain(
      encodeURIComponent('new@example.test'),
    )
    people.pop()
    return route.fulfill({ json: people })
  })
  await page.getByRole('textbox', { name: 'Email address' }).fill('new@example.test')
  await page.getByRole('button', { name: 'Add', exact: true }).click()
  await expect(page.getByText('new@example.test')).toBeVisible()
  await expect(page.getByRole('textbox', { name: 'Email address' })).toHaveValue('')
  await page.getByRole('button', { name: 'Remove new@example.test' }).click()
  await page.getByRole('dialog').getByRole('button', { name: 'Remove' }).click()
  await expect(page.getByText('new@example.test')).toHaveCount(0)
})

test('people without the admin role see no people page', async ({ page }) => {
  await openHostedPage(page, {}, '/#/settings')
  await expect(page.getByRole('link', { name: 'Account' })).toBeVisible()
  await expect(page.getByRole('link', { name: 'People' })).toHaveCount(0)
})

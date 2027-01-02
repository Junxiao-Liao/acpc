import { expect } from '@playwright/test'
import { openHostedPage } from '../../gallery/hostedPage'
import { test } from '../../support/test'

test('the admin adds a person, sets a new password and removes them', async ({ page }) => {
  await openHostedPage(page, { admin: true }, '/#/settings/people')
  const people = [{ name: 'reader', admin: true, added_at: 1 }]
  const passwords: string[] = []
  await page.route('**/api/admin/people', (route) => {
    if (route.request().method() === 'POST') {
      const { name, password } = route.request().postDataJSON()
      people.push({ name, admin: false, added_at: 1 })
      passwords.push(password)
    }
    return route.fulfill({ json: people })
  })
  await page.route('**/api/admin/people/ben/password', (route) => {
    passwords.push(route.request().postDataJSON().password)
    return route.fulfill({ status: 204 })
  })
  await page.route('**/api/admin/people/ben', (route) => {
    expect(route.request().method()).toBe('DELETE')
    people.pop()
    return route.fulfill({ json: people })
  })
  const dialog = page.getByRole('dialog')
  await page.getByRole('button', { name: 'Add person' }).click()
  await dialog.getByRole('textbox', { name: 'Name' }).fill('ben')
  const suggested = await dialog.getByRole('textbox', { name: 'Password' }).inputValue()
  expect(suggested).toMatch(/^[a-z2-9]{4}(-[a-z2-9]{4}){3}$/)
  await dialog.getByRole('button', { name: 'Add', exact: true }).click()
  await expect(dialog).toHaveCount(0)
  await page.getByRole('button', { name: 'Options for ben' }).click()
  await page.getByRole('menuitem', { name: 'New password' }).click()
  await dialog.getByRole('button', { name: 'Save' }).click()
  await expect(dialog).toHaveCount(0)
  await expect.poll(() => passwords.length).toBe(2)
  expect(passwords[0]).toBe(suggested)
  expect(passwords[1]).not.toBe(suggested)
  await page.getByRole('button', { name: 'Options for ben' }).click()
  await page.getByRole('menuitem', { name: 'Remove' }).click()
  await page.getByRole('dialog').getByRole('button', { name: 'Remove' }).click()
  await expect(page.getByRole('button', { name: 'Options for ben' })).toHaveCount(0)
})

test('the admin reads the log and only its problems', async ({ page }) => {
  await openHostedPage(page, { admin: true }, '/#/settings/log')
  await expect(page.getByText('Server 0.5.1 started')).toBeVisible()
  await page.getByRole('radio', { name: 'Problems' }).click()
  await expect(page.getByText('Server 0.5.1 started')).toHaveCount(0)
  await page.getByText('Details').last().click()
  await expect(page.getByText('retry after 60 seconds')).toBeVisible()
})

test('people without the admin role see neither people nor log', async ({ page }) => {
  await openHostedPage(page, {}, '/#/settings')
  await expect(page.getByRole('link', { name: 'Account' })).toBeVisible()
  await expect(page.getByRole('link', { name: 'People' })).toHaveCount(0)
  await expect(page.getByRole('link', { name: 'Log' })).toHaveCount(0)
})

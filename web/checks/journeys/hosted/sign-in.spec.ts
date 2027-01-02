import { expect, type Page } from '@playwright/test'
import { openHostedPage } from '../../gallery/hostedPage'
import { test } from '../../support/test'

async function signIn(page: Page, name: string, password: string) {
  await page.getByLabel('Name').fill(name)
  await page.getByRole('textbox', { name: 'Password' }).fill(password)
  await page.keyboard.press('Enter')
}

test('name and password open the app, and a refusal says why', async ({ page }) => {
  await openHostedPage(page, { signedIn: false })
  await signIn(page, 'reader', 'not the password')
  await expect(page.getByRole('alert')).toHaveText('The name or the password is wrong.')
  await page.route('**/api/auth/sign-in', (route) =>
    route.fulfill({ status: 429, headers: { 'Retry-After': '40' }, body: 'too many tries' }),
  )
  await signIn(page, 'reader', 'a long password')
  await expect(page.getByRole('alert')).toHaveText('Try again in 40 s')
  await page.route('**/api/auth/sign-in', (route) => {
    expect(route.request().postDataJSON()).toEqual({ name: 'reader', password: 'a long password' })
    return route.fulfill({ json: { name: 'reader' } })
  })
  await signIn(page, 'reader', 'a long password')
  await expect(page.getByRole('button', { name: /^Account/ })).toBeAttached()
})

test('the password can be shown, and a missing one is explained', async ({ page }) => {
  await openHostedPage(page, { signedIn: false })
  await page.getByRole('button', { name: 'Sign in' }).click()
  await expect(page.getByText('Enter the name.')).toBeVisible()
  await expect(page.getByLabel('Name')).toBeFocused()
  const password = page.getByRole('textbox', { name: 'Password' })
  await password.fill('a long password')
  await expect(password).toHaveAttribute('type', 'password')
  await page.getByRole('button', { name: 'Show password' }).click()
  await expect(password).toHaveAttribute('type', 'text')
})

test('somebody changes their own password', async ({ page }) => {
  await openHostedPage(page, {}, '/#/settings/account')
  await page.getByRole('button', { name: 'Change password' }).click()
  const dialog = page.getByRole('dialog', { name: 'Change password' })
  await page.route('**/api/auth/password', (route) =>
    route.fulfill({
      status: 403,
      contentType: 'text/plain',
      body: 'the current password is wrong',
    }),
  )
  await dialog.getByRole('textbox', { name: 'Current password' }).fill('the old password')
  await dialog.getByRole('textbox', { name: 'New password' }).fill('the new password')
  await dialog.getByRole('button', { name: 'Save' }).click()
  await expect(dialog.getByRole('alert')).toContainText('the current password is wrong')
  await page.route('**/api/auth/password', (route) => {
    expect(route.request().postDataJSON()).toEqual({
      current: 'the old password',
      new: 'the new password',
    })
    return route.fulfill({ json: { name: 'reader' } })
  })
  await dialog.getByRole('button', { name: 'Save' }).click()
  await expect(dialog).toHaveCount(0)
  await expect(page.getByText('Password changed')).toBeVisible()
})
